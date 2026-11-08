//! Native HDFS Host access foundation. No renderer command or file authority.
//! Check and discovery share one private vault/NN-only acquisition path. HD-5
//! supplies the browsing actor; application entry and bounded DNS stay separate.
mod browser;
mod budget;
mod classification;
#[cfg(test)]
mod codegen_tests;
mod discovery;
mod dispatch;
pub mod file_activation;
mod kdc;
mod mount;
mod namenode;
mod observation;
mod reader_preparation;
pub(crate) use reader_preparation::{
    PreparedReaderCapsule, ReaderPreparationFence, ReservedReaderPreparation,
};
mod pins;
pub mod reader_registry;
pub(crate) mod reader_runner;
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
pub use reader_runner::{
    NativeReaderTestReleasePayer, NativeReaderTestResponsePayer, NativeWithheldAckCleanup,
    ReaderTestEvidenceData, ReaderTestReached,
};
pub mod supervisor;
#[cfg(test)]
pub(crate) mod tests;
mod vault;
use crate::hdfs_account as ledger;
pub(crate) use browser::HdfsCurrentRoot;
pub use browser::{HdfsDiscoveryBegin, HdfsDiscoveryBudget, HdfsDiscoveryRequest};
pub(crate) use budget::HdfsAcquisitionAdmission;
pub use budget::{HdfsAcquisitionKind, HdfsKdcBudgetSnapshot, HdfsKdcBudgetWatch, HdfsKdcRefusal};
pub use classification::{HdfsFailureClass, HdfsKdcFailure};
pub(crate) use kdc::MIN_DISCOVERY_STREAM;
pub(super) use mount::HdfsMountNamespace;
pub use mount::{HdfsMountScope, HdfsMountedRootCapture};
#[cfg(test)]
pub(crate) use observation::tests::retained_source_metadata_fixture;
pub use observation::{
    HdfsContentWitness, HdfsFileObservation, HdfsFileObservationOperation, HdfsObservationTarget,
    SharedHdfsFileObservation,
};
pub use reader_runner::{
    HdfsReaderRunners, NativeReaderJobCapture, ReaderRunnerFailure, ReaderRunnerRequest,
};
pub use reader_runner::{NativeRetainedBlockingContext, NativeRetainedBlockingWork};
use vault::RetirementWatch;
pub use vault::{HdfsVaultReadHold, HdfsVaultReadResult};

use super::*;
use crate::hdfs_credential::borrowed_hdfs_keytab;
use crate::hdfs_settings::HdfsConnectionSettingsV1;
use krb5::checked::CheckedTime;
use prisena_hdfs_auth::{AcquisitionIo, AcquisitionLimits, AuthFailure};
use prisena_hdfs_nn::{Control, Failure as NnFailure};
use std::net::SocketAddr;
use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Fixed native failures. No peer errors, secret bytes or import paths.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HdfsAccessFailure {
    Authority,
    UnsupportedPath,
    Protocol,
    DiscoveryLimit(HdfsDiscoveryLimit),
    Credential(ConnectionAvailability),
    DnsNotImplemented,
    Canceled,
    Revoked,
    Deadline,
    Clock,
    Entropy,
    Funding,
    KdcBudget(HdfsKdcRefusal),
    Kdc(HdfsKdcFailure),
    TaskFailed,
    Authentication(AuthFailure),
    NameNode(NnFailure),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HdfsDiscoveryLimit {
    Requests,
    Bytes,
}
impl fmt::Display for HdfsAccessFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Authority => "HDFS Connection authority changed",
            Self::UnsupportedPath => "HDFS discovery path or configuration unsupported",
            Self::Protocol => "HDFS discovery command state",
            Self::DiscoveryLimit(HdfsDiscoveryLimit::Requests) => {
                "HDFS discovery request allowance"
            }
            Self::DiscoveryLimit(HdfsDiscoveryLimit::Bytes) => "HDFS discovery byte allowance",
            Self::Credential(_) => "HDFS saved credential unavailable",
            Self::DnsNotImplemented => "HDFS bounded Host DNS resolution is not implemented",
            Self::Canceled => "HDFS Host operation canceled",
            Self::Revoked => "HDFS Connection Revision revoked",
            Self::Deadline => "HDFS Host operation deadline",
            Self::Clock => "HDFS Host operation clock",
            Self::Entropy => "HDFS Host operation identity entropy",
            Self::Funding => "HDFS Host operation funding",
            Self::KdcBudget(_) => "HDFS Host acquisition paused or rate limited",
            Self::Kdc(_) => "HDFS KDC acquisition refused",
            Self::TaskFailed => "HDFS Host operation task failed",
            Self::Authentication(_) => "HDFS Host authentication failed",
            Self::NameNode(_) => "HDFS NameNode operation failed",
        })
    }
}
impl std::error::Error for HdfsAccessFailure {}
type Result<T> = std::result::Result<T, HdfsAccessFailure>;

/// Immutable non-secret correlation. This does not grant any source authority.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HdfsOperationIdentity {
    pub connection_id: String,
    pub connection_revision: String,
    pub credential_binding_id: String,
    pub generation: [u8; 16],
}

/// Private strong aliases only; release Arc backing before the value carrying
/// its original control payment. No Weak/raw Arc escapes.
pub(crate) struct ControlArc<T>(Option<Arc<T>>);
impl<T> ControlArc<T> {
    pub(crate) fn new(value: T) -> Self {
        Self(Some(Arc::new(value)))
    }
    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(
            self.0.as_ref().expect("live control"),
            other.0.as_ref().expect("live control"),
        )
    }
}
impl<T> Clone for ControlArc<T> {
    fn clone(&self) -> Self {
        Self(Some(Arc::clone(self.0.as_ref().expect("live control"))))
    }
}
impl<T> std::ops::Deref for ControlArc<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.0.as_deref().expect("live control")
    }
}
impl<T> Drop for ControlArc<T> {
    fn drop(&mut self) {
        if let Some(arc) = self.0.take() {
            drop(Arc::into_inner(arc));
        }
    }
}

/// Exact repr(C) ArcInner<T> requested layout under the pinned Rust Arc
/// strong/weak atomic header. The last private ControlArc frees this backing
/// before dropping T and any original payment it contains.
fn control_arc_layout<T>() -> Result<usize> {
    let (layout, _) = std::alloc::Layout::new::<[AtomicUsize; 2]>()
        .extend(std::alloc::Layout::new::<T>())
        .map_err(|_| HdfsAccessFailure::Funding)?;
    Ok(layout.pad_to_align().size())
}

struct AuthorityControl {
    gate: Arc<RevocationGate>,
    mount_scope: OnceLock<HdfsMountScope>,
    canceled: AtomicBool,
    stopping: AtomicBool,
    changed: Notify,
    deadline: Instant,
    nn_deadline: Mutex<Instant>,
    last_wall: AtomicU64,
    now: CredentialNow,
    account: ledger::OperationAccount,
    _payment: ledger::Permit,
}
impl AuthorityControl {
    fn check(&self) -> Result<CheckedTime> {
        if self.canceled.load(Ordering::Acquire) || self.stopping.load(Ordering::Acquire) {
            return Err(HdfsAccessFailure::Canceled);
        }
        if self.gate.revoked.load(Ordering::Acquire) {
            return Err(HdfsAccessFailure::Revoked);
        }
        if self
            .mount_scope
            .get()
            .is_some_and(|scope| !scope.is_current())
        {
            return Err(HdfsAccessFailure::Authority);
        }
        if Instant::now() >= self.deadline {
            return Err(HdfsAccessFailure::Deadline);
        }
        if Instant::now()
            >= *self
                .nn_deadline
                .lock()
                .map_err(|_| HdfsAccessFailure::Funding)?
        {
            return Err(HdfsAccessFailure::NameNode(NnFailure::Deadline));
        }
        self.account
            .checkpoint()
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let elapsed = (self.now)()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| HdfsAccessFailure::Clock)?;
        let tick = u64::try_from(elapsed.as_micros()).map_err(|_| HdfsAccessFailure::Clock)?;
        self.last_wall
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                (tick >= old).then_some(tick)
            })
            .map_err(|_| HdfsAccessFailure::Clock)?;
        let seconds = i64::try_from(elapsed.as_secs()).map_err(|_| HdfsAccessFailure::Clock)?;
        CheckedTime::new(seconds, elapsed.subsec_micros()).map_err(|_| HdfsAccessFailure::Clock)
    }
    /// After actual drain, closed admission is expected. Publication still
    /// rejects external cancellation, revocation, expiry, clock reversal or any
    /// accounting fault; this is no replacement for registry/Window fencing.
    fn publication_current(&self) -> Result<CheckedTime> {
        if self
            .mount_scope
            .get()
            .is_some_and(|scope| !scope.is_current())
        {
            return Err(HdfsAccessFailure::Authority);
        }
        if self.canceled.load(Ordering::Acquire) {
            return Err(HdfsAccessFailure::Canceled);
        }
        if self.gate.revoked.load(Ordering::Acquire) {
            return Err(HdfsAccessFailure::Revoked);
        }
        if Instant::now() >= self.deadline {
            return Err(HdfsAccessFailure::Deadline);
        }
        if self.account.snapshot().accounting_fault
            || ledger::HdfsAggregate::global().snapshot().accounting_fault
        {
            return Err(HdfsAccessFailure::Funding);
        }
        let elapsed = (self.now)()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| HdfsAccessFailure::Clock)?;
        let tick = u64::try_from(elapsed.as_micros()).map_err(|_| HdfsAccessFailure::Clock)?;
        self.last_wall
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                (tick >= old).then_some(tick)
            })
            .map_err(|_| HdfsAccessFailure::Clock)?;
        let seconds = i64::try_from(elapsed.as_secs()).map_err(|_| HdfsAccessFailure::Clock)?;
        CheckedTime::new(seconds, elapsed.subsec_micros()).map_err(|_| HdfsAccessFailure::Clock)
    }
    fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
        self.changed.notify_waiters();
    }
    async fn changed(&self) {
        loop {
            let canceled = self.changed.notified();
            let revoked = self.gate.changed.notified();
            let scope = async {
                if let Some(scope) = self.mount_scope.get() {
                    scope.changed().await
                } else {
                    std::future::pending::<()>().await
                }
            };
            tokio::pin!(canceled, revoked);
            canceled.as_mut().enable();
            revoked.as_mut().enable();
            if self.check().is_err() {
                return;
            }
            tokio::select! {
                biased;
                _ = &mut canceled => {},
                _ = &mut revoked => {},
                _ = scope => {},
                _ = tokio::time::sleep_until(self.nn_attempt_deadline().into()) => return,
            }
        }
    }
}
impl AuthorityControl {
    fn nn_attempt_deadline(&self) -> Instant {
        *self.nn_deadline.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn set_nn_deadline(&self, deadline: Instant) -> Result<()> {
        self.check()?;
        *self
            .nn_deadline
            .lock()
            .map_err(|_| HdfsAccessFailure::Funding)? = deadline.min(self.deadline);
        self.changed.notify_waiters();
        Ok(())
    }
}
impl Control for AuthorityControl {
    fn checkpoint(&self) -> prisena_hdfs_nn::Result<CheckedTime> {
        self.check().map_err(|error| match error {
            HdfsAccessFailure::Canceled => NnFailure::Canceled,
            HdfsAccessFailure::Revoked => NnFailure::Revoked,
            HdfsAccessFailure::Authority => NnFailure::InvalidScope,
            HdfsAccessFailure::Deadline => NnFailure::Deadline,
            HdfsAccessFailure::Funding => NnFailure::Funding,
            HdfsAccessFailure::NameNode(error) => error,
            _ => NnFailure::Clock,
        })
    }
    async fn changed(&self) {
        AuthorityControl::changed(self).await
    }
}

/// Cancellation wakes owned KDC/NN IO. It grants no configuration or credential.
#[derive(Clone)]
pub struct HdfsCancelHandle(ControlArc<AuthorityControl>);
impl HdfsCancelHandle {
    pub fn cancel(&self) {
        self.0.canceled.store(true, Ordering::Release);
        self.0.changed.notify_waiters();
    }
}

/// One original Host Revision/Binding reservation, frozen before native vault IO.
/// Check keeps its existing public name; crate-private discovery uses the same
/// owned acquisition/drain path. No Clone/Debug/Serialize or WebView getters.
#[must_use = "retain the native owner and drain pending vault work after cancellation"]
pub struct HdfsCheckOperation {
    identity: HdfsOperationIdentity,
    config: HdfsConnectionSettingsV1,
    kind: HdfsAcquisitionKind,
    numeric_nn: SocketAddr,
    control: ControlArc<AuthorityControl>,
    store: NativeCredentialStore,
    account: ledger::OperationAccount,
    started: bool,
    pending_vault: Option<PendingVault>,
    vault_retired: Option<RetirementWatch>,
    vault_future_completed: bool,
    vault_future_panicked: bool,
    _configuration_payment: ledger::Permit,
    queue_payment: Option<ledger::Permit>,
    acquisition_admission: Option<HdfsAcquisitionAdmission>,
    close_account_on_drain: bool,
    #[cfg(test)]
    backend: Option<Arc<tests::Backend>>,
    #[cfg(test)]
    discovery_backend: Option<Arc<discovery::TestBackend>>,
}
struct PendingVault {
    read: NativeCredentialFuture<
        std::result::Result<HdfsVaultReadResult, NativeCredentialStoreError>,
    >,
}
impl Drop for HdfsCheckOperation {
    fn drop(&mut self) {
        self.control
            .gate
            .active_leases
            .fetch_sub(1, Ordering::AcqRel);
    }
}
impl ConnectionAuthority {
    /// Native constructor preserves the exact unsupported DNS cause for HD-6,
    /// without adding or overloading a frozen WebView qualification variant.
    pub(crate) fn validate_hdfs_discovery_configuration(
        &self,
        id: &str,
        revision: &str,
        binding: &str,
    ) -> Result<()> {
        let connection = self
            .require_connection(id)
            .map_err(|_| HdfsAccessFailure::Authority)?;
        ensure_connection_revision(connection, revision)
            .map_err(|_| HdfsAccessFailure::Authority)?;
        if connection.credential_binding.binding_id != binding {
            return Err(HdfsAccessFailure::Authority);
        }
        let ConnectionAccessV1::Hdfs(config) = &connection.access else {
            return Err(HdfsAccessFailure::UnsupportedPath);
        };
        if config.config().namenode().endpoint().ip_addr().is_none()
            || config
                .config()
                .kdc_endpoints()
                .iter()
                .any(|endpoint| endpoint.ip_addr().is_none())
        {
            return Err(HdfsAccessFailure::DnsNotImplemented);
        }
        Ok(())
    }
    fn require_current_hdfs_check(&self, identity: &HdfsOperationIdentity) -> Result<()> {
        let connection = self
            .require_connection(&identity.connection_id)
            .map_err(|_| HdfsAccessFailure::Authority)?;
        ensure_connection_revision(connection, &identity.connection_revision)
            .map_err(|_| HdfsAccessFailure::Authority)?;
        if !matches!(connection.access, ConnectionAccessV1::Hdfs(_))
            || !matches!(
                connection.credential_binding.source,
                CredentialSource::VaultStatic {}
            )
            || connection.credential_binding.binding_id != identity.credential_binding_id
            || identity.generation == [0; 16]
        {
            return Err(HdfsAccessFailure::Authority);
        }
        Ok(())
    }
    /// Reserve an explicit current HDFS Check while holding registry authority;
    /// resolve outside the registry mutex. Startup/selection never calls this.
    pub fn begin_hdfs_check(
        &mut self,
        connection_id: &str,
        connection_revision: &str,
    ) -> Result<HdfsCheckOperation> {
        if let Some(refusal) = self
            .hdfs_kdc_budget(
                connection_id,
                connection_revision,
                HdfsAcquisitionKind::ConnectionCheck,
            )?
            .refusal
        {
            return Err(HdfsAccessFailure::KdcBudget(refusal));
        }
        let started = Instant::now();
        let deadline = started + Duration::from_secs(15);
        let account = ledger::HdfsAggregate::global()
            .begin_host_operation(deadline)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        self.reserve_hdfs_operation(
            connection_id,
            connection_revision,
            HdfsAcquisitionKind::ConnectionCheck,
            account,
        )
    }
    fn reserve_hdfs_operation(
        &mut self,
        connection_id: &str,
        connection_revision: &str,
        kind: HdfsAcquisitionKind,
        account: ledger::OperationAccount,
    ) -> Result<HdfsCheckOperation> {
        let deadline = account.deadline();
        self.reserve_hdfs_operation_until(
            connection_id,
            connection_revision,
            kind,
            account,
            deadline,
        )
    }
    fn reserve_hdfs_operation_until(
        &mut self,
        connection_id: &str,
        connection_revision: &str,
        kind: HdfsAcquisitionKind,
        account: ledger::OperationAccount,
        deadline: Instant,
    ) -> Result<HdfsCheckOperation> {
        if deadline > account.deadline() || deadline <= Instant::now() {
            return Err(HdfsAccessFailure::Deadline);
        }
        let queue_payment = account
            .reserve_queue(1024)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let control_payment = account
            .reserve_kerberos_owned(4096)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let configuration_payment = account
            .reserve_kerberos_owned(256 * 1024)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let connection = self
            .require_connection(connection_id)
            .map_err(|_| HdfsAccessFailure::Authority)?;
        ensure_connection_revision(connection, connection_revision)
            .map_err(|_| HdfsAccessFailure::Authority)?;
        let ConnectionAccessV1::Hdfs(config) = &connection.access else {
            return Err(HdfsAccessFailure::Authority);
        };
        if !matches!(
            connection.credential_binding.source,
            CredentialSource::VaultStatic {}
        ) {
            return Err(HdfsAccessFailure::Authority);
        }
        // HD-9 may later freeze resolved host names. Until then every configured
        // KDC and the NN must be numeric; never skip a nonnumeric endpoint.
        if config
            .config()
            .kdc_endpoints()
            .iter()
            .any(|endpoint| endpoint.ip_addr().is_none())
        {
            return Err(HdfsAccessFailure::DnsNotImplemented);
        }
        let endpoint = config.config().namenode().endpoint();
        let numeric_nn = SocketAddr::new(
            endpoint
                .ip_addr()
                .ok_or(HdfsAccessFailure::DnsNotImplemented)?,
            endpoint.port(),
        );
        let mut generation = [0; 16];
        getrandom::fill(&mut generation).map_err(|_| HdfsAccessFailure::Entropy)?;
        if generation == [0; 16] {
            return Err(HdfsAccessFailure::Entropy);
        }
        let identity = HdfsOperationIdentity {
            connection_id: connection.connection_id.clone(),
            connection_revision: connection.connection_revision.clone(),
            credential_binding_id: connection.credential_binding.binding_id.clone(),
            generation,
        };
        let config = config.clone();
        let store = self
            .native_credential_store
            .clone()
            .ok_or(HdfsAccessFailure::Credential(
                ConnectionAvailability::Unavailable,
            ))?;
        let gate = self.revision_gate_for(
            &identity.connection_id,
            &identity.connection_revision,
            &identity.credential_binding_id,
        );
        if gate.revoked.load(Ordering::Acquire) {
            return Err(HdfsAccessFailure::Revoked);
        }
        gate.active_leases.fetch_add(1, Ordering::AcqRel);
        Ok(HdfsCheckOperation {
            identity,
            config,
            kind,
            numeric_nn,
            control: ControlArc::new(AuthorityControl {
                gate,
                mount_scope: OnceLock::new(),
                canceled: AtomicBool::new(false),
                stopping: AtomicBool::new(false),
                changed: Notify::new(),
                deadline,
                nn_deadline: Mutex::new(deadline),
                last_wall: AtomicU64::new(0),
                now: Arc::clone(&self.credential_now),
                account: account.clone(),
                _payment: control_payment,
            }),
            store,
            account,
            started: false,
            pending_vault: None,
            vault_retired: None,
            vault_future_completed: false,
            vault_future_panicked: false,
            _configuration_payment: configuration_payment,
            queue_payment: Some(queue_payment),
            acquisition_admission: None,
            close_account_on_drain: true,
            #[cfg(test)]
            backend: None,
            #[cfg(test)]
            discovery_backend: None,
        })
    }
}
/// Native-only Check result. Mutual NN protection only: no listing, DN or file proof.
pub struct HdfsCheckResult {
    pub identity: HdfsOperationIdentity,
    pub proof: prisena_hdfs_nn::CheckProof,
    pub close: prisena_hdfs_nn::CloseReport,
    /// Configured one-based KDC ordinal, never an endpoint or identity dump.
    pub answered_kdc_endpoint_ordinal: Option<usize>,
    expires_at: i64,
    observed_at_seconds: i64,
    _payment: ledger::Permit,
}
/// Local owned-read retirement facts, not process reap, secret erasure or a
/// claim that all account aliases have been released.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HdfsDrainReport {
    pub vault_read_requested: bool,
    pub vault_future_completed: bool,
    pub vault_owner_retired: bool,
}
impl HdfsCheckOperation {
    pub fn cancel_handle(&self) -> HdfsCancelHandle {
        HdfsCancelHandle(self.control.clone())
    }
    /// Kept by caller to inspect monotonic counts even when this future errors or
    /// is dropped. Account-zero is not a kernel/erasure/process-reap statement.
    pub fn account(&self) -> ledger::OperationAccount {
        self.account.clone()
    }
    fn publication_control(&self) -> ControlArc<AuthorityControl> {
        self.control.clone()
    }
    /// Cancellation of this borrowed future leaves a pending vault read inside
    /// this owner. The native supervisor must retain the owner and call drain;
    /// dropping the owner itself cannot prove a blocking vault worker joined.
    async fn run(&mut self) -> Result<HdfsCheckResult> {
        #[cfg(test)]
        if let Some(backend) = self.backend.take() {
            return self.run_with(&backend.io, &backend.nn).await;
        }
        let control = self.control.clone();
        let account = self.account.clone();
        let _io_payment = account
            .reserve_kerberos_owned(std::mem::size_of::<kdc::KdcIo<'_>>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let io = kdc::KdcIo::new(self.config.config(), &control, &account)?;
        let mut result = self.run_with(&io, &namenode::NativeNameNode).await?;
        result.answered_kdc_endpoint_ordinal = io.answered_endpoint_ordinal();
        Ok(result)
    }
    async fn run_with<I: dispatch::TrackedIo, N: namenode::NameNodeCheck>(
        &mut self,
        original_io: &I,
        namenode: &N,
    ) -> Result<HdfsCheckResult> {
        // The controller has dequeued this operation. The NN waiter pays the
        // actual next queue; do not count the old mailbox position a second time.
        self.queue_payment = None;
        // Discovery acquires this Binding hold before its NN reservation. Use
        // the same order for Check: a Check waiting on a browse hold must not
        // occupy the channels that browse needs to release that hold.
        self.reserve_acquisition().await?;
        // Priority joins the same bounded queue before vault/KDC work. A full
        // browser pool must not burn a Check acquisition and then refuse it.
        let channel = tokio::select! {
            biased;
            _ = self.control.changed() => return Err(self.control.check().err().unwrap_or(HdfsAccessFailure::Canceled)),
            channel = ledger::HdfsAggregate::global().reserve_nn_channel(ledger::NnChannelClass::Priority, self.control.deadline) =>
                channel.map_err(|e| if e == ledger::BudgetFailure::Deadline { HdfsAccessFailure::Deadline } else { HdfsAccessFailure::Funding })?,
        };
        let _config_payment = self
            .account
            .reserve_kerberos_owned(256 * 1024)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let config = self.config.clone();
        let services = self.acquire_services(&config, original_io).await?;
        self.control.check()?;
        let funding = self
            .account
            .begin_nn_reserved_owned(
                prisena_hdfs_nn::ConnectionAllowance {
                    max_calls: 0,
                    max_stream_bytes: 32 * 1024 * 1024,
                    max_admitted_logical_bytes: 32 * 1024 * 1024,
                },
                channel,
            )
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let credential = services.credential(0).ok_or(HdfsAccessFailure::Authority)?;
        let expires_at = credential.endtime();
        let (proof, close) = tokio::select! {
            biased;
            _ = self.control.changed() => return Err(self.control.check().err().unwrap_or(HdfsAccessFailure::Canceled)),
            result = namenode.check(
                prisena_hdfs_nn::NameNodeBinding { config: self.config.config(), numeric: self.numeric_nn },
                credential, &self.control, &funding,
            ) => result.map_err(HdfsAccessFailure::NameNode)?,
        };
        drop(services);
        let observed_at_seconds = self.control.check()?.seconds();
        let payment = self
            .account
            .reserve_kerberos_owned(4096)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        Ok(HdfsCheckResult {
            identity: self.identity.clone(),
            proof,
            close,
            expires_at,
            observed_at_seconds,
            answered_kdc_endpoint_ordinal: None,
            _payment: payment,
        })
    }
    async fn reserve_acquisition(&mut self) -> Result<()> {
        self.control.check()?;
        if self.acquisition_admission.is_none() {
            loop {
                let watch = HdfsKdcBudgetWatch::capture();
                match budget::reserve_preparation(
                    &self.identity.credential_binding_id,
                    self.kind,
                    self.control.deadline,
                ) {
                    Ok(admission) => {
                        self.acquisition_admission = Some(admission);
                        break;
                    }
                    Err(HdfsAccessFailure::KdcBudget(HdfsKdcRefusal::RateLimited)) => {
                        let snapshot = budget::snapshot_binding(
                            &self.identity.credential_binding_id,
                            self.kind,
                        )?;
                        if !snapshot.waits_for_acquisition() {
                            return Err(HdfsAccessFailure::KdcBudget(HdfsKdcRefusal::RateLimited));
                        }
                        let retry = snapshot.retry_at;
                        wait_for_budget(&self.control, watch, retry).await?;
                    }
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(())
    }
    async fn acquire_services<'config, I: dispatch::TrackedIo>(
        &mut self,
        config: &'config HdfsConnectionSettingsV1,
        original_io: &I,
    ) -> Result<prisena_hdfs_auth::AuthServiceSet<'config, ledger::Permit>> {
        self.acquire_selected_services(
            config,
            original_io,
            &[config.config().namenode()],
            Duration::from_secs(60),
        )
        .await
    }

    /// The reading caller supplies only the immutable NN + actually observed
    /// DN subset after its confined-Hello gate. Ordinary Check/discovery keeps
    /// the NN-only wrapper above. The original once-only preparation and all
    /// original KDC debit/drain behavior remain in this shared implementation.
    async fn acquire_selected_services<'config, I: dispatch::TrackedIo>(
        &mut self,
        config: &'config HdfsConnectionSettingsV1,
        original_io: &I,
        subset: &[&'config prisena_hdfs_contract::ServiceBinding],
        lifetime: Duration,
    ) -> Result<prisena_hdfs_auth::AuthServiceSet<'config, ledger::Permit>> {
        if self.started {
            return Err(HdfsAccessFailure::Authority);
        }
        self.started = true;
        self.queue_payment = None;
        self.reserve_acquisition().await?;
        let read = self
            .store
            .hdfs_read
            .as_ref()
            .ok_or(HdfsAccessFailure::Credential(
                ConnectionAvailability::Unavailable,
            ))?;
        let hold = HdfsVaultReadHold::new(
            self.identity.credential_binding_id.clone(),
            self.control.clone(),
            &self.account,
        )?;
        self.vault_retired = Some(hold.retirement_watch());
        self.pending_vault = Some(PendingVault { read: read(hold) });
        let pending = self
            .pending_vault
            .as_mut()
            .ok_or(HdfsAccessFailure::Authority)?;
        let result = tokio::select! {
            biased;
            _ = self.control.changed() => return Err(self.control.check().err().unwrap_or(HdfsAccessFailure::Canceled)),
            result = supervisor::caught(pending.read.as_mut()) => match result {
                Ok(result) => result,
                Err(error) => {
                    self.vault_future_panicked = true;
                    // Never poll an unwound adapter future again. Its hold may
                    // retire here or remain with the original native producer.
                    drop(self.pending_vault.take());
                    return Err(error);
                }
            },
        };
        self.vault_future_completed = true;
        self.pending_vault = None;
        let issued = result
            .map_err(|error| HdfsAccessFailure::Credential(native_store_availability(error)))?;
        let payload = issued
            .payload()
            .map_err(|error| HdfsAccessFailure::Credential(native_store_availability(error)))?;
        self.control.check()?;
        let raw = borrowed_hdfs_keytab(config.config().client_principal().as_str(), payload)
            .map_err(|_| HdfsAccessFailure::Credential(ConnectionAvailability::Misconfigured))?;
        let _io_payment = self
            .account
            .reserve_kerberos_owned(std::mem::size_of::<
                AcquisitionIo<classification::ObservedIo<'_, I>>,
            >())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let observed_io = classification::ObservedIo::new(
            original_io,
            config.config().client_principal().as_str(),
        );
        let io = AcquisitionIo::new(observed_io);
        let preparation_funding = self.account.preparation_funding();
        let mut prepared =
            prisena_hdfs_auth::prepare(config.config(), raw, subset, &preparation_funding)
                .map_err(HdfsAccessFailure::Authentication)?;
        let mut acquisition = prepared
            .begin(
                &io,
                &self.account,
                AcquisitionLimits {
                    deadline: self.control.deadline,
                    max_exchanges: 73,
                    max_logical_bytes: 16 * 1024 * 1024,
                    lifetime,
                },
            )
            .map_err(HdfsAccessFailure::Authentication)?;
        self.control.check()?;
        let debit = loop {
            let watch = HdfsKdcBudgetWatch::capture();
            let admission = self
                .acquisition_admission
                .as_mut()
                .ok_or(HdfsAccessFailure::Authority)?;
            match budget::debit(
                &self.identity.credential_binding_id,
                self.kind,
                self.control.deadline,
                original_io.dispatch(),
                admission,
            ) {
                Ok(debit) => break debit,
                Err(HdfsAccessFailure::KdcBudget(HdfsKdcRefusal::RateLimited)) => {
                    let snapshot = admission.snapshot()?;
                    if !snapshot.waits_for_acquisition() {
                        return Err(HdfsAccessFailure::KdcBudget(HdfsKdcRefusal::RateLimited));
                    }
                    let retry = snapshot.retry_at;
                    wait_for_budget(&self.control, watch, retry).await?;
                }
                Err(error) => return Err(error),
            }
        };
        self.account.record_kdc_acquisition();
        let acquired = tokio::select! {
            biased;
            _ = self.control.changed() => Err(AuthFailure::Provider(krb5::host::HostFailure::Canceled)),
            result = acquisition.run() => result,
        };
        let services = match acquired {
            Ok(services) => {
                original_io.dispatch().result_known();
                self.control.check()?;
                debit.record(None)?;
                services
            }
            Err(error) => {
                let acquisition_failure =
                    io.inner().failure(error, acquisition.failure_diagnostic());
                // A late cancellation/revocation controls publication, but
                // cannot erase a matched authentication refusal already observed
                // for the original Binding (and permit another login gesture).
                let authority_failure = self.control.check().err();
                debit.record(Some(
                    io.inner().feedback(acquisition_failure, authority_failure),
                ))?;
                return Err(self.control.check().err().unwrap_or(acquisition_failure));
            }
        };
        drop(acquisition);
        drop(prepared);
        drop(issued);
        Ok(services)
    }
    fn poll_vault_retired(&self, context: &std::task::Context<'_>) -> std::task::Poll<()> {
        match &self.vault_retired {
            Some(watch) => watch.poll_retired(context),
            None => std::task::Poll::Ready(()),
        }
    }
    /// Stop admission, wake actual numeric IO, and complete the original vault
    /// adapter future if one remains. This must be driven by the real supervisor,
    /// not a timer used to claim producer/account zero.
    async fn drain(&mut self) -> HdfsDrainReport {
        self.control.stop();
        // No future KDC dispatch can begin. Release only the synchronization
        // hold now; any dispatched debit and the actual vault owner retain
        // their independent outcome/payment obligations through retirement.
        self.acquisition_admission = None;
        if self.vault_future_panicked {
            if self
                .vault_retired
                .as_ref()
                .is_some_and(RetirementWatch::retired)
            {
                self.pending_vault = None;
                self.vault_future_completed = true;
            }
        } else if let Some(pending) = self.pending_vault.as_mut() {
            match supervisor::caught(pending.read.as_mut()).await {
                Ok(result) => {
                    drop(result);
                    self.vault_future_completed = true;
                }
                Err(_) => {
                    // The adapter future cannot be polled after unwinding. Its
                    // original hold still decides whether native work retired.
                    self.vault_future_panicked = true;
                    drop(self.pending_vault.take());
                    self.vault_future_completed = self
                        .vault_retired
                        .as_ref()
                        .is_some_and(RetirementWatch::retired);
                }
            }
        }
        if self.vault_future_completed {
            self.pending_vault = None;
        }
        if self.close_account_on_drain {
            self.account.close_admission();
        }
        HdfsDrainReport {
            vault_read_requested: self.vault_retired.is_some(),
            vault_future_completed: self.vault_future_completed,
            vault_owner_retired: self
                .vault_retired
                .as_ref()
                .is_none_or(|retired| retired.retired()),
        }
    }
}

/// Budget settlement wakes before retry_at; that time remains the fallback for
/// an unknown KDC outcome. The waiter's original deadline always wins.
async fn wait_for_budget(
    control: &AuthorityControl,
    watch: HdfsKdcBudgetWatch,
    retry: Option<Instant>,
) -> Result<()> {
    control.check()?;
    let until = retry
        .filter(|at| *at > Instant::now())
        .unwrap_or(control.deadline)
        .min(control.deadline);
    tokio::select! {
        biased;
        _ = control.changed() => Err(control.check().err().unwrap_or(HdfsAccessFailure::Canceled)),
        _ = watch.changed() => { control.check()?; Ok(()) },
        _ = tokio::time::sleep_until(until.into()) => { control.check()?; Ok(()) },
    }
}
