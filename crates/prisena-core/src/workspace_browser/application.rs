//! Native application adapter. No Window/document identity is deserializable.
//! The shell supplies its actual caller; all source I/O runs outside this lock.
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use super::browser::{Command, EntryWitness, RecognitionWork, RootRegistration, StorageBrowser};
use super::contract::*;
use super::delivery::Receipts;
use super::driver::local::{LocalBudget, LocalDriver, LocalLimits};
use super::driver::s3::{
    S3Driver, S3Policy,
    access::{AccessLeaseSource, LeaseSource},
    transport::NativeHttp,
};
use super::policy::{
    LEASE_CONTROL_HEADER_BYTES, Policy, directory_epoch, encoded_size, failure, issue, next_id,
    refusal,
};
use super::scheduler::{Account, Reservation, RetirementWait, Scheduler};
use super::wire::*;
use crate::connection_registry::AccessLease;
#[cfg(feature = "host-test-support")]
pub mod host_test_support;
mod s3_source;
use s3_source::{MountCheck, MountFactory, MountFailure, MountedS3Source};
mod source;
pub use source::BrowserMountAccess;
mod wake;
use wake::WakeDriver;

/// Frozen at process startup. The renderer can read, never select, this path.
pub fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var_os("PRISENA_STORAGE_BROWSER_LEGACY").is_none()
            && std::env::var_os("PRISENA_STORAGE_BROWSER").is_some_and(|v| v == "1")
    })
}

pub fn unavailable(code: BrowserErrorCode) -> BrowserCommandRefusal {
    refusal(failure(code))
}

pub fn lease_revision(lease: &AccessLease) -> String {
    lease.remote_material().connection_revision
}

/// Native token captured before any await. It is not a wire type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserDocument(NativeOwner);

/// A Channel send consumes one event, without adding an application queue.
pub type BrowserEventSink = Arc<dyn Fn(BrowserEvent) -> bool + Send + Sync>;

pub struct BrowserPreparationPermit {
    _payment: Reservation,
    stop: BrowserPreparationStop,
}

#[derive(Clone)]
pub struct BrowserPreparationStop(Arc<std::sync::atomic::AtomicBool>);

impl BrowserPreparationStop {
    pub fn stop(&self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
}

impl BrowserPreparationPermit {
    pub fn stop_handle(&self) -> BrowserPreparationStop {
        self.stop.clone()
    }

    fn check(&self) -> Result<(), BrowserCommandRefusal> {
        if self.stop.0.load(std::sync::atomic::Ordering::Acquire) {
            Err(unavailable(BrowserErrorCode::Cancelled))
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub enum BrowserCommandKind {
    Observe,
    /// Only this native command derives ForegroundDirect/activation.
    Gesture,
    Advance,
    Release,
    Ack,
    Reset,
}

struct Runtime {
    scheduler: Scheduler,
    clock: Arc<dyn BrowserClock>,
}

impl Runtime {
    fn shared() -> Result<Arc<Self>, BrowserCommandRefusal> {
        static RUNTIME: OnceLock<Result<Arc<Runtime>, BrowserFailure>> = OnceLock::new();
        RUNTIME
            .get_or_init(|| {
                let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
                let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1)))?;
                Ok(Arc::new(Self {
                    scheduler: Scheduler::new(policy, clock.now()),
                    clock,
                }))
            })
            .clone()
            .map_err(refusal)
    }
}

enum Engine {
    Local(StorageBrowser<WakeDriver<LocalDriver>>),
    S3(StorageBrowser<WakeDriver<S3Driver<MountedS3Source>>>),
    /// One SSH connection per finite operation (WP10b).
    Sftp(StorageBrowser<WakeDriver<super::driver::sftp::SftpDriver<ApplicationSftpSource>>>),
    /// The same SFTP source over the WP10a scripted server, for tests.
    #[cfg(test)]
    SftpScripted(
        StorageBrowser<
            WakeDriver<
                super::driver::sftp::SftpDriver<
                    ApplicationSftpSource,
                    super::driver::sftp::tests_support::ScriptedTransport,
                >,
            >,
        >,
    ),
    /// One control connection per finite operation (WP11b).
    Ftps(StorageBrowser<WakeDriver<super::driver::ftp::FtpDriver<ApplicationFtpsSource>>>),
    Hdfs(
        StorageBrowser<
            WakeDriver<
                super::driver::hdfs::HdfsDriver<super::driver::hdfs::runtime::NativeRuntime>,
            >,
        >,
    ),
}

// Check the five actual production Engine selections in every compilation,
// including the non-test Host library. The allowance is the original fixed
// header share, before bounded copies or the 64KiB floor. Lease already owns
// Projection, so no second Projection term belongs in these assertions.
const _: () = {
    assert!(
        StorageBrowser::<WakeDriver<LocalDriver>>::fixed_control_header_bytes()
            <= LEASE_CONTROL_HEADER_BYTES
    );
    assert!(
        StorageBrowser::<WakeDriver<S3Driver<MountedS3Source>>>::fixed_control_header_bytes()
            <= LEASE_CONTROL_HEADER_BYTES
    );
    assert!(StorageBrowser::<WakeDriver<super::driver::sftp::SftpDriver<ApplicationSftpSource>>>::fixed_control_header_bytes() <= LEASE_CONTROL_HEADER_BYTES);
    assert!(StorageBrowser::<WakeDriver<super::driver::ftp::FtpDriver<ApplicationFtpsSource>>>::fixed_control_header_bytes() <= LEASE_CONTROL_HEADER_BYTES);
    assert!(
        StorageBrowser::<
            WakeDriver<
                super::driver::hdfs::HdfsDriver<super::driver::hdfs::runtime::NativeRuntime>,
            >,
        >::fixed_control_header_bytes()
            <= LEASE_CONTROL_HEADER_BYTES
    );
};

macro_rules! with_engine {
    ($engine:expr, $browser:ident, $body:expr) => {
        match $engine {
            Engine::Local($browser) => $body,
            Engine::S3($browser) => $body,
            Engine::Sftp($browser) => $body,
            #[cfg(test)]
            Engine::SftpScripted($browser) => $body,
            Engine::Ftps($browser) => $body,
            Engine::Hdfs($browser) => $body,
        }
    };
}

pub(crate) mod captured_open;
mod open;
pub use captured_open::{
    OpenCopyAuthorityStatus, OpenCopyBindingProbe, OpenCopyCancellation, OpenCopyEventSink,
    OpenCopyJob, captured_copy_binding_status,
};
mod recognition;
pub use open::{BrowserOpenSource, open_refusal_code};
// After `with_engine!`: macros are textually scoped.
mod ftps_source;
mod hdfs_source;
pub(crate) use hdfs_source::{BoundHdfsActivationSeed, HdfsSeedContext};
pub use hdfs_source::{HdfsRootActivationSeed, HdfsRootCheckReply, check_hdfs_mounted_root};
mod sftp_source;
use ftps_source::ApplicationFtpsSource;
pub use ftps_source::{FtpsRootCheckReport, check_ftps_mounted_root};
use sftp_source::ApplicationSftpSource;
pub use sftp_source::{SftpRootCheckReport, check_sftp_mounted_root};

struct Subscription {
    view: BrowserViewRef,
    sink: BrowserEventSink,
    intent: BrowserObserveRequest,
    _intent_payment: Reservation,
}

struct State {
    #[cfg(feature = "host-test-support")]
    copy_fixture: Option<host_test_support::CopyFixture>,
    owner: NativeOwner,
    live: bool,
    root: Option<BrowserRootId>,
    engine: Option<Engine>,
    engine_version: Option<u64>,
    mount: MountAuthorityEpoch,
    binding: Option<BindingRevision>,
    rebinding: bool,
    mount_activation: bool,
    hdfs_scope: Option<crate::connection_registry::hdfs_access::HdfsMountScope>,
    hdfs_prepared: Option<hdfs_source::activation::HdfsActivationPreparation>,
    hdfs_activation: Option<hdfs_source::activation::HdfsActivationContinuation>,
    hdfs_resume: Option<hdfs_source::activation::HdfsDocumentResume>,
    inner_sequence: u64,
    preparation_version: u64,
    receipts: Receipts,
    subscriptions: Vec<Subscription>,
    local_handle: Option<Arc<prisena_format_plugin_host::root_handle::RootHandle>>,
    recognizer: Option<recognition::Recognizer>,
    mounted_lease: Option<Arc<AccessLease>>,
    /// Registry Revision, Mount scope and the SFTP host-key or FTPS
    /// certificate trust epoch.
    configuration: Option<(String, crate::application_settings::MountedRootScopeV1, u64)>,
    /// An SFTP (WP10b) or FTPS (WP11b) Root's absolute server path: its
    /// rebinding registration keeps the locator and per-operation
    /// acquisition, and its rows offer no Open.
    remote_root: Option<Vec<u8>>,
    _control: Reservation,
}

/// One Window's native service, with the process-shared scheduler. The outer
/// receipt ledger survives Root/Driver replacement within a document. Inner
/// sequences belong to the replaced core; no replay can create a second lease.
pub struct ApplicationBrowser {
    runtime: Arc<Runtime>,
    state: Mutex<State>,
    initializing: tokio::sync::Mutex<()>,
    started: std::sync::atomic::AtomicBool,
    recognizing: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    recognition_hooks: Mutex<recognition::RecognitionHooks>,
    recognition_retry_at: std::sync::atomic::AtomicU64,
    wake: Arc<tokio::sync::Notify>,
    #[cfg(test)]
    pump_progress: tokio::sync::watch::Sender<PumpProgress>,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
struct PumpProgress {
    turns: usize,
    interval: Option<Duration>,
    exited: bool,
}

impl ApplicationBrowser {
    pub fn new() -> Result<Arc<Self>, BrowserCommandRefusal> {
        Self::with_runtime(Runtime::shared()?)
    }

    fn with_runtime(runtime: Arc<Runtime>) -> Result<Arc<Self>, BrowserCommandRefusal> {
        let owner = NativeOwner {
            window: OwnerId(next_id().map_err(refusal)?),
            document: OwnerDocumentEpoch(1),
        };
        let policy = runtime.scheduler.policy();
        let control = runtime
            .scheduler
            .reserve(
                control_account(&owner),
                LiveResources {
                    bytes: (policy.ipc.request_receipts.bytes as u64)
                        .checked_add(policy.projection.directories.bytes as u64)
                        .and_then(|bytes| bytes.checked_add(std::mem::size_of::<State>() as u64))
                        .ok_or_else(|| {
                            refusal(super::policy::limited(BrowserLimitReason::Bytes))
                        })?,
                    ..LiveResources::default()
                },
            )
            .map_err(refusal)?;
        Ok(Arc::new(Self {
            runtime,
            state: Mutex::new(State {
                #[cfg(feature = "host-test-support")]
                copy_fixture: None,
                owner,
                live: true,
                root: None,
                engine: None,
                engine_version: None,
                mount: MountAuthorityEpoch(0),
                binding: None,
                rebinding: false,
                mount_activation: false,
                hdfs_scope: None,
                hdfs_prepared: None,
                hdfs_activation: None,
                hdfs_resume: None,
                inner_sequence: 0,
                receipts: Receipts::new(policy.ipc),
                preparation_version: 0,
                subscriptions: Vec::new(),
                local_handle: None,
                recognizer: None,
                mounted_lease: None,
                configuration: None,
                remote_root: None,
                _control: control,
            }),
            initializing: tokio::sync::Mutex::new(()),
            started: std::sync::atomic::AtomicBool::new(false),
            recognizing: std::sync::atomic::AtomicBool::new(false),
            #[cfg(test)]
            recognition_hooks: Mutex::new(recognition::RecognitionHooks::default()),
            recognition_retry_at: std::sync::atomic::AtomicU64::new(0),
            wake: Arc::new(tokio::sync::Notify::new()),
            #[cfg(test)]
            pump_progress: tokio::sync::watch::channel(PumpProgress::default()).0,
        }))
    }

    pub fn document(&self) -> BrowserDocument {
        BrowserDocument(
            self.state
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .owner
                .clone(),
        )
    }

    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, std::sync::atomic::Ordering::AcqRel) {
            return;
        }
        let service = Arc::downgrade(self);
        let wake = self.wake.clone();
        let scheduler = self.runtime.scheduler.clone();
        let window = self.document().0.window;
        scheduler.register_wake(window, &wake);
        #[cfg(test)]
        let progress = self.pump_progress.clone();
        tokio::spawn(async move {
            loop {
                let browser = service
                    .upgrade()
                    .filter(|browser| browser.state.lock().unwrap_or_else(|p| p.into_inner()).live);
                let interval = if let Some(browser) = browser {
                    browser.pump();
                    if browser
                        .recognition_deadline()
                        .is_some_and(|due| due <= browser.runtime.clock.now())
                        && !browser
                            .recognizing
                            .swap(true, std::sync::atomic::Ordering::AcqRel)
                    {
                        let worker = browser.clone();
                        tokio::spawn(async move {
                            let progressed = worker.recognize_next().await;
                            let now = worker.runtime.clock.now();
                            worker.recognition_retry_at.store(
                                if progressed {
                                    now
                                } else {
                                    worker
                                        .candidate_deadline()
                                        .filter(|due| *due > now)
                                        .unwrap_or_else(|| {
                                            super::policy::after(
                                                now,
                                                super::policy::IDLE_PUMP_INTERVAL,
                                            )
                                        })
                                }
                                .0,
                                std::sync::atomic::Ordering::Release,
                            );
                            worker
                                .recognizing
                                .store(false, std::sync::atomic::Ordering::Release);
                            // Completion is visible before waking the next
                            // candidate, including failed/resource-blocked work.
                            worker.wake.notify_one();
                        });
                    }
                    Some(browser.pump_interval())
                } else {
                    scheduler.collect_retired();
                    match scheduler.retirement_wait(window) {
                        RetirementWait::Complete => break,
                        RetirementWait::Notification => None,
                        RetirementWait::Retry => Some(super::policy::IDLE_PUMP_INTERVAL),
                    }
                };
                #[cfg(test)]
                progress.send_modify(|state| {
                    state.turns += 1;
                    state.interval = interval;
                });
                tokio::task::yield_now().await;
                tokio::select! {
                    _ = wake.notified() => {},
                    _ = tokio::time::sleep(interval.unwrap_or_default()), if interval.is_some() => {}
                }
            }
            #[cfg(test)]
            progress.send_modify(|state| state.exited = true);
        });
    }

    pub fn replace_document(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let owner = state.owner.clone();
        if let Some(engine) = &mut state.engine {
            with_engine!(engine, browser, browser.retire_document(&owner));
        }
        state.engine = None;
        state.engine_version = None;
        state.preparation_version = state.preparation_version.saturating_add(1);
        state.subscriptions.clear();
        state.inner_sequence = 0;
        state.receipts = Receipts::new(self.runtime.scheduler.policy().ipc);
        match state
            .owner
            .document
            .0
            .checked_add(1)
            .filter(|n| *n <= MAX_BROWSER_SEQUENCE)
        {
            Some(epoch) => state.owner.document = OwnerDocumentEpoch(epoch),
            None => state.live = false,
        }
        // ADR-0235 D7: carry only an issued native Root owner (or its original
        // unconsumed Open Root seed), never an Engine-derived permission flag.
        hdfs_source::activation::retire_document(&mut state);
        drop(state);
        self.wake.notify_one();
    }

    pub fn close(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.live = false;
        Self::remove_inner(&mut state);
        drop(state);
        self.wake.notify_one();
    }

    pub fn fence(&self) {
        self.state.lock().unwrap_or_else(|p| p.into_inner()).live = false;
        self.wake.notify_one();
    }

    pub fn remove_root(&self, root: &str) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.root.as_ref().is_some_and(|id| id.0 == root) {
            Self::remove_inner(&mut state);
            drop(state);
            self.wake.notify_one();
        }
    }

    fn remove_inner(state: &mut State) {
        hdfs_source::activation::clear(state);
        #[cfg(feature = "host-test-support")]
        {
            state.copy_fixture = None;
        }
        state.preparation_version = state.preparation_version.saturating_add(1);
        if let (Some(engine), Some(root)) = (&mut state.engine, &state.root) {
            with_engine!(
                engine,
                browser,
                browser.remove_root(state.owner.window, root)
            );
        }
        // Core Drop transfers unjoined tasks and their payments to its reaper.
        state.engine = None;
        state.engine_version = None;
        state.root = None;
        state.local_handle = None;
        state.recognizer = None;
        state.mount_activation = false;
        state.mounted_lease = None;
        state.subscriptions.clear();
        state.binding = None;
        state.inner_sequence = 0;
        state.rebinding = false;
        state.configuration = None;
        state.remote_root = None;
    }

    pub fn needs_source(&self, document: &BrowserDocument, root: &str, gesture: bool) -> bool {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.live
            && state.owner == document.0
            && (!state.rebinding || gesture)
            && (state.engine.is_none()
                || state.engine_version != Some(state.preparation_version)
                || state.root.as_ref().is_none_or(|id| id.0 != root)
                || (state.rebinding && gesture))
    }

    pub fn acquisition_timeout(&self) -> Duration {
        self.runtime.scheduler.policy().slice.wall
    }

    pub fn reserve_preparation(
        &self,
        document: &BrowserDocument,
    ) -> Result<BrowserPreparationPermit, BrowserCommandRefusal> {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        current(&state, document)?;
        let payment = self
            .runtime
            .scheduler
            .reserve(
                control_account(&state.owner),
                LiveResources {
                    tasks: 1,
                    ..LiveResources::default()
                },
            )
            .map_err(refusal)?;
        Ok(BrowserPreparationPermit {
            _payment: payment,
            stop: BrowserPreparationStop(Arc::new(std::sync::atomic::AtomicBool::new(false))),
        })
    }

    pub fn preparation_version(&self) -> u64 {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .preparation_version
    }

    fn source_current(
        &self,
        document: &BrowserDocument,
        root: &str,
    ) -> Result<(), BrowserCommandRefusal> {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        current(&state, document)?;
        if state.root.as_ref().is_some_and(|id| id.0 == root) {
            Ok(())
        } else {
            Err(BrowserCommandRefusal::StaleDirectoryBinding)
        }
    }

    pub fn cancel_preparation(&self, document: &BrowserDocument, version: u64) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.owner == document.0
            && state.preparation_version == version
            && state.engine_version != Some(version)
        {
            state.preparation_version = state.preparation_version.saturating_add(1);
        }
    }

    pub fn pump_interval(&self) -> Duration {
        let now = self.runtime.clock.now();
        let deadline = {
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            state
                .engine
                .as_ref()
                .and_then(|engine| with_engine!(engine, browser, browser.next_deadline()))
        };
        let recognition = self.recognition_deadline();
        deadline
            .into_iter()
            .chain(recognition)
            .min()
            .map_or(super::policy::IDLE_PUMP_INTERVAL, |at| {
                Duration::from_millis(at.0.saturating_sub(now.0))
            })
            .min(super::policy::MAX_PUMP_SLEEP)
    }

    fn recognition_deadline(&self) -> Option<Tick> {
        if self.recognizing.load(std::sync::atomic::Ordering::Acquire) {
            return None;
        }
        self.candidate_deadline().map(|due| {
            due.max(Tick(
                self.recognition_retry_at
                    .load(std::sync::atomic::Ordering::Acquire),
            ))
        })
    }

    fn candidate_deadline(&self) -> Option<Tick> {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.recognizer.as_ref()?;
        let engine = state.engine.as_ref()?;
        state
            .subscriptions
            .iter()
            .filter_map(|s| {
                with_engine!(
                    engine,
                    browser,
                    browser.recognition_deadline(&state.owner, &s.view)
                )
            })
            .min()
    }

    pub fn select_root(
        &self,
        document: &BrowserDocument,
        root: &str,
    ) -> Result<(), BrowserCommandRefusal> {
        BrowserRootId(root.to_owned()).validate()?;
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        current(&state, document)?;
        if state.root.as_ref().is_none_or(|id| id.0 != root) {
            Self::remove_inner(&mut state);
            state.root = Some(BrowserRootId(root.to_owned()));
            drop(state);
            self.wake.notify_one();
        }
        Ok(())
    }

    /// Check size, shape and replay before a facade can start source preparation.
    pub fn preflight(
        &self,
        document: &BrowserDocument,
        kind: BrowserCommandKind,
        payload: &serde_json::Value,
    ) -> Result<Option<BrowserCommandReceipt>, BrowserCommandRefusal> {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        current(&state, document)?;
        encoded_size(
            &(kind, payload),
            self.runtime.scheduler.policy().ipc.request_payload_bytes,
        )
        .map_err(refusal)?;
        let command = decode_command(kind, payload)?;
        let sequence = match command {
            Command::Observe(r) => r.request_sequence,
            Command::Advance(r) => r.request_sequence,
            Command::Ack(r) => r.request_sequence,
            Command::Release(r) => r.request_sequence,
            Command::Reset(r) => r.request_sequence,
        };
        let bytes = serde_json::to_vec(&(kind, payload))
            .map_err(|_| BrowserCommandRefusal::InvalidRequest)?;
        state.receipts.check(sequence, &bytes)
    }

    /// Only a root already authorized by the native workspace registry reaches
    /// here. A concurrent close/reload invalidates publication after the await.
    #[cfg(test)]
    pub async fn install_local(
        &self,
        document: &BrowserDocument,
        root: &str,
        path: std::path::PathBuf,
        version: u64,
    ) -> Result<(), BrowserCommandRefusal> {
        let (handle, volume) = tokio::task::spawn_blocking(move || {
            let handle = prisena_format_plugin_host::root_handle::RootHandle::open(&path)?;
            let volume = handle.open_directory(std::path::Path::new(""))?.volume();
            Ok::<_, std::io::Error>((handle, volume))
        })
        .await
        .map_err(|_| unavailable(BrowserErrorCode::UnknownCause))?
        .map_err(|_| unavailable(BrowserErrorCode::UnsupportedPath))?;
        self.install_local_handle(document, root, handle, volume, version)
    }

    fn install_local_handle(
        &self,
        document: &BrowserDocument,
        root: &str,
        handle: Arc<prisena_format_plugin_host::root_handle::RootHandle>,
        volume: prisena_format_plugin_host::root_handle::VolumeFacts,
        version: u64,
    ) -> Result<(), BrowserCommandRefusal> {
        self.source_current(document, root)?;
        if !self.needs_source(document, root, false) {
            return Ok(());
        }
        let policy = self.runtime.scheduler.policy();
        let mount = MountAuthorityEpoch(next_id().map_err(refusal)?);
        let root_id = BrowserRootId(root.to_owned());
        let account = Account::observation(
            &DirectoryBinding {
                owner: document.0.clone(),
                root: root_id.clone(),
                mount_epoch: mount,
                directory_epoch: directory_epoch().map_err(refusal)?,
                locator: Vec::new(),
                expected_identity: None,
            },
            None,
        );
        let resources = LiveResources {
            bytes: policy.projection.directories.bytes as u64,
            file_descriptors: 1,
            ..LiveResources::default()
        };
        if !handle.has_owner() {
            let payment = self
                .runtime
                .scheduler
                .reserve(account, resources)
                .map_err(refusal)?;
            handle.retain_owner(Arc::new(payment));
        }
        let budget = LocalBudget::new(policy.scheduler.per_root);
        let mut driver = LocalDriver::from_handle(
            handle,
            volume,
            document.0.clone(),
            root_id.clone(),
            mount,
            LocalLimits::proposed_v1(&policy),
            budget,
            Arc::new(directory_epoch),
            self.runtime.clock.clone(),
        )
        .map_err(refusal)?;
        driver.enable_sync(self.runtime.scheduler.clone(), self.wake.clone());
        let driver = Arc::new(driver);
        let handle = driver.root_handle();
        let mut browser = StorageBrowser::with_scheduler(
            Arc::new(WakeDriver {
                driver,
                wake: self.wake.clone(),
            }),
            self.runtime.clock.clone(),
            self.runtime.scheduler.clone(),
        )
        .map_err(refusal)?;
        browser.set_wake(self.wake.clone());
        browser
            .register_owner(document.0.clone())
            .map_err(refusal)?;
        let mut local_registration = registration(document, root_id.clone(), mount, None);
        local_registration.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
        browser.register_root(local_registration).map_err(refusal)?;
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        current(&state, document)?;
        if state.preparation_version != version {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        if state.root.as_ref() != Some(&root_id) {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        if state.root.as_ref().is_some_and(|id| id == &root_id)
            && let Some(previous) = &state.local_handle
            && previous.identity() != handle.identity()
        {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        state.root = Some(root_id);
        state.mount = mount;
        state.local_handle = Some(handle);
        state.engine = Some(Engine::Local(browser));
        state.engine_version = Some(version);
        state.binding = None;
        state.inner_sequence = 0;
        Ok(())
    }

    pub fn mounted_lease(
        &self,
        document: &BrowserDocument,
        root: &str,
    ) -> Option<Arc<AccessLease>> {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        (state.owner == document.0
            && !state.rebinding
            && state.root.as_ref().is_some_and(|id| id.0 == root))
        .then(|| state.mounted_lease.clone())
        .flatten()
    }

    #[cfg(test)]
    pub fn install_s3(
        &self,
        document: &BrowserDocument,
        root: &str,
        lease: Arc<AccessLease>,
        version: u64,
    ) -> Result<String, BrowserCommandRefusal> {
        // WP7 fixtures retain their explicit mounted-generation mode. Native
        // always supplies an original-Binding resolver and selects D2.
        self.install_s3_checked(document, root, lease, version, None, None)
    }

    fn install_s3_checked(
        &self,
        document: &BrowserDocument,
        root: &str,
        lease: Arc<AccessLease>,
        version: u64,
        check: Option<MountCheck>,
        reacquire: Option<super::driver::s3::access::ReacquireLease>,
    ) -> Result<String, BrowserCommandRefusal> {
        let material = lease.remote_material();
        let binding = BindingRevision {
            connection: material.connection_id.clone(),
            revision: material.connection_revision.clone(),
            binding: material.credential_binding_id.clone(),
            endpoint: material.mount_id.clone(),
            trust_epoch: 1,
        };
        let mount = MountAuthorityEpoch(next_id().map_err(refusal)?);
        let root = BrowserRootId(root.to_owned());
        let directory = DirectoryBinding {
            owner: document.0.clone(),
            root: root.clone(),
            mount_epoch: mount,
            directory_epoch: directory_epoch().map_err(refusal)?,
            locator: Vec::new(),
            expected_identity: None,
        };
        let prefix = if material.prefix.is_empty() || material.prefix.ends_with('/') {
            material.prefix.clone()
        } else {
            format!("{}/", material.prefix)
        };
        let display_path = format!("s3://{}/{}", material.bucket, prefix);
        let endpoint = if material.bucket.ends_with("--x-s3") {
            EndpointKind::S3DirectoryBucket
        } else if matches!(
            material.endpoint,
            crate::application_settings::ConnectionEndpoint::AwsRegional { .. }
        ) {
            EndpointKind::S3GeneralBucket
        } else {
            EndpointKind::S3Compatible
        };
        let factory: MountFactory = Arc::new({
            let lease = lease.clone();
            move || {
                let lease = lease.clone();
                Box::pin(async move { Ok(lease) })
            }
        });
        self.install_s3_factory(
            document,
            directory,
            binding,
            endpoint,
            prefix.into_bytes(),
            factory,
            Some(lease),
            version,
            check,
            reacquire,
            false,
        )?;
        Ok(display_path)
    }

    #[allow(clippy::too_many_arguments)]
    fn install_s3_factory(
        &self,
        document: &BrowserDocument,
        directory: DirectoryBinding,
        binding: BindingRevision,
        endpoint: EndpointKind,
        prefix: Vec<u8>,
        factory: MountFactory,
        lease: Option<Arc<AccessLease>>,
        version: u64,
        check: Option<MountCheck>,
        reacquire: Option<super::driver::s3::access::ReacquireLease>,
        initial_is_fresh: bool,
    ) -> Result<(), BrowserCommandRefusal> {
        let policy = self.runtime.scheduler.policy();
        let root = directory.root.clone();
        let mount = directory.mount_epoch;
        let scheduler = self.runtime.scheduler.clone();
        let account = Account::observation(&directory, Some(&binding));
        // Pre-reserve the Root's idle capacity before enqueueing operations.
        // Otherwise full operation quotes could consume every Root FD/socket
        // slot before the lazy pool can reserve its own. This creates no I/O.
        let pool_payment = scheduler
            .reserve(
                account.clone(),
                LiveResources {
                    // D8 value (adopted 2026-10-31): the WP5 single keep-alive baseline, bounded by
                    // for_browser's one-idle-connection client configuration.
                    sockets: 1,
                    file_descriptors: 1,
                    ..LiveResources::default()
                },
            )
            .map_err(refusal)?;
        let source = MountedS3Source {
            binding: binding.clone(),
            endpoint,
            prefix,
            factory,
            check,
            reacquire,
            initial_is_fresh,
            pool_reserve: Arc::new(move || {
                Ok(Box::new(pool_payment.clone()) as Box<dyn RetainedOwnership>)
            }),
            clock: self.runtime.clock.clone(),
            policy,
            ready: tokio::sync::OnceCell::new(),
        };
        let acquisition = source.acquisition();
        let automatic = source.reacquire.is_some();
        let driver = S3Driver::new(
            source,
            NativeHttp,
            directory,
            S3Policy::from_policy(&policy, CapabilityEpoch(0)).map_err(refusal)?,
            self.runtime.clock.clone(),
            Arc::new(move |bytes| {
                scheduler
                    .reserve(
                        account.clone(),
                        LiveResources {
                            bytes,
                            ..LiveResources::default()
                        },
                    )
                    .map(|payment| Box::new(payment) as Box<dyn RetainedOwnership>)
            }),
        )
        .map_err(refusal)?
        .share_endpoint_health({
            let scheduler = self.runtime.scheduler.clone();
            Arc::new(move |bytes| {
                scheduler
                    .reserve_shared_memory(bytes)
                    .map(|payment| Box::new(payment) as Box<dyn RetainedOwnership>)
            })
        })
        .map_err(refusal)?;
        let mut browser = StorageBrowser::with_scheduler(
            Arc::new(WakeDriver {
                driver: Arc::new(driver),
                wake: self.wake.clone(),
            }),
            self.runtime.clock.clone(),
            self.runtime.scheduler.clone(),
        )
        .map_err(refusal)?;
        browser.set_wake(self.wake.clone());
        browser
            .register_owner(document.0.clone())
            .map_err(refusal)?;
        let mut root_registration =
            registration(document, root.clone(), mount, Some(binding.clone()));
        root_registration.acquisition = acquisition;
        if automatic {
            root_registration.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
        }
        browser.register_root(root_registration).map_err(refusal)?;
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        current(&state, document)?;
        if state.preparation_version != version {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        if state.root.as_ref() != Some(&root) {
            return Err(BrowserCommandRefusal::StaleDirectoryBinding);
        }
        state.engine = Some(Engine::S3(browser));
        state.engine_version = Some(version);
        state.root = Some(root);
        state.mount = mount;
        state.binding = Some(binding);
        state.mounted_lease = lease;
        state.rebinding = false;
        state.subscriptions.clear();
        state.inner_sequence = 0;
        state.remote_root = None;
        Ok(())
    }

    /// Registry notification only fences browsing. No credential acquisition,
    /// Session revocation, or source I/O is performed by this transition.
    pub fn configuration_changed(&self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        Self::configuration_changed_state(&mut state);
        self.wake.notify_one();
    }

    fn configuration_changed_state(state: &mut State) {
        hdfs_source::activation::clear(state);
        if state.rebinding {
            return;
        }
        let Some(root) = state.root.clone() else {
            return;
        };
        let document = BrowserDocument(state.owner.clone());
        let Ok(id) = next_id() else {
            state.live = false;
            return;
        };
        let mount = MountAuthorityEpoch(id);
        let mut registration = registration(&document, root.clone(), mount, state.binding.clone());
        if let Some(locator) = &state.remote_root {
            // The fenced SFTP Root keeps its path; it never had a mounted lease.
            registration.locator = locator.clone();
            registration.acquisition = BrowserLeaseAcquisition::FreshPerOperation;
        }
        if let Some(engine) = &mut state.engine
            && let Err(error) = with_engine!(engine, browser, browser.rebind_root(registration))
        {
            with_engine!(
                engine,
                browser,
                browser.suspend_root(document.0.window, &root, error)
            );
        }
        state.mount = mount;
        state.rebinding = true;
        state.preparation_version = state.preparation_version.saturating_add(1);
    }

    pub fn registry_unavailable(&self, root: &str) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if !state.root.as_ref().is_some_and(|id| id.0 == root) {
            return;
        }
        hdfs_source::activation::clear(&mut state);
        let owner = state.owner.clone();
        if let Some(engine) = &mut state.engine {
            with_engine!(
                engine,
                browser,
                browser.suspend_root(
                    owner.window,
                    &BrowserRootId(root.to_owned()),
                    failure(BrowserErrorCode::UnknownCause)
                )
            );
        }
        state.rebinding = true;
        state.preparation_version = state.preparation_version.saturating_add(1);
        self.wake.notify_one();
    }

    /// `trust_epoch` is the SFTP host-key trust epoch (0 elsewhere): a
    /// confirmed or replaced key is a configuration change (D4).
    pub fn registry_configuration(
        &self,
        revision: String,
        scope: crate::application_settings::MountedRootScopeV1,
        trust_epoch: u64,
    ) {
        let changed = {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            let next = (revision, scope, trust_epoch);
            let changed = state.configuration.as_ref().is_some_and(|old| old != &next);
            state.configuration = Some(next);
            changed
        };
        if changed {
            self.configuration_changed();
        }
    }

    pub fn revoke_revision(&self, revision: &str) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state
            .binding
            .as_ref()
            .is_some_and(|binding| binding.revision == revision)
        {
            hdfs_source::activation::clear(&mut state);
        }
        if let Some(binding) = state.binding.clone().filter(|b| b.revision == revision)
            && let Some(engine) = &mut state.engine
        {
            with_engine!(engine, browser, browser.revoke(&binding));
        }
        self.wake.notify_one();
    }

    pub fn command_deferred(
        &self,
        document: &BrowserDocument,
        kind: BrowserCommandKind,
        payload: &serde_json::Value,
        sink: Option<BrowserEventSink>,
        preparation: Result<(), BrowserCommandRefusal>,
    ) -> BrowserCommandReceipt {
        self.command_inner(document, kind, payload, sink, preparation, true)
    }
    pub fn command(
        &self,
        document: &BrowserDocument,
        kind: BrowserCommandKind,
        payload: &serde_json::Value,
        sink: Option<BrowserEventSink>,
        preparation: Result<(), BrowserCommandRefusal>,
    ) -> BrowserCommandReceipt {
        self.command_inner(document, kind, payload, sink, preparation, false)
    }
    pub fn confirm_receipt(
        &self,
        document: &BrowserDocument,
        view: &BrowserViewRef,
    ) -> Result<(), BrowserCommandRefusal> {
        view.validate()?;
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        current(&state, document)?;
        let engine = state
            .engine
            .as_mut()
            .ok_or(BrowserCommandRefusal::UnknownLease)?;
        with_engine!(
            engine,
            browser,
            browser.receipt_delivered(&document.0, view)
        )?;
        self.wake.notify_one();
        Ok(())
    }

    fn command_inner(
        &self,
        document: &BrowserDocument,
        kind: BrowserCommandKind,
        payload: &serde_json::Value,
        sink: Option<BrowserEventSink>,
        preparation: Result<(), BrowserCommandRefusal>,
        defer: bool,
    ) -> BrowserCommandReceipt {
        self.wake.notify_one();
        let sequence = payload
            .get("requestSequence")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let result = (|| {
            current(&state, document)?;
            if sequence > MAX_BROWSER_SEQUENCE {
                return Err(BrowserCommandRefusal::SequenceExhausted);
            }
            encoded_size(
                &(kind, payload),
                self.runtime.scheduler.policy().ipc.request_payload_bytes,
            )
            .map_err(refusal)?;
            let bytes = serde_json::to_vec(&(kind, payload))
                .map_err(|_| BrowserCommandRefusal::InvalidRequest)?;
            if let Some(receipt) = state.receipts.check(sequence, &bytes)? {
                return Ok(receipt);
            }
            let outcome = (|| {
                let mut command = decode_command(kind, payload)?;
                preparation?;
                let first_root = matches!(&command, Command::Observe(r) if r.existing.is_none() && matches!(r.directory, BrowserDirectoryRef::Root));
                let mounting = state.mount_activation && first_root && hdfs_source::activation::can_mount(&state);
                let resuming = first_root && hdfs_source::activation::can_resume(&state);
                if mounting && let Command::Observe(request) = &mut command {
                    request.interest = BrowserInterest::ForegroundDirect;
                    request.activation = BrowserActivationIntent::ActivateForBrowsing;
                }
                if resuming && let Command::Observe(request) = &mut command {
                    request.interest = BrowserInterest::ForegroundDirect;
                    request.activation = BrowserActivationIntent::PreserveActivation;
                }
                if matches!(
                    kind,
                    BrowserCommandKind::Gesture | BrowserCommandKind::Advance
                ) || mounting || resuming {
                    self.runtime
                        .scheduler
                        .admit_rate(
                            &control_account(&state.owner),
                            BrowserInterest::ForegroundDirect,
                            false,
                            self.runtime.clock.now(),
                        )
                        .map_err(refusal)?;
                }
                if let Command::Observe(request) = &mut command {
                    if request.activation == BrowserActivationIntent::ActivateForBrowsing
                        && let Some(Engine::Local(browser)) = &state.engine
                        && browser.driver().driver.sync().is_some_and(|sync| sync.polling_reason().is_some())
                        && request.freshness == BrowserFreshnessDemand::CachedAllowed
                    {
                        // A native activation retries Local tracking in paid
                        // prepare, even when this view already has cached rows.
                        request.freshness = BrowserFreshnessDemand::ExplicitRetry;
                    }
                    if request.existing.is_none()
                        && state.subscriptions.len()
                            >= self.runtime.scheduler.policy().projection.directories.count
                    {
                        return Err(BrowserCommandRefusal::Unavailable {
                            issue: issue(super::policy::limited(
                                BrowserLimitReason::DirectoryCapacity,
                            )),
                        });
                    }
                    if request.existing.is_none() && sink.is_none() {
                        return Err(BrowserCommandRefusal::InvalidRequest);
                    }
                    if defer && request.existing.is_none() && let Some(engine) = &state.engine {
                        with_engine!(engine, browser, browser.admit_unconfirmed(&document.0))?;
                    }
                }
                let mut retained = if let Command::Observe(request) = &command {
                    Some(self.retain_intent(&state, request)?)
                } else { None };
                let advance = if let Command::Advance(request) = &command { Some(request.clone()) } else { None };
                let promotion = if let Some(request) = &advance {
                    state.subscriptions.iter().find(|s| s.view == request.view)
                        .map(|subscription| self.retain_intent(&state, &subscription.intent)).transpose()?
                } else { None };
                if promotion.is_some() && state.inner_sequence.checked_add(3).is_none_or(|n| n > MAX_BROWSER_SEQUENCE) {
                    return Err(BrowserCommandRefusal::SequenceExhausted);
                }
                let mut outcome = run_core_command(&mut state, command)?;
                if let (Some(request), Some((mut intent, payment))) = (advance, promotion) {
                    let retry = matches!(&outcome, BrowserReceiptOutcome::Refused { refusal: BrowserCommandRefusal::Unavailable { issue } } if issue.code == BrowserErrorCode::Unauthorized);
                    if retry || matches!(outcome, BrowserReceiptOutcome::Advanced { .. }) {
                        // Validate/consume navigation in the core first. Cached
                        // advances also promote interest for a deferred Slice.
                        // An invalid cursor never initiates discovery here.
                        intent.existing = Some(request.view.clone());
                        intent.directory = BrowserDirectoryRef::ExistingObservation;
                        intent.interest = BrowserInterest::ForegroundDirect;
                        intent.activation = BrowserActivationIntent::PreserveActivation;
                        intent.freshness = BrowserFreshnessDemand::CachedAllowed;
                        let promoted = run_core_command(&mut state, Command::Observe(Box::new(intent)))?;
                        if matches!(promoted, BrowserReceiptOutcome::Observed { .. })
                            && let Some(subscription) = state.subscriptions.iter_mut().find(|s| s.view == request.view)
                        {
                            subscription.intent.interest = BrowserInterest::ForegroundDirect;
                        }
                        if retry {
                            outcome = if matches!(promoted, BrowserReceiptOutcome::Observed { .. }) {
                                run_core_command(&mut state, Command::Advance(request))?
                            } else { promoted };
                        }
                        // An accepted advance stays accepted even if a pin
                        // update is refused: its cursor was already consumed.
                    }
                    drop(payment);
                }
                if let BrowserReceiptOutcome::Observed { view } = &outcome {
                    if mounting { state.mount_activation = false; }
                    hdfs_source::activation::accepted(&mut state,
                        mounting || matches!(kind, BrowserCommandKind::Gesture), resuming);
                    let (intent, payment) = retained.take().ok_or(BrowserCommandRefusal::InvalidRequest)?;
                    if intent.activation == BrowserActivationIntent::ActivateForBrowsing
                        && let Some(Engine::Local(browser)) = &state.engine
                        && let Some(sync) = browser.driver().driver.sync()
                    {
                        sync.activate();
                    }
                    if let Some(subscription) = state
                        .subscriptions
                        .iter_mut()
                        .find(|s| s.view.lease == view.lease)
                    {
                        subscription.view = view.clone();
                        subscription.intent = intent;
                        subscription._intent_payment = payment;
                    } else if let Some(sink) = sink {
                        if defer && let Some(engine) = &mut state.engine {
                            with_engine!(engine, browser, browser.defer_until_receipt(&document.0, view))?;
                        }
                        state.subscriptions.push(Subscription {
                            view: view.clone(),
                            sink,
                            intent,
                            _intent_payment: payment,
                        });
                    }
                }
                if let BrowserReceiptOutcome::ResetAccepted { view } = &outcome
                    && let Some(subscription) = state
                        .subscriptions
                        .iter_mut()
                        .find(|s| s.view.lease == view.lease)
                {
                    subscription.view = view.clone();
                }
                if outcome == BrowserReceiptOutcome::Released
                    && let Some(lease) = payload
                        .pointer("/view/lease")
                        .and_then(serde_json::Value::as_str)
                {
                    state.subscriptions.retain(|s| s.view.lease.0 != lease);
                }
                Ok(outcome)
            })()
            .unwrap_or_else(|refusal| BrowserReceiptOutcome::Refused { refusal });
            let receipt = BrowserCommandReceipt::for_request(sequence, outcome);
            state.receipts.record(sequence, bytes, receipt.clone());
            Ok(receipt)
        })();
        // The early notification may be consumed before this state lock is
        // acquired. Publish a wake after applying the command/receipt, too.
        self.wake.notify_one();
        result.unwrap_or_else(|refusal| {
            BrowserCommandReceipt::for_request(sequence, BrowserReceiptOutcome::Refused { refusal })
        })
    }

    fn retain_intent(
        &self,
        state: &State,
        request: &BrowserObserveRequest,
    ) -> Result<(BrowserObserveRequest, Reservation), BrowserCommandRefusal> {
        // Encoding covers every cloned string; Vec element headers are separate.
        let bytes = encoded_size(
            request,
            self.runtime.scheduler.policy().ipc.request_payload_bytes,
        )
        .map_err(refusal)?
        .checked_add(std::mem::size_of::<BrowserObserveRequest>())
        .and_then(|n| {
            n.checked_add(
                (request.pins.selected.len() + request.pins.expanded.len())
                    * std::mem::size_of::<BrowserDisplayId>(),
            )
        })
        .ok_or_else(|| refusal(super::policy::limited(BrowserLimitReason::Bytes)))?;
        let account = Account {
            owner: state.owner.clone(),
            root: request.root.clone(),
            pass: None,
            connection: state
                .binding
                .as_ref()
                .map_or_else(|| request.root.0.clone(), |b| b.connection.clone()),
            endpoint: state
                .binding
                .as_ref()
                .map_or_else(|| request.root.0.clone(), |b| b.endpoint.clone()),
            binding: state
                .binding
                .as_ref()
                .map_or_else(|| request.root.0.clone(), |b| b.binding.clone()),
            local: state.binding.is_none(),
        };
        let payment = self
            .runtime
            .scheduler
            .reserve(
                account,
                LiveResources {
                    bytes: bytes as u64,
                    ..LiveResources::default()
                },
            )
            .map_err(refusal)?;
        Ok((request.clone(), payment))
    }

    /// A bounded native pump, never a WebView polling loop. Sending one event
    /// at a time keeps serialization inside the core's pre-reserved envelope.
    pub fn pump(&self) {
        self.runtime.scheduler.collect_retired();
        let count = self.runtime.scheduler.policy().projection.directories.count;
        for index in 0..count {
            let delivery = {
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                if !state.live {
                    return;
                }
                if index == 0
                    && let Some(engine) = &mut state.engine
                {
                    if let Engine::Local(browser) = engine
                        && let Some(sync) = browser.driver().driver.sync().cloned()
                    {
                        if let Some(batch) = sync.drain() {
                            for hint in batch.hints {
                                if let ChangeHint::Subtree(hint) = hint {
                                    let _ = browser.local_hint(&hint, sync.bounds());
                                }
                            }
                        }
                        if let Some(hint) = sync.fallback_hint() {
                            let _ = browser.local_hint(&hint, sync.bounds());
                        }
                        // After the hand-off: a started watch stops withholding
                        // tracking only once its re-baseline is in this core.
                        let (reason, baseline_pending) = sync.tracking();
                        browser.set_local_tracking(
                            reason,
                            baseline_pending,
                            sync.calibration_tracking(),
                        );
                    }
                    let _ = with_engine!(engine, browser, browser.poll());
                    if let Engine::Local(browser) = engine
                        && browser.take_hint_flush()
                        && let Some(sync) = browser.driver().driver.sync()
                    {
                        sync.flush();
                    }
                }
                let State {
                    subscriptions,
                    engine,
                    owner,
                    ..
                } = &mut *state;
                subscriptions.retain(|s| {
                    engine.as_ref().is_some_and(|engine| {
                        !matches!(
                            with_engine!(engine, browser, browser.view(owner, &s.view)),
                            Err(BrowserCommandRefusal::UnknownLease
                                | BrowserCommandRefusal::ExpiredLease)
                        )
                    })
                });
                let Some(subscription) = state.subscriptions.get(index) else {
                    break;
                };
                let view = subscription.view.clone();
                let sink = subscription.sink.clone();
                let owner = state.owner.clone();
                state
                    .engine
                    .as_mut()
                    .and_then(|engine| {
                        with_engine!(engine, browser, browser.next_event(&owner, &view))
                            .ok()
                            .flatten()
                    })
                    .map(|event| (sink, event))
            };
            if let Some((sink, event)) = delivery {
                let _ = sink(event);
                // One coalesced next turn drains the remaining bounded events.
                // An idle turn emits no wake; the loop yields between turns.
                self.wake.notify_one();
            }
        }
    }
}

fn current(state: &State, document: &BrowserDocument) -> Result<(), BrowserCommandRefusal> {
    if state.live && state.owner == document.0 {
        Ok(())
    } else {
        Err(BrowserCommandRefusal::OwnerEpochGone)
    }
}

fn run_core_command(
    state: &mut State,
    mut command: Command,
) -> Result<BrowserReceiptOutcome, BrowserCommandRefusal> {
    let engine = state
        .engine
        .as_mut()
        .ok_or_else(|| unavailable(BrowserErrorCode::UnsupportedPath))?;
    let next = state
        .inner_sequence
        .checked_add(1)
        .filter(|n| *n <= MAX_BROWSER_SEQUENCE)
        .ok_or(BrowserCommandRefusal::SequenceExhausted)?;
    resequence(&mut command, next);
    let receipt = with_engine!(engine, browser, browser.command(&state.owner, command));
    if with_engine!(engine, browser, browser.last_recorded_request(&state.owner)) == Some(next) {
        state.inner_sequence = next;
    }
    match receipt {
        BrowserCommandReceipt::Sequenced { outcome, .. } => Ok(outcome),
        BrowserCommandReceipt::SequenceExhausted {} => {
            Err(BrowserCommandRefusal::SequenceExhausted)
        }
    }
}

fn control_account(owner: &NativeOwner) -> Account {
    let key = format!("application-browser-{}", owner.window.0);
    Account {
        owner: owner.clone(),
        root: BrowserRootId(key.clone()),
        pass: None,
        connection: key.clone(),
        endpoint: key.clone(),
        binding: key,
        local: false,
    }
}

fn registration(
    document: &BrowserDocument,
    root: BrowserRootId,
    mount_epoch: MountAuthorityEpoch,
    binding: Option<BindingRevision>,
) -> RootRegistration {
    let acquisition = if binding.is_some() {
        BrowserLeaseAcquisition::MountedRootGeneration
    } else {
        BrowserLeaseAcquisition::NoCredential
    };
    RootRegistration {
        window: document.0.window,
        root,
        mount_epoch,
        locator: Vec::new(),
        binding,
        acquisition,
        calibration: BrowserCalibrationMode::ExplicitAndManualOnly,
        activated: true,
    }
}

fn decode_command(
    kind: BrowserCommandKind,
    payload: &serde_json::Value,
) -> Result<Command, BrowserCommandRefusal> {
    use serde::Deserialize;
    let invalid = |_| BrowserCommandRefusal::InvalidRequest;
    Ok(match kind {
        BrowserCommandKind::Observe | BrowserCommandKind::Gesture => {
            let mut request = BrowserObserveRequest::deserialize(payload).map_err(invalid)?;
            request.validate()?;
            // A non-gesture Observe selects only the visible or expanded
            // class: the foreground class is a gesture's, and the two
            // background classes carry Local rescan and recognition budgets
            // above the visible rate (WP-P review F5).
            if matches!(kind, BrowserCommandKind::Gesture) {
                request.interest = BrowserInterest::ForegroundDirect;
                request.activation = BrowserActivationIntent::ActivateForBrowsing;
            } else if !matches!(
                request.interest,
                BrowserInterest::VisibleDirectory | BrowserInterest::ExpandedDirectory
            ) || request.activation == BrowserActivationIntent::ActivateForBrowsing
                || request.freshness != BrowserFreshnessDemand::CachedAllowed
            {
                return Err(BrowserCommandRefusal::InvalidRequest);
            }
            Command::Observe(Box::new(request))
        }
        BrowserCommandKind::Advance => {
            let r = BrowserAdvanceRequest::deserialize(payload).map_err(invalid)?;
            r.validate()?;
            Command::Advance(r)
        }
        BrowserCommandKind::Release => {
            let r = BrowserReleaseRequest::deserialize(payload).map_err(invalid)?;
            r.validate()?;
            Command::Release(r)
        }
        BrowserCommandKind::Ack => {
            let r = BrowserAckRequest::deserialize(payload).map_err(invalid)?;
            r.validate()?;
            Command::Ack(r)
        }
        BrowserCommandKind::Reset => {
            let r = BrowserResetRequest::deserialize(payload).map_err(invalid)?;
            r.validate()?;
            Command::Reset(r)
        }
    })
}

fn resequence(command: &mut Command, sequence: u64) {
    match command {
        Command::Observe(r) => r.request_sequence = sequence,
        Command::Advance(r) => r.request_sequence = sequence,
        Command::Release(r) => r.request_sequence = sequence,
        Command::Ack(r) => r.request_sequence = sequence,
        Command::Reset(r) => r.request_sequence = sequence,
    }
}

#[cfg(test)]
mod local_sync_tests;
#[cfg(test)]
mod migration_tests;
#[cfg(test)]
mod tests;
