//! The Host's half of a confined Worker's native filesystem extensions.
//!
//! A Worker runs under a Seatbelt profile that denies every file create and
//! write. Writing beneath an output directory needs a sandbox extension: an
//! opaque read-write token the unconfined Host issues for that directory's
//! path and the Worker consumes for the one Job that writes there (ADR-0167).
//! A local table Open instead receives a separate read-only class for its
//! accepted root, checked against the delivered directory descriptor by core
//! before and after issuance (ADR-0189). Neither source paths nor token class
//! are chosen by an adapter request. This is the same
//! mechanism WebKit uses to grant its content process a file; the functions
//! are exported by `libsystem_sandbox`, which every process links.

use std::ffi::{CStr, CString, c_char};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use prisena_format_plugin_contract::grpc::valid_sandbox_extension;

/// The extension class that grants reading and writing a path's subtree.
const READ_WRITE: &CStr = c"com.apple.app-sandbox.read-write";
/// The separate class for reading an accepted table root's subtree.
const READ_ONLY: &CStr = c"com.apple.app-sandbox.read";

unsafe extern "C" {
    fn sandbox_extension_issue_file(
        extension_class: *const c_char,
        path: *const c_char,
        flags: u32,
    ) -> *mut c_char;
}

/// Issue a token that lets a confined Worker read and write beneath `path`.
pub fn issue_read_write_extension(path: &Path) -> io::Result<String> {
    issue_extension(READ_WRITE, path)
}

/// Issue only read authority for one native-accepted table root's subtree.
/// Callers must bind this path to the delivered directory descriptor before
/// and after issuance. This grants no mutation and performs no path selection.
pub fn issue_read_only_extension(path: &Path) -> io::Result<String> {
    issue_extension(READ_ONLY, path)
        .map_err(|_| io::Error::other("source sandbox extension unavailable"))
}

fn issue_extension(class: &CStr, path: &Path) -> io::Result<String> {
    let path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "path contains NUL"))?;
    let token = unsafe { sandbox_extension_issue_file(class.as_ptr(), path.as_ptr(), 0) };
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

    #[test]
    fn a_native_table_root_gets_a_bounded_read_only_token() {
        let directory = tempfile::tempdir().unwrap();
        let token = issue_read_only_extension(&directory.path().canonicalize().unwrap()).unwrap();
        assert!(valid_sandbox_extension(&token));
    }

    #[test]
    fn native_extension_tokens_preserve_space_unicode_and_literal_path_segments() {
        let parent = tempfile::tempdir().unwrap();
        for name in [
            "ascii",
            "with space",
            "列",
            "literal%2F#?",
            "space 列 %2F#?",
        ] {
            let directory = parent.path().join(name);
            std::fs::create_dir(&directory).unwrap();
            let canonical = directory.canonicalize().unwrap();
            // Both existing classes share the transport validator; neither
            // issuer's class or authority changes in this regression.
            for token in [
                issue_read_only_extension(&canonical).unwrap(),
                issue_read_write_extension(&canonical).unwrap(),
            ] {
                assert!(valid_sandbox_extension(&token));
                let Ok(c_token) = CString::new(token.as_bytes()) else {
                    panic!("native token contains NUL");
                };
                // Never expose actual bearer bytes in assertion diagnostics.
                assert!(
                    c_token.as_bytes() == token.as_bytes(),
                    "native token bytes changed"
                );
            }
        }
    }
}
