//! The Host's half of a confined Worker's write access (ADR-0167).
//!
//! A Worker runs under a Seatbelt profile that denies every file create and
//! write. Writing beneath an output directory needs a sandbox extension: an
//! opaque token the unconfined Host issues for that directory's path and the
//! Worker consumes for the one Job that writes there. This is the same
//! mechanism WebKit uses to grant its content process a file; the functions
//! are exported by `libsystem_sandbox`, which every process links.

use std::ffi::{CStr, CString, c_char};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use prisena_format_plugin_contract::grpc::valid_sandbox_extension;

/// The extension class that grants reading and writing a path's subtree.
const READ_WRITE: &CStr = c"com.apple.app-sandbox.read-write";

unsafe extern "C" {
    fn sandbox_extension_issue_file(
        extension_class: *const c_char,
        path: *const c_char,
        flags: u32,
    ) -> *mut c_char;
}

/// Issue a token that lets a confined Worker read and write beneath `path`.
pub fn issue_read_write_extension(path: &Path) -> io::Result<String> {
    let path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
    let token = unsafe { sandbox_extension_issue_file(READ_WRITE.as_ptr(), path.as_ptr(), 0) };
    if token.is_null() {
        return Err(io::Error::last_os_error());
    }
    let issued = unsafe { CStr::from_ptr(token) }.to_str().map(str::to_owned);
    unsafe { libc::free(token.cast()) };
    issued
        .ok()
        .filter(|token| valid_sandbox_extension(token))
        .ok_or_else(|| io::Error::other("the issued sandbox extension is not a bounded token"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unconfined_host_issues_a_bounded_token_for_a_directory() {
        let directory = tempfile::tempdir().unwrap();
        let token = issue_read_write_extension(&directory.path().canonicalize().unwrap()).unwrap();
        assert!(valid_sandbox_extension(&token));
    }
}
