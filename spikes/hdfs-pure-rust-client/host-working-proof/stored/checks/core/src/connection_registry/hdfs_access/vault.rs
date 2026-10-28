//! Exact original Binding ownership moved into the actual platform vault reader.
use super::{AuthorityControl, HdfsAccessFailure, ledger};
use crate::connection_registry::{NativeCredentialPayload, NativeCredentialStoreError};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Native platform-only opaque read authorization. It cannot be cloned or made
/// from a renderer Binding ID. It carries real accounting and cleanup holds.
pub struct HdfsVaultReadHold {
    binding_id: String,
    control: Arc<AuthorityControl>,
    retired: Arc<AtomicBool>,
    _payload_payment: ledger::Permit,
    _producer_payment: ledger::Permit,
}
impl HdfsVaultReadHold {
    pub(super) fn new(
        binding_id: String,
        control: Arc<AuthorityControl>,
        account: &ledger::OperationAccount,
    ) -> Result<Self, HdfsAccessFailure> {
        let payload_payment = account
            .reserve_owned(64 * 1024)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let producer_payment = account
            .reserve_task(1024)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        control.check()?;
        control.gate.active_leases.fetch_add(1, Ordering::AcqRel);
        Ok(Self {
            binding_id,
            control,
            retired: Arc::new(AtomicBool::new(false)),
            _payload_payment: payload_payment,
            _producer_payment: producer_payment,
        })
    }
    pub fn binding_id(&self) -> &str {
        &self.binding_id
    }
    /// Call inside the real blocking closure immediately before locked vault IO.
    /// A late canceled/revoked/expired request must not begin credential acquisition.
    pub fn may_read(&self) -> bool {
        self.control.check().is_ok()
    }
    /// Call only after the real read and payload conversion completed. The result
    /// owns this hold, so canceling the awaiting future cannot retire it early.
    pub fn complete(
        self,
        result: Result<NativeCredentialPayload, NativeCredentialStoreError>,
    ) -> HdfsVaultReadResult {
        HdfsVaultReadResult {
            result,
            _hold: self,
        }
    }
    pub(super) fn retirement_watch(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.retired)
    }
}
impl Drop for HdfsVaultReadHold {
    fn drop(&mut self) {
        self.control
            .gate
            .active_leases
            .fetch_sub(1, Ordering::AcqRel);
        self.retired.store(true, Ordering::Release);
    }
}
/// Payload precedes its hold in Drop order. No extraction that loses the original
/// Binding/payment is exposed. This is not serializable or debuggable.
pub struct HdfsVaultReadResult {
    result: Result<NativeCredentialPayload, NativeCredentialStoreError>,
    _hold: HdfsVaultReadHold,
}
impl HdfsVaultReadResult {
    pub(super) fn payload(&self) -> Result<&NativeCredentialPayload, NativeCredentialStoreError> {
        self.result.as_ref().map_err(|e| *e)
    }
}
