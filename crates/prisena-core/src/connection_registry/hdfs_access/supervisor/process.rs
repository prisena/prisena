//! Unconnected native process driver composition. Source qualification is a
//! separate opaque prerequisite; no app action constructs it or calls start.
//! This is actual spawn/sole-join source, never a timer or dropped-handle receipt.
use super::{
    AggregateDriverPayment, AggregatePersistentDriverFunding, HdfsAccessFailure, HdfsCheckDriver,
    HdfsCheckSubmitter, PersistentDriverRunGrant,
};
use crate::hdfs_account::{HdfsAggregate, PersistentReservation};
use std::alloc::Layout;
use std::future::{Future, poll_fn};
use std::mem::{align_of, size_of};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Poll, Waker};
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::sync::{Notify, Semaphore};
use tokio::task::{Id, JoinError, JoinHandle};

type Output = Result<(), HdfsAccessFailure>;
type Driver = HdfsCheckDriver<AggregateDriverPayment>;
type Submitter = HdfsCheckSubmitter<AggregateDriverPayment>;
#[path = "runtime.rs"]
mod host_runtime;
pub use host_runtime::HdfsHostRuntime;

type HookPointerShape = Option<Arc<dyn Fn(&()) + Send + Sync>>;

/// ADR-0245 D-H2: build pins plus the selected runtime Layout probes. No caller
/// supplies a byte quote, version, configuration flag or evidence boolean.
pub struct DriverTaskQualification {
    future: Layout,
    cell: Layout,
    runtime_id: tokio::runtime::Id,
}
impl DriverTaskQualification {
    /// Finite Host-only qualification. Tokio scheduler/timer/I/O-driver and
    /// allocator overhead remain the documented D-H2 residual risk. The process
    /// task debit is never refunded merely because a JoinHandle becomes ready.
    pub fn selected(runtime: &HdfsHostRuntime) -> Result<Self, HdfsAccessFailure> {
        let (size, align) = selected_driver_future_requested_layout();
        let future =
            Layout::from_size_align(size, align).map_err(|_| HdfsAccessFailure::Funding)?;
        let cell = boxed_cell_layout()?;
        process_task_request(future, cell)?;
        Ok(Self {
            future,
            cell,
            runtime_id: runtime.handle().id(),
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DriverJoinOutcome {
    Completed(Output),
    TaskFailed,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DriverShutdownReport {
    pub actual_join_completed: bool,
    pub outcome: DriverJoinOutcome,
    /// A join-ready observation is not proof that every runtime waker reference
    /// to the task Cell deallocated. Its original debit remains for process life.
    pub process_task_debit_retained: bool,
}
struct JoinState {
    join: Option<JoinHandle<Output>>,
    completed: Option<DriverJoinOutcome>,
    leader: Option<u64>,
    next_waiter: u64,
    join_fault: bool,
}
struct ProcessInner {
    stopper: Submitter,
    state: Mutex<JoinState>,
    completed: Notify,
}
/// Cancellation-safe ownership of the one JoinHandle polling position. A
/// canceled leader gives up that position and wakes already registered followers;
/// they immediately poll the same original handle rather than wait for a new
/// task completion edge that may have already gone to the canceled waker.
struct JoinWaiter<'a> {
    inner: &'a ProcessInner,
    id: u64,
}
impl<'a> JoinWaiter<'a> {
    fn new(inner: &'a ProcessInner) -> Result<Self, HdfsAccessFailure> {
        let mut state = inner.state.lock().map_err(|poison| {
            drop(poison.into_inner());
            abandon_task();
            inner.completed.notify_waiters();
            HdfsAccessFailure::Funding
        })?;
        if state.completed.is_some() {
            return Ok(Self { inner, id: 0 });
        }
        if state.join_fault {
            return Err(HdfsAccessFailure::Funding);
        }
        let Some(id) = state.next_waiter.checked_add(1) else {
            state.join_fault = true;
            state.leader = None;
            drop(state);
            abandon_task();
            inner.completed.notify_waiters();
            return Err(HdfsAccessFailure::Funding);
        };
        state.next_waiter = id;
        Ok(Self { inner, id })
    }
}
impl Drop for JoinWaiter<'_> {
    fn drop(&mut self) {
        let wake = match self.inner.state.lock() {
            Ok(mut state) => {
                if state.leader == Some(self.id) {
                    state.leader = None;
                    true
                } else {
                    false
                }
            }
            Err(poison) => {
                let mut state = poison.into_inner();
                state.join_fault = true;
                state.leader = None;
                drop(state);
                abandon_task();
                true
            }
        };
        if wake {
            self.inner.completed.notify_waiters();
        }
    }
}

/// Native process retains this owner through actual asynchronous stop/join.
/// It is non-Clone. Canceling shutdown's borrowed Future leaves the same handle
/// in its original paid Mutex. There is no detached cleanup replacement task.
pub struct HdfsProcessDriver {
    inner: Option<Box<ProcessInner>>,
}

// One writer wins before any task admission. No second spawn/restart can spend
// the same claimed slot. Rejected pre-admission setup can retry; once the real
// task claim is retained, it is an explicit once-per-process baseline.
static ADMITTED: AtomicBool = AtomicBool::new(false);
static TASK_PAYMENT: OnceLock<PersistentReservation> = OnceLock::new();
struct AdmissionGuard {
    retained: bool,
}
impl Drop for AdmissionGuard {
    fn drop(&mut self) {
        if !self.retained {
            ADMITTED.store(false, Ordering::Release);
        }
    }
}

impl HdfsProcessDriver {
    /// Spawn on the dedicated, callback-free current-thread HdfsHostRuntime
    /// that created the qualification. The Host must keep a thread continuously
    /// driving block_on through stop/join; HD-3 owns that application wiring.
    /// This method itself creates no driving thread or source authority.
    pub fn start(
        runtime: &Handle,
        qualification: &DriverTaskQualification,
    ) -> Result<(Submitter, Self), HdfsAccessFailure> {
        match runtime.runtime_flavor() {
            RuntimeFlavor::CurrentThread | RuntimeFlavor::MultiThread => {}
            _ => return Err(HdfsAccessFailure::Funding),
        }
        ADMITTED
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let mut admission = AdmissionGuard { retained: false };
        let funding = AggregatePersistentDriverFunding::selected()?;
        let (stopper, driver, controller_hold) = Driver::prepare(&funding)?;
        let sender = stopper.try_clone()?;
        // The original control payment follows its own backing. Actual task
        // backing gets a distinct aggregate-only task claim below.
        let make = move || owned_driver_future((driver, controller_hold));
        let future = future_layout(&make);
        let cell = boxed_cell_layout()?;
        require_qualification(qualification, runtime.id(), future, cell)?;
        let task_request = process_task_request(future, cell)?;
        let reservation = HdfsAggregate::global()
            .reserve_persistent_task(task_request)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        if let Err(unexpected) = TASK_PAYMENT.set(reservation) {
            // Private one-writer invariant lost: keep both actual obligations,
            // close the aggregate and refuse to create another task.
            unexpected.abandon();
            drop(unexpected);
            return Err(HdfsAccessFailure::Funding);
        }
        admission.retained = true;
        let state = Mutex::new(JoinState {
            join: None,
            completed: None,
            leader: None,
            next_waiter: 0,
            join_fault: false,
        });
        // This native backend and the actual ProcessInner Box are prepaid.
        match state.lock() {
            Ok(guard) => drop(guard),
            Err(poison) => drop(poison.into_inner()),
        }
        let completed = Notify::new();
        completed.notify_waiters();
        let inner = Box::new(ProcessInner {
            stopper,
            state,
            completed,
        });
        {
            let mut state = inner.state.lock().map_err(|_| {
                abandon_task();
                HdfsAccessFailure::Funding
            })?;
            // Explicit boxing fixes Tokio's task T to Pin<Box<F>>(8 bytes) and
            // avoids the2048/16384-byte auto-box threshold. Both allocations were
            // admitted before this constructor or actual spawn.
            state.join = Some(runtime.spawn(Box::pin(make())));
        }
        Ok((sender, Self { inner: Some(inner) }))
    }
    pub fn stop(&self) {
        if let Some(inner) = &self.inner {
            inner.stopper.stop();
        }
    }
    /// Stop admission and wait only until this caller's shutdown deadline.
    /// Timeout cancels the waiter, not the original JoinHandle or quarantine;
    /// it is not a join/retirement receipt. HD-3 must then retain supervision or
    /// use the documented lost-driver retention path on application exit.
    pub async fn shutdown_until(
        &self,
        deadline: std::time::Instant,
    ) -> Result<DriverShutdownReport, HdfsAccessFailure> {
        self.stop();
        tokio::select! {
            biased;
            report = self.shutdown() => report,
            _ = tokio::time::sleep_until(deadline.into()) => Err(HdfsAccessFailure::Deadline),
        }
    }
    pub async fn shutdown(&self) -> Result<DriverShutdownReport, HdfsAccessFailure> {
        self.stop();
        let inner = self.inner.as_ref().ok_or(HdfsAccessFailure::Authority)?;
        let waiter = JoinWaiter::new(inner)?;
        loop {
            let changed = inner.completed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let observed = poll_fn(|context| {
                let mut state = match inner.state.lock() {
                    Ok(state) => state,
                    Err(poison) => {
                        drop(poison.into_inner());
                        abandon_task();
                        inner.completed.notify_waiters();
                        return Poll::Ready(Err(HdfsAccessFailure::Funding));
                    }
                };
                if let Some(outcome) = state.completed {
                    return Poll::Ready(Ok(Some(report(outcome))));
                }
                if state.join_fault {
                    return Poll::Ready(Err(HdfsAccessFailure::Funding));
                }
                if state.leader.is_some_and(|leader| leader != waiter.id) {
                    drop(state);
                    return if changed.as_mut().poll(context).is_ready() {
                        Poll::Ready(Ok(None))
                    } else {
                        Poll::Pending
                    };
                }
                state.leader = Some(waiter.id);
                let Some(join) = state.join.as_mut() else {
                    state.join_fault = true;
                    state.leader = None;
                    abandon_task();
                    drop(state);
                    inner.completed.notify_waiters();
                    return Poll::Ready(Err(HdfsAccessFailure::Authority));
                };
                let result = match Pin::new(join).poll(context) {
                    Poll::Pending => {
                        // Only this registered leader touches the JoinHandle or
                        // replaces its waker. Followers remain on completion/
                        // handoff Notify. JoinWaiter Drop releases the position
                        // and wakes them if this exact leader future is canceled.
                        return if changed.as_mut().poll(context).is_ready() {
                            Poll::Ready(Ok(None))
                        } else {
                            Poll::Pending
                        };
                    }
                    Poll::Ready(result) => result,
                };
                drop(state.join.take());
                let outcome = match result {
                    Ok(result) => DriverJoinOutcome::Completed(result),
                    Err(_) => {
                        abandon_task();
                        DriverJoinOutcome::TaskFailed
                    }
                };
                state.completed = Some(outcome);
                state.leader = None;
                drop(state);
                inner.completed.notify_waiters();
                Poll::Ready(Ok(Some(report(outcome))))
            })
            .await?;
            if let Some(report) = observed {
                return Ok(report);
            }
        }
    }
}
impl Drop for HdfsProcessDriver {
    fn drop(&mut self) {
        self.stop();
        let joined = self.inner.as_ref().is_some_and(|inner| {
            inner
                .state
                .lock()
                .is_ok_and(|state| state.completed.is_some())
        });
        if joined {
            drop(self.inner.take());
        } else if let Some(inner) = self.inner.take() {
            // A broken native process owner cannot detach the sole handle and
            // refund storage while its producer still runs. Retain this bounded
            // actual owner and original claims; no successful receipt is issued.
            abandon_task();
            std::mem::forget(inner);
        }
    }
}
fn report(outcome: DriverJoinOutcome) -> DriverShutdownReport {
    DriverShutdownReport {
        actual_join_completed: true,
        outcome,
        process_task_debit_retained: true,
    }
}
fn abandon_task() {
    if let Some(payment) = TASK_PAYMENT.get() {
        payment.abandon();
    }
}
type ControllerHold = super::PersistentDriverOwnership<AggregateDriverPayment>;
async fn owned_driver_future((driver, controller_hold): (Driver, ControllerHold)) -> Output {
    let _controller_hold = controller_hold;
    let mut driver = driver;
    let grant = PersistentDriverRunGrant { _private: () };
    let result = driver.run(&grant).await;
    drop(driver);
    result
}
/// Non-constructing Layout probe for the finite D-H2 qualification. It
/// names the very same production future constructor used by actual start;
/// no driver, controller, credential, task or Runtime is instantiated.
pub fn selected_driver_future_requested_layout() -> (usize, usize) {
    fn of<A, F>(_constructor: fn(A) -> F) -> Layout {
        Layout::new::<F>()
    }
    let layout = of(owned_driver_future);
    (layout.size(), layout.align())
}
fn future_layout<C, F>(_make: &C) -> Layout
where
    C: FnOnce() -> F,
    F: Future<Output = Output> + Send + 'static,
{
    Layout::new::<F>()
}
fn require_qualification(
    qualification: &DriverTaskQualification,
    runtime_id: tokio::runtime::Id,
    future: Layout,
    cell: Layout,
) -> Result<(), HdfsAccessFailure> {
    if qualification.runtime_id != runtime_id
        || qualification.future != future
        || qualification.cell != cell
    {
        return Err(HdfsAccessFailure::Funding);
    }
    Ok(())
}
/// Source-derived stable Tokio1.53.1 Cell<Pin<Box<F>>,Arc<Scheduler>> upper.
/// The selected Host qualification binds its build pins separately; calling this
/// arithmetic helper alone grants neither spawn nor a cleanup receipt.
pub fn boxed_cell_layout() -> Result<Layout, HdfsAccessFailure> {
    if !cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) || size_of::<usize>() != 8
        || size_of::<std::ffi::c_int>() != 4
        || size_of::<Id>() != 8
        || align_of::<Id>() != 8
        || size_of::<Option<Waker>>() != 16
        || align_of::<Option<Waker>>() != 8
        || size_of::<HookPointerShape>() != 16
        || align_of::<HookPointerShape>() != 8
    {
        return Err(HdfsAccessFailure::Funding);
    }
    let output = Layout::new::<Result<Output, JoinError>>();
    if output.align() > 8 {
        return Err(HdfsAccessFailure::Funding);
    }
    // repr(C) Stage tag followed by an aligned union: Running(Box pointer),
    // Finished(public Tokio Result layout), Consumed(unit).
    let union = Layout::from_size_align(output.size().max(8), 8)
        .map_err(|_| HdfsAccessFailure::Funding)?
        .pad_to_align();
    let stage = Layout::new::<std::ffi::c_int>()
        .extend(union)
        .map_err(|_| HdfsAccessFailure::Funding)?
        .0
        .pad_to_align();
    let core = Layout::new::<usize>()
        .extend(Layout::new::<Id>())
        .and_then(|(layout, _)| layout.extend(stage))
        .map_err(|_| HdfsAccessFailure::Funding)?
        .0
        .pad_to_align();
    let header = Layout::from_size_align(40, 8).map_err(|_| HdfsAccessFailure::Funding)?;
    let trailer = Layout::from_size_align(48, 8).map_err(|_| HdfsAccessFailure::Funding)?;
    header
        .extend(core)
        .and_then(|(layout, _)| layout.extend(trailer))
        .and_then(|(layout, _)| layout.align_to(128))
        .map(|layout| layout.pad_to_align())
        .map_err(|_| HdfsAccessFailure::Funding)
}
fn process_task_request(future: Layout, cell: Layout) -> Result<Layout, HdfsAccessFailure> {
    if future.align() > 16 || align_of::<ProcessInner>() > 8 {
        return Err(HdfsAccessFailure::Funding);
    }
    let bytes = future
        .size()
        .checked_add(cell.size())
        .and_then(|bytes| bytes.checked_add(size_of::<ProcessInner>()))
        .and_then(|bytes| bytes.checked_add(64 + 8 - 1)) // exact selected Darwin mutex backing
        .and_then(|bytes| bytes.checked_add(size_of::<OnceLock<PersistentReservation>>()))
        .and_then(|bytes| bytes.checked_add(size_of::<AtomicBool>()))
        .and_then(|bytes| bytes.checked_add(join_notify_backing().ok()?))
        .ok_or(HdfsAccessFailure::Funding)?;
    Layout::from_size_align(bytes, 128).map_err(|_| HdfsAccessFailure::Funding)
}

fn join_notify_backing() -> Result<usize, HdfsAccessFailure> {
    match (size_of::<Notify>(), size_of::<Semaphore>()) {
        (40, 48) => Ok(64 + 8 - 1),
        (32, 40) => Ok(0),
        _ => Err(HdfsAccessFailure::Funding),
    }
}

#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
pub(super) fn selected_task_debit_bytes(runtime: &HdfsHostRuntime) -> usize {
    let qualification = DriverTaskQualification::selected(runtime).unwrap();
    process_task_request(qualification.future, qualification.cell)
        .unwrap()
        .size()
}

#[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
mod tests {
    use super::*;
    #[test]
    fn refuses_an_external_runtime_that_can_install_callbacks() {
        let host = HdfsHostRuntime::new().unwrap();
        let foreign = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .on_thread_park(|| {})
            .build()
            .unwrap();
        let qualification = DriverTaskQualification::selected(&host).unwrap();
        assert_eq!(
            require_qualification(
                &qualification,
                foreign.handle().id(),
                qualification.future,
                qualification.cell
            ),
            Err(HdfsAccessFailure::Funding)
        );
        assert_eq!(
            require_qualification(
                &qualification,
                host.handle().id(),
                qualification.future,
                qualification.cell
            ),
            Ok(())
        );
    }
    #[test]
    fn hdfs_host_runtime_constructor_has_no_callback_installation_or_builder_escape() {
        let source = include_str!("runtime.rs");
        assert!(
            !source.contains(".on_"),
            "qualified constructor must not install Tokio callbacks"
        );
        assert!(
            !source.contains("-> Builder"),
            "callers must not receive a mutable builder"
        );
        let host = HdfsHostRuntime::new().unwrap();
        host.block_on(async {
            assert_eq!(tokio::spawn(async { 7 }).await.unwrap(), 7);
            assert!(host.block_on(async {}).is_err());
        })
        .unwrap();
    }
}
