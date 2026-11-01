//! Exact original Binding ownership moved into the actual platform vault reader.
use super::{AuthorityControl, ControlArc, HdfsAccessFailure, control_arc_layout, ledger};
use crate::connection_registry::{NativeCredentialPayload, NativeCredentialStoreError};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Waker};

/// One explicit original payment follows the retirement flag through every
/// private strong alias. Hold retirement does not refund a retained watch.
struct RetirementState {
    retired: AtomicBool,
    waiter: Mutex<Option<Waker>>,
    _payment: ledger::Permit,
}
#[derive(Clone)]
pub(super) struct RetirementWatch(ControlArc<RetirementState>);
impl RetirementWatch {
    fn new(account: &ledger::OperationAccount) -> Result<Self, HdfsAccessFailure> {
        let mutex_backing = if cfg!(target_vendor = "apple") {
            64 + 8 - 1
        } else {
            0
        };
        let payment = account
            .reserve_kerberos_owned(control_arc_layout::<RetirementState>()? + mutex_backing)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let waiter = Mutex::new(None);
        // Warm the paid native mutex before publishing any strong alias.
        match waiter.lock() {
            Ok(guard) => drop(guard),
            Err(poison) => drop(poison.into_inner()),
        }
        Ok(Self(ControlArc::new(RetirementState {
            retired: AtomicBool::new(false),
            waiter,
            _payment: payment,
        })))
    }
    pub(super) fn retired(&self) -> bool {
        self.0.retired.load(Ordering::Acquire)
    }
    pub(super) fn poll_retired(&self, context: &Context<'_>) -> Poll<()> {
        // Register under the same mutex used by retirement, then recheck the
        // atomic. Retirement before/after registration cannot lose its wake.
        let mut waiter = self
            .0
            .waiter
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if self.retired() {
            return Poll::Ready(());
        }
        if waiter
            .as_ref()
            .is_none_or(|waker| !waker.will_wake(context.waker()))
        {
            *waiter = Some(context.waker().clone());
        }
        Poll::Pending
    }
}

/// Native platform-only opaque read authorization. It cannot be cloned or made
/// from a renderer Binding ID. It carries real accounting and cleanup holds.
pub struct HdfsVaultReadHold {
    binding_id: String,
    control: ControlArc<AuthorityControl>,
    retired: RetirementWatch,
    _payload_payment: ledger::Permit,
    _producer_payment: ledger::Permit,
}
impl HdfsVaultReadHold {
    pub(super) fn new(
        binding_id: String,
        control: ControlArc<AuthorityControl>,
        account: &ledger::OperationAccount,
    ) -> Result<Self, HdfsAccessFailure> {
        let payload_payment = account
            .reserve_kerberos_owned(64 * 1024)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let producer_payment = account
            .reserve_kerberos_task(16 * 1024)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        control.check()?;
        let retired = RetirementWatch::new(account)?;
        control.gate.active_leases.fetch_add(1, Ordering::AcqRel);
        Ok(Self {
            binding_id,
            control,
            retired,
            _payload_payment: payload_payment,
            _producer_payment: producer_payment,
        })
    }
    pub fn binding_id(&self) -> &str {
        &self.binding_id
    }
    #[cfg(all(test, target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn fixture_account(&self) -> &ledger::OperationAccount {
        &self.control.account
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
    pub(super) fn retirement_watch(&self) -> RetirementWatch {
        self.retired.clone()
    }
}
impl Drop for HdfsVaultReadHold {
    fn drop(&mut self) {
        self.control
            .gate
            .active_leases
            .fetch_sub(1, Ordering::AcqRel);
        self.retired.0.retired.store(true, Ordering::Release);
        let wake = self
            .retired
            .0
            .waiter
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take();
        if let Some(wake) = wake {
            wake.wake();
        }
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
