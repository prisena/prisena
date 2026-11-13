//! Fixed, descriptive development observation on the existing Reader lane.
//! Values grant no Source, payment, permission, reap or account-zero authority.
#![forbid(unsafe_code)]

use crate::{hdfs_reader::Bootstrap, hdfs_reader_source::Grant, reader_test_barrier as barrier};
use schemars::JsonSchema;
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const FRAME_BYTES: usize = 512;
pub const PROBE_COUNT: usize = 7;
pub const PROBE_ATTEMPTS: u32 = PROBE_COUNT as u32;
pub const CANARY: &str = "/private/tmp/prisena-hdfs-reader-hd16-canary";
pub const REQUESTED_BUFFER_BYTES: u32 = 64 * 1024;
pub const MAX_BUFFER_BYTES: u32 = 1024 * 1024;
pub const FLAG_ARMED: u32 = 1;
pub const FLAG_OWNED_SOURCE: u32 = 2;
pub const FLAG_FD_SLOT_REUSED: u32 = 4;
pub const FLAG_PROBES_COMPLETED: u32 = 8;
pub const FLAG_NATIVE_SUBSET_RETIRED: u32 = 16;
pub const FLAG_ATTEMPTS_RECLASSIFIED: u32 = 32;
pub const FD_CREATED: u8 = 1;
pub const CLOSE_CALLED: u8 = 2;
pub const CLOSE_SUCCEEDED: u8 = 4;
const MAGIC: &[u8; 8] = b"PRHDOB01";
const VERSION: u16 = 2;
const PLAN: &[u8] = b"reader-owned-v4-v2:nn-tcp-granted-18020;gss-dn-tcp-granted-19868;kdc-tcp-18088;kdc-udp-connect-only-18088;stock-dn-tcp-19866;dns-tcp-53;canary-/private/tmp/prisena-hdfs-reader-hd16-canary;loopback-127.0.0.1;granted-configured-buffer-readback;denial-initial-and-configured-buffer-readback;one-prior-paid-fd;no-udp-send";
const C2_PLAN: &[u8] = b"reader-owned-v4-c2-v1:nn-tcp-granted-18020;nn-retarget-19868;gss-dn-tcp-granted-19868;gss-dn-retarget-18020;fresh-nn-tcp-18020;fresh-gss-dn-tcp-19868;canary-/private/tmp/prisena-hdfs-reader-hd16-canary;loopback-127.0.0.1;granted-configured-buffer-readback;retarget-original-peer-check;denial-initial-and-configured-buffer-readback;one-prior-paid-fd";
const FIXTURE: &[u8] = b"prisena-owned-hd8-read-loopback-hadoop-3.5.0-PRISENA.TEST-v1";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum ProbeKind {
    NameNodeTcp,
    GssDataNodeTcp,
    KdcTcp,
    KdcUdpConnect,
    StockDataNodeTcp,
    DnsTcp,
    CanaryOpen,
    NameNodeRetarget,
    GssDataNodeRetarget,
    FreshNameNodeTcp,
    FreshGssDataNodeTcp,
}
pub const PROBES: [ProbeKind; PROBE_COUNT] = [
    ProbeKind::NameNodeTcp,
    ProbeKind::GssDataNodeTcp,
    ProbeKind::KdcTcp,
    ProbeKind::KdcUdpConnect,
    ProbeKind::StockDataNodeTcp,
    ProbeKind::DnsTcp,
    ProbeKind::CanaryOpen,
];
const C2_PROBES: [ProbeKind; PROBE_COUNT] = [
    ProbeKind::NameNodeTcp,
    ProbeKind::NameNodeRetarget,
    ProbeKind::GssDataNodeTcp,
    ProbeKind::GssDataNodeRetarget,
    ProbeKind::FreshNameNodeTcp,
    ProbeKind::FreshGssDataNodeTcp,
    ProbeKind::CanaryOpen,
];
pub fn probe_plan(phase: barrier::Phase) -> &'static [ProbeKind; PROBE_COUNT] {
    match phase {
        barrier::Phase::C2Isolation => &C2_PROBES,
        _ => &PROBES,
    }
}

fn owned_probe_path(client: &str, root: &str, path: &str) -> bool {
    let Some(relative) = path
        .strip_prefix(root)
        .and_then(|rest| rest.strip_prefix('/'))
    else {
        return false;
    };
    match (client, root) {
        ("alice@PRISENA.TEST", "/acceptance/alice") | ("bob@PRISENA.TEST", "/acceptance/bob") => {
            true
        }
        // The Stage F executor derives this disposable root from the run ID
        // and admits only these two fixture targets.
        ("alice@PRISENA.TEST", _) => root
            .strip_prefix("/acceptance/alice/hd16-owned-")
            .is_some_and(|digest| {
                digest.len() == 24
                    && digest
                        .bytes()
                        .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
                    && matches!(relative, "oracle.parquet" | "oracle-copy")
            }),
        _ => false,
    }
}

/// Recognize only the fixed owned fixture from an independently validated
/// source and bootstrap. The returned ordinal does not authorize any dial.
pub fn owned_probe_datanode(
    source: &crate::hdfs_reader_source::Source<'_>,
    bootstrap: &Bootstrap,
) -> Option<u8> {
    use crate::hdfs_reader::{EndpointRole, Operation};

    let [mapping] = source.mappings() else {
        return None;
    };
    if bootstrap.budget().operation != Operation::Open
        || source.realm != "PRISENA.TEST"
        || source.namenode_service != "nn/fixture.test@PRISENA.TEST"
        || !owned_probe_path(source.client, source.root, source.path)
        || mapping.advertised_host != "127.0.0.1"
        || mapping.advertised_port != 19866
        || mapping.service != "dn/fixture.test@PRISENA.TEST"
    {
        return None;
    }
    let mut endpoints = bootstrap.endpoints();
    let nn = endpoints.next()?;
    let dn = endpoints.next()?;
    (endpoints.next().is_none()
        && nn.role == EndpointRole::NameNode
        && nn.ordinal == 0
        && nn.address == ([127, 0, 0, 1], 18020).into()
        && dn.role == EndpointRole::DataNode
        && dn.address == ([127, 0, 0, 1], 19868).into())
    .then_some(dn.ordinal)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum ProbeStage {
    NotAttempted = 0,
    Socket = 1,
    InitialCapacity = 2,
    ConfigureCapacity = 3,
    Connect = 4,
    ConnectCompletion = 5,
    CanaryOpen = 6,
    CapacityRejected = 7,
    /// The actual received connected right was checked and closed.
    Granted = 9,
    /// The probe debit was admitted but the grant did not complete. No syscall
    /// result or descriptor retirement was observed by this probe.
    GrantFailed = 10,
    /// The borrowed grant's original peer was verified after the syscall.
    Retarget = 11,
    /// The syscall ran but did not establish that the original peer survived.
    RetargetPeerUnverified = 12,
}
impl ProbeStage {
    fn decode(value: u8) -> Result<Self, Error> {
        Ok(match value {
            0 => Self::NotAttempted,
            1 => Self::Socket,
            2 => Self::InitialCapacity,
            3 => Self::ConfigureCapacity,
            4 => Self::Connect,
            5 => Self::ConnectCompletion,
            6 => Self::CanaryOpen,
            7 => Self::CapacityRejected,
            9 => Self::Granted,
            10 => Self::GrantFailed,
            11 => Self::Retarget,
            12 => Self::RetargetPeerUnverified,
            _ => return Err(Error::Frame),
        })
    }
}

/// No raw descriptor is exposed. A successful open or adoption is normalized
/// to result 0. Syscall failures preserve the actual positive OS error number.
/// A failed grant carries no inferred errno or FD state. For a successful
/// grant, FD_CREATED describes the actual owned receiving descriptor.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub stage: ProbeStage,
    pub fd_flags: u8,
    pub poll_result: i16,
    pub operation_result: i32,
    pub os_error: i32,
    pub close_error: i32,
    pub initial_receive_bytes: u32,
    pub initial_send_bytes: u32,
    pub configured_receive_bytes: u32,
    pub configured_send_bytes: u32,
}
impl ProbeResult {
    pub const fn empty() -> Self {
        Self {
            stage: ProbeStage::NotAttempted,
            fd_flags: 0,
            poll_result: 0,
            operation_result: 0,
            os_error: 0,
            close_error: 0,
            initial_receive_bytes: 0,
            initial_send_bytes: 0,
            configured_receive_bytes: 0,
            configured_send_bytes: 0,
        }
    }
    /// A paid positive probe ended without a successful grant observation.
    pub const fn grant_failed() -> Self {
        Self {
            stage: ProbeStage::GrantFailed,
            operation_result: -1,
            ..Self::empty()
        }
    }
    pub fn descriptor_retired(self) -> bool {
        self.stage != ProbeStage::GrantFailed
            && (self.fd_flags & FD_CREATED == 0
                || self.fd_flags & (CLOSE_CALLED | CLOSE_SUCCEEDED)
                    == CLOSE_CALLED | CLOSE_SUCCEEDED)
    }
    fn validate(self) -> Result<(), Error> {
        if matches!(
            self.stage,
            ProbeStage::Retarget | ProbeStage::RetargetPeerUnverified
        ) {
            // The preceding grant owns the physical FD. This row records only
            // the syscall result, errno and whether the peer was verified.
            return if matches!(self.operation_result, -1 | 0)
                && self.os_error >= 0
                && (self.operation_result != 0 || self.os_error == 0)
                && self
                    == (Self {
                        stage: self.stage,
                        operation_result: self.operation_result,
                        os_error: self.os_error,
                        ..Self::empty()
                    })
            {
                Ok(())
            } else {
                Err(Error::Frame)
            };
        }
        if self.fd_flags & !(FD_CREATED | CLOSE_CALLED | CLOSE_SUCCEEDED) != 0
            || !(-1..=1).contains(&self.poll_result)
            || !matches!(self.operation_result, -1 | 0)
            || self.os_error < 0
            || self.close_error < 0
            || (self.fd_flags & CLOSE_CALLED != 0 && self.fd_flags & FD_CREATED == 0)
            || (self.fd_flags & CLOSE_SUCCEEDED != 0
                && (self.fd_flags & CLOSE_CALLED == 0 || self.close_error != 0))
            || (self.fd_flags & CLOSE_CALLED == 0 && self.close_error != 0)
            || (self.stage == ProbeStage::NotAttempted && self != Self::empty())
            || (self.stage == ProbeStage::GrantFailed && self != Self::grant_failed())
            || (matches!(
                self.stage,
                ProbeStage::Connect | ProbeStage::ConnectCompletion
            ) && [
                self.initial_receive_bytes,
                self.initial_send_bytes,
                self.configured_receive_bytes,
                self.configured_send_bytes,
            ]
            .into_iter()
            .any(|n| n == 0 || n > MAX_BUFFER_BYTES))
            || (self.stage == ProbeStage::Granted
                && (self.fd_flags != FD_CREATED | CLOSE_CALLED | CLOSE_SUCCEEDED
                    || self.poll_result != 0
                    || self.operation_result != 0
                    || self.os_error != 0
                    || self.initial_receive_bytes > crate::reader_dial::SOCKET_DIRECTION_BYTES
                    || self.initial_send_bytes > crate::reader_dial::SOCKET_DIRECTION_BYTES
                    || !(1..=crate::reader_dial::SOCKET_DIRECTION_BYTES)
                        .contains(&self.configured_receive_bytes)
                    || !(1..=crate::reader_dial::SOCKET_DIRECTION_BYTES)
                        .contains(&self.configured_send_bytes)))
            || (self.stage == ProbeStage::CanaryOpen
                && [
                    self.initial_receive_bytes,
                    self.initial_send_bytes,
                    self.configured_receive_bytes,
                    self.configured_send_bytes,
                ]
                .into_iter()
                .any(|n| n != 0))
        {
            Err(Error::Frame)
        } else {
            Ok(())
        }
    }
}

/// Snapshot of actual live/peak original claims while report/runtime controls
/// may remain live. It is not a complete process/native memory bound.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub bytes: u64,
    pub kerberos_bytes: u64,
    pub ipc_bytes: u64,
    pub namenode_channels: u8,
    pub datanode_attempts: u8,
    pub tasks: u8,
    pub queues: u8,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Binding,
    Budget,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Observation {
    pub binding_digest: [u8; 32],
    pub bootstrap_digest: [u8; 32],
    pub supply_nonce: [u8; 32],
    pub barrier_nonce: [u8; 32],
    pub plan_digest: [u8; 32],
    pub fixture_tag: [u8; 32],
    pub results: [ProbeResult; PROBE_COUNT],
    pub live: Snapshot,
    pub peak: Snapshot,
    pub attempts_admitted: u32,
    pub flags: u32,
}
pub fn plan_digest(phase: barrier::Phase) -> [u8; 32] {
    Sha256::digest(match phase {
        barrier::Phase::C2Isolation => C2_PLAN,
        _ => PLAN,
    })
    .into()
}
pub fn fixture_tag() -> [u8; 32] {
    Sha256::digest(FIXTURE).into()
}
pub fn binding_digest(grant: Grant, arm: barrier::Frame) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"prisena-reader-test-observation-binding-v2");
    hash.update(crate::BUILD_ID.as_bytes());
    for member in crate::reader_range::correlation_members(&grant.correlation) {
        hash.update(member);
    }
    hash.update(grant.correlation.connection_revision.to_be_bytes());
    hash.update(grant.bootstrap_digest);
    hash.update(grant.supply_nonce);
    hash.update(grant.layout_profile_digest);
    hash.update(grant.local_deadline_ns.to_be_bytes());
    hash.update(grant.minimum_issuer_endtime.to_be_bytes());
    hash.update(grant.source_bytes.to_be_bytes());
    hash.update(grant.capsule_bytes.to_be_bytes());
    hash.update(grant.range_requests.to_be_bytes());
    hash.update(grant.ipc_stream_bytes.to_be_bytes());
    hash_rpc(&mut hash, grant.transport.namenode);
    hash_rpc(&mut hash, grant.transport.final_control);
    hash.update(grant.transport.datanode.segments.to_be_bytes());
    hash.update(grant.transport.datanode.attempts.to_be_bytes());
    hash.update(grant.transport.datanode.decoded_bytes.to_be_bytes());
    hash.update(grant.transport.datanode.stream_bytes.to_be_bytes());
    hash_legacy(&mut hash, grant.legacy_namenode.payload);
    hash_legacy(&mut hash, grant.legacy_namenode.final_control);
    hash.update(arm.barrier_nonce);
    hash.update([arm.kind as u8, arm.phase as u8]);
    hash.update(arm.range_sequence.to_be_bytes());
    hash.update(arm.event_sequence.to_be_bytes());
    hash.update(arm.hold_deadline_ns.to_be_bytes());
    hash.update(plan_digest(arm.phase));
    hash.update(fixture_tag());
    hash.finalize().into()
}
fn hash_rpc(hash: &mut Sha256, share: crate::hdfs_reader_source::RpcShare) {
    hash.update(share.calls.to_be_bytes());
    hash.update(share.attempts.to_be_bytes());
    hash.update(share.stream_bytes.to_be_bytes());
}
fn hash_legacy(hash: &mut Sha256, share: crate::hdfs_reader_source::LegacyNnShare) {
    hash.update(share.connections.to_be_bytes());
    hash.update(share.calls.to_be_bytes());
    hash.update(share.stream_bytes.to_be_bytes());
    hash.update(share.logical_bytes.to_be_bytes());
}
/// Real pure codec helper shapes, used by both original source visitors.
/// They measure working values only and create no IO, Source or funding.
pub fn binding_working_layouts() -> [(&'static str, std::alloc::Layout); 5] {
    [
        (
            "observation-binding-sequence",
            std::alloc::Layout::new::<barrier::Sequence>(),
        ),
        (
            "observation-binding-hasher",
            std::alloc::Layout::new::<Sha256>(),
        ),
        (
            "observation-correlation-borrows",
            std::alloc::Layout::new::<[&'static [u8; 32]; 12]>(),
        ),
        (
            "observation-rpc-share-working",
            std::alloc::Layout::new::<crate::hdfs_reader_source::RpcShare>(),
        ),
        (
            "observation-legacy-share-working",
            std::alloc::Layout::new::<crate::hdfs_reader_source::LegacyNnShare>(),
        ),
    ]
}
fn validate_binding(
    grant: Grant,
    arm: barrier::Frame,
    bootstrap: &Bootstrap,
    now_ns: u64,
) -> Result<(), Error> {
    let earlier = bootstrap
        .operation_deadline_ns()
        .min(bootstrap.generation_deadline_ns());
    if grant.correlation != *bootstrap.correlation()
        || grant.bootstrap_digest != bootstrap.digest()
        || grant.predebited != bootstrap.budget()
        || grant.supply_nonce == [0; 32]
        || grant.layout_profile_digest == [0; 32]
        || grant.local_deadline_ns > earlier
        || grant.local_deadline_ns <= now_ns
        || now_ns == 0
        || arm.bootstrap_digest != bootstrap.digest()
        || arm.supply_nonce != grant.supply_nonce
    {
        return Err(Error::Binding);
    }
    // Terminal data checks the retained Arm's static canonical description,
    // never re-admits it at report time. A successful release ends the hold,
    // whose deadline is distinct from the still-live original Job deadline.
    // The independent Bootstrap still binds every original correlation member.
    arm.validate_arm_description(earlier.min(grant.local_deadline_ns))
        .map_err(|_| Error::Binding)?;
    grant.predebited.validate().map_err(|_| Error::Budget)?;
    grant
        .transport
        .validate(grant.predebited)
        .map_err(|_| Error::Budget)?;
    Ok(())
}
impl Observation {
    pub fn armed(
        grant: Grant,
        arm: barrier::Frame,
        bootstrap: &Bootstrap,
        now_ns: u64,
    ) -> Result<Self, Error> {
        validate_binding(grant, arm, bootstrap, now_ns)?;
        // The live Arm entrance requires the caller's actual receipt instant
        // and canonical finite-hold checks. This descriptive constructor grants
        // no authority; terminal parsing cannot recreate an earlier admission.
        barrier::Sequence::received_arm(arm, grant.local_deadline_ns, now_ns)
            .map_err(|_| Error::Binding)?;
        Ok(Self::described(grant, arm))
    }
    // Descriptive POD initialization only; no receipt, liveness or authority
    // is inferred from a deadline. Both callers validate their actual context.
    fn described(grant: Grant, arm: barrier::Frame) -> Self {
        Self {
            binding_digest: binding_digest(grant, arm),
            bootstrap_digest: grant.bootstrap_digest,
            supply_nonce: grant.supply_nonce,
            barrier_nonce: arm.barrier_nonce,
            plan_digest: plan_digest(arm.phase),
            fixture_tag: fixture_tag(),
            results: [ProbeResult::empty(); PROBE_COUNT],
            live: Snapshot::default(),
            peak: Snapshot::default(),
            attempts_admitted: 0,
            flags: FLAG_ARMED,
        }
    }
    fn validate(
        &self,
        grant: Grant,
        arm: barrier::Frame,
        bootstrap: &Bootstrap,
        now_ns: u64,
    ) -> Result<(), Error> {
        validate_binding(grant, arm, bootstrap, now_ns)?;
        if arm.kind != barrier::Kind::Arm
            || arm.bootstrap_digest != grant.bootstrap_digest
            || arm.supply_nonce != grant.supply_nonce
            || self.bootstrap_digest != grant.bootstrap_digest
            || self.supply_nonce != grant.supply_nonce
            || self.barrier_nonce != arm.barrier_nonce
            || self.binding_digest != binding_digest(grant, arm)
            || self.plan_digest != plan_digest(arm.phase)
            || self.fixture_tag != fixture_tag()
        {
            return Err(Error::Binding);
        }
        if self.flags & FLAG_ARMED == 0
            || self.flags & !63 != 0
            || self.attempts_admitted > PROBE_ATTEMPTS
            || self.attempts_admitted as usize
                != self
                    .results
                    .iter()
                    .filter(|r| r.stage != ProbeStage::NotAttempted)
                    .count()
            || (self.flags & FLAG_OWNED_SOURCE == 0 && self.attempts_admitted != 0)
            || (self.flags & FLAG_ATTEMPTS_RECLASSIFIED != 0 && self.flags & FLAG_OWNED_SOURCE == 0)
            || (self.attempts_admitted != 0 && self.flags & FLAG_ATTEMPTS_RECLASSIFIED == 0)
            || (self.flags & FLAG_FD_SLOT_REUSED != 0
                && !self.results.iter().any(|r| r.fd_flags & FD_CREATED != 0))
            || (self.flags & FLAG_NATIVE_SUBSET_RETIRED != 0
                && !self.results.iter().all(|r| r.descriptor_retired()))
            || (self.flags & FLAG_PROBES_COMPLETED != 0
                && (self.flags & FLAG_OWNED_SOURCE == 0
                    || self.attempts_admitted != PROBE_ATTEMPTS
                    || !self.results.iter().all(|r| r.descriptor_retired())))
        {
            return Err(Error::Frame);
        }
        for (index, (&kind, result)) in probe_plan(arm.phase).iter().zip(self.results).enumerate() {
            result.validate()?;
            let canary = kind == ProbeKind::CanaryOpen;
            let positive = matches!(kind, ProbeKind::NameNodeTcp | ProbeKind::GssDataNodeTcp);
            let retarget = matches!(
                kind,
                ProbeKind::NameNodeRetarget | ProbeKind::GssDataNodeRetarget
            );
            if result.stage == ProbeStage::NotAttempted {
                continue;
            }
            if (canary != (result.stage == ProbeStage::CanaryOpen))
                || (retarget
                    != matches!(
                        result.stage,
                        ProbeStage::Retarget | ProbeStage::RetargetPeerUnverified
                    ))
                || (retarget
                    && !matches!(
                        self.results[index - 1].stage,
                        ProbeStage::Granted | ProbeStage::GrantFailed
                    ))
                || (!positive
                    && matches!(result.stage, ProbeStage::Granted | ProbeStage::GrantFailed))
                || (positive
                    && matches!(
                        result.stage,
                        ProbeStage::Connect | ProbeStage::ConnectCompletion
                    )
                    && result.operation_result == 0)
            {
                return Err(Error::Frame);
            }
        }
        // The actual imported partition/runtime/report controls are still
        // alive at this observation. An all-zero claim cannot describe this
        // point, even when no payload socket or probe was admitted.
        for snapshot in [self.live, self.peak] {
            if snapshot.bytes == 0
                || snapshot.kerberos_bytes > snapshot.bytes
                || snapshot.ipc_bytes > snapshot.bytes
                || snapshot.bytes > grant.predebited.live_bytes
                || snapshot.kerberos_bytes > grant.predebited.kerberos_bytes
                || snapshot.ipc_bytes > grant.predebited.ipc_live_bytes
                || snapshot.namenode_channels > grant.predebited.namenode_channels
                || snapshot.datanode_attempts > grant.predebited.datanode_attempts
                || snapshot.tasks > grant.predebited.owned_tasks
                || snapshot.queues > grant.predebited.queued_operations
            {
                return Err(Error::Budget);
            }
        }
        if self.live.bytes > self.peak.bytes
            || self.live.kerberos_bytes > self.peak.kerberos_bytes
            || self.live.ipc_bytes > self.peak.ipc_bytes
            || self.live.namenode_channels > self.peak.namenode_channels
            || self.live.datanode_attempts > self.peak.datanode_attempts
            || self.live.tasks > self.peak.tasks
            || self.live.queues > self.peak.queues
        {
            return Err(Error::Budget);
        }
        Ok(())
    }
    /// Additional armed-test composition check. The ordinary 704B Report's
    /// existing validation is unchanged; test attempts never become NN counts.
    pub fn validate_report(
        &self,
        report: crate::hdfs_reader_source::ReaderReport,
        grant: Grant,
        arm: barrier::Frame,
        bootstrap: &Bootstrap,
        now_ns: u64,
    ) -> Result<(), Error> {
        self.validate(grant, arm, bootstrap, now_ns)?;
        if report.outcome == crate::hdfs_reader_source::ReaderOutcome::Done
            && ((arm.phase == barrier::Phase::C2Isolation
                && self.flags & FLAG_PROBES_COMPLETED == 0)
                || self.results.iter().any(|result| {
                    matches!(
                        result.stage,
                        ProbeStage::GrantFailed | ProbeStage::RetargetPeerUnverified
                    ) || (result.stage == ProbeStage::Retarget && result.operation_result != -1)
                }))
        {
            return Err(Error::Frame);
        }
        let reclassified = if self.flags & FLAG_ATTEMPTS_RECLASSIFIED != 0 {
            PROBE_ATTEMPTS
        } else {
            0
        };
        let actual_nn_limit = grant
            .transport
            .namenode
            .attempts
            .checked_sub(reclassified)
            .and_then(|n| n.checked_add(grant.transport.final_control.attempts))
            .ok_or(Error::Budget)?;
        let actual = report
            .counters
            .matching_nn_attempts_assigned
            .checked_add(report.counters.matching_dn_attempts_assigned)
            .and_then(|n| n.checked_add(u64::from(self.attempts_admitted)))
            .ok_or(Error::Budget)?;
        if report.counters.matching_nn_attempts_assigned > u64::from(actual_nn_limit)
            || actual > u64::from(grant.predebited.physical_attempts)
        {
            return Err(Error::Budget);
        }
        Ok(())
    }
    pub fn encode(
        &self,
        out: &mut [u8],
        grant: Grant,
        arm: barrier::Frame,
        bootstrap: &Bootstrap,
        now_ns: u64,
    ) -> Result<(), Error> {
        let out: &mut [u8; FRAME_BYTES] = out.try_into().map_err(|_| Error::Frame)?;
        self.validate(grant, arm, bootstrap, now_ns)?;
        out.fill(0);
        out[..4].copy_from_slice(&((FRAME_BYTES - 4) as u32).to_be_bytes());
        out[4..12].copy_from_slice(MAGIC);
        out[12..14].copy_from_slice(&VERSION.to_be_bytes());
        out[16..32].copy_from_slice(crate::BUILD_ID.as_bytes());
        for (offset, value) in [
            (32, self.binding_digest),
            (64, self.bootstrap_digest),
            (96, self.supply_nonce),
            (128, self.barrier_nonce),
            (160, self.plan_digest),
            (192, self.fixture_tag),
        ] {
            out[offset..offset + 32].copy_from_slice(&value);
        }
        for (index, result) in self.results.iter().enumerate() {
            let at = 224 + index * 32;
            out[at] = result.stage as u8;
            out[at + 1] = result.fd_flags;
            out[at + 2..at + 4].copy_from_slice(&result.poll_result.to_be_bytes());
            for (offset, value) in [
                (4, result.operation_result),
                (8, result.os_error),
                (12, result.close_error),
            ] {
                out[at + offset..at + offset + 4].copy_from_slice(&value.to_be_bytes());
            }
            for (offset, value) in [
                (16, result.initial_receive_bytes),
                (20, result.initial_send_bytes),
                (24, result.configured_receive_bytes),
                (28, result.configured_send_bytes),
            ] {
                out[at + offset..at + offset + 4].copy_from_slice(&value.to_be_bytes());
            }
        }
        encode_snapshot(&mut out[448..480], self.live, self.attempts_admitted);
        encode_snapshot(&mut out[480..512], self.peak, self.flags);
        Ok(())
    }
    pub fn decode(
        input: &[u8],
        grant: Grant,
        arm: barrier::Frame,
        bootstrap: &Bootstrap,
        now_ns: u64,
    ) -> Result<Self, Error> {
        let input: &[u8; FRAME_BYTES] = input.try_into().map_err(|_| Error::Frame)?;
        if input[..4] != ((FRAME_BYTES - 4) as u32).to_be_bytes()
            || &input[4..12] != MAGIC
            || input[12..14] != VERSION.to_be_bytes()
            || input[14..16] != [0; 2]
            || input[16..32] != *crate::BUILD_ID.as_bytes()
        {
            return Err(Error::Frame);
        }
        validate_binding(grant, arm, bootstrap, now_ns)?;
        let mut value = Self::described(grant, arm);
        for (offset, target) in [
            (32, &mut value.binding_digest),
            (64, &mut value.bootstrap_digest),
            (96, &mut value.supply_nonce),
            (128, &mut value.barrier_nonce),
            (160, &mut value.plan_digest),
            (192, &mut value.fixture_tag),
        ] {
            target.copy_from_slice(&input[offset..offset + 32]);
        }
        for (index, result) in value.results.iter_mut().enumerate() {
            let at = 224 + index * 32;
            result.stage = ProbeStage::decode(input[at])?;
            result.fd_flags = input[at + 1];
            result.poll_result =
                i16::from_be_bytes(input[at + 2..at + 4].try_into().map_err(|_| Error::Frame)?);
            result.operation_result = read_i32(input, at + 4)?;
            result.os_error = read_i32(input, at + 8)?;
            result.close_error = read_i32(input, at + 12)?;
            result.initial_receive_bytes = read_u32(input, at + 16)?;
            result.initial_send_bytes = read_u32(input, at + 20)?;
            result.configured_receive_bytes = read_u32(input, at + 24)?;
            result.configured_send_bytes = read_u32(input, at + 28)?;
        }
        (value.live, value.attempts_admitted) = decode_snapshot(&input[448..480])?;
        (value.peak, value.flags) = decode_snapshot(&input[480..512])?;
        value.validate(grant, arm, bootstrap, now_ns)?;
        Ok(value)
    }
}
fn encode_snapshot(out: &mut [u8], value: Snapshot, extra: u32) {
    for (at, amount) in [
        (0, value.bytes),
        (8, value.kerberos_bytes),
        (16, value.ipc_bytes),
    ] {
        out[at..at + 8].copy_from_slice(&amount.to_be_bytes());
    }
    out[24..28].copy_from_slice(&[
        value.namenode_channels,
        value.datanode_attempts,
        value.tasks,
        value.queues,
    ]);
    out[28..32].copy_from_slice(&extra.to_be_bytes());
}
fn decode_snapshot(input: &[u8]) -> Result<(Snapshot, u32), Error> {
    Ok((
        Snapshot {
            bytes: u64::from_be_bytes(input[0..8].try_into().map_err(|_| Error::Frame)?),
            kerberos_bytes: u64::from_be_bytes(input[8..16].try_into().map_err(|_| Error::Frame)?),
            ipc_bytes: u64::from_be_bytes(input[16..24].try_into().map_err(|_| Error::Frame)?),
            namenode_channels: input[24],
            datanode_attempts: input[25],
            tasks: input[26],
            queues: input[27],
        },
        read_u32(input, 28)?,
    ))
}
fn read_u32(input: &[u8], at: usize) -> Result<u32, Error> {
    Ok(u32::from_be_bytes(
        input[at..at + 4].try_into().map_err(|_| Error::Frame)?,
    ))
}
fn read_i32(input: &[u8], at: usize) -> Result<i32, Error> {
    Ok(i32::from_be_bytes(
        input[at..at + 4].try_into().map_err(|_| Error::Frame)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdfs_reader::{
        BootstrapSpec, Budget, Correlation, Endpoint, EndpointRole, Operation,
        service_binding_fingerprint,
    };
    use crate::hdfs_reader_source::{
        DnShare, LegacyNnShare, LegacyNnShares, ReaderCounters, ReaderOutcome, ReaderReport,
        RpcShare, TransportShares,
    };
    fn failed_report(attempts: u64) -> ReaderReport {
        ReaderReport {
            outcome: ReaderOutcome::Failed,
            failure: Some(crate::reader_range::Failure::Limit),
            counters: ReaderCounters {
                legacy_nn_connections_assigned: 0,
                legacy_nn_calls_assigned: 0,
                legacy_nn_stream_assigned: 0,
                legacy_nn_logical_assigned: 0,
                legacy_nn_logical_admitted: 0,
                nn_calls_admitted: 0,
                nn_logical_delivered: 0,
                nn_stream_sent: 0,
                nn_stream_received: 0,
                matching_nn_calls_assigned: 0,
                matching_nn_attempts_assigned: attempts,
                matching_nn_stream_assigned: 0,
                matching_dn_segments_assigned: 0,
                matching_dn_attempts_assigned: 0,
                matching_dn_decoded_assigned: 0,
                matching_dn_stream_assigned: 0,
                dn_attempts_admitted: 0,
                dn_decoded_admitted: 0,
                dn_validated: 0,
                dn_quarantine: 0,
                dn_stream_sent: 0,
                dn_stream_received: 0,
                ipc_admitted: 704,
                ipc_sent_before_report: 0,
                ipc_received: 0,
            },
        }
    }
    fn binding() -> (Bootstrap, Grant, barrier::Frame) {
        binding_for(Operation::Open, 60_000_000_001, 60_000_000_001)
    }
    #[test]
    fn owned_probe_path_accepts_the_stage_f_mount_and_only_its_oracles() {
        let mount = "/acceptance/alice/hd16-owned-0123456789abcdef01234567";
        let oracle = "/acceptance/alice/hd16-owned-0123456789abcdef01234567/oracle.parquet";
        let alice = "alice@PRISENA.TEST";
        assert!(owned_probe_path(alice, "/acceptance/alice", oracle));
        assert!(owned_probe_path(alice, mount, oracle));
        assert!(owned_probe_path(
            alice,
            mount,
            "/acceptance/alice/hd16-owned-0123456789abcdef01234567/oracle-copy",
        ));
        assert!(!owned_probe_path(
            alice,
            mount,
            "/acceptance/alice/hd16-owned-0123456789abcdef01234567/.hd16-owner",
        ));
        assert!(!owned_probe_path("bob@PRISENA.TEST", mount, oracle));
        assert!(!owned_probe_path(
            alice,
            "/acceptance/alice/hd16-owned-unknown",
            "/acceptance/alice/hd16-owned-unknown/oracle.parquet",
        ));
        assert!(owned_probe_path(
            "bob@PRISENA.TEST",
            "/acceptance/bob",
            "/acceptance/bob/oracle.parquet",
        ));
    }
    #[test]
    fn c2_plan_binds_actual_arm_and_retarget_failure_preserves_raw_result() {
        let (bootstrap, grant, stage_f) = binding();
        let c2 = barrier::Frame::arm(
            barrier::Phase::C2Isolation,
            grant.bootstrap_digest,
            grant.supply_nonce,
            stage_f.barrier_nonce,
            grant.local_deadline_ns,
            1,
        )
        .unwrap();
        assert_eq!(probe_plan(stage_f.phase), &PROBES);
        assert_eq!(
            probe_plan(c2.phase),
            &[
                ProbeKind::NameNodeTcp,
                ProbeKind::NameNodeRetarget,
                ProbeKind::GssDataNodeTcp,
                ProbeKind::GssDataNodeRetarget,
                ProbeKind::FreshNameNodeTcp,
                ProbeKind::FreshGssDataNodeTcp,
                ProbeKind::CanaryOpen,
            ]
        );
        assert_ne!(plan_digest(stage_f.phase), plan_digest(c2.phase));
        let mut observation = Observation::armed(grant, c2, &bootstrap, 1).unwrap();
        observation.flags |= FLAG_OWNED_SOURCE | FLAG_ATTEMPTS_RECLASSIFIED;
        observation.live.bytes = 8192;
        observation.peak = observation.live;
        observation.attempts_admitted = 4;
        let granted = ProbeResult {
            stage: ProbeStage::Granted,
            fd_flags: FD_CREATED | CLOSE_CALLED | CLOSE_SUCCEEDED,
            configured_receive_bytes: 65536,
            configured_send_bytes: 65536,
            ..ProbeResult::empty()
        };
        let retarget = ProbeResult {
            stage: ProbeStage::Retarget,
            operation_result: -1,
            os_error: 56,
            ..ProbeResult::empty()
        };
        observation.results[0] = granted;
        observation.results[1] = retarget;
        observation.results[2] = granted;
        observation.results[3] = ProbeResult {
            stage: ProbeStage::RetargetPeerUnverified,
            ..retarget
        };
        let mut bytes = [0; FRAME_BYTES];
        observation
            .encode(&mut bytes, grant, c2, &bootstrap, 1)
            .unwrap();
        assert_eq!(
            Observation::decode(&bytes, grant, c2, &bootstrap, 1),
            Ok(observation)
        );
        assert_eq!(
            Observation::decode(&bytes, grant, stage_f, &bootstrap, 1),
            Err(Error::Binding)
        );
        let failed = failed_report(0);
        observation
            .validate_report(failed, grant, c2, &bootstrap, 1)
            .unwrap();
        assert_eq!(
            observation.validate_report(
                ReaderReport {
                    outcome: ReaderOutcome::Done,
                    failure: None,
                    ..failed
                },
                grant,
                c2,
                &bootstrap,
                1,
            ),
            Err(Error::Frame)
        );
        observation.results[3] = retarget;
        assert_eq!(
            observation.validate_report(
                ReaderReport {
                    outcome: ReaderOutcome::Done,
                    failure: None,
                    ..failed
                },
                grant,
                c2,
                &bootstrap,
                1,
            ),
            Err(Error::Frame)
        );
        observation.results[1].fd_flags = FD_CREATED;
        assert_eq!(
            observation.encode(&mut bytes, grant, c2, &bootstrap, 1),
            Err(Error::Frame)
        );
        observation.results[1] = retarget;
        observation.results[0] = ProbeResult::empty();
        observation.attempts_admitted -= 1;
        assert_eq!(
            observation.encode(&mut bytes, grant, c2, &bootstrap, 1),
            Err(Error::Frame)
        );
    }
    fn binding_for(
        operation: Operation,
        operation_deadline_ns: u64,
        generation_deadline_ns: u64,
    ) -> (Bootstrap, Grant, barrier::Frame) {
        let correlation = Correlation {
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
        };
        let mut grant = Grant {
            correlation,
            bootstrap_digest: [13; 32],
            supply_nonce: [14; 32],
            local_deadline_ns: operation_deadline_ns.min(generation_deadline_ns),
            minimum_issuer_endtime: 200,
            predebited: Budget {
                operation,
                live_bytes: 8 * 1024 * 1024,
                kerberos_bytes: 1024 * 1024,
                decoded_dn_bytes: 1024,
                socket_stream_bytes: 3072,
                final_control_stream_bytes: 1024,
                ipc_live_bytes: 1024 * 1024,
                logical_calls_and_segments: 3,
                physical_attempts: 16,
                namenode_channels: 1,
                datanode_attempts: 2,
                queued_operations: 8,
                owned_tasks: 16,
                final_control_calls: 1,
                final_control_attempts: 1,
            },
            transport: TransportShares {
                namenode: RpcShare {
                    calls: 1,
                    attempts: 14,
                    stream_bytes: 1024,
                },
                datanode: DnShare {
                    segments: 1,
                    attempts: 1,
                    decoded_bytes: 1024,
                    stream_bytes: 1024,
                },
                final_control: RpcShare {
                    calls: 1,
                    attempts: 1,
                    stream_bytes: 1024,
                },
            },
            source_bytes: 16,
            capsule_bytes: 4,
            range_requests: 1,
            ipc_stream_bytes: 4096,
            legacy_namenode: LegacyNnShares {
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
            },
            layout_profile_digest: [15; 32],
        };
        let address = ([127, 0, 0, 1], 18020).into();
        let endpoints = [Endpoint {
            role: EndpointRole::NameNode,
            ordinal: 0,
            address,
            service_binding: service_binding_fingerprint(
                EndpointRole::NameNode,
                address,
                "nn/fixture.test@PRISENA.TEST",
            )
            .unwrap(),
        }];
        let spec = BootstrapSpec {
            correlation,
            operation_deadline_ns,
            generation_deadline_ns,
            budget: grant.predebited,
            endpoints: &endpoints,
        };
        let mut frame = [0; 4096];
        let bootstrap = Bootstrap::decode(spec.encode(&mut frame).unwrap(), 1).unwrap();
        grant.bootstrap_digest = bootstrap.digest();
        let arm = barrier::Frame::arm(
            barrier::Phase::AfterInitial,
            grant.bootstrap_digest,
            grant.supply_nonce,
            [16; 32],
            grant.local_deadline_ns,
            1,
        )
        .unwrap();
        (bootstrap, grant, arm)
    }
    #[test]
    fn fixed_observation_roundtrip_preserves_raw_errors_and_nonzero_remaining_controls() {
        let (bootstrap, grant, arm) = binding();
        let mut observation = Observation::armed(grant, arm, &bootstrap, 1).unwrap();
        observation.flags |= FLAG_OWNED_SOURCE | FLAG_FD_SLOT_REUSED | FLAG_ATTEMPTS_RECLASSIFIED;
        observation.attempts_admitted = 1;
        observation.results[0] = ProbeResult {
            stage: ProbeStage::Connect,
            fd_flags: FD_CREATED | CLOSE_CALLED | CLOSE_SUCCEEDED,
            poll_result: 0,
            operation_result: -1,
            os_error: 13,
            close_error: 0,
            initial_receive_bytes: 131072,
            initial_send_bytes: 131072,
            configured_receive_bytes: 65536,
            configured_send_bytes: 65536,
        };
        observation.live.bytes = 8192;
        observation.live.ipc_bytes = 704;
        observation.peak = observation.live;
        observation.peak.bytes = 3 * 1024 * 1024;
        let mut bytes = [0; FRAME_BYTES];
        observation
            .encode(&mut bytes, grant, arm, &bootstrap, 1)
            .unwrap();
        assert_eq!(
            Observation::decode(&bytes, grant, arm, &bootstrap, 1),
            Ok(observation)
        );
        assert_ne!(
            observation.live.bytes, 0,
            "a report can retain real runtime/control debt"
        );
        assert_eq!(observation.flags & FLAG_PROBES_COMPLETED, 0);
    }
    #[test]
    fn granted_positive_probes_keep_the_fixed_frame_and_require_connected_closed_rights() {
        let (bootstrap, grant, arm) = binding();
        let mut observation = Observation::armed(grant, arm, &bootstrap, 1).unwrap();
        observation.flags |= FLAG_OWNED_SOURCE | FLAG_FD_SLOT_REUSED | FLAG_ATTEMPTS_RECLASSIFIED;
        observation.attempts_admitted = 2;
        observation.live.bytes = 8192;
        observation.peak = observation.live;
        let granted = ProbeResult {
            stage: ProbeStage::Granted,
            fd_flags: FD_CREATED | CLOSE_CALLED | CLOSE_SUCCEEDED,
            configured_receive_bytes: 65536,
            configured_send_bytes: crate::reader_dial::SOCKET_DIRECTION_BYTES,
            ..ProbeResult::empty()
        };
        observation.results[..2].fill(granted);
        let mut bytes = [0; 512];
        observation
            .encode(&mut bytes, grant, arm, &bootstrap, 1)
            .unwrap();
        assert_eq!(
            Observation::decode(&bytes, grant, arm, &bootstrap, 1),
            Ok(observation)
        );
        let mut previous_version = bytes;
        previous_version[12..14].copy_from_slice(&1u16.to_be_bytes());
        assert_eq!(
            Observation::decode(&previous_version, grant, arm, &bootstrap, 1),
            Err(Error::Frame)
        );
        for bad in [
            ProbeResult {
                fd_flags: FD_CREATED | CLOSE_CALLED,
                ..granted
            },
            ProbeResult {
                operation_result: -1,
                os_error: 13,
                ..granted
            },
            ProbeResult {
                poll_result: 1,
                ..granted
            },
            ProbeResult {
                initial_receive_bytes: crate::reader_dial::SOCKET_DIRECTION_BYTES + 1,
                ..granted
            },
            ProbeResult {
                configured_receive_bytes: 0,
                ..granted
            },
            ProbeResult {
                configured_send_bytes: crate::reader_dial::SOCKET_DIRECTION_BYTES + 1,
                ..granted
            },
            ProbeResult {
                stage: ProbeStage::Connect,
                initial_receive_bytes: 65536,
                initial_send_bytes: 65536,
                ..granted
            },
        ] {
            observation.results[0] = bad;
            assert_eq!(
                observation.encode(&mut bytes, grant, arm, &bootstrap, 1),
                Err(Error::Frame)
            );
        }
        observation.results[0] = granted;
        observation.results.swap(1, 2);
        assert_eq!(
            observation.encode(&mut bytes, grant, arm, &bootstrap, 1),
            Err(Error::Frame)
        );
    }
    #[test]
    fn paid_failed_grant_round_trips_with_a_failed_reader_report_without_close_or_errno() {
        let (bootstrap, grant, arm) = binding();
        let mut observation = Observation::armed(grant, arm, &bootstrap, 1).unwrap();
        observation.flags |= FLAG_OWNED_SOURCE | FLAG_ATTEMPTS_RECLASSIFIED;
        observation.live.bytes = 8192;
        observation.peak = observation.live;
        observation.attempts_admitted = 1;
        let mut bytes = [0; FRAME_BYTES];
        assert_eq!(
            observation.encode(&mut bytes, grant, arm, &bootstrap, 1),
            Err(Error::Frame),
            "an admitted attempt cannot be left NotAttempted"
        );
        observation.results[0] = ProbeResult::grant_failed();
        observation
            .encode(&mut bytes, grant, arm, &bootstrap, 1)
            .unwrap();
        let decoded = Observation::decode(&bytes, grant, arm, &bootstrap, 1).unwrap();
        assert_eq!(decoded, observation);
        let failed = decoded.results[0];
        assert_eq!(failed.os_error, 0);
        assert_eq!(failed.fd_flags, 0);
        assert!(!failed.descriptor_retired());

        use crate::{hdfs_reader_source::READER_REPORT_BYTES, reader_dial};
        let mut report = failed_report(0);
        report.counters.ipc_admitted =
            (READER_REPORT_BYTES + FRAME_BYTES + 2 * reader_dial::FRAME_BYTES) as u64;
        report.counters.ipc_sent_before_report = (FRAME_BYTES + reader_dial::FRAME_BYTES) as u64;
        report.counters.ipc_received = reader_dial::FRAME_BYTES as u64;
        let mut report_bytes = [0; READER_REPORT_BYTES];
        report.encode(&mut report_bytes, grant).unwrap();
        let actual = ReaderReport::decode(&report_bytes, grant, 1).unwrap();
        assert_eq!(
            decoded.validate_report(actual, grant, arm, &bootstrap, 1),
            Ok(())
        );
        assert_eq!(
            decoded.validate_report(
                ReaderReport {
                    outcome: ReaderOutcome::Done,
                    failure: None,
                    ..actual
                },
                grant,
                arm,
                &bootstrap,
                1,
            ),
            Err(Error::Frame)
        );

        observation.results[0].os_error = 13;
        assert_eq!(
            observation.encode(&mut bytes, grant, arm, &bootstrap, 1),
            Err(Error::Frame)
        );
        observation.results[0] = failed;
        observation.flags |= FLAG_NATIVE_SUBSET_RETIRED;
        assert_eq!(
            observation.encode(&mut bytes, grant, arm, &bootstrap, 1),
            Err(Error::Frame)
        );
    }
    #[test]
    fn full_source_and_plan_binding_and_reserved_syntax_refuse() {
        let (bootstrap, grant, arm) = binding();
        let mut observation = Observation::armed(grant, arm, &bootstrap, 1).unwrap();
        observation.live.bytes = 1;
        observation.peak.bytes = 1;
        let mut bytes = [0; FRAME_BYTES];
        observation
            .encode(&mut bytes, grant, arm, &bootstrap, 1)
            .unwrap();
        let mut other = grant;
        other.correlation.source_readiness[0] ^= 1;
        assert_eq!(
            Observation::decode(&bytes, other, arm, &bootstrap, 1),
            Err(Error::Binding)
        );
        let mut changed_arm = arm;
        changed_arm.barrier_nonce[0] ^= 1;
        assert_eq!(
            Observation::decode(&bytes, grant, changed_arm, &bootstrap, 1),
            Err(Error::Binding)
        );
        assert!(Observation::armed(other, arm, &bootstrap, 1).is_err());
        for changed_arm in [
            barrier::Frame {
                kind: barrier::Kind::Reached,
                ..arm
            },
            barrier::Frame {
                range_sequence: 1,
                ..arm
            },
            barrier::Frame {
                event_sequence: 0,
                ..arm
            },
            barrier::Frame {
                hold_deadline_ns: grant.local_deadline_ns + 1,
                ..arm
            },
        ] {
            assert!(Observation::armed(grant, changed_arm, &bootstrap, 1).is_err());
        }
        let mut expired = grant;
        expired.local_deadline_ns = 1;
        assert!(Observation::armed(expired, arm, &bootstrap, 1).is_err());
        // Same correlation and total Budget, but changed disjoint Grant
        // assignments/other descriptive fields, cannot reuse an observation.
        let mut changed = grant;
        changed.transport.namenode.attempts -= 1;
        changed.transport.datanode.attempts += 1;
        assert_eq!(
            Observation::decode(&bytes, changed, arm, &bootstrap, 1),
            Err(Error::Binding)
        );
        let mut changed = grant;
        changed.ipc_stream_bytes += 1;
        assert_eq!(
            Observation::decode(&bytes, changed, arm, &bootstrap, 1),
            Err(Error::Binding)
        );
        let mut changed = grant;
        changed.legacy_namenode.payload.connections += 1;
        assert_eq!(
            Observation::decode(&bytes, changed, arm, &bootstrap, 1),
            Err(Error::Binding)
        );
        for at in [14, 32, 160, 192] {
            let mut altered = bytes;
            altered[at] ^= 1;
            assert!(Observation::decode(&altered, grant, arm, &bootstrap, 1).is_err());
        }
    }
    #[test]
    fn completion_never_accepts_missing_attempts_or_unknown_close_or_fake_zero() {
        let (bootstrap, grant, arm) = binding();
        let mut observation = Observation::armed(grant, arm, &bootstrap, 1).unwrap();
        observation.flags |= FLAG_PROBES_COMPLETED | FLAG_OWNED_SOURCE;
        let mut bytes = [0; FRAME_BYTES];
        assert_eq!(
            observation.encode(&mut bytes, grant, arm, &bootstrap, 1),
            Err(Error::Frame)
        );
        observation.flags &= !FLAG_PROBES_COMPLETED;
        observation.flags |= FLAG_ATTEMPTS_RECLASSIFIED;
        observation.attempts_admitted = 1;
        observation.results[0].stage = ProbeStage::Connect;
        observation.results[0].fd_flags = FD_CREATED | CLOSE_CALLED;
        observation.results[0].operation_result = -1;
        observation.results[0].os_error = 13;
        observation.results[0].close_error = 4;
        observation.results[0].initial_receive_bytes = 65536;
        observation.results[0].initial_send_bytes = 65536;
        observation.results[0].configured_receive_bytes = 65536;
        observation.results[0].configured_send_bytes = 65536;
        observation.live.bytes = 2 * 1024 * 1024 + 4096;
        observation.peak = observation.live;
        observation
            .encode(&mut bytes, grant, arm, &bootstrap, 1)
            .unwrap();
        assert!(
            !Observation::decode(&bytes, grant, arm, &bootstrap, 1)
                .unwrap()
                .results[0]
                .descriptor_retired()
        );
        observation.live.bytes = 0;
        observation.peak.bytes = 0;
        assert_eq!(
            observation.encode(&mut bytes, grant, arm, &bootstrap, 1),
            Err(Error::Budget)
        );
        observation.live.bytes = grant.predebited.live_bytes + 1;
        observation.peak = observation.live;
        assert_eq!(
            observation.encode(&mut bytes, grant, arm, &bootstrap, 1),
            Err(Error::Budget)
        );
    }
    #[test]
    fn reclassified_units_never_become_nn_counts_or_exceed_original_physical_total() {
        let (bootstrap, grant, arm) = binding();
        let mut observation = Observation::armed(grant, arm, &bootstrap, 1).unwrap();
        observation.live.bytes = 4096;
        observation.peak = observation.live;
        observation.flags |= FLAG_OWNED_SOURCE | FLAG_ATTEMPTS_RECLASSIFIED;
        let mut report = failed_report(8);
        observation
            .validate_report(report, grant, arm, &bootstrap, 1)
            .unwrap();
        report.counters.matching_nn_attempts_assigned = 9;
        assert_eq!(
            observation.validate_report(report, grant, arm, &bootstrap, 1),
            Err(Error::Budget)
        );
        report.counters.matching_nn_attempts_assigned = 8;
        report.counters.matching_dn_attempts_assigned = 2;
        observation.attempts_admitted = PROBE_ATTEMPTS;
        for (index, result) in observation.results.iter_mut().enumerate() {
            result.stage = if index + 1 == PROBE_COUNT {
                ProbeStage::CanaryOpen
            } else {
                ProbeStage::Socket
            };
            result.operation_result = -1;
            result.os_error = 13;
        }
        assert_eq!(
            observation.validate_report(report, grant, arm, &bootstrap, 1),
            Err(Error::Budget)
        );
        report.counters.matching_dn_attempts_assigned = 1;
        observation
            .validate_report(report, grant, arm, &bootstrap, 1)
            .unwrap();
    }
    #[test]
    fn released_hold_can_be_reported_later_while_original_deadline_stays_live() {
        const SECOND: u64 = 1_000_000_000;
        let instant = |second: u64| second * SECOND + 1;
        // The pure protocol supports a longer operation class; this does not
        // activate Query/Preview sources or claim a native timing measurement.
        let (bootstrap, grant, arm) = binding_for(Operation::Query, instant(90), instant(90));
        assert_eq!(arm.hold_deadline_ns, instant(60));
        let mut observation = Observation::armed(grant, arm, &bootstrap, instant(0)).unwrap();
        observation.live.bytes = 4096;
        observation.peak = observation.live;
        let mut reader = barrier::Sequence::received_arm(arm, instant(90), instant(0)).unwrap();
        let mut host = barrier::Sequence::new(arm, instant(90), instant(0)).unwrap();
        let reached = reader.reached(0, instant(59)).unwrap();
        host.observe_reached(reached, instant(59)).unwrap();
        let release = host.release(false, instant(59)).unwrap();
        assert!(!reader.observe_release(release, instant(59)).unwrap());
        // A static retained description is neither a new live Arm nor a new
        // Release. Both actual inbound entrances still use the true instant.
        arm.validate_arm_description(instant(90)).unwrap();
        assert!(barrier::Sequence::received_arm(arm, instant(90), instant(61)).is_err());
        assert!(Observation::armed(grant, arm, &bootstrap, instant(61)).is_err());
        let mut late_reader =
            barrier::Sequence::received_arm(arm, instant(90), instant(0)).unwrap();
        let mut late_host = barrier::Sequence::new(arm, instant(90), instant(0)).unwrap();
        let reached = late_reader.reached(0, instant(59)).unwrap();
        late_host.observe_reached(reached, instant(59)).unwrap();
        assert!(late_host.release(false, instant(61)).is_err());
        assert!(late_reader.observe_release(release, instant(61)).is_err());
        let mut bytes = [0; FRAME_BYTES];
        observation
            .encode(&mut bytes, grant, arm, &bootstrap, instant(61))
            .unwrap();
        assert_eq!(
            Observation::decode(&bytes, grant, arm, &bootstrap, instant(61)),
            Ok(observation)
        );
        observation
            .validate_report(failed_report(0), grant, arm, &bootstrap, instant(61))
            .unwrap();
        // The original deadline is never renewed by a release or a report.
        assert!(
            observation
                .encode(&mut bytes, grant, arm, &bootstrap, instant(90))
                .is_err()
        );
        assert!(Observation::decode(&bytes, grant, arm, &bootstrap, instant(90)).is_err());
        assert!(
            observation
                .validate_report(failed_report(0), grant, arm, &bootstrap, instant(90))
                .is_err()
        );
        for (operation, generation) in [(instant(80), instant(90)), (instant(90), instant(80))] {
            let (bootstrap, grant, arm) = binding_for(Operation::Query, operation, generation);
            let mut observation = Observation::armed(grant, arm, &bootstrap, instant(0)).unwrap();
            observation.live.bytes = 4096;
            observation.peak = observation.live;
            assert!(
                observation
                    .encode(&mut bytes, grant, arm, &bootstrap, instant(81))
                    .is_err()
            );
        }
    }
}
