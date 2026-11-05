//! Original startup payment, retained through the actual process and any later
//! remote escrow. It proves payment identity only, never that a quote is complete
//! or that a process/Format owner has actually retired.
use super::ReadingOperationAccount;
use crate::hdfs_account::{
    ARC_HEADER_BYTES, AccountArc, BudgetFailure, BudgetResult, Live, OperationAccount, Permit,
    Reservation,
};
use prisena_format_plugin_contract::hdfs_reader::Correlation;
use std::sync::Arc;

mod intention;
mod native;
pub(crate) use intention::selected_intention_task_layouts;
pub(crate) use intention::{OriginalReaderHostTask, ReaderHostTaskTransfer};
pub use native::{
    NativeReaderProcessPayment, NativeReaderRunnerPayment, NativeReaderStartupHold,
    NativeReaderValueSettlement,
};

struct StartupInner {
    original: OperationAccount,
    correlation: Correlation,
    native: Option<native::NativeState>,
    // Last: native state/backing dies before this shared control payment.
    payment: Option<Permit>,
}
impl Drop for StartupInner {
    fn drop(&mut self) {
        if self
            .native
            .take()
            .is_some_and(native::NativeState::retain_unresolved_on_drop)
        {
            // A lost physical owner is no retirement fact. Preserve the actual
            // original shared control hold alongside any unresolved domains.
            std::mem::forget(self.payment.take());
        }
    }
}

/// No public Clone or raw Arc. Native process ownership and final escrow may
/// retain this exact paid account only through the constrained methods here.
pub struct ReaderStartupDebit(AccountArc<StartupInner>);
impl ReaderStartupDebit {
    pub(super) fn is_native(&self) -> bool {
        self.0.native.is_some()
    }
    pub fn claim(&self) -> Live {
        let control = self
            .0
            .payment
            .as_ref()
            .expect("live startup payment")
            .claim();
        match &self.0.native {
            Some(native) => control
                .add(native.claim())
                .expect("bounded original startup claims"),
            None => control,
        }
    }
    pub fn correlation(&self) -> &Correlation {
        &self.0.correlation
    }
    pub(crate) fn matches(&self, account: &OperationAccount, correlation: &Correlation) -> bool {
        self.0.correlation == *correlation
            && self
                .0
                .native
                .as_ref()
                .is_none_or(native::NativeState::binding_live)
            && Arc::ptr_eq(
                self.0
                    .original
                    .0
                    .0
                    .as_ref()
                    .expect("live original startup account"),
                account.0.0.as_ref().expect("live original reading account"),
            )
    }
    pub(super) fn retain(&self) -> Self {
        Self(self.0.clone())
    }
    pub(super) fn bind_escrow(
        &self,
        debits: [Permit; 5],
        format_work: Live,
        producer: Option<super::producer::ProducerWorkTransfer<'_>>,
    ) -> BudgetResult<Option<[Permit; 5]>> {
        if let Some(native) = &self.0.native {
            let producer = producer.map(|producer| {
                (
                    producer,
                    native::NativeReaderValueSettlement::debt_owner(self.retain()),
                )
            });
            native.attach_escrow(&self.0.original, debits, format_work, producer)?;
            Ok(None)
        } else {
            if producer.is_some() {
                return Err(BudgetFailure::InvalidClaim);
            }
            Ok(Some(debits))
        }
    }
}

impl ReadingOperationAccount {
    /// Reserve the selected complete startup quote before creating any thread,
    /// socket, frame or process. This generic accounting entry does not qualify
    /// the supplied requested Layout or hidden platform/runtime costs: only the
    /// native source-bound startup adapter may use it for actual dispatch.
    /// No NN/DN/crypto resource is invented before its later actual admission.
    pub fn reserve_reader_startup(
        &self,
        correlation: Correlation,
        requested_bytes: usize,
        ipc_bytes: usize,
        tasks: usize,
        queued_operations: usize,
    ) -> BudgetResult<ReaderStartupDebit> {
        if requested_bytes == 0 || ipc_bytes == 0 || ipc_bytes > requested_bytes {
            return Err(BudgetFailure::InvalidClaim);
        }
        let bytes = requested_bytes
            .checked_add(std::mem::size_of::<StartupInner>())
            .and_then(|n| n.checked_add(ARC_HEADER_BYTES))
            .and_then(|n| n.checked_add(std::mem::size_of::<ReaderStartupDebit>()))
            .ok_or(BudgetFailure::Limit)?;
        let payment = self.original.reserve_live(
            Live {
                bytes,
                ipc_bytes,
                tasks,
                queued_operations,
                readers: 1,
                ..Live::default()
            },
            Reservation::None,
        )?;
        Ok(ReaderStartupDebit(AccountArc::new(StartupInner {
            original: self.original.clone(),
            correlation,
            native: None,
            payment: Some(payment),
        })))
    }
}
