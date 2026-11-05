//! Original reading-operation accounting and fixed remote escrow.
//!
//! This module pays the actual Host operation/aggregate. It performs no IO and
//! grants no native source, credential, process or imported-partition authority.
//! A committed remote escrow deliberately has no refund constructor or receipt.
//! The separate transport module burns matching NN-RPC/DN-segment assignments
//! in this same original account. Legacy KDC units and whole-operation physical
//! binding remain unresolved; no admitted wire Budget/native import is exported.

use super::{
    AGGREGATE_LIMITS, ARC_HEADER_BYTES, AccountArc, BudgetFailure, BudgetResult, HdfsAggregate,
    Live, MUTEX_BACKING_BYTES, OPERATION_LIMITS, OperationAccount, OperationInner,
    OperationSnapshot, OperationState, OwnedMutex, Permit, lock,
};
use prisena_format_plugin_contract::{
    BUILD_ID,
    hdfs_reader::{Budget, Correlation},
};
use std::time::{Duration, Instant};

mod producer;
mod startup;
pub(crate) use producer::OriginalFormatProducer;
pub(crate) use producer::selected_producer_layouts;
pub(crate) use startup::OriginalReaderHostTask;
pub(crate) use startup::selected_intention_task_layouts;
pub mod transport;
pub use startup::{
    NativeReaderProcessPayment, NativeReaderRunnerPayment, NativeReaderStartupHold,
    NativeReaderValueSettlement, ReaderStartupDebit,
};
pub(super) use transport::ReadingTransportState;

const DOMAINS: usize = 5;
const CONTROL_DOMAIN: usize = 4;

/// The already selected class, original start and absolute deadline.
/// No constructor here refreshes a deadline at handoff or per range.
#[derive(Clone, Copy, Debug)]
pub struct FrozenReadingOperation {
    started_at: Instant,
    deadline: Instant,
    requested_reader_budget: Budget,
}
impl FrozenReadingOperation {
    /// Bounds only. Current native Job/source/Generation authority is separate.
    pub fn freeze(started_at: Instant, deadline: Instant, budget: Budget) -> BudgetResult<Self> {
        budget.validate().map_err(|_| BudgetFailure::InvalidClaim)?;
        let now = Instant::now();
        let maximum = started_at
            .checked_add(Duration::from_nanos(budget.operation.wall_nanos()))
            .ok_or(BudgetFailure::Deadline)?;
        if started_at > now || deadline <= now || deadline > maximum {
            return Err(BudgetFailure::Deadline);
        }
        Ok(Self {
            started_at,
            deadline,
            requested_reader_budget: budget,
        })
    }
    pub fn started_at(&self) -> Instant {
        self.started_at
    }
    pub fn deadline(&self) -> Instant {
        self.deadline
    }
    /// Frozen request only, not an admitted/importable whole allowance. Reading
    /// this value assigns nothing; matching-domain claims are burned only by
    /// the separate original-account allocator. KDC/whole-operation binding
    /// and native export remain unresolved. Do not serialize this request as
    /// an admitted/importable partition.
    pub fn requested_reader_budget(&self) -> Budget {
        self.requested_reader_budget
    }
    fn checkpoint(&self) -> BudgetResult<()> {
        if Instant::now() >= self.deadline {
            Err(BudgetFailure::Deadline)
        } else {
            Ok(())
        }
    }
}

/// One original reading Job. Deliberately not Clone; escrow consumes it once.
/// Borrowing its preparation account cannot mint source or remote authority.
pub struct ReadingOperationAccount {
    original: OperationAccount,
    frozen: FrozenReadingOperation,
    producer_reserved: bool,
    host_runner_reserved: bool,
    bootstrap_reserved: bool,
}
impl HdfsAggregate {
    /// Separate from the unchanged 15-second Host/discovery constructors.
    /// Operation control is paid before allocating its actual Arc/mutex. The
    /// original Job caps cover Host, Reader and Format together; requested_reader_budget
    /// is only a frozen request, not an admitted/importable transport partition.
    pub fn begin_reading_operation(
        &'static self,
        frozen: FrozenReadingOperation,
    ) -> BudgetResult<ReadingOperationAccount> {
        frozen.checkpoint()?;
        let control = Live {
            bytes: std::mem::size_of::<OperationInner>() + ARC_HEADER_BYTES + MUTEX_BACKING_BYTES,
            ..Live::default()
        };
        if !control.fits(OPERATION_LIMITS) {
            return Err(BudgetFailure::Limit);
        }
        let mut aggregate = lock(&self.state);
        frozen.checkpoint()?;
        if aggregate.fault {
            return Err(BudgetFailure::Accounting);
        }
        let next = aggregate
            .live
            .add(control)
            .filter(|live| live.fits(AGGREGATE_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        aggregate.live = next;
        aggregate.peak = aggregate.peak.maximum(next);
        drop(aggregate);
        let original = OperationAccount(AccountArc::new(OperationInner {
            aggregate: self,
            root: None,
            deadline: frozen.deadline,
            control,
            state: OwnedMutex::new(OperationState {
                live: control,
                peak: control,
                reading_transport: Some(ReadingTransportState::new(
                    frozen.requested_reader_budget.operation,
                )),
                ..OperationState::default()
            }),
        }));
        Ok(ReadingOperationAccount {
            original,
            frozen,
            producer_reserved: false,
            host_runner_reserved: false,
            bootstrap_reserved: false,
        })
    }
}
impl ReadingOperationAccount {
    /// One distinct original pre-Job VALUES/control-retention claim. The sealed
    /// native source importer selects its real constructor invoice; this
    /// reserve creates no source/remote authority and changes no account cap.
    pub(crate) fn reserve_bootstrap_values(
        &mut self,
        bytes: usize,
        ipc_bytes: usize,
    ) -> BudgetResult<Permit> {
        self.original.checkpoint()?;
        if self.bootstrap_reserved {
            return Err(BudgetFailure::Closed);
        }
        if bytes == 0 || ipc_bytes == 0 || ipc_bytes > bytes {
            return Err(BudgetFailure::InvalidClaim);
        }
        let permit = self.original.reserve_live(
            Live {
                bytes,
                ipc_bytes,
                ..Live::default()
            },
            crate::hdfs_account::Reservation::None,
        )?;
        self.bootstrap_reserved = true;
        Ok(permit)
    }

    pub(crate) fn reserve_format_producer(
        &mut self,
        selected: &crate::hdfs_reader_startup::SelectedNativeStartupQualification,
    ) -> BudgetResult<OriginalFormatProducer> {
        self.prepay_format_producer_with_worker(
            Live {
                bytes: selected.settlement_bytes(),
                ipc_bytes: selected.settlement_ipc_bytes(),
                queued_operations: 1,
                ..Live::default()
            },
            Some(selected.worker_format_retirement_bytes()),
        )
    }
    #[cfg(test)]
    fn prepay_format_producer(&mut self, future: Live) -> BudgetResult<OriginalFormatProducer> {
        self.prepay_format_producer_with_worker(future, None)
    }
    fn prepay_format_producer_with_worker(
        &mut self,
        future: Live,
        worker_bytes: Option<usize>,
    ) -> BudgetResult<OriginalFormatProducer> {
        if self.producer_reserved {
            return Err(BudgetFailure::Closed);
        }
        let producer = OriginalFormatProducer::reserve_inner(&self.original, future, worker_bytes)?;
        self.producer_reserved = true;
        Ok(producer)
    }
    /// Actual original account for bounded Host preparation only. Its existing
    /// KDC/NN accounting stays unchanged. Full unified reading spending is not
    /// invented from these discovery-specific counters by this module.
    pub fn preparation_account(&self) -> &OperationAccount {
        &self.original
    }
    pub fn frozen(&self) -> FrozenReadingOperation {
        self.frozen
    }

    /// Atomically prepay all five disjoint domains. Original admission and
    /// checkpoint semantics stay unchanged; any other original aliases still
    /// compete for the SAME operation/aggregate headroom. Native delivery needs
    /// separate actual source/current-authority and producer-quiescence gates.
    pub fn into_escrow(
        self,
        correlation: Correlation,
        plan: ReadEscrowPlan,
    ) -> BudgetResult<HostReadEscrow> {
        self.into_escrow_with_startup(correlation, plan, None, None)
    }

    /// The already-running Reader has one original startup/count owner. This
    /// transition aliases that same debit; it does not reserve another Reader
    /// or release startup resources while a process or delivery may own them.
    /// On refusal the borrowed startup debit stays with its actual supervisor.
    pub fn into_escrow_after_startup(
        self,
        correlation: Correlation,
        plan: ReadEscrowPlan,
        startup: &ReaderStartupDebit,
    ) -> BudgetResult<HostReadEscrow> {
        if !startup.matches(&self.original, &correlation) {
            return Err(BudgetFailure::InvalidClaim);
        }
        self.into_escrow_with_startup(correlation, plan, Some(startup), None)
    }
    /// A genuine registered producer was prepaid before this Job's Submit.
    /// Readiness moves its SAME task; it never creates another task/account.
    pub(crate) fn into_escrow_with_prepaid_producer(
        self,
        correlation: Correlation,
        plan: ReadEscrowPlan,
        startup: &ReaderStartupDebit,
        producer: &OriginalFormatProducer,
    ) -> BudgetResult<HostReadEscrow> {
        if !startup.matches(&self.original, &correlation)
            || !startup.is_native()
            || !self.producer_reserved
            || plan.format_tasks != 1
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        self.into_escrow_with_startup(correlation, plan, Some(startup), Some(producer))
    }

    fn into_escrow_with_startup(
        self,
        correlation: Correlation,
        plan: ReadEscrowPlan,
        startup: Option<&ReaderStartupDebit>,
        producer: Option<&OriginalFormatProducer>,
    ) -> BudgetResult<HostReadEscrow> {
        self.frozen.checkpoint()?;
        let mut claims = plan.claims(self.frozen.requested_reader_budget)?;
        let producer = producer
            .map(|producer| producer.work_transfer(&self.original, &correlation))
            .transpose()?;
        let mut format_work = plan.format_work_claim();
        if producer.is_some() {
            claims[2].tasks = 0;
            format_work.tasks = 0;
        }
        if startup.is_some() {
            claims[1].readers = 0;
        }
        // These physical Permits are Host controller bookkeeping, not
        // part of the Reader's importable byte cap. Charge them together to the
        // original Control domain without creating another allowance. Native
        // composition moves Format into two actual local owners before storing
        // them, so its sixth temporary Permit is prepaid in this same commit.
        let permit_slots =
            DOMAINS + usize::from(startup.is_some_and(ReaderStartupDebit::is_native));
        claims[CONTROL_DOMAIN].bytes = claims[CONTROL_DOMAIN]
            .bytes
            .checked_add(
                permit_slots
                    .checked_mul(std::mem::size_of::<Permit>())
                    .ok_or(BudgetFailure::Limit)?,
            )
            .ok_or(BudgetFailure::Limit)?;
        let total = claims.iter().try_fold(Live::default(), |sum, claim| {
            sum.add(*claim).ok_or(BudgetFailure::Limit)
        })?;
        // Reading construction has no discovery Root. No retained Root claim is
        // created or transferred by these five domains.
        if self.original.0.root.is_some() || total.root_projection() != Live::default() {
            return Err(BudgetFailure::InvalidClaim);
        }
        let mut aggregate = lock(&self.original.0.aggregate.state);
        let mut operation = lock(&self.original.0.state);
        self.original.check_state(&operation)?;
        if aggregate.fault {
            return Err(BudgetFailure::Accounting);
        }
        if aggregate
            .nn_reserved
            .saturating_add(aggregate.nn_unreserved)
            .saturating_add(total.nn_channels)
            > AGGREGATE_LIMITS.nn_channels
        {
            return Err(BudgetFailure::Limit);
        }
        let aggregate_next = aggregate
            .live
            .add(total)
            .filter(|live| live.fits(AGGREGATE_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        let operation_next = operation
            .live
            .add(total)
            .filter(|live| live.fits(OPERATION_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        let reservation_snapshot = OperationSnapshot {
            live: operation.live,
            peak: operation.peak,
            spent: operation.spent,
            assigned: operation.assigned,
            admission_closed: operation.closed,
            accounting_fault: operation.fault,
        };
        // All fallible checks precede the one commit. No shared spending or
        // assignment is refunded/reset, and no reading budget is inferred from
        // an arbitrary peer's counter echo.
        aggregate.nn_unreserved += total.nn_channels;
        aggregate.live = aggregate_next;
        aggregate.peak = aggregate.peak.maximum(aggregate_next);
        operation.live = operation_next;
        operation.peak = operation.peak.maximum(operation_next);
        drop(operation);
        drop(aggregate);
        let debits = claims.map(|claim| Permit {
            operation: self.original.clone(),
            nn_unreserved: claim.nn_channels,
            claim,
        });
        // Native startup moves the actual Reader/Format domain permits into
        // independent retirement slots. Late Format aliases do not retain
        // Reader/NN/DN resources after the real Reader process was reaped.
        let debits = match startup {
            Some(startup) => startup.bind_escrow(debits, format_work, producer)?,
            None => Some(debits),
        };
        Ok(HostReadEscrow {
            original: self.original,
            frozen: self.frozen,
            correlation,
            plan,
            reservation_snapshot,
            _debits: debits,
            startup: startup.map(ReaderStartupDebit::retain),
        })
    }
}

/// Requested original ownership, supplied by the concrete native source plan.
/// No number is an accepted allocator/startup/provider upper merely because it
/// appears here. Each quote needs its own source/caller/artifact qualification.
/// Reader bytes/counts also fit its frozen request. Format/quarantine/control
/// are disjoint original-Job obligations, not subdivisions of that Reader cap.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReadEscrowPlan {
    pub reader_crypto_bytes: usize,
    pub reader_noncrypto_bytes: usize,
    pub format_bytes: usize,
    /// Subset of format_bytes, paid by the same original Format debit. Actual
    /// source-selected driver/control storage, not a second allowance or proof.
    pub format_work_bytes: usize,
    /// Simultaneous IPC subset of format_ipc_bytes for that work storage.
    pub format_work_ipc_bytes: usize,
    pub quarantine_bytes: usize,
    /// Disjoint IPC-live backing on Q itself. Native profiles supply its full
    /// floor; WORK/control and output IPC cannot borrow this share.
    pub quarantine_ipc_bytes: usize,
    pub control_bytes: usize,
    pub reader_ipc_bytes: usize,
    pub format_ipc_bytes: usize,
    pub reader_tasks: u8,
    pub format_tasks: u8,
    pub control_tasks: u8,
    pub reader_queues: u8,
    pub format_queues: u8,
    pub control_queues: u8,
    pub datanode_attempts: u8,
}
impl ReadEscrowPlan {
    fn format_work_claim(self) -> Live {
        Live {
            bytes: self.format_work_bytes,
            ipc_bytes: self.format_work_ipc_bytes,
            tasks: usize::from(self.format_tasks),
            queued_operations: usize::from(self.format_queues),
            ..Live::default()
        }
    }
    fn claims(self, requested_reader_budget: Budget) -> BudgetResult<[Live; DOMAINS]> {
        let reader_bytes = self
            .reader_crypto_bytes
            .checked_add(self.reader_noncrypto_bytes)
            .ok_or(BudgetFailure::Limit)?;
        let format_bytes = self
            .format_bytes
            .checked_add(self.quarantine_bytes)
            .ok_or(BudgetFailure::Limit)?;
        if self.reader_crypto_bytes == 0
            || self.reader_noncrypto_bytes == 0
            || self.format_bytes == 0
            || self.format_work_bytes == 0
            || self.format_work_bytes >= self.format_bytes
            || self.format_work_ipc_bytes > self.format_work_bytes
            || self.format_work_ipc_bytes > self.format_ipc_bytes
            || self.quarantine_bytes == 0
            || self.quarantine_ipc_bytes > self.quarantine_bytes
            || self.control_bytes < std::mem::size_of::<HostReadEscrow>()
            || self.reader_ipc_bytes == 0
            || self.reader_ipc_bytes > reader_bytes
            || self.format_ipc_bytes == 0
            || self.format_ipc_bytes > self.format_bytes
            || self
                .format_ipc_bytes
                .checked_add(self.quarantine_ipc_bytes)
                .is_none_or(|total| total > format_bytes)
            || u64::try_from(self.reader_ipc_bytes).map_err(|_| BudgetFailure::Limit)?
                > requested_reader_budget.ipc_live_bytes
            || u64::try_from(reader_bytes).map_err(|_| BudgetFailure::Limit)?
                > requested_reader_budget.live_bytes
            || u64::try_from(self.reader_crypto_bytes).map_err(|_| BudgetFailure::Limit)?
                > requested_reader_budget.kerberos_bytes
            || self.reader_tasks > requested_reader_budget.owned_tasks
            || self.reader_queues > requested_reader_budget.queued_operations
            || self.datanode_attempts > requested_reader_budget.datanode_attempts
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        Ok([
            Live {
                bytes: self.reader_crypto_bytes,
                kerberos_bytes: self.reader_crypto_bytes,
                ..Live::default()
            },
            Live {
                bytes: self.reader_noncrypto_bytes,
                ipc_bytes: self.reader_ipc_bytes,
                nn_channels: 1,
                dn_attempts: usize::from(self.datanode_attempts),
                queued_operations: usize::from(self.reader_queues),
                tasks: usize::from(self.reader_tasks),
                readers: 1,
                ..Live::default()
            },
            Live {
                bytes: self.format_bytes,
                ipc_bytes: self.format_ipc_bytes,
                queued_operations: usize::from(self.format_queues),
                tasks: usize::from(self.format_tasks),
                ..Live::default()
            },
            Live {
                bytes: self.quarantine_bytes,
                ipc_bytes: self.quarantine_ipc_bytes,
                ..Live::default()
            },
            Live {
                bytes: self.control_bytes,
                queued_operations: usize::from(self.control_queues),
                tasks: usize::from(self.control_tasks),
                ..Live::default()
            },
        ])
    }
}

/// The actual original five-Permit LIVE bundle, before any remote owner can exist.
/// No cumulative transport share or native import is admitted by this owner.
/// Native correlation is retained, never promoted into current source authority.
#[must_use]
pub struct HostReadEscrow {
    original: OperationAccount,
    frozen: FrozenReadingOperation,
    correlation: Correlation,
    plan: ReadEscrowPlan,
    reservation_snapshot: OperationSnapshot,
    _debits: Option<[Permit; DOMAINS]>,
    startup: Option<ReaderStartupDebit>,
}
impl HostReadEscrow {
    pub fn build_id(&self) -> &'static str {
        BUILD_ID
    }
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
    pub fn frozen(&self) -> FrozenReadingOperation {
        self.frozen
    }
    pub fn quoted_plan(&self) -> ReadEscrowPlan {
        self.plan
    }
    /// Exact original Host counters at live reservation, not a fabricated unified
    /// KDC/NN/DN "remaining" allowance or a remote finalization receipt.
    pub fn reservation_snapshot(&self) -> OperationSnapshot {
        self.reservation_snapshot
    }
    pub fn current_snapshot(&self) -> OperationSnapshot {
        self.original.snapshot()
    }

    /// Export only the exact Reader share actually prepaid in this escrow.
    /// A smaller payment cannot be labelled with its larger requested Budget.
    pub fn prepaid_reader_budget(&self) -> BudgetResult<Budget> {
        self.original.checkpoint()?;
        if self
            .startup
            .as_ref()
            .is_some_and(|startup| !startup.matches(&self.original, &self.correlation))
        {
            return Err(BudgetFailure::Closed);
        }
        let request = self.frozen.requested_reader_budget();
        if u64::try_from(
            self.plan
                .reader_crypto_bytes
                .checked_add(self.plan.reader_noncrypto_bytes)
                .ok_or(BudgetFailure::Limit)?,
        )
        .ok()
            != Some(request.live_bytes)
            || u64::try_from(self.plan.reader_crypto_bytes).ok() != Some(request.kerberos_bytes)
            || u64::try_from(self.plan.reader_ipc_bytes).ok() != Some(request.ipc_live_bytes)
            || self.plan.reader_tasks != request.owned_tasks
            || self.plan.reader_queues != request.queued_operations
            || self.plan.datanode_attempts != request.datanode_attempts
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        Ok(request)
    }

    /// Consume BEFORE any FD/socket/process/IPC dispatch can leave an owner in
    /// another role, including before an ambiguous send. Every Drop of the
    /// returned type keeps the original debit. No JobAck/timeout can undo it.
    /// This unconnected method does not admit any transport call/import, assign
    /// cumulative shares, or prove the real native dispatch used it.
    pub fn commit_remote_delivery(self) -> BudgetResult<RemoteReadEscrow> {
        self.frozen.checkpoint()?;
        let aggregate = lock(&self.original.0.aggregate.state);
        let operation = lock(&self.original.0.state);
        self.frozen.checkpoint()?;
        self.original.check_state(&operation)?;
        if aggregate.fault {
            return Err(BudgetFailure::Accounting);
        }
        drop(operation);
        drop(aggregate);
        Ok(RemoteReadEscrow { escrow: Some(self) })
    }
}

/// Remote ownership may exist. No Clone, public refund or native-proof
/// constructor exists. The private native refund entry must stay closed until
/// the actual sole waiter can supply observed waitpid plus role/group/FD proof.
#[must_use]
pub struct RemoteReadEscrow {
    escrow: Option<HostReadEscrow>,
}
impl RemoteReadEscrow {
    pub fn correlation(&self) -> &Correlation {
        &self
            .escrow
            .as_ref()
            .expect("live remote escrow")
            .correlation
    }
    pub fn current_snapshot(&self) -> OperationSnapshot {
        self.escrow
            .as_ref()
            .expect("live remote escrow")
            .original
            .snapshot()
    }
}
impl Drop for RemoteReadEscrow {
    fn drop(&mut self) {
        if let Some(escrow) = self.escrow.take() {
            // Forget the REAL owning Permits and their original account aliases,
            // not a copied claim/counter. No native retirement is observed here.
            // Pending physical work, panic and abandoned futures retain debit.
            std::mem::forget(escrow);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::hdfs_reader::Operation;

    fn budget(operation: Operation) -> Budget {
        Budget {
            operation,
            live_bytes: 8 * 1024 * 1024,
            kerberos_bytes: 1024 * 1024,
            decoded_dn_bytes: 1024,
            socket_stream_bytes: 4096,
            final_control_stream_bytes: 1024,
            ipc_live_bytes: 1024 * 1024,
            logical_calls_and_segments: 4,
            physical_attempts: 4,
            namenode_channels: 1,
            datanode_attempts: 1,
            queued_operations: 2,
            owned_tasks: 2,
            final_control_calls: 1,
            final_control_attempts: 1,
        }
    }
    fn correlation() -> Correlation {
        // Synthetic nonsecret metadata; it grants no native source authority.
        Correlation {
            launch_nonce: [1; 32],
            reader_epoch: [2; 32],
            format_worker_epoch: [3; 32],
            format_worker_readiness: [4; 32],
            job: [5; 32],
            connection: [6; 32],
            binding: [7; 32],
            source: [8; 32],
            source_readiness: [9; 32],
            witness_fingerprint: [10; 32],
            credential_generation: [11; 32],
            funding_partition: [12; 32],
            connection_revision: 1,
        }
    }
    fn plan() -> ReadEscrowPlan {
        ReadEscrowPlan {
            reader_crypto_bytes: 32 * 1024,
            reader_noncrypto_bytes: 64 * 1024,
            format_bytes: 64 * 1024,
            format_work_bytes: 1024,
            format_work_ipc_bytes: 512,
            quarantine_bytes: 128 * 1024,
            quarantine_ipc_bytes: 0,
            control_bytes: 64 * 1024,
            reader_ipc_bytes: 32 * 1024,
            format_ipc_bytes: 32 * 1024,
            reader_tasks: 1,
            format_tasks: 1,
            control_tasks: 0,
            reader_queues: 1,
            format_queues: 1,
            control_queues: 0,
            datanode_attempts: 1,
        }
    }

    #[test]
    fn startup_reader_debit_survives_the_final_escrow_without_a_second_reader() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let started = Instant::now();
        let reading = HdfsAggregate::global()
            .begin_reading_operation(
                FrozenReadingOperation::freeze(
                    started,
                    started + Duration::from_secs(60),
                    budget(Operation::Open),
                )
                .unwrap(),
            )
            .unwrap();
        let original = reading.preparation_account().clone();
        let baseline = original.snapshot();
        let startup = reading
            .reserve_reader_startup(correlation(), 4096, 1024, 1, 1)
            .unwrap();
        assert_eq!(original.snapshot().live.readers, baseline.live.readers + 1);
        assert_eq!(
            original.snapshot().live.nn_channels,
            baseline.live.nn_channels
        );
        assert_eq!(
            original.snapshot().live.kerberos_bytes,
            baseline.live.kerberos_bytes
        );
        let escrow = reading
            .into_escrow_after_startup(correlation(), plan(), &startup)
            .unwrap();
        assert_eq!(original.snapshot().live.readers, baseline.live.readers + 1);
        let held = original.snapshot().live;
        drop(startup);
        assert_eq!(
            original.snapshot().live,
            held,
            "escrow owns the same startup backing/count"
        );
        drop(escrow);
        assert_eq!(original.snapshot().live, baseline.live);
        assert_eq!(original.snapshot().assigned, baseline.assigned);
    }

    #[test]
    fn final_crypto_overlap_refusal_keeps_the_already_spawned_startup_debit() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let started = Instant::now();
        let reading = HdfsAggregate::global()
            .begin_reading_operation(
                FrozenReadingOperation::freeze(
                    started,
                    started + Duration::from_secs(60),
                    budget(Operation::Open),
                )
                .unwrap(),
            )
            .unwrap();
        let original = reading.preparation_account().clone();
        let baseline = original.snapshot().live;
        let startup = reading
            .reserve_reader_startup(correlation(), 4096, 1024, 1, 1)
            .unwrap();
        let secret = original.reserve_kerberos_owned(16 * 1024 * 1024).unwrap();
        let before = original.snapshot();
        assert!(matches!(
            reading.into_escrow_after_startup(correlation(), plan(), &startup),
            Err(BudgetFailure::Limit)
        ));
        assert_eq!(original.snapshot().live, before.live);
        assert_eq!(original.snapshot().assigned, before.assigned);
        assert_eq!(original.snapshot().live.readers, 1);
        // The real native caller keeps these until actual secret destruction
        // and process reap. This unit creates neither a secret nor a process.
        drop((secret, startup));
        assert_eq!(original.snapshot().live, baseline);
    }

    #[test]
    fn exported_reader_budget_requires_actual_equal_byte_ipc_and_count_debits() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let begin = || {
            let started = Instant::now();
            HdfsAggregate::global()
                .begin_reading_operation(
                    FrozenReadingOperation::freeze(
                        started,
                        started + Duration::from_secs(60),
                        budget(Operation::Open),
                    )
                    .unwrap(),
                )
                .unwrap()
        };
        let smaller = begin().into_escrow(correlation(), plan()).unwrap();
        assert_eq!(
            smaller.prepaid_reader_budget(),
            Err(BudgetFailure::InvalidClaim)
        );
        drop(smaller);
        let mut exact = plan();
        exact.reader_crypto_bytes = 1024 * 1024;
        exact.reader_noncrypto_bytes = 7 * 1024 * 1024;
        exact.reader_ipc_bytes = 1024 * 1024;
        exact.reader_tasks = 2;
        exact.reader_queues = 2;
        let reading = begin();
        let original = reading.preparation_account().clone();
        let before = original.snapshot().live;
        let secret = original.reserve_kerberos_ipc_owned(4096).unwrap();
        let frame = original.reserve_ipc_owned(4096).unwrap();
        let held = original.snapshot().live;
        assert_eq!(held.ipc_bytes - before.ipc_bytes, 8192);
        assert_eq!(held.kerberos_bytes - before.kerberos_bytes, 4096);
        let escrow = reading.into_escrow(correlation(), exact).unwrap();
        assert_eq!(
            escrow.prepaid_reader_budget().unwrap(),
            budget(Operation::Open)
        );
        assert_eq!(
            original.snapshot().live.ipc_bytes - held.ipc_bytes,
            exact.reader_ipc_bytes + exact.format_ipc_bytes
        );
        drop(escrow);
        assert_eq!(
            original.snapshot().live,
            held,
            "Host source/capsule still have their real IPC/crypto payment"
        );
        drop((frame, secret));
        assert_eq!(original.snapshot().live, before);
    }

    #[test]
    fn normal_reading_classes_keep_the_original_started_deadline() {
        let _nn_serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        for class in [
            Operation::Open,
            Operation::Preview,
            Operation::Query,
            Operation::Detail,
        ] {
            let started = Instant::now();
            let deadline = started + Duration::from_nanos(class.wall_nanos());
            let frozen = FrozenReadingOperation::freeze(started, deadline, budget(class)).unwrap();
            let reading = HdfsAggregate::global()
                .begin_reading_operation(frozen)
                .unwrap();
            assert_eq!(reading.frozen().started_at(), started);
            assert_eq!(reading.frozen().deadline(), deadline);
            assert_eq!(reading.preparation_account().deadline(), deadline);
            assert!(!reading.preparation_account().snapshot().accounting_fault);
        }
    }

    #[test]
    fn normal_original_reading_escrow_prepays_the_same_live_account() {
        let _nn_serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let started = Instant::now();
        let frozen = FrozenReadingOperation::freeze(
            started,
            started + Duration::from_secs(60),
            budget(Operation::Open),
        )
        .unwrap();
        let reading = HdfsAggregate::global()
            .begin_reading_operation(frozen)
            .unwrap();
        let original = reading.preparation_account().clone();
        let before = original.snapshot();
        let quoted = plan();
        let escrow = reading.into_escrow(correlation(), quoted).unwrap();
        let after = original.snapshot();
        let total = quoted.reader_crypto_bytes
            + quoted.reader_noncrypto_bytes
            + quoted.format_bytes
            + quoted.quarantine_bytes
            + quoted.control_bytes
            + DOMAINS * std::mem::size_of::<Permit>();
        assert_eq!(after.live.bytes - before.live.bytes, total);
        assert_eq!(
            after.live.kerberos_bytes - before.live.kerberos_bytes,
            quoted.reader_crypto_bytes
        );
        assert_eq!(after.live.readers - before.live.readers, 1);
        assert_eq!(after.live.nn_channels - before.live.nn_channels, 1);
        assert_eq!(after.live.dn_attempts - before.live.dn_attempts, 1);
        assert_eq!(after.live.tasks - before.live.tasks, 2);
        assert_eq!(
            after.live.queued_operations - before.live.queued_operations,
            2
        );
        assert_eq!(after.spent, before.spent);
        assert_eq!(after.assigned, before.assigned);
        assert_eq!(after.admission_closed, before.admission_closed);
        assert_eq!(escrow.reservation_snapshot().spent, before.spent);
        // No remote owner was dispatched. Dropping this prepared-only owner
        // retires its real Permits without changing original admission.
        drop(escrow);
        let retired = original.snapshot();
        assert_eq!(retired.live, before.live);
        assert_eq!(retired.spent, before.spent);
        assert_eq!(retired.assigned, before.assigned);
        assert_eq!(retired.admission_closed, before.admission_closed);
        assert!(original.checkpoint().is_ok());
        assert!(!retired.accounting_fault);
    }
    #[test]
    fn hdfs_repair_reader_channels_share_priority_capacity_with_browsing() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let host =
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::new()
                .unwrap();
        host.block_on(async {
            use crate::hdfs_account::NnChannelClass;
            use std::future::Future;
            let aggregate = HdfsAggregate::global();
            let before = aggregate.snapshot().live;
            let mut readers = Vec::new();
            for _ in 0..3 {
                let start = Instant::now();
                let frozen = FrozenReadingOperation::freeze(
                    start,
                    start + Duration::from_secs(60),
                    budget(Operation::Open),
                )
                .unwrap();
                readers.push(
                    aggregate
                        .begin_reading_operation(frozen)
                        .unwrap()
                        .into_escrow(correlation(), plan())
                        .unwrap(),
                );
            }
            assert_eq!(aggregate.snapshot().live.nn_channels, 3);
            assert!(
                aggregate
                    .try_nn_channel(NnChannelClass::Background)
                    .unwrap()
                    .is_none()
            );
            let until = Instant::now() + Duration::from_secs(10);
            let last = aggregate
                .reserve_nn_channel(NnChannelClass::Foreground, until)
                .await
                .unwrap();
            let mut priority =
                Box::pin(aggregate.reserve_nn_channel(NnChannelClass::Priority, until));
            let mut foreground =
                Box::pin(aggregate.reserve_nn_channel(NnChannelClass::Foreground, until));
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            assert!(priority.as_mut().poll(&mut cx).is_pending());
            assert!(foreground.as_mut().poll(&mut cx).is_pending());
            drop(readers.pop());
            assert!(foreground.as_mut().poll(&mut cx).is_pending());
            let priority = priority.await.unwrap();
            assert!(foreground.as_mut().poll(&mut cx).is_pending());
            drop(priority);
            let foreground = foreground.await.unwrap();
            drop((foreground, last, readers));
            let after = aggregate.snapshot().live;
            assert_eq!(
                (after.nn_channels, after.readers, after.queued_operations),
                (before.nn_channels, before.readers, before.queued_operations)
            );
        })
        .unwrap();
    }
}
