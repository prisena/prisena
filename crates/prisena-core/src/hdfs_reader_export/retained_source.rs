//! Immutable retained-source ownership, separate from Browser Roots and Jobs.
//! The real Source/Open admission constructor remains HD15's closed gate. This
//! module never starts a new Root account, accepts amounts as payment, or treats
//! metadata alone as read/source authorization.
use crate::connection_registry::hdfs_access::{ControlArc, HdfsFileObservation};
use crate::hdfs_account::{
    MUTEX_BACKING_BYTES, OperationAccount, Permit, RootAccount, RootReservation,
};
use prisena_format_plugin_host::{ActualFormatWorkerEpochReaped, AuthenticatedSourceReleased};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SourceRetirementFailure {
    Funding,
    Identity,
    Unavailable,
    AlreadyAttempted,
}
type Result<T> = std::result::Result<T, SourceRetirementFailure>;

struct Identity {
    source_reference: String,
    worker_epoch: String,
    source_epoch: u64,
    readiness: [u8; 32],
    release_nonce: [u8; 32],
    pregrant_nonce: [u8; 32],
    metadata_profile_digest: [u8; 32],
    witness_fingerprint: [u8; 32],
}

/// Native-only admission input with no public constructor/fields, decoder or
/// default. HD15 must produce it from its actual authorized Open and original
/// source payer, including the complete source-backed Worker copy invoice.
/// A caller missing that native owner cannot invoke this ownership entrance.
#[must_use = "move the original admission into its retained source or retire all local owners"]
pub struct HdfsSourceOpenAdmission {
    identity: Identity,
    observation: HdfsFileObservation,
    source_account: RootAccount,
    original_open_account: OperationAccount,
    host_payment: RootReservation,
    worker_payment: RootReservation,
    control_payment: RootReservation,
    retirement_queue: Permit,
    /// Sealed by the native original source importer, never a wire amount.
    /// No producer exists until HD13b/15 has the complete actual Worker quote.
    worker_requested_backing: usize,
}

struct LocalSource {
    observation: Option<HdfsFileObservation>,
    host_payment: Option<RootReservation>,
    debt: ControlArc<Debt>,
}
impl Drop for LocalSource {
    fn drop(&mut self) {
        // ControlArc already freed its actual backing. Destroy the complete
        // Host witness/config/path owners before returning their Source share.
        drop(self.observation.take());
        drop(self.host_payment.take());
        let mut state = self.debt.state();
        state.local_retired = true;
    }
}

#[derive(Default)]
struct Remote {
    attempted: bool,
    source_released: bool,
    worker_reaped: bool,
    receiver_retired: bool,
}
impl Remote {
    fn retired(&self) -> bool {
        !self.attempted || ((self.source_released || self.worker_reaped) && self.receiver_retired)
    }
}
struct DebtState {
    local_retired: bool,
    remote: Remote,
    fault: bool,
    supervision_lost: bool,
    worker_payment: Option<RootReservation>,
    retirement_queue: Option<Permit>,
}
impl DebtState {
    fn ready(&self) -> bool {
        self.local_retired
            && self.remote.retired()
            && !self.fault
            && (!self.supervision_lost || self.remote.worker_reaped)
    }
}
struct Debt {
    identity: Identity,
    state: Option<Mutex<DebtState>>,
    source_account: RootAccount,
    // Last: actual identity strings and native mutex die before this payment.
    control_payment: Option<RootReservation>,
}
impl Debt {
    fn state(&self) -> std::sync::MutexGuard<'_, DebtState> {
        match self.state.as_ref().expect("live source debt").lock() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            }
        }
    }
}
impl Drop for Debt {
    fn drop(&mut self) {
        let mutex = self.state.take().expect("one original debt mutex");
        let mut state = match mutex.into_inner() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            }
        };
        if !state.ready() {
            // A lost receiver, poisoned state or unknown physical transfer is
            // not a remote retirement receipt. Keep the actual original holds.
            std::mem::forget(state.worker_payment.take());
            std::mem::forget(state.retirement_queue.take());
            std::mem::forget(self.control_payment.take());
        }
        // Otherwise state drops its real Worker/queue holds here; identity and
        // control fields then drop in declaration order. No Source/Job survives.
    }
}

/// Clones share this exact immutable observation and original Host payment.
/// There is no mutable baseline, Browser lease, Root-close callback or Job TTL.
#[must_use = "retain through the last actual Source/Session/local alias"]
pub struct HdfsRetainedSourceOwner(ControlArc<LocalSource>);
impl Clone for HdfsRetainedSourceOwner {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl HdfsRetainedSourceOwner {
    pub fn from_open(admission: HdfsSourceOpenAdmission) -> Result<(Self, HdfsSourceRetirement)> {
        // Keep the admission intact on refusal so its payload fields are
        // destroyed before the matching original payments in declaration order.
        let HdfsSourceOpenAdmission {
            identity,
            observation,
            source_account,
            original_open_account,
            host_payment,
            worker_payment,
            control_payment,
            retirement_queue,
            worker_requested_backing,
        } = &admission;
        let content = observation
            .content()
            .map_err(|_| SourceRetirementFailure::Identity)?
            .ok_or(SourceRetirementFailure::Identity)?;
        if content.block_count() > 4095
            || !prisena_format_plugin_contract::grpc::valid_wire_id(&identity.source_reference, 128)
            || !prisena_format_plugin_contract::grpc::valid_wire_id(&identity.worker_epoch, 128)
            || identity.readiness == [0; 32]
            || identity.release_nonce == [0; 32]
            || identity.pregrant_nonce == [0; 32]
            || identity.metadata_profile_digest == [0; 32]
            || identity.witness_fingerprint == [0; 32]
            || identity.source_epoch == 0
        {
            return Err(SourceRetirementFailure::Identity);
        }
        // This conservative retained-source share coexists with the original
        // observation's real permits, including its configuration charge. It
        // neither transfers those payments nor relabels them as new credit.
        let host_quote = observation
            .retained_requested_bytes()
            .ok_or(SourceRetirementFailure::Funding)?
            .checked_add(shared_layout::<LocalSource>()?)
            .ok_or(SourceRetirementFailure::Funding)?;
        let control_quote = shared_layout::<Debt>()?
            .checked_add(MUTEX_BACKING_BYTES)
            .and_then(|n| n.checked_add(identity.source_reference.capacity()))
            .and_then(|n| n.checked_add(identity.worker_epoch.capacity()))
            .ok_or(SourceRetirementFailure::Funding)?;
        if !host_payment.belongs_to(source_account)
            || !worker_payment.belongs_to(source_account)
            || !control_payment.belongs_to(source_account)
            || !retirement_queue.belongs_to(original_open_account)
            || host_payment.claim().bytes < host_quote
            || *worker_requested_backing == 0
            || worker_payment.claim().bytes < *worker_requested_backing
            || worker_payment.claim().ipc_bytes < *worker_requested_backing
            || control_payment.claim().bytes < control_quote
            || retirement_queue.claim().queued_operations != 1
            || retirement_queue.claim().bytes < std::mem::size_of::<HdfsSourceRetirement>()
        {
            return Err(SourceRetirementFailure::Funding);
        }
        original_open_account
            .checkpoint()
            .map_err(|_| SourceRetirementFailure::Unavailable)?;
        let HdfsSourceOpenAdmission {
            identity,
            observation,
            source_account,
            original_open_account: _,
            host_payment,
            worker_payment,
            control_payment,
            retirement_queue,
            ..
        } = admission;
        let debt = ControlArc::new(Debt {
            identity,
            state: Some(Mutex::new(DebtState {
                local_retired: false,
                remote: Remote::default(),
                fault: false,
                supervision_lost: false,
                worker_payment: Some(worker_payment),
                retirement_queue: Some(retirement_queue),
            })),
            source_account,
            control_payment: Some(control_payment),
        });
        drop(debt.state()); // warm the selected native mutex under its real payment
        let local = ControlArc::new(LocalSource {
            observation: Some(observation),
            host_payment: Some(host_payment),
            debt: debt.clone(),
        });
        Ok((Self(local), HdfsSourceRetirement { debt }))
    }
    pub fn observation(&self) -> &HdfsFileObservation {
        self.0.observation.as_ref().expect("live local source")
    }
    pub fn source_reference(&self) -> &str {
        &self.0.debt.identity.source_reference
    }
    pub(crate) fn source_epoch(&self) -> u64 {
        self.0.debt.identity.source_epoch
    }
    pub(crate) fn worker_epoch(&self) -> &str {
        &self.0.debt.identity.worker_epoch
    }
    pub(crate) fn readiness(&self) -> [u8; 32] {
        self.0.debt.identity.readiness
    }
    pub(crate) fn release_nonce(&self) -> [u8; 32] {
        self.0.debt.identity.release_nonce
    }
    pub(crate) fn pregrant_nonce(&self) -> [u8; 32] {
        self.0.debt.identity.pregrant_nonce
    }
    /// A borrowed canonical view, never a new source grant or owned DTO.
    pub(crate) fn metadata_header(
        &self,
    ) -> prisena_format_plugin_contract::reader_metadata_header::SourceHeaderSpec<'_> {
        let observation = self.observation();
        let native = observation.identity();
        let identity = &self.0.debt.identity;
        let path = observation.path().as_str();
        prisena_format_plugin_contract::reader_metadata_header::SourceHeaderSpec {
            source_reference: self.source_reference(),
            connection_revision: &native.connection_revision,
            connection_id: &native.connection_id,
            credential_binding_id: &native.credential_binding_id,
            worker_epoch: self.worker_epoch(),
            source_correlation_epoch: self.source_epoch(),
            source_readiness: self.readiness(),
            release_nonce: self.release_nonce(),
            initial_source_pregrant_nonce: self.pregrant_nonce(),
            metadata_profile_digest: identity.metadata_profile_digest,
            witness_fingerprint: identity.witness_fingerprint,
            display_name: path
                .rsplit('/')
                .find(|name| !name.is_empty())
                .unwrap_or(path),
            display_path: path,
        }
    }
}

/// The independently retained native release watcher. It must move with the
/// actual metadata delivery/release queue, not just a session-id background job.
#[must_use = "move with the real paid source-release queue; loss retains unresolved debt"]
pub struct HdfsSourceRetirement {
    debt: ControlArc<Debt>,
}
impl HdfsSourceRetirement {
    /// Burn once atomically BEFORE the descriptor can first leave the Host.
    /// An ambiguous or dropped transfer never changes this back to Never.
    pub fn begin_transfer(
        &mut self,
        source: &HdfsRetainedSourceOwner,
    ) -> Result<HdfsSourceTransfer> {
        if !self.debt.same(&source.0.debt) {
            return Err(SourceRetirementFailure::Identity);
        }
        let mut state = self.debt.state();
        if state.fault || state.local_retired {
            return Err(SourceRetirementFailure::Unavailable);
        }
        if state.remote.attempted || state.remote.worker_reaped {
            return Err(SourceRetirementFailure::AlreadyAttempted);
        }
        state.remote.attempted = true;
        Ok(HdfsSourceTransfer {
            source: source.clone(),
        })
    }
    pub fn source_released(&mut self, proof: AuthenticatedSourceReleased) -> Result<()> {
        self.record_release(
            proof.source_reference(),
            proof.worker_epoch(),
            proof.source_readiness(),
            proof.release_nonce(),
        )
    }
    pub fn worker_reaped(&mut self, proof: ActualFormatWorkerEpochReaped) -> Result<()> {
        self.record_worker_reap(proof.worker_epoch())
    }
    fn record_release(
        &self,
        source: &str,
        worker: &str,
        readiness: &[u8; 32],
        nonce: &[u8; 32],
    ) -> Result<()> {
        let identity = &self.debt.identity;
        if source != identity.source_reference
            || worker != identity.worker_epoch
            || readiness != &identity.readiness
            || nonce != &identity.release_nonce
        {
            return Err(SourceRetirementFailure::Identity);
        }
        let mut state = self.debt.state();
        if state.fault {
            return Err(SourceRetirementFailure::Unavailable);
        }
        if !state.remote.attempted || state.remote.source_released {
            return Err(SourceRetirementFailure::AlreadyAttempted);
        }
        state.remote.source_released = true;
        Ok(())
    }
    fn record_worker_reap(&self, worker: &str) -> Result<()> {
        if worker != self.debt.identity.worker_epoch {
            return Err(SourceRetirementFailure::Identity);
        }
        let mut state = self.debt.state();
        if state.fault {
            return Err(SourceRetirementFailure::Unavailable);
        }
        if state.remote.worker_reaped {
            return Err(SourceRetirementFailure::AlreadyAttempted);
        }
        state.remote.worker_reaped = true;
        Ok(())
    }
    fn record_receiver_retired(
        &self,
        source: &str,
        worker: &str,
        pregrant_nonce: &[u8; 32],
    ) -> Result<()> {
        let identity = &self.debt.identity;
        if source != identity.source_reference
            || worker != identity.worker_epoch
            || pregrant_nonce != &identity.pregrant_nonce
        {
            return Err(SourceRetirementFailure::Identity);
        }
        let mut state = self.debt.state();
        if state.fault {
            return Err(SourceRetirementFailure::Unavailable);
        }
        if !state.remote.attempted || state.remote.receiver_retired {
            return Err(SourceRetirementFailure::AlreadyAttempted);
        }
        state.remote.receiver_retired = true;
        Ok(())
    }
    fn unresolved(&self) {
        self.debt.state().supervision_lost = true;
    }
    pub fn ready(&self) -> bool {
        self.debt.state().ready()
    }
    /// Only already-complete facts allow consuming this watcher. Other real
    /// native bookkeeping aliases may still retain payment; this is not zero.
    pub fn settle(self) -> std::result::Result<(), Self> {
        if self.ready() { Ok(()) } else { Err(self) }
    }
}

/// One attempted metadata transfer, holding the actual local source through
/// actual send/cancel/drain. It is not a file, source authority or receipt.
#[must_use = "hold the original local source through actual metadata send or cancel/drain"]
pub struct HdfsSourceTransfer {
    source: HdfsRetainedSourceOwner,
}
impl HdfsSourceTransfer {
    pub fn source(&self) -> &HdfsRetainedSourceOwner {
        &self.source
    }
}

fn shared_layout<T>() -> Result<usize> {
    std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
        .extend(std::alloc::Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| SourceRetirementFailure::Funding)
}
mod import;
#[cfg(test)]
mod tests;
pub(crate) use import::{NativeSourceImport, SourceImportControl};
mod notification;
pub(crate) use notification::{
    FormatRetirementSink, SourceRetirementSink, SourceTransferController,
};

pub use notification::{
    NativeInitialRetirementSourceRequirements, native_initial_retirement_source_requirements,
    visit_native_initial_retirement_source_rows,
};
