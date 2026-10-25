//! Ignored, real macOS confinement proof for the production source helpers.
//!
//! This re-executes the unit-test executable, confines only that child, and
//! delivers source descriptors through the production descriptor inbox. The
//! test-only parent issues read tokens directly through the platform because a
//! dependency on the Host would reverse the runtime's dependency direction.
//! It proves source installation/traversal, not Host admission or table semantics.
//!
//! Run outside an enclosing sandbox that refuses `sandbox_init`:
//! `cargo test -p prisena-format-worker-runtime --locked confined_source_tree_mechanism -- --ignored --nocapture`

use std::collections::BTreeSet;
use std::ffi::{CStr, CString, c_char};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, symlink};
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::grpc::valid_sandbox_extension;
use prisena_format_plugin_contract::grpc_wire::{
    LocalSourceAuthority, LocalSourceForm, SourceAuthority, source_authority,
};
use serde::{Deserialize, Serialize};

use super::{
    AdapterSourceAccessError, AdapterSourceAuthority, LocalSourceDirectory, LocalSourceFile,
    LocalSourceTreeLimits,
};
use crate::AdapterFailure;
use crate::descriptor_lane::DescriptorInbox;

const CONTROL_FD: i32 = 190;
const DESCRIPTOR_FD: i32 = 191;
const CHILD_ENV: &str = "PRISENA_SOURCE_TREE_NATIVE_CHILD";
const CHILD_TEST: &str = "source::source_tree_native_tests::confined_source_tree_child";
const MAX_FRAME: usize = 32 * 1024;
const CHILD_DEADLINE: Duration = Duration::from_secs(20);

unsafe extern "C" {
    fn sandbox_extension_issue_file(
        extension_class: *const c_char,
        path: *const c_char,
        flags: u32,
    ) -> *mut c_char;
}

// Deliberately has no Debug implementation: this private pipe frame holds
// actual source capability tokens, never process arguments or environment.
#[derive(Serialize, Deserialize)]
struct FixtureRequest {
    root: PathBuf,
    outside: PathBuf,
    scratch: PathBuf,
    tokens: Vec<String>,
    moved_root: PathBuf,
    moved_token: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct FixtureReply {
    checks: usize,
    failure: Option<String>,
    root_move: Option<RootMoveOutcome>,
}

#[derive(Debug, Serialize, Deserialize)]
enum RootMoveOutcome {
    OriginalDescriptorRead,
    InstallationRefused { code: String },
    MemberReadRefused { failure: String },
}

struct ChildGuard(Child);

impl Drop for ChildGuard {
    fn drop(&mut self) {
        // Always reap our own child, including an assertion/timeout path.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn issue_read_token(path: &Path) -> String {
    let path = CString::new(path.as_os_str().as_bytes()).unwrap();
    let issued = unsafe {
        sandbox_extension_issue_file(c"com.apple.app-sandbox.read".as_ptr(), path.as_ptr(), 0)
    };
    assert!(!issued.is_null(), "read-only fixture token issuance failed");
    let token = unsafe { CStr::from_ptr(issued) }
        .to_str()
        .map(str::to_owned);
    unsafe { libc::free(issued.cast()) };
    let token = token.expect("platform fixture token must be UTF-8");
    assert!(
        valid_sandbox_extension(&token),
        "fixture token exceeds bounds"
    );
    token
}

fn ticket(index: usize) -> String {
    format!("{index:032x}")
}

fn wire(
    request: &FixtureRequest,
    index: usize,
    form: LocalSourceForm,
    token: Option<String>,
) -> SourceAuthority {
    let path = if form == LocalSourceForm::StandaloneFile {
        request.root.join("member.bin")
    } else {
        request.root.clone()
    };
    SourceAuthority {
        source_reference: Some(format!("fixture-source-{index}")),
        scope: Some(source_authority::Scope::Local(LocalSourceAuthority {
            form: form as i32,
            canonical_path: path.as_os_str().as_bytes().to_vec(),
            canonical_metadata_path: if form == LocalSourceForm::TableRootWithMetadata {
                request
                    .root
                    .join("member.bin")
                    .as_os_str()
                    .as_bytes()
                    .to_vec()
            } else {
                Vec::new()
            },
            descriptor_ticket: Some(ticket(index)),
            sandbox_extension: token,
        })),
    }
}

fn write_frame(stream: &mut UnixStream, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() > MAX_FRAME {
        return Err(io::Error::other("fixture frame exceeds its bound"));
    }
    stream.write_all(&(bytes.len() as u32).to_be_bytes())?;
    stream.write_all(bytes)
}

fn read_frame(stream: &mut UnixStream, deadline: Instant) -> io::Result<Vec<u8>> {
    fn exact(stream: &mut UnixStream, bytes: &mut [u8], deadline: Instant) -> io::Result<()> {
        let mut received = 0;
        while received < bytes.len() {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "fixture child deadline",
                ));
            }
            match stream.read(&mut bytes[received..]) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
                Ok(count) => received += count,
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    ) => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
    let mut header = [0; 4];
    exact(stream, &mut header, deadline)?;
    let length = u32::from_be_bytes(header) as usize;
    if length > MAX_FRAME {
        return Err(io::Error::other("fixture child response exceeds its bound"));
    }
    let mut bytes = vec![0; length];
    exact(stream, &mut bytes, deadline)?;
    Ok(bytes)
}

#[test]
#[ignore = "real macOS Seatbelt source helper proof; re-executes a confined child"]
fn confined_source_tree_mechanism() {
    let fixture = tempfile::tempdir().unwrap();
    let base = fixture.path().canonicalize().unwrap();
    let root = base.join("table space 列 %2F#?");
    fs::create_dir_all(root.join("nested")).unwrap();
    fs::create_dir(root.join("unsafe")).unwrap();
    fs::write(root.join("member.bin"), b"table-member").unwrap();
    fs::write(root.join("nested/member.bin"), b"nested-member").unwrap();
    let outside = base.join("outside.bin");
    fs::write(&outside, b"outside-root").unwrap();
    symlink(&outside, root.join("unsafe/escape.bin")).unwrap();
    symlink(&base, root.join("unsafe/linked-directory")).unwrap();
    let fifo = CString::new(root.join("unsafe/pipe").as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
    let scratch = base.join("scratch");
    fs::create_dir(&scratch).unwrap();
    fs::write(scratch.join("control.bin"), b"scratch-control").unwrap();
    // Move after issuing the exact-root token, keeping the original FD. This
    // exercises post-issuance/delivery drift, not the Host's issuance checks.
    let moved_root = base.join("moved-table");
    let parked_root = base.join("parked-table");
    fs::create_dir(&moved_root).unwrap();
    fs::write(moved_root.join("member.bin"), b"original-before-move").unwrap();
    let moved_directory = File::open(&moved_root).unwrap();
    let moved_token = issue_read_token(&moved_root);
    fs::rename(&moved_root, &parked_root).unwrap();
    fs::create_dir(&moved_root).unwrap();
    fs::write(moved_root.join("member.bin"), b"replacement-after-move").unwrap();
    let request = FixtureRequest {
        root: root.clone(),
        outside,
        scratch,
        tokens: (0..5).map(|_| issue_read_token(&root)).collect(),
        moved_root: moved_root.clone(),
        moved_token,
    };
    let (mut control, child_control) = UnixStream::pair().unwrap();
    let (host_lane, child_lane) = UnixDatagram::pair().unwrap();
    host_lane
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    control
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    control
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let source_control = child_control.as_raw_fd();
    let source_lane = child_lane.as_raw_fd();
    assert!(![CONTROL_FD, DESCRIPTOR_FD].contains(&source_control));
    assert!(![CONTROL_FD, DESCRIPTOR_FD].contains(&source_lane));
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            CHILD_TEST,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env_clear()
        .env(CHILD_ENV, "1")
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Only async-signal-safe descriptor operations occur between fork and exec.
    unsafe {
        command.pre_exec(move || {
            if libc::dup2(source_control, CONTROL_FD) < 0
                || libc::dup2(source_lane, DESCRIPTOR_FD) < 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = ChildGuard(command.spawn().unwrap());
    drop((child_control, child_lane));
    let deadline = Instant::now() + CHILD_DEADLINE;
    let directory = File::open(&root).unwrap();
    let member = File::open(root.join("member.bin")).unwrap();
    for index in 1..=11 {
        let descriptor = if index == 11 {
            &moved_directory
        } else if matches!(index, 2 | 5) {
            &member
        } else {
            &directory
        };
        crate::descriptor_lane::tests::send(
            &host_lane,
            ticket(index).as_bytes(),
            &[descriptor.as_fd()],
        );
    }
    write_frame(&mut control, &serde_json::to_vec(&request).unwrap()).unwrap();
    let response = read_frame(&mut control, deadline).expect("confined source child did not reply");
    let response: FixtureReply = serde_json::from_slice(&response).unwrap();
    assert!(response.failure.is_none(), "{response:?}");
    assert!(
        response.checks >= 25,
        "fixture skipped a required source check"
    );
    assert!(
        response.root_move.is_some(),
        "post-issue move was not tested"
    );
    loop {
        if let Some(status) = child.0.try_wait().unwrap() {
            assert!(status.success(), "confined source fixture child failed");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "source fixture child did not exit"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(fs::read(root.join("member.bin")).unwrap(), b"table-member");
    assert!(!root.join("created.bin").exists());
    assert!(!root.join("renamed.bin").exists());
    assert_eq!(
        fs::read(parked_root.join("member.bin")).unwrap(),
        b"original-before-move"
    );
    assert_eq!(
        fs::read(moved_root.join("member.bin")).unwrap(),
        b"replacement-after-move"
    );
    println!(
        "confined source mechanism: {} checks passed; post-issue move: {:?}; synthetic source fixture only",
        response.checks,
        response.root_move.unwrap()
    );
}

#[test]
#[ignore = "child entry point used only by confined_source_tree_mechanism"]
fn confined_source_tree_child() {
    if std::env::var(CHILD_ENV).as_deref() != Ok("1") {
        return;
    }
    let mut control = unsafe { UnixStream::from_raw_fd(CONTROL_FD) };
    let lane = unsafe { UnixDatagram::from_raw_fd(DESCRIPTOR_FD) };
    control
        .set_read_timeout(Some(Duration::from_millis(100)))
        .unwrap();
    control
        .set_write_timeout(Some(Duration::from_secs(2)))
        .unwrap();
    let bytes = read_frame(&mut control, Instant::now() + CHILD_DEADLINE).unwrap();
    let request: FixtureRequest = serde_json::from_slice(&bytes).unwrap();
    let inbox = DescriptorInbox::new(lane).unwrap();
    let outcome = std::panic::catch_unwind(|| child_checks(&request, &inbox));
    let reply = match outcome {
        Ok(Ok((checks, root_move))) => FixtureReply {
            checks,
            failure: None,
            root_move: Some(root_move),
        },
        Ok(Err(failure)) => FixtureReply {
            checks: 0,
            failure: Some(failure),
            root_move: None,
        },
        Err(_) => FixtureReply {
            checks: 0,
            failure: Some("child assertion failed".into()),
            root_move: None,
        },
    };
    write_frame(&mut control, &serde_json::to_vec(&reply).unwrap()).unwrap();
    assert!(reply.failure.is_none(), "confined source fixture failed");
}

fn contents(file: &LocalSourceFile) -> Vec<u8> {
    let mut bytes = [0; 32];
    let count = file.descriptor().read_at(&mut bytes, 0).unwrap();
    bytes[..count].to_vec()
}

fn raw_open(directory: &File, name: &CStr, flags: i32) -> io::Result<File> {
    let opened = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            flags | libc::O_CLOEXEC,
            0o600,
        )
    };
    if opened < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { File::from_raw_fd(opened) })
    }
}

fn permission_denied(result: io::Result<File>) {
    let error = result.expect_err("raw source access unexpectedly succeeded");
    assert!(matches!(
        error.raw_os_error(),
        Some(libc::EPERM | libc::EACCES)
    ));
}

fn listing(source: &AdapterSourceAuthority) -> Vec<String> {
    source
        .list_local_table_directory(
            LocalSourceDirectory::Root,
            LocalSourceTreeLimits::default(),
            || Ok(()),
        )
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| entry.name)
        .collect()
}

fn child_checks(
    request: &FixtureRequest,
    inbox: &DescriptorInbox,
) -> Result<(usize, RootMoveOutcome), String> {
    crate::sandbox::confine_process(crate::sandbox::Confinement {
        network: false,
        scratch: Some(request.scratch.clone()),
    })
    .map_err(|_| {
        "sandbox initialization failed; run native proof outside an enclosing sandbox".to_owned()
    })?;
    let mut checks = 0;
    let raw_directory = File::from(inbox.claim(&ticket(1)).unwrap());
    permission_denied(raw_open(&raw_directory, c"member.bin", libc::O_RDONLY));
    checks += 1;
    assert!(
        AdapterSourceAuthority::decode(wire(request, 3, LocalSourceForm::TableRoot, None), inbox)
            .is_err()
    );
    checks += 1;
    let invalid = AdapterSourceAuthority::decode(
        wire(
            request,
            4,
            LocalSourceForm::TableRoot,
            Some("invalid-fixture-token".into()),
        ),
        inbox,
    )
    .unwrap_err();
    assert!(!invalid.message().contains("invalid-fixture-token"));
    checks += 1;
    assert!(
        AdapterSourceAuthority::decode(
            wire(
                request,
                5,
                LocalSourceForm::StandaloneFile,
                Some(request.tokens[0].clone())
            ),
            inbox,
        )
        .is_err()
    );
    checks += 1;
    let standalone = AdapterSourceAuthority::decode(
        wire(request, 2, LocalSourceForm::StandaloneFile, None),
        inbox,
    )
    .unwrap();
    let retained_file = standalone.local_standalone_file().unwrap();
    assert_eq!(contents(&retained_file), b"table-member");
    checks += 1;
    let canceled = AdapterSourceAuthority::decode(
        wire(
            request,
            6,
            LocalSourceForm::TableRoot,
            Some(request.tokens[0].clone()),
        ),
        inbox,
    )
    .unwrap();
    let mut checkpoints = 0;
    let failure = canceled
        .list_local_table_directory(
            LocalSourceDirectory::Root,
            LocalSourceTreeLimits::default(),
            || {
                checkpoints += 1;
                if checkpoints == 3 {
                    Err(AdapterFailure::canceled())
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
    assert_eq!(failure.code, "canceled");
    assert_eq!(checkpoints, 3);
    assert_eq!(
        contents(
            &canceled
                .open_local_table_member(Path::new("member.bin"))
                .unwrap()
        ),
        b"table-member"
    );
    canceled.release();
    assert_eq!(
        canceled
            .open_local_table_member(Path::new("member.bin"))
            .unwrap_err(),
        AdapterSourceAccessError::Released
    );
    permission_denied(raw_open(&raw_directory, c"member.bin", libc::O_RDONLY));
    checks += 3;
    let source_wire = wire(
        request,
        7,
        LocalSourceForm::TableRoot,
        Some(request.tokens[1].clone()),
    );
    assert!(
        !format!("{source_wire:?}").contains(&request.tokens[1]),
        "source Debug leaks a capability token"
    );
    let first = AdapterSourceAuthority::decode(source_wire, inbox).unwrap();
    let second = AdapterSourceAuthority::decode(
        wire(
            request,
            8,
            LocalSourceForm::TableRoot,
            Some(request.tokens[2].clone()),
        ),
        inbox,
    )
    .unwrap();
    checks += 1;
    assert_eq!(listing(&first), ["member.bin", "nested", "unsafe"]);
    let nested = first
        .list_local_table_directory(
            LocalSourceDirectory::Descendant(Path::new("nested")),
            LocalSourceTreeLimits::default(),
            || Ok(()),
        )
        .unwrap();
    assert_eq!(nested.entries.len(), 1);
    assert_eq!(nested.entries[0].name, "member.bin");
    checks += 2;
    let held_member = first
        .open_local_table_member(Path::new("nested/member.bin"))
        .unwrap();
    assert_eq!(contents(&held_member), b"nested-member");
    checks += 1;
    for refused in [
        "unsafe/escape.bin",
        "unsafe/linked-directory/outside.bin",
        "unsafe/pipe",
        "../outside.bin",
    ] {
        assert!(first.open_local_table_member(Path::new(refused)).is_err());
        checks += 1;
    }
    assert!(
        first
            .list_local_table_directory(
                LocalSourceDirectory::Descendant(Path::new("unsafe")),
                LocalSourceTreeLimits::default(),
                || Ok(()),
            )
            .is_err()
    );
    checks += 1;
    for limits in [
        LocalSourceTreeLimits {
            raw_entries: 1,
            ..LocalSourceTreeLimits::default()
        },
        LocalSourceTreeLimits {
            retained_bytes: 1,
            ..LocalSourceTreeLimits::default()
        },
    ] {
        assert!(
            first
                .list_local_table_directory(LocalSourceDirectory::Root, limits, || Ok(()))
                .is_err()
        );
        checks += 1;
    }
    permission_denied(raw_open(&raw_directory, c"member.bin", libc::O_RDWR));
    permission_denied(raw_open(
        &raw_directory,
        c"created.bin",
        libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
    ));
    let outside = fs::OpenOptions::new().read(true).open(&request.outside);
    permission_denied(outside);
    assert_eq!(
        fs::read(request.scratch.join("control.bin")).unwrap(),
        b"scratch-control"
    );
    checks += 4;
    assert_eq!(
        unsafe { libc::unlinkat(raw_directory.as_raw_fd(), c"member.bin".as_ptr(), 0) },
        -1
    );
    assert!(matches!(
        io::Error::last_os_error().raw_os_error(),
        Some(libc::EPERM | libc::EACCES)
    ));
    assert_eq!(
        unsafe {
            libc::renameat(
                raw_directory.as_raw_fd(),
                c"member.bin".as_ptr(),
                raw_directory.as_raw_fd(),
                c"renamed.bin".as_ptr(),
            )
        },
        -1
    );
    assert!(matches!(
        io::Error::last_os_error().raw_os_error(),
        Some(libc::EPERM | libc::EACCES)
    ));
    checks += 2;
    first.release();
    assert_eq!(
        first
            .open_local_table_member(Path::new("member.bin"))
            .unwrap_err(),
        AdapterSourceAccessError::Released
    );
    assert_eq!(
        contents(
            &second
                .open_local_table_member(Path::new("member.bin"))
                .unwrap()
        ),
        b"table-member"
    );
    assert_eq!(contents(&held_member), b"nested-member");
    checks += 3;
    let releasing = second.clone();
    let mut release_checks = 0;
    assert!(
        second
            .list_local_table_directory(
                LocalSourceDirectory::Root,
                LocalSourceTreeLimits::default(),
                || {
                    release_checks += 1;
                    if release_checks == 3 {
                        releasing.release();
                    }
                    Ok(())
                }
            )
            .is_err()
    );
    assert_eq!(release_checks, 3);
    permission_denied(raw_open(&raw_directory, c"member.bin", libc::O_RDONLY));
    assert_eq!(contents(&held_member), b"nested-member");
    checks += 3;
    let metadata = AdapterSourceAuthority::decode(
        wire(
            request,
            9,
            LocalSourceForm::TableRootWithMetadata,
            Some(request.tokens[3].clone()),
        ),
        inbox,
    )
    .unwrap();
    assert_eq!(
        metadata.explicit_metadata_path(),
        Some(request.root.join("member.bin").as_path())
    );
    assert_eq!(
        listing(&metadata).into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "member.bin".to_owned(),
            "nested".to_owned(),
            "unsafe".to_owned()
        ])
    );
    metadata.release();
    checks += 2;
    let dropped = AdapterSourceAuthority::decode(
        wire(
            request,
            10,
            LocalSourceForm::TableRoot,
            Some(request.tokens[4].clone()),
        ),
        inbox,
    )
    .unwrap();
    assert_eq!(
        contents(
            &dropped
                .open_local_table_member(Path::new("member.bin"))
                .unwrap()
        ),
        b"table-member"
    );
    drop(dropped);
    permission_denied(raw_open(&raw_directory, c"member.bin", libc::O_RDONLY));
    standalone.release();
    assert_eq!(
        standalone.local_standalone_file().unwrap_err(),
        AdapterSourceAccessError::Released
    );
    assert_eq!(contents(&retained_file), b"table-member");
    checks += 3;
    let mut moved_wire = wire(
        request,
        11,
        LocalSourceForm::TableRoot,
        Some(request.moved_token.clone()),
    );
    let Some(source_authority::Scope::Local(local)) = moved_wire.scope.as_mut() else {
        unreachable!("fixture constructs only local authority");
    };
    local.canonical_path = request.moved_root.as_os_str().as_bytes().to_vec();
    let root_move = match AdapterSourceAuthority::decode(moved_wire, inbox) {
        Err(failure) => RootMoveOutcome::InstallationRefused {
            code: failure.code().to_string(),
        },
        Ok(moved) => {
            let outcome = match moved.open_local_table_member(Path::new("member.bin")) {
                Ok(member) => {
                    assert_eq!(
                        contents(&member),
                        b"original-before-move",
                        "moved source rebound to the replacement at its display path"
                    );
                    RootMoveOutcome::OriginalDescriptorRead
                }
                Err(failure) => RootMoveOutcome::MemberReadRefused {
                    failure: format!("{failure:?}"),
                },
            };
            moved.release();
            outcome
        }
    };
    checks += 1;
    Ok((checks, root_move))
}
