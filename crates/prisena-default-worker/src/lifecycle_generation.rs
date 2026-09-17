//! Production-shaped fake helper ownership for the non-shipping lifecycle
//! adapter. Real ORC and Hudi writers are connected by their format tickets.

use std::{
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, BufWriter, Read, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{ChildStdin, ChildStdout, Command, Stdio},
    sync::{Mutex, MutexGuard},
    thread,
    time::Duration,
};

use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const HELPER_MODE: &str = "--prisena-lifecycle-generation-helper";
const HELPER_PROTOCOL: &str = "--protocol=2";
const MAX_HELPER_BYTES: u64 = 256 * 1024 * 1024;
const MAX_INPUT_BYTES: usize = 1024 * 1024;
const MAX_LINE_BYTES: usize = 64 * 1024;
const MAX_ROWS: u64 = 10_000;
const MAX_PROGRESS_LINE_BYTES: usize = 512;
const MAX_DIAGNOSTIC_BYTES: usize = 16 * 1024;

pub(crate) struct LifecycleHelper {
    identity: Result<HelperIdentity, AdapterFailure>,
    serial: Mutex<()>,
}

#[derive(Clone)]
struct HelperIdentity {
    path: PathBuf,
    device: u64,
    inode: u64,
    size: u64,
    mode: u32,
    sha256: [u8; 32],
}

impl Default for LifecycleHelper {
    fn default() -> Self {
        Self {
            identity: HelperIdentity::capture(),
            serial: Mutex::new(()),
        }
    }
}

impl LifecycleHelper {
    pub(crate) fn write(
        &self,
        format: &str,
        table: &str,
        output: &Path,
        staging_root: &Path,
        rows: u64,
        context: &JobExecutionContext,
    ) -> Result<u64, AdapterFailure> {
        if !matches!(format, "orc" | "hudi") || rows > MAX_ROWS {
            return Err(AdapterFailure::new("invalidHelperRequest", "helper"));
        }
        let _serial = lock(&self.serial)?;
        let identity = self.identity.as_ref().map_err(Clone::clone)?;
        identity.validate()?;
        let temporary = tempfile::Builder::new()
            .prefix(".helper-")
            .tempdir_in(staging_root)
            .map_err(|_| AdapterFailure::new("helperTempFailed", "helper"))?;
        fs::set_permissions(temporary.path(), fs::Permissions::from_mode(0o700))
            .map_err(|_| AdapterFailure::new("helperTempFailed", "helper"))?;
        let temporary_metadata = fs::symlink_metadata(temporary.path())
            .map_err(|_| AdapterFailure::new("helperTempFailed", "helper"))?;
        if !temporary_metadata.is_dir()
            || temporary_metadata.file_type().is_symlink()
            || temporary_metadata.permissions().mode() & 0o777 != 0o700
            || temporary_metadata.uid() != unsafe { libc::geteuid() }
        {
            return Err(AdapterFailure::new("helperTempFailed", "helper"));
        }
        let mut child = Command::new(&identity.path)
            .arg(HELPER_MODE)
            .arg(HELPER_PROTOCOL)
            .arg(format)
            .arg(output)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env_clear()
            .env("PATH", "/nonexistent")
            .env("LANG", "en_US.UTF-8")
            .env("HOME", temporary.path())
            .env("TMPDIR", temporary.path())
            .current_dir(temporary.path())
            .spawn()
            .map_err(|_| AdapterFailure::new("helperUnavailable", "helper"))?;
        let input = match child.stdin.take() {
            Some(input) => input,
            None => return Err(terminate_child(&mut child, "helperInput")),
        };
        let progress = match child.stdout.take() {
            Some(progress) => progress,
            None => return Err(terminate_child(&mut child, "helperProgress")),
        };
        let diagnostic = match child.stderr.take() {
            Some(diagnostic) => diagnostic,
            None => return Err(terminate_child(&mut child, "helperDiagnostic")),
        };
        let context_for_input = context.clone();
        let outcome = thread::scope(|scope| {
            let pump =
                scope.spawn(move || pump_input(input, table, format, rows, &context_for_input));
            let progress = scope.spawn(move || read_progress(progress, rows));
            let diagnostic = scope.spawn(move || read_diagnostic(diagnostic));
            let mut canceled = false;
            let status = loop {
                if context.is_cancelled() {
                    canceled = true;
                    let _ = child.kill();
                    break child
                        .wait()
                        .map_err(|_| AdapterFailure::new("helperWaitFailed", "helper"));
                }
                match child.try_wait() {
                    Ok(Some(status)) => break Ok(status),
                    Ok(None) => thread::sleep(Duration::from_millis(10)),
                    Err(_) => {
                        let _ = child.kill();
                        let _ = child.wait();
                        break Err(AdapterFailure::new("helperWaitFailed", "helper"));
                    }
                }
            };
            let sent = pump
                .join()
                .map_err(|_| AdapterFailure::new("helperPumpFailed", "helperInput"))??;
            let acknowledged = progress
                .join()
                .map_err(|_| AdapterFailure::new("helperProgressFailed", "helperProgress"))??;
            let diagnostic = diagnostic
                .join()
                .map_err(|_| AdapterFailure::new("helperDrainFailed", "helperDiagnostic"))?;
            if canceled {
                return Err(AdapterFailure::canceled());
            }
            if !status?.success() {
                let subject = match diagnostic.as_slice() {
                    b"invalidArguments\n" => "helperArguments",
                    b"inheritedDescriptor\n" => "helperDescriptor",
                    b"helperEnvironmentKeys\n" => "helperEnvironmentKeys",
                    b"helperEnvironmentValues\n" => "helperEnvironmentValues",
                    b"helperEnvironmentTemp\n" => "helperEnvironmentTemp",
                    b"helperEnvironmentDirectory\n" => "helperEnvironmentDirectory",
                    b"helperEnvironmentDirectoryType\n" => "helperEnvironmentDirectoryType",
                    b"helperEnvironmentDirectoryMode\n" => "helperEnvironmentDirectoryMode",
                    b"helperEnvironmentOwner\n" => "helperEnvironmentOwner",
                    b"helperEnvironmentCanonical\n" => "helperEnvironmentCanonical",
                    b"helperEnvironmentWorkingDirectory\n" => "helperEnvironmentWorkingDirectory",
                    [] => "helper",
                    _ => "helperDiagnostic",
                };
                return Err(AdapterFailure::new("helperFailed", subject));
            }
            if sent != rows || acknowledged != rows {
                return Err(AdapterFailure::new("helperProtocolMismatch", "helperRows"));
            }
            Ok(())
        });
        temporary
            .close()
            .map_err(|_| AdapterFailure::new("helperTempFailed", "helper"))?;
        outcome?;
        let metadata = output
            .metadata()
            .map_err(|_| AdapterFailure::new("missingOutput", "helperOutput"))?;
        if !metadata.is_file() {
            return Err(AdapterFailure::new("invalidOutput", "helperOutput"));
        }
        Ok(metadata.len())
    }
}

fn terminate_child(child: &mut std::process::Child, subject: &str) -> AdapterFailure {
    let _ = child.kill();
    let _ = child.wait();
    AdapterFailure::new("helperPipeFailed", subject)
}

impl HelperIdentity {
    fn capture() -> Result<Self, AdapterFailure> {
        let original = std::env::current_exe()
            .map_err(|_| AdapterFailure::new("helperUnavailable", "helper"))?;
        let original_metadata = fs::symlink_metadata(&original)
            .map_err(|_| AdapterFailure::new("helperUnavailable", "helper"))?;
        if original_metadata.file_type().is_symlink() {
            return Err(AdapterFailure::new("helperIdentityMismatch", "helper"));
        }
        let path = original
            .canonicalize()
            .map_err(|_| AdapterFailure::new("helperUnavailable", "helper"))?;
        let metadata = path
            .metadata()
            .map_err(|_| AdapterFailure::new("helperUnavailable", "helper"))?;
        if !metadata.is_file()
            || metadata.len() == 0
            || metadata.len() > MAX_HELPER_BYTES
            || metadata.permissions().mode() & 0o111 == 0
        {
            return Err(AdapterFailure::new("helperIdentityMismatch", "helper"));
        }
        Ok(Self {
            path: path.clone(),
            device: metadata.dev(),
            inode: metadata.ino(),
            size: metadata.len(),
            mode: metadata.permissions().mode(),
            sha256: digest_file(&path)?,
        })
    }

    fn validate(&self) -> Result<(), AdapterFailure> {
        let metadata = fs::symlink_metadata(&self.path)
            .map_err(|_| AdapterFailure::new("helperUnavailable", "helper"))?;
        if metadata.file_type().is_symlink()
            || !metadata.is_file()
            || metadata.dev() != self.device
            || metadata.ino() != self.inode
            || metadata.len() != self.size
            || metadata.permissions().mode() != self.mode
            || digest_file(&self.path)? != self.sha256
        {
            return Err(AdapterFailure::new("helperIdentityMismatch", "helper"));
        }
        Ok(())
    }
}

fn digest_file(path: &Path) -> Result<[u8; 32], AdapterFailure> {
    let mut source =
        File::open(path).map_err(|_| AdapterFailure::new("helperUnavailable", "helper"))?;
    let mut digest = Sha256::new();
    let mut total = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = source
            .read(&mut buffer)
            .map_err(|_| AdapterFailure::new("helperUnavailable", "helper"))?;
        if read == 0 {
            break;
        }
        total = total.saturating_add(read as u64);
        if total > MAX_HELPER_BYTES {
            return Err(AdapterFailure::new("helperIdentityMismatch", "helper"));
        }
        digest.update(&buffer[..read]);
    }
    Ok(digest.finalize().into())
}

fn pump_input(
    input: ChildStdin,
    table: &str,
    format: &str,
    rows: u64,
    context: &JobExecutionContext,
) -> Result<u64, AdapterFailure> {
    let mut input = BufWriter::new(input);
    serde_json::to_writer(
        &mut input,
        &HelperHeader {
            table,
            format,
            rows,
        },
    )
    .map_err(|_| AdapterFailure::new("helperProtocolFailed", "helperInput"))?;
    input
        .write_all(b"\n")
        .map_err(|_| AdapterFailure::new("helperPipeFailed", "helperInput"))?;
    for ordinal in 0..rows {
        context.check_cancelled()?;
        serde_json::to_writer(&mut input, &serde_json::json!({ "ordinal": ordinal }))
            .map_err(|_| AdapterFailure::new("helperProtocolFailed", "helperInput"))?;
        input
            .write_all(b"\n")
            .map_err(|_| AdapterFailure::new("helperPipeFailed", "helperInput"))?;
    }
    input
        .flush()
        .map_err(|_| AdapterFailure::new("helperPipeFailed", "helperInput"))?;
    Ok(rows)
}

fn read_progress(mut output: ChildStdout, maximum: u64) -> Result<u64, AdapterFailure> {
    let mut buffer = [0_u8; 1024];
    let mut line = Vec::new();
    let mut count = 0_u64;
    let mut valid = true;
    loop {
        let read = output
            .read(&mut buffer)
            .map_err(|_| AdapterFailure::new("helperPipeFailed", "helperProgress"))?;
        if read == 0 {
            break;
        }
        for &byte in &buffer[..read] {
            if byte == b'\n' {
                if !valid {
                    return Err(AdapterFailure::new(
                        "helperProtocolMismatch",
                        "helperProgress",
                    ));
                }
                let progress: HelperProgress = serde_json::from_slice(&line)
                    .map_err(|_| AdapterFailure::new("helperProtocolMismatch", "helperProgress"))?;
                if progress.rows_written < count || progress.rows_written > maximum {
                    return Err(AdapterFailure::new(
                        "helperProtocolMismatch",
                        "helperProgress",
                    ));
                }
                count = progress.rows_written;
                line.clear();
                valid = true;
            } else if line.len() < MAX_PROGRESS_LINE_BYTES {
                line.push(byte);
            } else {
                valid = false;
            }
        }
    }
    if !line.is_empty() {
        return Err(AdapterFailure::new(
            "helperProtocolMismatch",
            "helperProgress",
        ));
    }
    Ok(count)
}

fn read_diagnostic(mut input: impl Read) -> Vec<u8> {
    let mut retained = Vec::new();
    let mut buffer = [0_u8; 4096];
    while let Ok(read) = input.read(&mut buffer) {
        if read == 0 {
            break;
        }
        let keep = read.min(MAX_DIAGNOSTIC_BYTES.saturating_sub(retained.len()));
        retained.extend_from_slice(&buffer[..keep]);
    }
    retained
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HelperHeader<'a> {
    table: &'a str,
    format: &'a str,
    rows: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OwnedHelperHeader {
    table: String,
    format: String,
    rows: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HelperRow {
    ordinal: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct HelperProgress {
    rows_written: u64,
}

pub(crate) fn run_helper_if_requested() -> Option<i32> {
    let arguments = std::env::args_os().collect::<Vec<_>>();
    if arguments.get(1).and_then(|value| value.to_str()) != Some(HELPER_MODE) {
        return None;
    }
    Some(match run_helper(&arguments) {
        Ok(()) => 0,
        Err(()) => 74,
    })
}

fn run_helper(arguments: &[std::ffi::OsString]) -> Result<(), ()> {
    if arguments.len() != 5
        || arguments.get(2).and_then(|value| value.to_str()) != Some(HELPER_PROTOCOL)
        || !matches!(
            arguments.get(3).and_then(|value| value.to_str()),
            Some("orc" | "hudi")
        )
    {
        eprintln!("invalidArguments");
        return Err(());
    }
    if inherited_descriptor_present() {
        eprintln!("inheritedDescriptor");
        return Err(());
    }
    if let Err(code) = validate_helper_environment() {
        eprintln!("{code}");
        return Err(());
    }
    let format = arguments[3].to_str().ok_or(())?;
    let output = PathBuf::from(&arguments[4]);
    let parent = output.parent().ok_or(())?;
    if !parent.is_dir()
        || fs::symlink_metadata(parent)
            .map_err(|_| ())?
            .file_type()
            .is_symlink()
    {
        return Err(());
    }
    let input = std::io::stdin();
    let mut input = BufReader::new(input.lock());
    let header_line = read_bounded_line(&mut input, &mut 0)?;
    let header: OwnedHelperHeader = serde_json::from_slice(&header_line).map_err(|_| ())?;
    if header.rows > MAX_ROWS
        || header.format != format
        || !valid_component(&header.table)
        || !valid_component(&header.format)
    {
        return Err(());
    }
    let mut output = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|_| ())?;
    writeln!(output, "LIFECYCLE/{}/{}", header.format, header.table).map_err(|_| ())?;
    let mut total = header_line.len() + 1;
    for expected in 0..header.rows {
        let line = read_bounded_line(&mut input, &mut total)?;
        let row: HelperRow = serde_json::from_slice(&line).map_err(|_| ())?;
        if row.ordinal != expected {
            return Err(());
        }
        output.write_all(&line).map_err(|_| ())?;
        output.write_all(b"\n").map_err(|_| ())?;
        println!("{{\"rowsWritten\":{}}}", expected + 1);
    }
    if !read_bounded_line(&mut input, &mut total)?.is_empty() {
        return Err(());
    }
    output.flush().map_err(|_| ())?;
    output.sync_all().map_err(|_| ())
}

fn validate_helper_environment() -> Result<(), &'static str> {
    let environment = std::env::vars_os().collect::<Vec<_>>();
    if environment.len() != 4
        || environment
            .iter()
            .any(|(key, _)| !matches!(key.to_str(), Some("PATH" | "LANG" | "HOME" | "TMPDIR")))
    {
        return Err("helperEnvironmentKeys");
    }
    let value = |key: &str| {
        environment
            .iter()
            .find(|(candidate, _)| candidate == key)
            .map(|(_, value)| value)
            .ok_or("helperEnvironmentKeys")
    };
    if value("PATH")? != "/nonexistent" || value("LANG")? != "en_US.UTF-8" {
        return Err("helperEnvironmentValues");
    }
    let home = PathBuf::from(value("HOME")?);
    if value("TMPDIR")? != home.as_os_str() {
        return Err("helperEnvironmentTemp");
    }
    let metadata = fs::symlink_metadata(&home).map_err(|_| "helperEnvironmentDirectory")?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err("helperEnvironmentDirectoryType");
    }
    if metadata.permissions().mode() & 0o777 != 0o700 {
        return Err("helperEnvironmentDirectoryMode");
    }
    if metadata.uid() != unsafe { libc::geteuid() } {
        return Err("helperEnvironmentOwner");
    }
    if home
        .canonicalize()
        .map_err(|_| "helperEnvironmentCanonical")?
        != home
    {
        return Err("helperEnvironmentCanonical");
    }
    if std::env::current_dir()
        .map_err(|_| "helperEnvironmentWorkingDirectory")?
        .canonicalize()
        .map_err(|_| "helperEnvironmentWorkingDirectory")?
        != home
    {
        return Err("helperEnvironmentWorkingDirectory");
    }
    Ok(())
}

fn read_bounded_line(input: &mut impl BufRead, total: &mut usize) -> Result<Vec<u8>, ()> {
    let mut line = Vec::new();
    let read = input.read_until(b'\n', &mut line).map_err(|_| ())?;
    *total = total.checked_add(read).ok_or(())?;
    if line.len() > MAX_LINE_BYTES || *total > MAX_INPUT_BYTES {
        return Err(());
    }
    if line.last() == Some(&b'\n') {
        line.pop();
    }
    Ok(line)
}

fn inherited_descriptor_present() -> bool {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: getrlimit writes the supplied plain-data structure.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut limit) } != 0
        || limit.rlim_cur == libc::RLIM_INFINITY
        || limit.rlim_cur > i32::MAX as libc::rlim_t
    {
        return true;
    }
    (3..limit.rlim_cur as i32).any(|descriptor| {
        // SAFETY: F_GETFD only inspects the numeric descriptor and does not
        // mutate process memory. EBADF means the descriptor is absent.
        (unsafe { libc::fcntl(descriptor, libc::F_GETFD) }) >= 0
    })
}

fn valid_component(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

fn lock<T>(value: &Mutex<T>) -> Result<MutexGuard<'_, T>, AdapterFailure> {
    value
        .lock()
        .map_err(|_| AdapterFailure::new("helperStateFailed", "helper"))
}
