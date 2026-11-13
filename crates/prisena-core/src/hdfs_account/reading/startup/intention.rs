//! The real Host blocking task starts before an accepted Worker Job exists.
//! Bind/move its same original payment after ACK; never invent correlation or
//! reserve another task at the Reader execution transition.
use super::*;
use crate::connection_registry::hdfs_access::reader_runner::ReaderOriginalTaskRetired;
use crate::hdfs_account::MUTEX_BACKING_BYTES;
use crate::hdfs_reader_startup::SelectedNativeStartupQualification;
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

struct State {
    possible: bool,
    fault: bool,
    payment: Option<Permit>,
    native: Option<NativeReaderRunnerPayment>,
    retired: Option<ReaderOriginalTaskRetired>,
    #[cfg(target_os = "macos")]
    channel_finance_open: bool,
    #[cfg(target_os = "macos")]
    channel_finance_spent: bool,
}
struct Debt {
    state: Option<Mutex<State>>,
    original: OperationAccount,
    control: Option<Permit>,
}
pub(crate) const fn selected_intention_task_layouts() -> [std::alloc::Layout; 3] {
    [
        std::alloc::Layout::new::<Debt>(),
        std::alloc::Layout::new::<State>(),
        std::alloc::Layout::new::<OriginalReaderHostTask>(),
    ]
}
impl Debt {
    fn state(&self) -> MutexGuard<'_, State> {
        match self.state.as_ref().expect("live intention task").lock() {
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
        // AccountArc already freed its shell. Destroy this actual native mutex
        // before the task/control payments or bound RUNNER domain may retire.
        let mut state = match self.state.take().expect("one task mutex").into_inner() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            }
        };
        let known = !state.fault && (!state.possible || state.retired.is_some());
        if !known {
            std::mem::forget(state.payment.take());
            std::mem::forget(state.native.take());
            std::mem::forget(self.control.take());
            return;
        }
        if let Some(native) = state.native.take() {
            match state.retired.take() {
                Some(proof) => {
                    let _ = native.original_task_retired(proof);
                }
                None => {
                    // Binding after a real ACK implies an attempted Host task.
                    // An impossible no-attempt branch cannot invent a refund.
                    std::mem::forget(native);
                    std::mem::forget(self.control.take());
                }
            }
        }
    }
}
pub(crate) struct OriginalReaderHostTask(AccountArc<Debt>);
impl ReadingOperationAccount {
    pub(crate) fn reserve_reader_intention_task(
        &mut self,
        selected: &SelectedNativeStartupQualification,
    ) -> BudgetResult<OriginalReaderHostTask> {
        self.prepay_reader_intention_task(Live {
            bytes: selected.runner_bytes(),
            ipc_bytes: selected.runner_ipc_bytes(),
            tasks: 1,
            queued_operations: 1,
            ..Live::default()
        })
    }
    #[cfg(any(
        test,
        all(feature = "host-test-support", feature = "hdfs-reader-test-barriers")
    ))]
    pub(crate) fn test_reserve_reader_intention_task(
        &mut self,
        bytes: usize,
    ) -> BudgetResult<OriginalReaderHostTask> {
        self.prepay_reader_intention_task(Live {
            bytes,
            tasks: 1,
            queued_operations: 1,
            ..Live::default()
        })
    }
    fn prepay_reader_intention_task(
        &mut self,
        claim: Live,
    ) -> BudgetResult<OriginalReaderHostTask> {
        if self.host_runner_reserved {
            return Err(BudgetFailure::Closed);
        }
        let task = OriginalReaderHostTask::reserve(&self.original, claim)?;
        self.host_runner_reserved = true;
        Ok(task)
    }
}
impl OriginalReaderHostTask {
    /// Same actual task debtor control quote, independent from its Runner hold.
    pub(crate) const fn requested_control_bytes() -> usize {
        std::mem::size_of::<Debt>() + ARC_HEADER_BYTES + MUTEX_BACKING_BYTES
    }

    fn reserve(original: &OperationAccount, claim: Live) -> BudgetResult<Self> {
        if claim.tasks != 1
            || claim.queued_operations != 1
            || claim.bytes == 0
            || claim.readers != 0
            || claim.nn_channels != 0
            || claim.dn_attempts != 0
            || claim.kerberos_bytes != 0
            || claim.retained_bytes != 0
            || claim.directories != 0
            || claim.entries != 0
            || claim.cursors != 0
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        let control = original.reserve_owned(Self::requested_control_bytes())?;
        let payment = original.reserve_live(claim, Reservation::None)?;
        let debt = AccountArc::new(Debt {
            state: Some(Mutex::new(State {
                possible: false,
                fault: false,
                payment: Some(payment),
                native: None,
                retired: None,
                #[cfg(target_os = "macos")]
                channel_finance_open: false,
                #[cfg(target_os = "macos")]
                channel_finance_spent: false,
            })),
            original: original.clone(),
            control: Some(control),
        });
        drop(debt.state());
        Ok(Self(debt))
    }
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    pub(crate) fn begin_reader_test_channel_finance(
        &self,
    ) -> BudgetResult<ReaderTestChannelFinanceScope> {
        self.begin_channel_finance(false)
    }
    /// Only the actual native dispatch invokes this after same-window/open
    /// funding validation and reserving this exact task, before any submit.
    #[cfg(target_os = "macos")]
    pub(crate) fn begin_reader_test_channel_before_attempt(
        &self,
    ) -> BudgetResult<ReaderTestChannelFinanceScope> {
        self.begin_channel_finance(true)
    }
    #[cfg(target_os = "macos")]
    fn begin_channel_finance(
        &self,
        before_attempt: bool,
    ) -> BudgetResult<ReaderTestChannelFinanceScope> {
        self.checkpoint()?;
        let mut state = self.0.state();
        if state.fault
            || state.possible == before_attempt
            || state.payment.is_none()
            || state.retired.is_some()
            || state.channel_finance_open
            || state.channel_finance_spent
        {
            return Err(BudgetFailure::Closed);
        }
        state.channel_finance_open = true;
        state.channel_finance_spent = true;
        Ok(ReaderTestChannelFinanceScope {
            task: self.retain(),
        })
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn within_reader_test_channel_finance<T>(
        &self,
        f: impl FnOnce() -> BudgetResult<T>,
    ) -> BudgetResult<T> {
        let state = self.0.state();
        if state.fault || !state.channel_finance_open || state.retired.is_some() {
            return Err(BudgetFailure::Closed);
        }
        // Scope close cannot race a reserve. The caller's actual runner/Job
        // exclusive gate separately excludes cancellation through construction.
        f()
    }
    pub(crate) fn retain(&self) -> Self {
        Self(self.0.clone())
    }
    /// Exact debt identity, not merely the same operation-account allowance.
    /// Neither a raw owner nor a Weak handle leaves this private wrapper.
    #[cfg(target_os = "macos")]
    pub(crate) fn same_task(&self, other: &Self) -> bool {
        std::ptr::eq(&*self.0, &*other.0)
    }
    pub(crate) fn original(&self) -> &OperationAccount {
        &self.0.original
    }
    pub(crate) fn checkpoint(&self) -> BudgetResult<()> {
        self.0.original.checkpoint()
    }
    pub(crate) fn belongs_to(&self, original: &OperationAccount) -> bool {
        self.0
            .control
            .as_ref()
            .is_some_and(|control| control.belongs_to(original))
    }
    pub(crate) fn deadline(&self) -> Instant {
        self.0.original.deadline()
    }
    pub(crate) fn begin(&self, bytes: usize) -> BudgetResult<()> {
        self.checkpoint()?;
        let mut state = self.0.state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if state.possible || state.retired.is_some() {
            return Err(BudgetFailure::Closed);
        }
        if state
            .payment
            .as_ref()
            .is_none_or(|payment| payment.claim().bytes < bytes)
        {
            return Err(BudgetFailure::Limit);
        }
        state.possible = true;
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn test_has_physical_retirement(&self) -> bool {
        self.0.state().retired.is_some()
    }

    pub(crate) fn physical_retired(&self, proof: ReaderOriginalTaskRetired) -> BudgetResult<()> {
        let mut state = self.0.state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if state.retired.is_some()
            || !self.belongs_to(proof.original())
            || (state.native.is_some() && !proof.joined())
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        // The physical proof is retained until last actual task/control alias
        // and its native mutex/Arc backing are gone. This call refunds nothing.
        state.retired = Some(proof);
        Ok(())
    }
    pub(super) fn transfer<'a>(
        &'a self,
        original: &OperationAccount,
        bytes: usize,
    ) -> BudgetResult<ReaderHostTaskTransfer<'a>> {
        self.checkpoint()?;
        let state = self.0.state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if !self.belongs_to(original)
            || !state.possible
            || state.native.is_some()
            || state.retired.is_some()
            || state
                .payment
                .as_ref()
                .is_none_or(|payment| payment.claim().bytes < bytes)
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        Ok(ReaderHostTaskTransfer { state })
    }
}
pub(crate) struct ReaderHostTaskTransfer<'a> {
    state: MutexGuard<'a, State>,
}
impl ReaderHostTaskTransfer<'_> {
    pub(super) fn take_payment(&mut self) -> Permit {
        self.state
            .payment
            .take()
            .expect("checked original Host task")
    }
    pub(super) fn bind(mut self, debit: ReaderStartupDebit) {
        self.state.native = Some(NativeReaderRunnerPayment::from_original_task(debit));
    }
}

#[cfg(target_os = "macos")]
pub(crate) struct ReaderTestChannelFinanceScope {
    task: OriginalReaderHostTask,
}
#[cfg(target_os = "macos")]
impl Drop for ReaderTestChannelFinanceScope {
    fn drop(&mut self) {
        {
            let mut state = self.task.0.state();
            state.channel_finance_open = false;
            if std::thread::panicking() {
                state.fault = true;
            }
        }
        if std::thread::panicking() {
            self.task.poison_reader_test_native();
        }
    }
}
