//! Host-owned startup and actual reap of the selected same-binary Reader role.
//!
//! This increment admits no private credential/read operation. It exercises the
//! real non-secret bootstrap, post-confinement Hello and normal Stop/exit path.
//! The returned receipt is deliberately not a source/publication receipt.

use prisena_format_plugin_contract::hdfs_reader::{BootstrapSpec, Correlation};

#[cfg(target_os = "macos")]
mod dial;
#[cfg(target_os = "macos")]
mod executable;
mod execution;
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
mod test_barrier;
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
pub use test_barrier::{
    IPC_BYTES as READER_TEST_BARRIER_IPC_BYTES, ReaderTestControlWriter,
    requested_layouts as reader_test_barrier_requested_layouts,
};

#[cfg(target_os = "macos")]
mod lanes;
mod qualification;
mod retirement;
pub use qualification::{
    ReaderStartupFundingDomain, ReaderStartupSourcePart, SelectedReaderStartupCensus,
};
pub use retirement::{
    AuthenticatedReaderFormatEpochReaped, AuthenticatedReaderValuesReleased,
    AuthenticatedReaderWorkRetired, ReaderSettlementControlRetired, ReaderStartupLocalRetired,
};

#[cfg(all(test, target_os = "macos"))]
mod ownership_tests;
pub use execution::{
    ConfinedReader, ReaderExecutionAuthority, ReaderExecutionReap, ReaderPrivateSupply,
    ReaderRangeEndpoint, execute_hdfs_reader,
};
#[cfg(feature = "hdfs-reader-test-barriers")]
pub use execution::{ReaderTestAttemptPlan, ReaderTestReapEvidence};

#[cfg(target_os = "macos")]
use {
    prisena_format_plugin_contract::hdfs_reader::{
        Bootstrap, HELLO_FRAME_BYTES, READER_BOOTSTRAP_FD, READER_PRIVATE_FD, READER_RANGE_FD,
    },
    prisena_format_plugin_contract::hdfs_reader_startup_shape::HostStartupFrames,
    std::{
        ffi::CStr,
        io::{self, Read, Write},
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd},
            unix::net::UnixStream,
        },
        ptr,
        time::Duration,
    },
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReaderStartupError {
    Authority,
    Funding,
    Protocol,
    Deadline,
    Executable,
    Transport,
    Spawn,
    Reap,
    UnsupportedPlatform,
}

impl std::fmt::Display for ReaderStartupError {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str(match self {
            Self::Authority => "hdfsReaderStartup:authority",
            Self::Funding => "hdfsReaderStartup:funding",
            Self::Protocol => "hdfsReaderStartup:protocol",
            Self::Deadline => "hdfsReaderStartup:deadline",
            Self::Executable => "hdfsReaderStartup:executable",
            Self::Transport => "hdfsReaderStartup:transport",
            Self::Spawn => "hdfsReaderStartup:spawn",
            Self::Reap => "hdfsReaderStartup:reap",
            Self::UnsupportedPlatform => "hdfsReaderStartup:unsupportedPlatform",
        })
    }
}
impl std::error::Error for ReaderStartupError {}
type Result<T> = std::result::Result<T, ReaderStartupError>;

/// Native original-owner admission. No default/mock implementation is provided.
///
/// The concrete core implementation must reserve from its singleton original
/// local/aggregate account before this module creates any socket or process:
/// one Reader, all six socket ends plus three temporary spawn-source duplicates,
/// original-control/task ownership and the complete selected startup census.
/// Include measurable Host and child pre-Grant frames, storage, actual capacities,
/// controls/futures, path/CString copies, spawn controls and their true overlap.
/// AF_UNIX requires an independent source-bound platform allowance and finite FD
/// lifecycle, covering admitted initial/configured capacities; socket high-water
/// readback is not actual kernel-memory measurement or original payment.
/// ADR-0252 makes opaque system costs explicit residuals while
/// preserving measurable ownership, the original payer and actual retirement.
/// The decision is not qualification: no positive native constructor is opened
/// here, and a missing source/platform/child quote still refuses dispatch. Neither
/// a visible-storage subtotal, the NN TCP price, caller bytes nor wire `Budget`
/// qualifies startup. This trait declares no complete OS-backing or RSS proof.
///
/// The native caller must create and register fresh launch_nonce/reader_epoch
/// under its original paid control owner before this call, and pass that final
/// correlation unchanged. All checkpoints, the reservation and actual wire
/// messages must refer to that same complete tuple. This module generates only
/// the later shutdown challenge; it never rewrites an admitted identity.
pub trait ReaderStartupAuthority {
    /// An independently owning original payment. Forgetting it must retain the
    /// underlying debit; borrowed guards/references do not satisfy this contract.
    type Permit: Send + 'static;
    fn reserve_startup(&self, correlation: &Correlation) -> Result<Self::Permit>;
    /// Checks original deadline, revocation, Binding, Generation, source, Job,
    /// Worker epoch/readiness and native source liveness; never refreshes them.
    fn checkpoint(&self, correlation: &Correlation) -> Result<()>;
    /// Report only an actual observed, positive owned pid/group. The supervisor
    /// retains the original permit if kill/reap cannot be established.
    fn record_unresolved_process(&self, process_id: i32);
    /// No pid/group identity was observed. The original permit is retained;
    /// this cannot authorize signal, wait, process lookup or a no-child refund.
    fn record_unknown_process_identity(&self, uncertainty: ReaderProcessIdentityUnknown);
    /// Resource retirement only, including failed startup/preparation/delivery.
    /// Only the sole native waiter constructs this proof, after all local ends
    /// close and actual waitpid plus group absence. It grants no publication or
    /// Format alias release. Source-free callers may rely on Permit Drop alone.
    fn record_process_reaped(&self, _proof: ReaderProcessReaped) {}
    /// Only the pre-spawn guard reports this after actual local owner Drop.
    /// It must not be confused with a child that was spawned and later reaped.
    fn record_startup_local_retired(&self, _proof: ReaderStartupLocalRetired) {}
    /// Invalidate the actual borrowed writer under the SAME exclusive gate used
    /// for an external write, before the process owner closes/reuses its FD.
    /// This must be allocation-free and must not wait for external release.
    /// Failure/panic retains the actual descriptors and original process debt.
    #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
    fn retire_test_barrier_writer(&self, _correlation: &Correlation) -> Result<()> {
        Ok(())
    }
}

/// Actual native process retirement; no public constructor, decoder or Clone.
/// Separate from a successful source report and the final Host receipt.
pub struct ReaderProcessReaped {
    correlation: Correlation,
}

/// A native uncertainty report with NO process target. It states neither that
/// a child exists nor that none exists. Only the retaining physical owner can
/// produce it; no decoder, Clone or caller-supplied pid can fill the gap.
pub struct ReaderProcessIdentityUnknown {
    correlation: Correlation,
}
impl ReaderProcessIdentityUnknown {
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}
impl ReaderProcessReaped {
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
}

/// Ordinary source-free startup completion. Only the real supervisor can create
/// this receipt; it supplies no read, credential or final publication authority.
pub struct ReaderStartupReap {
    correlation: Correlation,
    bootstrap_digest: [u8; 32],
}
impl ReaderStartupReap {
    pub fn correlation(&self) -> &Correlation {
        &self.correlation
    }
    pub fn bootstrap_digest(&self) -> [u8; 32] {
        self.bootstrap_digest
    }
}

/// Locate the existing Worker only beside the running native Host, launch its
/// explicit Reader role, prove its exact confined Hello, stop it and observe
/// actual success exit/reap plus process-group absence. No caller path, PATH,
/// environment, scratch, source secret or extra executable is accepted.
///
/// This synchronous lifecycle must be driven on an owned blocking worker and
/// actually joined by the application supervisor. Dropping an outer async future
/// is not a completed native operation. This increment starts no background task.
#[cfg(target_os = "macos")]
pub fn verify_hdfs_reader_startup<A: ReaderStartupAuthority>(
    spec: &BootstrapSpec<'_>,
    authority: &A,
) -> Result<ReaderStartupReap> {
    authority.checkpoint(&spec.correlation)?;
    let mut unspawned = UnspawnedReader {
        correlation: spec.correlation,
        permit: Some(authority.reserve_startup(&spec.correlation)?),
        authority,
    };
    let executable = executable::ReaderExecutable::current()?;
    // Native admission has already generated, registered and paid the unique
    // immutable launch/Reader correlation. Never change it after checkpoint or
    // reserve: the original owner validates the same complete tuple throughout.
    let correlation = spec.correlation;
    authority.checkpoint(&correlation)?;
    let spec = BootstrapSpec {
        correlation,
        operation_deadline_ns: spec.operation_deadline_ns,
        generation_deadline_ns: spec.generation_deadline_ns,
        budget: spec.budget,
        endpoints: spec.endpoints,
    };
    let original_deadline = spec.operation_deadline_ns.min(spec.generation_deadline_ns);
    let startup_deadline = monotonic_ns()?
        .checked_add(5_000_000_000)
        .ok_or(ReaderStartupError::Deadline)?
        .min(original_deadline);
    let mut frames = HostStartupFrames::new();
    let encoded = spec
        .encode(&mut frames.bootstrap)
        .map_err(|_| ReaderStartupError::Protocol)?;
    let bootstrap =
        Bootstrap::decode(encoded, monotonic_ns()?).map_err(|_| ReaderStartupError::Protocol)?;
    let lanes = lanes::ConfiguredStartupLanes::create(
        &mut unspawned,
        startup_deadline,
        lanes::LaneUse::StartupProbe,
    )?;
    let mut process = lanes.spawn(executable.path())?;
    write_all_until(
        process.control_mut()?,
        encoded,
        startup_deadline,
        authority,
        &correlation,
    )?;
    let handshake = &mut frames.exchange;
    read_exact_until(
        process.control_mut()?,
        &mut handshake[..HELLO_FRAME_BYTES],
        startup_deadline,
        authority,
        &correlation,
    )?;
    bootstrap
        .verify_confined_hello(&handshake[..HELLO_FRAME_BYTES])
        .map_err(|_| ReaderStartupError::Protocol)?;
    if process.try_wait()?.is_some() {
        return Err(ReaderStartupError::Reap);
    }
    authority.checkpoint(&correlation)?;
    let mut shutdown_nonce = [0; 32];
    getrandom::fill(&mut shutdown_nonce).map_err(|_| ReaderStartupError::Spawn)?;
    let stop = bootstrap
        .encode_startup_stop(&shutdown_nonce, handshake)
        .map_err(|_| ReaderStartupError::Protocol)?;
    write_all_until(
        process.control_mut()?,
        stop,
        original_deadline,
        authority,
        &correlation,
    )?;
    read_exact_until(
        process.control_mut()?,
        handshake,
        original_deadline,
        authority,
        &correlation,
    )?;
    bootstrap
        .verify_startup_stopped(&shutdown_nonce, handshake)
        .map_err(|_| ReaderStartupError::Protocol)?;
    process.close_parent_ends();
    let status = process.wait_until(original_deadline, &correlation)?;
    if !libc::WIFEXITED(status) || libc::WEXITSTATUS(status) != 0 || !process.group_is_empty() {
        return Err(ReaderStartupError::Reap);
    }
    authority.checkpoint(&correlation)?;
    let receipt = ReaderStartupReap {
        correlation,
        bootstrap_digest: bootstrap.digest(),
    };
    // All child/Host ends are closed; actual waitpid and group absence succeeded.
    // This retires only the startup's permit, not any future source/range alias.
    drop(process);
    Ok(receipt)
}

#[cfg(not(target_os = "macos"))]
pub fn verify_hdfs_reader_startup<A: ReaderStartupAuthority>(
    _spec: &BootstrapSpec<'_>,
    _authority: &A,
) -> Result<ReaderStartupReap> {
    Err(ReaderStartupError::UnsupportedPlatform)
}

#[cfg(target_os = "macos")]
struct UnspawnedReader<'a, A: ReaderStartupAuthority> {
    correlation: Correlation,
    permit: Option<A::Permit>,
    authority: &'a A,
}
#[cfg(target_os = "macos")]
impl<A: ReaderStartupAuthority> Drop for UnspawnedReader<'_, A> {
    fn drop(&mut self) {
        if self.permit.is_some() {
            // Created before every fallible local startup owner; Rust destroys
            // those later locals first on every early return. Successful spawn
            // moves its permit into ReaderProcess without a fallible gap.
            self.authority
                .record_startup_local_retired(ReaderStartupLocalRetired {
                    correlation: self.correlation,
                });
        }
    }
}

#[cfg(target_os = "macos")]
struct ReaderProcess<'a, A: ReaderStartupAuthority> {
    correlation: Correlation,
    pid: Option<libc::pid_t>,
    group: Option<libc::pid_t>,
    wait_ownership_lost: bool,
    parent_ends: Option<[UnixStream; 3]>,
    /// Supervision ends after the unique range endpoint moves to the Worker.
    transferred_ends: Option<[UnixStream; 2]>,
    permit: Option<A::Permit>,
    authority: &'a A,
}
#[cfg(target_os = "macos")]
impl<A: ReaderStartupAuthority> ReaderProcess<'_, A> {
    fn dial_lanes(&self) -> Result<(&UnixStream, &UnixStream)> {
        self.transferred_ends
            .as_ref()
            .map(|[control, private]| (control, private))
            .ok_or(ReaderStartupError::Transport)
    }

    fn control_mut(&mut self) -> Result<&mut UnixStream> {
        if let Some(ends) = self.parent_ends.as_mut() {
            Ok(&mut ends[0])
        } else {
            self.transferred_ends
                .as_mut()
                .map(|ends| &mut ends[0])
                .ok_or(ReaderStartupError::Transport)
        }
    }
    fn close_parent_ends(&mut self) {
        if self.parent_ends.is_none() && self.transferred_ends.is_none() {
            return;
        }
        #[cfg(feature = "hdfs-reader-test-barriers")]
        {
            // A failed/unwinding controller cannot let its stale borrow target a
            // later reused FD. Leak the real ends and retain original debt.
            let retired = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.authority.retire_test_barrier_writer(&self.correlation)
            }));
            if !matches!(retired, Ok(Ok(()))) {
                std::mem::forget(self.parent_ends.take());
                std::mem::forget(self.transferred_ends.take());
                self.wait_ownership_lost = true;
                return;
            }
        }
        if let Some(ends) = self.parent_ends.take() {
            for stream in &ends {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
            drop(ends);
        }
        if let Some(ends) = self.transferred_ends.take() {
            for stream in &ends {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
            drop(ends);
        }
    }
    fn try_wait(&mut self) -> Result<Option<i32>> {
        if self.wait_ownership_lost {
            return Err(ReaderStartupError::Reap);
        }
        let pid = self.pid.ok_or(ReaderStartupError::Reap)?;
        let mut status = 0;
        loop {
            let result = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
            if result == pid {
                self.pid = None;
                return Ok(Some(status));
            }
            if result == 0 {
                return Ok(None);
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                if error.raw_os_error() == Some(libc::ECHILD) {
                    self.wait_ownership_lost = true;
                }
                return Err(ReaderStartupError::Reap);
            }
        }
    }
    fn wait_until(&mut self, deadline: u64, correlation: &Correlation) -> Result<i32> {
        loop {
            self.authority.checkpoint(correlation)?;
            if let Some(status) = self.try_wait()? {
                return Ok(status);
            }
            checkpoint(deadline)?;
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn group_is_empty(&mut self) -> bool {
        let Some(group) = self.group else {
            return true;
        };
        if unsafe { libc::kill(-group, 0) } < 0
            && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        {
            self.group = None;
            true
        } else {
            false
        }
    }
    fn abort_and_reap(&mut self) -> bool {
        // Once waitpid has reaped the child, the numeric PID/PGID may be reused.
        // An unresolved group then remains an obligation; it is not authority
        // to signal a potentially unrelated replacement process group.
        if self.wait_ownership_lost {
            return false;
        }
        if self.pid.is_none() {
            return self.group_is_empty();
        }
        // The native supervisor is the sole waiter. First detect an observed
        // ownership loss; ECHILD is never permission to signal the old number.
        match self.try_wait() {
            Ok(Some(_)) => return self.group_is_empty(),
            Ok(None) => {}
            Err(_) => return false,
        }
        if let Some(group) = self.group {
            unsafe { libc::kill(-group, libc::SIGKILL) };
        }
        if let Some(pid) = self.pid {
            let mut status = 0;
            loop {
                let result = unsafe { libc::waitpid(pid, &mut status, 0) };
                if result == pid {
                    self.pid = None;
                    break;
                }
                if result < 0 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                // ECHILD alone is not our observed actual wait; keep obligation.
                if io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD) {
                    self.wait_ownership_lost = true;
                }
                return false;
            }
        }
        self.group_is_empty()
    }
}
#[cfg(target_os = "macos")]
impl<A: ReaderStartupAuthority> Drop for ReaderProcess<'_, A> {
    fn drop(&mut self) {
        self.close_parent_ends();
        if !self.wait_ownership_lost && self.pid.is_none() && self.group.is_none() {
            self.authority.record_process_reaped(ReaderProcessReaped {
                correlation: self.correlation,
            });
            return;
        }
        if self.abort_and_reap() {
            self.authority.record_process_reaped(ReaderProcessReaped {
                correlation: self.correlation,
            });
        } else {
            // Retain the original payment before invoking the mandatory report;
            // even a panicking report must not release an unresolved obligation.
            if let Some(permit) = self.permit.take() {
                std::mem::forget(permit);
            }
            if let Some(identity) = self.pid.or(self.group).filter(|value| *value > 0) {
                self.authority.record_unresolved_process(identity);
            } else {
                self.authority
                    .record_unknown_process_identity(ReaderProcessIdentityUnknown {
                        correlation: self.correlation,
                    });
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn spawn_reader<A: ReaderStartupAuthority>(
    executable: &CStr,
    streams: [&UnixStream; 3],
    attempt: &mut lanes::SpawnAttempt<'_, '_, A>,
    #[cfg(test)] fault: SpawnFault,
) -> Result<libc::pid_t> {
    // Sources live above all fixed targets before any dup2 can overwrite one.
    let mut sources: [Option<OwnedFd>; 3] = [None, None, None];
    for (index, stream) in streams.into_iter().enumerate() {
        attempt.checkpoint()?;
        #[cfg(test)]
        spawn_test_step(fault, SpawnFault::Dup(index))?;
        let fd = unsafe {
            libc::fcntl(
                stream.as_raw_fd(),
                libc::F_DUPFD_CLOEXEC,
                READER_RANGE_FD + 1,
            )
        };
        if fd < 0 {
            return Err(ReaderStartupError::Spawn);
        }
        sources[index] = Some(unsafe { OwnedFd::from_raw_fd(fd) });
        #[cfg(test)]
        record_test_duplicate(index, fd);
    }
    let sources = sources.map(|source| source.expect("three pre-spawn duplicates owned"));
    let role = c"--hdfs-reader";
    attempt.checkpoint()?;
    #[cfg(test)]
    spawn_test_step(fault, SpawnFault::ActionsInit)?;
    let mut actions = SpawnActions::new()?;
    for (fd, flags) in [
        (0, libc::O_RDONLY),
        (1, libc::O_WRONLY),
        (2, libc::O_WRONLY),
    ] {
        attempt.checkpoint()?;
        #[cfg(test)]
        spawn_test_step(fault, SpawnFault::Action(fd as usize))?;
        spawn_result(unsafe {
            libc::posix_spawn_file_actions_addopen(
                &mut actions.value,
                fd,
                c"/dev/null".as_ptr(),
                flags,
                0,
            )
        })?;
    }
    for (source, target) in
        sources
            .iter()
            .zip([READER_BOOTSTRAP_FD, READER_PRIVATE_FD, READER_RANGE_FD])
    {
        attempt.checkpoint()?;
        #[cfg(test)]
        let action = match target {
            READER_BOOTSTRAP_FD => 3,
            READER_PRIVATE_FD => 5,
            READER_RANGE_FD => 7,
            _ => unreachable!("fixed startup descriptor targets"),
        };
        #[cfg(test)]
        spawn_test_step(fault, SpawnFault::Action(action))?;
        spawn_result(unsafe {
            libc::posix_spawn_file_actions_adddup2(&mut actions.value, source.as_raw_fd(), target)
        })?;
        attempt.checkpoint()?;
        #[cfg(test)]
        spawn_test_step(fault, SpawnFault::Action(action + 1))?;
        spawn_result(unsafe {
            libc::posix_spawn_file_actions_addclose(&mut actions.value, source.as_raw_fd())
        })?;
    }
    unsafe extern "C" {
        fn posix_spawn_file_actions_addchdir_np(
            actions: *mut libc::posix_spawn_file_actions_t,
            path: *const libc::c_char,
        ) -> libc::c_int;
    }
    attempt.checkpoint()?;
    #[cfg(test)]
    spawn_test_step(fault, SpawnFault::Action(9))?;
    spawn_result(unsafe {
        posix_spawn_file_actions_addchdir_np(&mut actions.value, c"/".as_ptr())
    })?;
    attempt.checkpoint()?;
    #[cfg(test)]
    spawn_test_step(fault, SpawnFault::AttributesInit)?;
    let mut attributes = SpawnAttributes::new()?;
    attempt.checkpoint()?;
    #[cfg(test)]
    spawn_test_step(fault, SpawnFault::AttributesFlags)?;
    spawn_result(unsafe {
        libc::posix_spawnattr_setflags(
            &mut attributes.value,
            (libc::POSIX_SPAWN_CLOEXEC_DEFAULT | libc::POSIX_SPAWN_SETPGROUP) as libc::c_short,
        )
    })?;
    attempt.checkpoint()?;
    #[cfg(test)]
    spawn_test_step(fault, SpawnFault::AttributesGroup)?;
    spawn_result(unsafe { libc::posix_spawnattr_setpgroup(&mut attributes.value, 0) })?;
    let mut argv = [
        executable.as_ptr().cast_mut(),
        role.as_ptr().cast_mut(),
        ptr::null_mut(),
    ];
    let mut envp = [ptr::null_mut()];
    let mut pid = 0;
    attempt.checkpoint()?;
    attempt.begin_native_call();
    #[cfg(test)]
    match fault {
        SpawnFault::KnownNoChild => {
            attempt.returned_no_child();
            return Err(ReaderStartupError::Spawn);
        }
        SpawnFault::Unknown => return Err(ReaderStartupError::Reap),
        SpawnFault::PanicUnknown => panic!("injected unobservable spawn outcome"),
        _ => {}
    }
    let result = unsafe {
        libc::posix_spawn(
            &mut pid,
            executable.as_ptr(),
            &actions.value,
            &attributes.value,
            argv.as_mut_ptr(),
            envp.as_mut_ptr(),
        )
    };
    if result != 0 {
        // Selected SDK27 contract: a nonzero return creates no child. This
        // fact cannot be generalized to an unknown result or another platform.
        attempt.returned_no_child();
        return Err(ReaderStartupError::Spawn);
    }
    if pid <= 0 {
        return Err(ReaderStartupError::Reap);
    }
    Ok(pid)
}

#[cfg(all(test, target_os = "macos"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SpawnFault {
    None,
    Dup(usize),
    ActionsInit,
    Action(usize),
    AttributesInit,
    AttributesFlags,
    AttributesGroup,
    KnownNoChild,
    Unknown,
    PanicUnknown,
}
#[cfg(all(test, target_os = "macos"))]
fn spawn_test_step(selected: SpawnFault, step: SpawnFault) -> Result<()> {
    if selected == step {
        Err(ReaderStartupError::Spawn)
    } else {
        Ok(())
    }
}
#[cfg(all(test, target_os = "macos"))]
thread_local! {
    static TEST_DUPLICATES: std::cell::Cell<[i32; 3]> = const { std::cell::Cell::new([-1; 3]) };
}
#[cfg(all(test, target_os = "macos"))]
fn record_test_duplicate(index: usize, fd: i32) {
    TEST_DUPLICATES.with(|cell| {
        let mut fds = cell.get();
        fds[index] = fd;
        cell.set(fds);
    });
}

#[cfg(target_os = "macos")]
struct SpawnActions {
    value: libc::posix_spawn_file_actions_t,
}
#[cfg(target_os = "macos")]
impl SpawnActions {
    fn new() -> Result<Self> {
        let mut value = std::mem::MaybeUninit::uninit();
        spawn_result(unsafe { libc::posix_spawn_file_actions_init(value.as_mut_ptr()) })?;
        Ok(Self {
            value: unsafe { value.assume_init() },
        })
    }
}
#[cfg(target_os = "macos")]
impl Drop for SpawnActions {
    fn drop(&mut self) {
        unsafe { libc::posix_spawn_file_actions_destroy(&mut self.value) };
    }
}
#[cfg(target_os = "macos")]
struct SpawnAttributes {
    value: libc::posix_spawnattr_t,
}
#[cfg(target_os = "macos")]
impl SpawnAttributes {
    fn new() -> Result<Self> {
        let mut value = std::mem::MaybeUninit::uninit();
        spawn_result(unsafe { libc::posix_spawnattr_init(value.as_mut_ptr()) })?;
        Ok(Self {
            value: unsafe { value.assume_init() },
        })
    }
}
#[cfg(target_os = "macos")]
impl Drop for SpawnAttributes {
    fn drop(&mut self) {
        unsafe { libc::posix_spawnattr_destroy(&mut self.value) };
    }
}
#[cfg(target_os = "macos")]
fn spawn_result(result: i32) -> Result<()> {
    if result == 0 {
        Ok(())
    } else {
        Err(ReaderStartupError::Spawn)
    }
}

/// Read the same native monotonic epoch used by the actual Reader protocol.
/// This observes time only; it creates no deadline, authority or payment.
pub fn reader_monotonic_ns() -> Result<u64> {
    #[cfg(target_os = "macos")]
    {
        monotonic_ns()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(ReaderStartupError::UnsupportedPlatform)
    }
}

#[cfg(target_os = "macos")]
fn monotonic_ns() -> Result<u64> {
    let mut value = std::mem::MaybeUninit::<libc::timespec>::uninit();
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, value.as_mut_ptr()) } != 0 {
        return Err(ReaderStartupError::Deadline);
    }
    let value = unsafe { value.assume_init() };
    u64::try_from(value.tv_sec)
        .ok()
        .and_then(|seconds| seconds.checked_mul(1_000_000_000))
        .and_then(|seconds| {
            u64::try_from(value.tv_nsec)
                .ok()
                .filter(|nanos| *nanos < 1_000_000_000)
                .and_then(|nanos| seconds.checked_add(nanos))
        })
        .ok_or(ReaderStartupError::Deadline)
}
#[cfg(target_os = "macos")]
fn checkpoint(deadline: u64) -> Result<()> {
    if monotonic_ns()? < deadline {
        Ok(())
    } else {
        Err(ReaderStartupError::Deadline)
    }
}
#[cfg(target_os = "macos")]
fn wait<A: ReaderStartupAuthority>(
    stream: &UnixStream,
    events: i16,
    deadline: u64,
    authority: &A,
    correlation: &Correlation,
) -> Result<()> {
    loop {
        authority.checkpoint(correlation)?;
        let remaining = deadline
            .checked_sub(monotonic_ns()?)
            .filter(|remaining| *remaining != 0)
            .ok_or(ReaderStartupError::Deadline)?;
        let mut item = libc::pollfd {
            fd: stream.as_raw_fd(),
            events,
            revents: 0,
        };
        let result =
            unsafe { libc::poll(&mut item, 1, remaining.div_ceil(1_000_000).min(250) as i32) };
        if result > 0 {
            return if item.revents & events != 0 {
                Ok(())
            } else {
                Err(ReaderStartupError::Transport)
            };
        }
        if result < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return Err(ReaderStartupError::Transport);
        }
    }
}
#[cfg(target_os = "macos")]
fn read_exact_until<A: ReaderStartupAuthority>(
    stream: &mut UnixStream,
    mut bytes: &mut [u8],
    deadline: u64,
    authority: &A,
    correlation: &Correlation,
) -> Result<()> {
    while !bytes.is_empty() {
        authority.checkpoint(correlation)?;
        checkpoint(deadline)?;
        match stream.read(bytes) {
            Ok(0) => return Err(ReaderStartupError::Transport),
            Ok(length) => {
                bytes = &mut bytes[length..];
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                wait(stream, libc::POLLIN, deadline, authority, correlation)?
            }
            Err(_) => return Err(ReaderStartupError::Transport),
        }
    }
    authority.checkpoint(correlation)?;
    checkpoint(deadline)
}
#[cfg(target_os = "macos")]
fn write_all_until<A: ReaderStartupAuthority>(
    stream: &mut UnixStream,
    mut bytes: &[u8],
    deadline: u64,
    authority: &A,
    correlation: &Correlation,
) -> Result<()> {
    while !bytes.is_empty() {
        authority.checkpoint(correlation)?;
        checkpoint(deadline)?;
        match stream.write(bytes) {
            Ok(0) => return Err(ReaderStartupError::Transport),
            Ok(length) => {
                bytes = &bytes[length..];
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                wait(stream, libc::POLLOUT, deadline, authority, correlation)?
            }
            Err(_) => return Err(ReaderStartupError::Transport),
        }
    }
    authority.checkpoint(correlation)?;
    checkpoint(deadline)
}

/// Fixed capacity accounting policy under ADR-0252/0290. This is not an
/// installed-kernel allocation or RSS bound, source qualification or payment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReaderStartupPlatformRequirements {
    capacity_allowance_bytes: usize,
}
impl ReaderStartupPlatformRequirements {
    pub fn capacity_allowance_bytes(&self) -> usize {
        self.capacity_allowance_bytes
    }
    pub const fn socket_ends(&self) -> usize {
        6
    }
    pub const fn temporary_spawn_duplicates(&self) -> usize {
        3
    }
}
/// Read supported cohort/default preconditions without creating a socket or
/// process. Complete Core source selection and original prepayment are separate.
pub fn selected_reader_startup_platform_requirements() -> Result<ReaderStartupPlatformRequirements>
{
    #[cfg(target_os = "macos")]
    {
        lanes::selected_platform_requirements()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(ReaderStartupError::UnsupportedPlatform)
    }
}
