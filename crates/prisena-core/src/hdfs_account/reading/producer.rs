//! The one registered Format producer and its future notification control are
//! paid before Submit. Later readiness/partition moves these exact permits;
//! neither handoff reserves a second task nor claims a physical join.
use super::*;
use crate::hdfs_reader_startup::SelectedNativeStartupQualification;
use prisena_format_plugin_host::{
    ActualFormatWorkerEpochReaped, AuthenticatedNoAcceptedJobRetired,
    AuthenticatedOpenImportWorkRetired,
};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Phase {
    Local,
    PossibleRemote,
    WorkOwned,
    Retired,
}
pub(crate) struct ProducerControlLayouts {
    pub(crate) debtor: std::alloc::Layout,
    pub(crate) state: std::alloc::Layout,
    pub(crate) owner: std::alloc::Layout,
}
pub(crate) const fn selected_producer_layouts() -> ProducerControlLayouts {
    ProducerControlLayouts {
        debtor: std::alloc::Layout::new::<ProducerDebt>(),
        state: std::alloc::Layout::new::<ProducerState>(),
        owner: std::alloc::Layout::new::<OriginalFormatProducer>(),
    }
}
struct ProducerState {
    phase: Phase,
    task: Option<Permit>,
    future_control: Option<Permit>,
    future_worker_control: Option<Permit>,
    native_binding: Option<Correlation>,
    work_debt: Option<NativeReaderValueSettlement>,
    fault: bool,
    supervision_lost: bool,
    epoch_reaped: bool,
}
struct ProducerDebt {
    original: OperationAccount,
    state: Option<std::sync::Mutex<ProducerState>>,
    control: Option<Permit>,
}
impl ProducerDebt {
    fn state(&self) -> std::sync::MutexGuard<'_, ProducerState> {
        match self.state.as_ref().expect("original producer state").lock() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            }
        }
    }
}
impl Drop for ProducerDebt {
    fn drop(&mut self) {
        let mutex = self.state.take().expect("original producer state");
        let mut state = match mutex.into_inner() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            }
        };
        if state.fault || state.supervision_lost || state.phase == Phase::PossibleRemote {
            std::mem::forget(state.task.take());
            std::mem::forget(state.future_control.take());
            std::mem::forget(state.future_worker_control.take());
            std::mem::forget(self.control.take());
        }
    }
}
/// Restricted aliases share the SAME real original debtor. No Clone, raw
/// permit, wire amount, constructor callback or replacement account exists.
pub(crate) struct OriginalFormatProducer(AccountArc<ProducerDebt>);
impl OriginalFormatProducer {
    /// Same actual original debtor control quote; no account or owner created.
    pub(crate) const fn requested_control_bytes() -> usize {
        std::mem::size_of::<ProducerDebt>()
            + ARC_HEADER_BYTES
            + MUTEX_BACKING_BYTES
            + 2 * std::mem::size_of::<Self>()
    }
    pub(crate) const fn task_owner_layout() -> std::alloc::Layout {
        std::alloc::Layout::new::<Self>()
    }

    pub(crate) fn prepared_never_attempted(
        &self,
        proof: &prisena_format_plugin_host::NativeReceiverRetired,
    ) -> BudgetResult<()> {
        if !proof.never_attempted()
            || proof.role() != prisena_format_plugin_host::RetirementRole::OpenImport
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        let mut state = self.0.state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if state.supervision_lost
            || state.native_binding.is_some()
            || !matches!(state.phase, Phase::Local | Phase::PossibleRemote)
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        // The actual private Host proof establishes no FD/request was ever
        // published. This releases unused prepayment, never calls it a join.
        state.phase = Phase::Retired;
        drop(state.task.take());
        Ok(())
    }
    pub(super) fn reserve_inner(
        original: &OperationAccount,
        future: Live,
        worker_bytes: Option<usize>,
    ) -> BudgetResult<Self> {
        if future.bytes == 0
            || future.ipc_bytes > future.bytes
            || future.queued_operations != 1
            || future.tasks != 0
            || future.readers != 0
            || future.nn_channels != 0
            || future.dn_attempts != 0
            || future.kerberos_bytes != 0
            || future.retained_bytes != 0
            || future.directories != 0
            || future.entries != 0
            || future.cursors != 0
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        let control = original.reserve_owned(Self::requested_control_bytes())?;
        let task = original.reserve_task(std::mem::size_of::<Self>())?;
        let future_control =
            original.reserve_live(future, crate::hdfs_account::Reservation::None)?;
        let future_worker_control = worker_bytes
            .map(|bytes| {
                if bytes == 0 {
                    return Err(BudgetFailure::InvalidClaim);
                }
                // The independently selected future Worker sender has its own
                // original permit. It must outlive the Import producer's join.
                original.reserve_ipc_owned(bytes)
            })
            .transpose()?;
        let debt = AccountArc::new(ProducerDebt {
            original: original.clone(),
            state: Some(std::sync::Mutex::new(ProducerState {
                phase: Phase::Local,
                task: Some(task),
                future_control: Some(future_control),
                future_worker_control,
                native_binding: None,
                work_debt: None,
                fault: false,
                supervision_lost: false,
                epoch_reaped: false,
            })),
            control: Some(control),
        });
        drop(debt.state());
        Ok(Self(debt))
    }
    pub(crate) fn retain(&self) -> Self {
        Self(self.0.clone())
    }
    #[cfg(test)]
    pub(in crate::hdfs_account::reading) fn test_control_transfer<'a>(
        &'a self,
        original: &OperationAccount,
        bytes: usize,
        ipc_bytes: usize,
    ) -> BudgetResult<ProducerControlTransfer<'a>> {
        self.control_transfer_inner(original, bytes, ipc_bytes)
    }
    #[cfg(test)]
    pub(in crate::hdfs_account::reading) fn test_record_retired(&self) -> BudgetResult<()> {
        self.record_retired()
    }
    pub(crate) fn unresolved(&self) {
        self.0.state().supervision_lost = true;
    }
    pub(crate) fn dispatch_possible(&self) -> BudgetResult<()> {
        self.0.original.checkpoint()?;
        let mut state = self.0.state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if state.supervision_lost {
            return Err(BudgetFailure::Closed);
        }
        if state.phase != Phase::Local {
            return Err(BudgetFailure::Closed);
        }
        state.phase = Phase::PossibleRemote;
        Ok(())
    }
    /// The owning Core subscription first matches this opaque original fact to
    /// its Source/epoch/job/pregrant. It records actual joined OR actually
    /// destroyed never-registered work; this is not an ACK/readiness conversion.
    pub(crate) fn retired_after_import(
        &self,
        _proof: AuthenticatedOpenImportWorkRetired,
    ) -> BudgetResult<()> {
        self.record_retired()
    }
    pub(crate) fn retired_after_no_accepted(
        &self,
        _proof: AuthenticatedNoAcceptedJobRetired,
    ) -> BudgetResult<()> {
        self.record_retired()
    }
    pub(crate) fn retired_after_epoch(
        &self,
        _proof: ActualFormatWorkerEpochReaped,
    ) -> BudgetResult<()> {
        self.record_epoch_retired()
    }
    fn record_epoch_retired(&self) -> BudgetResult<()> {
        let mut state = self.0.state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if state.phase == Phase::Local || state.epoch_reaped {
            return Err(BudgetFailure::Closed);
        }
        if state.phase != Phase::Retired
            && let Some(work) = &state.work_debt
        {
            work.record_import_work_retired()?;
        }
        drop(state.task.take());
        state.phase = Phase::Retired;
        state.supervision_lost = false;
        state.epoch_reaped = true;
        Ok(())
    }
    fn record_retired(&self) -> BudgetResult<()> {
        let mut state = self.0.state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if state.supervision_lost {
            return Err(BudgetFailure::Closed);
        }
        match state.phase {
            Phase::PossibleRemote => {
                state.phase = Phase::Retired;
                drop(state.task.take());
                // A never-partitioned producer never constructed Format
                // notification control. Its independently reserved future
                // capacity remains until Import receiver retirement.
            }
            Phase::WorkOwned => {
                if let Some(work) = &state.work_debt {
                    work.record_import_work_retired()?;
                }
                state.phase = Phase::Retired;
            }
            _ => return Err(BudgetFailure::Closed),
        }
        Ok(())
    }
    pub(super) fn work_transfer<'a>(
        &'a self,
        original: &OperationAccount,
        correlation: &Correlation,
    ) -> BudgetResult<ProducerWorkTransfer<'a>> {
        original.checkpoint()?;
        let state = self.0.state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if state.supervision_lost {
            return Err(BudgetFailure::Closed);
        }
        if state.phase != Phase::PossibleRemote
            || state.native_binding.as_ref() != Some(correlation)
            || state
                .task
                .as_ref()
                .is_none_or(|task| !task.belongs_to(original) || task.claim().tasks != 1)
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        Ok(ProducerWorkTransfer { state })
    }
    pub(super) fn control_transfer<'a>(
        &'a self,
        original: &OperationAccount,
        selected: &SelectedNativeStartupQualification,
    ) -> BudgetResult<ProducerControlTransfer<'a>> {
        let transfer = self.control_transfer_inner(
            original,
            selected.settlement_bytes(),
            selected.settlement_ipc_bytes(),
        )?;
        if transfer
            .state
            .future_worker_control
            .as_ref()
            .is_none_or(|control| {
                !control.belongs_to(original)
                    || control.claim().bytes < selected.worker_format_retirement_bytes()
                    || control.claim().ipc_bytes < selected.worker_format_retirement_bytes()
            })
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        Ok(transfer)
    }
    fn control_transfer_inner<'a>(
        &'a self,
        original: &OperationAccount,
        bytes: usize,
        ipc_bytes: usize,
    ) -> BudgetResult<ProducerControlTransfer<'a>> {
        original.checkpoint()?;
        let state = self.0.state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if state.supervision_lost {
            return Err(BudgetFailure::Closed);
        }
        if state.phase != Phase::PossibleRemote
            || state.native_binding.is_some()
            || state.future_control.as_ref().is_none_or(|control| {
                let claim = control.claim();
                !control.belongs_to(original)
                    || claim.bytes < bytes
                    || claim.ipc_bytes < ipc_bytes
                    || claim.queued_operations != 1
            })
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        Ok(ProducerControlTransfer { state })
    }
}
pub(super) struct ProducerWorkTransfer<'a> {
    state: std::sync::MutexGuard<'a, ProducerState>,
}
impl ProducerWorkTransfer<'_> {
    pub(super) fn commit_with_owner(mut self, work: NativeReaderValueSettlement) -> Permit {
        self.state.work_debt = Some(work);
        self.state.phase = Phase::WorkOwned;
        self.state
            .task
            .take()
            .expect("validated same original producer task")
    }
    #[cfg(test)]
    pub(super) fn commit(mut self) -> Permit {
        self.state.phase = Phase::WorkOwned;
        self.state
            .task
            .take()
            .expect("validated same original producer task")
    }
}
pub(super) struct ProducerControlTransfer<'a> {
    state: std::sync::MutexGuard<'a, ProducerState>,
}
pub(super) struct ProducerControl {
    pub(super) host: Permit,
    pub(super) worker: Option<Permit>,
}
impl ProducerControlTransfer<'_> {
    pub(super) fn commit(mut self, correlation: Correlation) -> ProducerControl {
        self.state.native_binding = Some(correlation);
        ProducerControl {
            host: self
                .state
                .future_control
                .take()
                .expect("validated same original future Format control"),
            worker: self.state.future_worker_control.take(),
        }
    }
}

#[cfg(test)]
mod tests;
