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
use prisena_format_plugin_contract::hdfs_reader_source::LegacyNnShares;
use prisena_format_plugin_contract::reader_dial::Phase;
use prisena_format_plugin_contract::reader_test_observation::PROBE_ATTEMPTS;
use prisena_hdfs_nn::ConnectionAllowance;
use std::{cell::Cell, sync::Arc};
mod range_ipc;
pub(crate) use range_ipc::ReaderRangeIpcAllocation;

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
    native_startup_reserved: bool,
    range_ipc: range_ipc::RangeIpcState,
}
impl ReadingTransportState {
    pub(in crate::hdfs_account) fn new(class: Operation) -> Self {
        Self {
            class,
            host_nn: RpcClaims::default(),
            reader: None,
            native_startup_reserved: false,
            range_ipc: range_ipc::RangeIpcState::new(),
        }
    }
    /// One physical Reader attempt per original Job. This admission remains
    /// burned when its live startup payments later retire; no retry regenerates
    /// an identical Reader/correlation from the same original account.
    pub(in crate::hdfs_account) fn with_native_startup(mut self) -> BudgetResult<Self> {
        if self.native_startup_reserved {
            return Err(BudgetFailure::Closed);
        }
        self.native_startup_reserved = true;
        Ok(self)
    }
    pub(in crate::hdfs_account) fn with_host_assignment(
        mut self,
        allowance: ConnectionAllowance,
    ) -> BudgetResult<Self> {
        // Existing max_calls is the non-retrying Host transport's whole RPC
        // upper. Burn its FULL upper against both logical-call and RPC-attempt
        // assignment domains, not its one NN-connection count. Unused claims
        // stay burned. This is conservative admission, not observed progress.
        // Original legacy totals may already include the Reader's burned
        // subshares. Only this actual Host admission enters host_nn; deriving
        // it from the whole legacy snapshot would count Reader claims twice.
        self.host_nn.calls = self
            .host_nn
            .calls
            .checked_add(allowance.max_calls)
            .ok_or(BudgetFailure::Limit)?;
        self.host_nn.attempts = self
            .host_nn
            .attempts
            .checked_add(allowance.max_calls)
            .ok_or(BudgetFailure::Limit)?;
        self.host_nn.socket_stream_bytes = self
            .host_nn
            .socket_stream_bytes
            .checked_add(allowance.max_stream_bytes)
            .ok_or(BudgetFailure::Limit)?;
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
        self.assign_reader(plan, None)
    }

    /// HD-13: burn both domains in the same original commit before any Host
    /// preparation or Reader handoff can consume their remaining headroom.
    /// Descriptive wire values cannot construct the returned paid owner.
    pub fn assign_reader_transport_and_legacy(
        &self,
        plan: ReaderTransportPlan,
        legacy: LegacyNnShares,
    ) -> BudgetResult<ReaderTransportAllocation> {
        self.assign_reader(plan, Some(legacy))
    }

    fn assign_reader(
        &self,
        plan: ReaderTransportPlan,
        legacy: Option<LegacyNnShares>,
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
        let next_assigned = match legacy {
            Some(shares) => burn_legacy(operation.assigned, shares)?,
            None => operation.assigned,
        };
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
        operation.assigned = next_assigned;
        drop(operation);
        drop(aggregate);
        Ok(ReaderTransportAllocation {
            original: self.original.clone(),
            plan,
            legacy,
            dials: Cell::new(DialAssignments::default()),
            _payment: Permit {
                operation: self.original.clone(),
                claim,
                nn_unreserved: 0,
            },
        })
    }
}

#[derive(Clone, Copy, Default)]
struct DialAssignments {
    // NN payload, DN payload and the independent final NN share.
    attempts: [u32; 3],
    probes: u8,
}

/// Actual burned matching-domain claims with real original controller payment.
/// No Clone, native source/credential authority, admitted wire-Budget conversion,
/// importer constructor or transport/finalization/refund receipt is provided.
#[must_use]
pub struct ReaderTransportAllocation {
    original: OperationAccount,
    plan: ReaderTransportPlan,
    legacy: Option<LegacyNnShares>,
    dials: Cell<DialAssignments>,
    _payment: Permit,
}
/// Affine custody of the Reader escrow behind one actual connected socket.
/// Only the Host dial driver can retain it until close or process retirement.
#[must_use]
pub(crate) struct ReaderDialPermit {
    _startup: super::ReaderStartupDebit,
}

impl ReaderTransportAllocation {
    pub(crate) fn authorize_dial(
        &self,
        escrow: &HostReadEscrow,
        phase: Phase,
        armed: bool,
    ) -> BudgetResult<ReaderDialPermit> {
        let startup = escrow
            .startup
            .as_ref()
            .filter(|startup| {
                startup.is_native() && startup.matches(&self.original, escrow.correlation())
            })
            .ok_or(BudgetFailure::InvalidClaim)?;
        if !self.belongs_to_escrow(escrow) {
            return Err(BudgetFailure::InvalidClaim);
        }
        self.admit_dial(phase, armed)?;
        // The original escrow already covers this socket's selected capacity
        // and active slot. The Host driver separately prepays its own work.
        Ok(ReaderDialPermit {
            _startup: startup.retain(),
        })
    }

    pub fn plan(&self) -> ReaderTransportPlan {
        self.plan
    }
    /// This reports only subshares actually burned by the same original commit.
    /// It is not a new allowance or evidence of remote delivery/retirement.
    pub fn legacy(&self) -> Option<LegacyNnShares> {
        self.legacy
    }
    /// Consume one physical connection from the original's already assigned
    /// Reader shares. The Reader's protocol counters mirror this issuance.
    /// Dropping a socket, refusing a connection or ending the Job never resets it.
    fn admit_dial(&self, phase: Phase, armed: bool) -> BudgetResult<()> {
        self.original.checkpoint()?;
        let legacy = self.legacy.ok_or(BudgetFailure::InvalidClaim)?;
        let mut dials = self.dials.get();
        let (index, limit) = match phase {
            Phase::NameNode => (
                0,
                self.plan.namenode.attempts.min(legacy.payload.connections),
            ),
            Phase::DataNode => (
                1,
                self.plan
                    .datanode
                    .attempts
                    .checked_sub(if armed { PROBE_ATTEMPTS } else { 0 })
                    .ok_or(BudgetFailure::InvalidClaim)?,
            ),
            Phase::FinalNameNode => (
                2,
                self.plan
                    .final_control
                    .attempts
                    .min(legacy.final_control.connections),
            ),
            Phase::ProbeNameNode | Phase::ProbeDataNode => {
                let probe = if phase == Phase::ProbeNameNode { 1 } else { 2 };
                if !armed || dials.attempts != [0; 3] || dials.probes & probe != 0 {
                    return Err(BudgetFailure::InvalidClaim);
                }
                // Both positive probes use the explicit finite test allocation.
                // The Reader independently counts the five remaining syscalls.
                if self.plan.datanode.attempts < PROBE_ATTEMPTS {
                    return Err(BudgetFailure::InvalidClaim);
                }
                dials.probes |= probe;
                self.dials.set(dials);
                return Ok(());
            }
        };
        if index != 2 && dials.attempts[2] != 0 {
            return Err(BudgetFailure::Closed);
        }
        dials.attempts[index] = dials.attempts[index]
            .checked_add(1)
            .filter(|issued| *issued <= limit)
            .ok_or(BudgetFailure::Limit)?;
        self.dials.set(dials);
        Ok(())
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

fn burn_legacy(
    mut assigned: AssignedSnapshot,
    shares: LegacyNnShares,
) -> BudgetResult<AssignedSnapshot> {
    use crate::hdfs_account::{
        NN_CALL_CEILING, NN_LOGICAL_CEILING, NN_STREAM_CEILING, PHYSICAL_ATTEMPT_CEILING,
    };
    for share in [shares.payload, shares.final_control] {
        if share.connections == 0
            || share.calls == 0
            || share.stream_bytes == 0
            || share.logical_bytes == 0
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        assigned.physical_attempts = assigned
            .physical_attempts
            .checked_add(share.connections)
            .filter(|n| *n <= PHYSICAL_ATTEMPT_CEILING)
            .ok_or(BudgetFailure::Limit)?;
        assigned.nn_connections = assigned
            .nn_connections
            .checked_add(share.connections)
            .filter(|n| *n <= PHYSICAL_ATTEMPT_CEILING)
            .ok_or(BudgetFailure::Limit)?;
        assigned.nn_calls = assigned
            .nn_calls
            .checked_add(share.calls)
            .filter(|n| *n <= NN_CALL_CEILING)
            .ok_or(BudgetFailure::Limit)?;
        assigned.nn_stream_bytes = assigned
            .nn_stream_bytes
            .checked_add(share.stream_bytes)
            .filter(|n| *n <= NN_STREAM_CEILING)
            .ok_or(BudgetFailure::Limit)?;
        assigned.nn_logical_bytes = assigned
            .nn_logical_bytes
            .checked_add(share.logical_bytes)
            .filter(|n| *n <= NN_LOGICAL_CEILING)
            .ok_or(BudgetFailure::Limit)?;
    }
    Ok(assigned)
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
    pub(super) fn reading() -> ReadingOperationAccount {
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

    fn legacy() -> LegacyNnShares {
        use prisena_format_plugin_contract::hdfs_reader_source::LegacyNnShare;
        LegacyNnShares {
            payload: LegacyNnShare {
                connections: 1,
                calls: 1,
                stream_bytes: 1024,
                logical_bytes: 1024,
            },
            final_control: LegacyNnShare {
                connections: 1,
                calls: 1,
                stream_bytes: 1024,
                logical_bytes: 1024,
            },
        }
    }

    #[test]
    fn reader_legacy_and_matching_assignments_burn_atomically_before_host_work() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let reading = reading();
        let original = reading.preparation_account().clone();
        let baseline = original.snapshot();
        let allocation = reading
            .assign_reader_transport_and_legacy(plan(), legacy())
            .unwrap();
        assert_eq!(allocation.legacy(), Some(legacy()));
        let first = allocation.current_snapshot().unwrap();
        assert_eq!(first.host_nn_rpc_claims, RpcClaims::default());
        assert_eq!(first.rpc_segment_assignments.logical_calls_and_segments, 4);
        assert_eq!(first.legacy_assigned.nn_connections, 2);
        assert_eq!(first.legacy_assigned.physical_attempts, 2);
        assert_eq!(first.legacy_assigned.nn_calls, 2);
        assert_eq!(first.legacy_assigned.nn_stream_bytes, 2048);
        let kdc = original.reserve_kdc_exchange(512).unwrap();
        let nn = original.begin_nn(host_nn(1)).unwrap();
        let used = allocation.current_snapshot().unwrap();
        assert_eq!(used.host_nn_rpc_claims.calls, 1);
        assert_eq!(used.host_nn_rpc_claims.socket_stream_bytes, 1024);
        assert_eq!(used.rpc_segment_assignments.logical_calls_and_segments, 5);
        assert_eq!(used.rpc_segment_assignments.hdfs_socket_stream_bytes, 5120);
        assert_eq!(used.legacy_assigned.physical_attempts, 4);
        assert_eq!(used.legacy_assigned.nn_connections, 3);
        assert_eq!(used.legacy_assigned.kdc_exchanges, 1);
        assert_eq!(used.legacy_assigned.nn_stream_bytes, 3072);
        drop((nn, kdc, allocation));
        let retired = original.snapshot();
        assert_eq!(retired.live, baseline.live);
        assert_eq!(
            retired.assigned, used.legacy_assigned,
            "unused assigned shares stay burned"
        );
        assert_eq!(retired.spent, baseline.spent);
        assert!(matches!(
            reading.assign_reader_transport_and_legacy(plan(), legacy()),
            Err(BudgetFailure::Closed)
        ));
    }

    #[test]
    fn reader_dials_consume_disjoint_shares_without_assigning_a_second_balance() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let reading = reading();
        let original = reading.preparation_account().clone();
        let allocation = reading
            .assign_reader_transport_and_legacy(plan(), legacy())
            .unwrap();
        let before = original.snapshot();

        assert_eq!(
            allocation.admit_dial(Phase::ProbeNameNode, false),
            Err(BudgetFailure::InvalidClaim)
        );
        assert_eq!(allocation.admit_dial(Phase::NameNode, false), Ok(()));
        assert_eq!(
            allocation.admit_dial(Phase::NameNode, false),
            Err(BudgetFailure::Limit)
        );
        assert_eq!(allocation.admit_dial(Phase::DataNode, false), Ok(()));
        assert_eq!(allocation.admit_dial(Phase::DataNode, false), Ok(()));
        assert_eq!(
            allocation.admit_dial(Phase::DataNode, false),
            Err(BudgetFailure::Limit)
        );
        assert_eq!(allocation.admit_dial(Phase::FinalNameNode, false), Ok(()));
        assert_eq!(
            allocation.admit_dial(Phase::DataNode, false),
            Err(BudgetFailure::Closed)
        );
        assert_eq!(
            allocation.admit_dial(Phase::FinalNameNode, false),
            Err(BudgetFailure::Limit)
        );
        assert_eq!(original.snapshot().assigned, before.assigned);
        assert_eq!(original.snapshot().live, before.live);
    }

    #[test]
    fn armed_dials_use_only_the_two_positive_probe_attempts() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let mut requested = request();
        requested.physical_attempts += PROBE_ATTEMPTS;
        let mut selected = plan();
        selected.datanode.attempts += PROBE_ATTEMPTS;
        let start = Instant::now();
        let frozen =
            FrozenReadingOperation::freeze(start, start + Duration::from_secs(60), requested)
                .unwrap();
        let reading = HdfsAggregate::global()
            .begin_reading_operation(frozen)
            .unwrap();
        let allocation = reading
            .assign_reader_transport_and_legacy(selected, legacy())
            .unwrap();

        assert_eq!(allocation.admit_dial(Phase::ProbeNameNode, true), Ok(()));
        assert_eq!(
            allocation.admit_dial(Phase::ProbeNameNode, true),
            Err(BudgetFailure::InvalidClaim)
        );
        assert_eq!(allocation.admit_dial(Phase::ProbeDataNode, true), Ok(()));
        assert_eq!(allocation.admit_dial(Phase::DataNode, true), Ok(()));
        assert_eq!(allocation.admit_dial(Phase::DataNode, true), Ok(()));
        assert_eq!(
            allocation.admit_dial(Phase::DataNode, true),
            Err(BudgetFailure::Limit)
        );
        assert_eq!(allocation.admit_dial(Phase::FinalNameNode, true), Ok(()));
    }

    #[test]
    fn reader_legacy_refusal_does_not_partially_commit_matching_or_live_credit() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let reading = reading();
        let original = reading.preparation_account().clone();
        let before = original.snapshot();
        let mut over = legacy();
        over.payload.stream_bytes = 32 * 1024 * 1024;
        assert!(matches!(
            reading.assign_reader_transport_and_legacy(plan(), over),
            Err(BudgetFailure::Limit)
        ));
        let refused = original.snapshot();
        assert_eq!(refused.live, before.live);
        assert_eq!(refused.assigned, before.assigned);
        assert_eq!(refused.spent, before.spent);
        assert!(
            original
                .reading_transport_snapshot()
                .unwrap()
                .unwrap()
                .reader
                .is_none()
        );
        // The rejected attempt did not consume the one original assignment.
        let accepted = reading
            .assign_reader_transport_and_legacy(plan(), legacy())
            .unwrap();
        drop(accepted);
        let mut over_host = host_nn(1);
        over_host.max_stream_bytes = 32 * 1024 * 1024;
        assert!(matches!(
            original.begin_nn(over_host),
            Err(BudgetFailure::Limit)
        ));
        assert_eq!(original.snapshot().assigned.nn_stream_bytes, 2048);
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
