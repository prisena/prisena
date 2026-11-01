//! Native HDFS Host access foundation. No renderer command or file authority.
//! The only network operation here is an explicit Connection Check. Directory
//! Root/cursor integration and bounded DNS resolution remain separate gates.
#[cfg(test)]
mod codegen_tests;
mod kdc;
pub mod supervisor;
mod vault;
use crate::hdfs_account as ledger;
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
use std::time::Instant;

/// Fixed native failures. No peer errors, secret bytes or import paths.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HdfsAccessFailure {
    Authority,
    Credential(ConnectionAvailability),
    DnsNotImplemented,
    Canceled,
    Revoked,
    Deadline,
    Clock,
    Entropy,
    Funding,
    Authentication(AuthFailure),
    NameNode(NnFailure),
}
impl fmt::Display for HdfsAccessFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Authority => "HDFS Connection authority changed",
            Self::Credential(_) => "HDFS saved credential unavailable",
            Self::DnsNotImplemented => "HDFS bounded Host DNS resolution is not implemented",
            Self::Canceled => "HDFS Host operation canceled",
            Self::Revoked => "HDFS Connection Revision revoked",
            Self::Deadline => "HDFS Host operation deadline",
            Self::Clock => "HDFS Host operation clock",
            Self::Entropy => "HDFS Host operation identity entropy",
            Self::Funding => "HDFS Host operation funding",
            Self::Authentication(_) => "HDFS Host authentication failed",
            Self::NameNode(_) => "HDFS NameNode authentication Check failed",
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
struct ControlArc<T>(Option<Arc<T>>);
impl<T> ControlArc<T> {
    fn new(value: T) -> Self {
        Self(Some(Arc::new(value)))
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
    canceled: AtomicBool,
    stopping: AtomicBool,
    changed: Notify,
    deadline: Instant,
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
        if Instant::now() >= self.deadline {
            return Err(HdfsAccessFailure::Deadline);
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
                _ = tokio::time::sleep_until(self.deadline.into()) => return,
            }
        }
    }
}
impl Control for AuthorityControl {
    fn checkpoint(&self) -> prisena_hdfs_nn::Result<CheckedTime> {
        self.check().map_err(|error| match error {
            HdfsAccessFailure::Canceled => NnFailure::Canceled,
            HdfsAccessFailure::Revoked => NnFailure::Revoked,
            HdfsAccessFailure::Deadline => NnFailure::Deadline,
            HdfsAccessFailure::Funding => NnFailure::Funding,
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

/// One original Revision/Binding reservation, frozen before native vault IO.
/// No Clone/Debug/Serialize; no secret or endpoint getters enter the WebView.
#[must_use = "retain the native owner and drain pending vault work after cancellation"]
pub struct HdfsCheckOperation {
    identity: HdfsOperationIdentity,
    config: HdfsConnectionSettingsV1,
    numeric_kdc: SocketAddr,
    numeric_nn: SocketAddr,
    control: ControlArc<AuthorityControl>,
    store: NativeCredentialStore,
    account: ledger::OperationAccount,
    started: bool,
    pending_vault: Option<PendingVault>,
    vault_retired: Option<RetirementWatch>,
    vault_future_completed: bool,
    _configuration_payment: ledger::Permit,
    queue_payment: Option<ledger::Permit>,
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
        let started = Instant::now();
        let deadline = started + Duration::from_secs(15);
        let account = ledger::HdfsAggregate::global()
            .begin_host_operation(deadline)
            .map_err(|_| HdfsAccessFailure::Funding)?;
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
        // Only one explicit numeric endpoint is selected. This layer never probes
        // another KDC on error. DNS and selection/failover remain unimplemented.
        let endpoint = &config.config().kdc_endpoints()[0];
        let numeric_kdc = SocketAddr::new(
            endpoint
                .ip_addr()
                .ok_or(HdfsAccessFailure::DnsNotImplemented)?,
            endpoint.port(),
        );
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
            numeric_kdc,
            numeric_nn,
            control: ControlArc::new(AuthorityControl {
                gate,
                canceled: AtomicBool::new(false),
                stopping: AtomicBool::new(false),
                changed: Notify::new(),
                deadline,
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
            _configuration_payment: configuration_payment,
            queue_payment: Some(queue_payment),
        })
    }
}
/// Native-only Check result. Mutual NN protection only: no listing, DN or file proof.
pub struct HdfsCheckResult {
    pub identity: HdfsOperationIdentity,
    pub proof: prisena_hdfs_nn::CheckProof,
    pub close: prisena_hdfs_nn::CloseReport,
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
        if self.started {
            return Err(HdfsAccessFailure::Authority);
        }
        self.started = true;
        self.queue_payment = None;
        self.control.check()?;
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
        let result = self
            .pending_vault
            .as_mut()
            .ok_or(HdfsAccessFailure::Authority)?
            .read
            .as_mut()
            .await;
        self.vault_future_completed = true;
        self.pending_vault = None;
        let issued = result
            .map_err(|error| HdfsAccessFailure::Credential(native_store_availability(error)))?;
        let payload = issued
            .payload()
            .map_err(|error| HdfsAccessFailure::Credential(native_store_availability(error)))?;
        self.control.check()?;
        let raw = borrowed_hdfs_keytab(self.config.config().client_principal().as_str(), payload)
            .map_err(|_| {
            HdfsAccessFailure::Credential(ConnectionAvailability::Misconfigured)
        })?;
        let subset = [self.config.config().namenode()];
        let _io_payment = self
            .account
            .reserve_kerberos_owned(std::mem::size_of::<AcquisitionIo<kdc::KdcIo<'_>>>())
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let io = AcquisitionIo::new(kdc::KdcIo::new(
            self.numeric_kdc,
            &self.control,
            &self.account,
        ));
        let preparation_funding = self.account.preparation_funding();
        let mut prepared =
            prisena_hdfs_auth::prepare(self.config.config(), raw, &subset, &preparation_funding)
                .map_err(HdfsAccessFailure::Authentication)?;
        let mut acquisition = prepared
            .begin(
                &io,
                &self.account,
                AcquisitionLimits {
                    deadline: self.control.deadline,
                    max_exchanges: 73,
                    max_logical_bytes: 16 * 1024 * 1024,
                    lifetime: Duration::from_secs(60),
                },
            )
            .map_err(HdfsAccessFailure::Authentication)?;
        let services = acquisition
            .run()
            .await
            .map_err(HdfsAccessFailure::Authentication)?;
        drop(acquisition);
        drop(prepared);
        drop(issued);
        self.control.check()?;
        let funding = self
            .account
            .begin_nn(prisena_hdfs_nn::ConnectionAllowance {
                max_calls: 0,
                max_stream_bytes: 32 * 1024 * 1024,
                max_admitted_logical_bytes: 32 * 1024 * 1024,
            })
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let credential = services.credential(0).ok_or(HdfsAccessFailure::Authority)?;
        let expires_at = credential.endtime();
        let mut client = prisena_hdfs_nn::NnClient::connect(
            prisena_hdfs_nn::NameNodeBinding {
                config: self.config.config(),
                numeric: self.numeric_nn,
            },
            None,
            credential,
            &*self.control,
            &funding,
            prisena_hdfs_nn::Limits {
                deadline: self.control.deadline,
                connection: funding.allowance(),
                traversal_entries: prisena_hdfs_nn::TraversalEntryCeilings {
                    max_inspected_entries: 0,
                    max_directory_entries: 0,
                },
            },
        )
        .await
        .map_err(HdfsAccessFailure::NameNode)?;
        let proof = client.check_proof().map_err(HdfsAccessFailure::NameNode)?;
        let close = client.close();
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
            _payment: payment,
        })
    }
    /// Stop admission, wake actual numeric IO, and complete the original vault
    /// adapter future if one remains. This must be driven by the real supervisor,
    /// not a timer used to claim producer/account zero.
    async fn drain(&mut self) -> HdfsDrainReport {
        self.control.stop();
        if let Some(pending) = self.pending_vault.as_mut() {
            let result = pending.read.as_mut().await;
            drop(result);
            self.vault_future_completed = true;
        }
        self.pending_vault = None;
        self.account.close_admission();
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
