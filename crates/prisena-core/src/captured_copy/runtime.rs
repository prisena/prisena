//! The capture runtime and the process's capture kernel (ADR-0242 items 3,
//! 7, 8 and 9): a dedicated two-thread runtime, the scheduler's memory
//! account and connection-attempt budget, and one capture's start and
//! settlement.
//!
//! A capture never runs on the Tauri main thread or the Browser's runtime:
//! `CaptureKernel::start` spawns it on the capture runtime, where its
//! file-system work (staging, copy writes, the seal) uses the runtime's
//! bounded blocking pool. Its paid envelope (8 MiB and the same descriptors,
//! sockets, tasks and permit as a Browser Pass on the same transport) is
//! reserved in the Browser's process scheduler while the capture runs:
//! released with the settlement, or retained there with the capture's
//! concurrency slot while quarantined work or a copy write has not exited.
//! The sealed copy's read-only descriptor outlives the settlement with its
//! Session; the quota lease, not the scheduler, pays for it then.

use std::fmt;
use std::sync::Arc;

use tokio::task::JoinHandle;

use crate::workspace_browser::contract::{
    BrowserClock, BrowserFailure, LiveResources, ResourceSettlement, RetainedOwnership, StopReason,
    Tick, WorkCost,
};
use crate::workspace_browser::policy::captured_copy as policy;
use crate::workspace_browser::scheduler::{Account, Scheduler, add};
use crate::workspace_browser::wire::{BrowserErrorCode, BrowserInterest, BrowserLimitReason};

use super::failure::{CaptureFailure, CaptureFailureCode, RequestRefusal};
use super::quota::{CaptureQuota, CaptureSlot};
use super::sink::{CaptureAdmission, CaptureProgress, WriteJobs};
use super::store::CaptureStore;
use super::transport::{
    CaptureAuthority, CaptureControl, CaptureOutcome, CaptureResources, CaptureTransport,
    CleanupFaults, ConnectionAttempts, capture,
};
use super::witness::CapturedCopy;
use super::{CaptureProtocol, CaptureRequest};

/// The captures' own multi-threaded runtime (ADR-0242 research §6.7): two
/// worker threads and a bounded blocking pool for staging, copy writes and
/// seals, key decoding and address resolution. Dropping it never blocks or
/// panics, even inside another runtime: what is still running is abandoned
/// to process exit, so the caller stops captures and awaits their
/// settlement first.
pub(crate) struct CaptureRuntime {
    runtime: Option<tokio::runtime::Runtime>,
}

impl CaptureRuntime {
    pub(crate) fn new(
        worker_threads: usize,
        blocking_threads: usize,
    ) -> Result<Self, CaptureFailure> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(worker_threads.max(1))
            .max_blocking_threads(blocking_threads.max(1))
            .thread_name("prisena-capture")
            .enable_all()
            .build()
            .map_err(|error| {
                CaptureFailure::io(CaptureFailureCode::Busy, "runtime.start", error.kind())
            })?;
        Ok(Self {
            runtime: Some(runtime),
        })
    }

    /// The D8 proposal: two worker threads, four blocking threads.
    pub(crate) fn from_policy() -> Result<Self, CaptureFailure> {
        Self::new(policy::RUNTIME_THREADS, policy::RUNTIME_BLOCKING_THREADS)
    }

    pub(super) fn handle(&self) -> Option<&tokio::runtime::Handle> {
        self.runtime.as_ref().map(tokio::runtime::Runtime::handle)
    }
}

impl Drop for CaptureRuntime {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// The connection-attempt seam over the Browser scheduler (ADR-0240 item 10,
/// ADR-0241 item 11): an Open Copy is an explicit gesture, debited as
/// `ForegroundDirect` against the original Binding's budget through
/// `admit_sftp_login` or `admit_ftps_attempt`. A refusal is
/// `connectionAttemptLimit` only when the Binding's attempts of the interval
/// are used up (`fresh_connection_attempts_exhausted`); a request-rate or
/// quarantine refusal is `captureBusy`.
pub(crate) struct SchedulerAttempts {
    scheduler: Scheduler,
    account: Account,
    protocol: CaptureProtocol,
}

impl SchedulerAttempts {
    pub(crate) fn new(scheduler: Scheduler, account: Account, protocol: CaptureProtocol) -> Self {
        Self {
            scheduler,
            account,
            protocol,
        }
    }
}

impl ConnectionAttempts for SchedulerAttempts {
    fn admit(&self, now: Tick) -> Result<(), CaptureFailure> {
        let class = BrowserInterest::ForegroundDirect;
        let admitted = match self.protocol {
            CaptureProtocol::Sftp => self.scheduler.admit_sftp_login(&self.account, class, now),
            CaptureProtocol::Ftps => self.scheduler.admit_ftps_attempt(&self.account, class, now),
        };
        admitted.map_err(|failure| {
            attempt_refusal(
                &failure,
                self.scheduler
                    .fresh_connection_attempts_exhausted(&self.account, now),
            )
        })
    }
}

/// Classifies a refused attempt debit: the attempt budget only when it is
/// used up, everything else by its Browser recovery class.
pub(super) fn attempt_refusal(failure: &BrowserFailure, exhausted: bool) -> CaptureFailure {
    if exhausted
        && failure.code == BrowserErrorCode::Limit
        && failure.limiting_axis == Some(BrowserLimitReason::Requests)
    {
        CaptureFailure::transport(
            CaptureFailureCode::ConnectionAttemptLimit,
            "capture.attempt",
            None,
        )
    } else {
        CaptureFailure::from_browser(failure, "capture.attempt")
    }
}

/// The scheduler envelope one capture pays while it runs: the request's paid
/// memory and the policy's descriptors, sockets, tasks and permit.
fn envelope(request: &CaptureRequest) -> LiveResources {
    LiveResources {
        bytes: request.limits().memory_bytes,
        file_descriptors: policy::FILE_DESCRIPTORS,
        sockets: policy::SOCKETS,
        tasks: policy::TASKS,
        permits: policy::PERMITS,
    }
}

/// Quarantined capture work, retained in the scheduler with the capture's
/// concurrency slot until its live resources reach zero.
struct QuarantinedCapture {
    owner: Box<dyn RetainedOwnership>,
    _slot: CaptureSlot,
}

impl RetainedOwnership for QuarantinedCapture {
    fn live_resources(&self) -> LiveResources {
        self.owner.live_resources()
    }
}

/// A settled transport's remaining work and the copy writes still running
/// after their sink was dropped (ADR-0242 item 8: work that has not exited
/// stays paid).
struct RunningWrites {
    transport: Option<Box<dyn RetainedOwnership>>,
    jobs: Arc<WriteJobs>,
}

impl RetainedOwnership for RunningWrites {
    fn live_resources(&self) -> LiveResources {
        let transport = self
            .transport
            .as_ref()
            .map_or_else(LiveResources::default, |owner| owner.live_resources());
        add(transport, self.jobs.live())
    }
}

/// The transport's settlement, extended by the capture's copy writes that
/// are still running.
fn with_running_writes(resources: CaptureResources, jobs: Arc<WriteJobs>) -> CaptureResources {
    if jobs.live() == LiveResources::default() {
        return resources;
    }
    let transport = match resources {
        CaptureResources::Released => None,
        CaptureResources::Quarantined(owner) => Some(owner),
    };
    CaptureResources::Quarantined(Box::new(RunningWrites { transport, jobs }))
}

/// A capture that ended before its transport was prepared.
fn refused_before_start(failure: CaptureFailure) -> CaptureReport {
    CaptureReport {
        result: Err(failure),
        faults: CleanupFaults::default(),
        cost: WorkCost::default(),
        quarantined: false,
    }
}

/// What a finished capture reports: its result and its settlement's facts.
pub(crate) struct CaptureReport {
    pub result: Result<CapturedCopy, CaptureFailure>,
    pub faults: CleanupFaults,
    pub cost: WorkCost,
    /// Whether work still unexited was retained in the scheduler.
    pub quarantined: bool,
}

impl fmt::Debug for CaptureReport {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CaptureReport")
            .field("result", &self.result)
            .field("faults", &self.faults)
            .field("cost", &self.cost)
            .field("quarantined", &self.quarantined)
            .finish_non_exhaustive()
    }
}

/// One running capture: its type-erased stop and its settlement.
pub(crate) struct CaptureTask {
    stop: Arc<dyn Fn(StopReason) + Send + Sync>,
    handle: JoinHandle<CaptureReport>,
}

impl CaptureTask {
    /// Stops the capture (ADR-0242 item 8): the caller may publish the
    /// stop's terminal Job event at once; the capture still settles.
    #[cfg(test)]
    pub(crate) fn request_stop(&self, reason: StopReason) {
        (self.stop)(reason);
    }

    pub(crate) fn stopper(&self) -> Arc<dyn Fn(StopReason) + Send + Sync> {
        Arc::clone(&self.stop)
    }

    /// Awaits the capture's settlement. Dropping the task instead detaches
    /// it: the capture still runs to settlement, never aborted.
    pub(crate) async fn finished(self) -> CaptureReport {
        match self.handle.await {
            Ok(report) => report,
            // The runtime shut down (process exit) or the capture panicked.
            Err(error) => CaptureReport {
                result: Err(CaptureFailure::transport(
                    if error.is_cancelled() {
                        CaptureFailureCode::Canceled
                    } else {
                        CaptureFailureCode::Protocol
                    },
                    "capture.task",
                    None,
                )),
                faults: CleanupFaults::default(),
                cost: WorkCost::default(),
                quarantined: false,
            },
        }
    }
}

/// The process's capture kernel (ADR-0242 items 6 to 9): the copy store,
/// the quota, the capture runtime and the Browser scheduler with its clock.
/// Build it once, with the Browser's scheduler and clock so that attempt
/// budgets and quarantines are the Browser's own. The store's own lock keeps
/// its leftover cleanup away from every other open store of this user.
///
/// Before dropping the kernel, the caller (WP12f) stops every capture and
/// awaits its settlement (`CaptureTask::finished`). Dropping it earlier
/// abandons running captures to process exit: their futures, payments and
/// slots drop while blocking work (a copy write, an address resolution) may
/// still run unpaid.
pub(crate) struct CaptureKernel {
    store: CaptureStore,
    quota: CaptureQuota,
    runtime: CaptureRuntime,
    scheduler: Scheduler,
    clock: Arc<dyn BrowserClock>,
    /// Test hook applied to each staged admission (write faults).
    #[cfg(test)]
    admission_faults: Option<super::sink::WriteFaults>,
}

impl CaptureKernel {
    pub(crate) fn new(
        store: CaptureStore,
        quota: CaptureQuota,
        runtime: CaptureRuntime,
        scheduler: Scheduler,
        clock: Arc<dyn BrowserClock>,
    ) -> Self {
        Self {
            store,
            quota,
            runtime,
            scheduler,
            clock,
            #[cfg(test)]
            admission_faults: None,
        }
    }

    /// Every capture's copy writes get these faults (tests only).
    #[cfg(test)]
    pub(super) fn with_write_faults(mut self, faults: super::sink::WriteFaults) -> Self {
        self.admission_faults = Some(faults);
        self
    }

    pub(crate) fn quota(&self) -> &CaptureQuota {
        &self.quota
    }

    #[cfg(test)]
    pub(crate) fn store(&self) -> &CaptureStore {
        &self.store
    }

    /// The capture's concurrency slot (`captureBusy` at the process or
    /// Binding limit). WP12f takes it before the Job reports `submitted`.
    /// Quarantined captures whose work has exited release their slots first,
    /// even while the Browser's pump is idle.
    pub(crate) fn reserve(&self, request: &CaptureRequest) -> Result<CaptureSlot, CaptureFailure> {
        self.scheduler.collect_retired();
        self.quota.begin(request)
    }

    /// Starts one capture on the capture runtime and returns at once.
    ///
    /// - `slot` must be this kernel's slot for the request's Binding, and
    ///   `account` the request's Binding as the Browser scheduler knows it
    ///   (its Window and Root); otherwise `protocol` (an internal fault).
    /// - The capture's envelope is reserved in the scheduler first; at its
    ///   capacity the start is refused as `captureBusy`.
    /// - On the capture runtime the admission is staged first, on its
    ///   blocking pool: a quota or volume with no room for one byte refuses
    ///   there (`captureQuota`, `captureDiskSpace`), before the transport is
    ///   prepared or any attempt is debited.
    /// - The authority debits the one foreground attempt through
    ///   `SchedulerAttempts`; the admission writes this kernel's store under
    ///   its quota.
    /// - At settlement the envelope and slot are released, or retained in
    ///   the scheduler together with quarantined work and any copy write
    ///   still running, until they exit.
    ///
    /// The caller also holds the Binding's Driver operation permit for the
    /// capture's life and still checks, before delivery, that the Binding is
    /// current and unrevoked (WP12f).
    pub(crate) fn start<T: CaptureTransport>(
        &self,
        slot: CaptureSlot,
        transport: Arc<T>,
        request: CaptureRequest,
        account: Account,
        progress: Option<Arc<dyn CaptureProgress>>,
    ) -> Result<CaptureTask, CaptureFailure> {
        let binding = request.binding();
        let same_capture = slot.admits(&self.quota, &request)
            && account.connection == binding.connection
            && account.binding == binding.binding
            && account.endpoint == binding.endpoint;
        if !same_capture {
            return Err(CaptureFailure::request(
                CaptureFailureCode::Protocol,
                RequestRefusal::Mismatch,
            ));
        }
        let Some(runtime) = self.runtime.handle() else {
            return Err(CaptureFailure::transport(
                CaptureFailureCode::Busy,
                "runtime.stopped",
                None,
            ));
        };
        let payment = self
            .scheduler
            .reserve(account.clone(), envelope(&request))
            .map_err(|failure| CaptureFailure::from_browser(&failure, "capture.memory"))?;
        let attempts = Arc::new(SchedulerAttempts::new(
            self.scheduler.clone(),
            account,
            request.protocol(),
        ));
        let authority = CaptureAuthority::new(&request, Arc::clone(&self.clock), attempts)?;
        let control = CaptureControl::new(transport.new_stop_handle(request.id()));
        let stop = control.stopper();
        let store = self.store.clone();
        let quota = self.quota.clone();
        #[cfg(test)]
        let faults = self.admission_faults.clone();
        let scheduler = self.scheduler.clone();
        let handle = runtime.spawn(async move {
            if let Some(reason) = control.reason() {
                return refused_before_start(CaptureFailure::stopped(reason));
            }
            let admission =
                match CaptureAdmission::with_store(&request, store, quota, progress).await {
                    Ok(admission) => admission,
                    // The payment and slot drop here: nothing was started.
                    Err(failure) => return refused_before_start(failure),
                };
            #[cfg(test)]
            let admission = match faults {
                Some(faults) => admission.with_faults(faults),
                None => admission,
            };
            let jobs = admission.write_jobs();
            let CaptureOutcome { result, settlement } =
                capture(&*transport, request, control, authority, admission).await;
            let faults = settlement.faults;
            let cost = settlement.cost;
            let quarantined = match with_running_writes(settlement.resources, jobs) {
                CaptureResources::Released => {
                    drop(payment);
                    drop(slot);
                    false
                }
                CaptureResources::Quarantined(owner) => {
                    // Nothing live (an overrun alone) is not retained.
                    let live = owner.live_resources() != LiveResources::default();
                    scheduler.retain_until_released(
                        payment,
                        Box::new(QuarantinedCapture { owner, _slot: slot }),
                        ResourceSettlement::Quarantined,
                    );
                    live
                }
            };
            CaptureReport {
                result,
                faults,
                cost,
                quarantined,
            }
        });
        Ok(CaptureTask { stop, handle })
    }
}
