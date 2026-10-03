//! A confined Worker reaches its descriptors and nothing else (ADR-0167).
//!
//! Confinement is irreversible and process-wide, so this file is its own
//! test binary with one test: it confines the test process itself, as a
//! Worker does at startup, and checks what the profile refuses and allows.

use std::ffi::{CStr, CString, c_char};
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use prisena_format_worker_runtime::{Confinement, confine_process, scratch_directory};

unsafe extern "C" {
    fn sandbox_extension_issue_file(
        class: *const c_char,
        path: *const c_char,
        flags: u32,
    ) -> *mut c_char;
    fn sandbox_extension_consume(token: *const c_char) -> i64;
    fn sandbox_extension_release(handle: i64) -> i32;
}

/// What the unconfined Host does for a Generate Job's output directory.
fn issue(path: &Path) -> CString {
    let path = CString::new(path.as_os_str().as_bytes()).unwrap();
    let token = unsafe {
        sandbox_extension_issue_file(
            c"com.apple.app-sandbox.read-write".as_ptr(),
            path.as_ptr(),
            0,
        )
    };
    assert!(!token.is_null(), "an unconfined process issues extensions");
    let owned = unsafe { CStr::from_ptr(token) }.to_owned();
    unsafe { libc::free(token.cast()) };
    owned
}

#[test]
fn a_confined_process_reaches_its_descriptors_and_granted_directories_only() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path().canonicalize().unwrap();
    std::fs::write(root.join("source.csv"), b"id\n1\n").unwrap();
    let granted = root.join("granted");
    std::fs::create_dir(&granted).unwrap();
    // Delivered before confinement, as the Host delivers a source.
    let mut delivered = File::open(root.join("source.csv")).unwrap();
    let token = issue(&granted);
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let scratch = root.join("scratch");
    std::fs::create_dir(&scratch).unwrap();

    confine_process(Confinement {
        network: false,
        scratch: Some(scratch.clone()),
    })
    .unwrap();
    assert_eq!(scratch_directory(), Some(scratch.as_path()));

    // Its scratch directory is its own to write, and nothing beside it.
    std::fs::write(scratch.join("spill"), b"spill").unwrap();
    assert_eq!(std::fs::read(scratch.join("spill")).unwrap(), b"spill");
    std::fs::remove_file(scratch.join("spill")).unwrap();

    // A descriptor it holds still reads; no path opens, for reading or
    // writing, wherever it points.
    let mut contents = String::new();
    delivered.read_to_string(&mut contents).unwrap();
    assert_eq!(contents, "id\n1\n");
    assert!(File::open(root.join("source.csv")).is_err());
    assert!(std::fs::read_dir(&root).is_err());
    assert!(File::create(root.join("planted")).is_err());
    assert!(File::create(granted.join("early")).is_err());
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    if let Some(home) = home {
        assert!(std::fs::read_dir(home).is_err());
    }
    // No network without remote sources, not even loopback.
    assert!(std::net::TcpStream::connect(listener.local_addr().unwrap()).is_err());

    // The Host's extension opens exactly the granted directory, and only
    // while it is held.
    let handle = unsafe { sandbox_extension_consume(token.as_ptr()) };
    assert!(handle >= 0, "the confined process consumes the extension");
    File::create(granted.join("output.parquet"))
        .unwrap()
        .write_all(b"data")
        .unwrap();
    assert!(File::create(root.join("beside.parquet")).is_err());
    unsafe { sandbox_extension_release(handle) };
    assert!(File::create(granted.join("after")).is_err());
}
