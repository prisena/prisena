//! ADR-0266 connection structural source ABI. These carriers create no base,
//! issuer, allocation, source qualification, native binding or reading authority.
use super::WorkerConnectionError;
use bytes::native_funding::ConnectionControlScopeRef;
use std::sync::atomic::{AtomicBool, Ordering};

/// Opaque non-owning identity minted only by the genuine affine Host owner,
/// after validating its actual epoch and BOTH native physical generation binds.
/// A copied nonce, pointer, epoch echo or amount is never a minting path.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct NativeConnectionControlIdentity {
    pub(super) seal: [u8; 32],
}
impl std::fmt::Debug for NativeConnectionControlIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeConnectionControlIdentity")
            .finish_non_exhaustive()
    }
}
/// Actual source retirement link into the SAME prepaid RegistryBox. This token
/// owns no ScopeArc, OperationAccount, connection alias or original loan.
/// Its atomic addresses are storage, never connection/generation identity.
/// Registry ownership keeps both targets physically alive until this affine
/// token is consumed, or unknown shutdown retains the whole owning envelope.
pub struct NativeConnectionControlHostScope {
    pub(super) identity: NativeConnectionControlIdentity,
    pub(super) source_controls_gone: *const AtomicBool,
    pub(super) fault: *const AtomicBool,
}
// SAFETY: minting is private to the real Host Registry owner. Its immutable
// atomic targets remain in that same owned Box through this token's lifetime.
// All mutation here is atomic; no owning connection/Scope alias is exported.
unsafe impl Send for NativeConnectionControlHostScope {}
impl NativeConnectionControlHostScope {
    pub fn identity(&self) -> NativeConnectionControlIdentity {
        self.identity
    }
    pub fn check_identity(
        &self,
        expected: NativeConnectionControlIdentity,
    ) -> Result<(), WorkerConnectionError> {
        if self.identity != expected {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        if unsafe { &*self.fault }.load(Ordering::Acquire) {
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        Ok(())
    }
    /// Mark source controls gone only; this NEVER returns Host invoice credit.
    ///
    /// # Safety
    /// The genuine source ScopeArc and every source/charge controller are
    /// physically free, then the concrete outside BridgeBox was physically
    /// freed. No inner Drop/count/ACK/reap can replace that fact. Final Host
    /// credit still waits for the exact RegistryBox and final Weak Arc shells.
    pub unsafe fn physically_retired(self) {
        let gone = unsafe { &*self.source_controls_gone };
        if gone
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            unsafe { &*self.fault }.store(true, Ordering::Release);
        }
    }
}
/// Independent concrete keeper outside the actual connection RootArc.
///
/// # Safety
/// Success requires actual source aliases/charge owners gone, consuming the
/// canonical ScopeArc with no Weak, physical BridgeBox destruction, then the
/// genuine HostScope source-free marker. Unknown/panic retains the ENTIRE Box.
/// The construction loan and Host broad invoice must NOT retain a ScopeArc.
pub unsafe trait NativeConnectionControlScopeKeeper: Send {
    fn try_retire(self: Box<Self>) -> Result<(), Box<dyn NativeConnectionControlScopeKeeper>>;
    fn poison_original(&self);
}
/// Pair prepared by the SAME existing aggregate/ledger lease, never a current.
/// The Host Registry drops its own typed reference before polling the keeper.
pub struct NativeConnectionControlSourceScope {
    pub scope: ConnectionControlScopeRef,
    pub keeper: Box<dyn NativeConnectionControlScopeKeeper>,
}

/// Actual ordinary-setup source origins. They stay in ConnectionInner so their
/// owned h2 aliases die before the outside keeper is polled, avoiding cycles.
pub(super) struct NativeConnectionGenerations {
    pub(super) control: tonic::transport::channel::NativeConnectionOrigin,
    pub(super) bulk: tonic::transport::channel::NativeConnectionOrigin,
    pub(super) control_label: [u8; 32],
    pub(super) bulk_label: [u8; 32],
    pub(super) worker_pid: u32,
    pub(super) trusted_worker_pid: u32,
    pub(super) connection_epoch: u64,
}
impl super::WorkerConnection {
    /// Mint one opaque base identity only on the real supervised affine owner,
    /// actual once-inherited IO and both source-owned physical h2 generations.
    /// Wire labels are the original validated Hello bindings, not authority.
    pub fn native_connection_control_identity(
        &self,
    ) -> Result<NativeConnectionControlIdentity, WorkerConnectionError> {
        if !self.is_live() {
            return Err(WorkerConnectionError::WorkerLost);
        }
        let proof = self
            .inner
            .native_generation
            .as_ref()
            .ok_or(WorkerConnectionError::FailedPrecondition)?;
        if proof.worker_pid == 0
            || proof.worker_pid != proof.trusted_worker_pid
            || proof.connection_epoch != self.inner.call_context.connection_epoch
            || self
                .inner
                .call_context
                .worker_epoch
                .as_deref()
                .is_none_or(|epoch| epoch.is_empty() || epoch.len() > 128)
            || proof.control.is_same_connection(&proof.bulk)
            || proof.control_label == [0; 32]
            || proof.bulk_label == [0; 32]
            || self
                .inner
                .control_connector
                .supplied
                .load(Ordering::Acquire)
                != 1
            || self.inner.bulk_connector.supplied.load(Ordering::Acquire) != 1
        {
            return Err(WorkerConnectionError::PermissionDenied);
        }
        self.inner.native_host_base.bind_connection_identity()
    }
    /// Labels name the already validated source tuple; callers still need the
    /// opaque identity above and genuine original-owner/base binding protocol.
    pub fn native_connection_generation_labels(
        &self,
    ) -> Result<([u8; 32], [u8; 32]), WorkerConnectionError> {
        let _ = self.native_connection_control_identity()?;
        let proof = self
            .inner
            .native_generation
            .as_ref()
            .ok_or(WorkerConnectionError::FailedPrecondition)?;
        Ok((proof.control_label, proof.bulk_label))
    }
}

/// Actual aggregate-only issuer for the Host's one authenticated base slot.
/// Its broad invoice loan contains no ScopeArc/account/connection back-edge.
pub trait NativeConnectionControlFunding: super::NativeHostBasePayer {
    fn connection_identity(&self) -> NativeConnectionControlIdentity;
    fn prepare_connection_source_scope(
        &self,
        physical: NativeConnectionControlHostScope,
    ) -> Result<
        NativeConnectionControlSourceScope,
        (WorkerConnectionError, NativeConnectionControlHostScope),
    >;
}

/// Read-only independently compiled structural plan carried only by a genuine
/// aggregate-paid owned Worker lease. These descriptors never create credit.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeConnectionControlProfileView {
    pub digest: [u8; 32],
    pub host_bytes: u64,
    pub worker_control: u64,
    pub worker_bulk: u64,
    pub worker_shared: u64,
}
/// Actual SAME aggregate predebit for one logical connection's Worker base.
///
/// # Safety
/// The concrete Box and every advertised Host/Worker partition are truly paid
/// before construction, bound to the opaque identity and independent compiled
/// profile. Ready/ACK/EOF/ordinary Drop cannot refund the debt; unknowns retain
/// the ENTIRE Box. Reap finalization consumes the real matching sole epoch proof.
pub unsafe trait NativeConnectionControlWorkerLease: Send {
    /// Borrow only actual before-spawn prepaid fixed-epoch ownership.
    fn epoch_stage_original(&self) -> Option<&dyn super::epoch_staging::NativeEpochStageOriginal> {
        None
    }

    fn identity(&self) -> Option<NativeConnectionControlIdentity>;
    /// Match the SAME actually retained Host body loan, independently checking
    /// its sealed concrete type, identity, live reservation and exact claim.
    /// Identity/quotes/amounts alone never prove Host payment. This borrow may
    /// not escape or retain a connection, source scope or loan alias. Default
    /// is closed; a concrete payer may expose its profile only after this match.
    fn matches_host_loan(&self, _loan: &dyn std::any::Any) -> bool {
        false
    }
    fn process_startup_grant(
        &self,
    ) -> Option<&prisena_format_plugin_contract::NativeWorkerProcessSourceGrant> {
        None
    }
    fn reserve_process_preparation(
        &self,
        _request: bytes::native_funding::AllocationRequest<'_>,
    ) -> Result<bytes::native_funding::Charge, WorkerConnectionError> {
        Err(WorkerConnectionError::FailedPrecondition)
    }
    fn profile(&self) -> Option<NativeConnectionControlProfileView>;
    fn poison_original(&self);
    /// # Safety
    /// The genuine sole Format Worker with this exact connection/epoch has
    /// actually exited and been reaped. This is not a peer/Ready/inner Drop fact.
    unsafe fn retire_after_worker_reap(self: Box<Self>);
}
/// Host never accidentally drops an unresolved owned partition or its Box.
pub(super) struct WorkerLeaseOwner(pub(super) Option<Box<dyn NativeConnectionControlWorkerLease>>);
impl Drop for WorkerLeaseOwner {
    fn drop(&mut self) {
        if let Some(lease) = self.0.take() {
            let lease = std::mem::ManuallyDrop::new(lease);
            lease.poison_original();
        }
    }
}
