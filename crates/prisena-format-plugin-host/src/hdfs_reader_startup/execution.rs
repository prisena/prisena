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

/// Only the sole physical waiter constructs this, after report validation,
/// Host delivery/secret-buffer Drop, all local endpoints close, actual waitpid
/// and process-group absence. This is not a Host publication receipt; Core
/// still checks the current original source and preserves Worker alias debt.
pub struct ReaderExecutionReap<D> {
    correlation: Correlation,
    bootstrap_digest: [u8; 32],
    report: ReaderReport,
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
    pub fn into_delivery(self) -> D {
        self.delivery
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
    use super::{
        ReaderProcess, checkpoint, monotonic_ns, read_exact_until, spawn_reader, write_all_until,
    };
    use prisena_format_plugin_contract::hdfs_reader::{
        HELLO_FRAME_BYTES, MAX_BOOTSTRAP_FRAME_BYTES, STARTUP_STOP_FRAME_BYTES,
    };
    use prisena_format_plugin_contract::hdfs_reader_source::{
        GRANT_BYTES, READER_REPORT_BYTES, ReaderOutcome, Source,
    };
    use std::os::unix::net::UnixStream;

    authority.checkpoint(&spec.correlation)?;
    let mut unspawned = super::UnspawnedReader {
        correlation: spec.correlation,
        permit: Some(authority.reserve_startup(&spec.correlation)?),
        authority,
    };
    let host = std::env::current_exe().map_err(|_| ReaderStartupError::Executable)?;
    let executable =
        crate::worker_executable_beside(&host).ok_or(ReaderStartupError::Executable)?;
    let correlation = spec.correlation;
    let until = spec.operation_deadline_ns.min(spec.generation_deadline_ns);
    let startup_until = monotonic_ns()?
        .checked_add(5_000_000_000)
        .ok_or(ReaderStartupError::Deadline)?
        .min(until);
    let mut encoded = [0; MAX_BOOTSTRAP_FRAME_BYTES];
    let bytes = spec
        .encode(&mut encoded)
        .map_err(|_| ReaderStartupError::Protocol)?;
    let bootstrap =
        Bootstrap::decode(bytes, monotonic_ns()?).map_err(|_| ReaderStartupError::Protocol)?;
    let (control, child_control) = UnixStream::pair().map_err(|_| ReaderStartupError::Transport)?;
    let (private, child_private) = UnixStream::pair().map_err(|_| ReaderStartupError::Transport)?;
    let (range, child_range) = UnixStream::pair().map_err(|_| ReaderStartupError::Transport)?;
    control
        .set_nonblocking(true)
        .map_err(|_| ReaderStartupError::Transport)?;
    private
        .set_nonblocking(true)
        .map_err(|_| ReaderStartupError::Transport)?;
    authority.checkpoint(&correlation)?;
    let pid = spawn_reader(&executable, [&child_control, &child_private, &child_range])?;
    let mut process = ReaderProcess {
        correlation,
        pid: Some(pid),
        group: Some(pid),
        wait_ownership_lost: false,
        parent_ends: Some([control, private, range]),
        transferred_ends: None,
        permit: unspawned.permit.take(),
        authority,
    };
    drop((child_control, child_private, child_range, executable, host));
    write_all_until(
        process.control_mut()?,
        bytes,
        startup_until,
        authority,
        &correlation,
    )?;
    let mut hello = [0; STARTUP_STOP_FRAME_BYTES];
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
    let start = bootstrap
        .encode_start(&supply_nonce, &mut hello)
        .map_err(|_| ReaderStartupError::Protocol)?;
    write_all_until(
        process.control_mut()?,
        start,
        until,
        authority,
        &correlation,
    )?;
    let mut profile_frame = [0; LAYOUT_PROFILE_BYTES];
    read_exact_until(
        process.control_mut()?,
        &mut profile_frame,
        until,
        authority,
        &correlation,
    )?;
    let profile =
        ReaderLayoutProfile::decode(&profile_frame, &bootstrap, supply_nonce, monotonic_ns()?)
            .map_err(|_| ReaderStartupError::Protocol)?;
    let confined = ConfinedReader {
        bootstrap: &bootstrap,
        supply_nonce,
        profile_frame: &profile_frame,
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
    let mut grant_frame = [0; GRANT_BYTES];
    grant
        .encode(&mut grant_frame, &bootstrap, monotonic_ns()?, now_seconds)
        .map_err(|_| ReaderStartupError::Protocol)?;
    let length = Source::decode(supply.source(), &bootstrap)
        .map_err(|_| ReaderStartupError::Protocol)?
        .length;
    let source = grant.frozen_source(length, &bootstrap);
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
    let mut report_frame = [0; READER_REPORT_BYTES];
    read_exact_until(
        process.control_mut()?,
        &mut report_frame,
        until,
        authority,
        &correlation,
    )?;
    let report = ReaderReport::decode(&report_frame, grant, monotonic_ns()?)
        .map_err(|_| ReaderStartupError::Protocol)?;
    let status = process.wait_until(until, &correlation)?;
    // Reader's final Host-open check follows its report write. Keep this lane
    // alive through actual exit rather than racing that check with our EOF.
    process.close_parent_ends();
    if !libc::WIFEXITED(status)
        || !process.group_is_empty()
        || (libc::WEXITSTATUS(status) == 0) != (report.outcome == ReaderOutcome::Done)
    {
        return Err(ReaderStartupError::Reap);
    }
    authority.checkpoint(&correlation)?;
    let reaped = ReaderExecutionReap {
        correlation,
        bootstrap_digest: bootstrap.digest(),
        report,
        delivery,
    };
    drop(process);
    Ok(reaped)
}

#[cfg(not(target_os = "macos"))]
pub fn execute_hdfs_reader<A: ReaderExecutionAuthority>(
    _spec: &BootstrapSpec<'_>,
    _authority: &A,
) -> Result<ReaderExecutionReap<A::Delivery>> {
    Err(ReaderStartupError::UnsupportedPlatform)
}
