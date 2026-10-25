//! The Worker process's confinement (ADR-0167).
//!
//! A native Worker enters a Seatbelt profile once it has validated its
//! inherited descriptors and before it reads any request. The profile
//! denies everything except what the process needs to run: the system's
//! base rules (libraries, time zones, the services every process uses),
//! signals to itself and `sysctl` reads. Local sources and outputs arrive as
//! descriptors (ADR-0165, ADR-0166). Standalone files use only their delivered
//! descriptors; table sources receive a read-only extension for descriptor-
//! relative member acquisition. Generate receives a separate read-write
//! extension for its output directory ([`SandboxExtension`]). A plugin
//! that reads remote sources also gets the network, as the system's
//! `system-network` rules grant it, and outbound connections.

use std::ffi::{CStr, CString, c_char, c_int};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use prisena_format_plugin_contract::grpc::valid_sandbox_extension;

unsafe extern "C" {
    fn sandbox_init(profile: *const c_char, flags: u64, errorbuf: *mut *mut c_char) -> c_int;
    fn sandbox_free_error(errorbuf: *mut c_char);
    fn sandbox_extension_consume(extension_token: *const c_char) -> i64;
    fn sandbox_extension_release(extension_handle: i64) -> c_int;
}

/// Whether this process entered its profile.
static CONFINED: AtomicBool = AtomicBool::new(false);
/// The confined process's scratch directory, once it entered its profile.
static SCRATCH: OnceLock<PathBuf> = OnceLock::new();

/// What a Worker process may reach beyond its descriptors.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Confinement {
    /// Outbound connections and name resolution, for remote sources.
    pub network: bool,
    /// A private directory, by its canonical path, the process may read and
    /// write: where a Query spills to disk.
    pub scratch: Option<PathBuf>,
}

impl Confinement {
    /// The Seatbelt profile of this confinement, or `None` when the scratch
    /// path cannot be written into one.
    pub fn profile(&self) -> Option<String> {
        let mut profile = String::from(
            "(version 1)\n\
             (deny default)\n\
             (import \"system.sb\")\n\
             (allow signal (target self))\n\
             (allow sysctl-read)\n\
             (allow file-read* (extension \"com.apple.app-sandbox.read\"))\n\
             (allow file-read* file-write* (extension \"com.apple.app-sandbox.read-write\"))\n",
        );
        if let Some(scratch) = &self.scratch {
            profile.push_str(&format!(
                "(allow file-read* file-write* (subpath {}))\n",
                profile_string(scratch)?
            ));
        }
        if self.network {
            // Name resolution goes to mDNSResponder over its socket and
            // reads the hosts file.
            profile.push_str(
                "(system-network)\n\
                 (allow network-outbound (remote ip))\n\
                 (allow network-outbound (literal \"/private/var/run/mDNSResponder\"))\n\
                 (allow file-read* (literal \"/private/etc/hosts\"))\n",
            );
        }
        Some(profile)
    }
}

/// `path` as a profile string literal: UTF-8 with no control character,
/// its quotes and backslashes escaped.
fn profile_string(path: &Path) -> Option<String> {
    let text = path
        .to_str()
        .filter(|text| !text.chars().any(char::is_control))?;
    Some(format!(
        "\"{}\"",
        text.replace('\\', "\\\\").replace('"', "\\\"")
    ))
}

/// Enter `confinement` for the rest of this process's life. Irreversible:
/// call it once, from a process that serves nothing else.
pub fn confine_process(confinement: Confinement) -> Result<(), String> {
    let profile = confinement
        .profile()
        .and_then(|profile| CString::new(profile).ok())
        .ok_or_else(|| "the scratch path cannot be written into a profile".to_owned())?;
    let mut error: *mut c_char = std::ptr::null_mut();
    if unsafe { sandbox_init(profile.as_ptr(), 0, &mut error) } == 0 {
        CONFINED.store(true, Ordering::Release);
        if let Some(scratch) = confinement.scratch {
            let _ = SCRATCH.set(scratch);
        }
        return Ok(());
    }
    let message = if error.is_null() {
        "the profile was not applied".to_owned()
    } else {
        let message = unsafe { CStr::from_ptr(error) }
            .to_string_lossy()
            .into_owned();
        unsafe { sandbox_free_error(error) };
        message
    };
    Err(message)
}

pub(crate) fn is_confined() -> bool {
    CONFINED.load(Ordering::Acquire)
}

/// The directory a confined process may spill to, if it was given one; an
/// unconfined process uses the system's temporary directory.
pub fn scratch_directory() -> Option<&'static Path> {
    SCRATCH.get().map(PathBuf::as_path)
}

/// A consumed sandbox extension. Its issued class grants either table reads
/// or output reads/writes beneath the exact Host root. Released on drop.
#[derive(Debug)]
pub(crate) struct SandboxExtension {
    handle: i64,
}

impl SandboxExtension {
    pub(crate) fn consume(token: &str) -> Option<Self> {
        if !valid_sandbox_extension(token) {
            return None;
        }
        let token = CString::new(token).ok()?;
        let handle = unsafe { sandbox_extension_consume(token.as_ptr()) };
        (handle >= 0).then_some(Self { handle })
    }
}

impl Drop for SandboxExtension {
    fn drop(&mut self) {
        unsafe { sandbox_extension_release(self.handle) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_grants_the_network_only_to_remote_plugins() {
        let local = Confinement {
            network: false,
            scratch: None,
        }
        .profile()
        .unwrap();
        assert!(local.contains("(deny default)"));
        assert!(local.contains("(extension \"com.apple.app-sandbox.read-write\")"));
        assert!(!local.contains("network"));
        assert!(!local.contains("subpath"));
        let remote = Confinement {
            network: true,
            scratch: None,
        }
        .profile()
        .unwrap();
        assert!(remote.contains("(system-network)"));
        assert!(remote.contains("(allow network-outbound (remote ip))"));
    }

    #[test]
    fn a_scratch_path_is_quoted_into_the_profile_or_refused() {
        let scratch = |path: &str| Confinement {
            network: false,
            scratch: Some(PathBuf::from(path)),
        };
        let profile = scratch("/private/var/folders/a\"b\\c/T/prisena")
            .profile()
            .unwrap();
        assert!(profile.contains(
            "(allow file-read* file-write* (subpath \"/private/var/folders/a\\\"b\\\\c/T/prisena\"))"
        ));
        assert!(scratch("/private/tmp/line\nbreak").profile().is_none());
    }

    #[test]
    fn invalid_token_shapes_are_rejected_before_system_consumption() {
        for token in ["", "embedded\0nul", &"x".repeat(2_049)] {
            assert!(!prisena_format_plugin_contract::grpc::valid_sandbox_extension(token));
            assert!(SandboxExtension::consume(token).is_none());
        }
    }

    #[test]
    fn valid_shape_forged_tokens_still_require_system_authentication() {
        for token in ["has space", "line\nbreak", "forged-列"] {
            assert!(prisena_format_plugin_contract::grpc::valid_sandbox_extension(token));
            assert!(SandboxExtension::consume(token).is_none());
        }
    }
}
