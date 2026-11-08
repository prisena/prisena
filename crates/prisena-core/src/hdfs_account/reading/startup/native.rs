//! Native startup composition over the original reading account. The actual
//! intention runner transfers its prepaid task and controls into these holds.
//! Complete selected-platform qualification still has no positive constructor.
//! Split real payments so late Format values cannot retain the four Reader slots.
use super::{
    OriginalReaderHostTask, ReaderHostTaskTransfer, ReaderStartupDebit, ReadingOperationAccount,
    StartupInner,
};
use crate::connection_registry::hdfs_access::reader_runner::{
    ReaderRunnerJoined, ReaderRunnerUnsubmitted,
};
use crate::hdfs_account::reading::producer::{
    OriginalFormatProducer, ProducerControlTransfer, ProducerWorkTransfer,
};
use crate::hdfs_account::{
    AGGREGATE_LIMITS, ARC_HEADER_BYTES, AccountArc, BudgetFailure, BudgetResult, Live,
    MUTEX_BACKING_BYTES, OPERATION_LIMITS, OperationAccount, Permit, lock,
};
use crate::hdfs_reader_startup::SelectedNativeStartupQualification;
use prisena_format_plugin_contract::hdfs_reader::Correlation;
use prisena_format_plugin_host::hdfs_reader_startup::{
    AuthenticatedReaderFormatEpochReaped, AuthenticatedReaderValuesReleased,
    AuthenticatedReaderWorkRetired, ReaderProcessReaped, ReaderSettlementControlRetired,
    ReaderStartupLocalRetired,
};
use std::sync::{Mutex, MutexGuard};

const PROCESS: usize = 0;
const RUNNER: usize = 1;
const WORK: usize = 2;
const VALUES: usize = 3;
const SETTLEMENT_CONTROL: usize = 4;
const STARTUP_SETTLEMENT: usize = 2;
struct Domain {
    attempted: bool,
    retired: bool,
    // Startup plus up to two original escrow domains; fixed inline slots.
    payments: [Option<Permit>; 3],
}
impl Domain {
    fn begin(&mut self) -> BudgetResult<()> {
        if self.attempted || self.retired || self.payments.iter().all(Option::is_none) {
            return Err(BudgetFailure::Closed);
        }
        self.attempted = true;
        Ok(())
    }
    fn retire(&mut self) -> BudgetResult<()> {
        if !self.attempted || self.retired {
            return Err(BudgetFailure::Closed);
        }
        self.retired = true;
        self.drop_payments();
        Ok(())
    }
    fn retire_unused(&mut self) -> BudgetResult<()> {
        if self.attempted || self.retired {
            return Err(BudgetFailure::Closed);
        }
        self.retired = true;
        self.drop_payments();
        Ok(())
    }
    fn unresolved(&self) -> bool {
        self.attempted && !self.retired
    }
    fn drop_payments(&mut self) {
        for payment in &mut self.payments {
            drop(payment.take());
        }
    }
}
struct State {
    domains: [Domain; 5],
    fault: bool,
    format_epoch_reaped: bool,
    // Only a sealed actual node/token/control physical-retirement path sets
    // this affine fact. It is neither an FD-close guess nor a budget/owner.
    physical_control_retired: bool,
    escrow_control: Option<Permit>,
}
impl State {
    /// Native proof arrival and actual Process/Work/Values can race. Retain
    /// the SAME original six-end capacity/control invoice until their physical
    /// intersection. Every fact transition calls here, so no polling is needed.
    fn settle_physical_intersection(&mut self) -> BudgetResult<()> {
        if self.fault {
            return Err(BudgetFailure::Accounting);
        }
        if self.domains[SETTLEMENT_CONTROL].retired
            || ![PROCESS, WORK, VALUES]
                .into_iter()
                .all(|index| self.domains[index].retired)
        {
            return Ok(());
        }
        if self.domains[SETTLEMENT_CONTROL].attempted {
            if self.physical_control_retired {
                self.domains[SETTLEMENT_CONTROL].retire()?;
            }
        } else if self.domains[RUNNER].retired {
            // This same actual runner joined/unsubmitted after never entering
            // begin_receiver, which burns before the boxed receiver and any endpoint dispatch.
            self.domains[SETTLEMENT_CONTROL].retire_unused()?;
        }
        Ok(())
    }
    fn after_runner_retired(&mut self) -> BudgetResult<()> {
        for index in [PROCESS, WORK, VALUES] {
            if !self.domains[index].attempted && !self.domains[index].retired {
                self.domains[index].retire_unused()?;
            }
        }
        self.settle_physical_intersection()
    }
}
pub(super) struct NativeState(Mutex<State>);
impl NativeState {
    fn state(&self) -> MutexGuard<'_, State> {
        match self.0.lock() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            }
        }
    }
    pub(super) fn binding_live(&self) -> bool {
        let state = self.state();
        !state.fault
            && !state.domains[PROCESS].retired
            && state.domains[PROCESS].payments[0].is_some()
    }
    pub(super) fn claim(&self) -> Live {
        let state = self.state();
        state
            .domains
            .iter()
            .flat_map(|v| v.payments.iter())
            .filter_map(Option::as_ref)
            .chain(state.escrow_control.iter())
            .fold(Live::default(), |sum, p| {
                sum.add(p.claim()).expect("bounded startup domains")
            })
    }
    pub(super) fn attach_escrow(
        &self,
        original: &crate::hdfs_account::OperationAccount,
        debits: [Permit; 5],
        format_work: Live,
        producer: Option<(ProducerWorkTransfer<'_>, NativeReaderValueSettlement)>,
    ) -> BudgetResult<()> {
        if debits.iter().any(|payment| !payment.belongs_to(original)) {
            return Err(BudgetFailure::InvalidClaim);
        }
        let mut state = self.state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if !state.domains[PROCESS].unresolved()
            || !state.domains[RUNNER].unresolved()
            || state.domains[VALUES].attempted
            || state.domains[WORK].attempted
            || state.escrow_control.is_some()
        {
            return Err(BudgetFailure::Closed);
        }
        let [crypto, reader, format, quarantine, control] = debits;
        let format_claim = format.claim();
        if format_work.tasks != format_claim.tasks
            || format_work.queued_operations != format_claim.queued_operations
            || format_work.readers != 0
            || format_work.nn_channels != 0
            || format_work.dn_attempts != 0
            || format_work.kerberos_bytes != 0
            || format_work.retained_bytes != 0
            || format_work.directories != 0
            || format_work.entries != 0
            || format_work.cursors != 0
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        let (work, values) = format
            .split_native_format(format_work)
            .map_err(|(error, _original)| error)?;
        // Only after every fallible check/split: move the already-paid task
        // into this WORK owner. It stays live; this transition is not a join.
        let producer_task = producer.map(|(producer, owner)| producer.commit_with_owner(owner));
        let producer_possible = producer_task.is_some();
        state.domains[PROCESS].payments[1] = Some(crypto);
        state.domains[PROCESS].payments[2] = Some(reader);
        state.domains[WORK].payments[0] = Some(work);
        state.domains[WORK].payments[1] = producer_task;
        state.domains[WORK].attempted = producer_possible;
        state.domains[VALUES].payments[0] = Some(values);
        state.domains[VALUES].payments[1] = Some(quarantine);
        state.escrow_control = Some(control);
        Ok(())
    }
    /// AccountArc frees its actual Arc backing before dropping StartupInner.
    /// Destroy this native mutex before shared control payment. Only actual
    /// unresolved or faulted domains survive as their original held Permits.
    pub(super) fn retain_unresolved_on_drop(self) -> bool {
        let mut state = match self.0.into_inner() {
            Ok(state) => state,
            Err(poison) => {
                let mut state = poison.into_inner();
                state.fault = true;
                state
            }
        };
        let mut retained = state.fault;
        for domain in &mut state.domains {
            if state.fault || domain.unresolved() {
                retained = true;
                for payment in &mut domain.payments {
                    std::mem::forget(payment.take());
                }
            }
        }
        if retained {
            std::mem::forget(state.escrow_control.take());
        }
        retained
    }
}

/// Real original holds only. This owns no Source/Job/TaskContext or native IO.
/// Its qualification input is still unconstructible in production. No Budget
/// or external byte values enter this constructor as payment authority.
#[must_use = "retain the original startup until all real owner transitions complete"]
pub struct NativeReaderStartupHold {
    debit: ReaderStartupDebit,
}
impl ReadingOperationAccount {
    #[cfg(test)]
    pub(crate) fn test_native_intention_hold(
        &self,
        correlation: Correlation,
        host: &OriginalReaderHostTask,
        runner_bytes: usize,
    ) -> BudgetResult<NativeReaderStartupHold> {
        // Accounting only: no actual Job/ACK or successful qualification.
        // The runner test supplies a genuinely started/joined Host task.
        let runner = host.transfer(&self.original, runner_bytes)?;
        self.reserve_native_domains_kind(
            correlation,
            [
                Live {
                    bytes: 1024,
                    readers: 1,
                    ..Live::default()
                },
                Live {
                    bytes: runner_bytes,
                    tasks: 1,
                    queued_operations: 1,
                    ..Live::default()
                },
                Live {
                    bytes: 1024,
                    queued_operations: 1,
                    ..Live::default()
                },
            ],
            None,
            Some(runner),
        )
    }
    pub(crate) fn reserve_native_reader_startup_from_intention(
        &self,
        correlation: Correlation,
        selected: &SelectedNativeStartupQualification,
        producer: &OriginalFormatProducer,
        host: &OriginalReaderHostTask,
    ) -> BudgetResult<NativeReaderStartupHold> {
        let prepaid = producer.control_transfer(&self.original, selected)?;
        if selected.process_payment_layout()
            != std::alloc::Layout::new::<NativeReaderProcessPayment>()
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        let claims = [
            Live {
                bytes: selected.process_bytes(),
                ipc_bytes: selected.process_ipc_bytes(),
                readers: 1,
                ..Live::default()
            },
            Live {
                bytes: selected.runner_bytes(),
                ipc_bytes: selected.runner_ipc_bytes(),
                tasks: 1,
                queued_operations: 1,
                ..Live::default()
            },
            Live {
                bytes: selected.settlement_bytes(),
                ipc_bytes: selected.settlement_ipc_bytes(),
                queued_operations: 1,
                ..Live::default()
            },
        ];
        let runner = host.transfer(&self.original, selected.runner_bytes())?;
        self.reserve_native_domains_kind(correlation, claims, Some(prepaid), Some(runner))
    }

    // Private accounting seam; no external amount can create selected startup
    // qualification. Unit tests exercise payment/retirement without dispatch.
    #[cfg(test)]
    fn reserve_native_domains(
        &self,
        correlation: Correlation,
        domains: [Live; 3],
    ) -> BudgetResult<NativeReaderStartupHold> {
        self.reserve_native_domains_prepaid(correlation, domains, None)
    }
    #[cfg(test)]
    fn reserve_native_domains_prepaid(
        &self,
        correlation: Correlation,
        domains: [Live; 3],
        prepaid: Option<ProducerControlTransfer<'_>>,
    ) -> BudgetResult<NativeReaderStartupHold> {
        self.reserve_native_domains_kind(correlation, domains, prepaid, None)
    }
    fn reserve_native_domains_kind(
        &self,
        correlation: Correlation,
        domains: [Live; 3],
        prepaid: Option<ProducerControlTransfer<'_>>,
        mut runner: Option<ReaderHostTaskTransfer<'_>>,
    ) -> BudgetResult<NativeReaderStartupHold> {
        self.frozen.checkpoint()?;
        if self.original.0.root.is_some()
            || correlation.connection_revision == 0
            || [
                correlation.launch_nonce,
                correlation.reader_epoch,
                correlation.format_worker_epoch,
                correlation.format_worker_readiness,
                correlation.job,
                correlation.connection,
                correlation.binding,
                correlation.source,
                correlation.source_readiness,
                correlation.witness_fingerprint,
                correlation.credential_generation,
                correlation.funding_partition,
            ]
            .contains(&[0; 32])
            || domains.iter().any(|c| {
                c.bytes == 0
                    || c.ipc_bytes > c.bytes
                    || c.kerberos_bytes != 0
                    || c.retained_bytes != 0
                    || c.nn_channels != 0
                    || c.dn_attempts != 0
                    || c.directories != 0
                    || c.entries != 0
                    || c.cursors != 0
            })
            || domains[PROCESS].readers != 1
            || domains[PROCESS].tasks != 0
            || domains[PROCESS].queued_operations != 0
            || domains[RUNNER].tasks != 1
            || domains[RUNNER].readers != 0
            || domains[RUNNER].queued_operations != 1
            || domains[STARTUP_SETTLEMENT].queued_operations != 1
            || domains[STARTUP_SETTLEMENT].readers != 0
            || domains[STARTUP_SETTLEMENT].tasks != 0
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        let control = NativeReaderStartupHold::requested_control_bytes()?;
        let mut claims = [
            domains[PROCESS],
            if runner.is_some() {
                Live::default()
            } else {
                domains[RUNNER]
            },
            if prepaid.is_some() {
                Live::default()
            } else {
                domains[STARTUP_SETTLEMENT]
            },
            Live {
                bytes: control,
                ..Live::default()
            },
        ];
        for claim in &mut claims {
            if *claim == Live::default() {
                continue;
            }
            claim.bytes = claim
                .bytes
                .checked_add(std::mem::size_of::<Permit>())
                .ok_or(BudgetFailure::Limit)?;
        }
        let total = claims.iter().try_fold(Live::default(), |sum, claim| {
            sum.add(*claim).ok_or(BudgetFailure::Limit)
        })?;
        let mut aggregate = lock(&self.original.0.aggregate.state);
        let mut operation = lock(&self.original.0.state);
        self.original.check_state(&operation)?;
        if aggregate.fault {
            return Err(BudgetFailure::Accounting);
        }
        let transport = operation
            .reading_transport
            .ok_or(BudgetFailure::InvalidClaim)?
            .with_native_startup()?;
        if operation.live.readers != 0 {
            return Err(BudgetFailure::InvalidClaim);
        }
        let aggregate_next = aggregate
            .live
            .add(total)
            .filter(|v| v.fits(AGGREGATE_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        let operation_next = operation
            .live
            .add(total)
            .filter(|v| v.fits(OPERATION_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        aggregate.live = aggregate_next;
        aggregate.peak = aggregate.peak.maximum(aggregate_next);
        operation.live = operation_next;
        operation.peak = operation.peak.maximum(operation_next);
        operation.reading_transport = Some(transport);
        drop(operation);
        drop(aggregate);
        let mut payments = claims.map(|claim| {
            (claim != Live::default()).then(|| Permit {
                operation: self.original.clone(),
                claim,
                nn_unreserved: 0,
            })
        });
        let worker_control = prepaid.and_then(|prepaid| {
            let control = prepaid.commit(correlation);
            payments[STARTUP_SETTLEMENT] = Some(control.host);
            control.worker
        });
        let runner_attempted = runner.is_some();
        if let Some(runner) = &mut runner {
            payments[RUNNER] = Some(runner.take_payment());
        }
        let [process, runner_payment, settlement, control] = payments;
        let mut domains = [process, runner_payment, None, None, settlement].map(|payment| Domain {
            attempted: false,
            retired: false,
            payments: [payment, None, None],
        });
        domains[RUNNER].attempted = runner_attempted;
        domains[SETTLEMENT_CONTROL].payments[1] = worker_control;
        let native = NativeState(Mutex::new(State {
            domains,
            fault: false,
            format_epoch_reaped: false,
            physical_control_retired: false,
            escrow_control: None,
        }));
        drop(native.state());
        let debit = ReaderStartupDebit(AccountArc::new(StartupInner {
            original: self.original.clone(),
            correlation,
            native: Some(native),
            payment: control,
        }));
        if let Some(runner) = runner {
            runner.bind(debit.retain());
        }
        Ok(NativeReaderStartupHold { debit })
    }
}

impl NativeReaderStartupHold {
    /// Same actual startup controller quote, no account/Scope constructor.
    pub(crate) fn requested_control_bytes() -> BudgetResult<usize> {
        std::mem::size_of::<StartupInner>()
            .checked_add(ARC_HEADER_BYTES)
            .and_then(|v| v.checked_add(MUTEX_BACKING_BYTES))
            .and_then(|v| v.checked_add(std::mem::size_of::<NativeReaderStartupHold>()))
            .and_then(|v| v.checked_add(std::mem::size_of::<NativeReaderProcessPayment>()))
            .and_then(|v| v.checked_add(std::mem::size_of::<NativeReaderRunnerPayment>()))
            .and_then(|v| v.checked_add(std::mem::size_of::<NativeReaderValueSettlement>()))
            .ok_or(BudgetFailure::Limit)
    }

    pub fn debit(&self) -> &ReaderStartupDebit {
        &self.debit
    }
    /// Native factory only: inspect this exact original runner share BEFORE
    /// constructing any capture/Box/queue or burning its one submission.
    pub(crate) fn check_runner_layout(
        &self,
        correlation: &Correlation,
        bytes: usize,
    ) -> BudgetResult<()> {
        self.debit.0.original.checkpoint()?;
        if self.debit.correlation() != correlation {
            return Err(BudgetFailure::InvalidClaim);
        }
        let state = self.native().state();
        let runner = &state.domains[RUNNER];
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if runner.attempted || runner.retired {
            return Err(BudgetFailure::Closed);
        }
        let claim = runner.payments[0]
            .as_ref()
            .ok_or(BudgetFailure::Closed)?
            .claim();
        if claim
            .bytes
            .checked_sub(std::mem::size_of::<Permit>())
            .is_none_or(|available| available < bytes)
            || claim.tasks != 1
            || claim.queued_operations != 1
        {
            return Err(BudgetFailure::Limit);
        }
        Ok(())
    }
    /// Burn BEFORE the actual blocking runner may start. The returned payment
    /// must accompany its real sole JoinHandle, not a canceled async requester.
    pub fn begin_runner(&self) -> BudgetResult<NativeReaderRunnerPayment> {
        self.debit.0.original.checkpoint()?;
        let native = self.native();
        let mut state = native.state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        state.domains[RUNNER].begin()?;
        Ok(NativeReaderRunnerPayment {
            debit: self.debit.retain(),
        })
    }
    /// Called by the actual startup adapter before any startup FD/process work.
    /// Native StartupLocalRetired distinguishes failed pre-spawn from real reap.
    pub fn begin_process(&self) -> BudgetResult<NativeReaderProcessPayment> {
        self.debit.0.original.checkpoint()?;
        let mut state = self.native().state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if !state.domains[RUNNER].unresolved() {
            return Err(BudgetFailure::Closed);
        }
        state.domains[PROCESS].begin()?;
        Ok(NativeReaderProcessPayment {
            debit: self.debit.retain(),
        })
    }
    /// Burn before any Format grant/range/pending-right delivery can leave a
    /// remote owner. It pays its
    /// own original queue slot, and keeps no Reader count or source/task context.
    pub fn begin_values_delivery(&self) -> BudgetResult<NativeReaderValueSettlement> {
        self.debit.0.original.checkpoint()?;
        let mut state = self.native().state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if !state.domains[RUNNER].unresolved()
            || !state.domains[PROCESS].unresolved()
            || state.escrow_control.is_none()
        {
            return Err(BudgetFailure::Closed);
        }
        // One attempted export creates independent work, late-value and local
        // receiver obligations. Validate all three before burning any of them.
        if [WORK, VALUES, SETTLEMENT_CONTROL].into_iter().any(|index| {
            let domain = &state.domains[index];
            (domain.attempted && !(index == WORK && domain.payments[1].is_some()))
                || domain.retired
                || domain.payments.iter().all(Option::is_none)
        }) {
            return Err(BudgetFailure::Closed);
        }
        for index in [WORK, VALUES, SETTLEMENT_CONTROL] {
            state.domains[index].attempted = true;
        }
        Ok(NativeReaderValueSettlement {
            debit: self.debit.retain(),
        })
    }
    /// Prepare the original receiver owner before allocation. This does not
    /// authorize or mark a possible range/partition dispatch.
    pub(crate) fn prepare_values_settlement(&self) -> BudgetResult<NativeReaderValueSettlement> {
        self.debit.0.original.checkpoint()?;
        let state = self.native().state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if !state.domains[PROCESS].unresolved()
            || !state.domains[RUNNER].unresolved()
            || state.escrow_control.is_none()
            || [WORK, VALUES, SETTLEMENT_CONTROL].into_iter().any(|index| {
                state.domains[index].retired
                    || state.domains[index].payments.iter().all(Option::is_none)
            })
            || state.domains[VALUES].attempted
            || state.domains[SETTLEMENT_CONTROL].attempted
        {
            return Err(BudgetFailure::Closed);
        }
        Ok(NativeReaderValueSettlement {
            debit: self.debit.retain(),
        })
    }
    /// The actual native receiver is installed. Burn possible payload/value
    /// delivery before the typed supply method can send RPC, partition or FD.
    pub(crate) fn format_dispatch_possible(&self) -> BudgetResult<()> {
        self.debit.0.original.checkpoint()?;
        let mut state = self.native().state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if !state.domains[PROCESS].unresolved()
            || !state.domains[RUNNER].unresolved()
            || !state.domains[SETTLEMENT_CONTROL].unresolved()
            || state.domains[WORK].retired
            || state.domains[VALUES].attempted
            || state.domains[VALUES].retired
            || state.domains[VALUES].payments.iter().all(Option::is_none)
        {
            return Err(BudgetFailure::Closed);
        }
        state.domains[WORK].attempted = true;
        state.domains[VALUES].attempted = true;
        Ok(())
    }
    pub fn process_reaped(&self, proof: ReaderProcessReaped) -> BudgetResult<()> {
        self.retire(PROCESS, proof.correlation())
    }
    pub fn startup_local_retired(&self, proof: ReaderStartupLocalRetired) -> BudgetResult<()> {
        self.retire(PROCESS, proof.correlation())
    }
    fn native(&self) -> &NativeState {
        self.debit.0.native.as_ref().expect("native startup")
    }
    fn retire(&self, domain: usize, correlation: &Correlation) -> BudgetResult<()> {
        retire(&self.debit, domain, correlation)
    }
    #[cfg(test)]
    pub(crate) fn test_alias(&self) -> Self {
        Self {
            debit: self.debit.retain(),
        }
    }
    #[cfg(test)]
    pub(crate) fn test_observed_process_retired(&self) {
        let mut state = self.native().state();
        state.domains[PROCESS]
            .begin()
            .expect("test process attempt");
        state.domains[PROCESS]
            .retire()
            .expect("simulated already-verified process fact");
    }
}

#[cfg(test)]
impl ReadingOperationAccount {
    /// Pure original-ledger fixture, not a native qualification or source grant.
    pub(crate) fn test_native_runner_hold(
        &self,
        correlation: Correlation,
        bytes: usize,
    ) -> BudgetResult<NativeReaderStartupHold> {
        self.reserve_native_domains(
            correlation,
            [
                Live {
                    bytes: 8192,
                    ipc_bytes: 4096,
                    readers: 1,
                    ..Live::default()
                },
                Live {
                    bytes,
                    tasks: 1,
                    queued_operations: 1,
                    ..Live::default()
                },
                Live {
                    bytes: 4096,
                    ipc_bytes: 1024,
                    queued_operations: 1,
                    ..Live::default()
                },
            ],
        )
    }
}

fn retire(
    debit: &ReaderStartupDebit,
    domain: usize,
    correlation: &Correlation,
) -> BudgetResult<()> {
    if debit.correlation() != correlation {
        return Err(BudgetFailure::InvalidClaim);
    }
    let mut state = debit.0.native.as_ref().expect("native startup").state();
    if state.fault {
        return Err(BudgetFailure::Accounting);
    }
    // Cleanup remains possible after cancellation/deadline. No new admission,
    // read, credential, budget assignment or publication follows this proof.
    state.domains[domain].retire()?;
    if domain == RUNNER {
        state.after_runner_retired()
    } else {
        state.settle_physical_intersection()
    }
}

/// Process guard alias to the original state. Drop never claims actual reap.
pub struct NativeReaderProcessPayment {
    debit: ReaderStartupDebit,
}
impl NativeReaderProcessPayment {
    pub fn correlation(&self) -> &Correlation {
        self.debit.correlation()
    }
}
/// The actual sole runner waiter keeps this until join and backing retirement.
pub struct NativeReaderRunnerPayment {
    debit: ReaderStartupDebit,
}
impl NativeReaderRunnerPayment {
    pub(super) fn from_original_task(debit: ReaderStartupDebit) -> Self {
        Self { debit }
    }
    pub(super) fn original_task_retired(
        self,
        proof: crate::connection_registry::hdfs_access::reader_runner::ReaderOriginalTaskRetired,
    ) -> BudgetResult<()> {
        if !proof.joined() {
            return Err(BudgetFailure::InvalidClaim);
        }
        let mut state = self
            .debit
            .0
            .native
            .as_ref()
            .expect("native startup")
            .state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        let runner = &mut state.domains[RUNNER];
        if !runner.payments.iter().any(Option::is_some)
            || runner
                .payments
                .iter()
                .flatten()
                .any(|payment| !payment.belongs_to(proof.original()))
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        // Cleanup authenticates the original RUNNER debtor, independently of
        // PROCESS liveness: its physical reap normally precedes this task join.
        runner.retire()?;
        state.after_runner_retired()
    }
    pub(crate) fn belongs_to(&self, original: &OperationAccount) -> bool {
        self.debit.matches(original, self.debit.correlation())
    }
    pub(crate) fn correlation(&self) -> &Correlation {
        self.debit.correlation()
    }
    pub(crate) fn checkpoint(&self) -> BudgetResult<()> {
        self.debit.0.original.checkpoint()
    }
    pub(crate) fn deadline(&self) -> std::time::Instant {
        self.debit.0.original.deadline()
    }
    pub(crate) fn joined(self, proof: ReaderRunnerJoined) -> BudgetResult<()> {
        retire(&self.debit, RUNNER, proof.correlation())
    }
    pub(crate) fn unsubmitted(self, proof: ReaderRunnerUnsubmitted) -> BudgetResult<()> {
        // This is a source-proven no-submit cleanup, explicitly not a join.
        retire(&self.debit, RUNNER, proof.correlation())
    }
}
/// Only immutable correlation and original payment; no Source/Job/TaskContext.
/// WORK retires only from its authenticated execution join; VALUES can outlive
/// it with zero Reader/task/queue slots. The separate local settlement-control
/// domain keeps its original queue until the actual receiver storage retires.
#[derive(Clone, Copy)]
enum LocalUnusedReceiver {
    Uninstalled,
    NeverSupplied,
}
pub struct NativeReaderValueSettlement {
    debit: ReaderStartupDebit,
}
impl NativeReaderValueSettlement {
    pub(super) fn debt_owner(debit: ReaderStartupDebit) -> Self {
        Self { debit }
    }
    pub(in crate::hdfs_account::reading) fn record_import_work_retired(&self) -> BudgetResult<()> {
        self.record_actual_work_join()
    }
    fn record_actual_work_join(&self) -> BudgetResult<()> {
        let mut state = self
            .debit
            .0
            .native
            .as_ref()
            .expect("native startup")
            .state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if state.domains[WORK].retired {
            return Ok(());
        }
        state.domains[WORK].retire()?;
        state.settle_physical_intersection()
    }
    /// Read-only identity of this actual original debtor. Neither this view
    /// nor a matching tuple constructs another settlement or credit.
    pub(crate) fn correlation(&self) -> &Correlation {
        self.debit.correlation()
    }
    /// Same original debt only. Native node construction can validate its
    /// fallible fixed binding before marking this receiver physically live.
    pub(crate) fn retain_for_receiver(&self) -> Self {
        Self {
            debit: self.debit.retain(),
        }
    }
    pub(crate) fn belongs_to(&self, original: &OperationAccount) -> bool {
        self.debit.matches(original, self.debit.correlation())
    }
    /// Protect the actual original future-control debit before constructing
    /// Node/keeper/native Weak backing. This is not a second reservation.
    pub(crate) fn begin_receiver(&self, bytes: usize, ipc_bytes: usize) -> BudgetResult<()> {
        self.debit.0.original.checkpoint()?;
        let mut state = self
            .debit
            .0
            .native
            .as_ref()
            .expect("native startup")
            .state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        let domain = &mut state.domains[SETTLEMENT_CONTROL];
        let claim = domain.payments[0]
            .as_ref()
            .ok_or(BudgetFailure::Closed)?
            .claim();
        if claim
            .bytes
            .checked_sub(std::mem::size_of::<Permit>())
            .is_none_or(|available| available < bytes)
            || claim.ipc_bytes < ipc_bytes
            || claim.queued_operations != 1
        {
            return Err(BudgetFailure::Limit);
        }
        domain.begin()
    }
    pub fn released(&self, proof: AuthenticatedReaderValuesReleased) -> BudgetResult<()> {
        retire(&self.debit, VALUES, proof.correlation())
    }
    pub fn work_retired(&self, proof: AuthenticatedReaderWorkRetired) -> BudgetResult<()> {
        if self.debit.correlation() != proof.correlation() {
            return Err(BudgetFailure::InvalidClaim);
        }
        // Import and Format observe the same registered producer's actual
        // join independently. A second genuine role fact never refunds twice;
        // replay/ordinal checks remain on the authenticated native channel.
        self.record_actual_work_join()
    }
    pub fn format_epoch_reaped(
        &self,
        proof: AuthenticatedReaderFormatEpochReaped,
    ) -> BudgetResult<()> {
        self.record_format_epoch_reaped(proof.correlation())
    }
    fn record_format_epoch_reaped(&self, correlation: &Correlation) -> BudgetResult<()> {
        if self.debit.correlation() != correlation {
            return Err(BudgetFailure::InvalidClaim);
        }
        let mut state = self
            .debit
            .0
            .native
            .as_ref()
            .expect("native startup")
            .state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if state.format_epoch_reaped {
            return Err(BudgetFailure::Closed);
        }
        for index in [WORK, VALUES] {
            if !state.domains[index].retired {
                if state.domains[index].attempted {
                    state.domains[index].retire()?;
                } else {
                    state.domains[index].retire_unused()?;
                }
            }
        }
        // Independent authenticated join/value facts may have retired either
        // domain already. The physical epoch fact itself is still once-only.
        state.format_epoch_reaped = true;
        state.settle_physical_intersection()
    }
    pub(crate) fn local_unused_receiver_retired(
        &self,
        proof: prisena_format_plugin_host::NativeReceiverRetired,
    ) -> BudgetResult<()> {
        if proof.role() != prisena_format_plugin_host::RetirementRole::Format
            || proof.format_correlation() != Some(self.correlation())
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        let kind = if proof.uninstalled() {
            LocalUnusedReceiver::Uninstalled
        } else if proof.never_supplied() {
            LocalUnusedReceiver::NeverSupplied
        } else {
            return Err(BudgetFailure::InvalidClaim);
        };
        self.retire_local_unused_receiver(self.correlation(), kind)
    }
    fn retire_local_unused_receiver(
        &self,
        correlation: &Correlation,
        kind: LocalUnusedReceiver,
    ) -> BudgetResult<()> {
        if correlation != self.correlation() {
            return Err(BudgetFailure::InvalidClaim);
        }
        let mut state = self
            .debit
            .0
            .native
            .as_ref()
            .expect("native startup")
            .state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if state.domains[VALUES].retired
            || state.domains[SETTLEMENT_CONTROL].retired
            || !state.domains[SETTLEMENT_CONTROL].attempted
            || match kind {
                // The original Core possibility marker may precede native
                // install. This exact node never yielded a registration.
                LocalUnusedReceiver::Uninstalled => false,
                LocalUnusedReceiver::NeverSupplied => !state.domains[VALUES].attempted,
            }
        {
            return Err(BudgetFailure::Closed);
        }
        // The sealed local fact destroys only this observer/token/endpoint.
        // VALUES and future Format control never reached the Worker; WORK's
        // actual imported producer still requires its independent join/reap.
        // Persistent Host backing is owned by the separate native base keeper.
        state.domains[VALUES].attempted = false;
        state.domains[VALUES].retire_unused()?;
        // Actual unused receiver/token/endpoint free says nothing about the
        // still-supervised Host/child socket ends. Keep this fact, not credit.
        state.physical_control_retired = true;
        state.settle_physical_intersection()
    }
    pub fn local_control_retired(&self, proof: ReaderSettlementControlRetired) -> BudgetResult<()> {
        self.retire_control(proof.correlation())
    }
    fn retire_control(&self, correlation: &Correlation) -> BudgetResult<()> {
        if self.debit.correlation() != correlation {
            return Err(BudgetFailure::InvalidClaim);
        }
        let mut state = self
            .debit
            .0
            .native
            .as_ref()
            .expect("native startup")
            .state();
        if state.fault {
            return Err(BudgetFailure::Accounting);
        }
        if !state.domains[WORK].retired
            || !state.domains[VALUES].retired
            || state.physical_control_retired
            || state.domains[SETTLEMENT_CONTROL].retired
            || !state.domains[SETTLEMENT_CONTROL].attempted
        {
            return Err(BudgetFailure::Closed);
        }
        state.physical_control_retired = true;
        state.settle_physical_intersection()
    }
}

#[cfg(test)]
mod tests;
