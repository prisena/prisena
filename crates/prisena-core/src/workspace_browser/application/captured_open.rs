//! Host-owned pre-submission Open Copy stage (ADR-0242). No body parser,
//! renderer authority, credential cache or remote range broker lives here.
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

use crate::captured_copy::*;
use crate::connection_registry::{ConnectionProjection, MountedRootProjection};
use crate::host_api::{FormatJobEvent, FormatJobProgressState};
use crate::source_authority::DelegatedSource;
use crate::workspace_browser::contract::*;
use crate::workspace_browser::policy::{captured_copy as policy, next_id};
use crate::workspace_browser::scheduler::Account;
use crate::{SelectedHostError, SelectedHostErrorCode};

use super::{BrowserMountAccess, Engine, Runtime, State};
use crate::workspace_browser::browser::EntryWitness;
use crate::workspace_browser::wire::{BrowserCommandRefusal, BrowserEntryKind, BrowserErrorCode};

pub(super) fn seed(
    state: &State,
    entry: &EntryWitness,
    runtime: &Runtime,
) -> Result<CaptureSeed, BrowserCommandRefusal> {
    #[cfg(feature = "host-test-support")]
    if let Some(fixture) = &state.copy_fixture {
        return fixture.seed(state, entry);
    }
    let binding = state
        .binding
        .clone()
        .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
    if binding.trust_epoch == 0 {
        return Err(super::unavailable(BrowserErrorCode::TrustChanged));
    }
    if entry.native.kind != BrowserEntryKind::File {
        return Err(super::unavailable(BrowserErrorCode::UnsupportedPath));
    }
    let mount = state
        .remote_root
        .as_deref()
        .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
    let absolute = entry.locator.bytes();
    let relative = if mount == b"/" {
        absolute.strip_prefix(b"/")
    } else {
        absolute
            .strip_prefix(mount)
            .and_then(|rest| rest.strip_prefix(b"/"))
    }
    .ok_or(BrowserCommandRefusal::StaleDirectoryBinding)?;
    let target = CaptureTarget::new(mount, relative)
        .map_err(|_| super::unavailable(BrowserErrorCode::UnsupportedPath))?;
    let (protocol, factory) = current_factory(state, runtime)?;
    Ok(CaptureSeed {
        browser_mount: state.mount,
        protocol,
        binding: binding.clone(),
        account: Account::observation(&entry.directory, Some(&binding)),
        target,
        listed: ListedFacts {
            size: entry.native.size,
            modified: entry.native.modified.clone(),
        },
        factory,
        owner: entry.retained_owner(),
    })
}

fn current_factory(
    state: &State,
    runtime: &Runtime,
) -> Result<(CaptureProtocol, CaptureFactory), BrowserCommandRefusal> {
    #[cfg(feature = "host-test-support")]
    if let Some(fixture) = &state.copy_fixture {
        return Ok((CaptureProtocol::Sftp, fixture.factory()));
    }
    Ok(
        match state
            .engine
            .as_ref()
            .ok_or(BrowserCommandRefusal::UnknownLease)?
        {
            Engine::Sftp(browser) => (
                CaptureProtocol::Sftp,
                sftp_factory(browser.driver().driver.clone(), runtime)?,
            ),
            #[cfg(test)]
            Engine::SftpScripted(browser) => (
                CaptureProtocol::Sftp,
                sftp_factory(browser.driver().driver.clone(), runtime)?,
            ),
            Engine::Ftps(browser) => (
                CaptureProtocol::Ftps,
                ftps_factory(browser.driver().driver.clone(), runtime),
            ),
            _ => return Err(super::unavailable(BrowserErrorCode::UnsupportedPath)),
        },
    )
}

fn remaining(request: CaptureRequest, started: Instant) -> Result<CaptureRequest, CaptureFailure> {
    let mut limits = *request.limits();
    limits.wall = limits
        .wall
        .checked_sub(started.elapsed())
        .filter(|wall| !wall.is_zero())
        .ok_or_else(|| CaptureFailure::stopped(StopReason::Deadline))?;
    if limits.wall < limits.connect {
        return Err(CaptureFailure::stopped(StopReason::Deadline));
    }
    CaptureRequest::new(
        request.id(),
        request.protocol(),
        request.binding().clone(),
        request.mount_id().into(),
        request.target().clone(),
        request.listed().cloned(),
        limits,
    )
}

fn sftp_factory<S, T>(
    driver: Arc<crate::workspace_browser::driver::sftp::SftpDriver<S, T>>,
    runtime: &Runtime,
) -> Result<CaptureFactory, BrowserCommandRefusal>
where
    S: crate::workspace_browser::driver::sftp::SftpBindingSource
        + crate::workspace_browser::driver::sftp::SftpCaptureSource,
    T: crate::workspace_browser::driver::sftp::SftpTransport,
{
    let config = crate::workspace_browser::driver::sftp::SftpCaptureConfig::from_policy(
        &runtime.scheduler.policy(),
    )
    .map_err(|_| super::unavailable(BrowserErrorCode::Limit))?;
    let clock = runtime.clock.clone();
    Ok(Arc::new(move |kernel, slot, request, account, job| {
        let driver = driver.clone();
        let clock = clock.clone();
        Box::pin(async move {
            let started = Instant::now();
            let stop = driver.new_stop_handle(request.id());
            let stopped = stop.clone();
            job.bind_stop(Arc::new(move |reason| stopped.request_stop(reason)));
            let permit = driver
                .capture_permit(
                    &stop,
                    crate::workspace_browser::policy::after(clock.now(), request.limits().wall),
                )
                .await?;
            let request = remaining(request, started)?;
            let transport = driver.capture_transport(config)?;
            let transport = Arc::new(PermitTransport {
                inner: transport,
                permit: Mutex::new(Some(permit)),
            });
            let task = job.start_task(&kernel, slot, transport, request, account)?;
            Ok(task.finished().await)
        })
    }))
}

fn ftps_factory(
    driver: Arc<crate::workspace_browser::driver::ftp::FtpDriver<super::ApplicationFtpsSource>>,
    runtime: &Runtime,
) -> CaptureFactory {
    let driver = Arc::new(driver.capture_driver(|source| source.for_capture()));
    let clock = runtime.clock.clone();
    Arc::new(move |kernel, slot, request, account, job| {
        let driver = driver.clone();
        let clock = clock.clone();
        Box::pin(async move {
            let started = Instant::now();
            let stop = crate::workspace_browser::driver::ftp::FtpStop::new(request.id());
            let stopped = stop.clone();
            job.bind_stop(Arc::new(move |reason| stopped.request_stop(reason)));
            let permit = driver
                .acquire_operation_permit(
                    &stop,
                    crate::workspace_browser::policy::after(clock.now(), request.limits().wall),
                )
                .await?;
            let request = remaining(request, started)?;
            let transport = Arc::new(
                crate::workspace_browser::driver::ftp::FtpCaptureTransport::new(driver, permit)?,
            );
            let task = job.start_task(&kernel, slot, transport, request, account)?;
            Ok(task.finished().await)
        })
    })
}

// A composition adapter, without a change to the capture seam. The original
// SFTP browsing permit follows even a quarantined operation until its live
// resources have actually reached zero.
struct PermitTransport<T> {
    inner: T,
    permit: Mutex<Option<tokio::sync::OwnedSemaphorePermit>>,
}
struct PermitOperation<O> {
    inner: O,
    permit: tokio::sync::OwnedSemaphorePermit,
}
struct PermitRemainder {
    inner: Box<dyn RetainedOwnership>,
    permit: Mutex<Option<tokio::sync::OwnedSemaphorePermit>>,
}

impl RetainedOwnership for PermitRemainder {
    fn live_resources(&self) -> LiveResources {
        let mut live = self.inner.live_resources();
        let mut permit = lock(&self.permit);
        if live == LiveResources::default() {
            permit.take();
        }
        if permit.is_some() {
            live.permits = live.permits.saturating_add(1);
        }
        live
    }
}

impl<T: CaptureTransport> CaptureTransport for PermitTransport<T> {
    type Stop = T::Stop;
    type Capture = PermitOperation<T::Capture>;
    fn protocol(&self) -> CaptureProtocol {
        self.inner.protocol()
    }
    fn new_stop_handle(&self, id: OperationId) -> Self::Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(
        &self,
        request: CaptureRequest,
        stop: Self::Stop,
        authority: Arc<CaptureAuthority>,
    ) -> Result<Self::Capture, CaptureFailure> {
        let permit = lock(&self.permit)
            .take()
            .ok_or_else(|| CaptureFailure::stopped(StopReason::Capacity))?;
        let inner = self.inner.prepare(request, stop, authority).await?;
        Ok(PermitOperation { inner, permit })
    }
}

impl<O: CaptureOperation> CaptureOperation for PermitOperation<O> {
    async fn run(
        &mut self,
        admission: CaptureAdmission,
    ) -> Result<CaptureTransferred, CaptureFailure> {
        self.inner.run(admission).await
    }
    async fn finish(self, end: CaptureEnd) -> CaptureSettlement {
        let mut settlement = self.inner.finish(end).await;
        if let CaptureResources::Quarantined(inner) = settlement.resources {
            settlement.resources = CaptureResources::Quarantined(Box::new(PermitRemainder {
                inner,
                permit: Mutex::new(Some(self.permit)),
            }));
        }
        settlement
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(|p| p.into_inner())
}

/// Native-only answer from the registry. It never crosses the WebView.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OpenCopyAuthorityStatus {
    Current,
    Changed,
    Revoked,
    TrustChanged,
}

/// Pure current-binding classification shared by the native adapter and tests.
pub fn captured_copy_binding_status(
    snapshot: Option<&crate::connection_registry::ConnectionRegistrySnapshot>,
    retained_mount: &MountedRootProjection,
    retained_connection: &ConnectionProjection,
) -> OpenCopyAuthorityStatus {
    let Some(snapshot) = snapshot else {
        return OpenCopyAuthorityStatus::Changed;
    };
    let Some(connection) = snapshot
        .connections
        .iter()
        .find(|connection| connection.connection_id == retained_connection.connection_id)
    else {
        return OpenCopyAuthorityStatus::Revoked;
    };
    if connection.availability == crate::connection_registry::ConnectionAvailability::Revoked {
        return OpenCopyAuthorityStatus::Revoked;
    }
    if connection.host_key_observation.is_some() || connection.certificate_observation.is_some() {
        return OpenCopyAuthorityStatus::TrustChanged;
    }
    let current = snapshot.mounted_roots.iter().any(|mount| {
        mount.mount_id == retained_mount.mount_id
            && mount.connection_id == retained_mount.connection_id
            && mount.root == retained_mount.root
    }) && connection.connection_revision == retained_connection.connection_revision
        && connection.credential_binding_id == retained_connection.credential_binding_id
        && connection.access == retained_connection.access
        && connection.host_key_trust == retained_connection.host_key_trust
        && connection.certificate_trust == retained_connection.certificate_trust;
    if current {
        OpenCopyAuthorityStatus::Current
    } else {
        OpenCopyAuthorityStatus::Changed
    }
}

/// Called only on a blocking Host thread, immediately before delivery.
pub type OpenCopyBindingProbe = Arc<
    dyn Fn(&MountedRootProjection, &ConnectionProjection) -> OpenCopyAuthorityStatus + Send + Sync,
>;
pub type OpenCopyEventSink = Arc<dyn Fn(FormatJobEvent) -> bool + Send + Sync>;

/// Opening/Job cancellation exists before any capture slot is reserved.
#[derive(Clone, Default)]
pub struct OpenCopyCancellation(Arc<CopyCancellationState>);
#[derive(Default)]
struct CopyCancellationState {
    reason: Mutex<Option<(StopReason, Option<CaptureFailureCode>)>>,
    changed: tokio::sync::Notify,
}
impl OpenCopyCancellation {
    pub fn cancel(&self) {
        self.request(StopReason::Cancelled);
    }
    pub(crate) fn request(&self, reason: StopReason) {
        lock(&self.0.reason).get_or_insert((reason, None));
        self.0.changed.notify_waiters();
    }
    pub(crate) fn request_failure(&self, reason: StopReason, code: CaptureFailureCode) {
        lock(&self.0.reason).get_or_insert((reason, Some(code)));
        self.0.changed.notify_waiters();
    }
    fn reason(&self) -> Option<StopReason> {
        lock(&self.0.reason).map(|(reason, _)| reason)
    }
    pub fn failure(&self) -> Option<SelectedHostError> {
        lock(&self.0.reason).map(|(reason, code)| {
            failure(code.unwrap_or_else(|| CaptureFailure::stopped(reason).code()))
        })
    }
    pub async fn stopped(&self) {
        loop {
            let changed = self.0.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.reason().is_some() {
                return;
            }
            changed.await;
        }
    }
}

pub(crate) fn failure(code: CaptureFailureCode) -> SelectedHostError {
    SelectedHostError {
        code: SelectedHostErrorCode::InvalidAuthority,
        subject: CAPTURE_FAILURE_SUBJECT.into(),
        operation_failure: Some(prisena_format_plugin_contract::OperationFailureV1 {
            code: code.as_str().into(),
            subject: CAPTURE_FAILURE_SUBJECT.into(),
            diagnostic: None,
            detail_omitted: false,
        }),
    }
}

pub(crate) fn delivery_failure(error: SelectedHostError) -> SelectedHostError {
    match error.subject.as_str() {
        "connection-changed" => failure(CaptureFailureCode::ConnectionChanged),
        "connection-revoked" => failure(CaptureFailureCode::Revoked),
        _ => error,
    }
}

type CaptureFuture = Pin<Box<dyn Future<Output = Result<CaptureReport, CaptureFailure>> + Send>>;
pub(crate) type CaptureFactory = Arc<
    dyn Fn(
            Arc<CaptureKernel>,
            CaptureSlot,
            CaptureRequest,
            Account,
            Arc<OpenCopyJob>,
        ) -> CaptureFuture
        + Send
        + Sync,
>;

pub(crate) struct CaptureSeed {
    pub browser_mount: MountAuthorityEpoch,
    pub protocol: CaptureProtocol,
    pub binding: BindingRevision,
    pub account: Account,
    pub target: CaptureTarget,
    pub listed: ListedFacts,
    pub factory: CaptureFactory,
    pub owner: Arc<dyn Send + Sync>,
}

/// Retained authority for both the initial capture and Copy Again. It owns
/// no issued credential and does not consult vault availability.
pub(crate) struct CapturedOpenIntent {
    browser_mount: MountAuthorityEpoch,
    pub request: CaptureRequest,
    pub account: Account,
    mount: MountedRootProjection,
    connection: ConnectionProjection,
    probe: OpenCopyBindingProbe,
    _entry_owner: Arc<dyn Send + Sync>,
}

impl CapturedOpenIntent {
    /// An accepted first capture may reuse its factory only while the exact
    /// Browser mount/engine remains installed. A remount requires new consent.
    pub(crate) fn validate_current_root(
        &self,
        browser: &super::ApplicationBrowser,
    ) -> Result<(), SelectedHostError> {
        self.with_current_root(browser, || Ok(()))
    }

    pub(crate) fn with_current_root<T>(
        &self,
        browser: &super::ApplicationBrowser,
        install: impl FnOnce() -> Result<T, SelectedHostError>,
    ) -> Result<T, SelectedHostError> {
        let state = lock(&browser.state);
        if !state.live
            || state.rebinding
            || state.engine.is_none()
            || state.mount != self.browser_mount
            || state.root.as_ref() != Some(&self.account.root)
            || state.binding.as_ref() != Some(self.request.binding())
            || state.remote_root.as_deref() != Some(self.request.target().mount_path())
        {
            return Err(failure(CaptureFailureCode::ConnectionChanged));
        }
        install()
    }

    pub(crate) fn for_current_root(
        self: &Arc<Self>,
        browser: &super::ApplicationBrowser,
    ) -> Result<(Arc<Self>, CaptureFactory, super::Reservation), SelectedHostError> {
        self.current()?;
        let state = lock(&browser.state);
        if !state.live
            || state.rebinding
            || state.binding.as_ref() != Some(self.request.binding())
            || state.remote_root.as_deref() != Some(self.request.target().mount_path())
        {
            return Err(failure(CaptureFailureCode::ConnectionChanged));
        }
        let root = state
            .root
            .clone()
            .ok_or_else(|| failure(CaptureFailureCode::ConnectionChanged))?;
        let (_, factory) = current_factory(&state, &browser.runtime)
            .map_err(|_| failure(CaptureFailureCode::ConnectionChanged))?;
        let mut account = self.account.clone();
        account.owner = state.owner.clone();
        account.root = root;
        account.pass = None;
        let payment = browser
            .runtime
            .scheduler
            .reserve(
                account.clone(),
                LiveResources {
                    bytes: browser
                        .runtime
                        .scheduler
                        .policy()
                        .lease_bytes()
                        .map_err(|_| failure(CaptureFailureCode::Busy))?,
                    tasks: 1,
                    ..Default::default()
                },
            )
            .map_err(|_| failure(CaptureFailureCode::Busy))?;
        let intent = Arc::new(Self {
            browser_mount: state.mount,
            request: self.request.clone(),
            account,
            mount: self.mount.clone(),
            connection: self.connection.clone(),
            probe: self.probe.clone(),
            _entry_owner: self._entry_owner.clone(),
        });
        Ok((intent, factory, payment))
    }
    pub(crate) fn opening_access(&self) -> crate::host::HostOpeningSourceAccess {
        crate::host::HostOpeningSourceAccess::CapturedCopy {
            protocol: match self.request.protocol() {
                CaptureProtocol::Sftp => crate::host::HostCopyProtocol::Sftp,
                CaptureProtocol::Ftps => crate::host::HostCopyProtocol::Ftps,
            },
            limit_bytes: self.request.limits().max_bytes,
        }
    }
    pub(crate) async fn bind(
        seed: CaptureSeed,
        mount_id: &str,
        registry: &impl BrowserMountAccess,
        probe: OpenCopyBindingProbe,
    ) -> Result<(Arc<Self>, CaptureFactory), SelectedHostError> {
        let (mount, connection) = registry
            .configuration(mount_id)
            .await
            .map_err(|_| failure(CaptureFailureCode::ConnectionChanged))?;
        let trust = match seed.protocol {
            CaptureProtocol::Sftp => connection
                .host_key_trust
                .as_ref()
                .map(|pin| pin.trust_epoch()),
            CaptureProtocol::Ftps => connection
                .certificate_trust
                .as_ref()
                .map(|pin| pin.trust_epoch()),
        };
        if connection.host_key_observation.is_some() || connection.certificate_observation.is_some()
        {
            return Err(failure(CaptureFailureCode::TrustChanged));
        }
        let scope = match seed.protocol {
            CaptureProtocol::Sftp => mount.root.sftp().map(|scope| scope.absolute_path()),
            CaptureProtocol::Ftps => mount.root.ftps().map(|scope| scope.absolute_path()),
        };
        let endpoint = match seed.protocol {
            CaptureProtocol::Sftp => connection
                .access
                .sftp()
                .map(|access| (access.host(), access.port())),
            CaptureProtocol::Ftps => connection
                .access
                .ftps()
                .map(|access| (access.host(), access.port())),
        }
        .map(|(host, port)| {
            let host = if host.contains(':') {
                format!("[{host}]")
            } else {
                host.into()
            };
            format!("{}{host}:{port}", seed.protocol.scheme())
        });
        if scope.map(str::as_bytes) != Some(seed.target.mount_path())
            || endpoint.as_deref() != Some(seed.binding.endpoint.as_str())
            || seed.binding.endpoint.len() > MAX_CAPTURE_ENDPOINT_BYTES
        {
            return Err(failure(CaptureFailureCode::ConnectionChanged));
        }
        if mount.connection_id != seed.binding.connection
            || connection.connection_id != seed.binding.connection
            || connection.connection_revision != seed.binding.revision
            || connection.credential_binding_id != seed.binding.binding
            || trust != Some(seed.binding.trust_epoch)
        {
            return Err(failure(CaptureFailureCode::ConnectionChanged));
        }
        let request = CaptureRequest::new(
            OperationId(next_id().map_err(|_| failure(CaptureFailureCode::Busy))?),
            seed.protocol,
            seed.binding,
            mount.mount_id.clone(),
            seed.target,
            Some(seed.listed),
            CaptureLimits::from_policy(),
        )
        .map_err(|error| failure(error.code()))?;
        let factory = seed.factory;
        Ok((
            Arc::new(Self {
                browser_mount: seed.browser_mount,
                request,
                account: seed.account,
                mount,
                connection,
                probe,
                _entry_owner: seed.owner,
            }),
            factory,
        ))
    }

    pub(crate) fn status(&self) -> OpenCopyAuthorityStatus {
        (self.probe)(&self.mount, &self.connection)
    }

    pub(crate) fn current(&self) -> Result<(), SelectedHostError> {
        match self.status() {
            OpenCopyAuthorityStatus::Current => Ok(()),
            OpenCopyAuthorityStatus::Changed => Err(failure(CaptureFailureCode::ConnectionChanged)),
            OpenCopyAuthorityStatus::Revoked => Err(failure(CaptureFailureCode::Revoked)),
            OpenCopyAuthorityStatus::TrustChanged => Err(failure(CaptureFailureCode::TrustChanged)),
        }
    }

    pub(crate) fn renewed_request(&self) -> Result<CaptureRequest, SelectedHostError> {
        self.current()?;
        Ok(self.request.renewed(
            OperationId(next_id().map_err(|_| failure(CaptureFailureCode::Busy))?),
            None,
        ))
    }
}

impl CaptureAuthorityOracle for CapturedOpenIntent {
    fn state(&self, retained: &BindingRevision) -> CaptureAuthorityState {
        if retained != self.request.binding() {
            return CaptureAuthorityState::Changed;
        }
        match self.status() {
            OpenCopyAuthorityStatus::Current => CaptureAuthorityState::Current,
            OpenCopyAuthorityStatus::Changed | OpenCopyAuthorityStatus::TrustChanged => {
                CaptureAuthorityState::Changed
            }
            OpenCopyAuthorityStatus::Revoked => CaptureAuthorityState::Revoked,
        }
    }
}

/// The process's one store/kernel. The registry of active captures owns no
/// detached future: shutdown stops them and waits for their settlement.
// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
const EPOCH_MONITOR_INTERVAL: std::time::Duration = std::time::Duration::from_millis(250);
// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
const RELEASE_RETRY_MAX_INTERVAL: std::time::Duration = std::time::Duration::from_secs(30);
// D8: 已按 owner 授权委托采纳（2026-10-31），WP-P 测量可修正。
const RELEASE_QUEUE_CAPACITY: usize = 256;

#[derive(Clone)]
struct PendingRelease {
    owner: prisena_format_plugin_contract::grpc_wire::OwnerReference,
    session: Option<String>,
}
struct EpochHold {
    held: Arc<CapturedSession>,
    worker: Arc<prisena_format_plugin_host::WorkerConnection>,
    release: Option<PendingRelease>,
}

#[derive(Default)]
struct ReleaseQueue {
    records: Vec<EpochHold>,
    workers: Vec<ReleaseWorker>,
    reserved_slots: usize,
}
struct ReleaseWorker {
    worker: std::sync::Weak<prisena_format_plugin_host::WorkerConnection>,
    next_try: Instant,
    delay: std::time::Duration,
}

/// A paid position in the existing process release bound, reserved before
/// capture starts and transferred to the epoch hold before publication.
pub(crate) struct ReleaseSlot {
    service: std::sync::Weak<OpenCopyService>,
    reserved: bool,
}
impl Drop for ReleaseSlot {
    fn drop(&mut self) {
        if self.reserved
            && let Some(service) = self.service.upgrade()
        {
            let mut queue = lock(&service.epoch_holds);
            queue.reserved_slots = queue.reserved_slots.saturating_sub(1);
        }
    }
}

pub(crate) struct CopyExecution {
    pub factory: CaptureFactory,
    pub cancellation: OpenCopyCancellation,
    pub request: CaptureRequest,
}

pub(crate) struct OpenCopyService {
    pub kernel: Arc<CaptureKernel>,
    active: Mutex<(bool, BTreeMap<String, Arc<OpenCopyJob>>)>,
    settled: Condvar,
    epoch_holds: Mutex<ReleaseQueue>,
    #[cfg(test)]
    refuse_release: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    pause_releases: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    release_hook: Mutex<Option<ReleaseHook>>,
}
#[cfg(test)]
type ReleaseHook = Arc<dyn Fn(&prisena_format_plugin_host::WorkerConnection) + Send + Sync>;

impl Drop for OpenCopyService {
    fn drop(&mut self) {
        let queue = self
            .epoch_holds
            .get_mut()
            .unwrap_or_else(|p| p.into_inner());
        let mut holds = std::mem::take(&mut queue.records);
        if holds.is_empty() {
            return;
        }
        // A final owner can disappear on an async caller. Preserve paid
        // release waits and drop blocking Worker runtimes on a native thread.
        std::thread::spawn(move || {
            loop {
                holds.retain(|entry| {
                    if !entry.worker.is_live() {
                        entry.held.try_release_after_host();
                    }
                    lock(&entry.held.lease).is_some()
                });
                if holds.is_empty() {
                    return;
                }
                std::thread::sleep(EPOCH_MONITOR_INTERVAL);
            }
        });
    }
}

impl OpenCopyService {
    #[cfg(test)]
    pub(crate) fn for_tests(kernel: CaptureKernel) -> Arc<Self> {
        Self::from_kernel(kernel)
    }

    #[cfg(any(test, feature = "host-test-support"))]
    pub(crate) fn from_kernel(kernel: CaptureKernel) -> Arc<Self> {
        Arc::new(Self {
            kernel: Arc::new(kernel),
            active: Mutex::new((false, BTreeMap::new())),
            settled: Condvar::new(),
            epoch_holds: Mutex::default(),
            #[cfg(test)]
            refuse_release: std::sync::atomic::AtomicBool::new(false),
            #[cfg(test)]
            pause_releases: std::sync::atomic::AtomicBool::new(false),
            #[cfg(test)]
            release_hook: Mutex::new(None),
        })
    }

    pub(crate) fn new() -> Result<Arc<Self>, SelectedHostError> {
        let browser = Runtime::shared().map_err(|_| failure(CaptureFailureCode::Busy))?;
        let store = CaptureStore::default_parent()
            .and_then(|parent| CaptureStore::open(&parent))
            .map_err(|error| failure(error.code()))?;
        let runtime = CaptureRuntime::from_policy().map_err(|error| failure(error.code()))?;
        Ok(Arc::new(Self {
            kernel: Arc::new(CaptureKernel::new(
                store,
                CaptureQuota::new(QuotaLimits::from_policy()),
                runtime,
                browser.scheduler.clone(),
                browser.clock.clone(),
            )),
            active: Mutex::new((false, BTreeMap::new())),
            settled: Condvar::new(),
            epoch_holds: Mutex::default(),
            #[cfg(test)]
            refuse_release: std::sync::atomic::AtomicBool::new(false),
            #[cfg(test)]
            pause_releases: std::sync::atomic::AtomicBool::new(false),
            #[cfg(test)]
            release_hook: Mutex::new(None),
        }))
    }

    pub(crate) fn reserve(
        self: &Arc<Self>,
        id: String,
        window: String,
        intent: Arc<CapturedOpenIntent>,
        execution: CopyExecution,
        sink: OpenCopyEventSink,
    ) -> Result<Arc<OpenCopyJob>, SelectedHostError> {
        let CopyExecution {
            factory,
            cancellation,
            request,
        } = execution;
        let release_slot = self.reserve_release_slot()?;
        let slot = self
            .kernel
            .reserve(&request)
            .map_err(|error| failure(error.code()))?;
        let mut active = lock(&self.active);
        if active.0 || active.1.contains_key(&id) {
            return Err(failure(CaptureFailureCode::Canceled));
        }
        if active.1.len() >= self.kernel.quota().limits().process_captures {
            return Err(failure(CaptureFailureCode::Busy));
        }
        let job = Arc::new(OpenCopyJob {
            id: id.clone(),
            window,
            intent,
            request,
            cancellation,
            state: Mutex::new(CopyJobState {
                #[cfg(test)]
                publication_hook: None,
                slot: Some(slot),
                release_slot: Some(release_slot),
                factory: Some(factory),
                stop: None,
                stopper: None,
                last_progress: None,
                handed_off: false,
                started: false,
            }),
            sink,
        });
        active.1.insert(id, job.clone());
        Ok(job)
    }

    pub(crate) fn stop_owner(&self, window: &str, reason: StopReason) {
        for job in lock(&self.active)
            .1
            .values()
            .filter(|job| job.window == window)
        {
            job.stop(reason);
        }
    }

    pub(crate) fn reconcile_owner(&self, window: &str) {
        let jobs = lock(&self.active)
            .1
            .values()
            .filter(|job| job.window == window)
            .cloned()
            .collect::<Vec<_>>();
        for job in jobs {
            if job.intent.status() == OpenCopyAuthorityStatus::Revoked {
                job.stop(StopReason::Revoked);
            }
        }
    }

    pub(crate) fn settled(&self, id: &str) {
        let job = lock(&self.active).1.remove(id);
        if let Some(job) = job {
            lock(&job.state).release_slot.take();
        }
        self.settled.notify_all();
    }

    pub(crate) fn validate_quota(&self, bytes: u64) -> Result<(), SelectedHostError> {
        let quota = self.kernel.quota();
        let usage: QuotaUsage = quota.usage();
        let limits = quota.limits();
        if usage.live_bytes < bytes
            || usage.live_bytes > limits.process_bytes
            || usage.unsealed_bytes > usage.live_bytes
            || usage.captures > limits.process_captures
        {
            Err(failure(CaptureFailureCode::Quota))
        } else {
            Ok(())
        }
    }

    fn reserve_release_slot(self: &Arc<Self>) -> Result<ReleaseSlot, SelectedHostError> {
        let mut queue = lock(&self.epoch_holds);
        queue
            .records
            .retain(|entry| lock(&entry.held.lease).is_some());
        if queue.records.len().saturating_add(queue.reserved_slots) >= RELEASE_QUEUE_CAPACITY {
            return Err(failure(CaptureFailureCode::Busy));
        }
        queue.reserved_slots += 1;
        Ok(ReleaseSlot {
            service: Arc::downgrade(self),
            reserved: true,
        })
    }

    pub(crate) fn retain_until_epoch(
        self: &Arc<Self>,
        held: Arc<CapturedSession>,
        worker: Arc<prisena_format_plugin_host::WorkerConnection>,
        mut slot: ReleaseSlot,
    ) -> Result<(), SelectedHostError> {
        if !slot.reserved || !std::sync::Weak::ptr_eq(&slot.service, &Arc::downgrade(self)) {
            return Err(failure(CaptureFailureCode::Protocol));
        }
        let mut queue = lock(&self.epoch_holds);
        queue
            .records
            .retain(|entry| lock(&entry.held.lease).is_some());
        if queue.records.len() >= RELEASE_QUEUE_CAPACITY || queue.reserved_slots == 0 {
            return Err(failure(CaptureFailureCode::Busy));
        }
        *lock(&held.release_queue) = Some(Arc::downgrade(self));
        queue.reserved_slots -= 1;
        slot.reserved = false;
        queue.records.push(EpochHold {
            held,
            worker: worker.clone(),
            release: None,
        });
        let weak_worker = Arc::downgrade(&worker);
        if queue
            .workers
            .iter()
            .any(|watch| std::sync::Weak::ptr_eq(&watch.worker, &weak_worker))
        {
            return Ok(());
        }
        queue.workers.push(ReleaseWorker {
            worker: weak_worker.clone(),
            next_try: Instant::now(),
            delay: EPOCH_MONITOR_INTERVAL,
        });
        let service = Arc::downgrade(self);
        // Each exact Worker epoch advances independently. A control timeout
        // occupies only that epoch's blocking call, never another Worker.
        tokio::spawn(async move {
            loop {
                let Some(service) = service.upgrade() else {
                    return;
                };
                #[cfg(test)]
                if service
                    .pause_releases
                    .load(std::sync::atomic::Ordering::Acquire)
                {
                    drop(service);
                    tokio::time::sleep(EPOCH_MONITOR_INTERVAL).await;
                    continue;
                }
                let worker = weak_worker.clone();
                let pending = tokio::task::spawn_blocking(move || {
                    worker
                        .upgrade()
                        .is_some_and(|worker| service.collect_worker_releases(&worker))
                })
                .await;
                if !matches!(pending, Ok(true)) {
                    return;
                }
                tokio::time::sleep(EPOCH_MONITOR_INTERVAL).await;
            }
        });
        Ok(())
    }

    fn request_release(
        &self,
        held: &CapturedSession,
        owner: prisena_format_plugin_contract::grpc_wire::OwnerReference,
        session: Option<String>,
    ) {
        let mut queue = lock(&self.epoch_holds);
        if let Some(entry) = queue
            .records
            .iter_mut()
            .find(|entry| std::ptr::eq(Arc::as_ptr(&entry.held), held))
            && entry.release.is_none()
        {
            entry.release = Some(PendingRelease { owner, session });
        }
    }

    fn collect_worker_releases(
        &self,
        worker: &Arc<prisena_format_plugin_host::WorkerConnection>,
    ) -> bool {
        let weak_worker = Arc::downgrade(worker);
        let candidates = {
            let mut queue = lock(&self.epoch_holds);
            queue.records.retain(|entry| {
                if Arc::ptr_eq(&entry.worker, worker) && !worker.is_live() {
                    entry.held.try_release_after_host();
                }
                lock(&entry.held.lease).is_some()
            });
            if !queue
                .records
                .iter()
                .any(|entry| Arc::ptr_eq(&entry.worker, worker))
            {
                queue
                    .workers
                    .retain(|watch| !std::sync::Weak::ptr_eq(&watch.worker, &weak_worker));
                return false;
            }
            if queue.workers.iter().any(|watch| {
                std::sync::Weak::ptr_eq(&watch.worker, &weak_worker)
                    && watch.next_try > Instant::now()
            }) {
                return true;
            }
            // The existing process capacity also bounds one Worker's batch;
            // no independent per-round numerical policy is introduced.
            queue
                .records
                .iter()
                .filter(|entry| Arc::ptr_eq(&entry.worker, worker))
                .filter_map(|entry| {
                    entry
                        .release
                        .as_ref()
                        .map(|release| (entry.held.clone(), release.clone()))
                })
                .collect::<Vec<_>>()
        };
        for (held, release) in candidates {
            let Some(_delivery) = held.try_delivery_lock() else {
                continue;
            };
            #[cfg(test)]
            {
                let hook = lock(&self.release_hook).clone();
                if let Some(hook) = hook {
                    hook(worker);
                }
            }
            #[cfg(test)]
            let refused = self
                .refuse_release
                .load(std::sync::atomic::Ordering::Acquire);
            #[cfg(not(test))]
            let refused = false;
            let reply = if refused {
                Err(prisena_format_plugin_host::WorkerConnectionError::ControlTimeout)
            } else if let Some(session) = release.session {
                worker.release_session(release.owner, session)
            } else {
                worker.release_owner(release.owner)
            };
            match reply {
                Ok(
                    prisena_format_plugin_contract::grpc_wire::AckDisposition::Released
                    | prisena_format_plugin_contract::grpc_wire::AckDisposition::NotFound,
                )
                | Err(prisena_format_plugin_host::WorkerConnectionError::WorkerLost) => {
                    held.release()
                }
                _ => {
                    let mut queue = lock(&self.epoch_holds);
                    if let Some(watch) = queue
                        .workers
                        .iter_mut()
                        .find(|watch| std::sync::Weak::ptr_eq(&watch.worker, &weak_worker))
                    {
                        watch.next_try = Instant::now() + watch.delay;
                        watch.delay = watch
                            .delay
                            .saturating_mul(2)
                            .min(RELEASE_RETRY_MAX_INTERVAL);
                    }
                    return true;
                }
            }
        }
        let mut queue = lock(&self.epoch_holds);
        if let Some(watch) = queue
            .workers
            .iter_mut()
            .find(|watch| std::sync::Weak::ptr_eq(&watch.worker, &weak_worker))
        {
            watch.delay = EPOCH_MONITOR_INTERVAL;
        }
        true
    }

    #[cfg(test)]
    pub(crate) fn refuse_release_for_test(&self) {
        self.refuse_release
            .store(true, std::sync::atomic::Ordering::Release);
    }

    #[cfg(test)]
    pub(crate) fn pause_releases_for_test(&self, paused: bool) {
        self.pause_releases
            .store(paused, std::sync::atomic::Ordering::Release);
    }

    #[cfg(test)]
    pub(crate) fn release_round_for_test(&self) {
        let workers = lock(&self.epoch_holds)
            .workers
            .iter()
            .filter_map(|watch| watch.worker.upgrade())
            .collect::<Vec<_>>();
        for worker in workers {
            self.collect_worker_releases(&worker);
        }
    }

    #[cfg(test)]
    pub(crate) fn set_release_hook_for_test(&self, hook: ReleaseHook) {
        *lock(&self.release_hook) = Some(hook);
    }

    #[cfg(test)]
    pub(crate) fn fill_release_queue_for_test(&self) {
        let mut records = lock(&self.epoch_holds);
        while records.records.len() < RELEASE_QUEUE_CAPACITY {
            let held = records.records[0].held.clone();
            let worker = records.records[0].worker.clone();
            records.records.push(EpochHold {
                held,
                worker,
                release: None,
            });
        }
    }

    pub(crate) fn wait_owner(&self, window: Option<&str>) {
        let mut active = lock(&self.active);
        if window.is_none() {
            active.0 = true;
        }
        for job in active
            .1
            .values()
            .filter(|job| window.is_none_or(|window| job.window == window))
        {
            job.stop(StopReason::OwnerReleased);
        }
        active.1.retain(|_, job| {
            !window.is_none_or(|window| job.window == window) || lock(&job.state).started
        });
        while active
            .1
            .values()
            .any(|job| window.is_none_or(|window| job.window == window))
        {
            active = self.settled.wait(active).unwrap_or_else(|p| p.into_inner());
        }
    }
}

struct CopyJobState {
    #[cfg(test)]
    publication_hook: Option<Box<dyn FnOnce() + Send>>,
    factory: Option<CaptureFactory>,
    slot: Option<CaptureSlot>,
    release_slot: Option<ReleaseSlot>,
    stop: Option<StopReason>,
    stopper: Option<Arc<dyn Fn(StopReason) + Send + Sync>>,
    last_progress: Option<Instant>,
    handed_off: bool,
    started: bool,
}

/// A Host Job before a Worker Job exists. No Worker admission slot is held.
pub struct OpenCopyJob {
    pub(crate) id: String,
    window: String,
    pub(crate) intent: Arc<CapturedOpenIntent>,
    pub(crate) request: CaptureRequest,
    cancellation: OpenCopyCancellation,
    state: Mutex<CopyJobState>,
    sink: OpenCopyEventSink,
}

impl OpenCopyJob {
    #[cfg(test)]
    pub(crate) fn on_publication_for_test(&self, hook: impl FnOnce() + Send + 'static) {
        lock(&self.state).publication_hook = Some(Box::new(hook));
    }

    #[cfg(test)]
    pub(crate) fn publication_hook_for_test(&self) {
        let hook = lock(&self.state).publication_hook.take();
        if let Some(hook) = hook {
            hook();
        }
    }
    pub fn job_id(&self) -> &str {
        &self.id
    }

    pub(crate) fn stop(&self, reason: StopReason) {
        self.cancellation.request(reason);
        let mut state = lock(&self.state);
        let reason = *state.stop.get_or_insert(reason);
        if !state.started {
            state.slot.take();
            state.release_slot.take();
            state.factory.take();
        }
        if let Some(stop) = &state.stopper {
            stop(reason);
        }
    }

    pub(crate) fn bind_stop(&self, stop: Arc<dyn Fn(StopReason) + Send + Sync>) {
        let mut state = lock(&self.state);
        if let Some(reason) = self.cancellation.reason() {
            state.stop.get_or_insert(reason);
        }
        if let Some(reason) = state.stop {
            stop(reason);
        }
        state.stopper = Some(stop);
    }

    pub(crate) fn check(&self) -> Result<(), SelectedHostError> {
        if let Some(error) = self.cancellation.failure() {
            return Err(error);
        }
        lock(&self.state).stop.map_or(Ok(()), |reason| {
            Err(failure(CaptureFailure::stopped(reason).code()))
        })
    }

    pub(crate) fn take_release_slot(&self) -> Result<ReleaseSlot, SelectedHostError> {
        lock(&self.state)
            .release_slot
            .take()
            .ok_or_else(|| failure(CaptureFailureCode::Canceled))
    }

    pub(crate) fn hand_off(&self) {
        lock(&self.state).handed_off = true;
    }
    pub(crate) fn handed_off(&self) -> bool {
        lock(&self.state).handed_off
    }

    pub(crate) fn started(&self) -> bool {
        lock(&self.state).started
    }

    pub(super) fn start_task<T: CaptureTransport>(
        self: &Arc<Self>,
        kernel: &CaptureKernel,
        slot: CaptureSlot,
        transport: Arc<T>,
        request: CaptureRequest,
        account: Account,
    ) -> Result<CaptureTask, CaptureFailure> {
        let mut state = lock(&self.state);
        if let Some(reason) = state.stop {
            return Err(CaptureFailure::stopped(reason));
        }
        let progress: Arc<dyn CaptureProgress> = self.clone();
        let task = kernel.start(slot, transport, request, account, Some(progress))?;
        state.stopper = Some(task.stopper());
        Ok(task)
    }

    pub(crate) async fn capture(
        self: &Arc<Self>,
        service: &OpenCopyService,
    ) -> Result<CaptureReport, SelectedHostError> {
        let (slot, factory) = {
            let mut state = lock(&self.state);
            if let Some(reason) = state.stop {
                return Err(failure(CaptureFailure::stopped(reason).code()));
            }
            state.started = true;
            let slot = state
                .slot
                .take()
                .ok_or_else(|| failure(CaptureFailureCode::Protocol))?;
            let factory = state
                .factory
                .take()
                .ok_or_else(|| failure(CaptureFailureCode::Protocol))?;
            (slot, factory)
        };
        factory(
            service.kernel.clone(),
            slot,
            self.request.clone(),
            self.intent.account.clone(),
            self.clone(),
        )
        .await
        .map_err(|error| failure(error.code()))
    }
}

impl CaptureProgress for OpenCopyJob {
    fn report(&self, report: CaptureProgressReport) {
        let mut state = lock(&self.state);
        let now = Instant::now();
        if state.stop.is_some()
            || state
                .last_progress
                .is_some_and(|last| now.duration_since(last) < policy::PROGRESS_INTERVAL)
        {
            return;
        }
        state.last_progress = Some(now);
        drop(state);
        if !(self.sink)(FormatJobEvent::Progress {
            job_id: self.id.clone(),
            state: FormatJobProgressState::CopyingSource,
            phase: None,
            completed: Some(report.copied.to_string()),
            total: report.total.map(|total| total.to_string()),
            current_table: None,
            current_format: None,
            acknowledged_rows: None,
            completed_outputs: None,
            total_outputs: None,
        }) {
            self.stop(StopReason::OwnerReleased);
        }
    }
}

/// The capture's original authority and paid quota, retained by the Session.
/// A release acknowledgement (or dead epoch) explicitly clears the lease.
pub(crate) struct CapturedSession {
    pub intent: Arc<CapturedOpenIntent>,
    pub witness: CaptureWitness,
    lease: Mutex<Option<QuotaLease>>,
    delivery: Mutex<()>,
    release_queue: Mutex<Option<std::sync::Weak<OpenCopyService>>>,
}

impl CapturedSession {
    pub(crate) fn source_access(&self) -> crate::host::HostSessionSourceAccess {
        crate::host::HostSessionSourceAccess::CapturedCopy {
            protocol: match self.witness.protocol() {
                CaptureProtocol::Sftp => crate::host::HostCopyProtocol::Sftp,
                CaptureProtocol::Ftps => crate::host::HostCopyProtocol::Ftps,
            },
            size_bytes: self.witness.length(),
            content_revision: self.witness.revision(),
            length_basis: match self.witness.basis() {
                LengthBasis::Exact => crate::host::HostCopyLengthBasis::Exact,
                LengthBasis::StreamEnd => crate::host::HostCopyLengthBasis::StreamEnd,
            },
        }
    }
    pub(crate) fn compose(
        intent: Arc<CapturedOpenIntent>,
        copy: CapturedCopy,
        reference: String,
    ) -> Result<(DelegatedSource, Arc<Self>), SelectedHostError> {
        intent.current()?;
        let (delivery, lease, witness) = copy
            .into_host_delivery()
            .map_err(|error| failure(error.code()))?;
        if lease.bytes() != delivery.provenance().size || delivery.digest() != witness.sha256() {
            return Err(failure(CaptureFailureCode::Protocol));
        }
        let oracle: Arc<dyn CaptureAuthorityOracle> = intent.clone();
        let fence = CapturedCopyDeliveryFence::new(intent.request.binding().clone(), oracle);
        let held = Arc::new(Self {
            intent,
            witness,
            lease: Mutex::new(Some(lease)),
            delivery: Mutex::new(()),
            release_queue: Mutex::new(None),
        });
        let source = DelegatedSource::captured_copy(reference, delivery, fence)?
            .with_browser_owner(held.clone());
        Ok((source, held))
    }

    pub(crate) fn release(&self) {
        lock(&self.lease).take();
    }

    /// Source release cannot acknowledge an owner before its possible
    /// Submit has finished, nor forgive a descriptor still staged in Host.
    pub(crate) fn delivery_lock(&self) -> MutexGuard<'_, ()> {
        lock(&self.delivery)
    }

    fn try_delivery_lock(&self) -> Option<MutexGuard<'_, ()>> {
        match self.delivery.try_lock() {
            Ok(guard) => Some(guard),
            Err(std::sync::TryLockError::Poisoned(error)) => Some(error.into_inner()),
            Err(std::sync::TryLockError::WouldBlock) => None,
        }
    }
    fn try_release_after_host(&self) {
        if let Some(_delivery) = self.try_delivery_lock() {
            self.release();
        }
    }
    pub(crate) fn request_release(
        &self,
        owner: prisena_format_plugin_contract::grpc_wire::OwnerReference,
        session: Option<String>,
    ) {
        let service = lock(&self.release_queue)
            .as_ref()
            .and_then(std::sync::Weak::upgrade);
        if let Some(service) = service {
            service.request_release(self, owner, session);
        }
    }

    pub(crate) fn matches_intent(&self, intent: &CapturedOpenIntent) -> bool {
        intent.request.listed().is_some_and(|listed| {
            self.matches_name(
                &intent.request.binding().connection,
                intent.request.mount_id(),
                intent.request.target().relative_path(),
                listed,
            )
        })
    }

    fn matches_name(
        &self,
        connection: &str,
        mount: &str,
        relative: &[u8],
        listed: &ListedFacts,
    ) -> bool {
        self.intent.request.binding().connection == connection
            && self.intent.request.mount_id() == mount
            && self.witness.target().relative_path() == relative
            && listed.size.is_some()
            && listed.modified.is_some()
            && self.witness.before().size.as_ref().map(|size| size.bytes) == listed.size
            && self.witness.before().modified == listed.modified
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::connection_registry::ConnectionAuthority;
    use crate::host::{
        HostSessionAttachment, PrivateFormatPayload, ProcessWorkbenchRuntime, Workbench,
    };
    use crate::workspace_browser::application::ApplicationBrowser;
    use prisena_format_plugin_contract::grpc_wire::JobState;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn a_quarantined_sftp_capture_keeps_its_original_driver_permit_until_actual_exit() {
        struct Owner(Arc<AtomicBool>);
        impl RetainedOwnership for Owner {
            fn live_resources(&self) -> LiveResources {
                LiveResources {
                    tasks: u32::from(self.0.load(Ordering::SeqCst)),
                    ..Default::default()
                }
            }
        }
        let live = Arc::new(AtomicBool::new(true));
        let pool = Arc::new(tokio::sync::Semaphore::new(1));
        let remainder = PermitRemainder {
            inner: Box::new(Owner(live.clone())),
            permit: Mutex::new(Some(pool.clone().try_acquire_owned().unwrap())),
        };
        for _ in 0..3 {
            assert_eq!(remainder.live_resources().permits, 1);
            assert_eq!(pool.available_permits(), 0);
        }
        live.store(false, Ordering::SeqCst);
        assert_eq!(remainder.live_resources(), LiveResources::default());
        assert_eq!(pool.available_permits(), 1);
    }

    #[test]
    fn delivery_fence_failures_keep_the_open_copy_codes_and_subject() {
        for (subject, expected) in [
            ("connection-changed", "connectionChanged"),
            ("connection-revoked", "revoked"),
        ] {
            let error = delivery_failure(SelectedHostError::new(
                SelectedHostErrorCode::PermissionDenied,
                subject,
            ));
            let failure = error.operation_failure.unwrap();
            assert_eq!(failure.code, expected);
            assert_eq!(failure.subject, "capturedCopy");
            assert!(failure.diagnostic.is_none());
        }
    }

    pub(crate) fn assert_focus_key(capture: &CapturedSession) {
        let template = &capture.intent.request;
        for changed in 0..6 {
            let mut seed = CaptureSeed {
                browser_mount: capture.intent.browser_mount,
                protocol: template.protocol(),
                binding: template.binding().clone(),
                account: capture.intent.account.clone(),
                target: template.target().clone(),
                listed: ListedFacts {
                    size: capture
                        .witness
                        .before()
                        .size
                        .as_ref()
                        .map(|size| size.bytes),
                    modified: capture.witness.before().modified.clone(),
                },
                factory: Arc::new(|_, _, _, _, _| {
                    Box::pin(async { unreachable!("focus never captures") })
                }),
                owner: Arc::new(()),
            };
            let mount = if changed == 1 {
                "another-mount"
            } else {
                template.mount_id()
            };
            match changed {
                0 => seed.binding.connection.push_str("-other"),
                2 => {
                    seed.target =
                        CaptureTarget::new(template.target().mount_path(), b"another-file").unwrap()
                }
                3 => seed.listed.size = seed.listed.size.map(|bytes| bytes + 1),
                4 => seed.listed.modified.as_mut().unwrap().unix_seconds += 1,
                _ => {}
            }
            assert_eq!(
                capture.matches_name(
                    &seed.binding.connection,
                    mount,
                    seed.target.relative_path(),
                    &seed.listed
                ),
                changed == 5
            );
        }
    }

    #[test]
    fn permit_queue_with_less_than_connect_wall_is_a_deadline() {
        let request = crate::captured_copy::tests_support::test_request(
            CaptureProtocol::Sftp,
            b"file.parquet",
            CaptureLimits::from_policy(),
            None,
        );
        let spent =
            request.limits().wall - request.limits().connect + std::time::Duration::from_millis(1);
        let started = Instant::now().checked_sub(spent).unwrap();
        assert_eq!(
            remaining(request, started).unwrap_err().code(),
            CaptureFailureCode::Deadline
        );
    }

    pub(crate) fn service(
        browser: &ApplicationBrowser,
    ) -> (tempfile::TempDir, Arc<OpenCopyService>) {
        use std::os::unix::fs::PermissionsExt;
        let parent = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let store = CaptureStore::open(&parent.path().canonicalize().unwrap()).unwrap();
        let mut limits = QuotaLimits::from_policy();
        limits.free_space_floor = 0;
        let kernel = CaptureKernel::new(
            store,
            CaptureQuota::new(limits),
            CaptureRuntime::from_policy().unwrap(),
            browser.runtime.scheduler.clone(),
            browser.runtime.clock.clone(),
        );
        (parent, OpenCopyService::for_tests(kernel))
    }

    pub(crate) fn probe(authority: Arc<Mutex<ConnectionAuthority>>) -> OpenCopyBindingProbe {
        Arc::new(move |mount, connection| {
            captured_copy_binding_status(Some(&lock(&authority).snapshot()), mount, connection)
        })
    }

    pub(crate) async fn worker(
        process: Arc<ProcessWorkbenchRuntime>,
    ) -> (
        Arc<prisena_format_plugin_host::WorkerConnection>,
        std::thread::JoinHandle<Result<(), prisena_format_worker_runtime::GrpcRuntimeError>>,
    ) {
        tokio::task::spawn_blocking(move || {
            let (worker, runtime) = crate::host::tests::connected_copy_worker();
            process
                .worker_registry()
                .register_connection(
                    "test.parquet.worker".into(),
                    "copy-entry".into(),
                    "copy-epoch".into(),
                    worker.clone(),
                )
                .unwrap();
            (worker, runtime)
        })
        .await
        .unwrap()
    }

    pub(crate) fn sink(
        workbench: Arc<Workbench>,
    ) -> (
        OpenCopyEventSink,
        Arc<Mutex<Vec<FormatJobEvent>>>,
        Arc<AtomicBool>,
    ) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let empty = Arc::new(AtomicBool::new(true));
        let recorded = events.clone();
        let worker_empty = empty.clone();
        let sink = Arc::new(move |event| {
            if workbench.ownership_snapshot().jobs != 0 {
                worker_empty.store(false, Ordering::SeqCst);
            }
            lock(&recorded).push(event);
            true
        });
        (sink, events, empty)
    }

    pub(crate) async fn run(
        workbench: Arc<Workbench>,
        job: Arc<OpenCopyJob>,
    ) -> Result<(HostSessionAttachment, serde_json::Value), SelectedHostError> {
        let id = workbench
            .run_open_copy(
                job.clone(),
                "lifecycle.open".into(),
                PrivateFormatPayload::new(b"open".to_vec()).unwrap(),
                crate::host::tests::frozen_policy(),
            )
            .await?;
        assert_eq!(id, job.job_id());
        tokio::task::spawn_blocking(move || {
            let deadline = Instant::now() + std::time::Duration::from_secs(10);
            loop {
                let snapshot = workbench.poll_job(&id)?.unwrap();
                match JobState::try_from(snapshot.state).unwrap() {
                    JobState::Succeeded => break,
                    JobState::Failed | JobState::Canceled => {
                        panic!("copy Worker did not succeed: {:?}", snapshot.failure)
                    }
                    _ => {}
                }
                assert!(Instant::now() < deadline, "copy Worker timed out");
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            let result = workbench.fetch_result(&id)?.unwrap();
            let value: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
            assert_eq!(
                value["capturedCopy"], true,
                "the Worker received captured_copy scope"
            );
            let attachment = workbench
                .accept_decoded_result(&id, result.reference)?
                .attachment
                .unwrap();
            Ok((attachment, value))
        })
        .await
        .unwrap()
    }

    pub(crate) async fn unsubmitted_hold_for_test(
        service: &Arc<OpenCopyService>,
        template: &Arc<CapturedSession>,
        worker: Arc<prisena_format_plugin_host::WorkerConnection>,
        reference: &str,
    ) {
        use crate::captured_copy::tests_support::{FakeRemote, FakeScript, FakeTransport};
        let request = template.intent.renewed_request().unwrap();
        let slot = service.kernel.reserve(&request).unwrap();
        let transport = Arc::new(FakeTransport::new(
            CaptureProtocol::Sftp,
            FakeRemote::file(b"copy123"),
            FakeScript::default(),
        ));
        let task = service
            .kernel
            .start(
                slot,
                transport,
                request,
                template.intent.account.clone(),
                None,
            )
            .unwrap();
        let copy = task.finished().await.result.unwrap();
        let (source, held) =
            CapturedSession::compose(template.intent.clone(), copy, reference.into()).unwrap();
        drop(source);
        let release_slot = service.reserve_release_slot().unwrap();
        service
            .retain_until_epoch(held.clone(), worker, release_slot)
            .unwrap();
        held.request_release(
            prisena_format_plugin_contract::grpc_wire::OwnerReference {
                kind: prisena_format_plugin_contract::grpc_wire::OwnerKind::Open as i32,
                window_id: Some("queue-window".into()),
                owner_id: Some(reference.into()),
            },
            None,
        );
    }

    #[test]
    fn release_slots_cover_pending_captures_and_unwind_without_publication() {
        let browser = super::super::tests::service();
        let (_parent, service) = self::service(&browser);
        let slots = (0..RELEASE_QUEUE_CAPACITY)
            .map(|_| service.reserve_release_slot().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            service
                .reserve_release_slot()
                .err()
                .unwrap()
                .operation_failure
                .unwrap()
                .code,
            "captureBusy"
        );
        drop(slots);
        assert!(service.reserve_release_slot().is_ok());
    }

    pub(crate) fn assert_release_retry_backoff_is_bounded(service: &OpenCopyService) {
        for _ in 0..12 {
            {
                let mut queue = lock(&service.epoch_holds);
                assert_eq!(queue.records.len(), 1);
                let watch = &mut queue.workers[0];
                assert!(watch.delay <= RELEASE_RETRY_MAX_INTERVAL);
                watch.next_try = Instant::now();
            }
            service.release_round_for_test();
        }
        let queue = lock(&service.epoch_holds);
        let watch = &queue.workers[0];
        assert_eq!(watch.delay, RELEASE_RETRY_MAX_INTERVAL);
        assert!(
            watch.next_try > Instant::now(),
            "unanswered releases must back off"
        );
    }

    pub(crate) async fn wait_quota(service: &OpenCopyService, bytes: u64) {
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        while Instant::now() < deadline {
            if service.kernel.quota().usage().live_bytes == bytes {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        }
        assert_eq!(service.kernel.quota().usage().live_bytes, bytes);
    }

    pub(crate) async fn shutdown(
        workbench: Arc<Workbench>,
        worker: Arc<prisena_format_plugin_host::WorkerConnection>,
        runtime: std::thread::JoinHandle<
            Result<(), prisena_format_worker_runtime::GrpcRuntimeError>,
        >,
    ) {
        tokio::task::spawn_blocking(move || {
            workbench.close_browser();
            workbench.shutdown().unwrap();
            let _ = worker.shutdown();
            crate::host::tests::clear_copy_test_registry(&workbench);
            let _ = runtime.join();
        })
        .await
        .unwrap();
    }
}
