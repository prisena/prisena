//! Real confined Reader continuation. This module owns physical process/FD
//! retirement; Core owns original accounting, credentials and source authority.
use super::{ReaderStartupAuthority, ReaderStartupError, Result};
use prisena_format_plugin_contract::hdfs_reader::{Bootstrap, BootstrapSpec, Correlation};
use prisena_format_plugin_contract::hdfs_reader_source::{
    Grant, LAYOUT_PROFILE_BYTES, ReaderLayoutProfile, ReaderReport,
};
use prisena_format_plugin_contract::reader_range::FrozenSource;
use std::os::fd::OwnedFd;

/// Borrowed proof of this actual Reader's verified confined Hello and Start
/// response. Only the physical supervisor constructs it. It does not mint
/// payment: Core must recompute the profile and debit the original account.
pub struct ConfinedReader<'a> {
    bootstrap: &'a Bootstrap,
    supply_nonce: [u8; 32],
    profile_frame: &'a [u8; LAYOUT_PROFILE_BYTES],
    profile: ReaderLayoutProfile,
}
impl ConfinedReader<'_> {
    pub fn bootstrap(&self) -> &Bootstrap {
        self.bootstrap
    }
    pub fn supply_nonce(&self) -> [u8; 32] {
        self.supply_nonce
    }
    pub fn layout_profile(&self) -> ReaderLayoutProfile {
        self.profile
    }
    pub fn layout_profile_digest(&self) -> [u8; 32] {
        ReaderLayoutProfile::digest(self.profile_frame)
    }
}

/// Mandatory independently owning private material. The concrete original
/// payment stays with its actual source/capsule buffers through send, errors
/// and zeroize/free. A descriptive Grant alone cannot satisfy that obligation.
pub trait ReaderPrivateSupply {
    fn grant(&self) -> Grant;
    fn source(&self) -> &[u8];
    fn capsule(&self) -> &[u8];
}

/// The sole connected range endpoint of this actually started process. There
/// is no public constructor or Clone; no path/local-file FD can replace it.
pub struct ReaderRangeEndpoint {
    descriptor: OwnedFd,
    source: FrozenSource,
}
impl ReaderRangeEndpoint {
    pub fn source(&self) -> &FrozenSource {
        &self.source
    }
    /// The actual native Worker/Job adapter takes physical ownership once. It
    /// must retain its original pending-right/alias payment on ambiguous send.
    pub fn into_descriptor(self) -> OwnedFd {
        self.descriptor
    }
}

/// Original physical cap and disjoint Grant shares, copied only as bounded
/// descriptive data. It creates no Source, allowance or account balance.
#[cfg(feature = "hdfs-reader-test-barriers")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReaderTestAttemptPlan {
    pub original_physical_cap: u32,
    pub grant_namenode: u32,
    pub grant_datanode: u32,
    pub grant_final: u32,
}

/// Only the sole physical waiter constructs this, after report validation,
/// Host delivery/secret-buffer Drop, all local endpoints close, actual waitpid
/// and process-group absence. This is not a Host publication receipt; Core
/// still checks the current original source and preserves Worker alias debt.
pub struct ReaderExecutionReap<D> {
    correlation: Correlation,
    bootstrap_digest: [u8; 32],
    report: ReaderReport,
    #[cfg(feature = "hdfs-reader-test-barriers")]
    observation: Option<prisena_format_plugin_contract::reader_test_observation::Observation>,
    #[cfg(feature = "hdfs-reader-test-barriers")]
    attempt_plan: ReaderTestAttemptPlan,
    delivery: D,
}
impl<D> ReaderExecutionReap<D> {
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
    pub fn bootstrap_digest(&self) -> [u8; 32] {
        self.bootstrap_digest
    }
    pub fn report(&self) -> ReaderReport {
        self.report
    }
    /// Descriptive data only; the owning Reap remains the actual physical fact.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub fn test_observation(
        &self,
    ) -> Option<prisena_format_plugin_contract::reader_test_observation::Observation> {
        self.observation
    }
    /// This borrowed view is minted only from the actual physical Reap owner.
    /// It proves no Host Task/retained alias retirement or account-zero.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    pub fn test_evidence(&self) -> ReaderTestReapEvidence<'_> {
        ReaderTestReapEvidence {
            correlation: &self.correlation,
            bootstrap_digest: &self.bootstrap_digest,
            report: &self.report,
            observation: &self.observation,
            attempt_plan: &self.attempt_plan,
        }
    }
    pub fn into_delivery(self) -> D {
        self.delivery
    }
}

/// Opaque borrowed observation of a genuinely reaped Reader. There is no public
/// constructor, Clone or Copy. A copied report/frame is not this physical fact.
#[cfg(feature = "hdfs-reader-test-barriers")]
pub struct ReaderTestReapEvidence<'a> {
    correlation: &'a Correlation,
    bootstrap_digest: &'a [u8; 32],
    report: &'a ReaderReport,
    observation: &'a Option<prisena_format_plugin_contract::reader_test_observation::Observation>,
    attempt_plan: &'a ReaderTestAttemptPlan,
}
#[cfg(feature = "hdfs-reader-test-barriers")]
impl ReaderTestReapEvidence<'_> {
    pub fn attempt_plan(&self) -> ReaderTestAttemptPlan {
        *self.attempt_plan
    }
    pub fn correlation(&self) -> &Correlation {
        self.correlation
    }
    pub fn bootstrap_digest(&self) -> [u8; 32] {
        *self.bootstrap_digest
    }
    pub fn report(&self) -> ReaderReport {
        *self.report
    }
    pub fn observation(
        &self,
    ) -> Option<prisena_format_plugin_contract::reader_test_observation::Observation> {
        *self.observation
    }
}

/// Core's original-owner adapter. There is no default/no-op implementation.
/// `prepare_after_confined` is the only credential preparation entrance: it
/// runs after real Hello/Start/Profile, freezes no new endpoint, and returns
/// only after the original one-acquisition Host preparation has actually
/// retired its NN/temporary work. Secrets retained in the returned capsule
/// remain charged simultaneously with the predebited Reader import shares.
pub trait ReaderExecutionAuthority: ReaderStartupAuthority {
    type Supply: ReaderPrivateSupply;
    /// Original per-Job pending-right/remote-escrow owner, independent of the
    /// Reader process. Drop must retain unresolved debt, never assume release.
    type Delivery;
    /// Affine custody of one debit from this Reader's original transport
    /// assignment, held across sender close until authenticated retirement or
    /// actual process reap.
    type DialPermit;

    fn reserve_dial(
        &self,
        phase: prisena_format_plugin_contract::reader_dial::Phase,
    ) -> Result<Self::DialPermit>;

    #[cfg(feature = "hdfs-reader-test-barriers")]
    fn test_barrier_phase(
        &self,
    ) -> Option<prisena_format_plugin_contract::reader_test_barrier::Phase> {
        None
    }
    /// Named source-owned quote only. The controller never chooses amounts.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    fn reserve_test_barrier(&self) -> Result<bytes::native_funding::Charge> {
        Err(ReaderStartupError::Funding)
    }
    /// Bind only after real confined Hello, to the actual Arm and genuine
    /// process-owned writer. The fixed original-paid controller owns its gate;
    /// the writer creates no descriptor, task, account or process back-edge.
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    fn register_test_barrier(
        &self,
        _bootstrap: &Bootstrap,
        _arm: prisena_format_plugin_contract::reader_test_barrier::Frame,
        _writer: super::ReaderTestControlWriter,
    ) -> Result<()> {
        Err(ReaderStartupError::Authority)
    }
    /// Nonblocking notification only. Return to the SAME FD204 report reader
    /// immediately so EOF, cancellation and the original deadline remain live.
    #[cfg(feature = "hdfs-reader-test-barriers")]
    fn test_barrier_reached(
        &self,
        _reached: prisena_format_plugin_contract::reader_test_barrier::Frame,
    ) -> Result<()> {
        Err(ReaderStartupError::Authority)
    }
    fn prepare_after_confined(&self, reader: &ConfinedReader<'_>) -> Result<Self::Supply>;
    fn deliver_range(&self, endpoint: ReaderRangeEndpoint) -> Result<Self::Delivery>;
}

/// Drives one Reader on an actual owned/joined blocking producer. No detached
/// task, ambient executable path, credential refresh or retry is provided.
/// Private failure or transfer ambiguity closes/kills/reaps the actual Reader;
/// unresolved process payment follows ReaderProcess's existing retained path.
#[cfg(target_os = "macos")]
pub fn execute_hdfs_reader<A: ReaderExecutionAuthority>(
    spec: &BootstrapSpec<'_>,
    authority: &A,
) -> Result<ReaderExecutionReap<A::Delivery>> {
    use super::{checkpoint, monotonic_ns, read_exact_until, write_all_until};
    use prisena_format_plugin_contract::hdfs_reader::HELLO_FRAME_BYTES;
    use prisena_format_plugin_contract::hdfs_reader_source::{ReaderOutcome, Source};
    use prisena_format_plugin_contract::hdfs_reader_startup_shape::HostStartupFrames;

    authority.checkpoint(&spec.correlation)?;
    let mut unspawned = super::UnspawnedReader {
        correlation: spec.correlation,
        permit: Some(authority.reserve_startup(&spec.correlation)?),
        authority,
    };
    let executable = super::executable::ReaderExecutable::current()?;
    let correlation = spec.correlation;
    let until = spec.operation_deadline_ns.min(spec.generation_deadline_ns);
    let startup_until = monotonic_ns()?
        .checked_add(5_000_000_000)
        .ok_or(ReaderStartupError::Deadline)?
        .min(until);
    let mut frames = HostStartupFrames::new();
    let bytes = spec
        .encode(&mut frames.bootstrap)
        .map_err(|_| ReaderStartupError::Protocol)?;
    let bootstrap =
        Bootstrap::decode(bytes, monotonic_ns()?).map_err(|_| ReaderStartupError::Protocol)?;
    let lanes = super::lanes::ConfiguredStartupLanes::create(
        &mut unspawned,
        startup_until,
        super::lanes::LaneUse::Read,
    )?;
    let mut process = lanes.spawn(executable.path())?;
    write_all_until(
        process.control_mut()?,
        bytes,
        startup_until,
        authority,
        &correlation,
    )?;
    let hello = &mut frames.exchange;
    read_exact_until(
        process.control_mut()?,
        &mut hello[..HELLO_FRAME_BYTES],
        startup_until,
        authority,
        &correlation,
    )?;
    bootstrap
        .verify_confined_hello(&hello[..HELLO_FRAME_BYTES])
        .map_err(|_| ReaderStartupError::Protocol)?;
    if process.try_wait()?.is_some() {
        return Err(ReaderStartupError::Reap);
    }
    authority.checkpoint(&correlation)?;
    let mut supply_nonce = [0; 32];
    getrandom::fill(&mut supply_nonce).map_err(|_| ReaderStartupError::Spawn)?;
    #[cfg(feature = "hdfs-reader-test-barriers")]
    let mut test_barrier =
        super::test_barrier::HostBarrier::prepare(authority, &bootstrap, supply_nonce, until)?;
    #[cfg(feature = "hdfs-reader-test-barriers")]
    if let Some(barrier) = &test_barrier {
        // The process owner alone mints this affine writer borrow. Registration
        // completes before Arm can escape; Drop invalidates before every close.
        let writer =
            super::test_barrier::ReaderTestControlWriter::from_process(process.control_mut()?);
        authority.register_test_barrier(&bootstrap, barrier.arm()?, writer)?;
        barrier.send_arm(process.control_mut()?, until, authority, &correlation)?;
    }
    let start = bootstrap
        .encode_start(&supply_nonce, hello)
        .map_err(|_| ReaderStartupError::Protocol)?;
    write_all_until(
        process.control_mut()?,
        start,
        until,
        authority,
        &correlation,
    )?;
    let profile_frame = &mut frames.profile;
    read_exact_until(
        process.control_mut()?,
        profile_frame,
        until,
        authority,
        &correlation,
    )?;
    let profile =
        ReaderLayoutProfile::decode(profile_frame, &bootstrap, supply_nonce, monotonic_ns()?)
            .map_err(|_| ReaderStartupError::Protocol)?;
    let confined = ConfinedReader {
        bootstrap: &bootstrap,
        supply_nonce,
        profile_frame,
        profile,
    };
    // No credential callback or secret body is reachable before this point.
    authority.checkpoint(&correlation)?;
    let supply = authority.prepare_after_confined(&confined)?;
    authority.checkpoint(&correlation)?;
    checkpoint(until)?;
    let grant = supply.grant();
    if grant.supply_nonce != supply_nonce
        || grant.layout_profile_digest != confined.layout_profile_digest()
        || usize::try_from(grant.source_bytes).ok() != Some(supply.source().len())
        || usize::try_from(grant.capsule_bytes).ok() != Some(supply.capsule().len())
    {
        return Err(ReaderStartupError::Protocol);
    }
    let now_seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|v| i64::try_from(v.as_secs()).ok())
        .ok_or(ReaderStartupError::Deadline)?;
    let grant_frame = &mut frames.grant;
    grant
        .encode(grant_frame, &bootstrap, monotonic_ns()?, now_seconds)
        .map_err(|_| ReaderStartupError::Protocol)?;
    let (source, owned_probe_datanode) = {
        let decoded = Source::decode(supply.source(), &bootstrap)
            .map_err(|_| ReaderStartupError::Protocol)?;
        #[cfg(feature = "hdfs-reader-test-barriers")]
        let owned_probe_datanode = test_barrier.as_ref().and_then(|_| {
            prisena_format_plugin_contract::reader_test_observation::owned_probe_datanode(
                &decoded, &bootstrap,
            )
        });
        #[cfg(not(feature = "hdfs-reader-test-barriers"))]
        let owned_probe_datanode = None;
        (
            grant.frozen_source(decoded.length, &bootstrap),
            owned_probe_datanode,
        )
    };
    let private = &mut process
        .parent_ends
        .as_mut()
        .ok_or(ReaderStartupError::Transport)?[1];
    for bytes in [&grant_frame[..], supply.source(), supply.capsule()] {
        write_all_until(private, bytes, until, authority, &correlation)?;
    }
    // Actual private owners, including crypto/IPC charge, die only after the
    // last successful write. Error paths drop the same owners before reap.
    drop(supply);
    // Move the unique range endpoint out without duplicating its physical FD.
    let [control, private, range] = process
        .parent_ends
        .take()
        .ok_or(ReaderStartupError::Transport)?;
    // Retain the two supervision endpoints in the guard while the Worker owns
    // range. A distinct optional field would avoid a replacement FD; never
    // create another socket as a stand-in for the transferred right.
    process.transferred_ends = Some([control, private]);
    let delivery = authority.deliver_range(ReaderRangeEndpoint {
        descriptor: range.into(),
        source,
    })?;
    let mut run =
        super::dial::DialRun::new(process, &bootstrap, supply_nonce, owned_probe_datanode)?;
    let report_frame = &mut frames.report;
    #[cfg(feature = "hdfs-reader-test-barriers")]
    let mut test_observation = None;
    #[cfg_attr(
        not(feature = "hdfs-reader-test-barriers"),
        expect(
            clippy::never_loop,
            reason = "ordinary Reader accepts one report frame; only the gated test frames continue"
        )
    )]
    loop {
        run.read_control(&mut report_frame[..4], &bootstrap, until)?;
        let total = usize::try_from(u32::from_be_bytes(
            report_frame[..4]
                .try_into()
                .map_err(|_| ReaderStartupError::Protocol)?,
        ))
        .ok()
        .and_then(|n| n.checked_add(4))
        .ok_or(ReaderStartupError::Protocol)?;
        #[cfg(feature = "hdfs-reader-test-barriers")]
        if total == prisena_format_plugin_contract::reader_test_barrier::FRAME_BYTES {
            run.read_control(&mut report_frame[4..total], &bootstrap, until)?;
            test_barrier
                .as_mut()
                .ok_or(ReaderStartupError::Protocol)?
                .reached(&report_frame[..total], authority, &correlation)?;
            continue;
        }
        #[cfg(feature = "hdfs-reader-test-barriers")]
        if total == prisena_format_plugin_contract::reader_test_observation::FRAME_BYTES {
            if test_observation.is_some() {
                return Err(ReaderStartupError::Protocol);
            }
            let arm = test_barrier
                .as_ref()
                .ok_or(ReaderStartupError::Protocol)?
                .arm()?;
            run.read_control(&mut report_frame[4..total], &bootstrap, until)?;
            test_observation = Some(
                prisena_format_plugin_contract::reader_test_observation::Observation::decode(
                    &report_frame[..total],
                    grant,
                    arm,
                    &bootstrap,
                    monotonic_ns()?,
                )
                .map_err(|_| ReaderStartupError::Protocol)?,
            );
            continue;
        }
        if total != report_frame.len() {
            return Err(ReaderStartupError::Protocol);
        }
        run.begin_final_report()?;
        run.read_control(&mut report_frame[4..], &bootstrap, until)?;
        break;
    }
    let report = ReaderReport::decode(report_frame, grant, monotonic_ns()?)
        .map_err(|_| ReaderStartupError::Protocol)?;
    #[cfg(feature = "hdfs-reader-test-barriers")]
    if let Some(barrier) = &test_barrier {
        let arm = barrier.arm()?;
        if let Some(observation) = test_observation {
            observation
                .validate_report(report, grant, arm, &bootstrap, monotonic_ns()?)
                .map_err(|_| ReaderStartupError::Protocol)?;
        } else if arm.phase
            == prisena_format_plugin_contract::reader_test_barrier::Phase::C2Isolation
            && report.outcome == ReaderOutcome::Done
        {
            return Err(ReaderStartupError::Protocol);
        }
    }
    let status = run.process.wait_until(until, &correlation)?;
    // Reader's final Host-open check follows its report write. Keep this lane
    // alive through actual exit rather than racing that check with our EOF.
    if !libc::WIFEXITED(status)
        || !run.process.group_is_empty()
        || (libc::WEXITSTATUS(status) == 0) != (report.outcome == ReaderOutcome::Done)
    {
        return Err(ReaderStartupError::Reap);
    }
    run.require_eof_after_exit()?;
    run.process.close_parent_ends();
    authority.checkpoint(&correlation)?;
    let bootstrap_digest = bootstrap.digest();
    // The actual process/endpoint owner dies BEFORE the physical result/view
    // can be constructed. This does not retire unrelated Host/Worker aliases.
    drop(run);
    Ok(ReaderExecutionReap {
        correlation,
        bootstrap_digest,
        report,
        #[cfg(feature = "hdfs-reader-test-barriers")]
        observation: test_observation,
        #[cfg(feature = "hdfs-reader-test-barriers")]
        attempt_plan: ReaderTestAttemptPlan {
            original_physical_cap: grant.predebited.physical_attempts,
            grant_namenode: grant.transport.namenode.attempts,
            grant_datanode: grant.transport.datanode.attempts,
            grant_final: grant.transport.final_control.attempts,
        },
        delivery,
    })
}

#[cfg(not(target_os = "macos"))]
pub fn execute_hdfs_reader<A: ReaderExecutionAuthority>(
    _spec: &BootstrapSpec<'_>,
    _authority: &A,
) -> Result<ReaderExecutionReap<A::Delivery>> {
    Err(ReaderStartupError::UnsupportedPlatform)
}
