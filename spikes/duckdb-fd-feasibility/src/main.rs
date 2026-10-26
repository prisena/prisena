//! Excluded feasibility only. No application declaration or authority changes.
#[allow(dead_code)]
#[path = "../../../crates/prisena-format-worker-runtime/src/sandbox.rs"]
mod production_sandbox;
#[allow(dead_code)]
#[path = "../../../spikes/duckdb-readonly/src/lib.rs"]
mod reader;

use arrow_array::Int64Array;
use libduckdb_sys::v1 as ffi;
use serde_json::{Value, json};
use std::ffi::{CStr, CString, c_char};
use std::fs::File;
use std::io::Write;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::ptr;

struct Native {
    con: ffi::duckdb_connection,
    db: ffi::duckdb_database,
}

impl Drop for Native {
    fn drop(&mut self) {
        unsafe {
            ffi::duckdb_disconnect(&mut self.con);
            ffi::duckdb_close(&mut self.db);
        }
    }
}

fn text(pointer: *const c_char) -> String {
    if pointer.is_null() {
        return "no native detail".to_owned();
    }
    // Only disposable trusted fixture SQL and bounded engine errors are used.
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .chars()
        .take(16_384)
        .collect()
}

fn native_statement(path: &str, readonly: bool, sql: &str) -> Value {
    native_statement_inner(path, readonly, sql, false)
}

fn native_statement_inner(path: &str, readonly: bool, sql: &str, crash_after: bool) -> Value {
    let mut config = ptr::null_mut();
    if unsafe { ffi::duckdb_create_config(&mut config) } != ffi::DuckDBSuccess {
        return json!({"ok":false,"stage":"config-create"});
    }
    for (key, value) in [
        (
            "access_mode",
            if readonly { "READ_ONLY" } else { "READ_WRITE" },
        ),
        ("temp_directory", ""),
        ("enable_external_access", "false"),
        ("autoinstall_known_extensions", "false"),
        ("autoload_known_extensions", "false"),
        ("allow_persistent_secrets", "false"),
        ("threads", "1"),
    ] {
        let key = CString::new(key).unwrap();
        let value = CString::new(value).unwrap();
        if unsafe { ffi::duckdb_set_config(config, key.as_ptr(), value.as_ptr()) }
            != ffi::DuckDBSuccess
        {
            unsafe { ffi::duckdb_destroy_config(&mut config) };
            return json!({"ok":false,"stage":"config-set"});
        }
    }
    let mut native = Native {
        con: ptr::null_mut(),
        db: ptr::null_mut(),
    };
    let mut error = ptr::null_mut();
    let path = CString::new(path).unwrap();
    let status = unsafe { ffi::duckdb_open_ext(path.as_ptr(), &mut native.db, config, &mut error) };
    unsafe { ffi::duckdb_destroy_config(&mut config) };
    let detail = text(error);
    unsafe { ffi::duckdb_free(error.cast()) };
    if status != ffi::DuckDBSuccess {
        return json!({"ok":false,"stage":"open","detail":detail});
    }
    if unsafe { ffi::duckdb_connect(native.db, &mut native.con) } != ffi::DuckDBSuccess {
        return json!({"ok":false,"stage":"connect"});
    }
    let mut result = unsafe { std::mem::zeroed() };
    let sql = CString::new(sql).unwrap();
    let status = unsafe { ffi::duckdb_query(native.con, sql.as_ptr(), &mut result) };
    let detail = if status == ffi::DuckDBSuccess {
        String::new()
    } else {
        text(unsafe { ffi::duckdb_result_error(&mut result) })
    };
    unsafe { ffi::duckdb_destroy_result(&mut result) };
    if crash_after && status == ffi::DuckDBSuccess {
        std::process::exit(17);
    }
    json!({"ok":status == ffi::DuckDBSuccess,"stage":"statement","detail":detail})
}

fn stamp(file: &File) -> Value {
    let metadata = file.metadata().unwrap();
    json!({"device":metadata.dev(),"inode":metadata.ino(),"bytes":metadata.len(),"modified":metadata.mtime(),"modified_ns":metadata.mtime_nsec()})
}

fn read_rows(db: &mut reader::ReadOnlyDatabase) -> Value {
    let attempt = (|| -> Result<(usize, i64), String> {
        let mut scan = db
            .scan("main", "items", reader::Limits::default())
            .map_err(|error| error.to_string())?;
        let (mut rows, mut sum) = (0, 0_i64);
        while let Some(batch) = scan.next_batch().map_err(|error| error.to_string())? {
            rows += batch.num_rows();
            let ids = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .ok_or("not Arrow59 Int64")?;
            sum += ids.values().iter().sum::<i64>();
        }
        Ok((rows, sum))
    })();
    match attempt {
        Ok((rows, sum)) => json!({"ok":true,"rows":rows,"sum":sum}),
        Err(error) => json!({"ok":false,"detail":error}),
    }
}

fn confined_child(args: &[String]) {
    let mode = &args[0];
    let fd: i32 = args[1].parse().unwrap();
    let replacement: i32 = args[2].parse().unwrap();
    let source_path = &args[3];
    let scratch = Path::new(&args[4]).to_owned();
    let mut held = Some(unsafe { File::from_raw_fd(fd) });
    let replacement = unsafe { File::from_raw_fd(replacement) };
    let before = stamp(held.as_ref().unwrap());
    let source_flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    assert_eq!(source_flags & libc::O_ACCMODE, libc::O_RDONLY);
    let confinement = production_sandbox::Confinement {
        network: false,
        scratch: Some(scratch),
    };
    let original_profile = confinement.profile().unwrap();
    let (profile, applied) = if mode == "scm-default" {
        (original_profile, production_sandbox::is_confined())
    } else if mode == "narrow-fd" || mode == "narrow-reuse" {
        let profile = format!("{original_profile}(allow file-read* (subpath \"/dev/fd\"))\n");
        unsafe extern "C" {
            fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> i32;
        }
        let native_profile = CString::new(profile.as_bytes()).unwrap();
        let mut error = ptr::null_mut();
        let applied = unsafe { sandbox_init(native_profile.as_ptr(), 0, &mut error) } == 0;
        (profile, applied)
    } else {
        let applied = production_sandbox::confine_process(confinement).is_ok();
        (original_profile, applied)
    };
    if !applied {
        println!("{}", json!({"mode":mode,"confined":false}));
        return;
    }
    let fd_path = format!("/dev/fd/{fd}");
    let original_read = std::fs::read(source_path).map(|bytes| json!({"ok":true,"bytes":bytes.len()}))
        .unwrap_or_else(|error| json!({"ok":false,"os_error":error.raw_os_error(),"kind":format!("{:?}",error.kind())}));
    let mut report = json!({"mode":mode,"confined":true,"profile":profile,"before":before,
        "source_flags":source_flags,"original_path_read":original_read});
    let buffer = [0x55_u8];
    let written = unsafe { libc::pwrite(fd, buffer.as_ptr().cast(), 1, 0) };
    report["write_original_fd"] =
        json!({"written":written,"os_error":std::io::Error::last_os_error().raw_os_error()});
    let fd_path_c = CString::new(fd_path.as_bytes()).unwrap();
    let promoted = unsafe { libc::open(fd_path_c.as_ptr(), libc::O_RDWR | libc::O_CLOEXEC) };
    report["raw_rw_reopen"] =
        json!({"opened":promoted >= 0,"os_error":std::io::Error::last_os_error().raw_os_error()});
    if promoted >= 0 {
        let mut original_byte = [0_u8];
        assert_eq!(
            unsafe { libc::pread(fd, original_byte.as_mut_ptr().cast(), 1, 0) },
            1
        );
        // An identical-byte write exposes any permission promotion while
        // keeping this disposable database structurally valid.
        let changed = unsafe { libc::pwrite(promoted, original_byte.as_ptr().cast(), 1, 0) };
        report["promoted_write"] =
            json!({"written":changed,"os_error":std::io::Error::last_os_error().raw_os_error()});
        unsafe { libc::close(promoted) };
    }
    match reader::ReadOnlyDatabase::open(Path::new(&fd_path)) {
        Ok(mut db) => {
            report["native_open"] = json!({"ok":true});
            if mode.ends_with("reuse") {
                drop(held.take());
                assert_eq!(unsafe { libc::dup2(replacement.as_raw_fd(), fd) }, fd);
                held = Some(unsafe { File::from_raw_fd(fd) });
                report["reused_fd_stamp"] = stamp(held.as_ref().unwrap());
            }
            report["rows"] = read_rows(&mut db);
            drop(db);
        }
        Err(error) => report["native_open"] = json!({"ok":false,"detail":error.to_string()}),
    }
    report["after"] = stamp(held.as_ref().unwrap());
    if !mode.ends_with("reuse") {
        report["native_readonly_write"] =
            native_statement(&fd_path, true, "UPDATE items SET id=id+1000");
        report["native_rw_promotion"] =
            native_statement(&fd_path, false, "UPDATE items SET id=id+1000");
        report["native_original_path"] = native_statement(source_path, true, "SELECT 1");
    }
    println!("{report}");
}

fn descriptor_identity_is_open(device: u64, inode: u64) -> bool {
    (0..4096).any(|fd| {
        let mut metadata = std::mem::MaybeUninit::<libc::stat>::uninit();
        (unsafe { libc::fstat(fd, metadata.as_mut_ptr()) }) == 0 && {
            let metadata = unsafe { metadata.assume_init() };
            metadata.st_dev as u64 == device && metadata.st_ino == inode
        }
    })
}

fn scm_child(args: &[String]) {
    let mode = &args[0];
    let lane: i32 = args[1].parse().unwrap();
    let source_path = &args[2];
    let scratch = Path::new(&args[3]).to_owned();
    let source_device: u64 = args[4].parse().unwrap();
    let source_inode: u64 = args[5].parse().unwrap();
    let parent_device: u64 = args[6].parse().unwrap();
    let parent_inode: u64 = args[7].parse().unwrap();
    let _lane_owner = unsafe { File::from_raw_fd(lane) };
    let source_inherited = descriptor_identity_is_open(source_device, source_inode);
    let parent_inherited = descriptor_identity_is_open(parent_device, parent_inode);
    assert!(!source_inherited && !parent_inherited);
    production_sandbox::confine_process(production_sandbox::Confinement {
        network: false,
        scratch: Some(scratch.clone()),
    })
    .unwrap();
    println!(
        "{}",
        json!({"phase":"confined_before_receive","confined":true,
        "source_inherited":source_inherited,"parent_inherited":parent_inherited,"fd_scan_limit":4096})
    );
    std::io::stdout().flush().unwrap();
    let mut byte = [0_u8];
    let mut vector = libc::iovec {
        iov_base: byte.as_mut_ptr().cast(),
        iov_len: 1,
    };
    let mut control = [0_usize; 32];
    let mut message = unsafe { std::mem::zeroed::<libc::msghdr>() };
    message.msg_iov = &mut vector;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr().cast();
    message.msg_controllen = std::mem::size_of_val(&control) as _;
    assert_eq!(unsafe { libc::recvmsg(lane, &mut message, 0) }, 1);
    assert_eq!(message.msg_flags & (libc::MSG_CTRUNC | libc::MSG_TRUNC), 0);
    let header = unsafe { libc::CMSG_FIRSTHDR(&message) };
    assert!(!header.is_null());
    let header_ref = unsafe { &*header };
    assert_eq!(header_ref.cmsg_level, libc::SOL_SOCKET);
    assert_eq!(header_ref.cmsg_type, libc::SCM_RIGHTS);
    assert_eq!(header_ref.cmsg_len, unsafe {
        libc::CMSG_LEN(std::mem::size_of::<i32>() as _)
    });
    assert!(unsafe { libc::CMSG_NXTHDR(&message, header) }.is_null());
    let received = unsafe { libc::CMSG_DATA(header).cast::<i32>().read_unaligned() };
    assert!(descriptor_identity_is_open(source_device, source_inode));
    let duplicate = unsafe { libc::dup(received) };
    assert!(duplicate >= 0);
    // The ordinary evaluator owns both FDs; the second copy is never used
    // in this non-reuse mode. No source/parent was inherited before Seatbelt.
    confined_child(&[
        mode.to_owned(),
        received.to_string(),
        duplicate.to_string(),
        source_path.to_owned(),
        scratch.to_str().unwrap().to_owned(),
    ]);
}

fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args[0] == "fixture" {
        let result = native_statement(
            &args[1],
            false,
            "CREATE TABLE items AS SELECT i::BIGINT AS id FROM range(3)t(i); CHECKPOINT",
        );
        println!("{result}");
        assert_eq!(result["ok"], true);
    } else if args[0] == "replacement" {
        let result = native_statement(
            &args[1],
            false,
            "CREATE TABLE items(id BIGINT); INSERT INTO items VALUES(99); CHECKPOINT",
        );
        println!("{result}");
        assert_eq!(result["ok"], true);
    } else if args[0] == "crash-fixture" {
        let result = native_statement_inner(
            &args[1],
            false,
            "CREATE TABLE items(id BIGINT); INSERT INTO items VALUES(1); CHECKPOINT; INSERT INTO items VALUES(2)",
            true,
        );
        println!("{result}");
    } else if args[0] == "scm-child" {
        scm_child(&args[1..]);
    } else {
        confined_child(&args[1..]);
    }
}
