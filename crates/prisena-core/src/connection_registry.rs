//! Application-wide Connection registry authority.
//!
//! This module is the registry workflow that turns non-secret user intent into
//! durable Connection and Mounted Root records. It owns native
//! identity allocation and projects restored records as unchecked without
//! resolving credentials or performing remote I/O. Vault-static intent
//! stops at an explicit native handoff until the native input presenter and
//! credential-vault operation bundle are composed.

pub mod ftps_access;
pub mod hdfs_access;
pub mod sftp_access;

use crate::application_preferences::{
    AppearanceMode, ApplicationSettingsView, CodeTheme, EffectiveEvidence, EffectiveOpenBudget,
    EffectiveQueryEngine, EvidenceSetting, OpenBudgetSetting, QueryEngineSetting, SettingsDomain,
    WorkerJobSetting,
};
use crate::application_settings::{
    Addressing, ConnectionAccessV1, ConnectionEndpoint, ConnectionRecord, CredentialBinding,
    CredentialSource, MountedRootRecord, MountedRootScopeV1, NativeSettings,
    PortablePreferenceSections, PortableSettingsError, RegionBinding, S3ConnectionAccessV1,
    S3MountedRootV1, SettingsApplyError, SettingsMutation, TransportSecurity,
};
use crate::ftps_certificate::{FtpsCertificateObservationProjection, FtpsCertificateObservations};
pub use crate::ftps_credential::NativeFtpsCredential;
use crate::ftps_settings::{
    FtpsCertificateTrustV1, FtpsConnectionSettingsV1, FtpsModeV1, FtpsMountedRootSettingsV1,
};
pub use crate::hdfs_credential::NativeHdfsCredential;
use crate::hdfs_settings::{HdfsConnectionSettingsV1, HdfsMountedRootSettingsV1};
pub use crate::sftp_credential::NativeSftpCredential;
use crate::sftp_host_key::{SftpHostKeyObservationProjection, SftpHostKeyObservations};
use crate::sftp_settings::{
    SftpAuthenticationMethodV1, SftpConnectionSettingsV1, SftpHostKeyTrustV1,
    SftpMountedRootSettingsV1,
};
use schemars::JsonSchema;
use serde::Serialize;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Notify;
use zeroize::Zeroizing;

use prisena_format_plugin_contract::WorkerJobSettingsV1;

type CredentialNow = Arc<dyn Fn() -> SystemTime + Send + Sync>;

pub type HdfsConnectionCheckSubmitter =
    hdfs_access::supervisor::HdfsCheckSubmitter<hdfs_access::supervisor::AggregateDriverPayment>;

/// A native unlock waiter paid before polling or boxing it. It shares the
/// original aggregate's 32 queue slots with admitted operations. Dropping the
/// waiter destroys its future before refund; no network deadline runs while a
/// person interacts with the sheet. The vault still owns its native presenter.
pub struct HdfsCheckUnlock<F: Future> {
    future: Option<Pin<Box<F>>>,
    payment: crate::hdfs_account::PersistentReservation,
}

impl<F: Future> HdfsCheckUnlock<F> {
    pub fn reserve(
        future: F,
        retained_request_bytes: usize,
    ) -> Result<Self, hdfs_access::HdfsAccessFailure> {
        use hdfs_access::HdfsAccessFailure as Failure;
        let layout = std::alloc::Layout::new::<Self>()
            .extend(std::alloc::Layout::new::<F>())
            .and_then(|(layout, _)| {
                layout.extend(std::alloc::Layout::array::<u8>(retained_request_bytes)?)
            })
            .map_err(|_| Failure::Funding)?
            .0
            .pad_to_align();
        let payment = crate::hdfs_account::HdfsAggregate::global()
            .reserve_pending_host_check(layout)
            .map_err(|_| Failure::Funding)?;
        Ok(Self {
            future: Some(Box::pin(future)),
            payment,
        })
    }
}

impl<F: Future> Future for HdfsCheckUnlock<F> {
    type Output = F::Output;

    fn poll(
        self: Pin<&mut Self>,
        context: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        let this = self.get_mut();
        let result = this
            .future
            .as_mut()
            .expect("unlock waiter polled after completion")
            .as_mut()
            .poll(context);
        if result.is_ready() {
            drop(this.future.take());
        }
        result
    }
}

impl<F: Future> Drop for HdfsCheckUnlock<F> {
    fn drop(&mut self) {
        drop(self.future.take());
        self.payment.retired_after_owned_drop();
    }
}

struct HdfsCheckRuntimeStop {
    stopped: AtomicBool,
    discovery_started: AtomicBool,
    changed: Notify,
}

/// Application routing for the one HD-1 process driver. Construct lazily on a
/// blocking Host thread, only for an explicit opt-in HDFS Check. The dedicated
/// thread continuously drives the closed runtime through actual driver join.
/// D-H2's runtime/allocator residual also covers OS thread/runtime internals;
/// this payment covers these additional Rust owners, not thread stack or RSS.
pub struct HdfsConnectionCheckRuntime {
    submitter: Option<HdfsConnectionCheckSubmitter>,
    stop: Option<Arc<HdfsCheckRuntimeStop>>,
    thread: Option<std::thread::JoinHandle<Result<(), hdfs_access::HdfsAccessFailure>>>,
    host: Option<tokio::runtime::Handle>,
    readers: Option<hdfs_access::HdfsReaderRunners>,
    payment: crate::hdfs_account::PersistentReservation,
}

/// Native handle to the same continuously driven, closed Host runtime used by
/// Connection Check. No caller can substitute a Tokio Builder or executor.
pub struct HdfsDiscoveryRuntime {
    pub(crate) host: tokio::runtime::Handle,
}

impl HdfsConnectionCheckRuntime {
    pub fn start() -> Result<Self, hdfs_access::HdfsAccessFailure> {
        use hdfs_access::HdfsAccessFailure as Failure;
        use hdfs_access::supervisor::process::{
            DriverTaskQualification, HdfsHostRuntime, HdfsProcessDriver,
        };
        let (layout, _) = std::alloc::Layout::new::<Self>()
            .extend(std::alloc::Layout::new::<(
                usize,
                usize,
                HdfsCheckRuntimeStop,
            )>())
            .map_err(|_| Failure::Funding)?;
        let closure_layout = connection_thread_layout();
        let future_layout = connection_loop_layout();
        let bytes = layout
            .pad_to_align()
            .size()
            .checked_add(closure_layout.size())
            .and_then(|n| n.checked_add(future_layout.size()))
            .and_then(|n| n.checked_add(std::mem::size_of::<usize>())) // explicit Box::pin pointer
            .and_then(|n| n.checked_add(std::mem::size_of::<String>() + "prisena-hdfs-check".len()))
            .and_then(|n| n.checked_add(crate::hdfs_account::MUTEX_BACKING_BYTES))
            .ok_or(Failure::Funding)?;
        let layout = std::alloc::Layout::from_size_align(
            bytes,
            layout
                .align()
                .max(closure_layout.align())
                .max(future_layout.align()),
        )
        .map_err(|_| Failure::Funding)?;
        let mut payment = crate::hdfs_account::HdfsAggregate::global()
            .reserve_persistent_owned(layout)
            .map_err(|_| Failure::Funding)?;
        let prepared = (|| {
            let runtime = HdfsHostRuntime::new_for_compiled_reader()?;
            let qualification = DriverTaskQualification::selected(&runtime)?;
            let (submitter, driver) = HdfsProcessDriver::start(runtime.handle(), &qualification)?;
            let stop = Arc::new(HdfsCheckRuntimeStop {
                stopped: AtomicBool::new(false),
                discovery_started: AtomicBool::new(false),
                changed: Notify::new(),
            });
            let host = runtime.handle().clone();
            let readers = runtime.reader_runners();
            let thread_stop = Arc::clone(&stop);
            let thread = std::thread::Builder::new()
                .name("prisena-hdfs-check".into())
                .spawn(connection_thread((
                    runtime,
                    driver,
                    thread_stop,
                    readers.clone(),
                )))
                .map_err(|_| Failure::TaskFailed)?;
            Ok((submitter, stop, thread, host, readers))
        })();
        match prepared {
            Ok((submitter, stop, thread, host, readers)) => Ok(Self {
                submitter: Some(submitter),
                stop: Some(stop),
                thread: Some(thread),
                host: Some(host),
                readers: Some(readers),
                payment,
            }),
            Err(error) => {
                // HD-1 retains any unjoined driver/task claim on spawn failure.
                // These wrapper owners themselves have actually been destroyed.
                payment.retired_after_owned_drop();
                Err(error)
            }
        }
    }

    pub fn submitter(
        &self,
    ) -> Result<HdfsConnectionCheckSubmitter, hdfs_access::HdfsAccessFailure> {
        if self
            .stop
            .as_ref()
            .is_none_or(|stop| stop.stopped.load(Ordering::Acquire))
        {
            return Err(hdfs_access::HdfsAccessFailure::Canceled);
        }
        self.submitter
            .as_ref()
            .ok_or(hdfs_access::HdfsAccessFailure::Canceled)?
            .try_clone()
    }

    pub fn discovery_runtime(
        &self,
    ) -> Result<HdfsDiscoveryRuntime, hdfs_access::HdfsAccessFailure> {
        let stop = self
            .stop
            .as_ref()
            .ok_or(hdfs_access::HdfsAccessFailure::Canceled)?;
        if stop.stopped.load(Ordering::Acquire) {
            return Err(hdfs_access::HdfsAccessFailure::Canceled);
        }
        let host = self
            .host
            .as_ref()
            .ok_or(hdfs_access::HdfsAccessFailure::Canceled)?
            .clone();
        stop.discovery_started.store(true, Ordering::Release);
        Ok(HdfsDiscoveryRuntime { host })
    }
    /// Native-only access to the same fixed registry; missing real Source/Job
    /// capture still returns Unavailable before queueing any task.
    pub fn reader_runners(
        &self,
    ) -> Result<hdfs_access::HdfsReaderRunners, hdfs_access::HdfsAccessFailure> {
        if self
            .stop
            .as_ref()
            .is_none_or(|s| s.stopped.load(Ordering::Acquire))
        {
            return Err(hdfs_access::HdfsAccessFailure::Canceled);
        }
        self.readers
            .as_ref()
            .cloned()
            .ok_or(hdfs_access::HdfsAccessFailure::Canceled)
    }
}

impl Drop for HdfsConnectionCheckRuntime {
    fn drop(&mut self) {
        if let Some(stop) = &self.stop {
            stop.stopped.store(true, Ordering::Release);
            stop.changed.notify_waiters();
        }
        if let Some(thread) = self.thread.take() {
            match thread.join() {
                Ok(Ok(())) => {}
                _ => self.payment.abandon(),
            }
        }
        drop(self.submitter.take());
        drop(self.host.take());
        drop(self.readers.take());
        drop(self.stop.take());
        self.payment.retired_after_owned_drop();
    }
}

type HdfsConnectionThreadInputs = (
    hdfs_access::supervisor::process::HdfsHostRuntime,
    hdfs_access::supervisor::process::HdfsProcessDriver,
    Arc<HdfsCheckRuntimeStop>,
    hdfs_access::HdfsReaderRunners,
);
fn connection_thread(
    (runtime, driver, stop, readers): HdfsConnectionThreadInputs,
) -> impl FnOnce() -> Result<(), hdfs_access::HdfsAccessFailure> + Send + 'static {
    move || runtime.block_on(Box::pin(connection_loop((driver, stop, readers))))?
}
type HdfsConnectionLoopInputs = (
    hdfs_access::supervisor::process::HdfsProcessDriver,
    Arc<HdfsCheckRuntimeStop>,
    hdfs_access::HdfsReaderRunners,
);
async fn connection_loop(
    (driver, stop, readers): HdfsConnectionLoopInputs,
) -> Result<(), hdfs_access::HdfsAccessFailure> {
    use hdfs_access::{HdfsAccessFailure as Failure, supervisor::process::DriverJoinOutcome};
    let mut reader_fault = None;
    loop {
        let changed = stop.changed.notified();
        tokio::pin!(changed);
        changed.as_mut().enable();
        if stop.stopped.load(Ordering::Acquire) {
            break;
        }
        tokio::select! {
            _ = &mut changed => {},
            joined = readers.drive_one() => if let Err(error) = joined { reader_fault = Some(error); break; },
        }
    }
    stop.stopped.store(true, Ordering::Release);
    stop.changed.notify_waiters();
    // Keep Runtime::block_on and its IO/timers driving until every actual
    // blocking runner and its independently executed vault/prep have joined.
    if let Err(error) = readers.shutdown().await {
        reader_fault = Some(error);
    }
    let discovery = async {
        if stop.discovery_started.load(Ordering::Acquire) {
            loop {
                let deadline = std::time::Instant::now() + Duration::from_secs(15);
                match crate::workspace_browser::driver::hdfs::runtime::shutdown_discovery_until(
                    deadline,
                )
                .await
                {
                    Ok(()) => break,
                    Err(Failure::Deadline) => continue,
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(())
    };
    let (report, discovery) = tokio::join!(driver.shutdown(), discovery);
    discovery?;
    let driver_result = match report?.outcome {
        DriverJoinOutcome::Completed(result) => result,
        DriverJoinOutcome::TaskFailed => Err(Failure::TaskFailed),
    };
    driver_result?;
    match reader_fault {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
fn connection_thread_layout() -> std::alloc::Layout {
    fn of<A, F>(_: fn(A) -> F) -> std::alloc::Layout {
        std::alloc::Layout::new::<F>()
    }
    of(connection_thread)
}
fn connection_loop_layout() -> std::alloc::Layout {
    fn of<A, F>(_: fn(A) -> F) -> std::alloc::Layout {
        std::alloc::Layout::new::<F>()
    }
    of(connection_loop)
}

/// The sole application-wide owner of current Connection configuration.
pub struct ConnectionAuthority {
    settings: NativeSettings,
    revision_gates: HashMap<RevisionKey, Weak<RevocationGate>>,
    credential_now: CredentialNow,
    native_credential_store: Option<NativeCredentialStore>,
    pending_worker_revision_fences: BTreeSet<String>,
    /// Native SFTP host-key observations; runtime state, never persisted.
    sftp_host_keys: Arc<SftpHostKeyObservations>,
    /// Native FTPS certificate observations; runtime state, never persisted.
    ftps_certificates: Arc<FtpsCertificateObservations>,
    hdfs_mount_namespace: hdfs_access::HdfsMountNamespace,
}

/// One safe, immutable registry projection for a renderer or native caller.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionRegistrySnapshot {
    pub document_revision: u64,
    pub connections: Vec<ConnectionProjection>,
    pub mounted_roots: Vec<MountedRootProjection>,
    pub connection_deletion_tombstone_count: usize,
    pub credential_cleanup_tombstone_count: usize,
}

/// One typed application-preference intent the settings surface may submit.
/// There is deliberately no generic key-value passthrough.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PreferenceMutation {
    SetAppearanceMode {
        mode: Option<AppearanceMode>,
    },
    SetCodeTheme {
        theme: Option<CodeTheme>,
    },
    SetHighRefreshRate {
        value: Option<bool>,
    },
    SetQueryEngineSetting {
        setting: QueryEngineSetting,
    },
    SetOpenBudgetSetting {
        setting: OpenBudgetSetting,
    },
    SetEvidenceSetting {
        setting: EvidenceSetting,
    },
    SetWorkerJobSetting {
        setting: WorkerJobSetting,
    },
    SetPluginDefault {
        format_id: String,
        plugin_id: Option<String>,
    },
    ResetSettingsDomain {
        domain: SettingsDomain,
    },
}

/// One current Connection without credential material or a reusable client.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionProjection {
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub connection_id: String,
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub display_name: String,
    pub presentation_order: u32,
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub connection_revision: String,
    pub access: ConnectionAccessV1,
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub credential_binding_id: String,
    pub credential_source: CredentialSource,
    pub availability: ConnectionAvailability,
    /// SFTP only: the natively confirmed host key of the current endpoint.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_key_trust: Option<SftpHostKeyTrustV1>,
    /// SFTP only: the latest key exchange that stopped before
    /// authentication, awaiting explicit native confirmation or clearing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_key_observation: Option<SftpHostKeyObservationProjection>,
    /// SFTP only: when this process last saw the trusted key match.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = 9007199254740991u64))]
    pub host_key_matched_at_unix_ms: Option<u64>,
    /// FTPS only: the natively confirmed end-entity certificate of the
    /// current endpoint.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate_trust: Option<FtpsCertificateTrustV1>,
    /// FTPS only: the latest certificate that stopped a connection before
    /// `USER`/`PASS`, awaiting explicit native confirmation or clearing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub certificate_observation: Option<FtpsCertificateObservationProjection>,
    /// FTPS only: when this process last saw the trusted certificate match.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 0, max = 9007199254740991u64))]
    pub certificate_matched_at_unix_ms: Option<u64>,
}

/// One durable Mounted Root Specification, not a live Window Root.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MountedRootProjection {
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub mount_id: String,
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub connection_id: String,
    #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
    pub display_name: String,
    pub root: MountedRootScopeV1,
}

/// Sanitized current-source availability. Restored records begin unchecked.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ConnectionAvailability {
    Unchecked,
    Ready,
    Missing,
    Locked,
    Expired,
    Unavailable,
    Misconfigured,
    Revoked,
}

/// The only claim made by a Connection Check.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum ConnectionCheckProof {
    LocalConstructionOnly,
}

/// One safe Connection Check outcome. It is not remote authentication proof.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionCheckOutcome {
    pub availability: ConnectionAvailability,
    pub proof: ConnectionCheckProof,
}

/// A request for one capability scoped only by committed registry identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccessIntent {
    pub connection_id: String,
    pub connection_revision: String,
    pub target: RegistryDerivedTarget,
}

/// A target that native registry state, rather than a URL payload, resolves.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RegistryDerivedTarget {
    MountedRoot { mount_id: String },
}

/// One opaque, non-serializable capability for later remote access.
pub struct AccessLease {
    gate: Arc<RevocationGate>,
    _connection: BoundConnectionRevision,
    _target: BoundTarget,
    _generation: CredentialGeneration,
    credential_now: CredentialNow,
}

/// One retained, non-secret Session binding. It keeps the exact Connection
/// Revision, Credential Binding and Mount relationship alive without resolving
/// or retaining a credential Generation while a Worker Job is queued.
pub struct SessionSourceAuthority {
    gate: Arc<RevocationGate>,
    connection: BoundConnectionRevision,
    target: BoundTarget,
}

/// One exact-Revision capability for the optional account-level Bucket
/// Discovery operation. It intentionally carries no Mounted Root target and
/// cannot be converted into a data-plane object scope.
pub struct ConnectionDiscoveryLease {
    gate: Arc<RevocationGate>,
    _connection: BoundConnectionRevision,
    _generation: CredentialGeneration,
    credential_now: CredentialNow,
}

/// Opaque native intent for reacquiring a fresh credential Generation for one
/// still-live Session's exact Connection Revision and resolved target. It is
/// never serializable and contains no credential bytes.
#[derive(Clone)]
pub struct SessionAccessIntent {
    gate: Arc<RevocationGate>,
    connection: BoundConnectionRevision,
    target: BoundTarget,
}

/// One in-flight fresh credential resolution for an exact retained Session
/// binding. Construction reserves that binding before the caller releases its
/// registry lock; resolution can then await native credential I/O without
/// blocking Connection mutation or revocation.
pub struct SessionCredentialResolution {
    gate: Arc<RevocationGate>,
    connection: BoundConnectionRevision,
    target: BoundTarget,
    resolver: CredentialResolver,
    reservation_active: bool,
}

/// A request or result rejected by its lease gate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccessLeaseError {
    Expired,
    Revoked,
}

/// Bounded safe evidence from explicit prior-Revision revocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RevocationOutcome {
    pub revoked_revision_count: usize,
    pub affected_active_lease_count: usize,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct RevisionKey {
    connection_id: String,
    connection_revision: String,
}

#[derive(Debug)]
struct RevocationGate {
    credential_binding_id: String,
    revoked: AtomicBool,
    changed: Notify,
    active_leases: AtomicUsize,
}

impl RevocationGate {
    fn revoke(&self) -> bool {
        let first = !self.revoked.swap(true, Ordering::AcqRel);
        self.changed.notify_waiters();
        first
    }
}

#[derive(Clone)]
struct BoundConnectionRevision {
    _connection_id: String,
    _display_name: String,
    _connection_revision: String,
    _endpoint: ConnectionEndpoint,
    _addressing: Addressing,
    _transport: TransportSecurity,
    _credential_binding_id: String,
    _credential_source: CredentialSource,
}

#[derive(Clone)]
struct BoundTarget {
    _mount_id: String,
    _bucket: String,
    _prefix: String,
    _region_binding: RegionBinding,
}

enum CredentialGeneration {
    Anonymous,
    AwsStatic(CredentialSecret),
}

/// The private, one-shot construction material consumed by the concrete S3
/// adapter. It is deliberately neither serializable nor debuggable, and no
/// renderer-facing projection can obtain it.
pub(crate) struct RemoteLeaseMaterial {
    pub(crate) connection_id: String,
    pub(crate) connection_display_name: String,
    pub(crate) connection_revision: String,
    pub(crate) credential_binding_id: String,
    pub(crate) endpoint: ConnectionEndpoint,
    pub(crate) addressing: Addressing,
    pub(crate) transport: TransportSecurity,
    pub(crate) mount_id: String,
    pub(crate) bucket: String,
    pub(crate) prefix: String,
    pub(crate) region_binding: RegionBinding,
    pub(crate) credential: RemoteCredentialMaterial,
    pub(crate) credential_expires_at: Option<SystemTime>,
}

/// Exact non-secret remote location installed in one trusted Worker epoch.
pub(crate) struct RemoteSessionBindingMaterial {
    pub(crate) connection_id: String,
    pub(crate) connection_display_name: String,
    pub(crate) connection_revision: String,
    pub(crate) credential_binding_id: String,
    pub(crate) endpoint: ConnectionEndpoint,
    pub(crate) addressing: Addressing,
    pub(crate) transport: TransportSecurity,
    pub(crate) mount_id: String,
    pub(crate) bucket: String,
    pub(crate) prefix: String,
    pub(crate) region_binding: RegionBinding,
}

/// Private construction material for account-level Bucket Discovery. Unlike
/// `RemoteLeaseMaterial`, it has no bucket, prefix, or Mount identity and
/// therefore cannot construct a data-plane scope.
pub(crate) struct RemoteDiscoveryMaterial {
    pub(crate) connection_revision: String,
    pub(crate) endpoint: ConnectionEndpoint,
    pub(crate) addressing: Addressing,
    pub(crate) transport: TransportSecurity,
    pub(crate) credential: RemoteCredentialMaterial,
}

pub(crate) enum RemoteCredentialMaterial {
    Anonymous,
    AwsStatic {
        access_key_id: Zeroizing<String>,
        secret_access_key: Zeroizing<String>,
        session_token: Option<Zeroizing<String>>,
    },
}

struct CredentialSecret {
    _access_key_id: Zeroizing<String>,
    _secret_access_key: Zeroizing<String>,
    _session_token: Option<Zeroizing<String>>,
    expires_at: Option<SystemTime>,
}

/// One bounded, zeroizing vault value. It has no serializable or revealing
/// debug representation and is addressed only by the separate opaque Binding ID.
pub struct NativeCredentialPayload(Zeroizing<Vec<u8>>);

/// A static credential submitted by the owner-Window native AppKit sheet.
/// This value exists only inside native Rust and is never an IPC DTO.
pub struct NativeStaticCredential {
    secret: CredentialSecret,
}

/// A one-shot owner-Window presenter injected by the Tauri platform adapter.
pub struct NativeStaticCredentialPresenter {
    present: Option<NativeStaticCredentialPresent>,
}

/// The native sheet either submits one zeroizing secret or changes nothing.
pub enum NativeStaticCredentialPromptOutcome {
    Canceled,
    Submitted(NativeStaticCredential),
    SubmittedHdfs(NativeHdfsCredential),
    SubmittedSftp(NativeSftpCredential),
    SubmittedFtps(NativeFtpsCredential),
}

/// Sanitized native sheet failure; cancellation is a normal prompt outcome.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeCredentialPresentationError {
    OwnerWindowUnavailable,
    InvalidInput,
    HdfsKeytabUnreadable,
    HdfsKeytabUnsupportedFile,
    HdfsKeytabChanged,
    HdfsKeytabInvalid,
    SftpKeyUnreadable,
    SftpKeyUnsupportedFile,
    SftpKeyChanged,
    /// RSA/DSA/security-key/certificate keys, other formats or an unbounded
    /// key derivation, refused by the Driver's own rule before the vault.
    SftpKeyUnsupported,
    SftpPassphraseRequired,
    SftpPassphraseIncorrect,
    /// An FTPS password holding CR, LF or NUL, which no control line carries.
    FtpsPasswordUnrepresentable,
    PlatformUnavailable,
}

/// Sanitized exact-binding vault failure. Database diagnostics, statements and
/// credential values never cross this error boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeCredentialStoreError {
    Missing,
    Locked,
    Duplicate,
    Misconfigured,
    Unavailable,
}

/// A native secret or bounded vault payload rejected before use.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeStaticCredentialError {
    Invalid,
}

/// Identifies only the failed native store operation, never its query/value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeCredentialStoreOperation {
    Stage,
    Read,
    Delete,
}

/// Safe bounded evidence from one cleanup reconciliation pass.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CredentialCleanupOutcome {
    pub document_revision: u64,
    pub deleted_binding_count: usize,
    pub deferred_active_binding_count: usize,
    pub failed_binding_count: usize,
    pub completed_deletion_count: usize,
}

type NativeCredentialFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;
type NativeCredentialAdd = dyn Fn(
        String,
        NativeCredentialPayload,
    ) -> NativeCredentialFuture<Result<(), NativeCredentialStoreError>>
    + Send
    + Sync;
type NativeCredentialRead = dyn Fn(
        String,
    ) -> NativeCredentialFuture<Result<NativeCredentialPayload, NativeCredentialStoreError>>
    + Send
    + Sync;
type NativeHdfsCredentialRead = dyn Fn(
        hdfs_access::HdfsVaultReadHold,
    ) -> NativeCredentialFuture<
        Result<hdfs_access::HdfsVaultReadResult, NativeCredentialStoreError>,
    > + Send
    + Sync;
type NativeCredentialDelete =
    dyn Fn(String) -> NativeCredentialFuture<Result<(), NativeCredentialStoreError>> + Send + Sync;
type NativeStaticCredentialPresent = Box<
    dyn FnOnce() -> NativeCredentialFuture<
            Result<NativeStaticCredentialPromptOutcome, NativeCredentialPresentationError>,
        > + Send,
>;

/// Exact-binding credential-vault operations. Locking the store blocks future
/// reads while previously issued credential Generations remain independent.
#[derive(Clone)]
pub struct NativeCredentialStore {
    add: Arc<NativeCredentialAdd>,
    read: Arc<NativeCredentialRead>,
    hdfs_read: Option<Arc<NativeHdfsCredentialRead>>,
    delete: Arc<NativeCredentialDelete>,
}

pub(crate) const MAX_NATIVE_CREDENTIAL_PAYLOAD_BYTES: usize = 64 * 1024;
const MAX_ACCESS_KEY_ID_BYTES: usize = 8 * 1024;
const MAX_SECRET_ACCESS_KEY_BYTES: usize = 16 * 1024;
const MAX_SESSION_TOKEN_BYTES: usize = 32 * 1024;
const NATIVE_CREDENTIAL_MAGIC: &[u8; 4] = b"PSKC";
const NATIVE_CREDENTIAL_LEGACY_VERSION: u8 = 1;
const NATIVE_CREDENTIAL_VERSION: u8 = 2;
const NATIVE_CREDENTIAL_LEGACY_HEADER_BYTES: usize = 17;
const NATIVE_CREDENTIAL_HEADER_BYTES: usize = 29;
const ABSENT_SESSION_TOKEN_LENGTH: u32 = u32::MAX;
const ABSENT_EXPIRY_SECONDS: u64 = u64::MAX;

#[derive(Clone)]
struct CredentialResolver {
    credential_now: CredentialNow,
    native_credential_store: Option<NativeCredentialStore>,
}

/// A non-secret semantic registry change.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ConnectionChangeIntent {
    /// Non-secret HDFS configuration; every creation requires native import.
    CreateHdfsConnection {
        expected_document_revision: u64,
        display_name: String,
        presentation_order: u32,
        config: HdfsConnectionSettingsV1,
    },
    /// A replacement imports a new keytab and commits a new Binding/Revision.
    ReplaceHdfsConnectionAccess {
        expected_document_revision: u64,
        connection_id: String,
        expected_connection_revision: String,
        config: HdfsConnectionSettingsV1,
    },
    /// Non-secret SFTP configuration (WP10b); every creation requires
    /// native password or private-key entry into the vault.
    CreateSftpConnection {
        expected_document_revision: u64,
        display_name: String,
        presentation_order: u32,
        config: SftpConnectionSettingsV1,
    },
    /// Replacing SFTP access always enters a new secret and commits a new
    /// Binding/Revision; the same endpoint keeps its confirmed host key.
    ReplaceSftpConnectionAccess {
        expected_document_revision: u64,
        connection_id: String,
        expected_connection_revision: String,
        config: SftpConnectionSettingsV1,
    },
    /// Non-secret FTPS configuration (WP11b); every creation requires
    /// native password entry into the vault.
    CreateFtpsConnection {
        expected_document_revision: u64,
        display_name: String,
        presentation_order: u32,
        config: FtpsConnectionSettingsV1,
    },
    /// Replacing FTPS access always enters a new password and commits a new
    /// Binding/Revision; the same endpoint keeps its confirmed certificate.
    ReplaceFtpsConnectionAccess {
        expected_document_revision: u64,
        connection_id: String,
        expected_connection_revision: String,
        config: FtpsConnectionSettingsV1,
    },
    CreateConnection {
        expected_document_revision: u64,
        display_name: String,
        presentation_order: u32,
        endpoint: ConnectionEndpoint,
        addressing: Addressing,
        transport: TransportSecurity,
        credential_source: CredentialSourceIntent,
    },
    UpdateConnectionPresentation {
        expected_document_revision: u64,
        connection_id: String,
        display_name: String,
        presentation_order: u32,
    },
    ReplaceConnectionAccess {
        expected_document_revision: u64,
        connection_id: String,
        expected_connection_revision: String,
        endpoint: ConnectionEndpoint,
        addressing: Addressing,
        transport: TransportSecurity,
        credential: CredentialChangeIntent,
    },
    DeleteConnection {
        expected_document_revision: u64,
        connection_id: String,
        expected_connection_revision: String,
    },
    CreateHdfsMountedRoot {
        expected_document_revision: u64,
        connection_id: String,
        display_name: String,
        root: HdfsMountedRootSettingsV1,
    },
    UpdateHdfsMountedRoot {
        expected_document_revision: u64,
        mount_id: String,
        display_name: String,
        root: HdfsMountedRootSettingsV1,
    },
    CreateSftpMountedRoot {
        expected_document_revision: u64,
        connection_id: String,
        display_name: String,
        root: SftpMountedRootSettingsV1,
    },
    UpdateSftpMountedRoot {
        expected_document_revision: u64,
        mount_id: String,
        display_name: String,
        root: SftpMountedRootSettingsV1,
    },
    CreateFtpsMountedRoot {
        expected_document_revision: u64,
        connection_id: String,
        display_name: String,
        root: FtpsMountedRootSettingsV1,
    },
    UpdateFtpsMountedRoot {
        expected_document_revision: u64,
        mount_id: String,
        display_name: String,
        root: FtpsMountedRootSettingsV1,
    },
    CreateMountedRoot {
        expected_document_revision: u64,
        connection_id: String,
        display_name: String,
        bucket: String,
        prefix: String,
        region_binding: RegionBinding,
    },
    UpdateMountedRoot {
        expected_document_revision: u64,
        mount_id: String,
        display_name: String,
        bucket: String,
        prefix: String,
        region_binding: RegionBinding,
    },
    ForgetMountedRoot {
        expected_document_revision: u64,
        mount_id: String,
    },
}

/// An explicit source selection; none of these variants falls through.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CredentialSourceIntent {
    VaultStatic,
    Anonymous,
}

/// Whether an access edit retains or replaces its exact Credential Binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CredentialChangeIntent {
    KeepCurrent,
    Replace(CredentialSourceIntent),
}

/// One validated, non-secret native credential change. The shell may retain
/// this opaque, one-shot intent while collecting owner-Window input without
/// holding the registry mutex. Applying it always revalidates the settings
/// revision and complete candidate before any credential is staged.
enum PreparedCredentialKind {
    AwsStatic,
    HdfsKeytab { client_principal: String },
    Sftp(SftpCredentialPrompt),
    Ftps(FtpsCredentialPrompt),
}

/// The non-secret facts an FTPS password sheet shows natively: which
/// endpoint, TLS mode and user the password is for.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FtpsCredentialPrompt {
    pub host: String,
    pub port: u16,
    pub mode: FtpsModeV1,
    pub username: String,
}

impl FtpsCredentialPrompt {
    fn for_config(config: &FtpsConnectionSettingsV1) -> Self {
        Self {
            host: config.host().to_owned(),
            port: config.port(),
            mode: config.mode(),
            username: config.username().to_owned(),
        }
    }
}

/// The non-secret facts an SFTP credential sheet shows natively: which
/// endpoint and user the secret is for, and which method to collect.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SftpCredentialPrompt {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub method: SftpAuthenticationMethodV1,
}

impl SftpCredentialPrompt {
    fn for_config(config: &SftpConnectionSettingsV1) -> Self {
        Self {
            host: config.host().to_owned(),
            port: config.port(),
            username: config.username().to_owned(),
            method: config.authentication(),
        }
    }
}

pub struct PreparedNativeStaticChange {
    credential_kind: PreparedCredentialKind,
    expected_document_revision: u64,
    credential_binding_id: String,
    mutation: SettingsMutation,
    target: ConnectionMutationTarget,
}

impl PreparedNativeStaticChange {
    /// The validated immutable client shown by the native keytab confirmation.
    /// Neither renderer metadata nor the presenter chooses another principal.
    pub fn hdfs_client_principal(&self) -> Option<&str> {
        match &self.credential_kind {
            PreparedCredentialKind::AwsStatic
            | PreparedCredentialKind::Sftp(_)
            | PreparedCredentialKind::Ftps(_) => None,
            PreparedCredentialKind::HdfsKeytab { client_principal } => Some(client_principal),
        }
    }

    /// The validated immutable SFTP endpoint, user and method the native
    /// credential sheet collects for. The presenter chooses none of them.
    pub fn sftp_prompt(&self) -> Option<&SftpCredentialPrompt> {
        match &self.credential_kind {
            PreparedCredentialKind::Sftp(prompt) => Some(prompt),
            PreparedCredentialKind::AwsStatic
            | PreparedCredentialKind::HdfsKeytab { .. }
            | PreparedCredentialKind::Ftps(_) => None,
        }
    }

    /// The validated immutable FTPS endpoint, mode and user the native
    /// password sheet collects for. The presenter chooses none of them.
    pub fn ftps_prompt(&self) -> Option<&FtpsCredentialPrompt> {
        match &self.credential_kind {
            PreparedCredentialKind::Ftps(prompt) => Some(prompt),
            PreparedCredentialKind::AwsStatic
            | PreparedCredentialKind::HdfsKeytab { .. }
            | PreparedCredentialKind::Sftp(_) => None,
        }
    }
}

/// Safe result of the deep registry mutation entry point.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConnectionMutationOutcome {
    Applied(ConnectionMutationReceipt),
    NativeStaticCredentialHandoffRequired,
    NativeStaticCredentialCanceled,
}

/// One durable or exact-no-op registry result.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionMutationReceipt {
    pub document_revision: u64,
    pub changed: bool,
    pub target: ConnectionMutationTarget,
}

/// Native identities affected by one registry transition.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ConnectionMutationTarget {
    #[serde(rename_all = "camelCase")]
    Connection {
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        connection_id: String,
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        connection_revision: String,
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        credential_binding_id: String,
    },
    #[serde(rename_all = "camelCase")]
    MountedRoot {
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        mount_id: String,
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        connection_id: String,
    },
    #[serde(rename_all = "camelCase")]
    DeletedConnection {
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        connection_id: String,
    },
    #[serde(rename_all = "camelCase")]
    ForgottenMountedRoot {
        #[schemars(regex = "prisena_model::wire::NON_EMPTY_PATTERN")]
        mount_id: String,
    },
}

/// A registry intent rejected before a capability or credential could exist.
#[derive(Debug)]
#[non_exhaustive]
pub enum ConnectionAuthorityError {
    StaleDocumentRevision {
        expected: u64,
        actual: u64,
    },
    UnknownConnection,
    UnknownMountedRoot,
    /// Stored configuration is valid, but this operation is still S3-only.
    UnsupportedProtocol,
    StaleConnectionRevision {
        expected: String,
        actual: String,
    },
    CredentialResolutionUnavailable {
        availability: ConnectionAvailability,
    },
    InvalidSessionAccessIntent,
    NativeCredentialPresentation {
        status: NativeCredentialPresentationError,
    },
    NativeCredentialStore {
        operation: NativeCredentialStoreOperation,
        status: NativeCredentialStoreError,
    },
    NativeCredentialCompensationFailed {
        status: NativeCredentialStoreError,
    },
    /// The SFTP host-key reference is unknown, replaced or no longer about
    /// the current Connection, Revision, endpoint or trust epoch.
    SftpHostKeyObservationStale,
    /// A host certificate cannot become trusted: v1 trusts no CA.
    SftpHostKeyNotConfirmable,
    /// The FTPS certificate reference is unknown, replaced or no longer
    /// about the current Connection, Revision, endpoint or trust epoch.
    FtpsCertificateObservationStale,
    IdentityGeneration(io::Error),
    PortableSettings(PortableSettingsError),
    Settings(SettingsApplyError),
}

impl ConnectionAuthority {
    /// Takes exclusive ownership of a supported, ready settings registry.
    pub fn new(settings: NativeSettings) -> Self {
        let authority = Self {
            settings,
            revision_gates: HashMap::new(),
            credential_now: Arc::new(SystemTime::now),
            native_credential_store: None,
            pending_worker_revision_fences: BTreeSet::new(),
            sftp_host_keys: SftpHostKeyObservations::new(),
            ftps_certificates: FtpsCertificateObservations::new(),
            hdfs_mount_namespace: Default::default(),
        };
        authority.sync_sftp_host_keys();
        authority.sync_ftps_certificates();
        authority
    }

    /// Takes ownership of settings plus the one concrete platform vault
    /// bundle. Constructing the authority performs no vault operation.
    pub fn new_with_native_credential_store(
        settings: NativeSettings,
        native_credential_store: NativeCredentialStore,
    ) -> Self {
        let authority = Self {
            settings,
            revision_gates: HashMap::new(),
            credential_now: Arc::new(SystemTime::now),
            native_credential_store: Some(native_credential_store),
            pending_worker_revision_fences: BTreeSet::new(),
            sftp_host_keys: SftpHostKeyObservations::new(),
            ftps_certificates: FtpsCertificateObservations::new(),
            hdfs_mount_namespace: Default::default(),
        };
        authority.sync_sftp_host_keys();
        authority.sync_ftps_certificates();
        authority
    }

    /// Projects only committed non-secret configuration. This performs no
    /// credential resolution, prompt, vault read, or remote operation.
    pub fn snapshot(&self) -> ConnectionRegistrySnapshot {
        let settings = self.settings.snapshot();
        let mut connections = settings
            .connections()
            .iter()
            .map(|connection| {
                let mut projection = ConnectionProjection::from(connection);
                self.project_sftp_host_key(connection, &mut projection);
                self.project_ftps_certificate(connection, &mut projection);
                projection
            })
            .collect::<Vec<_>>();
        connections.sort_by(|left, right| {
            left.presentation_order
                .cmp(&right.presentation_order)
                .then_with(|| left.connection_id.cmp(&right.connection_id))
        });
        let mut mounted_roots = settings
            .mounted_roots()
            .iter()
            .map(MountedRootProjection::from)
            .collect::<Vec<_>>();
        mounted_roots.sort_by(|left, right| left.mount_id.cmp(&right.mount_id));

        ConnectionRegistrySnapshot {
            document_revision: settings.document_revision(),
            connections,
            mounted_roots,
            connection_deletion_tombstone_count: settings.connection_deletion_tombstone_count(),
            credential_cleanup_tombstone_count: settings.credential_cleanup_tombstone_count(),
        }
    }

    /// Projects every application-wide setting with its effective value,
    /// modified flag, registered default, and the current Settings Document
    /// Revision; whole-plugin defaults for the formats of the described
    /// `plugins`. This resolves no credential and performs no remote operation.
    pub fn application_settings_view(
        &self,
        plugins: &[crate::application_preferences::PluginDefaultCandidate],
    ) -> ApplicationSettingsView {
        self.settings.snapshot().application_settings_view(plugins)
    }

    /// The Query Engine settings in effect, with every registered default
    /// resolved. Read once per Run at the engine construction site.
    pub fn query_engine_settings(&self) -> EffectiveQueryEngine {
        self.settings.snapshot().query_engine().effective()
    }

    /// The Opening & Resources settings in effect, with every registered
    /// default resolved. Adopted by later Open Attempts only.
    pub fn open_budget_settings(&self) -> EffectiveOpenBudget {
        self.settings.snapshot().open_budget().effective()
    }

    pub fn evidence_settings(&self) -> EffectiveEvidence {
        self.settings.snapshot().evidence().effective()
    }

    /// Native source reads only the committed policy revision under the
    /// existing registry guard. No connection/mount projection or String/Vec
    /// owner is built merely to freeze one Job's typed policy.
    #[cfg(target_os = "macos")]
    pub fn native_worker_job_policy_revision(&self) -> u64 {
        self.settings.snapshot().document_revision()
    }

    pub fn worker_job_settings(&self) -> WorkerJobSettingsV1 {
        self.settings.snapshot().worker_jobs().effective()
    }

    pub fn plugin_defaults(&self) -> &crate::application_preferences::PluginDefaultsSection {
        self.settings.snapshot().plugin_defaults()
    }

    /// Applies one typed preference mutation against the exact current Settings
    /// Document Revision. An out-of-range value is refused rather than clamped,
    /// and a value equal to its registered default unsets the stored field. The
    /// described `plugins` register each format's default plugin and scope the
    /// returned view's plugin defaults.
    pub fn apply_preference_mutation(
        &mut self,
        expected_document_revision: u64,
        mutation: PreferenceMutation,
        plugins: &[crate::application_preferences::PluginDefaultCandidate],
    ) -> Result<ApplicationSettingsView, ConnectionAuthorityError> {
        self.ensure_document_revision(expected_document_revision)?;
        let mutation = match mutation {
            PreferenceMutation::SetAppearanceMode { mode } => {
                SettingsMutation::SetAppearanceMode { mode }
            }
            PreferenceMutation::SetCodeTheme { theme } => SettingsMutation::SetCodeTheme { theme },
            PreferenceMutation::SetHighRefreshRate { value } => {
                SettingsMutation::SetHighRefreshRate { value }
            }
            PreferenceMutation::SetQueryEngineSetting { setting } => {
                SettingsMutation::SetQueryEngineSetting { setting }
            }
            PreferenceMutation::SetOpenBudgetSetting { setting } => {
                SettingsMutation::SetOpenBudgetSetting { setting }
            }
            PreferenceMutation::SetEvidenceSetting { setting } => {
                SettingsMutation::SetEvidenceSetting { setting }
            }
            PreferenceMutation::SetWorkerJobSetting { setting } => {
                SettingsMutation::SetWorkerJobSetting { setting }
            }
            PreferenceMutation::SetPluginDefault {
                format_id,
                plugin_id,
            } => SettingsMutation::SetPluginDefault {
                format_id,
                plugin_id,
                plugins: plugins.to_vec(),
            },
            PreferenceMutation::ResetSettingsDomain { domain } => {
                SettingsMutation::ResetSettingsDomain { domain }
            }
        };
        let applied = self.settings.apply(expected_document_revision, mutation);
        if matches!(&applied, Err(SettingsApplyError::CommitIndeterminate(_))) {
            self.invalidate_hdfs_mount_scopes();
        }
        applied.map_err(ConnectionAuthorityError::Settings)?;
        Ok(self.settings.snapshot().application_settings_view(plugins))
    }

    /// Exports preferences plus desired Connection and Mounted Root
    /// configuration. Local identity, credential source/binding, tombstones
    /// and runtime facts are deliberately omitted.
    pub fn export_portable_settings(&self) -> Result<Vec<u8>, ConnectionAuthorityError> {
        self.settings
            .export_portable_settings()
            .map_err(ConnectionAuthorityError::PortableSettings)
    }

    /// Replaces desired configuration from one strict credential-free
    /// portable document. Every local identity is minted here, and imported
    /// Connections receive a fresh missing vault-static binding that must
    /// be explicitly rebound before it can authorize remote I/O.
    pub fn import_portable_settings(
        &mut self,
        expected_document_revision: u64,
        bytes: &[u8],
    ) -> Result<ConnectionRegistrySnapshot, ConnectionAuthorityError> {
        self.ensure_document_revision(expected_document_revision)?;
        let document = NativeSettings::decode_portable_settings(bytes)
            .map_err(ConnectionAuthorityError::PortableSettings)?;
        let appearance = document.appearance.unwrap_or_default();
        let query_engine = document.query_engine.unwrap_or_default();
        let open_budget = document.open_budget.unwrap_or_default();
        let evidence = document.evidence.unwrap_or_default();
        let worker_jobs = document.worker_jobs.unwrap_or_default();
        let plugin_defaults = document.plugin_defaults.unwrap_or_default();
        let mut connections = Vec::with_capacity(document.connections.len());
        let mut mounted_roots = Vec::new();
        for desired in document.connections {
            let connection_id = native_identity("connection")?;
            let connection_revision = native_identity("revision")?;
            let binding_id = native_identity("binding")?;
            mounted_roots.reserve(desired.mounted_roots.len());
            for mounted in desired.mounted_roots {
                mounted_roots.push(MountedRootRecord {
                    mount_id: native_identity("mount")?,
                    connection_id: connection_id.clone(),
                    display_name: mounted.display_name,
                    root: mounted.root,
                });
            }
            connections.push(ConnectionRecord {
                connection_id,
                display_name: desired.display_name,
                presentation_order: desired.presentation_order,
                connection_revision,
                access: desired.access,
                credential_binding: CredentialBinding {
                    binding_id,
                    source: CredentialSource::VaultStatic {},
                },
                host_key_trust: None,
                certificate_trust: None,
            });
        }
        self.replace_desired_settings(
            expected_document_revision,
            connections,
            mounted_roots,
            PortablePreferenceSections {
                appearance,
                query_engine,
                open_budget,
                evidence,
                worker_jobs,
                plugin_defaults,
            },
        )
    }

    /// Explicitly replaces desired configuration with an empty document. It
    /// uses the same deletion/tombstone/revocation transition as import.
    pub fn reset_settings(
        &mut self,
        expected_document_revision: u64,
    ) -> Result<ConnectionRegistrySnapshot, ConnectionAuthorityError> {
        self.replace_desired_settings(
            expected_document_revision,
            Vec::new(),
            Vec::new(),
            Default::default(),
        )
    }

    fn replace_desired_settings(
        &mut self,
        expected_document_revision: u64,
        connections: Vec<ConnectionRecord>,
        mounted_roots: Vec<MountedRootRecord>,
        preferences: PortablePreferenceSections,
    ) -> Result<ConnectionRegistrySnapshot, ConnectionAuthorityError> {
        self.ensure_document_revision(expected_document_revision)?;
        let removed_connection_ids = self
            .settings
            .snapshot()
            .connections()
            .iter()
            .map(|connection| connection.connection_id.clone())
            .collect::<Vec<_>>();
        let receipt = match self.settings.apply(
            expected_document_revision,
            SettingsMutation::ReplaceDesiredConfiguration {
                connections,
                mounted_roots,
                preferences: Box::new(preferences),
            },
        ) {
            Ok(receipt) => receipt,
            Err(error @ SettingsApplyError::CommitIndeterminate(_)) => {
                for connection_id in &removed_connection_ids {
                    self.revoke_all(connection_id);
                }
                return Err(error.into());
            }
            Err(error) => return Err(error.into()),
        };
        if receipt.changed() {
            for connection_id in &removed_connection_ids {
                self.revoke_all(connection_id);
            }
        }
        self.sync_sftp_host_keys();
        self.sync_ftps_certificates();
        Ok(self.snapshot())
    }

    /// Applies one non-secret semantic intent. A vault-static source never
    /// mutates settings here: it explicitly requests the later owner-Window
    /// native Sheet/vault workflow.
    pub fn apply(
        &mut self,
        intent: ConnectionChangeIntent,
    ) -> Result<ConnectionMutationOutcome, ConnectionAuthorityError> {
        let outcome = self.apply_unsynchronized(intent);
        // A deleted Connection, a new Revision or Mount keeps no stale
        // host-key or certificate observation (WP10b, WP11b).
        self.sync_sftp_host_keys();
        self.sync_ftps_certificates();
        self.sync_hdfs_mount_scopes(matches!(
            &outcome,
            Err(ConnectionAuthorityError::Settings(
                SettingsApplyError::CommitIndeterminate(_)
            ))
        ));
        outcome
    }

    fn apply_unsynchronized(
        &mut self,
        intent: ConnectionChangeIntent,
    ) -> Result<ConnectionMutationOutcome, ConnectionAuthorityError> {
        self.ensure_document_revision(intent.expected_document_revision())?;
        match intent {
            intent @ (ConnectionChangeIntent::CreateHdfsConnection { .. }
            | ConnectionChangeIntent::ReplaceHdfsConnectionAccess { .. }
            | ConnectionChangeIntent::CreateSftpConnection { .. }
            | ConnectionChangeIntent::ReplaceSftpConnectionAccess { .. }
            | ConnectionChangeIntent::CreateFtpsConnection { .. }
            | ConnectionChangeIntent::ReplaceFtpsConnectionAccess { .. }) => {
                self.prepare_native_static_change(intent)?;
                Ok(ConnectionMutationOutcome::NativeStaticCredentialHandoffRequired)
            }
            ConnectionChangeIntent::CreateConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                endpoint,
                addressing,
                transport,
                credential_source,
            } => {
                let Some(source) = persisted_source(credential_source) else {
                    return Ok(ConnectionMutationOutcome::NativeStaticCredentialHandoffRequired);
                };
                let connection_id = native_identity("connection")?;
                let connection_revision = native_identity("revision")?;
                let credential_binding_id = native_identity("binding")?;
                let receipt = self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::CreateConnection {
                        connection: ConnectionRecord {
                            connection_id: connection_id.clone(),
                            display_name,
                            presentation_order,
                            connection_revision: connection_revision.clone(),
                            access: ConnectionAccessV1::S3(S3ConnectionAccessV1 {
                                endpoint,
                                addressing,
                                transport,
                            }),
                            credential_binding: CredentialBinding {
                                binding_id: credential_binding_id.clone(),
                                source,
                            },
                            host_key_trust: None,
                            certificate_trust: None,
                        },
                    },
                )?;
                Ok(applied(
                    receipt,
                    ConnectionMutationTarget::Connection {
                        connection_id,
                        connection_revision,
                        credential_binding_id,
                    },
                ))
            }
            ConnectionChangeIntent::UpdateConnectionPresentation {
                expected_document_revision,
                connection_id,
                display_name,
                presentation_order,
            } => {
                self.require_connection(&connection_id)?;
                let receipt = self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::UpdateConnectionPresentation {
                        connection_id: connection_id.clone(),
                        display_name,
                        presentation_order,
                    },
                )?;
                let current = self.require_connection(&connection_id)?;
                Ok(applied(receipt, connection_target(current)))
            }
            ConnectionChangeIntent::ReplaceConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                endpoint,
                addressing,
                transport,
                credential,
            } => {
                let current = self.require_connection(&connection_id)?.clone();
                ensure_connection_revision(&current, &expected_connection_revision)?;
                require_s3_connection(&current)?;
                let credential_binding = match credential {
                    CredentialChangeIntent::KeepCurrent => current.credential_binding.clone(),
                    CredentialChangeIntent::Replace(source) => {
                        let Some(source) = persisted_source(source) else {
                            return Ok(
                                ConnectionMutationOutcome::NativeStaticCredentialHandoffRequired,
                            );
                        };
                        CredentialBinding {
                            binding_id: native_identity("binding")?,
                            source,
                        }
                    }
                };
                let candidate_revision = native_identity("revision")?;
                let receipt = self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::ReplaceConnectionAccess {
                        connection_id: connection_id.clone(),
                        expected_connection_revision,
                        connection_revision: candidate_revision,
                        access: ConnectionAccessV1::S3(S3ConnectionAccessV1 {
                            endpoint,
                            addressing,
                            transport,
                        }),
                        credential_binding,
                    },
                )?;
                let current = self.require_connection(&connection_id)?;
                Ok(applied(receipt, connection_target(current)))
            }
            ConnectionChangeIntent::DeleteConnection {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
            } => {
                if let Some(current) = self.find_connection(&connection_id) {
                    ensure_connection_revision(current, &expected_connection_revision)?;
                } else if !self
                    .settings
                    .snapshot()
                    .has_connection_deletion_tombstone(&connection_id)
                {
                    return Err(ConnectionAuthorityError::UnknownConnection);
                }
                let receipt = match self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::DeleteConnection {
                        connection_id: connection_id.clone(),
                        expected_connection_revision,
                    },
                ) {
                    Ok(receipt) => receipt,
                    Err(error @ SettingsApplyError::CommitIndeterminate(_)) => {
                        self.revoke_all(&connection_id);
                        return Err(error.into());
                    }
                    Err(error) => return Err(error.into()),
                };
                self.revoke_all(&connection_id);
                Ok(applied(
                    receipt,
                    ConnectionMutationTarget::DeletedConnection { connection_id },
                ))
            }
            ConnectionChangeIntent::CreateHdfsMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                root,
            } => {
                if !matches!(
                    self.require_connection(&connection_id)?.access,
                    ConnectionAccessV1::Hdfs(_)
                ) {
                    return Err(ConnectionAuthorityError::UnsupportedProtocol);
                }
                let mount_id = native_identity("mount")?;
                let receipt = self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::CreateMountedRoot {
                        mounted_root: MountedRootRecord {
                            mount_id: mount_id.clone(),
                            connection_id: connection_id.clone(),
                            display_name,
                            root: MountedRootScopeV1::Hdfs(root),
                        },
                    },
                )?;
                Ok(applied(
                    receipt,
                    ConnectionMutationTarget::MountedRoot {
                        mount_id,
                        connection_id,
                    },
                ))
            }
            ConnectionChangeIntent::UpdateHdfsMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                root,
            } => {
                let mounted = self.require_mounted_root(&mount_id)?;
                let connection_id = mounted.connection_id.clone();
                if !matches!(mounted.root, MountedRootScopeV1::Hdfs(_))
                    || !matches!(
                        self.require_connection(&connection_id)?.access,
                        ConnectionAccessV1::Hdfs(_)
                    )
                {
                    return Err(ConnectionAuthorityError::UnsupportedProtocol);
                }
                let receipt = self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::UpdateMountedRoot {
                        mount_id: mount_id.clone(),
                        display_name,
                        root: MountedRootScopeV1::Hdfs(root),
                    },
                )?;
                Ok(applied(
                    receipt,
                    ConnectionMutationTarget::MountedRoot {
                        mount_id,
                        connection_id,
                    },
                ))
            }
            ConnectionChangeIntent::CreateSftpMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                root,
            } => {
                if self
                    .require_connection(&connection_id)?
                    .access
                    .sftp()
                    .is_none()
                {
                    return Err(ConnectionAuthorityError::UnsupportedProtocol);
                }
                let mount_id = native_identity("mount")?;
                let receipt = self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::CreateMountedRoot {
                        mounted_root: MountedRootRecord {
                            mount_id: mount_id.clone(),
                            connection_id: connection_id.clone(),
                            display_name,
                            root: MountedRootScopeV1::Sftp(root),
                        },
                    },
                )?;
                Ok(applied(
                    receipt,
                    ConnectionMutationTarget::MountedRoot {
                        mount_id,
                        connection_id,
                    },
                ))
            }
            ConnectionChangeIntent::UpdateSftpMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                root,
            } => {
                let mounted = self.require_mounted_root(&mount_id)?;
                let connection_id = mounted.connection_id.clone();
                if mounted.root.sftp().is_none()
                    || self
                        .require_connection(&connection_id)?
                        .access
                        .sftp()
                        .is_none()
                {
                    return Err(ConnectionAuthorityError::UnsupportedProtocol);
                }
                let receipt = self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::UpdateMountedRoot {
                        mount_id: mount_id.clone(),
                        display_name,
                        root: MountedRootScopeV1::Sftp(root),
                    },
                )?;
                Ok(applied(
                    receipt,
                    ConnectionMutationTarget::MountedRoot {
                        mount_id,
                        connection_id,
                    },
                ))
            }
            ConnectionChangeIntent::CreateFtpsMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                root,
            } => {
                if self
                    .require_connection(&connection_id)?
                    .access
                    .ftps()
                    .is_none()
                {
                    return Err(ConnectionAuthorityError::UnsupportedProtocol);
                }
                let mount_id = native_identity("mount")?;
                let receipt = self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::CreateMountedRoot {
                        mounted_root: MountedRootRecord {
                            mount_id: mount_id.clone(),
                            connection_id: connection_id.clone(),
                            display_name,
                            root: MountedRootScopeV1::Ftps(root),
                        },
                    },
                )?;
                Ok(applied(
                    receipt,
                    ConnectionMutationTarget::MountedRoot {
                        mount_id,
                        connection_id,
                    },
                ))
            }
            ConnectionChangeIntent::UpdateFtpsMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                root,
            } => {
                let mounted = self.require_mounted_root(&mount_id)?;
                let connection_id = mounted.connection_id.clone();
                if mounted.root.ftps().is_none()
                    || self
                        .require_connection(&connection_id)?
                        .access
                        .ftps()
                        .is_none()
                {
                    return Err(ConnectionAuthorityError::UnsupportedProtocol);
                }
                let receipt = self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::UpdateMountedRoot {
                        mount_id: mount_id.clone(),
                        display_name,
                        root: MountedRootScopeV1::Ftps(root),
                    },
                )?;
                Ok(applied(
                    receipt,
                    ConnectionMutationTarget::MountedRoot {
                        mount_id,
                        connection_id,
                    },
                ))
            }
            ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            } => {
                require_s3_connection(self.require_connection(&connection_id)?)?;
                let mount_id = native_identity("mount")?;
                let receipt = self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::CreateMountedRoot {
                        mounted_root: MountedRootRecord {
                            mount_id: mount_id.clone(),
                            connection_id: connection_id.clone(),
                            display_name,
                            root: MountedRootScopeV1::S3(S3MountedRootV1 {
                                bucket,
                                prefix,
                                region_binding,
                            }),
                        },
                    },
                )?;
                Ok(applied(
                    receipt,
                    ConnectionMutationTarget::MountedRoot {
                        mount_id,
                        connection_id,
                    },
                ))
            }
            ConnectionChangeIntent::UpdateMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            } => {
                let mounted = self.require_mounted_root(&mount_id)?;
                require_s3_root(mounted)?;
                let connection_id = mounted.connection_id.clone();
                require_s3_connection(self.require_connection(&connection_id)?)?;
                let receipt = self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::UpdateMountedRoot {
                        mount_id: mount_id.clone(),
                        display_name,
                        root: MountedRootScopeV1::S3(S3MountedRootV1 {
                            bucket,
                            prefix,
                            region_binding,
                        }),
                    },
                )?;
                Ok(applied(
                    receipt,
                    ConnectionMutationTarget::MountedRoot {
                        mount_id,
                        connection_id,
                    },
                ))
            }
            ConnectionChangeIntent::ForgetMountedRoot {
                expected_document_revision,
                mount_id,
            } => {
                let receipt = self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::ForgetMountedRoot {
                        mount_id: mount_id.clone(),
                    },
                )?;
                Ok(applied(
                    receipt,
                    ConnectionMutationTarget::ForgottenMountedRoot { mount_id },
                ))
            }
        }
    }

    /// Validates the non-secret draft and freezes native identities before
    /// any vault initialization, unlock, or secret-entry sheet. No credential
    /// storage, settings write, or presentation occurs here.
    pub fn prepare_native_static_change(
        &self,
        intent: ConnectionChangeIntent,
    ) -> Result<PreparedNativeStaticChange, ConnectionAuthorityError> {
        self.ensure_document_revision(intent.expected_document_revision())?;
        let prepared = match intent {
            ConnectionChangeIntent::CreateHdfsConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                config,
            } => {
                let client_principal = config.config().client_principal().as_str().to_owned();
                let connection_id = native_identity("connection")?;
                let connection_revision = native_identity("revision")?;
                let credential_binding_id = native_identity("binding")?;
                let mutation = SettingsMutation::CreateConnection {
                    connection: ConnectionRecord {
                        connection_id: connection_id.clone(),
                        display_name,
                        presentation_order,
                        connection_revision: connection_revision.clone(),
                        access: ConnectionAccessV1::Hdfs(config),
                        credential_binding: CredentialBinding {
                            binding_id: credential_binding_id.clone(),
                            source: CredentialSource::VaultStatic {},
                        },
                        host_key_trust: None,
                        certificate_trust: None,
                    },
                };
                Ok(PreparedNativeStaticChange {
                    credential_kind: PreparedCredentialKind::HdfsKeytab { client_principal },
                    expected_document_revision,
                    credential_binding_id: credential_binding_id.clone(),
                    mutation,
                    target: ConnectionMutationTarget::Connection {
                        connection_id,
                        connection_revision,
                        credential_binding_id,
                    },
                })
            }
            ConnectionChangeIntent::ReplaceHdfsConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                config,
            } => {
                let current = self.require_connection(&connection_id)?;
                ensure_connection_revision(current, &expected_connection_revision)?;
                if !matches!(current.access, ConnectionAccessV1::Hdfs(_)) {
                    return Err(ConnectionAuthorityError::Settings(
                        SettingsApplyError::InvalidMutation,
                    ));
                }
                let client_principal = config.config().client_principal().as_str().to_owned();
                let connection_revision = native_identity("revision")?;
                let credential_binding_id = native_identity("binding")?;
                let mutation = SettingsMutation::ReplaceConnectionAccess {
                    connection_id: connection_id.clone(),
                    expected_connection_revision,
                    connection_revision: connection_revision.clone(),
                    access: ConnectionAccessV1::Hdfs(config),
                    credential_binding: CredentialBinding {
                        binding_id: credential_binding_id.clone(),
                        source: CredentialSource::VaultStatic {},
                    },
                };
                Ok(PreparedNativeStaticChange {
                    credential_kind: PreparedCredentialKind::HdfsKeytab { client_principal },
                    expected_document_revision,
                    credential_binding_id: credential_binding_id.clone(),
                    mutation,
                    target: ConnectionMutationTarget::Connection {
                        connection_id,
                        connection_revision,
                        credential_binding_id,
                    },
                })
            }
            ConnectionChangeIntent::CreateSftpConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                config,
            } => {
                let prompt = SftpCredentialPrompt::for_config(&config);
                let connection_id = native_identity("connection")?;
                let connection_revision = native_identity("revision")?;
                let credential_binding_id = native_identity("binding")?;
                let mutation = SettingsMutation::CreateConnection {
                    connection: ConnectionRecord {
                        connection_id: connection_id.clone(),
                        display_name,
                        presentation_order,
                        connection_revision: connection_revision.clone(),
                        access: ConnectionAccessV1::Sftp(config),
                        credential_binding: CredentialBinding {
                            binding_id: credential_binding_id.clone(),
                            source: CredentialSource::VaultStatic {},
                        },
                        host_key_trust: None,
                        certificate_trust: None,
                    },
                };
                Ok(PreparedNativeStaticChange {
                    credential_kind: PreparedCredentialKind::Sftp(prompt),
                    expected_document_revision,
                    credential_binding_id: credential_binding_id.clone(),
                    mutation,
                    target: ConnectionMutationTarget::Connection {
                        connection_id,
                        connection_revision,
                        credential_binding_id,
                    },
                })
            }
            ConnectionChangeIntent::ReplaceSftpConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                config,
            } => {
                let current = self.require_connection(&connection_id)?;
                ensure_connection_revision(current, &expected_connection_revision)?;
                if current.access.sftp().is_none() {
                    return Err(ConnectionAuthorityError::Settings(
                        SettingsApplyError::InvalidMutation,
                    ));
                }
                let prompt = SftpCredentialPrompt::for_config(&config);
                let connection_revision = native_identity("revision")?;
                let credential_binding_id = native_identity("binding")?;
                let mutation = SettingsMutation::ReplaceConnectionAccess {
                    connection_id: connection_id.clone(),
                    expected_connection_revision,
                    connection_revision: connection_revision.clone(),
                    access: ConnectionAccessV1::Sftp(config),
                    credential_binding: CredentialBinding {
                        binding_id: credential_binding_id.clone(),
                        source: CredentialSource::VaultStatic {},
                    },
                };
                Ok(PreparedNativeStaticChange {
                    credential_kind: PreparedCredentialKind::Sftp(prompt),
                    expected_document_revision,
                    credential_binding_id: credential_binding_id.clone(),
                    mutation,
                    target: ConnectionMutationTarget::Connection {
                        connection_id,
                        connection_revision,
                        credential_binding_id,
                    },
                })
            }
            ConnectionChangeIntent::CreateFtpsConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                config,
            } => {
                let prompt = FtpsCredentialPrompt::for_config(&config);
                let connection_id = native_identity("connection")?;
                let connection_revision = native_identity("revision")?;
                let credential_binding_id = native_identity("binding")?;
                let mutation = SettingsMutation::CreateConnection {
                    connection: ConnectionRecord {
                        connection_id: connection_id.clone(),
                        display_name,
                        presentation_order,
                        connection_revision: connection_revision.clone(),
                        access: ConnectionAccessV1::Ftps(config),
                        credential_binding: CredentialBinding {
                            binding_id: credential_binding_id.clone(),
                            source: CredentialSource::VaultStatic {},
                        },
                        host_key_trust: None,
                        certificate_trust: None,
                    },
                };
                Ok(PreparedNativeStaticChange {
                    credential_kind: PreparedCredentialKind::Ftps(prompt),
                    expected_document_revision,
                    credential_binding_id: credential_binding_id.clone(),
                    mutation,
                    target: ConnectionMutationTarget::Connection {
                        connection_id,
                        connection_revision,
                        credential_binding_id,
                    },
                })
            }
            ConnectionChangeIntent::ReplaceFtpsConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                config,
            } => {
                let current = self.require_connection(&connection_id)?;
                ensure_connection_revision(current, &expected_connection_revision)?;
                if current.access.ftps().is_none() {
                    return Err(ConnectionAuthorityError::Settings(
                        SettingsApplyError::InvalidMutation,
                    ));
                }
                let prompt = FtpsCredentialPrompt::for_config(&config);
                let connection_revision = native_identity("revision")?;
                let credential_binding_id = native_identity("binding")?;
                let mutation = SettingsMutation::ReplaceConnectionAccess {
                    connection_id: connection_id.clone(),
                    expected_connection_revision,
                    connection_revision: connection_revision.clone(),
                    access: ConnectionAccessV1::Ftps(config),
                    credential_binding: CredentialBinding {
                        binding_id: credential_binding_id.clone(),
                        source: CredentialSource::VaultStatic {},
                    },
                };
                Ok(PreparedNativeStaticChange {
                    credential_kind: PreparedCredentialKind::Ftps(prompt),
                    expected_document_revision,
                    credential_binding_id: credential_binding_id.clone(),
                    mutation,
                    target: ConnectionMutationTarget::Connection {
                        connection_id,
                        connection_revision,
                        credential_binding_id,
                    },
                })
            }
            ConnectionChangeIntent::CreateConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                endpoint,
                addressing,
                transport,
                credential_source: CredentialSourceIntent::VaultStatic,
            } => {
                let connection_id = native_identity("connection")?;
                let connection_revision = native_identity("revision")?;
                let credential_binding_id = native_identity("binding")?;
                let mutation = SettingsMutation::CreateConnection {
                    connection: ConnectionRecord {
                        connection_id: connection_id.clone(),
                        display_name,
                        presentation_order,
                        connection_revision: connection_revision.clone(),
                        access: ConnectionAccessV1::S3(S3ConnectionAccessV1 {
                            endpoint,
                            addressing,
                            transport,
                        }),
                        credential_binding: CredentialBinding {
                            binding_id: credential_binding_id.clone(),
                            source: CredentialSource::VaultStatic {},
                        },
                        host_key_trust: None,
                        certificate_trust: None,
                    },
                };
                Ok(PreparedNativeStaticChange {
                    credential_kind: PreparedCredentialKind::AwsStatic,
                    expected_document_revision,
                    credential_binding_id: credential_binding_id.clone(),
                    mutation,
                    target: ConnectionMutationTarget::Connection {
                        connection_id,
                        connection_revision,
                        credential_binding_id,
                    },
                })
            }
            ConnectionChangeIntent::ReplaceConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                endpoint,
                addressing,
                transport,
                credential: CredentialChangeIntent::Replace(CredentialSourceIntent::VaultStatic),
            } => {
                let current = self.require_connection(&connection_id)?;
                ensure_connection_revision(current, &expected_connection_revision)?;
                require_s3_connection(current)?;
                let connection_revision = native_identity("revision")?;
                let credential_binding_id = native_identity("binding")?;
                let mutation = SettingsMutation::ReplaceConnectionAccess {
                    connection_id: connection_id.clone(),
                    expected_connection_revision,
                    connection_revision: connection_revision.clone(),
                    access: ConnectionAccessV1::S3(S3ConnectionAccessV1 {
                        endpoint,
                        addressing,
                        transport,
                    }),
                    credential_binding: CredentialBinding {
                        binding_id: credential_binding_id.clone(),
                        source: CredentialSource::VaultStatic {},
                    },
                };
                Ok(PreparedNativeStaticChange {
                    credential_kind: PreparedCredentialKind::AwsStatic,
                    expected_document_revision,
                    credential_binding_id: credential_binding_id.clone(),
                    mutation,
                    target: ConnectionMutationTarget::Connection {
                        connection_id,
                        connection_revision,
                        credential_binding_id,
                    },
                })
            }
            _ => Err(ConnectionAuthorityError::Settings(
                SettingsApplyError::InvalidMutation,
            )),
        }?;
        self.settings
            .validate_mutation(prepared.expected_document_revision, &prepared.mutation)?;
        Ok(prepared)
    }

    /// Revalidates a prepared change after native input has been collected,
    /// then stages its exact binding and commits settings. Caller-owned vault
    /// management serialization must span collection through this call so a
    /// reset cannot archive a newly staged credential before settings commit.
    pub async fn apply_prepared_native_static(
        &mut self,
        prepared: PreparedNativeStaticChange,
        presenter: NativeStaticCredentialPresenter,
    ) -> Result<ConnectionMutationOutcome, ConnectionAuthorityError> {
        let outcome = self
            .stage_and_commit_native_static(
                prepared.credential_kind,
                prepared.expected_document_revision,
                prepared.credential_binding_id,
                prepared.mutation,
                prepared.target,
                presenter,
            )
            .await;
        self.sync_sftp_host_keys();
        self.sync_ftps_certificates();
        self.sync_hdfs_mount_scopes(matches!(
            &outcome,
            Err(ConnectionAuthorityError::Settings(
                SettingsApplyError::CommitIndeterminate(_)
            ))
        ));
        outcome
    }

    /// Runs the complete native-static branch through the same preparation
    /// and revalidation boundary. Non-static intents keep the ordinary path.
    pub async fn apply_with_native_static_handoff(
        &mut self,
        intent: ConnectionChangeIntent,
        presenter: NativeStaticCredentialPresenter,
    ) -> Result<ConnectionMutationOutcome, ConnectionAuthorityError> {
        if matches!(
            &intent,
            ConnectionChangeIntent::CreateHdfsConnection { .. }
                | ConnectionChangeIntent::ReplaceHdfsConnectionAccess { .. }
                | ConnectionChangeIntent::CreateSftpConnection { .. }
                | ConnectionChangeIntent::ReplaceSftpConnectionAccess { .. }
                | ConnectionChangeIntent::CreateFtpsConnection { .. }
                | ConnectionChangeIntent::ReplaceFtpsConnectionAccess { .. }
                | ConnectionChangeIntent::CreateConnection {
                    credential_source: CredentialSourceIntent::VaultStatic,
                    ..
                }
                | ConnectionChangeIntent::ReplaceConnectionAccess {
                    credential: CredentialChangeIntent::Replace(
                        CredentialSourceIntent::VaultStatic
                    ),
                    ..
                }
        ) {
            let prepared = self.prepare_native_static_change(intent)?;
            self.apply_prepared_native_static(prepared, presenter).await
        } else {
            self.apply(intent)
        }
    }

    async fn stage_and_commit_native_static(
        &mut self,
        credential_kind: PreparedCredentialKind,
        expected_document_revision: u64,
        credential_binding_id: String,
        mutation: SettingsMutation,
        target: ConnectionMutationTarget,
        presenter: NativeStaticCredentialPresenter,
    ) -> Result<ConnectionMutationOutcome, ConnectionAuthorityError> {
        let store = self.native_credential_store.clone().ok_or(
            ConnectionAuthorityError::NativeCredentialStore {
                operation: NativeCredentialStoreOperation::Stage,
                status: NativeCredentialStoreError::Unavailable,
            },
        )?;
        self.settings
            .validate_mutation(expected_document_revision, &mutation)?;
        let submitted = presenter
            .present()
            .await
            .map_err(|status| ConnectionAuthorityError::NativeCredentialPresentation { status })?;
        let invalid = || ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::InvalidInput,
        };
        let payload = match (credential_kind, submitted) {
            (_, NativeStaticCredentialPromptOutcome::Canceled) => {
                return Ok(ConnectionMutationOutcome::NativeStaticCredentialCanceled);
            }
            (
                PreparedCredentialKind::AwsStatic,
                NativeStaticCredentialPromptOutcome::Submitted(credential),
            ) => credential.into_payload(),
            (
                PreparedCredentialKind::HdfsKeytab { client_principal },
                NativeStaticCredentialPromptOutcome::SubmittedHdfs(credential),
            ) => {
                if credential.client_principal() != client_principal {
                    return Err(invalid());
                }
                credential.into_payload().map_err(|_| invalid())?
            }
            (
                PreparedCredentialKind::Sftp(prompt),
                NativeStaticCredentialPromptOutcome::SubmittedSftp(credential),
            ) => {
                // The sheet collected exactly the configured method's secret.
                if credential.method() != prompt.method {
                    return Err(invalid());
                }
                credential.into_payload().map_err(|_| invalid())?
            }
            (
                PreparedCredentialKind::Ftps(_),
                NativeStaticCredentialPromptOutcome::SubmittedFtps(credential),
            ) => credential.into_payload().map_err(|_| invalid())?,
            _ => return Err(invalid()),
        };
        store
            .add(credential_binding_id.clone(), payload)
            .await
            .map_err(|status| ConnectionAuthorityError::NativeCredentialStore {
                operation: NativeCredentialStoreOperation::Stage,
                status,
            })?;

        let receipt = match self.settings.apply(expected_document_revision, mutation) {
            Ok(receipt) => receipt,
            Err(error @ SettingsApplyError::CommitIndeterminate(_)) => {
                return Err(error.into());
            }
            Err(error) => {
                match store.delete(credential_binding_id).await {
                    Ok(()) | Err(NativeCredentialStoreError::Missing) => {}
                    Err(status) => {
                        return Err(
                            ConnectionAuthorityError::NativeCredentialCompensationFailed { status },
                        );
                    }
                }
                return Err(error.into());
            }
        };
        Ok(applied(receipt, target))
    }

    /// HDFS Check routing only. Legacy refuses before vault or runtime startup;
    /// other protocols keep their existing local Check path. Revalidate after
    /// any native unlock sheet, before reserving the HD-1 operation.
    pub fn hdfs_connection_check_target(
        &self,
        connection_id: &str,
        connection_revision: &str,
        browser_enabled: bool,
    ) -> Result<Option<&HdfsConnectionSettingsV1>, ConnectionAuthorityError> {
        let connection = self.require_connection(connection_id)?;
        ensure_connection_revision(connection, connection_revision)?;
        match &connection.access {
            ConnectionAccessV1::Hdfs(config) if browser_enabled => Ok(Some(config)),
            ConnectionAccessV1::Hdfs(_) => Err(ConnectionAuthorityError::UnsupportedProtocol),
            _ => Ok(None),
        }
    }

    /// Resolves only local configuration/source construction. The current
    /// tracer completes anonymous construction and reports every not-yet-
    /// composed source as unavailable without reading or falling back.
    pub async fn check_current(
        &self,
        connection_id: &str,
        connection_revision: &str,
    ) -> Result<ConnectionCheckOutcome, ConnectionAuthorityError> {
        let connection = self.require_connection(connection_id)?;
        ensure_connection_revision(connection, connection_revision)?;
        if connection.access.ftps().is_some() {
            // Local construction only: the exact PFTP envelope decodes and
            // passes the control-line rule. The remote proof is the Mounted
            // Root Check (one bounded MLSD of the path).
            let availability = self
                .check_ftps_construction(&connection.credential_binding.binding_id)
                .await;
            return Ok(ConnectionCheckOutcome {
                availability,
                proof: ConnectionCheckProof::LocalConstructionOnly,
            });
        }
        if let Some(access) = connection.access.sftp() {
            // Local construction only: the exact vault envelope decodes for
            // the configured method and its key passes header admission.
            // The remote proof is the Mounted Root Check (Driver LSTAT).
            let availability = self
                .check_sftp_construction(
                    &connection.credential_binding.binding_id,
                    access.authentication(),
                )
                .await;
            return Ok(ConnectionCheckOutcome {
                availability,
                proof: ConnectionCheckProof::LocalConstructionOnly,
            });
        }
        require_s3_connection(connection)?;
        let source = connection.credential_binding.source.clone();
        let binding_id = connection.credential_binding.binding_id.clone();
        let availability = match self.resolve_generation(&source, &binding_id).await {
            Ok(generation) => {
                debug_assert!(generation.is_usable());
                ConnectionAvailability::Ready
            }
            Err(availability) => availability,
        };
        Ok(ConnectionCheckOutcome {
            availability,
            proof: ConnectionCheckProof::LocalConstructionOnly,
        })
    }

    /// Freezes one exact registry-derived remote source without resolving a
    /// credential. A fresh Generation is obtained later through
    /// `reacquire_session`, after Worker execution capacity is reserved.
    pub fn bind_session_source(
        &mut self,
        intent: AccessIntent,
    ) -> Result<SessionSourceAuthority, ConnectionAuthorityError> {
        let connection = self.require_connection(&intent.connection_id)?.clone();
        ensure_connection_revision(&connection, &intent.connection_revision)?;
        let RegistryDerivedTarget::MountedRoot { mount_id } = intent.target;
        let mounted_root = self.require_mounted_root(&mount_id)?.clone();
        if mounted_root.connection_id != connection.connection_id {
            return Err(ConnectionAuthorityError::UnknownMountedRoot);
        }
        let s3_access = require_s3_connection(&connection)?.clone();
        let s3_root = require_s3_root(&mounted_root)?.clone();
        let gate = self.revision_gate(&connection);
        if gate.revoked.load(Ordering::Acquire) {
            return Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability: ConnectionAvailability::Revoked,
            });
        }
        gate.active_leases.fetch_add(1, Ordering::AcqRel);
        Ok(SessionSourceAuthority {
            gate,
            connection: BoundConnectionRevision {
                _connection_id: connection.connection_id,
                _display_name: connection.display_name,
                _connection_revision: connection.connection_revision,
                _endpoint: s3_access.endpoint,
                _addressing: s3_access.addressing,
                _transport: s3_access.transport,
                _credential_binding_id: connection.credential_binding.binding_id,
                _credential_source: connection.credential_binding.source,
            },
            target: BoundTarget {
                _mount_id: mounted_root.mount_id,
                _bucket: s3_root.bucket,
                _prefix: s3_root.prefix,
                _region_binding: s3_root.region_binding,
            },
        })
    }

    /// Acquires an independent Generation and revocation gate for one exact
    /// registry-derived target. The current tracer resolves anonymous only.
    pub async fn acquire(
        &mut self,
        intent: AccessIntent,
    ) -> Result<AccessLease, ConnectionAuthorityError> {
        let connection = self.require_connection(&intent.connection_id)?.clone();
        ensure_connection_revision(&connection, &intent.connection_revision)?;
        let RegistryDerivedTarget::MountedRoot { mount_id } = intent.target;
        let mounted_root = self.require_mounted_root(&mount_id)?.clone();
        if mounted_root.connection_id != connection.connection_id {
            return Err(ConnectionAuthorityError::UnknownMountedRoot);
        }
        let s3_access = require_s3_connection(&connection)?.clone();
        let s3_root = require_s3_root(&mounted_root)?.clone();
        let generation =
            self.resolve_generation(
                &connection.credential_binding.source,
                &connection.credential_binding.binding_id,
            )
            .await
            .map_err(|availability| {
                ConnectionAuthorityError::CredentialResolutionUnavailable { availability }
            })?;
        debug_assert!(generation.is_usable());
        let gate = self.revision_gate(&connection);
        if gate.revoked.load(Ordering::Acquire) {
            return Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability: ConnectionAvailability::Revoked,
            });
        }
        gate.active_leases.fetch_add(1, Ordering::AcqRel);
        Ok(AccessLease {
            gate,
            _connection: BoundConnectionRevision {
                _connection_id: connection.connection_id,
                _display_name: connection.display_name,
                _connection_revision: connection.connection_revision,
                _endpoint: s3_access.endpoint,
                _addressing: s3_access.addressing,
                _transport: s3_access.transport,
                _credential_binding_id: connection.credential_binding.binding_id,
                _credential_source: connection.credential_binding.source,
            },
            _target: BoundTarget {
                _mount_id: mounted_root.mount_id,
                _bucket: s3_root.bucket,
                _prefix: s3_root.prefix,
                _region_binding: s3_root.region_binding,
            },
            _generation: generation,
            credential_now: Arc::clone(&self.credential_now),
        })
    }

    /// Resolves one fresh Generation for optional account-level Bucket
    /// Discovery. This does not require or mint a Mounted Root and cannot be
    /// used for object reads.
    pub async fn acquire_bucket_discovery(
        &mut self,
        connection_id: &str,
        connection_revision: &str,
    ) -> Result<ConnectionDiscoveryLease, ConnectionAuthorityError> {
        let connection = self.require_connection(connection_id)?.clone();
        ensure_connection_revision(&connection, connection_revision)?;
        let s3_access = require_s3_connection(&connection)?.clone();
        let generation =
            self.resolve_generation(
                &connection.credential_binding.source,
                &connection.credential_binding.binding_id,
            )
            .await
            .map_err(|availability| {
                ConnectionAuthorityError::CredentialResolutionUnavailable { availability }
            })?;
        debug_assert!(generation.is_usable());
        let gate = self.revision_gate(&connection);
        if gate.revoked.load(Ordering::Acquire) {
            return Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability: ConnectionAvailability::Revoked,
            });
        }
        gate.active_leases.fetch_add(1, Ordering::AcqRel);
        Ok(ConnectionDiscoveryLease {
            gate,
            _connection: BoundConnectionRevision {
                _connection_id: connection.connection_id,
                _display_name: connection.display_name,
                _connection_revision: connection.connection_revision,
                _endpoint: s3_access.endpoint,
                _addressing: s3_access.addressing,
                _transport: s3_access.transport,
                _credential_binding_id: connection.credential_binding.binding_id,
                _credential_source: connection.credential_binding.source,
            },
            _generation: generation,
            credential_now: Arc::clone(&self.credential_now),
        })
    }

    /// Reacquire a fresh credential Generation without consulting a mutable
    /// Mount or adopting the current Connection Revision. Only an intent
    /// minted by a live Access Lease or Session Source Authority from this
    /// Connection Authority is accepted.
    pub async fn reacquire_session(
        &mut self,
        intent: SessionAccessIntent,
    ) -> Result<AccessLease, ConnectionAuthorityError> {
        self.begin_reacquire_session(intent)?.resolve().await
    }

    /// Reserves one exact retained Session binding and snapshots the native
    /// credential resolver. The returned operation may be awaited without
    /// holding the application registry lock.
    pub fn begin_reacquire_session(
        &mut self,
        intent: SessionAccessIntent,
    ) -> Result<SessionCredentialResolution, ConnectionAuthorityError> {
        self.remove_dead_revision_gates();
        let key = RevisionKey {
            connection_id: intent.connection._connection_id.clone(),
            connection_revision: intent.connection._connection_revision.clone(),
        };
        let Some(registered) = self.revision_gates.get(&key).and_then(Weak::upgrade) else {
            return Err(ConnectionAuthorityError::InvalidSessionAccessIntent);
        };
        if !Arc::ptr_eq(&registered, &intent.gate) {
            return Err(ConnectionAuthorityError::InvalidSessionAccessIntent);
        }
        if registered.revoked.load(Ordering::Acquire) {
            return Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability: ConnectionAvailability::Revoked,
            });
        }
        registered
            .active_leases
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |active| {
                (active != 0).then(|| active.checked_add(1)).flatten()
            })
            .map_err(|_| ConnectionAuthorityError::InvalidSessionAccessIntent)?;
        if registered.revoked.load(Ordering::Acquire) {
            registered.active_leases.fetch_sub(1, Ordering::AcqRel);
            return Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability: ConnectionAvailability::Revoked,
            });
        }
        Ok(SessionCredentialResolution {
            gate: registered,
            connection: intent.connection,
            target: intent.target,
            resolver: self.credential_resolver(),
            reservation_active: true,
        })
    }

    /// Revokes only active gates for revisions older than the exact current
    /// Revision. It writes no settings history and leaves the current gate open.
    pub fn revoke_previous(
        &mut self,
        connection_id: &str,
        current_connection_revision: &str,
    ) -> Result<RevocationOutcome, ConnectionAuthorityError> {
        let current = self.require_connection(connection_id)?;
        ensure_connection_revision(current, current_connection_revision)?;
        self.invalidate_hdfs_mount_revisions(connection_id, Some(current_connection_revision));
        self.remove_dead_revision_gates();
        let mut revoked_revision_count = 0usize;
        let mut affected_active_lease_count = 0usize;
        for (key, weak_gate) in &self.revision_gates {
            if key.connection_id != connection_id
                || key.connection_revision == current_connection_revision
            {
                continue;
            }
            let Some(gate) = weak_gate.upgrade() else {
                continue;
            };
            if gate.revoke() {
                revoked_revision_count += 1;
                affected_active_lease_count += gate.active_leases.load(Ordering::Acquire);
                self.pending_worker_revision_fences
                    .insert(key.connection_revision.clone());
            }
        }
        Ok(RevocationOutcome {
            revoked_revision_count,
            affected_active_lease_count,
        })
    }

    /// Transfers every newly installed native Revision fence to the shell so
    /// it can require matching acknowledgements from affected Worker epochs.
    /// Revisions are sorted, unique and contain no credential material.
    pub fn take_worker_revision_fences(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending_worker_revision_fences)
            .into_iter()
            .collect()
    }

    /// Deletes only tombstoned vault bindings that no live Access Lease
    /// still owns. A failed exact delete leaves its durable obligation intact;
    /// an already-missing item is idempotent success.
    pub async fn reconcile_credential_cleanup(
        &mut self,
    ) -> Result<CredentialCleanupOutcome, ConnectionAuthorityError> {
        self.remove_dead_revision_gates();
        let obligations = self
            .settings
            .snapshot()
            .credential_cleanup_obligations()
            .map(|(connection_id, binding_id)| (connection_id.to_owned(), binding_id.to_owned()))
            .collect::<Vec<_>>();
        let mut deleted_binding_count = 0usize;
        let mut deferred_active_binding_count = 0usize;
        let mut failed_binding_count = 0usize;
        if let Some(store) = self.native_credential_store.clone() {
            for (connection_id, binding_id) in obligations {
                if self.binding_has_active_lease(&binding_id) {
                    deferred_active_binding_count += 1;
                    continue;
                }
                match store.delete(binding_id.clone()).await {
                    Ok(()) | Err(NativeCredentialStoreError::Missing) => {}
                    Err(_) => {
                        failed_binding_count += 1;
                        continue;
                    }
                }
                let expected_document_revision = self.settings.snapshot().document_revision();
                self.settings.apply(
                    expected_document_revision,
                    SettingsMutation::CompleteCredentialCleanup {
                        connection_id,
                        vault_binding_id: binding_id,
                    },
                )?;
                deleted_binding_count += 1;
            }
        } else {
            failed_binding_count = obligations.len();
        }

        let deletion_candidates = self
            .settings
            .snapshot()
            .deletion_reconciliation_candidates()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let mut completed_deletion_count = 0usize;
        for connection_id in deletion_candidates {
            let expected_document_revision = self.settings.snapshot().document_revision();
            let receipt = self.settings.apply(
                expected_document_revision,
                SettingsMutation::CompleteConnectionDeletion { connection_id },
            )?;
            if receipt.changed() {
                completed_deletion_count += 1;
            }
        }

        Ok(CredentialCleanupOutcome {
            document_revision: self.settings.snapshot().document_revision(),
            deleted_binding_count,
            deferred_active_binding_count,
            failed_binding_count,
            completed_deletion_count,
        })
    }

    fn ensure_document_revision(&self, expected: u64) -> Result<(), ConnectionAuthorityError> {
        let actual = self.settings.snapshot().document_revision();
        if expected == actual {
            Ok(())
        } else {
            Err(ConnectionAuthorityError::StaleDocumentRevision { expected, actual })
        }
    }

    fn find_connection(&self, connection_id: &str) -> Option<&ConnectionRecord> {
        self.settings
            .snapshot()
            .connections()
            .iter()
            .find(|connection| connection.connection_id == connection_id)
    }

    fn require_connection(
        &self,
        connection_id: &str,
    ) -> Result<&ConnectionRecord, ConnectionAuthorityError> {
        self.find_connection(connection_id)
            .ok_or(ConnectionAuthorityError::UnknownConnection)
    }

    fn require_mounted_root(
        &self,
        mount_id: &str,
    ) -> Result<&MountedRootRecord, ConnectionAuthorityError> {
        self.settings
            .snapshot()
            .mounted_roots()
            .iter()
            .find(|mounted_root| mounted_root.mount_id == mount_id)
            .ok_or(ConnectionAuthorityError::UnknownMountedRoot)
    }

    fn revision_gate(&mut self, connection: &ConnectionRecord) -> Arc<RevocationGate> {
        self.revision_gate_for(
            &connection.connection_id,
            &connection.connection_revision,
            &connection.credential_binding.binding_id,
        )
    }

    fn revision_gate_for(
        &mut self,
        connection_id: &str,
        connection_revision: &str,
        binding_id: &str,
    ) -> Arc<RevocationGate> {
        self.remove_dead_revision_gates();
        let key = RevisionKey {
            connection_id: connection_id.to_owned(),
            connection_revision: connection_revision.to_owned(),
        };
        if let Some(gate) = self.revision_gates.get(&key).and_then(Weak::upgrade) {
            return gate;
        }
        let gate = Arc::new(RevocationGate {
            credential_binding_id: binding_id.to_owned(),
            revoked: AtomicBool::new(false),
            changed: Notify::new(),
            active_leases: AtomicUsize::new(0),
        });
        self.revision_gates.insert(key, Arc::downgrade(&gate));
        gate
    }

    fn revoke_all(&mut self, connection_id: &str) {
        self.invalidate_hdfs_mount_revisions(connection_id, None);
        self.remove_dead_revision_gates();
        for (key, weak_gate) in &self.revision_gates {
            if key.connection_id == connection_id
                && let Some(gate) = weak_gate.upgrade()
                && gate.revoke()
            {
                self.pending_worker_revision_fences
                    .insert(key.connection_revision.clone());
            }
        }
    }

    fn remove_dead_revision_gates(&mut self) {
        self.revision_gates
            .retain(|_, weak_gate| weak_gate.strong_count() != 0);
    }

    fn binding_has_active_lease(&self, binding_id: &str) -> bool {
        self.revision_gates.values().any(|weak_gate| {
            weak_gate.upgrade().is_some_and(|gate| {
                gate.credential_binding_id == binding_id
                    && gate.active_leases.load(Ordering::Acquire) != 0
            })
        })
    }

    async fn resolve_generation(
        &self,
        source: &CredentialSource,
        binding_id: &str,
    ) -> Result<CredentialGeneration, ConnectionAvailability> {
        self.credential_resolver()
            .resolve_generation(source, binding_id)
            .await
    }

    fn credential_resolver(&self) -> CredentialResolver {
        CredentialResolver {
            credential_now: Arc::clone(&self.credential_now),
            native_credential_store: self.native_credential_store.clone(),
        }
    }
}

impl CredentialResolver {
    async fn resolve_generation(
        &self,
        source: &CredentialSource,
        binding_id: &str,
    ) -> Result<CredentialGeneration, ConnectionAvailability> {
        let generation = match source {
            CredentialSource::Anonymous {} => Ok(CredentialGeneration::Anonymous),
            CredentialSource::VaultStatic {} => {
                let store = self
                    .native_credential_store
                    .as_ref()
                    .ok_or(ConnectionAvailability::Unavailable)?;
                let payload = store
                    .read(binding_id.to_owned())
                    .await
                    .map_err(native_store_availability)?;
                NativeStaticCredential::from_payload(&payload)
                    .map(|credential| CredentialGeneration::AwsStatic(credential.secret))
                    .map_err(|_| ConnectionAvailability::Misconfigured)
            }
        }?;
        if generation.is_expired_at((self.credential_now)()) {
            Err(ConnectionAvailability::Expired)
        } else {
            Ok(generation)
        }
    }
}

impl NativeCredentialStore {
    /// Builds the exact three-operation platform bundle. Closures receive only
    /// an opaque Binding ID and a zeroizing value; they must implement exact
    /// credential-vault add/read/delete semantics.
    pub fn new<Add, AddFuture, ReadFn, ReadFuture, Delete, DeleteFuture>(
        add: Add,
        read: ReadFn,
        delete: Delete,
    ) -> Self
    where
        Add: Fn(String, NativeCredentialPayload) -> AddFuture + Send + Sync + 'static,
        AddFuture: Future<Output = Result<(), NativeCredentialStoreError>> + Send + 'static,
        ReadFn: Fn(String) -> ReadFuture + Send + Sync + 'static,
        ReadFuture: Future<Output = Result<NativeCredentialPayload, NativeCredentialStoreError>>
            + Send
            + 'static,
        Delete: Fn(String) -> DeleteFuture + Send + Sync + 'static,
        DeleteFuture: Future<Output = Result<(), NativeCredentialStoreError>> + Send + 'static,
    {
        Self {
            add: Arc::new(move |binding_id, payload| Box::pin(add(binding_id, payload))),
            read: Arc::new(move |binding_id| Box::pin(read(binding_id))),
            hdfs_read: None,
            delete: Arc::new(move |binding_id| Box::pin(delete(binding_id))),
        }
    }

    /// Adds the HDFS-only owned reader. The exact native adapter must move this
    /// hold into its actual blocking IO closure and retain it in the result.
    /// Existing S3 readers keep their original three-operation interface.
    pub fn with_hdfs_read<ReadFn, ReadFuture>(mut self, read: ReadFn) -> Self
    where
        ReadFn: Fn(hdfs_access::HdfsVaultReadHold) -> ReadFuture + Send + Sync + 'static,
        ReadFuture: Future<Output = Result<hdfs_access::HdfsVaultReadResult, NativeCredentialStoreError>>
            + Send
            + 'static,
    {
        self.hdfs_read = Some(Arc::new(move |hold| Box::pin(read(hold))));
        self
    }

    async fn add(
        &self,
        binding_id: String,
        payload: NativeCredentialPayload,
    ) -> Result<(), NativeCredentialStoreError> {
        (self.add)(binding_id, payload).await
    }

    async fn read(
        &self,
        binding_id: String,
    ) -> Result<NativeCredentialPayload, NativeCredentialStoreError> {
        (self.read)(binding_id).await
    }

    async fn delete(&self, binding_id: String) -> Result<(), NativeCredentialStoreError> {
        (self.delete)(binding_id).await
    }
}

impl fmt::Debug for NativeCredentialStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NativeCredentialStore { platform_adapter: [REDACTED] }")
    }
}

impl NativeStaticCredentialPresenter {
    /// Wraps one owner-Window native sheet invocation. The closure is consumed
    /// exactly once and its secret result never becomes serializable.
    pub fn new<Present, PresentFuture>(present: Present) -> Self
    where
        Present: FnOnce() -> PresentFuture + Send + 'static,
        PresentFuture: Future<
                Output = Result<
                    NativeStaticCredentialPromptOutcome,
                    NativeCredentialPresentationError,
                >,
            > + Send
            + 'static,
    {
        Self {
            present: Some(Box::new(move || Box::pin(present()))),
        }
    }

    /// Collects native input before taking the application registry mutex.
    /// The caller must still apply the original intent through the authority,
    /// which revalidates its document and Connection revisions before staging.
    pub async fn present(
        mut self,
    ) -> Result<NativeStaticCredentialPromptOutcome, NativeCredentialPresentationError> {
        let present = self
            .present
            .take()
            .expect("native static credential presenter is one-shot");
        present().await
    }
}

impl fmt::Debug for NativeStaticCredentialPresenter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NativeStaticCredentialPresenter([REDACTED])")
    }
}

impl NativeCredentialPayload {
    /// Wraps one bounded value returned by the concrete vault adapter.
    pub fn new(bytes: Vec<u8>) -> Result<Self, NativeStaticCredentialError> {
        Self::from_zeroizing(Zeroizing::new(bytes))
    }

    /// Preserve the concrete vault's existing zeroizing owner without copying.
    pub fn from_zeroizing(bytes: Zeroizing<Vec<u8>>) -> Result<Self, NativeStaticCredentialError> {
        if bytes.is_empty() || bytes.len() > MAX_NATIVE_CREDENTIAL_PAYLOAD_BYTES {
            return Err(NativeStaticCredentialError::Invalid);
        }
        Ok(Self(bytes))
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_slice()
    }
}

impl fmt::Debug for NativeCredentialPayload {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NativeCredentialPayload([REDACTED])")
    }
}

impl NativeStaticCredential {
    /// Constructs one bounded credential submitted by the native sheet.
    pub fn new(
        access_key_id: String,
        secret_access_key: String,
        session_token: Option<String>,
    ) -> Result<Self, NativeStaticCredentialError> {
        Self::new_with_expiry(access_key_id, secret_access_key, session_token, None)
    }

    /// Constructs one bounded credential with an optional declared absolute
    /// expiry. The native sheet may parse RFC 3339 text through the companion
    /// constructor without exposing that text to WebView IPC.
    pub fn new_with_expiry(
        access_key_id: String,
        secret_access_key: String,
        session_token: Option<String>,
        expires_at: Option<SystemTime>,
    ) -> Result<Self, NativeStaticCredentialError> {
        if !is_valid_credential_component(&access_key_id, MAX_ACCESS_KEY_ID_BYTES)
            || !is_valid_credential_component(&secret_access_key, MAX_SECRET_ACCESS_KEY_BYTES)
            || session_token
                .as_ref()
                .is_some_and(|token| !is_valid_credential_component(token, MAX_SESSION_TOKEN_BYTES))
            || expires_at.is_some_and(|expiry| {
                expiry
                    .duration_since(UNIX_EPOCH)
                    .map_or(true, |duration| duration.as_secs() == ABSENT_EXPIRY_SECONDS)
            })
        {
            return Err(NativeStaticCredentialError::Invalid);
        }
        Ok(Self {
            secret: CredentialSecret {
                _access_key_id: Zeroizing::new(access_key_id),
                _secret_access_key: Zeroizing::new(secret_access_key),
                _session_token: session_token.map(Zeroizing::new),
                expires_at,
            },
        })
    }

    pub fn new_with_declared_expiry(
        access_key_id: String,
        secret_access_key: String,
        session_token: Option<String>,
        declared_expiry: Option<String>,
    ) -> Result<Self, NativeStaticCredentialError> {
        let expires_at = declared_expiry
            .map(|value| {
                chrono::DateTime::parse_from_rfc3339(&value)
                    .map(|expiry| SystemTime::from(expiry.to_utc()))
                    .map_err(|_| NativeStaticCredentialError::Invalid)
            })
            .transpose()?;
        Self::new_with_expiry(access_key_id, secret_access_key, session_token, expires_at)
    }

    fn into_payload(self) -> NativeCredentialPayload {
        let access_key_id = self.secret._access_key_id.as_bytes();
        let secret_access_key = self.secret._secret_access_key.as_bytes();
        let session_token = self
            .secret
            ._session_token
            .as_ref()
            .map(|token| token.as_bytes());
        let token_length = session_token
            .map(|token| u32::try_from(token.len()).expect("bounded session token length"))
            .unwrap_or(ABSENT_SESSION_TOKEN_LENGTH);
        let (expiry_seconds, expiry_nanos) = self
            .secret
            .expires_at
            .map(|expiry| {
                let duration = expiry
                    .duration_since(UNIX_EPOCH)
                    .expect("validated native credential expiry follows the Unix epoch");
                (duration.as_secs(), duration.subsec_nanos())
            })
            .unwrap_or((ABSENT_EXPIRY_SECONDS, 0));
        let payload_length = NATIVE_CREDENTIAL_HEADER_BYTES
            + access_key_id.len()
            + secret_access_key.len()
            + session_token.map_or(0, <[u8]>::len);
        let mut payload = Zeroizing::new(Vec::with_capacity(payload_length));
        payload.extend_from_slice(NATIVE_CREDENTIAL_MAGIC);
        payload.push(NATIVE_CREDENTIAL_VERSION);
        payload.extend_from_slice(
            &u32::try_from(access_key_id.len())
                .expect("bounded access key ID length")
                .to_be_bytes(),
        );
        payload.extend_from_slice(
            &u32::try_from(secret_access_key.len())
                .expect("bounded secret access key length")
                .to_be_bytes(),
        );
        payload.extend_from_slice(&token_length.to_be_bytes());
        payload.extend_from_slice(&expiry_seconds.to_be_bytes());
        payload.extend_from_slice(&expiry_nanos.to_be_bytes());
        payload.extend_from_slice(access_key_id);
        payload.extend_from_slice(secret_access_key);
        if let Some(session_token) = session_token {
            payload.extend_from_slice(session_token);
        }
        NativeCredentialPayload(payload)
    }

    fn from_payload(
        payload: &NativeCredentialPayload,
    ) -> Result<Self, NativeStaticCredentialError> {
        let bytes = payload.as_bytes();
        if bytes.len() < NATIVE_CREDENTIAL_LEGACY_HEADER_BYTES
            || &bytes[..4] != NATIVE_CREDENTIAL_MAGIC
            || !matches!(
                bytes[4],
                NATIVE_CREDENTIAL_LEGACY_VERSION | NATIVE_CREDENTIAL_VERSION
            )
        {
            return Err(NativeStaticCredentialError::Invalid);
        }
        let header_bytes = if bytes[4] == NATIVE_CREDENTIAL_LEGACY_VERSION {
            NATIVE_CREDENTIAL_LEGACY_HEADER_BYTES
        } else {
            NATIVE_CREDENTIAL_HEADER_BYTES
        };
        if bytes.len() < header_bytes {
            return Err(NativeStaticCredentialError::Invalid);
        }
        let access_length = read_payload_length(bytes, 5)? as usize;
        let secret_length = read_payload_length(bytes, 9)? as usize;
        let encoded_token_length = read_payload_length(bytes, 13)?;
        let token_length = if encoded_token_length == ABSENT_SESSION_TOKEN_LENGTH {
            None
        } else {
            Some(encoded_token_length as usize)
        };
        let expires_at = if bytes[4] == NATIVE_CREDENTIAL_LEGACY_VERSION {
            None
        } else {
            let seconds = read_payload_u64(bytes, 17)?;
            let nanos = read_payload_length(bytes, 25)?;
            if seconds == ABSENT_EXPIRY_SECONDS {
                if nanos != 0 {
                    return Err(NativeStaticCredentialError::Invalid);
                }
                None
            } else {
                if nanos >= 1_000_000_000 {
                    return Err(NativeStaticCredentialError::Invalid);
                }
                Some(
                    UNIX_EPOCH
                        .checked_add(Duration::new(seconds, nanos))
                        .ok_or(NativeStaticCredentialError::Invalid)?,
                )
            }
        };
        let expected_length = header_bytes
            .checked_add(access_length)
            .and_then(|length| length.checked_add(secret_length))
            .and_then(|length| length.checked_add(token_length.unwrap_or(0)))
            .ok_or(NativeStaticCredentialError::Invalid)?;
        if expected_length != bytes.len() {
            return Err(NativeStaticCredentialError::Invalid);
        }
        let access_end = header_bytes + access_length;
        let secret_end = access_end + secret_length;
        let access_key_id = std::str::from_utf8(&bytes[header_bytes..access_end])
            .map_err(|_| NativeStaticCredentialError::Invalid)?;
        let secret_access_key = std::str::from_utf8(&bytes[access_end..secret_end])
            .map_err(|_| NativeStaticCredentialError::Invalid)?;
        let session_token = token_length
            .map(|_| {
                std::str::from_utf8(&bytes[secret_end..])
                    .map(str::to_owned)
                    .map_err(|_| NativeStaticCredentialError::Invalid)
            })
            .transpose()?;
        Self::new_with_expiry(
            access_key_id.to_owned(),
            secret_access_key.to_owned(),
            session_token,
            expires_at,
        )
    }
}

impl fmt::Debug for NativeStaticCredential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NativeStaticCredential([REDACTED])")
    }
}

impl fmt::Debug for NativeStaticCredentialPromptOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Canceled => formatter.write_str("Canceled"),
            Self::Submitted(_) => formatter.write_str("Submitted([REDACTED])"),
            Self::SubmittedHdfs(_) => formatter.write_str("SubmittedHdfs([REDACTED])"),
            Self::SubmittedSftp(_) => formatter.write_str("SubmittedSftp([REDACTED])"),
            Self::SubmittedFtps(_) => formatter.write_str("SubmittedFtps([REDACTED])"),
        }
    }
}

fn read_payload_length(payload: &[u8], offset: usize) -> Result<u32, NativeStaticCredentialError> {
    let bytes: [u8; 4] = payload
        .get(offset..offset + 4)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(NativeStaticCredentialError::Invalid)?;
    Ok(u32::from_be_bytes(bytes))
}

fn read_payload_u64(payload: &[u8], offset: usize) -> Result<u64, NativeStaticCredentialError> {
    let bytes: [u8; 8] = payload
        .get(offset..offset + 8)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or(NativeStaticCredentialError::Invalid)?;
    Ok(u64::from_be_bytes(bytes))
}

fn native_store_availability(error: NativeCredentialStoreError) -> ConnectionAvailability {
    match error {
        NativeCredentialStoreError::Missing => ConnectionAvailability::Missing,
        NativeCredentialStoreError::Locked => ConnectionAvailability::Locked,
        NativeCredentialStoreError::Misconfigured | NativeCredentialStoreError::Duplicate => {
            ConnectionAvailability::Misconfigured
        }
        NativeCredentialStoreError::Unavailable => ConnectionAvailability::Unavailable,
    }
}

impl AccessLease {
    /// Must be checked immediately before every remote cache lookup or dispatch.
    pub fn authorize_request(&self) -> Result<(), AccessLeaseError> {
        if self.gate.revoked.load(Ordering::Acquire) {
            Err(AccessLeaseError::Revoked)
        } else if self._generation.is_expired_at((self.credential_now)()) {
            Err(AccessLeaseError::Expired)
        } else {
            Ok(())
        }
    }

    /// Must gate every remote completion before it mutates cache or evidence.
    pub fn admit_completion(&self) -> bool {
        !self.gate.revoked.load(Ordering::Acquire)
    }

    /// Mints an opaque native-only intent that can reacquire a fresh
    /// credential Generation for this lease's exact Connection Revision and
    /// target. The intent carries no credential bytes and cannot be used by a
    /// different Connection Authority.
    pub fn session_reacquire_intent(&self) -> SessionAccessIntent {
        SessionAccessIntent {
            gate: Arc::clone(&self.gate),
            connection: self._connection.clone(),
            target: self._target.clone(),
        }
    }

    pub(crate) fn remote_material(&self) -> RemoteLeaseMaterial {
        let credential = match &self._generation {
            CredentialGeneration::Anonymous => RemoteCredentialMaterial::Anonymous,
            CredentialGeneration::AwsStatic(secret) => RemoteCredentialMaterial::AwsStatic {
                access_key_id: secret._access_key_id.clone(),
                secret_access_key: secret._secret_access_key.clone(),
                session_token: secret._session_token.clone(),
            },
        };
        RemoteLeaseMaterial {
            connection_id: self._connection._connection_id.clone(),
            connection_display_name: self._connection._display_name.clone(),
            connection_revision: self._connection._connection_revision.clone(),
            credential_binding_id: self._connection._credential_binding_id.clone(),
            endpoint: self._connection._endpoint.clone(),
            addressing: self._connection._addressing,
            transport: self._connection._transport,
            mount_id: self._target._mount_id.clone(),
            bucket: self._target._bucket.clone(),
            prefix: self._target._prefix.clone(),
            region_binding: self._target._region_binding.clone(),
            credential,
            credential_expires_at: self._generation.expires_at(),
        }
    }
}

impl SessionCredentialResolution {
    /// Resolves a fresh Generation and admits it only while the exact retained
    /// Revision is still live. A rejected or failed resolution releases its
    /// temporary binding reservation automatically.
    pub async fn resolve(mut self) -> Result<AccessLease, ConnectionAuthorityError> {
        let generation =
            self.resolver
                .resolve_generation(
                    &self.connection._credential_source,
                    &self.connection._credential_binding_id,
                )
                .await
                .map_err(|availability| {
                    ConnectionAuthorityError::CredentialResolutionUnavailable { availability }
                })?;
        if self.gate.revoked.load(Ordering::Acquire) {
            return Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability: ConnectionAvailability::Revoked,
            });
        }
        self.reservation_active = false;
        Ok(AccessLease {
            gate: Arc::clone(&self.gate),
            _connection: self.connection.clone(),
            _target: self.target.clone(),
            _generation: generation,
            credential_now: Arc::clone(&self.resolver.credential_now),
        })
    }
}

impl SessionAccessIntent {
    /// Safe source-kind hint for explicit dispatch; no credential read occurs.
    pub fn uses_vault_credentials(&self) -> bool {
        matches!(
            self.connection._credential_source,
            CredentialSource::VaultStatic {}
        )
    }
}

impl SessionSourceAuthority {
    /// Safe presentation hint for the explicit dispatch preflight. This reads
    /// only the retained binding's source kind and never resolves credentials.
    pub fn uses_vault_credentials(&self) -> bool {
        matches!(
            self.connection._credential_source,
            CredentialSource::VaultStatic {}
        )
    }

    pub fn authorize_binding(&self) -> Result<(), AccessLeaseError> {
        if self.gate.revoked.load(Ordering::Acquire) {
            Err(AccessLeaseError::Revoked)
        } else {
            Ok(())
        }
    }

    pub fn session_reacquire_intent(&self) -> SessionAccessIntent {
        SessionAccessIntent {
            gate: Arc::clone(&self.gate),
            connection: self.connection.clone(),
            target: self.target.clone(),
        }
    }

    pub(crate) fn remote_binding(&self) -> RemoteSessionBindingMaterial {
        RemoteSessionBindingMaterial {
            connection_id: self.connection._connection_id.clone(),
            connection_display_name: self.connection._display_name.clone(),
            connection_revision: self.connection._connection_revision.clone(),
            credential_binding_id: self.connection._credential_binding_id.clone(),
            endpoint: self.connection._endpoint.clone(),
            addressing: self.connection._addressing,
            transport: self.connection._transport,
            mount_id: self.target._mount_id.clone(),
            bucket: self.target._bucket.clone(),
            prefix: self.target._prefix.clone(),
            region_binding: self.target._region_binding.clone(),
        }
    }
}

impl ConnectionDiscoveryLease {
    /// Must be checked before signing or dispatching every discovery request.
    pub fn authorize_request(&self) -> Result<(), AccessLeaseError> {
        if self.gate.revoked.load(Ordering::Acquire) {
            Err(AccessLeaseError::Revoked)
        } else if self._generation.is_expired_at((self.credential_now)()) {
            Err(AccessLeaseError::Expired)
        } else {
            Ok(())
        }
    }

    /// Rejects late remote completion after Revision revocation.
    pub fn admit_completion(&self) -> bool {
        !self.gate.revoked.load(Ordering::Acquire)
    }

    pub(crate) fn remote_material(&self) -> RemoteDiscoveryMaterial {
        let credential = match &self._generation {
            CredentialGeneration::Anonymous => RemoteCredentialMaterial::Anonymous,
            CredentialGeneration::AwsStatic(secret) => RemoteCredentialMaterial::AwsStatic {
                access_key_id: secret._access_key_id.clone(),
                secret_access_key: secret._secret_access_key.clone(),
                session_token: secret._session_token.clone(),
            },
        };
        RemoteDiscoveryMaterial {
            connection_revision: self._connection._connection_revision.clone(),
            endpoint: self._connection._endpoint.clone(),
            addressing: self._connection._addressing,
            transport: self._connection._transport,
            credential,
        }
    }
}

impl Drop for AccessLease {
    fn drop(&mut self) {
        self.gate.active_leases.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Drop for SessionCredentialResolution {
    fn drop(&mut self) {
        if self.reservation_active {
            self.gate.active_leases.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

impl Drop for SessionSourceAuthority {
    fn drop(&mut self) {
        self.gate.active_leases.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Drop for ConnectionDiscoveryLease {
    fn drop(&mut self) {
        self.gate.active_leases.fetch_sub(1, Ordering::AcqRel);
    }
}

impl fmt::Debug for AccessLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AccessLease { native_capability: [REDACTED] }")
    }
}

impl fmt::Debug for ConnectionDiscoveryLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ConnectionDiscoveryLease { native_capability: [REDACTED] }")
    }
}

impl fmt::Debug for SessionAccessIntent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SessionAccessIntent { native_capability: [REDACTED] }")
    }
}

impl fmt::Debug for SessionCredentialResolution {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SessionCredentialResolution { native_capability: [REDACTED] }")
    }
}

impl fmt::Debug for SessionSourceAuthority {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SessionSourceAuthority { native_capability: [REDACTED] }")
    }
}

impl fmt::Debug for ConnectionAuthority {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ConnectionAuthority { native_registry: [REDACTED] }")
    }
}

impl CredentialSecret {
    fn is_usable(&self) -> bool {
        !self._access_key_id.is_empty() && !self._secret_access_key.is_empty()
    }

    fn is_expired_at(&self, now: SystemTime) -> bool {
        self.expires_at.is_some_and(|expiry| now >= expiry)
    }
}

fn is_valid_credential_component(value: &str, max_bytes: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_bytes
        && value
            .bytes()
            .all(|byte| byte.is_ascii() && !byte.is_ascii_control())
}

impl fmt::Debug for CredentialSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CredentialSecret([REDACTED])")
    }
}

impl CredentialGeneration {
    fn is_usable(&self) -> bool {
        match self {
            Self::Anonymous => true,
            Self::AwsStatic(secret) => secret.is_usable(),
        }
    }

    fn is_expired_at(&self, now: SystemTime) -> bool {
        match self {
            Self::Anonymous => false,
            Self::AwsStatic(secret) => secret.is_expired_at(now),
        }
    }

    fn expires_at(&self) -> Option<SystemTime> {
        match self {
            Self::Anonymous => None,
            Self::AwsStatic(secret) => secret.expires_at,
        }
    }
}

impl ConnectionChangeIntent {
    const fn expected_document_revision(&self) -> u64 {
        match self {
            Self::CreateHdfsConnection {
                expected_document_revision,
                ..
            }
            | Self::ReplaceHdfsConnectionAccess {
                expected_document_revision,
                ..
            }
            | Self::CreateSftpConnection {
                expected_document_revision,
                ..
            }
            | Self::ReplaceSftpConnectionAccess {
                expected_document_revision,
                ..
            }
            | Self::CreateSftpMountedRoot {
                expected_document_revision,
                ..
            }
            | Self::UpdateSftpMountedRoot {
                expected_document_revision,
                ..
            }
            | Self::CreateFtpsConnection {
                expected_document_revision,
                ..
            }
            | Self::ReplaceFtpsConnectionAccess {
                expected_document_revision,
                ..
            }
            | Self::CreateFtpsMountedRoot {
                expected_document_revision,
                ..
            }
            | Self::UpdateFtpsMountedRoot {
                expected_document_revision,
                ..
            }
            | Self::CreateConnection {
                expected_document_revision,
                ..
            }
            | Self::UpdateConnectionPresentation {
                expected_document_revision,
                ..
            }
            | Self::ReplaceConnectionAccess {
                expected_document_revision,
                ..
            }
            | Self::DeleteConnection {
                expected_document_revision,
                ..
            }
            | Self::CreateHdfsMountedRoot {
                expected_document_revision,
                ..
            }
            | Self::UpdateHdfsMountedRoot {
                expected_document_revision,
                ..
            }
            | Self::CreateMountedRoot {
                expected_document_revision,
                ..
            }
            | Self::UpdateMountedRoot {
                expected_document_revision,
                ..
            }
            | Self::ForgetMountedRoot {
                expected_document_revision,
                ..
            } => *expected_document_revision,
        }
    }
}

impl From<&ConnectionRecord> for ConnectionProjection {
    fn from(connection: &ConnectionRecord) -> Self {
        Self {
            connection_id: connection.connection_id.clone(),
            display_name: connection.display_name.clone(),
            presentation_order: connection.presentation_order,
            connection_revision: connection.connection_revision.clone(),
            access: connection.access.clone(),
            credential_binding_id: connection.credential_binding.binding_id.clone(),
            credential_source: connection.credential_binding.source.clone(),
            availability: ConnectionAvailability::Unchecked,
            host_key_trust: connection.host_key_trust.clone(),
            host_key_observation: None,
            host_key_matched_at_unix_ms: None,
            certificate_trust: connection.certificate_trust.as_deref().cloned(),
            certificate_observation: None,
            certificate_matched_at_unix_ms: None,
        }
    }
}

impl From<&MountedRootRecord> for MountedRootProjection {
    fn from(mounted_root: &MountedRootRecord) -> Self {
        Self {
            mount_id: mounted_root.mount_id.clone(),
            connection_id: mounted_root.connection_id.clone(),
            display_name: mounted_root.display_name.clone(),
            root: mounted_root.root.clone(),
        }
    }
}

impl From<SettingsApplyError> for ConnectionAuthorityError {
    fn from(error: SettingsApplyError) -> Self {
        match error {
            SettingsApplyError::StaleDocumentRevision { expected, actual } => {
                Self::StaleDocumentRevision { expected, actual }
            }
            error => Self::Settings(error),
        }
    }
}

impl From<PortableSettingsError> for ConnectionAuthorityError {
    fn from(error: PortableSettingsError) -> Self {
        Self::PortableSettings(error)
    }
}

impl fmt::Display for ConnectionAuthorityError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StaleDocumentRevision { expected, actual } => write!(
                formatter,
                "stale application settings revision: expected {expected}, actual {actual}"
            ),
            Self::UnknownConnection => formatter.write_str("unknown Connection"),
            Self::UnknownMountedRoot => formatter.write_str("unknown Mounted Root Specification"),
            Self::UnsupportedProtocol => {
                formatter.write_str("this protocol does not support the operation")
            }
            Self::StaleConnectionRevision { expected, actual } => write!(
                formatter,
                "stale Connection Revision: expected {expected}, actual {actual}"
            ),
            Self::CredentialResolutionUnavailable { availability } => write!(
                formatter,
                "Credential Generation is unavailable: {availability:?}"
            ),
            Self::InvalidSessionAccessIntent => {
                formatter.write_str("invalid Session access reacquisition intent")
            }
            Self::NativeCredentialPresentation { status } => write!(
                formatter,
                "native credential presentation failed: {status:?}"
            ),
            Self::NativeCredentialStore { operation, status } => write!(
                formatter,
                "native credential store operation {operation:?} failed: {status:?}"
            ),
            Self::NativeCredentialCompensationFailed { status } => write!(
                formatter,
                "native credential staging compensation failed: {status:?}"
            ),
            Self::SftpHostKeyObservationStale => {
                formatter.write_str("the SFTP host-key observation is no longer current")
            }
            Self::SftpHostKeyNotConfirmable => {
                formatter.write_str("an SFTP host certificate cannot be trusted")
            }
            Self::FtpsCertificateObservationStale => {
                formatter.write_str("the FTPS certificate observation is no longer current")
            }
            Self::IdentityGeneration(_) => {
                formatter.write_str("native registry identity generation failed")
            }
            Self::PortableSettings(_) => formatter.write_str("portable settings are invalid"),
            Self::Settings(_) => formatter.write_str("Connection registry commit failed"),
        }
    }
}

impl std::error::Error for ConnectionAuthorityError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::IdentityGeneration(error) => Some(error),
            Self::PortableSettings(error) => Some(error),
            Self::Settings(error) => Some(error),
            Self::StaleDocumentRevision { .. }
            | Self::UnknownConnection
            | Self::UnknownMountedRoot
            | Self::UnsupportedProtocol
            | Self::StaleConnectionRevision { .. }
            | Self::CredentialResolutionUnavailable { .. }
            | Self::InvalidSessionAccessIntent
            | Self::NativeCredentialPresentation { .. }
            | Self::NativeCredentialStore { .. }
            | Self::NativeCredentialCompensationFailed { .. }
            | Self::SftpHostKeyObservationStale
            | Self::SftpHostKeyNotConfirmable
            | Self::FtpsCertificateObservationStale => None,
        }
    }
}

fn native_identity(kind: &str) -> Result<String, ConnectionAuthorityError> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|error| {
        ConnectionAuthorityError::IdentityGeneration(io::Error::other(error.to_string()))
    })?;
    Ok(format!("{kind}.{:032x}", u128::from_be_bytes(random)))
}

fn persisted_source(intent: CredentialSourceIntent) -> Option<CredentialSource> {
    match intent {
        CredentialSourceIntent::VaultStatic => None,
        CredentialSourceIntent::Anonymous => Some(CredentialSource::Anonymous {}),
    }
}

fn ensure_connection_revision(
    connection: &ConnectionRecord,
    expected: &str,
) -> Result<(), ConnectionAuthorityError> {
    if connection.connection_revision == expected {
        Ok(())
    } else {
        Err(ConnectionAuthorityError::StaleConnectionRevision {
            expected: expected.to_owned(),
            actual: connection.connection_revision.clone(),
        })
    }
}

fn connection_target(connection: &ConnectionRecord) -> ConnectionMutationTarget {
    ConnectionMutationTarget::Connection {
        connection_id: connection.connection_id.clone(),
        connection_revision: connection.connection_revision.clone(),
        credential_binding_id: connection.credential_binding.binding_id.clone(),
    }
}

fn applied(
    receipt: crate::application_settings::MutationReceipt,
    target: ConnectionMutationTarget,
) -> ConnectionMutationOutcome {
    ConnectionMutationOutcome::Applied(ConnectionMutationReceipt {
        document_revision: receipt.document_revision(),
        changed: receipt.changed(),
        target,
    })
}

fn require_s3_connection(
    connection: &ConnectionRecord,
) -> Result<&S3ConnectionAccessV1, ConnectionAuthorityError> {
    connection
        .access
        .s3()
        .ok_or(ConnectionAuthorityError::UnsupportedProtocol)
}

fn require_s3_root(root: &MountedRootRecord) -> Result<&S3MountedRootV1, ConnectionAuthorityError> {
    root.root
        .s3()
        .ok_or(ConnectionAuthorityError::UnsupportedProtocol)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application_settings::{SettingsCommitFailpoint, SettingsMutation, SettingsStartup};
    use std::collections::HashMap;
    use std::sync::Mutex;

    type InMemoryNativeItems = Arc<Mutex<HashMap<String, Vec<u8>>>>;

    #[test]
    #[ignore = "run alone: exercises the process-global 32-slot Check queue"]
    fn hdfs_connection_check_unlock_waiters_share_original_queue_and_retire_real_futures() {
        struct Waiter(Arc<AtomicUsize>);
        impl Future for Waiter {
            type Output = ();
            fn poll(self: Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<()> {
                std::task::Poll::Pending
            }
        }
        impl Drop for Waiter {
            fn drop(&mut self) {
                // Its backing is still paid while the future is destroyed.
                assert!(
                    crate::hdfs_account::HdfsAggregate::global()
                        .snapshot()
                        .live
                        .queued_operations
                        > 0
                );
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let aggregate = crate::hdfs_account::HdfsAggregate::global();
        let before = aggregate.snapshot();
        let account = aggregate
            .begin_host_operation(std::time::Instant::now() + Duration::from_secs(15))
            .unwrap();
        let operation_slot = account.reserve_queue(1).unwrap();
        let retired = Arc::new(AtomicUsize::new(0));
        let mut waiters = Vec::new();
        for _ in 0..31 {
            waiters.push(HdfsCheckUnlock::reserve(Waiter(Arc::clone(&retired)), 1024).unwrap());
        }
        assert_eq!(aggregate.snapshot().live.queued_operations, 32);
        assert!(matches!(
            HdfsCheckUnlock::reserve(std::future::pending::<()>(), 1024),
            Err(hdfs_access::HdfsAccessFailure::Funding)
        ));
        drop(waiters.pop());
        assert_eq!(retired.load(Ordering::SeqCst), 1);
        assert_eq!(aggregate.snapshot().live.queued_operations, 31);
        let replacement = HdfsCheckUnlock::reserve(Waiter(Arc::clone(&retired)), 1024).unwrap();
        drop(waiters);
        drop(replacement);
        assert_eq!(retired.load(Ordering::SeqCst), 32);
        let mut handoff = HdfsCheckUnlock::reserve(std::future::ready(()), 1024).unwrap();
        assert_eq!(aggregate.snapshot().live.queued_operations, 2);
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(Pin::new(&mut handoff).poll(&mut context).is_ready());
        // Completed unlock still owns its slot during runtime-startup/registry
        // waits; the caller releases it only at synchronous operation handoff.
        assert_eq!(aggregate.snapshot().live.queued_operations, 2);
        drop(handoff);
        assert_eq!(aggregate.snapshot().live.queued_operations, 1);
        drop(operation_slot);
        drop(account);
        assert_eq!(aggregate.snapshot().live, before.live);
        assert!(!aggregate.snapshot().accounting_fault);
    }

    fn in_memory_native_store() -> (NativeCredentialStore, InMemoryNativeItems) {
        let items = Arc::new(Mutex::new(HashMap::<String, Vec<u8>>::new()));
        let add_items = Arc::clone(&items);
        let read_items = Arc::clone(&items);
        let delete_items = Arc::clone(&items);
        let store = NativeCredentialStore::new(
            move |binding_id, payload| {
                let items = Arc::clone(&add_items);
                async move {
                    items
                        .lock()
                        .expect("test store lock")
                        .insert(binding_id, payload.as_bytes().to_vec());
                    Ok(())
                }
            },
            move |binding_id| {
                let items = Arc::clone(&read_items);
                async move {
                    let payload = items
                        .lock()
                        .expect("test store lock")
                        .get(&binding_id)
                        .cloned()
                        .ok_or(NativeCredentialStoreError::Missing)?;
                    NativeCredentialPayload::new(payload)
                        .map_err(|_| NativeCredentialStoreError::Misconfigured)
                }
            },
            move |binding_id| {
                let items = Arc::clone(&delete_items);
                async move {
                    items.lock().expect("test store lock").remove(&binding_id);
                    Ok(())
                }
            },
        );
        (store, items)
    }

    fn put_test_credential(items: &InMemoryNativeItems, access: &str, secret: &str) {
        let payload = NativeStaticCredential::new(access.to_owned(), secret.to_owned(), None)
            .unwrap()
            .into_payload();
        items
            .lock()
            .unwrap()
            .insert("binding.source.1".to_owned(), payload.as_bytes().to_vec());
    }

    fn test_presenter() -> NativeStaticCredentialPresenter {
        NativeStaticCredentialPresenter::new(|| async {
            Ok(NativeStaticCredentialPromptOutcome::Submitted(
                NativeStaticCredential::new(
                    "fault-access".to_owned(),
                    "fault-secret".to_owned(),
                    None,
                )
                .expect("valid test secret"),
            ))
        })
    }

    #[test]
    fn native_static_credentials_reject_header_control_material_before_signing() {
        assert!(matches!(
            NativeStaticCredential::new("access\nheader".to_owned(), "secret".to_owned(), None,),
            Err(NativeStaticCredentialError::Invalid)
        ));
        assert!(matches!(
            NativeStaticCredential::new(
                "access".to_owned(),
                "secret".to_owned(),
                Some("token\rheader".to_owned()),
            ),
            Err(NativeStaticCredentialError::Invalid)
        ));
    }

    #[test]
    fn native_static_payload_round_trips_expiry_and_accepts_legacy_v1() {
        let expires_at = UNIX_EPOCH + Duration::new(2_000_000_000, 123_456_789);
        let credential = NativeStaticCredential::new_with_expiry(
            "expiry-access".to_owned(),
            "expiry-secret".to_owned(),
            Some("expiry-token".to_owned()),
            Some(expires_at),
        )
        .expect("construct one expiring native credential");
        let payload = credential.into_payload();
        assert_eq!(payload.as_bytes()[4], NATIVE_CREDENTIAL_VERSION);
        let restored = NativeStaticCredential::from_payload(&payload)
            .expect("restore the version-two vault envelope");
        assert_eq!(restored.secret.expires_at, Some(expires_at));

        let mut legacy = payload.as_bytes()[..NATIVE_CREDENTIAL_LEGACY_HEADER_BYTES].to_vec();
        legacy[4] = NATIVE_CREDENTIAL_LEGACY_VERSION;
        legacy.extend_from_slice(&payload.as_bytes()[NATIVE_CREDENTIAL_HEADER_BYTES..]);
        let legacy = NativeCredentialPayload::new(legacy).expect("wrap the legacy envelope");
        let restored = NativeStaticCredential::from_payload(&legacy)
            .expect("restore a version-one vault envelope without expiry");
        assert_eq!(restored.secret.expires_at, None);
    }

    fn settings_with_connection(
        app_config_directory: &std::path::Path,
        source: CredentialSource,
    ) -> NativeSettings {
        let mut settings = match NativeSettings::open(app_config_directory)
            .expect("open isolated application settings")
        {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated settings must begin at first run"),
        };
        settings
            .apply(
                0,
                SettingsMutation::CreateConnection {
                    connection: ConnectionRecord {
                        connection_id: "connection.source".to_owned(),
                        display_name: "Source".to_owned(),
                        presentation_order: 0,
                        connection_revision: "revision.source.1".to_owned(),
                        access: ConnectionAccessV1::S3(S3ConnectionAccessV1 {
                            endpoint: test_custom_endpoint(),
                            addressing: Addressing::PathStyle,
                            transport: TransportSecurity::HttpCleartext,
                        }),
                        credential_binding: CredentialBinding {
                            binding_id: "binding.source.1".to_owned(),
                            source,
                        },
                        host_key_trust: None,
                        certificate_trust: None,
                    },
                },
            )
            .expect("seed one valid Connection");
        settings
    }

    fn test_custom_endpoint() -> ConnectionEndpoint {
        ConnectionEndpoint::Custom {
            base_url: "http://127.0.0.1:8333".to_owned(),
            signing_region: "us-east-1".to_owned(),
            default_bucket_region: "us-east-1".to_owned(),
        }
    }

    // The HD-1 driver can start only once per process, and its task payment is
    // intentionally retained. Run separately from the other driver unit tests.
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    #[ignore = "run alone: cargo test -p prisena-core --locked --lib hdfs_connection_check_runtime_joins -- --ignored --test-threads=1"]
    fn hdfs_connection_check_runtime_joins_its_thread_and_original_driver() {
        let aggregate = crate::hdfs_account::HdfsAggregate::global();
        let before = aggregate.snapshot();
        let runtime = HdfsConnectionCheckRuntime::start().unwrap();
        let submitter = runtime.submitter().unwrap();
        drop(submitter);
        drop(runtime); // signals stop, awaits actual driver join, joins the OS thread
        let after = aggregate.snapshot();
        assert!(!after.accounting_fault);
        assert!(after.live.bytes > before.live.bytes); // retained process task only
        let mut expected = before.live;
        expected.tasks += 1;
        expected.bytes = after.live.bytes;
        assert_eq!(after.live, expected);
        assert!(HdfsConnectionCheckRuntime::start().is_err());
        assert_eq!(aggregate.snapshot().live, after.live);
        assert!(!aggregate.snapshot().accounting_fault);
    }

    #[tokio::test]
    async fn hdfs_connection_check_routing_preserves_legacy_and_revision_fences() {
        let directory = tempfile::tempdir().unwrap();
        let mut settings =
            settings_with_connection(directory.path(), CredentialSource::VaultStatic {});
        let config: HdfsConnectionSettingsV1 = serde_json::from_value(serde_json::json!({
            "schemaVersion":1,"realm":"EXAMPLE.TEST","clientPrincipal":"viewer@EXAMPLE.TEST",
            "kdcEndpoints":[{"host":"would-contact.invalid","port":88}],
            "nameNode":{"endpoint":{"host":"nn.invalid","port":8020},"servicePrincipal":"nn/explicit@EXAMPLE.TEST"},
            "dataNodeMappings":[{"advertisedEndpoint":{"host":"dn.invalid","port":9866},"connectEndpoint":{"host":"dn.invalid","port":9868},"servicePrincipal":"dn/explicit@EXAMPLE.TEST"}],
            "protection":"aes256Sha2GssapiPrivacyV1"
        })).unwrap();
        settings
            .apply(
                1,
                SettingsMutation::CreateConnection {
                    connection: ConnectionRecord {
                        connection_id: "connection.hdfs".into(),
                        display_name: "Fictitious HDFS".into(),
                        presentation_order: 1,
                        connection_revision: "revision.hdfs.1".into(),
                        access: ConnectionAccessV1::Hdfs(config.clone()),
                        credential_binding: CredentialBinding {
                            binding_id: "binding.hdfs".into(),
                            source: CredentialSource::VaultStatic {},
                        },
                        host_key_trust: None,
                        certificate_trust: None,
                    },
                },
            )
            .unwrap();
        let authority = ConnectionAuthority::new(settings);
        assert!(matches!(
            authority.hdfs_connection_check_target("connection.hdfs", "revision.hdfs.1", false),
            Err(ConnectionAuthorityError::UnsupportedProtocol)
        ));
        assert_eq!(
            authority
                .hdfs_connection_check_target("connection.hdfs", "revision.hdfs.1", true)
                .unwrap(),
            Some(&config)
        );
        assert!(matches!(
            authority.hdfs_connection_check_target("connection.hdfs", "revision.stale", true),
            Err(ConnectionAuthorityError::StaleConnectionRevision { .. })
        ));
        assert!(
            authority
                .hdfs_connection_check_target("connection.source", "revision.source.1", false)
                .unwrap()
                .is_none()
        );
        assert!(matches!(
            authority
                .check_current("connection.hdfs", "revision.hdfs.1")
                .await,
            Err(ConnectionAuthorityError::UnsupportedProtocol)
        ));
    }

    #[tokio::test]
    async fn portable_settings_round_trip_without_reusing_any_local_identity() {
        let source_directory = tempfile::tempdir().expect("create source settings directory");
        let source_settings =
            settings_with_connection(source_directory.path(), CredentialSource::VaultStatic {});
        let mut source = ConnectionAuthority::new(source_settings);
        source
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: "connection.source".to_owned(),
                display_name: "Warehouse".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: "tables/orders".to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .expect("seed one portable Mounted Root");
        let worker_mutations = [
            WorkerJobSetting::OpenConcurrency(Some(3)),
            WorkerJobSetting::QueryConcurrency(Some(2)),
            WorkerJobSetting::GenerateConcurrency(Some(2)),
            WorkerJobSetting::LiveReadConcurrency(Some(3)),
            WorkerJobSetting::QueuedJobs(Some(80)),
            WorkerJobSetting::QueuedJobsPerWindow(Some(40)),
            WorkerJobSetting::QueuedParametersMib(Some(80)),
            WorkerJobSetting::ControlTimeoutSeconds(Some(6)),
            WorkerJobSetting::TransferTimeoutSeconds(Some(31)),
            WorkerJobSetting::CredentialWaitSeconds(Some(16)),
            WorkerJobSetting::CancelDrainSeconds(Some(31)),
            WorkerJobSetting::QueryExecutionSeconds(Some(60)),
            WorkerJobSetting::GenerateExecutionSeconds(Some(60)),
            WorkerJobSetting::ResultRows(Some(600)),
            WorkerJobSetting::ResultBatchSummaries(Some(65)),
            WorkerJobSetting::ResultCellCharacters(Some(5_000)),
            WorkerJobSetting::ResultPayloadMib(Some(9)),
            WorkerJobSetting::RunMetricsMib(Some(128)),
            WorkerJobSetting::StagedEvidenceMib(Some(512)),
            WorkerJobSetting::UnclaimedResultSeconds(Some(601)),
            WorkerJobSetting::UnclaimedResults(Some(65)),
            WorkerJobSetting::UnclaimedResultMib(Some(80)),
        ];
        let mut revision = 2;
        for setting in worker_mutations {
            revision = source
                .apply_preference_mutation(
                    revision,
                    PreferenceMutation::SetWorkerJobSetting { setting },
                    &[],
                )
                .expect("seed every portable Worker Job preference")
                .document_revision;
        }
        let expected_worker_settings = source.worker_job_settings();

        let portable = source
            .export_portable_settings()
            .expect("export credential-free desired settings");
        let text = String::from_utf8(portable.clone()).expect("portable settings are UTF-8 JSON");
        assert!(text.contains("prisena.portable-connection-settings"));
        assert!(text.contains("Warehouse"));
        assert!(!text.contains("connection.source"));
        assert!(!text.contains("revision.source.1"));
        assert!(!text.contains("binding.source.1"));
        assert!(!text.contains("mount."));
        assert!(!text.contains("credentialSource"));
        assert!(!text.contains("credentialBinding"));
        assert!(text.contains("\"openConcurrency\": 3"));
        assert!(text.contains("\"unclaimedResultMib\": 80"));
        assert!(text.contains("\"runMetricsMib\": 128"));
        assert!(text.contains("\"stagedEvidenceMib\": 512"));

        let imported_directory = tempfile::tempdir().expect("create import settings directory");
        let imported_settings = match NativeSettings::open(imported_directory.path())
            .expect("open isolated import settings")
        {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated import registry begins empty"),
        };
        let (store, _) = in_memory_native_store();
        let mut imported =
            ConnectionAuthority::new_with_native_credential_store(imported_settings, store);
        let snapshot = imported
            .import_portable_settings(0, &portable)
            .expect("import desired settings with fresh local identities");

        assert_eq!(snapshot.document_revision, 1);
        assert_eq!(snapshot.connections.len(), 1);
        assert_eq!(snapshot.mounted_roots.len(), 1);
        assert_eq!(imported.worker_job_settings(), expected_worker_settings);
        let connection = &snapshot.connections[0];
        let mounted_root = &snapshot.mounted_roots[0];
        assert_ne!(connection.connection_id, "connection.source");
        assert_ne!(connection.connection_revision, "revision.source.1");
        assert_ne!(connection.credential_binding_id, "binding.source.1");
        assert_eq!(
            connection.credential_source,
            CredentialSource::VaultStatic {}
        );
        assert_eq!(mounted_root.connection_id, connection.connection_id);
        assert_ne!(mounted_root.mount_id, "mount.source");
        assert_eq!(
            imported
                .check_current(&connection.connection_id, &connection.connection_revision)
                .await
                .expect("missing imported binding is a safe availability result")
                .availability,
            ConnectionAvailability::Missing,
        );

        let reset = imported
            .reset_settings(snapshot.document_revision)
            .expect("reset through the same replacement transition");
        assert_eq!(reset.document_revision, 2);
        assert!(reset.connections.is_empty());
        assert!(reset.mounted_roots.is_empty());
        assert_eq!(reset.connection_deletion_tombstone_count, 1);
        assert_eq!(reset.credential_cleanup_tombstone_count, 1);
        assert_eq!(
            imported.worker_job_settings(),
            WorkerJobSettingsV1::default()
        );
    }

    #[test]
    fn portable_import_rejects_local_identity_and_unknown_state_fields() {
        let directory = tempfile::tempdir().expect("create isolated import settings directory");
        let settings =
            match NativeSettings::open(directory.path()).expect("open isolated import settings") {
                SettingsStartup::FirstRun(settings) => settings,
                _ => panic!("isolated import registry begins empty"),
            };
        let mut authority = ConnectionAuthority::new(settings);
        let payload = br#"{
          "format": "prisena.portable-connection-settings",
          "schemaVersion": 1,
          "connections": [{
            "connectionId": "connection.from-another-install",
            "displayName": "Rejected",
            "presentationOrder": 0,
            "endpoint": {"kind": "awsRegional", "region": "us-east-1"},
            "addressing": "virtualHostedStyle",
            "transport": "httpsSystemTrust",
            "mountedRoots": []
          }]
        }"#;

        assert!(matches!(
            authority.import_portable_settings(0, payload),
            Err(ConnectionAuthorityError::PortableSettings(_))
        ));
        assert_eq!(authority.snapshot().document_revision, 0);
        assert!(authority.snapshot().connections.is_empty());
    }

    #[tokio::test]
    async fn portable_replacement_revokes_every_removed_connection_lease() {
        let directory = tempfile::tempdir().expect("create isolated replacement directory");
        let settings = settings_with_connection(directory.path(), CredentialSource::Anonymous {});
        let mut authority = ConnectionAuthority::new(settings);
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: "connection.source".to_owned(),
                display_name: "Lease root".to_owned(),
                bucket: "lease-bucket".to_owned(),
                prefix: String::new(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .expect("seed one lease target");
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("Mounted Root creation is applied")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("Mounted Root creation returns its identity")
        };
        let lease = authority
            .acquire(AccessIntent {
                connection_id: "connection.source".to_owned(),
                connection_revision: "revision.source.1".to_owned(),
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .await
            .expect("acquire one live old-Revision lease");
        assert_eq!(lease.authorize_request(), Ok(()));

        authority
            .reset_settings(2)
            .expect("commit one empty desired replacement");

        assert_eq!(lease.authorize_request(), Err(AccessLeaseError::Revoked));
        assert!(!lease.admit_completion());
    }

    #[tokio::test]
    async fn declared_expiry_blocks_every_later_lease_request_at_the_boundary() {
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let settings = settings_with_connection(
            app_config_directory.path(),
            CredentialSource::VaultStatic {},
        );
        let (store, items) = in_memory_native_store();
        let expiry = UNIX_EPOCH + Duration::from_secs(2_000_000_000);
        let payload = NativeStaticCredential::new_with_expiry(
            "expiry-access".to_owned(),
            "expiry-secret".to_owned(),
            Some("expiry-token".to_owned()),
            Some(expiry),
        )
        .expect("construct an expiring credential")
        .into_payload();
        items
            .lock()
            .expect("test store lock")
            .insert("binding.source.1".to_owned(), payload.as_bytes().to_vec());
        let now = Arc::new(Mutex::new(UNIX_EPOCH + Duration::from_secs(1_999_999_999)));
        let clock_now = Arc::clone(&now);
        let mut authority = ConnectionAuthority::new_with_native_credential_store(settings, store);
        authority.credential_now = Arc::new(move || *clock_now.lock().expect("test clock lock"));
        let check = authority
            .check_current("connection.source", "revision.source.1")
            .await
            .expect("an unexpired Generation is locally ready");
        assert_eq!(check.availability, ConnectionAvailability::Ready);
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: "connection.source".to_owned(),
                display_name: "Expiry root".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: "tables".to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .expect("create one registry-derived target");
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("Mount mutation completes")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("Mount mutation returns identity")
        };
        let lease = authority
            .acquire(AccessIntent {
                connection_id: "connection.source".to_owned(),
                connection_revision: "revision.source.1".to_owned(),
                target: RegistryDerivedTarget::MountedRoot {
                    mount_id: mount_id.clone(),
                },
            })
            .await
            .expect("acquire the Generation before expiry");
        let discovery = authority
            .acquire_bucket_discovery("connection.source", "revision.source.1")
            .await
            .expect("acquire discovery before expiry");

        *now.lock().expect("test clock lock") = expiry;
        assert_eq!(lease.authorize_request(), Err(AccessLeaseError::Expired));
        assert_eq!(
            discovery.authorize_request(),
            Err(AccessLeaseError::Expired)
        );
        let check = authority
            .check_current("connection.source", "revision.source.1")
            .await
            .expect("an expired Generation remains a sanitized Check outcome");
        assert_eq!(check.availability, ConnectionAvailability::Expired);
        let error = authority
            .acquire(AccessIntent {
                connection_id: "connection.source".to_owned(),
                connection_revision: "revision.source.1".to_owned(),
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .await
            .expect_err("a new lease is never issued from an expired Generation");
        assert!(matches!(
            error,
            ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability: ConnectionAvailability::Expired
            }
        ));
    }

    #[tokio::test]
    async fn session_source_freezes_without_credentials_and_survives_edit_and_forget_until_revoke()
    {
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let settings = settings_with_connection(
            app_config_directory.path(),
            CredentialSource::VaultStatic {},
        );
        let (store, items) = in_memory_native_store();
        let mut authority = ConnectionAuthority::new_with_native_credential_store(settings, store);
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: "connection.source".to_owned(),
                display_name: "Warehouse".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: "tables/orders".to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .expect("create one registry-derived target");
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("vault source needs no native handoff")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("mount creation returns its identity")
        };

        let source = authority
            .bind_session_source(AccessIntent {
                connection_id: "connection.source".to_owned(),
                connection_revision: "revision.source.1".to_owned(),
                target: RegistryDerivedTarget::MountedRoot {
                    mount_id: mount_id.clone(),
                },
            })
            .expect("binding succeeds before the vault credential exists");
        assert!(source.uses_vault_credentials());
        assert!(source.session_reacquire_intent().uses_vault_credentials());
        let frozen = source.remote_binding();
        assert_eq!(frozen.connection_revision, "revision.source.1");
        assert_eq!(frozen.credential_binding_id, "binding.source.1");
        assert_eq!(frozen.mount_id, mount_id);
        assert_eq!(frozen.bucket, "warehouse");
        assert_eq!(frozen.prefix, "tables/orders");
        assert_eq!(frozen.endpoint, test_custom_endpoint());
        assert_eq!(frozen.addressing, Addressing::PathStyle);
        assert_eq!(frozen.transport, TransportSecurity::HttpCleartext);
        assert_eq!(frozen.region_binding, RegionBinding::ConnectionDefault);
        assert_eq!(
            format!("{source:?}"),
            "SessionSourceAuthority { native_capability: [REDACTED] }"
        );

        let revised = authority
            .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
                expected_document_revision: 2,
                connection_id: "connection.source".to_owned(),
                expected_connection_revision: "revision.source.1".to_owned(),
                endpoint: ConnectionEndpoint::AwsRegional {
                    region: "us-west-2".to_owned(),
                },
                addressing: Addressing::VirtualHostedStyle,
                transport: TransportSecurity::HttpsSystemTrust,
                credential: CredentialChangeIntent::KeepCurrent,
            })
            .expect("publish a fresh mutable registry Revision");
        let ConnectionMutationOutcome::Applied(revised) = revised else {
            panic!("retained vault binding needs no native handoff")
        };
        let ConnectionMutationTarget::Connection {
            connection_revision: current_revision,
            ..
        } = revised.target
        else {
            panic!("access edit returns the new Connection Revision")
        };
        authority
            .apply(ConnectionChangeIntent::ForgetMountedRoot {
                expected_document_revision: 3,
                mount_id,
            })
            .expect("forget the mutable registry Mount");

        put_test_credential(&items, "FIRST_ACCESS", "FIRST_SECRET");
        let first = authority
            .reacquire_session(source.session_reacquire_intent())
            .await
            .expect("reacquire from the frozen Session source after edit and forget");
        put_test_credential(&items, "SECOND_ACCESS", "SECOND_SECRET");
        let second = authority
            .reacquire_session(source.session_reacquire_intent())
            .await
            .expect("reacquire an independent fresh Job credential Generation");
        let access_key = |lease: &AccessLease| match lease.remote_material().credential {
            RemoteCredentialMaterial::AwsStatic { access_key_id, .. } => {
                access_key_id.as_str().to_owned()
            }
            RemoteCredentialMaterial::Anonymous => panic!("vault resolves static material"),
        };
        assert_eq!(access_key(&first), "FIRST_ACCESS");
        assert_eq!(access_key(&second), "SECOND_ACCESS");
        let material = second.remote_material();
        assert_eq!(material.connection_revision, "revision.source.1");
        assert_eq!(material.endpoint, test_custom_endpoint());
        assert_eq!(material.addressing, Addressing::PathStyle);
        assert_eq!(material.transport, TransportSecurity::HttpCleartext);
        assert_eq!(material.bucket, "warehouse");
        assert_eq!(material.prefix, "tables/orders");
        assert_eq!(material.region_binding, RegionBinding::ConnectionDefault);

        authority
            .revoke_previous("connection.source", &current_revision)
            .expect("install the exact old-Revision fence");
        {
            assert_eq!(
                authority.take_worker_revision_fences(),
                vec!["revision.source.1".to_owned()]
            );
            assert!(authority.take_worker_revision_fences().is_empty());
        }
        assert_eq!(source.authorize_binding(), Err(AccessLeaseError::Revoked));
        assert!(matches!(
            authority
                .reacquire_session(source.session_reacquire_intent())
                .await,
            Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability: ConnectionAvailability::Revoked
            })
        ));
    }

    #[tokio::test]
    async fn pending_session_credential_resolution_retains_binding_and_rejects_late_result() {
        let directory = tempfile::tempdir().expect("create isolated settings directory");
        let mut settings =
            settings_with_connection(directory.path(), CredentialSource::VaultStatic {});
        settings
            .apply(
                1,
                SettingsMutation::CreateMountedRoot {
                    mounted_root: MountedRootRecord {
                        mount_id: "mount.source".to_owned(),
                        connection_id: "connection.source".to_owned(),
                        display_name: "Warehouse".to_owned(),
                        root: MountedRootScopeV1::S3(S3MountedRootV1 {
                            bucket: "warehouse".to_owned(),
                            prefix: "tables".to_owned(),
                            region_binding: RegionBinding::ConnectionDefault,
                        }),
                    },
                },
            )
            .expect("seed one exact remote target");
        let read_started = Arc::new(tokio::sync::Semaphore::new(0));
        let allow_read = Arc::new(tokio::sync::Semaphore::new(0));
        let read_started_for_store = Arc::clone(&read_started);
        let allow_read_for_store = Arc::clone(&allow_read);
        let store = NativeCredentialStore::new(
            |_, _| async { Ok(()) },
            move |_| {
                let read_started = Arc::clone(&read_started_for_store);
                let allow_read = Arc::clone(&allow_read_for_store);
                async move {
                    read_started.add_permits(1);
                    allow_read
                        .acquire()
                        .await
                        .expect("test read gate remains open")
                        .forget();
                    Ok(NativeStaticCredential::new(
                        "LATE_ACCESS".to_owned(),
                        "LATE_SECRET".to_owned(),
                        None,
                    )
                    .expect("valid late credential")
                    .into_payload())
                }
            },
            |_| async { Ok(()) },
        );
        let mut authority = ConnectionAuthority::new_with_native_credential_store(settings, store);
        let source = authority
            .bind_session_source(AccessIntent {
                connection_id: "connection.source".to_owned(),
                connection_revision: "revision.source.1".to_owned(),
                target: RegistryDerivedTarget::MountedRoot {
                    mount_id: "mount.source".to_owned(),
                },
            })
            .expect("retain the exact Session binding");
        let gate = Arc::clone(&source.gate);
        let resolution = authority
            .begin_reacquire_session(source.session_reacquire_intent())
            .expect("reserve the binding before credential I/O");
        assert_eq!(gate.active_leases.load(Ordering::Acquire), 2);

        let pending = tokio::spawn(resolution.resolve());
        read_started
            .acquire()
            .await
            .expect("credential read starts")
            .forget();
        assert!(gate.revoke());
        drop(source);
        assert_eq!(gate.active_leases.load(Ordering::Acquire), 1);

        allow_read.add_permits(1);
        assert!(matches!(
            pending.await.expect("credential resolver task completes"),
            Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability: ConnectionAvailability::Revoked
            })
        ));
        assert_eq!(gate.active_leases.load(Ordering::Acquire), 0);
    }

    #[tokio::test]
    async fn session_reacquisition_resolves_a_fresh_generation_for_the_exact_old_revision() {
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let settings = settings_with_connection(
            app_config_directory.path(),
            CredentialSource::VaultStatic {},
        );
        let (store, items) = in_memory_native_store();
        let mut authority = ConnectionAuthority::new_with_native_credential_store(settings, store);
        put_test_credential(&items, "OLD_ACCESS", "OLD_SECRET");
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: "connection.source".to_owned(),
                display_name: "Warehouse".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: "tables".to_owned(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .expect("create one registry-derived target");
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("vault source needs no native handoff")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("mount creation returns its identity")
        };
        let original = authority
            .acquire(AccessIntent {
                connection_id: "connection.source".to_owned(),
                connection_revision: "revision.source.1".to_owned(),
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .await
            .expect("acquire the original vault Generation");
        let intent = original.session_reacquire_intent();

        put_test_credential(&items, "FRESH_ACCESS", "FRESH_SECRET");
        let fresh = authority
            .reacquire_session(intent)
            .await
            .expect("reacquire without adopting mutable registry state");

        let access_key = |lease: &AccessLease| match lease.remote_material().credential {
            RemoteCredentialMaterial::AwsStatic { access_key_id, .. } => {
                access_key_id.as_str().to_owned()
            }
            RemoteCredentialMaterial::Anonymous => panic!("vault must resolve static material"),
        };
        assert_eq!(access_key(&original), "OLD_ACCESS");
        assert_eq!(access_key(&fresh), "FRESH_ACCESS");
        assert_eq!(
            fresh.remote_material().connection_revision,
            "revision.source.1",
            "reacquisition must retain the Session's exact Connection Revision"
        );
    }

    #[tokio::test]
    async fn resolved_vault_secret_stays_out_of_every_safe_authority_surface() {
        const SECRET_SENTINEL: &str = "PRISENA_SECRET_SENTINEL_8c3d1f";

        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let settings = settings_with_connection(
            app_config_directory.path(),
            CredentialSource::VaultStatic {},
        );
        let (store, items) = in_memory_native_store();
        let payload = NativeStaticCredential::new(
            "SENTINEL_ACCESS".to_owned(),
            SECRET_SENTINEL.to_owned(),
            Some("SENTINEL_SESSION".to_owned()),
        )
        .unwrap()
        .into_payload();
        items
            .lock()
            .unwrap()
            .insert("binding.source.1".to_owned(), payload.as_bytes().to_vec());
        let mut authority = ConnectionAuthority::new_with_native_credential_store(settings, store);
        let mounted = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: "connection.source".to_owned(),
                display_name: "Warehouse".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: String::new(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .expect("create one registry-derived target");
        let ConnectionMutationOutcome::Applied(mounted) = mounted else {
            panic!("vault source needs no native handoff")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
            panic!("mount creation returns its identity")
        };

        let check = authority
            .check_current("connection.source", "revision.source.1")
            .await
            .expect("resolve one fresh vault Generation for Check");
        assert_eq!(check.availability, ConnectionAvailability::Ready);
        let lease = authority
            .acquire(AccessIntent {
                connection_id: "connection.source".to_owned(),
                connection_revision: "revision.source.1".to_owned(),
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .await
            .expect("resolve an independent vault Generation for Lease");
        let safe_surfaces = format!(
            "{:?}\n{:?}\n{}",
            authority,
            lease,
            serde_json::to_string(&authority.snapshot()).expect("serialize safe projection")
        );
        assert!(!safe_surfaces.contains(SECRET_SENTINEL));
        assert!(!safe_surfaces.contains("SENTINEL_ACCESS"));
        assert!(!safe_surfaces.contains("SENTINEL_SESSION"));
    }

    #[tokio::test]
    async fn locking_vault_blocks_new_generations_but_preserves_running_lease() {
        let directory = tempfile::tempdir().unwrap();
        let settings = settings_with_connection(directory.path(), CredentialSource::VaultStatic {});
        let locked = Arc::new(AtomicBool::new(false));
        let read_locked = Arc::clone(&locked);
        let store = NativeCredentialStore::new(
            |_, _| async { Ok(()) },
            move |_| {
                let locked = Arc::clone(&read_locked);
                async move {
                    if locked.load(Ordering::Acquire) {
                        return Err(NativeCredentialStoreError::Locked);
                    }
                    Ok(NativeStaticCredential::new(
                        "RUN_ACCESS".to_owned(),
                        "RUN_SECRET".to_owned(),
                        None,
                    )
                    .unwrap()
                    .into_payload())
                }
            },
            |_| async { Ok(()) },
        );
        let mut authority = ConnectionAuthority::new_with_native_credential_store(settings, store);
        let outcome = authority
            .apply(ConnectionChangeIntent::CreateMountedRoot {
                expected_document_revision: 1,
                connection_id: "connection.source".to_owned(),
                display_name: "Warehouse".to_owned(),
                bucket: "warehouse".to_owned(),
                prefix: String::new(),
                region_binding: RegionBinding::ConnectionDefault,
            })
            .unwrap();
        let ConnectionMutationOutcome::Applied(receipt) = outcome else {
            panic!("mount applied")
        };
        let ConnectionMutationTarget::MountedRoot { mount_id, .. } = receipt.target else {
            panic!("mount identity")
        };
        let running = authority
            .acquire(AccessIntent {
                connection_id: "connection.source".to_owned(),
                connection_revision: "revision.source.1".to_owned(),
                target: RegistryDerivedTarget::MountedRoot { mount_id },
            })
            .await
            .unwrap();
        locked.store(true, Ordering::Release);
        assert_eq!(
            authority
                .check_current("connection.source", "revision.source.1")
                .await
                .unwrap()
                .availability,
            ConnectionAvailability::Locked
        );
        assert!(matches!(
            authority
                .reacquire_session(running.session_reacquire_intent())
                .await,
            Err(ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability: ConnectionAvailability::Locked
            })
        ));
        assert!(running.authorize_request().is_ok());
        match running.remote_material().credential {
            RemoteCredentialMaterial::AwsStatic { access_key_id, .. } => {
                assert_eq!(access_key_id.as_str(), "RUN_ACCESS")
            }
            RemoteCredentialMaterial::Anonymous => panic!("running task retains its secret"),
        }
    }

    #[tokio::test]
    async fn native_preflight_rejects_malformed_and_stale_intents_before_input_or_staging() {
        let directory = tempfile::tempdir().unwrap();
        let settings = settings_with_connection(directory.path(), CredentialSource::Anonymous {});
        let (store, items) = in_memory_native_store();
        let mut authority = ConnectionAuthority::new_with_native_credential_store(settings, store);
        let malformed = ConnectionChangeIntent::CreateConnection {
            expected_document_revision: 1,
            display_name: "Invalid".to_owned(),
            presentation_order: 0,
            endpoint: ConnectionEndpoint::Custom {
                base_url: "http://127.0.0.1:8333/private-path".to_owned(),
                signing_region: "us-east-1".to_owned(),
                default_bucket_region: "us-east-1".to_owned(),
            },
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential_source: CredentialSourceIntent::VaultStatic,
        };
        let stale_connection = ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: 1,
            connection_id: "connection.source".to_owned(),
            expected_connection_revision: "revision.stale".to_owned(),
            endpoint: test_custom_endpoint(),
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential: CredentialChangeIntent::Replace(CredentialSourceIntent::VaultStatic),
        };
        let stale_document = ConnectionChangeIntent::CreateConnection {
            expected_document_revision: 0,
            display_name: "Stale".to_owned(),
            presentation_order: 0,
            endpoint: test_custom_endpoint(),
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential_source: CredentialSourceIntent::VaultStatic,
        };
        for intent in [malformed, stale_connection, stale_document] {
            assert!(
                authority
                    .prepare_native_static_change(intent.clone())
                    .is_err()
            );
            let presented = Arc::new(AtomicBool::new(false));
            let observed = Arc::clone(&presented);
            let presenter = NativeStaticCredentialPresenter::new(move || async move {
                observed.store(true, Ordering::Release);
                Ok(NativeStaticCredentialPromptOutcome::Canceled)
            });
            assert!(
                authority
                    .apply_with_native_static_handoff(intent, presenter)
                    .await
                    .is_err()
            );
            assert!(!presented.load(Ordering::Acquire));
            assert!(items.lock().unwrap().is_empty());
            assert_eq!(authority.snapshot().document_revision, 1);
        }
    }

    #[tokio::test]
    async fn prepared_native_change_revalidates_revision_before_input_and_store() {
        let directory = tempfile::tempdir().unwrap();
        let settings = settings_with_connection(directory.path(), CredentialSource::Anonymous {});
        let (store, items) = in_memory_native_store();
        let mut authority = ConnectionAuthority::new_with_native_credential_store(settings, store);
        let prepared = authority
            .prepare_native_static_change(ConnectionChangeIntent::ReplaceConnectionAccess {
                expected_document_revision: 1,
                connection_id: "connection.source".to_owned(),
                expected_connection_revision: "revision.source.1".to_owned(),
                endpoint: test_custom_endpoint(),
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential: CredentialChangeIntent::Replace(CredentialSourceIntent::VaultStatic),
            })
            .unwrap();
        authority
            .apply_preference_mutation(
                1,
                PreferenceMutation::SetAppearanceMode {
                    mode: Some(AppearanceMode::Dark),
                },
                &[],
            )
            .unwrap();
        let presented = Arc::new(AtomicBool::new(false));
        let observed = Arc::clone(&presented);
        let presenter = NativeStaticCredentialPresenter::new(move || async move {
            observed.store(true, Ordering::Release);
            Ok(NativeStaticCredentialPromptOutcome::Submitted(
                NativeStaticCredential::new("ACCESS".to_owned(), "SECRET".to_owned(), None)
                    .unwrap(),
            ))
        });
        assert!(matches!(
            authority
                .apply_prepared_native_static(prepared, presenter)
                .await,
            Err(ConnectionAuthorityError::StaleDocumentRevision {
                expected: 1,
                actual: 2
            })
        ));
        assert!(!presented.load(Ordering::Acquire));
        assert!(items.lock().unwrap().is_empty());
        let current = &authority.snapshot().connections[0];
        assert_eq!(current.credential_source, CredentialSource::Anonymous {});
        assert_eq!(current.connection_revision, "revision.source.1");
    }

    #[tokio::test]
    async fn known_precommit_failure_deletes_only_the_fresh_staged_binding() {
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let mut settings =
            settings_with_connection(app_config_directory.path(), CredentialSource::Anonymous {});
        settings.set_commit_failpoint_for_test(SettingsCommitFailpoint::AfterBackupSync);
        let (store, items) = in_memory_native_store();
        let mut authority = ConnectionAuthority::new_with_native_credential_store(settings, store);

        let error = authority
            .apply_with_native_static_handoff(
                ConnectionChangeIntent::ReplaceConnectionAccess {
                    expected_document_revision: 1,
                    connection_id: "connection.source".to_owned(),
                    expected_connection_revision: "revision.source.1".to_owned(),
                    endpoint: ConnectionEndpoint::Custom {
                        base_url: "http://127.0.0.1:8333".to_owned(),
                        signing_region: "us-east-1".to_owned(),
                        default_bucket_region: "us-east-1".to_owned(),
                    },
                    addressing: Addressing::PathStyle,
                    transport: TransportSecurity::HttpCleartext,
                    credential: CredentialChangeIntent::Replace(
                        CredentialSourceIntent::VaultStatic,
                    ),
                },
                test_presenter(),
            )
            .await
            .expect_err("injected failure must stop before the primary commit point");

        assert!(matches!(
            error,
            ConnectionAuthorityError::Settings(SettingsApplyError::Io(_))
        ));
        assert!(items.lock().expect("test store lock").is_empty());
        let current = &authority.snapshot().connections[0];
        assert_eq!(current.credential_source, CredentialSource::Anonymous {});
        assert_eq!(current.connection_revision, "revision.source.1");
    }

    #[tokio::test]
    async fn indeterminate_commit_keeps_staged_binding_for_disk_reconciliation() {
        let app_config_directory =
            tempfile::tempdir().expect("create isolated app config directory");
        let mut settings =
            settings_with_connection(app_config_directory.path(), CredentialSource::Anonymous {});
        settings.set_commit_failpoint_for_test(SettingsCommitFailpoint::AfterPrimaryReplace);
        let (store, items) = in_memory_native_store();
        let mut authority = ConnectionAuthority::new_with_native_credential_store(settings, store);

        let error = authority
            .apply_with_native_static_handoff(
                ConnectionChangeIntent::ReplaceConnectionAccess {
                    expected_document_revision: 1,
                    connection_id: "connection.source".to_owned(),
                    expected_connection_revision: "revision.source.1".to_owned(),
                    endpoint: ConnectionEndpoint::Custom {
                        base_url: "http://127.0.0.1:8333".to_owned(),
                        signing_region: "us-east-1".to_owned(),
                        default_bucket_region: "us-east-1".to_owned(),
                    },
                    addressing: Addressing::PathStyle,
                    transport: TransportSecurity::HttpCleartext,
                    credential: CredentialChangeIntent::Replace(
                        CredentialSourceIntent::VaultStatic,
                    ),
                },
                test_presenter(),
            )
            .await
            .expect_err("post-primary failpoint must be indeterminate");

        assert!(matches!(
            error,
            ConnectionAuthorityError::Settings(SettingsApplyError::CommitIndeterminate(_))
        ));
        assert_eq!(items.lock().expect("test store lock").len(), 1);
        drop(authority);

        let reopened = match NativeSettings::open(app_config_directory.path())
            .expect("reopen exact on-disk state")
        {
            SettingsStartup::Ready(settings) => settings,
            _ => panic!("both mirrors were replaced before the injected final failure"),
        };
        let committed = &reopened.snapshot().connections()[0];
        assert_eq!(
            committed.credential_binding.source,
            CredentialSource::VaultStatic {}
        );
        assert!(
            items
                .lock()
                .expect("test store lock")
                .contains_key(&committed.credential_binding.binding_id),
            "the binding potentially referenced by disk must not be compensated"
        );
    }

    fn first_run_authority(app_config_directory: &std::path::Path) -> ConnectionAuthority {
        let settings = match NativeSettings::open(app_config_directory)
            .expect("open isolated application settings")
        {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("isolated settings must begin at first run"),
        };
        ConnectionAuthority::new(settings)
    }

    #[test]
    fn high_refresh_rate_obeys_revision_checks_and_appearance_and_full_resets() {
        let directory = tempfile::tempdir().unwrap();
        let mut authority = first_run_authority(directory.path());
        let view = authority
            .apply_preference_mutation(
                0,
                PreferenceMutation::SetHighRefreshRate { value: Some(true) },
                &[],
            )
            .unwrap();
        assert_eq!(view.document_revision, 1);
        assert!(view.appearance.high_refresh_rate.value);
        assert!(view.appearance.high_refresh_rate.modified);
        assert!(!view.appearance.high_refresh_rate.default);
        let unchanged = authority
            .apply_preference_mutation(
                1,
                PreferenceMutation::SetHighRefreshRate { value: Some(true) },
                &[],
            )
            .unwrap();
        assert_eq!(unchanged.document_revision, 1);
        let error = authority
            .apply_preference_mutation(
                0,
                PreferenceMutation::SetHighRefreshRate { value: Some(false) },
                &[],
            )
            .unwrap_err();
        assert!(matches!(
            error,
            ConnectionAuthorityError::StaleDocumentRevision {
                expected: 0,
                actual: 1
            }
        ));
        assert!(
            authority
                .application_settings_view(&[])
                .appearance
                .high_refresh_rate
                .value
        );
        let disabled = authority
            .apply_preference_mutation(
                1,
                PreferenceMutation::SetHighRefreshRate { value: Some(false) },
                &[],
            )
            .unwrap();
        assert!(!disabled.appearance.high_refresh_rate.value);
        assert!(!disabled.appearance.high_refresh_rate.modified);

        let mut revision = disabled.document_revision;
        for mutation in [
            PreferenceMutation::SetHighRefreshRate { value: Some(true) },
            PreferenceMutation::SetCodeTheme {
                theme: Some(CodeTheme::Gruvbox),
            },
            PreferenceMutation::SetQueryEngineSetting {
                setting: QueryEngineSetting::BatchSize(Some(4_096)),
            },
        ] {
            revision = authority
                .apply_preference_mutation(revision, mutation, &[])
                .unwrap()
                .document_revision;
        }
        let reset = authority
            .apply_preference_mutation(
                revision,
                PreferenceMutation::ResetSettingsDomain {
                    domain: SettingsDomain::Appearance,
                },
                &[],
            )
            .unwrap();
        assert!(!reset.appearance.high_refresh_rate.value);
        assert!(!reset.appearance.high_refresh_rate.modified);
        assert_eq!(reset.appearance.code_theme.value, CodeTheme::Workbench);
        assert_eq!(reset.query_engine.batch_size.value, 4_096);
        let enabled = authority
            .apply_preference_mutation(
                reset.document_revision,
                PreferenceMutation::SetHighRefreshRate { value: Some(true) },
                &[],
            )
            .unwrap();
        authority.reset_settings(enabled.document_revision).unwrap();
        let reset = authority.application_settings_view(&[]);
        assert!(!reset.appearance.high_refresh_rate.value);
        assert!(!reset.appearance.high_refresh_rate.modified);
        assert_eq!(reset.query_engine.batch_size.value, 8_192);
    }

    #[test]
    fn high_refresh_rate_round_trips_in_portable_v7_without_runtime_state() {
        let source_directory = tempfile::tempdir().unwrap();
        let mut source = first_run_authority(source_directory.path());
        source
            .apply_preference_mutation(
                0,
                PreferenceMutation::SetHighRefreshRate { value: Some(true) },
                &[],
            )
            .unwrap();
        let portable = source.export_portable_settings().unwrap();
        let serialized: serde_json::Value = serde_json::from_slice(&portable).unwrap();
        assert_eq!(serialized["schemaVersion"], 7);
        assert_eq!(
            serialized["appearance"],
            serde_json::json!({"highRefreshRate": true})
        );

        let target_directory = tempfile::tempdir().unwrap();
        let mut target = first_run_authority(target_directory.path());
        target.import_portable_settings(0, &portable).unwrap();
        let view = target.application_settings_view(&[]);
        assert!(view.appearance.high_refresh_rate.value);
        assert!(view.appearance.high_refresh_rate.modified);
        assert_eq!(
            view.appearance.high_refresh_rate_application,
            crate::application_preferences::HighRefreshRateApplication::Pending
        );
        assert_eq!(target.export_portable_settings().unwrap(), portable);

        for appearance in [
            serde_json::json!({"highRefreshRate": "true"}),
            serde_json::json!({"highRefreshRate": 1}),
            serde_json::json!({"highRefreshRateApplication": "applied"}),
        ] {
            let mut invalid = serialized.clone();
            invalid["appearance"] = appearance;
            assert!(
                target
                    .import_portable_settings(1, &serde_json::to_vec(&invalid).unwrap())
                    .is_err()
            );
            assert_eq!(target.application_settings_view(&[]), view);
        }

        let old = serde_json::json!({
            "format": "prisena.portable-connection-settings", "schemaVersion": 4,
            "connections": [], "appearance": {"mode": "dark"}
        });
        target
            .import_portable_settings(1, &serde_json::to_vec(&old).unwrap())
            .unwrap();
        let restored = target.application_settings_view(&[]);
        assert!(!restored.appearance.high_refresh_rate.value);
        assert!(!restored.appearance.high_refresh_rate.modified);
        assert_eq!(restored.appearance.mode.value, AppearanceMode::Dark);
        for value in [serde_json::json!(false), serde_json::Value::Null] {
            target
                .import_portable_settings(target.snapshot().document_revision, &portable)
                .unwrap();
            let mut reset = serialized.clone();
            reset["appearance"] = serde_json::json!({"highRefreshRate": value});
            target
                .import_portable_settings(
                    target.snapshot().document_revision,
                    &serde_json::to_vec(&reset).unwrap(),
                )
                .unwrap();
            assert!(
                !target
                    .application_settings_view(&[])
                    .appearance
                    .high_refresh_rate
                    .modified
            );
            let exported: serde_json::Value =
                serde_json::from_slice(&target.export_portable_settings().unwrap()).unwrap();
            assert!(exported.get("appearance").is_none());
        }
    }

    #[test]
    fn the_settings_view_reports_defaults_until_a_field_is_committed() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let mut authority = first_run_authority(directory.path());

        let view = authority.application_settings_view(&[]);
        assert_eq!(view.document_revision, 0);
        assert!(!view.query_engine.batch_size.modified);
        assert_eq!(view.query_engine.batch_size.value, 8_192);
        assert_eq!(view.query_engine.batch_size.default, 8_192);
        assert_eq!(view.appearance.mode.value, AppearanceMode::System);
        assert_eq!(view.open_budget.process_sessions.value, 32);

        let view = authority
            .apply_preference_mutation(
                0,
                PreferenceMutation::SetQueryEngineSetting {
                    setting: QueryEngineSetting::BatchSize(Some(1_024)),
                },
                &[],
            )
            .expect("commit one batch size");
        assert_eq!(view.document_revision, 1);
        assert!(view.query_engine.batch_size.modified);
        assert_eq!(view.query_engine.batch_size.value, 1_024);
        assert_eq!(
            view.query_engine.batch_size.default, 8_192,
            "the projected default must stay the registered default"
        );
    }

    #[test]
    fn a_preference_mutation_never_disturbs_connection_records() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let settings = settings_with_connection(directory.path(), CredentialSource::Anonymous {});
        let mut authority = ConnectionAuthority::new(settings);
        let before = authority.snapshot();

        let view = authority
            .apply_preference_mutation(
                before.document_revision,
                PreferenceMutation::SetAppearanceMode {
                    mode: Some(AppearanceMode::Dark),
                },
                &[],
            )
            .expect("commit one appearance change");

        let after = authority.snapshot();
        assert_eq!(after.document_revision, view.document_revision);
        assert_eq!(after.connections, before.connections);
        assert_eq!(after.mounted_roots, before.mounted_roots);
        assert_eq!(view.appearance.mode.value, AppearanceMode::Dark);
    }

    #[test]
    fn a_stale_preference_writer_is_refused_with_the_current_revision() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let mut authority = first_run_authority(directory.path());
        authority
            .apply_preference_mutation(
                0,
                PreferenceMutation::SetAppearanceMode {
                    mode: Some(AppearanceMode::Light),
                },
                &[],
            )
            .expect("commit the first change");

        let error = authority
            .apply_preference_mutation(
                0,
                PreferenceMutation::SetAppearanceMode {
                    mode: Some(AppearanceMode::Dark),
                },
                &[],
            )
            .expect_err("a stale writer must be refused");
        assert!(matches!(
            error,
            ConnectionAuthorityError::StaleDocumentRevision {
                expected: 0,
                actual: 1
            }
        ));
        assert_eq!(
            authority
                .application_settings_view(&[])
                .appearance
                .mode
                .value,
            AppearanceMode::Light
        );
    }

    #[test]
    fn an_out_of_range_preference_is_refused_without_advancing_the_revision() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let mut authority = first_run_authority(directory.path());

        let error = authority
            .apply_preference_mutation(
                0,
                PreferenceMutation::SetQueryEngineSetting {
                    setting: QueryEngineSetting::MemoryLimitMib(Some(1)),
                },
                &[],
            )
            .expect_err("an under-floor memory limit must be refused");
        assert!(matches!(
            error,
            ConnectionAuthorityError::Settings(SettingsApplyError::InvalidPreference(_))
        ));

        let view = authority.application_settings_view(&[]);
        assert_eq!(view.document_revision, 0);
        assert!(!view.query_engine.memory_limit_mib.modified);
        assert_eq!(view.query_engine.memory_limit_mib.value, None);
    }

    #[test]
    fn an_evidence_window_reaches_the_settings_document() {
        // Every other `PreferenceMutation` variant was exercised here and this
        // one was not, which is how the Evidence window shipped with the
        // request enum, the settings mutation and the store all in place and no
        // arm between them: the Tauri command converted into a variant that did
        // not exist. A missing arm is a compile error only once something calls
        // it, so the call belongs in a test rather than only in the app.
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let mut authority = first_run_authority(directory.path());

        let view = authority
            .apply_preference_mutation(
                0,
                PreferenceMutation::SetEvidenceSetting {
                    setting: EvidenceSetting::WindowRows(Some(120)),
                },
                &[],
            )
            .expect("commit an Evidence window");

        assert!(view.evidence.window_rows.modified);
        assert_eq!(view.evidence.window_rows.value, 120);

        // A value equal to the registered default unsets the field rather than
        // storing it, the same law every other domain keeps.
        let view = authority
            .apply_preference_mutation(
                view.document_revision,
                PreferenceMutation::SetEvidenceSetting {
                    setting: EvidenceSetting::WindowRows(Some(
                        crate::application_preferences::DEFAULT_EVIDENCE_WINDOW_ROWS,
                    )),
                },
                &[],
            )
            .expect("commit the registered default");

        assert!(!view.evidence.window_rows.modified);
        assert_eq!(
            view.evidence.window_rows.value,
            crate::application_preferences::DEFAULT_EVIDENCE_WINDOW_ROWS,
        );
    }

    #[test]
    fn resetting_a_domain_restores_every_registered_default() {
        let directory = tempfile::tempdir().expect("create isolated app config directory");
        let mut authority = first_run_authority(directory.path());
        let view = authority
            .apply_preference_mutation(
                0,
                PreferenceMutation::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::OpenDeadlineSeconds(Some(45)),
                },
                &[],
            )
            .expect("commit a deadline");
        let view = authority
            .apply_preference_mutation(
                view.document_revision,
                PreferenceMutation::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::ProcessSessions(Some(4)),
                },
                &[],
            )
            .expect("commit a session ceiling");

        let view = authority
            .apply_preference_mutation(
                view.document_revision,
                PreferenceMutation::ResetSettingsDomain {
                    domain: SettingsDomain::OpenBudget,
                },
                &[],
            )
            .expect("reset the domain");

        assert!(!view.open_budget.open_deadline_seconds.modified);
        assert!(!view.open_budget.process_sessions.modified);
        assert_eq!(view.open_budget.open_deadline_seconds.value, 60);
        assert_eq!(view.open_budget.process_sessions.value, 32);
    }
}
