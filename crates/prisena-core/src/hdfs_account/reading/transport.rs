//! Original cumulative assignments for the matching NN-RPC/DN-segment domain.
//!
//! Legacy Host KDC-exchange/NN-connection units remain separate actual facts.
//! This module does not resolve whether a whole-operation physical policy must
//! include KDC. It exports no admitted wire Budget or native import constructor.

use super::{HostReadEscrow, ReadingOperationAccount};
use crate::hdfs_account::{
    AGGREGATE_LIMITS, AssignedSnapshot, BudgetFailure, BudgetResult, Live, OPERATION_LIMITS,
    OperationAccount, Permit, SpendingSnapshot, lock,
};
use prisena_format_plugin_contract::hdfs_reader::{Budget, Operation};
use std::sync::Arc;

/// Upper admissions, not observed work or a new source/transport capability.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RpcClaims {
    pub calls: u32,
    pub attempts: u32,
    pub socket_stream_bytes: u64,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DnClaims {
    pub segments: u32,
    pub attempts: u32,
    pub decoded_bytes: u64,
    pub socket_stream_bytes: u64,
}
/// Explicitly disjoint payload and final-control upper assignments.
/// No method lends final-control claims to payload or refunds an unused share.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReaderTransportPlan {
    pub namenode: RpcClaims,
    pub datanode: DnClaims,
    pub final_control: RpcClaims,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RpcSegmentTotals {
    pub logical_calls_and_segments: u32,
    pub rpc_and_segment_attempts: u32,
    pub decoded_dn_bytes: u64,
    pub hdfs_socket_stream_bytes: u64,
}
impl RpcSegmentTotals {
    fn add(self, other: Self) -> BudgetResult<Self> {
        Ok(Self {
            logical_calls_and_segments: self
                .logical_calls_and_segments
                .checked_add(other.logical_calls_and_segments)
                .ok_or(BudgetFailure::Limit)?,
            rpc_and_segment_attempts: self
                .rpc_and_segment_attempts
                .checked_add(other.rpc_and_segment_attempts)
                .ok_or(BudgetFailure::Limit)?,
            decoded_dn_bytes: self
                .decoded_dn_bytes
                .checked_add(other.decoded_dn_bytes)
                .ok_or(BudgetFailure::Limit)?,
            hdfs_socket_stream_bytes: self
                .hdfs_socket_stream_bytes
                .checked_add(other.hdfs_socket_stream_bytes)
                .ok_or(BudgetFailure::Limit)?,
        })
    }
    fn fits(self, class: Operation) -> bool {
        let (logical, attempts, decoded, stream) = class.ceilings();
        self.logical_calls_and_segments <= logical
            && self.rpc_and_segment_attempts <= attempts
            && self.decoded_dn_bytes <= decoded
            && self.hdfs_socket_stream_bytes <= stream
    }
}
impl RpcClaims {
    fn totals(self) -> RpcSegmentTotals {
        RpcSegmentTotals {
            logical_calls_and_segments: self.calls,
            rpc_and_segment_attempts: self.attempts,
            decoded_dn_bytes: 0,
            hdfs_socket_stream_bytes: self.socket_stream_bytes,
        }
    }
}
impl DnClaims {
    fn totals(self) -> RpcSegmentTotals {
        RpcSegmentTotals {
            logical_calls_and_segments: self.segments,
            rpc_and_segment_attempts: self.attempts,
            decoded_dn_bytes: self.decoded_bytes,
            hdfs_socket_stream_bytes: self.socket_stream_bytes,
        }
    }
}
impl ReaderTransportPlan {
    fn totals(self) -> BudgetResult<RpcSegmentTotals> {
        self.namenode
            .totals()
            .add(self.datanode.totals())?
            .add(self.final_control.totals())
    }
    fn matches_request(self, request: Budget) -> BudgetResult<()> {
        request
            .validate()
            .map_err(|_| BudgetFailure::InvalidClaim)?;
        let total = self.totals()?;
        if total.logical_calls_and_segments != request.logical_calls_and_segments
            || total.rpc_and_segment_attempts != request.physical_attempts
            || total.decoded_dn_bytes != request.decoded_dn_bytes
            || total.hdfs_socket_stream_bytes != request.socket_stream_bytes
            || self.final_control.calls != u32::from(request.final_control_calls)
            || self.final_control.attempts != u32::from(request.final_control_attempts)
            || self.final_control.socket_stream_bytes != request.final_control_stream_bytes
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        Ok(())
    }
}

/// Stored INSIDE the actual original OperationState, never in another account,
/// pool/global or unrelated mutex. Its control is included in OperationInner's
/// actual before-construction size quote.
#[derive(Clone, Copy)]
pub(in crate::hdfs_account) struct ReadingTransportState {
    class: Operation,
    host_nn: RpcClaims,
    reader: Option<ReaderTransportPlan>,
}
impl ReadingTransportState {
    pub(in crate::hdfs_account) fn new(class: Operation) -> Self {
        Self {
            class,
            host_nn: RpcClaims::default(),
            reader: None,
        }
    }
    pub(in crate::hdfs_account) fn with_host_assignment(
        mut self,
        actual: AssignedSnapshot,
    ) -> BudgetResult<Self> {
        // Existing max_calls is the non-retrying Host transport's whole RPC
        // upper. Burn its FULL upper against both logical-call and RPC-attempt
        // assignment domains, not its one NN-connection count. Unused claims
        // stay burned. This is conservative admission, not observed progress.
        self.host_nn = RpcClaims {
            calls: actual.nn_calls,
            attempts: actual.nn_calls,
            socket_stream_bytes: actual.nn_stream_bytes,
        };
        if !self.totals()?.fits(self.class) {
            return Err(BudgetFailure::Limit);
        }
        Ok(self)
    }
    fn totals(self) -> BudgetResult<RpcSegmentTotals> {
        self.host_nn.totals().add(
            self.reader
                .map(ReaderTransportPlan::totals)
                .transpose()?
                .unwrap_or_default(),
        )
    }
    fn assign_reader(mut self, plan: ReaderTransportPlan) -> BudgetResult<Self> {
        if self.reader.is_some() {
            return Err(BudgetFailure::Closed);
        }
        self.reader = Some(plan);
        if !self.totals()?.fits(self.class) {
            return Err(BudgetFailure::Limit);
        }
        Ok(self)
    }
}

/// Snapshot of matching-domain assignments and separate original legacy facts.
/// There is intentionally no whole-operation "remaining physical" number.
#[derive(Clone, Copy, Debug)]
pub struct ReadingTransportSnapshot {
    pub class: Operation,
    pub host_nn_rpc_claims: RpcClaims,
    pub reader: Option<ReaderTransportPlan>,
    pub rpc_segment_assignments: RpcSegmentTotals,
    pub legacy_assigned: AssignedSnapshot,
    pub legacy_spent: SpendingSnapshot,
}
impl OperationAccount {
    pub fn reading_transport_snapshot(&self) -> BudgetResult<Option<ReadingTransportSnapshot>> {
        let operation = lock(&self.0.state);
        operation
            .reading_transport
            .map(|state| {
                Ok(ReadingTransportSnapshot {
                    class: state.class,
                    host_nn_rpc_claims: state.host_nn,
                    reader: state.reader,
                    rpc_segment_assignments: state.totals()?,
                    legacy_assigned: operation.assigned,
                    legacy_spent: operation.spent,
                })
            })
            .transpose()
    }
}
impl ReadingOperationAccount {
    /// Burn exactly one disjoint Reader plan in the ACTUAL original operation,
    /// atomically with its real controller Permit. Earlier and later original
    /// Host NN admissions compete against the same matching-domain class cap.
    /// Native whole-allowance export, KDC unit binding and import remain closed.
    pub fn assign_reader_transport(
        &self,
        plan: ReaderTransportPlan,
    ) -> BudgetResult<ReaderTransportAllocation> {
        plan.matches_request(self.frozen.requested_reader_budget)?;
        let claim = Live {
            bytes: std::mem::size_of::<ReaderTransportAllocation>()
                .checked_add(std::mem::size_of::<Permit>())
                .ok_or(BudgetFailure::Limit)?,
            ..Live::default()
        };
        let mut aggregate = lock(&self.original.0.aggregate.state);
        let mut operation = lock(&self.original.0.state);
        self.frozen.checkpoint()?;
        self.original.check_state(&operation)?;
        if aggregate.fault {
            return Err(BudgetFailure::Accounting);
        }
        let current = operation
            .reading_transport
            .ok_or(BudgetFailure::InvalidClaim)?;
        let next_transport = current.assign_reader(plan)?;
        let aggregate_next = aggregate
            .live
            .add(claim)
            .filter(|live| live.fits(AGGREGATE_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        let operation_next = operation
            .live
            .add(claim)
            .filter(|live| live.fits(OPERATION_LIMITS))
            .ok_or(BudgetFailure::Limit)?;
        // One commit after all fallible checks. No previous Host assignment or
        // actual spending is reset, subtracted, copied into a fresh account or
        // turned into an importer claim. Original admission remains unchanged.
        aggregate.live = aggregate_next;
        aggregate.peak = aggregate.peak.maximum(aggregate_next);
        operation.live = operation_next;
        operation.peak = operation.peak.maximum(operation_next);
        operation.reading_transport = Some(next_transport);
        drop(operation);
        drop(aggregate);
        Ok(ReaderTransportAllocation {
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

/// Actual burned matching-domain claims with real original controller payment.
/// No Clone, native source/credential authority, admitted wire-Budget conversion,
/// importer constructor or transport/finalization/refund receipt is provided.
#[must_use]
pub struct ReaderTransportAllocation {
    original: OperationAccount,
    plan: ReaderTransportPlan,
    _payment: Permit,
}
impl ReaderTransportAllocation {
    pub fn plan(&self) -> ReaderTransportPlan {
        self.plan
    }
    pub fn current_snapshot(&self) -> BudgetResult<ReadingTransportSnapshot> {
        self.original
            .reading_transport_snapshot()?
            .ok_or(BudgetFailure::Accounting)
    }
    /// Actual original-account identity, never an equal string or wire echo.
    /// This is funding composition only, not source/Generation authorization.
    pub fn belongs_to_escrow(&self, escrow: &HostReadEscrow) -> bool {
        Arc::ptr_eq(
            self.original.0.0.as_ref().expect("live original account"),
            escrow
                .original
                .0
                .0
                .as_ref()
                .expect("live original escrow account"),
        )
    }
}

#[cfg(test)]
mod normal_tests {
    use super::*;
    use crate::hdfs_account::HdfsAggregate;
    use crate::hdfs_account::reading::FrozenReadingOperation;
    use prisena_hdfs_nn::ConnectionAllowance;
    use std::time::{Duration, Instant};

    fn request() -> Budget {
        Budget {
            operation: Operation::Open,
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
    fn reading() -> ReadingOperationAccount {
        let start = Instant::now();
        let frozen =
            FrozenReadingOperation::freeze(start, start + Duration::from_secs(60), request())
                .unwrap();
        HdfsAggregate::global()
            .begin_reading_operation(frozen)
            .unwrap()
    }
    fn plan() -> ReaderTransportPlan {
        ReaderTransportPlan {
            namenode: RpcClaims {
                calls: 1,
                attempts: 1,
                socket_stream_bytes: 1024,
            },
            datanode: DnClaims {
                segments: 2,
                attempts: 2,
                decoded_bytes: 1024,
                socket_stream_bytes: 2048,
            },
            final_control: RpcClaims {
                calls: 1,
                attempts: 1,
                socket_stream_bytes: 1024,
            },
        }
    }
    fn host_nn(calls: u32) -> ConnectionAllowance {
        ConnectionAllowance {
            max_calls: calls,
            max_stream_bytes: 1024,
            max_admitted_logical_bytes: 1024,
        }
    }

    #[test]
    fn normal_host_nn_and_reader_claims_share_one_original_matching_domain() {
        let _nn_serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let reading = reading();
        let original = reading.preparation_account().clone();
        let kdc = original.reserve_kdc_exchange(512).unwrap();
        let nn = original.begin_nn(host_nn(2)).unwrap();
        let before = original.snapshot();
        let allocation = reading.assign_reader_transport(plan()).unwrap();
        let snapshot = allocation.current_snapshot().unwrap();
        assert_eq!(snapshot.host_nn_rpc_claims.calls, 2);
        assert_eq!(snapshot.host_nn_rpc_claims.attempts, 2);
        assert_eq!(
            snapshot.rpc_segment_assignments.logical_calls_and_segments,
            6
        );
        assert_eq!(snapshot.rpc_segment_assignments.rpc_and_segment_attempts, 6);
        assert_eq!(
            snapshot.rpc_segment_assignments.hdfs_socket_stream_bytes,
            5120
        );
        assert_eq!(snapshot.legacy_assigned, before.assigned);
        assert_eq!(snapshot.legacy_spent, before.spent);
        // Legacy units stay one KDC exchange plus one NN connection. Neither
        // is relabelled as this typed domain's six RPC/segment attempt claims.
        assert_eq!(snapshot.legacy_assigned.physical_attempts, 2);
        assert_eq!(snapshot.legacy_assigned.kdc_exchanges, 1);
        assert_eq!(snapshot.legacy_assigned.kdc_stream_bytes, 512);
        assert_eq!(snapshot.reader.unwrap().final_control, plan().final_control);
        drop(allocation);
        let after = original.reading_transport_snapshot().unwrap().unwrap();
        assert_eq!(after.reader, Some(plan())); // unused claims remain burned
        assert_eq!(original.snapshot().live, before.live);
        assert_eq!(original.snapshot().spent, before.spent);
        drop((nn, kdc));
    }

    #[test]
    fn normal_later_host_nn_admission_preserves_burned_reader_assignments() {
        let _nn_serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let reading = reading();
        let original = reading.preparation_account().clone();
        let allocation = reading.assign_reader_transport(plan()).unwrap();
        drop(allocation);
        let nn = original.begin_nn(host_nn(3)).unwrap();
        let snapshot = original.reading_transport_snapshot().unwrap().unwrap();
        assert_eq!(snapshot.reader, Some(plan()));
        assert_eq!(snapshot.host_nn_rpc_claims.calls, 3);
        assert_eq!(
            snapshot.rpc_segment_assignments.logical_calls_and_segments,
            7
        );
        assert_eq!(snapshot.rpc_segment_assignments.rpc_and_segment_attempts, 7);
        assert_eq!(snapshot.legacy_assigned.physical_attempts, 1);
        assert_eq!(snapshot.legacy_spent, SpendingSnapshot::default());
        assert!(!original.snapshot().admission_closed);
        assert!(!original.snapshot().accounting_fault);
        drop(nn);
        assert_eq!(
            original
                .reading_transport_snapshot()
                .unwrap()
                .unwrap()
                .reader,
            Some(plan())
        );
    }
}
