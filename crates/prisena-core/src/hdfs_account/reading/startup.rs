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

struct StartupInner {
    original: OperationAccount,
    correlation: Correlation,
    payment: Permit,
}

/// No public Clone or raw Arc. Native process ownership and final escrow may
/// retain this exact paid account only through the constrained methods here.
pub struct ReaderStartupDebit(AccountArc<StartupInner>);
impl ReaderStartupDebit {
    pub fn claim(&self) -> Live {
        self.0.payment.claim()
    }
    pub fn correlation(&self) -> &Correlation {
        &self.0.correlation
    }
    pub(super) fn matches(&self, account: &OperationAccount, correlation: &Correlation) -> bool {
        self.0.correlation == *correlation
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
            payment,
        })))
    }
}
