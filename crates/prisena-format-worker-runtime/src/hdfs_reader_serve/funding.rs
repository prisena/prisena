//! Enforcement of the explicit original Host predebit, never a fresh allowance.
use super::{Failure, Result, monotonic_ns};
use prisena_format_plugin_contract::hdfs_reader_source::{
    MeasuredLayout, ReaderLayoutProfile, ReaderLayouts,
};
use prisena_format_plugin_contract::hdfs_reader_startup_shape::ReaderProfileVerificationScratch;
use prisena_format_plugin_contract::{
    hdfs_reader::{Bootstrap, Correlation},
    hdfs_reader_source::{DnShare, Grant, LegacyNnShare, RpcShare},
};
use prisena_hdfs_auth::reader_supply;
use prisena_hdfs_dn as dn;
use prisena_hdfs_file_observation as observation;
use prisena_hdfs_nn as nn;
use std::{
    mem::size_of,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};

pub(super) const NN_LOGICAL_BYTES_PER_ATTEMPT: u64 = 8 * 1024 * 1024;
pub(super) const NN_STREAM_BYTES_PER_ATTEMPT_CEILING: u64 = 64 * 1024 * 1024;
const ARC_HEADER_BYTES: usize = 2 * size_of::<usize>();
#[cfg(target_os = "macos")]
const MUTEX_BACKING_BYTES: usize = 71;
#[cfg(not(target_os = "macos"))]
const MUTEX_BACKING_BYTES: usize = 0;
const TOOLCHAIN: &str = include_str!("../../../../rust-toolchain.toml");
const WORKSPACE: &str = include_str!("../../../../Cargo.toml");
const fn contains(input: &[u8], text: &[u8]) -> bool {
    let mut i = 0;
    while i + text.len() <= input.len() {
        let mut j = 0;
        while j < text.len() && input[i + j] == text[j] {
            j += 1;
        }
        if j == text.len() {
            return true;
        }
        i += 1;
    }
    false
}
const _: () = assert!(contains(TOOLCHAIN.as_bytes(), b"channel = \"1.98.1\""));
const _: () = assert!(contains(
    WORKSPACE.as_bytes(),
    b"tokio = { version = \"=1.53.1\""
));

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Live {
    pub bytes: usize,
    pub kerberos: usize,
    pub ipc: usize,
    pub nn: u8,
    pub dn: u8,
    pub tasks: u8,
    pub queues: u8,
}
impl Live {
    fn add(self, other: Self) -> Option<Self> {
        Some(Self {
            bytes: self.bytes.checked_add(other.bytes)?,
            kerberos: self.kerberos.checked_add(other.kerberos)?,
            ipc: self.ipc.checked_add(other.ipc)?,
            nn: self.nn.checked_add(other.nn)?,
            dn: self.dn.checked_add(other.dn)?,
            tasks: self.tasks.checked_add(other.tasks)?,
            queues: self.queues.checked_add(other.queues)?,
        })
    }
    fn sub(self, other: Self) -> Option<Self> {
        Some(Self {
            bytes: self.bytes.checked_sub(other.bytes)?,
            kerberos: self.kerberos.checked_sub(other.kerberos)?,
            ipc: self.ipc.checked_sub(other.ipc)?,
            nn: self.nn.checked_sub(other.nn)?,
            dn: self.dn.checked_sub(other.dn)?,
            tasks: self.tasks.checked_sub(other.tasks)?,
            queues: self.queues.checked_sub(other.queues)?,
        })
    }
    fn fits(self, grant: Grant) -> bool {
        self.bytes as u64 <= grant.predebited.live_bytes
            && self.kerberos as u64 <= grant.predebited.kerberos_bytes
            && self.ipc as u64 <= grant.predebited.ipc_live_bytes
            && self.nn <= grant.predebited.namenode_channels
            && self.dn <= grant.predebited.datanode_attempts
            && self.tasks <= grant.predebited.owned_tasks
            && self.queues <= grant.predebited.queued_operations
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Spent {
    pub nn_calls: u64,
    pub legacy_nn_connections_assigned: u64,
    pub legacy_nn_calls_assigned: u64,
    pub legacy_nn_stream_assigned: u64,
    pub legacy_nn_logical_assigned: u64,
    pub matching_nn_calls_assigned: u64,
    pub matching_nn_attempts_assigned: u64,
    pub matching_nn_stream_assigned: u64,
    pub matching_dn_segments_assigned: u64,
    pub matching_dn_attempts_assigned: u64,
    pub matching_dn_decoded_assigned: u64,
    pub matching_dn_stream_assigned: u64,
    pub nn_sent: u64,
    pub nn_received: u64,
    pub dn_sent: u64,
    pub dn_received: u64,
    pub dn_attempts: u64,
    pub decoded_admitted: u64,
    pub sent: u64,
    pub received: u64,
    pub logical: u64,
    pub logical_delivered: u64,
    pub legacy_nn_logical_admitted: u64,
    pub packet_received: u64,
    pub packet_validated: u64,
    pub checksums: u64,
    pub dn_quarantine_bytes: u64,
    pub ipc_admitted: u64,
    pub ipc_received: u64,
    pub ipc_sent: u64,
    pub observation_bytes: u64,
    pub observation_fields: u64,
    pub wire_blocks: u64,
    pub content_blocks: u64,
    pub redundant_tails: u64,
    pub copied_blocks: u64,
    pub copied_private_bytes: u64,
}
struct State {
    // Actual allocated owners, never the mutually exclusive future floor.
    live: Live,
    peak: Live,
    transport_temporary: Live,
    transport_payments: [u32; 2],
    fault: bool,
    payload_closed: bool,
    namenode: RpcShare,
    datanode: DnShare,
    final_control: RpcShare,
    spent: Spent,
    ipc_remaining: u64,
    final_headroom: Option<Live>,
    final_phase: bool,
    #[cfg(feature = "hdfs-reader-test-barriers")]
    test_probe_active: bool,
    #[cfg(feature = "hdfs-reader-test-barriers")]
    test_probe_remaining: u32,
    #[cfg(feature = "hdfs-reader-test-barriers")]
    test_probe_used: u32,
    legacy_payload: LegacyNnShare,
    legacy_final: LegacyNnShare,
}
struct Inner {
    grant: Grant,
    state: Mutex<State>,
    canceled: AtomicBool,
}
/// Opaque, runtime-private: only the actual post-Hello inherited private lane
/// calls `from_private_grant`. The wire decoder cannot construct this owner.
#[derive(Clone)]
pub(super) struct Partition(Arc<Inner>);
/// Independently owning debit. Forgetting a permit keeps its local claim and
/// shared control alive; the Host's remote loan survives until actual reap.
#[derive(Clone, Copy)]
enum PaymentKind {
    Persistent,
    TransportTemporary(TransportPhase),
}
#[derive(Clone, Copy)]
enum TransportPhase {
    NameNode { final_control: bool },
    DataNode,
}
impl TransportPhase {
    fn slot(self) -> usize {
        usize::from(matches!(self, Self::DataNode))
    }
}
pub(super) struct Payment {
    inner: Arc<Inner>,
    claim: Live,
    kind: PaymentKind,
}
impl Drop for Payment {
    fn drop(&mut self) {
        let mut state = lock(&self.inner.state);
        let Some(live) = state.live.sub(self.claim) else {
            state.fault = true;
            return;
        };
        let mut counts = state.transport_payments;
        let temporary = match self.kind {
            PaymentKind::Persistent => state.transport_temporary,
            PaymentKind::TransportTemporary(phase) => {
                let Some(temporary) = state.transport_temporary.sub(self.claim) else {
                    state.fault = true;
                    return;
                };
                let slot = &mut counts[phase.slot()];
                let Some(count) = slot.checked_sub(1) else {
                    state.fault = true;
                    return;
                };
                *slot = count;
                temporary
            }
        };
        // Validate the whole retirement before releasing any original debt.
        state.live = live;
        state.transport_temporary = temporary;
        state.transport_payments = counts;
    }
}
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}
impl Partition {
    /// Caller has independently validated fixed inherited FDs, confined Hello,
    /// exact Start nonce and full Grant; its sender is the Host, not WebView or
    /// Format Worker. No public Budget-based constructor exists.
    pub(super) fn from_private_grant(grant: Grant, bootstrap: &Bootstrap) -> Result<Self> {
        let control = Live {
            bytes: partition_control_bytes(),
            ..Live::default()
        };
        let mut scratch = ReaderProfileVerificationScratch::new(selected_layout_profile()?);
        scratch
            .profile
            .encode(&mut scratch.frame, bootstrap, grant.supply_nonce)
            .map_err(|_| Failure::Limit)?;
        if ReaderLayoutProfile::digest(&scratch.frame) != grant.layout_profile_digest {
            return Err(Failure::Protocol);
        }
        let final_headroom = Live {
            bytes: usize::try_from(scratch.profile.final_reservation.bytes)
                .map_err(|_| Failure::Limit)?,
            kerberos: usize::try_from(scratch.profile.final_reservation.kerberos_bytes)
                .map_err(|_| Failure::Limit)?,
            ..Live::default()
        };
        let protected = control.add(final_headroom).ok_or(Failure::Limit)?;
        if !protected.fits(grant) {
            return Err(Failure::Limit);
        }
        // The imported predebit covers this exact original shared control BEFORE
        // Arc/mutex construction. Its baseline lasts through process retirement;
        // this local owner can never refund the Host's separate escrow.
        let state = State {
            live: control,
            peak: control,
            transport_temporary: Live::default(),
            transport_payments: [0; 2],
            fault: false,
            payload_closed: false,
            namenode: grant.transport.namenode,
            datanode: grant.transport.datanode,
            final_control: grant.transport.final_control,
            spent: Spent::default(),
            ipc_remaining: grant.ipc_stream_bytes,
            final_headroom: Some(final_headroom),
            final_phase: false,
            #[cfg(feature = "hdfs-reader-test-barriers")]
            test_probe_active: false,
            #[cfg(feature = "hdfs-reader-test-barriers")]
            test_probe_remaining: 0,
            #[cfg(feature = "hdfs-reader-test-barriers")]
            test_probe_used: 0,
            legacy_payload: grant.legacy_namenode.payload,
            legacy_final: grant.legacy_namenode.final_control,
        };
        let inner = Inner {
            grant,
            state: Mutex::new(state),
            canceled: AtomicBool::new(false),
        };
        drop(lock(&inner.state)); // warm the selected mutex backing under its original quote
        Ok(Self(Arc::new(inner)))
    }
    pub(super) fn checkpoint(&self) -> Result<()> {
        if self.0.canceled.load(Ordering::Acquire) {
            return Err(Failure::Canceled);
        }
        if monotonic_ns()? >= self.0.grant.local_deadline_ns {
            return Err(Failure::Expired);
        }
        if lock(&self.0.state).fault {
            return Err(Failure::Internal);
        }
        Ok(())
    }
    pub(super) fn cancel(&self) {
        self.0.canceled.store(true, Ordering::Release);
    }
    #[cfg(all(test, feature = "hdfs-reader-test-barriers"))]
    pub(super) fn test_barrier_phases(&self) -> (bool, bool) {
        let state = lock(&self.0.state);
        (state.payload_closed, state.final_phase)
    }
    pub(super) fn close_payload(&self) {
        lock(&self.0.state).payload_closed = true;
    }
    pub(super) fn begin_final(&self) -> Result<()> {
        #[cfg(feature = "hdfs-reader-test-barriers")]
        self.test_probe_idle()?;
        self.checkpoint()?;
        let mut state = lock(&self.0.state);
        if state.fault
            || !state.payload_closed
            || state.final_phase
            || state.live.nn != 0
            || state.live.dn != 0
            || state.transport_payments != [0; 2]
            || state.transport_temporary != Live::default()
        {
            return Err(Failure::Internal);
        }
        let hold = state.final_headroom.ok_or(Failure::Internal)?;
        if !state
            .live
            .add(hold)
            .is_some_and(|protected| protected.fits(self.0.grant))
        {
            return Err(Failure::Limit);
        }
        // The original Host predebit remains held. No temporary payload owner
        // survives this atomic transition; final allocations debit actual live
        // normally rather than adding this mutually exclusive peak a second time.
        state.final_headroom = None;
        state.final_phase = true;
        Ok(())
    }
    pub(super) fn native_retired(&self) -> bool {
        let state = lock(&self.0.state);
        #[cfg(feature = "hdfs-reader-test-barriers")]
        if state.test_probe_active {
            return false;
        }
        !state.fault
            && state.live.nn == 0
            && state.live.dn == 0
            && state.transport_payments == [0; 2]
            && state.transport_temporary == Live::default()
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn prepare_test_probe_attempts(&self) -> Result<()> {
        use prisena_format_plugin_contract::reader_test_observation::PROBE_ATTEMPTS;
        self.checkpoint()?;
        let mut state = lock(&self.0.state);
        let initial = self.0.grant.transport;
        let remaining = state
            .namenode
            .attempts
            .checked_sub(PROBE_ATTEMPTS)
            .filter(|remaining| *remaining >= state.namenode.calls)
            .ok_or(Failure::Limit)?;
        if state.payload_closed
            || state.final_phase
            || state.test_probe_active
            || state.test_probe_remaining != 0
            || state.test_probe_used != 0
            || state.live.nn != 0
            || state.live.dn != 0
            || state.transport_payments != [0; 2]
            || state.namenode != initial.namenode
            || state.datanode != initial.datanode
            || state.final_control != initial.final_control
            || state.spent.matching_nn_attempts_assigned != 0
            || state.spent.matching_dn_attempts_assigned != 0
            || initial
                .namenode
                .attempts
                .checked_add(initial.datanode.attempts)
                .and_then(|n| n.checked_add(initial.final_control.attempts))
                != Some(self.0.grant.predebited.physical_attempts)
        {
            return Err(Failure::Protocol);
        }
        // SAME original matching physical units are reclassified once before
        // transport, not minted from a wire amount or masqueraded as NN/KDC
        // permits. No logical/legacy/DN assignment or total cap is increased.
        state.namenode.attempts = remaining;
        state.test_probe_remaining = PROBE_ATTEMPTS;
        state.test_probe_active = true;
        Ok(())
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn admit_test_probe_attempt(&self) -> Result<()> {
        use prisena_format_plugin_contract::reader_test_observation::PROBE_ATTEMPTS;
        self.checkpoint()?;
        let mut state = lock(&self.0.state);
        if !state.test_probe_active
            || state.payload_closed
            || state.final_phase
            || state.live.nn != 0
            || state.live.dn != 0
            || state.transport_payments != [0; 2]
            || state
                .test_probe_remaining
                .checked_add(state.test_probe_used)
                != Some(PROBE_ATTEMPTS)
        {
            return Err(Failure::Protocol);
        }
        let remaining = state
            .test_probe_remaining
            .checked_sub(1)
            .ok_or(Failure::Limit)?;
        let used = state.test_probe_used.checked_add(1).ok_or(Failure::Limit)?;
        state.test_probe_remaining = remaining;
        state.test_probe_used = used;
        Ok(())
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn finish_test_probes(&self) -> Result<()> {
        use prisena_format_plugin_contract::reader_test_observation::PROBE_ATTEMPTS;
        let mut state = lock(&self.0.state);
        if state.fault
            || !state.test_probe_active
            || state
                .test_probe_remaining
                .checked_add(state.test_probe_used)
                != Some(PROBE_ATTEMPTS)
        {
            state.fault = true;
            return Err(Failure::Internal);
        }
        state.test_probe_active = false;
        // Unused test units remain burned, never restored to NN/DN shares.
        Ok(())
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn fault_test_probe(&self) {
        lock(&self.0.state).fault = true;
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub(super) fn test_probe_snapshot(&self) -> (Live, Live, u32) {
        let state = lock(&self.0.state);
        (state.live, state.peak, state.test_probe_used)
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    fn test_probe_idle(&self) -> Result<()> {
        if lock(&self.0.state).test_probe_active {
            Err(Failure::Protocol)
        } else {
            Ok(())
        }
    }
    pub(super) fn reserve(&self, claim: Live) -> Result<Payment> {
        self.reserve_payment(claim, PaymentKind::Persistent, None)
    }
    // Only the private transport adapters can classify a temporary owner.
    // All actual live claims still fit the original Grant before this class
    // lets serial transport work use capacity held for the later final NN.
    fn reserve_transport(
        &self,
        claim: Live,
        temporary: bool,
        phase: TransportPhase,
    ) -> Result<Payment> {
        self.reserve_payment(
            claim,
            if temporary {
                PaymentKind::TransportTemporary(phase)
            } else {
                PaymentKind::Persistent
            },
            Some(phase),
        )
    }
    fn reserve_payment(
        &self,
        mut claim: Live,
        kind: PaymentKind,
        transport: Option<TransportPhase>,
    ) -> Result<Payment> {
        self.checkpoint()?;
        claim.bytes = claim
            .bytes
            .checked_add(size_of::<Payment>())
            .ok_or(Failure::Limit)?;
        let mut state = lock(&self.0.state);
        if state.fault {
            return Err(Failure::Internal);
        }
        if let Some(phase) = transport {
            let closed = match phase {
                TransportPhase::NameNode {
                    final_control: true,
                } => !state.final_phase,
                _ => state.payload_closed || state.final_phase,
            };
            if closed {
                return Err(Failure::Canceled);
            }
            if state.transport_payments[1 - phase.slot()] != 0 {
                return Err(Failure::Protocol);
            }
        }
        let next = state
            .live
            .add(claim)
            .filter(|value| value.fits(self.0.grant))
            .ok_or(Failure::Limit)?;
        let mut counts = state.transport_payments;
        let temporary = match kind {
            PaymentKind::Persistent => state.transport_temporary,
            PaymentKind::TransportTemporary(phase) => {
                let slot = &mut counts[phase.slot()];
                *slot = slot.checked_add(1).ok_or(Failure::Limit)?;
                state.transport_temporary.add(claim).ok_or(Failure::Limit)?
            }
        };
        let persistent = next.sub(temporary).ok_or(Failure::Internal)?;
        if let Some(floor) = state.final_headroom
            && !persistent
                .add(floor)
                .is_some_and(|protected| protected.fits(self.0.grant))
        {
            return Err(Failure::Limit);
        }
        state.live = next;
        state.transport_temporary = temporary;
        state.transport_payments = counts;
        state.peak.bytes = state.peak.bytes.max(next.bytes);
        state.peak.kerberos = state.peak.kerberos.max(next.kerberos);
        state.peak.ipc = state.peak.ipc.max(next.ipc);
        state.peak.nn = state.peak.nn.max(next.nn);
        state.peak.dn = state.peak.dn.max(next.dn);
        state.peak.tasks = state.peak.tasks.max(next.tasks);
        state.peak.queues = state.peak.queues.max(next.queues);
        Ok(Payment {
            inner: Arc::clone(&self.0),
            claim,
            kind,
        })
    }
    pub(super) fn bytes(&self, bytes: usize) -> Result<Payment> {
        self.reserve(Live {
            bytes,
            ..Live::default()
        })
    }
    pub(super) fn crypto(&self, bytes: usize) -> Result<Payment> {
        self.reserve(Live {
            bytes,
            kerberos: bytes,
            ..Live::default()
        })
    }
    pub(super) fn ipc(&self, bytes: usize) -> Result<Payment> {
        self.reserve(Live {
            bytes,
            ipc: bytes,
            ..Live::default()
        })
    }
    pub(super) fn admit_ipc(&self, bytes: usize, payload: bool) -> Result<()> {
        self.admit_ipc_with_tail(bytes, payload, false)
    }
    pub(super) fn admit_dial_ipc(&self, bytes: usize, payload: bool) -> Result<()> {
        self.admit_ipc_with_tail(bytes, payload, true)
    }
    fn admit_ipc_with_tail(&self, bytes: usize, payload: bool, dial: bool) -> Result<()> {
        let mut state = lock(&self.0.state);
        if dial && (state.final_phase == payload || (payload && state.payload_closed)) {
            return Err(Failure::Protocol);
        }
        let remaining = state
            .ipc_remaining
            .checked_sub(bytes as u64)
            .ok_or(Failure::Limit)?;
        let finish = prisena_format_plugin_contract::hdfs_reader_source::FINAL_IPC_BYTES;
        let tail = if payload {
            // Use the immutable final assignment while payload is open, not a
            // remaining attempt count observed after a final attempt was issued.
            let final_attempts = usize::try_from(self.0.grant.transport.final_control.attempts)
                .map_err(|_| Failure::Limit)?
                .min(super::NN_ATTEMPTS_PER_OBSERVATION);
            finish + final_attempts * 4 * prisena_format_plugin_contract::reader_dial::FRAME_BYTES
        } else if dial {
            // Final phase already consumed its single Finish header. Neither
            // Dial nor Retire can consume the terminal header or Reader report.
            finish - super::HEADER_BYTES
        } else {
            0
        };
        if remaining < tail as u64 {
            return Err(Failure::Limit);
        }
        state.ipc_remaining = remaining;
        state.spent.ipc_admitted = state
            .spent
            .ipc_admitted
            .checked_add(bytes as u64)
            .ok_or(Failure::Limit)?;
        Ok(())
    }
    pub(super) fn record_ipc_actual(&self, bytes: usize, sent: bool) {
        self.record(|spent| {
            let counter = if sent {
                &mut spent.ipc_sent
            } else {
                &mut spent.ipc_received
            };
            *counter = counter.checked_add(bytes as u64)?;
            Some(())
        });
    }
    pub(super) fn nn(&self, final_control: bool, first_attempt: bool) -> Result<NnFunding> {
        self.checkpoint()?;
        #[cfg(feature = "hdfs-reader-test-barriers")]
        self.test_probe_idle()?;
        let payment = self.reserve_transport(
            Live {
                bytes: size_of::<NnFunding>(),
                kerberos: size_of::<NnFunding>(),
                ..Live::default()
            },
            true,
            TransportPhase::NameNode { final_control },
        )?;
        let mut state = lock(&self.0.state);
        if (!final_control && state.payload_closed) || (final_control && !state.final_phase) {
            return Err(Failure::Canceled);
        }
        let mut legacy = if final_control {
            state.legacy_final
        } else {
            state.legacy_payload
        };
        let mut share = if final_control {
            state.final_control
        } else {
            state.namenode
        };
        if legacy.connections == 0
            || legacy.calls == 0
            || legacy.logical_bytes == 0
            || share.attempts == 0
            || (first_attempt && share.calls == 0)
        {
            return Err(Failure::Limit);
        }
        let logical = legacy.logical_bytes.min(NN_LOGICAL_BYTES_PER_ATTEMPT);
        let stream = (share.stream_bytes / u64::from(share.attempts))
            .min(legacy.stream_bytes / u64::from(share.attempts))
            .min(NN_STREAM_BYTES_PER_ATTEMPT_CEILING);
        if stream == 0 {
            return Err(Failure::Limit);
        }
        let mut spent = state.spent;
        spent.legacy_nn_connections_assigned = spent
            .legacy_nn_connections_assigned
            .checked_add(1)
            .ok_or(Failure::Limit)?;
        spent.legacy_nn_calls_assigned = spent
            .legacy_nn_calls_assigned
            .checked_add(1)
            .ok_or(Failure::Limit)?;
        spent.legacy_nn_stream_assigned = spent
            .legacy_nn_stream_assigned
            .checked_add(stream)
            .ok_or(Failure::Limit)?;
        spent.legacy_nn_logical_assigned = spent
            .legacy_nn_logical_assigned
            .checked_add(logical)
            .ok_or(Failure::Limit)?;
        spent.matching_nn_calls_assigned = spent
            .matching_nn_calls_assigned
            .checked_add(u64::from(first_attempt))
            .ok_or(Failure::Limit)?;
        spent.matching_nn_attempts_assigned = spent
            .matching_nn_attempts_assigned
            .checked_add(1)
            .ok_or(Failure::Limit)?;
        spent.matching_nn_stream_assigned = spent
            .matching_nn_stream_assigned
            .checked_add(stream)
            .ok_or(Failure::Limit)?;
        share.attempts -= 1;
        if first_attempt {
            share.calls -= 1;
        }
        share.stream_bytes -= stream;
        legacy.connections -= 1;
        legacy.calls -= 1;
        legacy.stream_bytes -= stream;
        legacy.logical_bytes -= logical;
        if final_control {
            state.legacy_final = legacy;
            state.final_control = share;
        } else {
            state.legacy_payload = legacy;
            state.namenode = share;
        }
        state.spent = spent; // both disjoint assignments commit before socket admission

        Ok(NnFunding {
            partition: self.clone(),
            allowance: nn::ConnectionAllowance {
                max_calls: 1,
                max_stream_bytes: stream,
                max_admitted_logical_bytes: logical,
            },
            consumed: AtomicBool::new(false),
            logical_reserved: AtomicBool::new(false),
            final_control,
            _payment: payment,
        })
    }
    pub(super) fn dn(&self, first_attempt: bool, decoded: u64) -> Result<DnFunding> {
        self.checkpoint()?;
        #[cfg(feature = "hdfs-reader-test-barriers")]
        self.test_probe_idle()?;
        let payment = self.reserve_transport(
            Live {
                bytes: size_of::<DnFunding>(),
                kerberos: size_of::<DnFunding>(),
                ..Live::default()
            },
            true,
            TransportPhase::DataNode,
        )?;
        let mut state = lock(&self.0.state);
        if state.payload_closed {
            return Err(Failure::Canceled);
        }
        let mut share = state.datanode;
        if share.attempts == 0
            || (first_attempt && share.segments == 0)
            || decoded > share.decoded_bytes
        {
            return Err(Failure::Limit);
        }
        let stream = share.stream_bytes / u64::from(share.attempts);
        if stream == 0 {
            return Err(Failure::Limit);
        }
        share.attempts -= 1;
        if first_attempt {
            share.segments -= 1;
        }
        share.stream_bytes -= stream;
        share.decoded_bytes -= decoded;
        let mut spent = state.spent;
        spent.matching_dn_segments_assigned = spent
            .matching_dn_segments_assigned
            .checked_add(u64::from(first_attempt))
            .ok_or(Failure::Limit)?;
        spent.matching_dn_attempts_assigned = spent
            .matching_dn_attempts_assigned
            .checked_add(1)
            .ok_or(Failure::Limit)?;
        spent.matching_dn_decoded_assigned = spent
            .matching_dn_decoded_assigned
            .checked_add(decoded)
            .ok_or(Failure::Limit)?;
        spent.matching_dn_stream_assigned = spent
            .matching_dn_stream_assigned
            .checked_add(stream)
            .ok_or(Failure::Limit)?;
        state.datanode = share;
        state.spent = spent;
        Ok(DnFunding {
            partition: self.clone(),
            allowance: dn::SegmentAllowance {
                max_stream_bytes: stream,
                max_data_bytes: decoded,
            },
            consumed: AtomicBool::new(false),
            _payment: payment,
        })
    }
    pub(super) fn snapshot(&self) -> (Live, Spent) {
        let state = lock(&self.0.state);
        (state.live, state.spent)
    }
    #[cfg(test)]
    pub(super) fn idle_baseline(&self) -> Live {
        Live {
            bytes: partition_control_bytes(),
            ..Live::default()
        }
    }
    fn record(&self, apply: impl FnOnce(&mut Spent) -> Option<()>) {
        let mut state = lock(&self.0.state);
        if apply(&mut state.spent).is_none() {
            state.fault = true;
        }
    }
}
impl reader_supply::ReaderFunding for Partition {
    type Payment = Payment;
    fn checkpoint(
        &self,
        correlation: &Correlation,
        nonce: &[u8; 32],
    ) -> std::result::Result<(), reader_supply::Failure> {
        if correlation != &self.0.grant.correlation || nonce != &self.0.grant.supply_nonce {
            return Err(reader_supply::Failure::Authority);
        }
        self.checkpoint()
            .map_err(|_| reader_supply::Failure::Authority)
    }
    fn reserve_kerberos_owned(
        &self,
        correlation: &Correlation,
        nonce: &[u8; 32],
        requested_bytes: usize,
    ) -> std::result::Result<Payment, reader_supply::Failure> {
        reader_supply::ReaderFunding::checkpoint(self, correlation, nonce)?;
        self.crypto(requested_bytes)
            .map_err(|_| reader_supply::Failure::Funding)
    }
    fn reserve_kerberos_ipc_frame(
        &self,
        correlation: &Correlation,
        nonce: &[u8; 32],
        requested_bytes: usize,
        frame_bytes: usize,
    ) -> std::result::Result<Payment, reader_supply::Failure> {
        reader_supply::ReaderFunding::checkpoint(self, correlation, nonce)?;
        if frame_bytes == 0 || frame_bytes > requested_bytes {
            return Err(reader_supply::Failure::Funding);
        }
        self.reserve(Live {
            bytes: requested_bytes,
            kerberos: requested_bytes,
            ipc: frame_bytes,
            ..Live::default()
        })
        .map_err(|_| reader_supply::Failure::Funding)
    }
}
impl observation::Funding for Partition {
    type Permit = Payment;
    type Buffer<T: Copy + Send + 'static> = prisena_hdfs_mapped_storage::MappedStorage<T, Payment>;
    fn reserve_owner(&self, claim: observation::OwnerClaim) -> observation::Result<Payment> {
        self.bytes(claim.inline_bytes)
            .map_err(|_| observation::Failure::Funding)
    }
    fn allocate<T: Copy + Send + 'static>(
        &self,
        claim: observation::AllocationClaim,
        initial: T,
    ) -> observation::Result<Self::Buffer<T>> {
        prisena_hdfs_mapped_storage::allocate(claim, initial, |bytes| {
            self.bytes(bytes)
                .map_err(|_| prisena_hdfs_mapped_storage::Failure::Funding)
        })
        .map_err(|_| observation::Failure::Storage)
    }
    fn record(&self, event: observation::Spending) {
        self.record(|spent| {
            match event {
                observation::Spending::ObservationAdmitted { logical_bytes } => {
                    spent.observation_bytes =
                        spent.observation_bytes.checked_add(logical_bytes as u64)?;
                }
                observation::Spending::WirePreflightCompleted {
                    fields,
                    wire_blocks,
                } => {
                    spent.observation_fields =
                        spent.observation_fields.checked_add(fields as u64)?;
                    spent.wire_blocks = spent.wire_blocks.checked_add(wire_blocks as u64)?;
                }
                observation::Spending::ContentBlockInspected => {
                    spent.content_blocks = spent.content_blocks.checked_add(1)?;
                }
                observation::Spending::RedundantTailInspected => {
                    spent.redundant_tails = spent.redundant_tails.checked_add(1)?;
                }
                observation::Spending::ObservationCopied {
                    blocks,
                    private_bytes,
                } => {
                    spent.copied_blocks = spent.copied_blocks.checked_add(blocks as u64)?;
                    spent.copied_private_bytes = spent
                        .copied_private_bytes
                        .checked_add(private_bytes as u64)?;
                }
            }
            Some(())
        });
    }
}

pub(super) struct NnFunding {
    partition: Partition,
    pub allowance: nn::ConnectionAllowance,
    consumed: AtomicBool,
    logical_reserved: AtomicBool,
    final_control: bool,
    _payment: Payment,
}
impl nn::Funding for NnFunding {
    type Permit = Payment;
    fn reserve_connection(
        &self,
        claim: nn::Claim,
        allowance: nn::ConnectionAllowance,
    ) -> nn::Result<Payment> {
        if allowance != self.allowance
            || claim.channels != 1
            || self.consumed.swap(true, Ordering::AcqRel)
        {
            return Err(nn::Failure::Funding);
        }
        self.reserve(claim)
    }
    fn reserve(&self, claim: nn::Claim) -> nn::Result<Payment> {
        let kerberos = match claim.kind {
            nn::ResourceKind::Connection => nn::CONNECTION_RUST_OWNER_BYTES,
            nn::ResourceKind::Context
            | nn::ResourceKind::CryptoControl
            | nn::ResourceKind::DecodedRecord => claim.bytes,
            _ => 0,
        };
        if claim.directories != 0 || claim.entries != 0 || claim.cursors != 0 {
            return Err(nn::Failure::Funding);
        }
        self.partition
            .checkpoint()
            .map_err(|_| nn::Failure::Funding)?;
        if claim.kind == nn::ResourceKind::LogicalResponse
            && claim.bytes as u64 > self.allowance.max_admitted_logical_bytes
        {
            return Err(nn::Failure::Funding);
        }
        let payment = self
            .partition
            .reserve_transport(
                Live {
                    bytes: claim.bytes,
                    kerberos,
                    nn: u8::try_from(claim.channels).map_err(|_| nn::Failure::Funding)?,
                    ..Live::default()
                },
                matches!(
                    claim.kind,
                    nn::ResourceKind::Connection
                        | nn::ResourceKind::Context
                        | nn::ResourceKind::CryptoControl
                        | nn::ResourceKind::DecodedRecord
                ),
                TransportPhase::NameNode {
                    final_control: self.final_control,
                },
            )
            .map_err(|_| nn::Failure::Funding)?;
        if claim.kind == nn::ResourceKind::LogicalResponse {
            if self.logical_reserved.swap(true, Ordering::AcqRel) {
                return Err(nn::Failure::Funding);
            }
            self.partition.record(|spent| {
                spent.legacy_nn_logical_admitted = spent
                    .legacy_nn_logical_admitted
                    .checked_add(claim.bytes as u64)?;
                Some(())
            });
        }
        Ok(payment)
    }

    fn record(&self, event: nn::Spending) {
        self.partition.record(|spent| {
            let target = match event {
                nn::Spending::StreamSent(n) => {
                    spent.nn_sent = spent.nn_sent.checked_add(n)?;
                    (&mut spent.sent, n)
                }
                nn::Spending::StreamReceived(n) => {
                    spent.nn_received = spent.nn_received.checked_add(n)?;
                    (&mut spent.received, n)
                }
                nn::Spending::RpcAdmitted => (&mut spent.nn_calls, 1),
                nn::Spending::LogicalResponseAdmitted(n) => (&mut spent.logical, n),
                nn::Spending::LogicalResponseDelivered(n) => (&mut spent.logical_delivered, n),
                nn::Spending::InspectedEntry => {
                    return Some(());
                }
            };
            *target.0 = target.0.checked_add(target.1)?;
            Some(())
        });
    }
}
pub(super) struct DnFunding {
    partition: Partition,
    pub allowance: dn::SegmentAllowance,
    consumed: AtomicBool,
    _payment: Payment,
}
impl dn::Funding for DnFunding {
    type Permit = Payment;
    fn reserve_connection(
        &self,
        claim: dn::Claim,
        allowance: dn::SegmentAllowance,
    ) -> dn::Result<Payment> {
        if allowance != self.allowance || self.consumed.swap(true, Ordering::AcqRel) {
            return Err(dn::Failure::Funding);
        }
        self.partition
            .reserve_transport(
                Live {
                    bytes: claim.bytes,
                    kerberos: nn::CONNECTION_RUST_OWNER_BYTES,
                    dn: 1,
                    ..Live::default()
                },
                true,
                TransportPhase::DataNode,
            )
            .map_err(|_| dn::Failure::Funding)
    }
    fn reserve(&self, claim: dn::Claim) -> dn::Result<Payment> {
        let temporary = matches!(
            claim.kind,
            dn::ResourceKind::Context
                | dn::ResourceKind::CryptoControl
                | dn::ResourceKind::DecodedRecord
        );
        self.partition
            .reserve_transport(
                Live {
                    bytes: claim.bytes,
                    kerberos: if temporary { claim.bytes } else { 0 },
                    ..Live::default()
                },
                temporary,
                TransportPhase::DataNode,
            )
            .map_err(|_| dn::Failure::Funding)
    }
    fn record(&self, event: dn::Spending) {
        self.partition.record(|spent| {
            let target = match event {
                dn::Spending::SegmentAdmitted => (&mut spent.dn_attempts, 1),
                dn::Spending::DataAdmitted(n) => (&mut spent.decoded_admitted, n),
                dn::Spending::StreamSent(n) => {
                    spent.dn_sent = spent.dn_sent.checked_add(n)?;
                    (&mut spent.sent, n)
                }
                dn::Spending::StreamReceived(n) => {
                    spent.dn_received = spent.dn_received.checked_add(n)?;
                    (&mut spent.received, n)
                }
                dn::Spending::PacketDataReceived(n) => (&mut spent.packet_received, n),
                dn::Spending::PacketDataValidated(n) => (&mut spent.packet_validated, n),
                dn::Spending::ChecksumValidated => (&mut spent.checksums, 1),
                dn::Spending::Delivered(n) => (&mut spent.dn_quarantine_bytes, n),
            };
            *target.0 = target.0.checked_add(target.1)?;
            Some(())
        });
    }
}

/// The sole production measurement constructor has no caller Layout inputs.
/// The native caller's original startup payment covers these fixed measurements
/// and frame before the large Reader partition or any secret/body is admitted.
pub(super) fn selected_layout_profile() -> Result<ReaderLayoutProfile> {
    let measure = |layout| MeasuredLayout::measured(layout).map_err(|_| Failure::Limit);
    let layouts = ReaderLayouts {
        payment: measure(std::alloc::Layout::new::<Payment>())?,
        nn_funding: measure(std::alloc::Layout::new::<NnFunding>())?,
        located_reply: measure(std::alloc::Layout::new::<nn::LocatedFileInfo<Payment>>())?,
        partition: measure(std::alloc::Layout::new::<Inner>())?,
    };
    let quote = nn::located_file_info_reservation_quote::<Payment>().ok_or(Failure::Limit)?;
    let final_reservation = layouts
        .final_reservation(
            quote.requested_bytes,
            quote.kerberos_bytes,
            quote.payment_count,
            observation::MAX_DECODED_BYTES,
        )
        .map_err(|_| Failure::Limit)?;
    Ok(ReaderLayoutProfile {
        layouts,
        final_reservation,
    })
}

pub(super) fn partition_control_bytes() -> usize {
    size_of::<Inner>() + ARC_HEADER_BYTES + MUTEX_BACKING_BYTES
}

#[cfg(test)]
mod phase_tests {
    use super::super::tests::grant_and_bootstrap;
    use super::*;
    use nn::Funding;

    #[test]
    fn nn_payment_fault_does_not_partially_release_actual_or_temporary_debt() {
        let (bootstrap, grant, _) = grant_and_bootstrap();
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        let owner = partition.nn(false, true).unwrap();
        let child = owner
            .reserve(nn::Claim {
                kind: nn::ResourceKind::Context,
                bytes: 4096,
                channels: 0,
                directories: 0,
                entries: 0,
                cursors: 0,
            })
            .unwrap();
        drop(owner);
        let (before, temporary) = {
            let mut state = lock(&partition.0.state);
            state.transport_payments[0] = 0; // inject an inconsistent retirement receipt
            (state.live, state.transport_temporary)
        };
        drop(child);
        let state = lock(&partition.0.state);
        assert!(state.fault);
        assert_eq!(state.live, before);
        assert_eq!(state.transport_temporary, temporary);
        drop(state);
        partition.close_payload();
        assert!(partition.begin_final().is_err());
        assert!(!partition.native_retired());
    }

    #[test]
    fn nn_child_keeps_original_control_alive_after_partition_and_controller_drop() {
        let (bootstrap, grant, _) = grant_and_bootstrap();
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        let weak = Arc::downgrade(&partition.0);
        let owner = partition.nn(false, true).unwrap();
        let child = owner
            .reserve(nn::Claim {
                kind: nn::ResourceKind::DecodedRecord,
                bytes: 4096,
                channels: 0,
                directories: 0,
                entries: 0,
                cursors: 0,
            })
            .unwrap();
        drop(partition);
        drop(owner);
        assert!(weak.upgrade().is_some());
        drop(child);
        assert!(weak.upgrade().is_none());
    }
}

#[cfg(all(test, feature = "hdfs-reader-test-barriers"))]
mod test_probe_partition_tests {
    use super::super::tests::grant_and_bootstrap;
    use super::*;
    use prisena_format_plugin_contract::reader_test_observation::PROBE_ATTEMPTS;
    #[test]
    fn seven_true_original_physical_units_split_once_burn_without_nn_permits_or_refunds() {
        let (bootstrap, grant, _) = grant_and_bootstrap();
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        let before = partition.snapshot();
        partition.prepare_test_probe_attempts().unwrap();
        {
            let state = lock(&partition.0.state);
            assert_eq!(
                state.namenode.attempts + PROBE_ATTEMPTS,
                grant.transport.namenode.attempts
            );
            assert_eq!(state.datanode, grant.transport.datanode);
            assert_eq!(state.final_control, grant.transport.final_control);
            assert_eq!(state.spent.matching_nn_attempts_assigned, 0);
            assert_eq!(state.spent.matching_dn_attempts_assigned, 0);
            assert_eq!(state.live, before.0);
        }
        assert!(
            !partition.native_retired(),
            "the real exclusive probe phase has not ended"
        );
        assert!(partition.nn(false, true).is_err());
        assert!(partition.dn(true, 1).is_err());
        assert!(partition.begin_final().is_err());
        assert!(partition.prepare_test_probe_attempts().is_err());
        for used in 1..=PROBE_ATTEMPTS {
            partition.admit_test_probe_attempt().unwrap();
            assert_eq!(partition.test_probe_snapshot().2, used);
        }
        assert!(partition.admit_test_probe_attempt().is_err());
        partition.finish_test_probes().unwrap();
        assert!(partition.native_retired());
        assert!(partition.prepare_test_probe_attempts().is_err());
        let nn = partition.nn(false, true).unwrap();
        let state = lock(&partition.0.state);
        assert_eq!(
            state.namenode.attempts + PROBE_ATTEMPTS + 1,
            grant.transport.namenode.attempts
        );
        assert_eq!(
            state.spent.matching_nn_attempts_assigned, 1,
            "probe units are not fake NN calls"
        );
        assert_eq!(state.test_probe_used, PROBE_ATTEMPTS);
        assert_eq!(state.test_probe_remaining, 0);
        drop(state);
        drop(nn);
    }
    #[test]
    fn closed_transport_started_and_insufficient_source_reclassification_refuse_without_mutation() {
        let (bootstrap, grant, _) = grant_and_bootstrap();
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        let nn = partition.nn(false, true).unwrap();
        let snapshot = partition.snapshot();
        assert!(partition.prepare_test_probe_attempts().is_err());
        assert_eq!(partition.snapshot().0, snapshot.0);
        drop(nn);
        // The once-started transport assignment remains visible even after all
        // actual NN owners retire; a new probe cannot silently reset it.
        assert!(partition.prepare_test_probe_attempts().is_err());
        let closed = Partition::from_private_grant(grant, &bootstrap).unwrap();
        closed.close_payload();
        let before = closed.snapshot().0;
        assert!(closed.prepare_test_probe_attempts().is_err());
        assert_eq!(closed.snapshot().0, before);
        let short = Partition::from_private_grant(grant, &bootstrap).unwrap();
        {
            let mut state = lock(&short.0.state);
            // Deliberately underpaid remaining share is refused as a component
            // boundary. This is not a production Grant or a source constructor.
            state.namenode.attempts = state.namenode.calls;
        }
        let before = short.snapshot().0;
        assert!(short.prepare_test_probe_attempts().is_err());
        assert_eq!(short.snapshot().0, before);
        assert_eq!(short.test_probe_snapshot().2, 0);
    }
    #[test]
    fn partial_test_units_stay_burned_and_unknown_close_cannot_claim_retired_or_refund() {
        let (bootstrap, grant, _) = grant_and_bootstrap();
        let partition = Partition::from_private_grant(grant, &bootstrap).unwrap();
        partition.prepare_test_probe_attempts().unwrap();
        partition.admit_test_probe_attempt().unwrap();
        partition.finish_test_probes().unwrap();
        {
            let state = lock(&partition.0.state);
            assert_eq!(state.test_probe_used, 1);
            assert_eq!(state.test_probe_remaining, PROBE_ATTEMPTS - 1);
            assert_eq!(
                state.namenode.attempts + PROBE_ATTEMPTS,
                grant.transport.namenode.attempts
            );
        }
        assert!(partition.prepare_test_probe_attempts().is_err());
        let unknown = Partition::from_private_grant(grant, &bootstrap).unwrap();
        unknown.prepare_test_probe_attempts().unwrap();
        let payment = unknown.bytes(nn::CONNECTION_PLATFORM_BYTES).unwrap();
        let held = unknown.snapshot().0;
        unknown.fault_test_probe();
        std::mem::forget(payment); // exact unknown real ownership keeps its original claim
        assert!(unknown.finish_test_probes().is_err());
        assert!(!unknown.native_retired());
        assert_eq!(unknown.snapshot().0, held);
    }
}
