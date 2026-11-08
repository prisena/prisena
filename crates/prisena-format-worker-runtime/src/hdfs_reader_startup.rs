//! Actual same-binary Reader startup and private HD-12 producer continuation.
//!
//! This role has no adapter, Session, Query runtime, executor or worker thread.
//! It accepts one non-secret bounded bootstrap, enters its profile with exact numeric TCP rules,
//! emits a correlated Hello, then accepts either StartupStop or the exact private
//! Host Start command. Start continues to the paid Reader producer; HD-13's real
//! Host caller and native qualification remain separate.

#[cfg(target_os = "macos")]
use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::net::UnixStream,
    },
};

#[cfg(target_os = "macos")]
use prisena_format_plugin_contract::hdfs_reader::{
    Bootstrap, MAX_BOOTSTRAP_FRAME_BYTES, MAX_PROFILE_BYTES, READER_BOOTSTRAP_FD,
    READER_PRIVATE_FD, READER_RANGE_FD,
};
#[cfg(target_os = "macos")]
use prisena_format_plugin_contract::hdfs_reader_startup_shape::ReaderPreGrantFrames;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HdfsReaderStartupError {
    Environment,
    Descriptor,
    Deadline,
    Transport,
    Protocol,
    Confinement,
    UnsupportedPlatform,
}

impl HdfsReaderStartupError {
    /// Fixed path-free diagnostic for the Reader-only native stderr syscall.
    pub fn startup_diagnostic_bytes(&self) -> &'static [u8] {
        match self {
            Self::Environment => b"hdfsReaderStartup:environment\n",
            Self::Descriptor => b"hdfsReaderStartup:descriptor\n",
            Self::Deadline => b"hdfsReaderStartup:deadline\n",
            Self::Transport => b"hdfsReaderStartup:transport\n",
            Self::Protocol => b"hdfsReaderStartup:protocol\n",
            Self::Confinement => b"hdfsReaderStartup:confinement\n",
            Self::UnsupportedPlatform => b"hdfsReaderStartup:unsupportedPlatform\n",
        }
    }
}

impl std::fmt::Display for HdfsReaderStartupError {
    fn fmt(&self, output: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        output.write_str(match self {
            Self::Environment => "hdfsReaderStartup:environment",
            Self::Descriptor => "hdfsReaderStartup:descriptor",
            Self::Deadline => "hdfsReaderStartup:deadline",
            Self::Transport => "hdfsReaderStartup:transport",
            Self::Protocol => "hdfsReaderStartup:protocol",
            Self::Confinement => "hdfsReaderStartup:confinement",
            Self::UnsupportedPlatform => "hdfsReaderStartup:unsupportedPlatform",
        })
    }
}

impl std::error::Error for HdfsReaderStartupError {}
type Result<T> = std::result::Result<T, HdfsReaderStartupError>;

/// The real same-binary entry checks its one fixed role before args_os/Vec
/// collection. It borrows only the native argv pointers and reads at most the
/// fixed role length plus NUL. This selects no source or credential authority.
#[cfg(target_os = "macos")]
pub fn is_hdfs_reader_entry() -> bool {
    // SAFETY: selected Darwin CRT pointers describe the live process argv.
    // argc is checked before indexing; each argument is a NUL-terminated native
    // string and the comparison stops on its first mismatch/NUL.
    unsafe {
        let argc = libc::_NSGetArgc();
        let argv = libc::_NSGetArgv();
        if argc.is_null() || argv.is_null() || *argc != 2 || (*argv).is_null() {
            return false;
        }
        fixed_reader_role(*(*argv).add(1))
    }
}
#[cfg(not(target_os = "macos"))]
pub fn is_hdfs_reader_entry() -> bool {
    false
}

#[cfg(target_os = "macos")]
unsafe fn fixed_reader_role(argument: *const libc::c_char) -> bool {
    if argument.is_null() {
        return false;
    }
    for (index, expected) in b"--hdfs-reader\0".iter().enumerate() {
        // SAFETY: caller supplies one valid CRT C string. A shorter string's
        // NUL mismatches the role and returns before reading any later byte.
        if unsafe { *argument.add(index) as u8 } != *expected {
            return false;
        }
    }
    true
}

/// Affine evidence that the SAME prepaid temporary check-FD slot is empty.
/// No public constructor, Clone, descriptor or new capacity is provided. The
/// original Process pregrant keeps one File/FD capacity ticket paid until reap;
/// the startup File object itself has already physically retired.
#[cfg(all(target_os = "macos", feature = "hdfs-reader-test-barriers"))]
pub(super) struct ReleasedStartupCheckFd {
    _released: (),
}
#[cfg(all(target_os = "macos", feature = "hdfs-reader-test-barriers"))]
type CheckedEnvelope = ReleasedStartupCheckFd;
#[cfg(all(target_os = "macos", not(feature = "hdfs-reader-test-barriers")))]
type CheckedEnvelope = ();

/// Called before any plugin is selected or assembled. This entry point has no
/// source credential input and does not alter ordinary Format Worker startup.
#[cfg(target_os = "macos")]
pub fn run_hdfs_reader_startup_process() -> Result<()> {
    let initial_deadline = monotonic_ns()?
        .checked_add(5_000_000_000)
        .ok_or(HdfsReaderStartupError::Deadline)?;
    #[cfg(feature = "hdfs-reader-test-barriers")]
    let mut released_check_fd = validate_envelope()?;
    #[cfg(not(feature = "hdfs-reader-test-barriers"))]
    validate_envelope()?;
    let allowed = [READER_BOOTSTRAP_FD, READER_PRIVATE_FD, READER_RANGE_FD];
    for descriptor in allowed {
        validate_socket(descriptor)?;
    }
    reject_other_fds(&allowed, initial_deadline)?;
    // SAFETY: each fixed unique descriptor was validated as a connected Unix
    // stream. No other Rust owner has been constructed for these inherited FDs.
    let mut control = unsafe { UnixStream::from_raw_fd(READER_BOOTSTRAP_FD) };
    let private = unsafe { UnixStream::from_raw_fd(READER_PRIVATE_FD) };
    let range = unsafe { UnixStream::from_raw_fd(READER_RANGE_FD) };
    control
        .set_nonblocking(true)
        .map_err(|_| HdfsReaderStartupError::Descriptor)?;
    let mut frames = ReaderPreGrantFrames::new();
    let bootstrap_bytes = &mut frames.bootstrap;
    read_exact_until(&mut control, &mut bootstrap_bytes[..4], initial_deadline)?;
    let body_length = u32::from_be_bytes(
        bootstrap_bytes[..4]
            .try_into()
            .map_err(|_| HdfsReaderStartupError::Protocol)?,
    ) as usize;
    let frame_length = body_length
        .checked_add(4)
        .filter(|length| *length <= MAX_BOOTSTRAP_FRAME_BYTES)
        .ok_or(HdfsReaderStartupError::Protocol)?;
    read_exact_until(
        &mut control,
        &mut bootstrap_bytes[4..frame_length],
        initial_deadline,
    )?;
    let bootstrap = Bootstrap::decode(&bootstrap_bytes[..frame_length], monotonic_ns()?)
        .map_err(|_| HdfsReaderStartupError::Protocol)?;
    let original_deadline = bootstrap
        .operation_deadline_ns()
        .min(bootstrap.generation_deadline_ns());
    checkpoint(original_deadline)?;
    // Fixed initialized storage includes the C NUL. Profile text is generated
    // exclusively by the strict contract renderer, never supplied by a caller.
    let profile_bytes = &mut frames.seatbelt;
    let profile_length = bootstrap
        .write_seatbelt_profile(&mut profile_bytes[..MAX_PROFILE_BYTES])
        .map_err(|_| HdfsReaderStartupError::Confinement)?
        .len();
    profile_bytes[profile_length] = 0;
    enter_profile(&profile_bytes[..=profile_length])?;
    checkpoint(original_deadline)?;
    let control_bytes = &mut frames.exchange;
    let hello = bootstrap
        .encode_confined_hello(control_bytes)
        .map_err(|_| HdfsReaderStartupError::Protocol)?;
    write_all_until(&mut control, hello, original_deadline.min(initial_deadline))?;
    read_exact_until(&mut control, control_bytes, original_deadline)?;
    #[cfg(feature = "hdfs-reader-test-barriers")]
    if &control_bytes[4..12] == b"PRHDBR01" {
        use prisena_format_plugin_contract::{
            hdfs_reader_startup_shape::ReaderPendingBarrier, reader_test_barrier as barrier,
        };
        let received_at_ns = monotonic_ns()?;
        let arm =
            barrier::Frame::decode(control_bytes).map_err(|_| HdfsReaderStartupError::Protocol)?;
        if arm.kind != barrier::Kind::Arm || arm.bootstrap_digest != bootstrap.digest() {
            return Err(HdfsReaderStartupError::Protocol);
        }
        // Pending only: activate only after SAME Start nonce and actual Grant.
        frames.test_barrier = Some(ReaderPendingBarrier {
            arm,
            received_at_ns,
        });
        read_exact_until(&mut control, control_bytes, original_deadline)?;
    }

    if let Ok(supply_nonce) = bootstrap.verify_start(control_bytes) {
        return super::hdfs_reader_serve::run(
            &bootstrap,
            &control,
            private,
            range,
            supply_nonce,
            &mut frames,
            #[cfg(feature = "hdfs-reader-test-barriers")]
            &mut released_check_fd,
        );
    }
    let shutdown_nonce = bootstrap
        .verify_startup_stop(control_bytes)
        .map_err(|_| HdfsReaderStartupError::Protocol)?;
    let stopped = bootstrap
        .encode_startup_stopped(&shutdown_nonce, control_bytes)
        .map_err(|_| HdfsReaderStartupError::Protocol)?;
    write_all_until(&mut control, stopped, original_deadline)?;
    control
        .shutdown(std::net::Shutdown::Both)
        .map_err(|_| HdfsReaderStartupError::Transport)?;
    // All three owned socket ends close on return; actual process exit/reap is
    // observed by the Host, never inferred from this Stopped message.
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn run_hdfs_reader_startup_process() -> Result<()> {
    Err(HdfsReaderStartupError::UnsupportedPlatform)
}

#[cfg(target_os = "macos")]
fn validate_envelope() -> Result<CheckedEnvelope> {
    if !environment_is_empty()
        || !cwd_is_root()
        || unsafe { libc::getpgrp() } != unsafe { libc::getpid() }
    {
        return Err(HdfsReaderStartupError::Environment);
    }
    let null = File::open("/dev/null").map_err(|_| HdfsReaderStartupError::Descriptor)?;
    #[cfg(feature = "hdfs-reader-test-barriers")]
    let check_descriptor = null.as_raw_fd();
    let expected = descriptor_stat(null.as_raw_fd())?;
    for descriptor in 0..3 {
        let actual = descriptor_stat(descriptor)?;
        if actual.st_mode & libc::S_IFMT != libc::S_IFCHR || actual.st_rdev != expected.st_rdev {
            return Err(HdfsReaderStartupError::Descriptor);
        }
        let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
        let expected_mode = if descriptor == 0 {
            libc::O_RDONLY
        } else {
            libc::O_WRONLY
        };
        if flags < 0 || flags & libc::O_ACCMODE != expected_mode {
            return Err(HdfsReaderStartupError::Descriptor);
        }
    }
    #[cfg(feature = "hdfs-reader-test-barriers")]
    {
        // Real std File destruction closes the sole check descriptor. This is
        // still the single-threaded startup envelope: no other constructor can
        // recycle that numeric FD before its independent EBADF readback.
        drop(null);
        // SAFETY: F_GETFD observes the just-retired scalar descriptor; it creates
        // no FD, ownership or permission and reads no caller-controlled memory.
        if unsafe { libc::fcntl(check_descriptor, libc::F_GETFD) } >= 0
            || io::Error::last_os_error().raw_os_error() != Some(libc::EBADF)
        {
            return Err(HdfsReaderStartupError::Descriptor);
        }
        Ok(ReleasedStartupCheckFd { _released: () })
    }
    #[cfg(not(feature = "hdfs-reader-test-barriers"))]
    {
        Ok(())
    }
}

#[cfg(target_os = "macos")]
fn environment_is_empty() -> bool {
    // The entry removes the same one known CF display hint before any thread.
    // Borrow the remaining CRT vector; do not copy an unbounded environment
    // into Rust ownership merely to discover that it is forbidden.
    unsafe {
        let slot = libc::_NSGetEnviron();
        !slot.is_null() && ((*slot).is_null() || (**slot).is_null())
    }
}
#[cfg(target_os = "macos")]
fn cwd_is_root() -> bool {
    // Exactly the admitted spelling plus NUL. Longer directories fail ERANGE;
    // neither a dynamic current_dir PathBuf nor a growth fallback is permitted.
    let mut bytes = [0u8; 2];
    !unsafe { libc::getcwd(bytes.as_mut_ptr().cast(), bytes.len()) }.is_null() && bytes == *b"/\0"
}

#[cfg(target_os = "macos")]
fn descriptor_stat(descriptor: i32) -> Result<libc::stat> {
    let mut value = std::mem::MaybeUninit::uninit();
    if unsafe { libc::fstat(descriptor, value.as_mut_ptr()) } != 0 {
        return Err(HdfsReaderStartupError::Descriptor);
    }
    Ok(unsafe { value.assume_init() })
}

#[cfg(target_os = "macos")]
fn validate_socket(descriptor: i32) -> Result<()> {
    let mut kind: libc::c_int = 0;
    let mut length = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
    if unsafe {
        libc::getsockopt(
            descriptor,
            libc::SOL_SOCKET,
            libc::SO_TYPE,
            (&mut kind as *mut libc::c_int).cast(),
            &mut length,
        )
    } != 0
        || length as usize != std::mem::size_of::<libc::c_int>()
        || kind != libc::SOCK_STREAM
    {
        return Err(HdfsReaderStartupError::Descriptor);
    }
    for peer in [false, true] {
        let mut address = std::mem::MaybeUninit::<libc::sockaddr_storage>::zeroed();
        let mut length = std::mem::size_of::<libc::sockaddr_storage>() as libc::socklen_t;
        let result = if peer {
            unsafe { libc::getpeername(descriptor, address.as_mut_ptr().cast(), &mut length) }
        } else {
            unsafe { libc::getsockname(descriptor, address.as_mut_ptr().cast(), &mut length) }
        };
        if result != 0
            || length < std::mem::size_of::<libc::sa_family_t>() as libc::socklen_t
            || unsafe { address.assume_init() }.ss_family != libc::AF_UNIX as libc::sa_family_t
        {
            return Err(HdfsReaderStartupError::Descriptor);
        }
    }
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFD) };
    if flags < 0 || unsafe { libc::fcntl(descriptor, libc::F_SETFD, flags | libc::FD_CLOEXEC) } < 0
    {
        return Err(HdfsReaderStartupError::Descriptor);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn reject_other_fds(allowed: &[i32; 3], deadline: u64) -> Result<()> {
    let limit = unsafe { libc::getdtablesize() };
    if !(207..=1_048_576).contains(&limit) {
        return Err(HdfsReaderStartupError::Descriptor);
    }
    for descriptor in 3..limit {
        if descriptor % 64 == 0 {
            checkpoint(deadline)?;
        }
        if allowed.contains(&descriptor) {
            continue;
        }
        if unsafe { libc::fcntl(descriptor, libc::F_GETFD) } >= 0
            || io::Error::last_os_error().raw_os_error() != Some(libc::EBADF)
        {
            return Err(HdfsReaderStartupError::Descriptor);
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn enter_profile(profile: &[u8]) -> Result<()> {
    unsafe extern "C" {
        fn sandbox_init(
            profile: *const libc::c_char,
            flags: u64,
            error: *mut *mut libc::c_char,
        ) -> libc::c_int;
        fn sandbox_free_error(error: *mut libc::c_char);
    }
    let mut error = std::ptr::null_mut();
    let result = unsafe { sandbox_init(profile.as_ptr().cast(), 0, &mut error) };
    // The platform's free-form message is never copied, logged or made authority.
    if !error.is_null() {
        unsafe { sandbox_free_error(error) };
    }
    if result == 0 {
        Ok(())
    } else {
        Err(HdfsReaderStartupError::Confinement)
    }
}

#[cfg(target_os = "macos")]
fn monotonic_ns() -> Result<u64> {
    let mut value = std::mem::MaybeUninit::<libc::timespec>::uninit();
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, value.as_mut_ptr()) } != 0 {
        return Err(HdfsReaderStartupError::Deadline);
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
        .ok_or(HdfsReaderStartupError::Deadline)
}

#[cfg(target_os = "macos")]
fn checkpoint(deadline: u64) -> Result<()> {
    if monotonic_ns()? < deadline {
        Ok(())
    } else {
        Err(HdfsReaderStartupError::Deadline)
    }
}

#[cfg(target_os = "macos")]
fn wait(stream: &UnixStream, events: i16, deadline: u64) -> Result<()> {
    loop {
        let remaining = deadline
            .checked_sub(monotonic_ns()?)
            .filter(|remaining| *remaining != 0)
            .ok_or(HdfsReaderStartupError::Deadline)?;
        let milliseconds = remaining.div_ceil(1_000_000).min(250) as i32;
        let mut item = libc::pollfd {
            fd: stream.as_raw_fd(),
            events,
            revents: 0,
        };
        let result = unsafe { libc::poll(&mut item, 1, milliseconds) };
        if result > 0 {
            if item.revents & events != 0 {
                return Ok(());
            }
            return Err(HdfsReaderStartupError::Transport);
        }
        if result < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
            return Err(HdfsReaderStartupError::Transport);
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) fn read_exact_until(
    stream: &mut UnixStream,
    mut bytes: &mut [u8],
    deadline: u64,
) -> Result<()> {
    while !bytes.is_empty() {
        checkpoint(deadline)?;
        match stream.read(bytes) {
            Ok(0) => return Err(HdfsReaderStartupError::Transport),
            Ok(length) => {
                bytes = &mut bytes[length..];
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                wait(stream, libc::POLLIN, deadline)?
            }
            Err(_) => return Err(HdfsReaderStartupError::Transport),
        }
    }
    checkpoint(deadline)
}

#[cfg(target_os = "macos")]
fn write_all_until(stream: &mut UnixStream, mut bytes: &[u8], deadline: u64) -> Result<()> {
    while !bytes.is_empty() {
        checkpoint(deadline)?;
        match stream.write(bytes) {
            Ok(0) => return Err(HdfsReaderStartupError::Transport),
            Ok(length) => {
                bytes = &bytes[length..];
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                wait(stream, libc::POLLOUT, deadline)?
            }
            Err(_) => return Err(HdfsReaderStartupError::Transport),
        }
    }
    checkpoint(deadline)
}

#[cfg(all(test, target_os = "macos"))]
mod entry_tests {
    use super::*;
    #[test]
    fn reader_role_is_exact_and_bounded_before_any_argument_collection() {
        for (value, expected) in [
            (c"--hdfs-reader", true),
            (c"--hdfs-reader-extra", false),
            (c"--hdfs", false),
            (c"", false),
            (c"--plugin", false),
        ] {
            assert_eq!(unsafe { fixed_reader_role(value.as_ptr()) }, expected);
        }
        assert!(!unsafe { fixed_reader_role(std::ptr::null()) });
    }
}
