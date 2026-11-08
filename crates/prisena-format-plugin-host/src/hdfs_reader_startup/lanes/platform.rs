//! Fixed platform preconditions and capacity operations, never qualification.
//!
//! SDK27 supplies the syscall declarations, not a runtime SDK attestation.
//! The public XNU reference ac9718fb1af618d5ce8678d0dc6e8a58f252216f
//! (bsd/kern/uipc_usrreq.c:917-950 and bsd/sys/sysctl.h:449-459) uses a
//! 32-bit SYSCTL_INT for the two defaults. It has NOT been established as the
//! installed Darwin27 kernel source; matching strings/readback do not prove that.
//!
//! The fixed model assumes an administrator does not change global defaults
//! across precondition checks and pair creation. Separate sysctl calls cannot
//! remove that TOCTOU/ABA window. The owning lanes must reject detected drift,
//! close actual endpoints and never derive a larger price or repay after create.
//! These capacity values describe backpressure, not kernel-memory/RSS bounds or
//! a complete startup quote. No call here creates a socket, credit or permission.
#![cfg(target_os = "macos")]

use super::super::{ReaderStartupError, Result};
use std::{
    ffi::CStr,
    mem::size_of,
    os::{fd::AsRawFd, unix::net::UnixStream},
    ptr,
};

pub(super) const INITIAL_CAPACITY: i32 = 8192;
pub(super) const CONFIGURED_CAPACITY: i32 = 65536;
const VALUE_BYTES: libc::socklen_t = 4;
const COHORT_STRING_BYTES: usize = 32;

const DARWIN_RELEASE: &CStr = c"27.0.0";
const MACOS_VERSION: &CStr = c"27.0.1";
const MACHINE: &CStr = c"arm64";
const SEND_DEFAULT: &CStr = c"net.local.stream.sendspace";
const RECEIVE_DEFAULT: &CStr = c"net.local.stream.recvspace";

fn require_abi() -> Result<()> {
    validate_abi(size_of::<libc::c_int>(), size_of::<libc::socklen_t>())
}

fn validate_abi(value_bytes: usize, socklen_bytes: usize) -> Result<()> {
    if value_bytes != 4 || socklen_bytes != 4 {
        return Err(ReaderStartupError::UnsupportedPlatform);
    }
    Ok(())
}

/// These are fixed runtime preconditions only. Unknown versions/architectures
/// have no fallback, and success cannot manufacture a native qualification.
pub(super) fn require_cohort() -> Result<()> {
    if !cfg!(all(target_arch = "aarch64", target_pointer_width = "64")) {
        return Err(ReaderStartupError::UnsupportedPlatform);
    }
    require_abi()?;
    require_string(c"kern.osrelease", DARWIN_RELEASE)?;
    require_string(c"kern.osproductversion", MACOS_VERSION)?;
    require_string(c"hw.machine", MACHINE)
}

fn require_string(name: &CStr, expected: &CStr) -> Result<()> {
    let mut bytes = [0_u8; COHORT_STRING_BYTES];
    let mut length = bytes.len();
    // SDK27 sysctl.h:808-812: oldlenp is a size_t value-result parameter;
    // null newp and zero newlen make this a read only operation.
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            bytes.as_mut_ptr().cast(),
            &mut length,
            ptr::null_mut(),
            0,
        )
    };
    if result != 0 {
        return Err(ReaderStartupError::Transport);
    }
    // Include the terminating NUL in the exact comparison. A shorter reply,
    // missing/interior NUL, longer value or changed version is not truncated.
    if length > bytes.len() || &bytes[..length] != expected.to_bytes_with_nul() {
        return Err(ReaderStartupError::UnsupportedPlatform);
    }
    Ok(())
}

fn read_default(name: &CStr) -> Result<(libc::c_int, usize)> {
    require_abi()?;
    let mut value: libc::c_int = 0;
    let mut length = size_of::<libc::c_int>();
    let result = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            (&raw mut value).cast(),
            &mut length,
            ptr::null_mut(),
            0,
        )
    };
    if result != 0 {
        return Err(ReaderStartupError::Transport);
    }
    validate_default_reply(value, length)?;
    Ok((value, length))
}

/// sysctl uses a size_t length field; its returned VALUE still must be one
/// 4-byte c_int. This is distinct from the socket API's socklen_t field.
fn validate_default_reply(value: libc::c_int, length: libc::size_t) -> Result<()> {
    if length != 4 || value != INITIAL_CAPACITY {
        return Err(ReaderStartupError::UnsupportedPlatform);
    }
    Ok(())
}

fn checked_defaults() -> Result<[(libc::c_int, usize); 2]> {
    Ok([read_default(SEND_DEFAULT)?, read_default(RECEIVE_DEFAULT)?])
}

/// Exactly two native reads on success, stopping at the first failure; the
/// enclosing lanes own all repeated checkpoints. These equality checks do not
/// freeze the administrator's state.
pub(super) fn require_defaults() -> Result<()> {
    checked_defaults().map(|_| ())
}

fn require_option(option: libc::c_int) -> Result<()> {
    require_abi()?;
    if option != libc::SO_SNDBUF && option != libc::SO_RCVBUF {
        return Err(ReaderStartupError::UnsupportedPlatform);
    }
    Ok(())
}

/// Read one selected capacity. The owner applies the phase-specific equality
/// check; a positive value alone is neither an admitted bound nor payment.
pub(super) fn read_capacity(stream: &UnixStream, option: libc::c_int) -> Result<i32> {
    require_option(option)?;
    let mut value: libc::c_int = 0;
    let mut length: libc::socklen_t = VALUE_BYTES;
    // SDK27 socket.h:718; getsockopt.2:94-106 requires checking returned length.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            option,
            (&raw mut value).cast(),
            &mut length,
        )
    };
    if result != 0 {
        return Err(ReaderStartupError::Transport);
    }
    validate_capacity_reply(value, length)?;
    Ok(value)
}

fn validate_capacity_reply(value: libc::c_int, length: libc::socklen_t) -> Result<()> {
    if length != VALUE_BYTES || value <= 0 {
        return Err(ReaderStartupError::UnsupportedPlatform);
    }
    Ok(())
}

/// There is no caller-supplied amount or grow-on-mismatch route. Only the fixed
/// 64 KiB setting is attempted; the owner must read every endpoint back again.
pub(super) fn configure_capacity(stream: &UnixStream, option: libc::c_int) -> Result<()> {
    require_option(option)?;
    let value: libc::c_int = CONFIGURED_CAPACITY;
    // SDK27 socket.h:728; this supplies precisely one selected c_int value.
    let result = unsafe {
        libc::setsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            option,
            (&raw const value).cast(),
            VALUE_BYTES,
        )
    };
    if result != 0 {
        return Err(ReaderStartupError::Transport);
    }
    Ok(())
}

pub(super) fn selected_working_layouts() -> [std::alloc::Layout; 4] {
    [
        std::alloc::Layout::new::<[u8; COHORT_STRING_BYTES]>(),
        std::alloc::Layout::new::<usize>(),
        std::alloc::Layout::new::<libc::c_int>(),
        std::alloc::Layout::new::<libc::size_t>(),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_and_socket_length_abi_must_both_be_four_bytes() {
        assert_eq!(validate_abi(4, 4), Ok(()));
        for (value_bytes, socklen_bytes) in [(0, 4), (2, 4), (8, 4), (4, 0), (4, 2), (4, 8)] {
            assert_eq!(
                validate_abi(value_bytes, socklen_bytes),
                Err(ReaderStartupError::UnsupportedPlatform)
            );
        }
    }

    #[test]
    fn distinct_sysctl_and_socket_reply_lengths_fail_closed() {
        assert_eq!(validate_default_reply(INITIAL_CAPACITY, 4), Ok(()));
        for length in [0, 1, 3, 5, usize::MAX] {
            assert_eq!(
                validate_default_reply(INITIAL_CAPACITY, length),
                Err(ReaderStartupError::UnsupportedPlatform)
            );
        }
        for value in [
            -1,
            0,
            INITIAL_CAPACITY - 1,
            INITIAL_CAPACITY + 1,
            CONFIGURED_CAPACITY,
        ] {
            assert_eq!(
                validate_default_reply(value, 4),
                Err(ReaderStartupError::UnsupportedPlatform)
            );
        }
        for value in [INITIAL_CAPACITY, CONFIGURED_CAPACITY] {
            assert_eq!(validate_capacity_reply(value, VALUE_BYTES), Ok(()));
            for length in [0, 1, 3, 5, libc::socklen_t::MAX] {
                assert_eq!(
                    validate_capacity_reply(value, length),
                    Err(ReaderStartupError::UnsupportedPlatform)
                );
            }
        }
        for value in [-1, 0] {
            assert_eq!(
                validate_capacity_reply(value, VALUE_BYTES),
                Err(ReaderStartupError::UnsupportedPlatform)
            );
        }
        // Positive values alone are not admission. The enclosing lanes enforce
        // exact initial/configured equality after these ABI/value-shape checks.
        assert_eq!(validate_capacity_reply(1, VALUE_BYTES), Ok(()));
    }

    #[test]
    fn only_fixed_buffer_options_reach_the_syscall_helpers() {
        for option in [libc::SO_SNDBUF, libc::SO_RCVBUF] {
            assert_eq!(require_option(option), Ok(()));
        }
        for option in [0, -1, libc::SO_TYPE, libc::SO_ERROR, libc::c_int::MAX] {
            assert_eq!(
                require_option(option),
                Err(ReaderStartupError::UnsupportedPlatform)
            );
        }
    }

    #[test]
    #[ignore = "exact Darwin27 native ABI/cohort read-only probe; run only in its separately authorized native lease"]
    fn native_darwin27_capacity_abi_and_defaults_without_sockets() {
        require_cohort().unwrap();
        let [(send, send_length), (receive, receive_length)] = checked_defaults().unwrap();
        // The fixed strings were compared with complete native responses,
        // including their NUL; SDK27 is a source basis, not a probed value.
        eprintln!(
            "validated Darwin={} macOS={} machine={} c_int_bytes={} socklen_t_bytes={} sendspace={} sendspace_length={} recvspace={} recvspace_length={}; no socket created",
            DARWIN_RELEASE.to_str().unwrap(),
            MACOS_VERSION.to_str().unwrap(),
            MACHINE.to_str().unwrap(),
            size_of::<libc::c_int>(),
            size_of::<libc::socklen_t>(),
            send,
            send_length,
            receive,
            receive_length,
        );
    }
}
