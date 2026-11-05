//! ADR-0258: cumulative admission is owned by the ORIGINAL reading operation.
//! These counters create no live bytes, source, process or native qualification.
use super::*;

pub(crate) const POLICY_VERSION: u8 = 1;
const MAX_RANGES: u32 = 20_000;
const MAX_STREAM: u64 = 64 * 1024 * 1024;
const TERMINAL: u64 = prisena_format_plugin_contract::hdfs_reader_source::FINAL_IPC_BYTES as u64;
const _: () = assert!(TERMINAL == 1_640);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ReaderRangeIpcPlan {
    ranges: u32,
    stream: u64,
}
impl ReaderRangeIpcPlan {
    pub(crate) fn range_requests(self) -> u32 {
        self.ranges
    }
    pub(crate) fn stream_bytes(self) -> u64 {
        self.stream
    }
    pub(crate) fn terminal_reserve(self) -> u64 {
        TERMINAL
    }
    pub(crate) fn policy_version(self) -> u8 {
        POLICY_VERSION
    }
}
#[derive(Clone, Copy, Debug)]
pub(in crate::hdfs_account::reading::transport) struct RangeIpcState {
    ranges_used: u32,
    bytes_used: u64,
    terminal_used: u64,
    assigned: Option<ReaderRangeIpcPlan>,
}
impl RangeIpcState {
    pub(super) const fn new() -> Self {
        Self {
            ranges_used: 0,
            bytes_used: 0,
            terminal_used: 0,
            assigned: None,
        }
    }
    fn admit(mut self, range: bool, terminal: bool, bytes: u64) -> BudgetResult<Self> {
        if self.assigned.is_some() {
            return Err(BudgetFailure::Closed);
        }
        if bytes == 0 || (range && terminal) {
            return Err(BudgetFailure::InvalidClaim);
        }
        let terminal_used = if terminal {
            self.terminal_used
                .checked_add(bytes)
                .filter(|n| *n <= TERMINAL)
                .ok_or(BudgetFailure::Limit)?
        } else {
            self.terminal_used
        };
        let ranges = self
            .ranges_used
            .checked_add(u32::from(range))
            .filter(|n| *n <= MAX_RANGES)
            .ok_or(BudgetFailure::Limit)?;
        let bytes = self
            .bytes_used
            .checked_add(bytes)
            .filter(|n| {
                *n <= if terminal {
                    MAX_STREAM
                } else {
                    MAX_STREAM - TERMINAL
                }
            })
            .ok_or(BudgetFailure::Limit)?;
        self.ranges_used = ranges;
        self.bytes_used = bytes;
        self.terminal_used = terminal_used;
        Ok(self)
    }
    fn delegate(mut self) -> BudgetResult<(Self, ReaderRangeIpcPlan)> {
        if self.assigned.is_some() {
            return Err(BudgetFailure::Closed);
        }
        let plan = ReaderRangeIpcPlan {
            ranges: MAX_RANGES
                .checked_sub(self.ranges_used)
                .ok_or(BudgetFailure::Accounting)?,
            stream: MAX_STREAM
                .checked_sub(self.bytes_used)
                .ok_or(BudgetFailure::Accounting)?
                .min(MAX_STREAM),
        };
        if plan.ranges == 0 || plan.stream < TERMINAL {
            return Err(BudgetFailure::Limit);
        }
        self.assigned = Some(plan);
        Ok((self, plan))
    }
}
/// A real original assignment plus its controller loan, never constructed from
/// a Grant/descriptor or cloned to seed another Reader-local allowance.
pub(crate) struct ReaderRangeIpcAllocation {
    original: OperationAccount,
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
    pub(crate) fn original(&self) -> &OperationAccount {
        &self.original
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
            original: self.original.clone(),
            plan,
            _payment: Permit {
                operation: self.original.clone(),
                claim,
                nn_unreserved: 0,
            },
        })
    }
}
impl OperationAccount {
    /// Original Host range/control IO only; private/startup traffic is separate.
    /// Called before its actual complete encoded frame can perform IO. After
    /// one-way delegation the imported Reader/Format subledger owns this work.
    pub(crate) fn admit_original_range_ipc(
        &self,
        range: bool,
        terminal: bool,
        bytes: u64,
    ) -> BudgetResult<()> {
        let mut state = lock(&self.0.state);
        self.check_state(&state)?;
        let mut transport = state.reading_transport.ok_or(BudgetFailure::InvalidClaim)?;
        transport.range_ipc = transport.range_ipc.admit(range, terminal, bytes)?;
        state.reading_transport = Some(transport);
        Ok(())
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
        original
            .admit_original_range_ipc(true, false, 1024)
            .unwrap();
        let allocation = reading.assign_reader_range_ipc().unwrap();
        assert_eq!(allocation.plan().range_requests(), 19_999);
        assert_eq!(allocation.plan().stream_bytes(), MAX_STREAM - 1024);
        assert!(allocation._payment.belongs_to(original));
        drop(allocation);
        assert_eq!(original.snapshot().live, baseline);
        let before = original.snapshot();
        assert!(matches!(
            reading.assign_reader_range_ipc(),
            Err(BudgetFailure::Closed)
        ));
        assert!(matches!(
            original.admit_original_range_ipc(false, true, 1),
            Err(BudgetFailure::Closed)
        ));
        assert_eq!(original.snapshot().live, before.live);
        assert_eq!(original.snapshot().assigned, before.assigned);
    }
    #[test]
    fn original_remaining_assignment_and_terminal_reserve_are_one_way() {
        let state = RangeIpcState::new().admit(true, false, 1024).unwrap();
        let (delegated, plan) = state.delegate().unwrap();
        assert_eq!(plan.range_requests(), MAX_RANGES - 1);
        assert_eq!(plan.stream_bytes(), MAX_STREAM - 1024);
        assert_eq!(plan.terminal_reserve(), 1640);
        assert_eq!(plan.policy_version(), 1);
        assert!(matches!(delegated.delegate(), Err(BudgetFailure::Closed)));
        assert!(matches!(
            delegated.admit(true, false, 1),
            Err(BudgetFailure::Closed)
        ));
        let full = RangeIpcState::new()
            .admit(false, false, MAX_STREAM - TERMINAL)
            .unwrap();
        assert!(matches!(
            full.admit(false, false, 1),
            Err(BudgetFailure::Limit)
        ));
        let done = full.admit(false, true, TERMINAL).unwrap();
        assert!(matches!(done.delegate(), Err(BudgetFailure::Limit)));
    }
    #[test]
    fn ranges_and_complete_frame_bytes_refuse_without_mutating_the_old_state() {
        let old = RangeIpcState::new();
        assert!(matches!(
            old.admit(true, false, u64::MAX),
            Err(BudgetFailure::Limit)
        ));
        assert_eq!(old.bytes_used, 0);
        assert_eq!(old.ranges_used, 0);
        let mut state = old;
        for _ in 0..MAX_RANGES {
            state = state.admit(true, false, 1).unwrap();
        }
        assert!(matches!(
            state.admit(true, false, 1),
            Err(BudgetFailure::Limit)
        ));
        assert!(matches!(state.delegate(), Err(BudgetFailure::Limit)));
    }
}
