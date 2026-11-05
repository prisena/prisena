//! ADR-0258: cumulative admission is owned by the ORIGINAL reading operation.
//! This one-way assignment creates no source, process or native qualification.
use super::*;

const MAX_RANGES: u32 = 20_000;
const MAX_STREAM: u64 = 64 * 1024 * 1024;
const TERMINAL: u64 = prisena_format_plugin_contract::hdfs_reader_source::FINAL_IPC_BYTES as u64;
const _: () = assert!(TERMINAL == 1_640 && MAX_STREAM >= TERMINAL);

/// Selected reader-range-ipc-v1 policy. Native Grant construction consumes this
/// exact original assignment; the existing PRHDFSG1 contract preserves FINAL_IPC_BYTES.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ReaderRangeIpcPlan {
    V1 { ranges: u32, stream: u64 },
}
impl ReaderRangeIpcPlan {
    pub(crate) fn grant_limits(self) -> (u32, u64) {
        match self {
            Self::V1 { ranges, stream } => (ranges, stream),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub(in crate::hdfs_account::reading::transport) struct RangeIpcState {
    assigned: Option<ReaderRangeIpcPlan>,
}
impl RangeIpcState {
    pub(super) const fn new() -> Self {
        Self { assigned: None }
    }
    fn delegate(mut self) -> BudgetResult<(Self, ReaderRangeIpcPlan)> {
        if self.assigned.is_some() {
            return Err(BudgetFailure::Closed);
        }
        // Host owns no range-lane IO. It burns the entire remaining original
        // assignment once, before actual Reader/Format consumers can perform IO.
        let plan = ReaderRangeIpcPlan::V1 {
            ranges: MAX_RANGES,
            stream: MAX_STREAM,
        };
        self.assigned = Some(plan);
        Ok((self, plan))
    }
}
/// A real original assignment plus its controller loan, never constructed from
/// a Grant/descriptor or cloned to seed another Reader-local allowance.
pub(crate) struct ReaderRangeIpcAllocation {
    // Keep the exact original cumulative assignment owner through controller
    // destruction. This alias creates no account or transferable allowance.
    _original: OperationAccount,
    plan: ReaderRangeIpcPlan,
    _payment: Permit,
}
impl ReaderRangeIpcAllocation {
    pub(crate) fn plan(&self) -> ReaderRangeIpcPlan {
        self.plan
    }
    pub(crate) fn belongs_to_escrow(&self, escrow: &HostReadEscrow) -> bool {
        self._payment.belongs_to(&escrow.original)
    }
}
impl ReadingOperationAccount {
    pub(crate) fn assign_reader_range_ipc(&self) -> BudgetResult<ReaderRangeIpcAllocation> {
        let claim = Live {
            bytes: std::mem::size_of::<ReaderRangeIpcAllocation>() + std::mem::size_of::<Permit>(),
            ..Live::default()
        };
        let mut aggregate = lock(&self.original.0.aggregate.state);
        let mut operation = lock(&self.original.0.state);
        self.frozen.checkpoint()?;
        self.original.check_state(&operation)?;
        if aggregate.fault {
            return Err(BudgetFailure::Accounting);
        }
        let mut transport = operation
            .reading_transport
            .ok_or(BudgetFailure::InvalidClaim)?;
        let (state, plan) = transport.range_ipc.delegate()?;
        let global = aggregate
            .live
            .add(claim)
            .filter(|v| v.fits(AGGREGATE_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        let local = operation
            .live
            .add(claim)
            .filter(|v| v.fits(OPERATION_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        transport.range_ipc = state;
        // One commit: even Drop/failed later publication cannot reset assignment.
        aggregate.live = global;
        aggregate.peak = aggregate.peak.maximum(global);
        operation.live = local;
        operation.peak = operation.peak.maximum(local);
        operation.reading_transport = Some(transport);
        drop(operation);
        drop(aggregate);
        Ok(ReaderRangeIpcAllocation {
            _original: self.original.clone(),
            plan,
            _payment: Permit {
                operation: self.original.clone(),
                claim,
                nn_unreserved: 0,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_original_account_assignment_cannot_recredit_after_drop() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let reading = super::super::normal_tests::reading();
        let original = reading.preparation_account();
        let baseline = original.snapshot().live;
        let allocation = reading.assign_reader_range_ipc().unwrap();
        assert_eq!(allocation.plan().grant_limits(), (20_000, 64 * 1024 * 1024));
        assert!(matches!(allocation.plan(), ReaderRangeIpcPlan::V1 { .. }));
        assert_eq!(
            prisena_format_plugin_contract::hdfs_reader_source::FINAL_IPC_BYTES,
            1640
        );
        assert!(allocation._payment.belongs_to(original));
        drop(allocation);
        assert_eq!(original.snapshot().live, baseline);
        let before = original.snapshot();
        assert!(matches!(
            reading.assign_reader_range_ipc(),
            Err(BudgetFailure::Closed)
        ));
        assert_eq!(original.snapshot().live, before.live);
        assert_eq!(original.snapshot().assigned, before.assigned);
    }
    #[test]
    fn each_original_reading_owns_its_distinct_one_way_grant_assignment() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let first = super::super::normal_tests::reading();
        let later = super::super::normal_tests::reading();
        let a = first.assign_reader_range_ipc().unwrap();
        let b = later.assign_reader_range_ipc().unwrap();
        assert_eq!(a.plan().grant_limits(), b.plan().grant_limits());
        assert!(a._payment.belongs_to(first.preparation_account()));
        assert!(!a._payment.belongs_to(later.preparation_account()));
        assert!(b._payment.belongs_to(later.preparation_account()));
        drop(a);
        assert!(matches!(
            first.assign_reader_range_ipc(),
            Err(BudgetFailure::Closed)
        ));
        assert!(matches!(
            later.assign_reader_range_ipc(),
            Err(BudgetFailure::Closed)
        ));
        drop(b);
        assert!(matches!(
            later.assign_reader_range_ipc(),
            Err(BudgetFailure::Closed)
        ));
    }
}
