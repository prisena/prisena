//! The one seam between the orchestrator and the tools it drives. Production
//! runs real Cargo, Bun, Python and the freshly built Worker; tests substitute
//! deterministic fakes that write the same artifact shapes. The seam carries no
//! selection: every request already comes from the fixed plan.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

use prisena_format_plugin_contract::MAX_WORKER_PACKAGE_DECLARATION_BYTES;
use prisena_format_plugin_host::{
    EmbeddedProviderDefinition, ExplicitInventoryProvider, HostCatalog, StartupOutcome,
    start_inventory_with_operations,
};

use crate::model::{
    BuildCommandReportV2, BuildFailure, BuildFailureCode, BuildProfileV2, CargoTimingUnitReportV2,
    CargoUnitReportV2,
};

const MAX_CARGO_UNITS: usize = 100_000;
const MAX_CARGO_MESSAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_TOOL_LOG_LINE_BYTES: usize = 1024 * 1024;

/// Everything one build step records about the tools it ran.
#[derive(Default)]
pub struct BuildTrace {
    pub commands: Vec<BuildCommandReportV2>,
    pub cargo_units: Vec<CargoUnitReportV2>,
    pub cargo_timing_units: Vec<CargoTimingUnitReportV2>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CargoBuildRequest {
    pub role: String,
    pub package: String,
    pub executable: String,
    /// `false` passes `--no-default-features`; the fixed plan always names the
    /// exact feature topology of the Worker and host.
    pub default_features: bool,
    pub features: Vec<String>,
    pub profile: BuildProfileV2,
    pub target_directory: PathBuf,
    pub extra_arguments: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HelperRequest {
    pub helper_id: String,
    pub script: String,
    /// `None` prepares; `Some(copy)` verifies an exact copied tree.
    pub verify_copy: Option<PathBuf>,
    pub phase: String,
}

/// One root `package.json` script run through the pinned package manager.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BunScriptRequest {
    pub role: String,
    pub script: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdmissionRequest {
    pub platform_root: PathBuf,
    pub platform: prisena_format_plugin_contract::PlatformIdentity,
}

/// A running frontend development server owned by the orchestrator.
pub trait DevServer: Send {
    fn stop(&mut self);
}

pub trait BuildExecutor: Send + Sync {
    /// Build one executable into the given target directory and record units.
    fn cargo_build(
        &self,
        repository_root: &Path,
        request: &CargoBuildRequest,
        trace: &mut BuildTrace,
    ) -> Result<(), BuildFailure>;
    /// Run `<executable> --print-package-declaration` and return its stdout.
    fn worker_declaration(
        &self,
        executable: &Path,
        trace: &mut BuildTrace,
    ) -> Result<Vec<u8>, BuildFailure>;
    /// Run one helper preparation or verification script.
    fn helper(
        &self,
        repository_root: &Path,
        request: &HelperRequest,
        trace: &mut BuildTrace,
    ) -> Result<(), BuildFailure>;
    /// Run one root package script (frontend build, icon compilation).
    fn bun_script(
        &self,
        repository_root: &Path,
        request: &BunScriptRequest,
        trace: &mut BuildTrace,
    ) -> Result<(), BuildFailure>;
    /// Start the frontend development server and wait until it listens.
    fn frontend_dev_server(
        &self,
        repository_root: &Path,
        script: &str,
        trace: &mut BuildTrace,
    ) -> Result<Box<dyn DevServer>, BuildFailure>;
    /// Prove the staged inventory through real startup admission: every
    /// package verifies and every Worker answers Hello before shutdown.
    fn admit(&self, request: &AdmissionRequest, trace: &mut BuildTrace)
    -> Result<(), BuildFailure>;
    /// Run one built executable until it exits (development launch, catalog
    /// check) and fail unless it exits successfully.
    fn run_executable(
        &self,
        repository_root: &Path,
        role: &str,
        executable: &Path,
        arguments: &[std::ffi::OsString],
        trace: &mut BuildTrace,
    ) -> Result<(), BuildFailure>;
}

/// The production executor: real tools, bounded output, JSON-rendered Cargo
/// messages and timing capture.
#[derive(Clone, Copy, Debug, Default)]
pub struct NativeExecutor;

impl BuildExecutor for NativeExecutor {
    fn cargo_build(
        &self,
        repository_root: &Path,
        request: &CargoBuildRequest,
        trace: &mut BuildTrace,
    ) -> Result<(), BuildFailure> {
        let mut command = Command::new("cargo");
        command.current_dir(repository_root).args([
            "build",
            "--locked",
            "-p",
            &request.package,
            "--bin",
            &request.executable,
        ]);
        if !request.default_features {
            command.arg("--no-default-features");
        }
        if !request.features.is_empty() {
            command.arg("--features").arg(request.features.join(","));
        }
        command.arg("--target-dir").arg(&request.target_directory);
        if request.profile == BuildProfileV2::Release {
            command.arg("--release");
        }
        command.args(&request.extra_arguments);
        command.args(["--timings", "--message-format=json-render-diagnostics"]);
        run_cargo_command(command, &request.role, &request.target_directory, trace)
    }

    fn worker_declaration(
        &self,
        executable: &Path,
        trace: &mut BuildTrace,
    ) -> Result<Vec<u8>, BuildFailure> {
        let started = Instant::now();
        let mut command = Command::new(executable);
        command
            .arg("--print-package-declaration")
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let argv = command_argv(&command)?;
        let mut child = command
            .spawn()
            .map_err(|_| BuildFailure::new(BuildFailureCode::WorkerDeclarationInvalid, "spawn"))?;
        let stdout = child.stdout.take().ok_or_else(|| {
            BuildFailure::new(BuildFailureCode::WorkerDeclarationInvalid, "stdout")
        })?;
        let mut bytes = Vec::new();
        let read = stdout
            .take(MAX_WORKER_PACKAGE_DECLARATION_BYTES + 1)
            .read_to_end(&mut bytes);
        let status = child
            .wait()
            .map_err(|_| BuildFailure::new(BuildFailureCode::WorkerDeclarationInvalid, "wait"))?;
        if read.is_err() || !status.success() {
            return Err(BuildFailure::new(
                BuildFailureCode::WorkerDeclarationInvalid,
                "exit-status",
            ));
        }
        if bytes.len() as u64 > MAX_WORKER_PACKAGE_DECLARATION_BYTES {
            return Err(BuildFailure::new(
                BuildFailureCode::WorkerDeclarationInvalid,
                "declaration-size",
            ));
        }
        trace.commands.push(BuildCommandReportV2 {
            role: "worker-declaration".into(),
            argv,
            wall_milliseconds: started.elapsed().as_millis().to_string(),
        });
        Ok(bytes)
    }

    fn helper(
        &self,
        repository_root: &Path,
        request: &HelperRequest,
        trace: &mut BuildTrace,
    ) -> Result<(), BuildFailure> {
        let mut command = Command::new("python3");
        command.current_dir(repository_root).arg(&request.script);
        if let Some(copy) = &request.verify_copy {
            command.arg("--verify-copy").arg(copy);
        }
        run_logged_command(
            command,
            &format!("helper:{}:{}", request.helper_id, request.phase),
            &request.helper_id,
            trace,
        )
    }

    fn bun_script(
        &self,
        repository_root: &Path,
        request: &BunScriptRequest,
        trace: &mut BuildTrace,
    ) -> Result<(), BuildFailure> {
        let mut command = Command::new("bun");
        command
            .current_dir(repository_root)
            .args(["run", &request.script]);
        run_logged_command(command, &request.role, &request.script, trace)
    }

    fn frontend_dev_server(
        &self,
        repository_root: &Path,
        script: &str,
        trace: &mut BuildTrace,
    ) -> Result<Box<dyn DevServer>, BuildFailure> {
        use std::net::{Ipv4Addr, SocketAddrV4, TcpStream};
        use std::time::Duration;

        use std::os::unix::process::CommandExt;

        use std::os::fd::AsFd;

        let started = Instant::now();
        // The server's chatter goes to stderr so stdout carries only the
        // receipt the caller prints.
        let stderr = std::io::stderr()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "frontend"))?;
        let mut command = Command::new("bun");
        command
            .current_dir(repository_root)
            .args(["run", script, "--strictPort"])
            .stdout(Stdio::from(stderr))
            // The package manager spawns Vite as a grandchild; owning a
            // process group lets `stop` terminate the whole server.
            .process_group(0);
        let argv = command_argv(&command)?;
        let mut child = command
            .spawn()
            .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "frontend"))?;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if child.try_wait().ok().flatten().is_some() {
                return Err(BuildFailure::new(
                    BuildFailureCode::CommandFailed,
                    "frontend",
                ));
            }
            if TcpStream::connect_timeout(
                &SocketAddrV4::new(Ipv4Addr::LOCALHOST, 1420).into(),
                Duration::from_millis(100),
            )
            .is_ok()
            {
                // A stale listener can win the connect just before the new
                // strict-port Vite child reports EADDRINUSE.
                std::thread::sleep(Duration::from_millis(50));
                if child.try_wait().ok().flatten().is_some() {
                    return Err(BuildFailure::new(
                        BuildFailureCode::CommandFailed,
                        "frontend",
                    ));
                }
                break;
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(BuildFailure::new(
                    BuildFailureCode::CommandFailed,
                    "frontend",
                ));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        trace.commands.push(BuildCommandReportV2 {
            role: "frontend:dev-server".into(),
            argv,
            wall_milliseconds: started.elapsed().as_millis().to_string(),
        });
        Ok(Box::new(ChildDevServer { child: Some(child) }))
    }

    fn admit(
        &self,
        request: &AdmissionRequest,
        trace: &mut BuildTrace,
    ) -> Result<(), BuildFailure> {
        let started = Instant::now();
        let catalog = HostCatalog::managed(Vec::<EmbeddedProviderDefinition>::new())
            .map_err(|_| BuildFailure::new(BuildFailureCode::InvalidCatalog, "host-catalog"))?;
        let provider = ExplicitInventoryProvider::new(
            request.platform_root.clone(),
            "inventory.json".into(),
            prisena_format_plugin_contract::managed_startup_contract_identity_v1(&request.platform),
            catalog.sha256().clone(),
            request.platform.clone(),
        );
        let outcome = match start_inventory_with_operations(&provider, &catalog) {
            StartupOutcome::Ready(started) => started
                .shutdown()
                .map_err(|_| BuildFailure::new(BuildFailureCode::StagingFailed, "worker-shutdown")),
            StartupOutcome::Blocked(blocked) => Err(BuildFailure::new(
                BuildFailureCode::StagingFailed,
                format!(
                    "startup-admission:{}",
                    blocked
                        .diagnostics
                        .first()
                        .map(|diagnostic| format!("{:?}", diagnostic.code))
                        .unwrap_or_default()
                ),
            )),
        };
        trace.commands.push(BuildCommandReportV2 {
            role: "startup-admission".into(),
            argv: vec!["start_inventory_with_operations".into()],
            wall_milliseconds: started.elapsed().as_millis().to_string(),
        });
        outcome
    }

    fn run_executable(
        &self,
        repository_root: &Path,
        role: &str,
        executable: &Path,
        arguments: &[std::ffi::OsString],
        trace: &mut BuildTrace,
    ) -> Result<(), BuildFailure> {
        let started = Instant::now();
        let mut command = Command::new(executable);
        command.current_dir(repository_root).args(arguments);
        let argv = command_argv(&command)?;
        let status = command
            .status()
            .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, role))?;
        trace.commands.push(BuildCommandReportV2 {
            role: role.into(),
            argv,
            wall_milliseconds: started.elapsed().as_millis().to_string(),
        });
        if status.success() {
            Ok(())
        } else {
            Err(BuildFailure::new(BuildFailureCode::CommandFailed, role))
        }
    }
}

struct ChildDevServer {
    child: Option<Child>,
}

impl DevServer for ChildDevServer {
    fn stop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        let Ok(group) = libc::pid_t::try_from(child.id()) else {
            let _ = child.kill();
            let _ = child.wait();
            return;
        };
        // Terminate the whole group (bun plus Vite), then reap the leader.
        unsafe {
            libc::kill(-group, libc::SIGTERM);
        }
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while Instant::now() < deadline {
            if child.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        unsafe {
            libc::kill(-group, libc::SIGKILL);
        }
        let _ = child.wait();
    }
}

impl Drop for ChildDevServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_logged_command(
    mut command: Command,
    role: &str,
    subject: &str,
    trace: &mut BuildTrace,
) -> Result<(), BuildFailure> {
    let argv = command_argv(&command)?;
    let started = Instant::now();
    command.stdout(Stdio::piped()).stderr(Stdio::inherit());
    let mut child = command
        .spawn()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, subject))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::CommandFailed, subject))?;
    let mut stdout = BufReader::new(stdout);
    loop {
        match read_bounded_utf8_line(&mut stdout, MAX_TOOL_LOG_LINE_BYTES) {
            Ok(Some(line)) => eprintln!("{line}"),
            Ok(None) => break,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(error);
            }
        }
    }
    let status = child
        .wait()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, subject))?;
    if !status.success() {
        return Err(BuildFailure::new(BuildFailureCode::CommandFailed, subject));
    }
    trace.commands.push(BuildCommandReportV2 {
        role: role.into(),
        argv,
        wall_milliseconds: started.elapsed().as_millis().to_string(),
    });
    Ok(())
}

pub(crate) fn run_cargo_command(
    mut command: Command,
    role: &str,
    target_directory: &Path,
    trace: &mut BuildTrace,
) -> Result<(), BuildFailure> {
    let argv = command_argv(&command)?;
    let started = Instant::now();
    command.stdout(Stdio::piped()).stderr(Stdio::inherit());
    let mut child = command
        .spawn()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, role))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::CommandFailed, role))?;
    let mut units = Vec::new();
    let messages = (|| {
        let mut stdout = BufReader::new(stdout);
        while let Some(line) = read_bounded_utf8_line(&mut stdout, MAX_CARGO_MESSAGE_BYTES)? {
            let value: serde_json::Value = serde_json::from_str(&line)
                .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-json"))?;
            match value.get("reason").and_then(serde_json::Value::as_str) {
                Some("compiler-artifact") => {
                    if units.len() >= MAX_CARGO_UNITS {
                        return Err(BuildFailure::new(
                            BuildFailureCode::CommandFailed,
                            "cargo-unit-count",
                        ));
                    }
                    let package_id = value
                        .get("package_id")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| {
                            BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-package")
                        })?;
                    let target = value
                        .get("target")
                        .and_then(serde_json::Value::as_object)
                        .ok_or_else(|| {
                            BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-target")
                        })?;
                    let target_name = target
                        .get("name")
                        .and_then(serde_json::Value::as_str)
                        .ok_or_else(|| {
                            BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-target")
                        })?;
                    let target_kinds = target
                        .get("kind")
                        .and_then(serde_json::Value::as_array)
                        .ok_or_else(|| {
                            BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-target")
                        })?
                        .iter()
                        .map(|kind| {
                            kind.as_str().map(str::to_owned).ok_or_else(|| {
                                BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-target")
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    let fresh = value
                        .get("fresh")
                        .and_then(serde_json::Value::as_bool)
                        .ok_or_else(|| {
                            BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-fresh")
                        })?;
                    units.push(CargoUnitReportV2 {
                        role: role.into(),
                        package_id: package_id.into(),
                        target_name: target_name.into(),
                        target_kinds,
                        fresh,
                    });
                }
                Some("compiler-message") => {
                    if let Some(rendered) = value
                        .pointer("/message/rendered")
                        .and_then(serde_json::Value::as_str)
                    {
                        eprint!("{rendered}");
                    }
                }
                Some("build-finished" | "build-script-executed") => {}
                _ => {
                    return Err(BuildFailure::new(
                        BuildFailureCode::CommandFailed,
                        "cargo-message",
                    ));
                }
            }
        }
        Ok(())
    })();
    if let Err(error) = messages {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    let status = child
        .wait()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, role))?;
    if !status.success() {
        return Err(BuildFailure::new(BuildFailureCode::CommandFailed, role));
    }
    trace.commands.push(BuildCommandReportV2 {
        role: role.into(),
        argv,
        wall_milliseconds: started.elapsed().as_millis().to_string(),
    });
    units.sort_by(|left, right| {
        (
            &left.package_id,
            &left.target_name,
            &left.target_kinds,
            left.fresh,
        )
            .cmp(&(
                &right.package_id,
                &right.target_name,
                &right.target_kinds,
                right.fresh,
            ))
    });
    units.dedup();
    trace.cargo_units.extend(units);
    trace
        .cargo_timing_units
        .extend(read_cargo_timing_units(role, target_directory)?);
    Ok(())
}

pub(crate) fn command_argv(command: &Command) -> Result<Vec<String>, BuildFailure> {
    std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|argument| {
            argument
                .to_str()
                .map(str::to_owned)
                .ok_or_else(|| BuildFailure::new(BuildFailureCode::CommandFailed, "command-argv"))
        })
        .collect()
}

pub(crate) fn read_bounded_utf8_line(
    reader: &mut impl BufRead,
    maximum: usize,
) -> Result<Option<String>, BuildFailure> {
    let mut bytes = Vec::new();
    loop {
        let available = reader
            .fill_buf()
            .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "command-output"))?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            break;
        }
        let (consumed, complete) = available
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or((available.len(), false), |index| (index + 1, true));
        if bytes.len().saturating_add(consumed) > maximum {
            return Err(BuildFailure::new(
                BuildFailureCode::CommandFailed,
                "command-output-bound",
            ));
        }
        bytes.extend_from_slice(&available[..consumed]);
        reader.consume(consumed);
        if complete {
            break;
        }
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    }
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "command-output-utf8"))
}

#[derive(serde::Deserialize)]
struct RawCargoTimingUnit {
    name: String,
    version: Option<String>,
    target: String,
    mode: String,
    start: serde_json::Number,
    duration: serde_json::Number,
}

fn read_cargo_timing_units(
    role: &str,
    target_directory: &Path,
) -> Result<Vec<CargoTimingUnitReportV2>, BuildFailure> {
    let path = target_directory
        .join("cargo-timings")
        .join("cargo-timing.html");
    let bytes = std::fs::read(&path)
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-timing"))?;
    if bytes.len() > 64 * 1024 * 1024 {
        return Err(BuildFailure::new(
            BuildFailureCode::CommandFailed,
            "cargo-timing-size",
        ));
    }
    parse_cargo_timing_units(role, &bytes)
}

pub(crate) fn parse_cargo_timing_units(
    role: &str,
    document: &[u8],
) -> Result<Vec<CargoTimingUnitReportV2>, BuildFailure> {
    const MARKER: &[u8] = b"const UNIT_DATA = ";
    let marker = document
        .windows(MARKER.len())
        .position(|window| window == MARKER)
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-timing"))?;
    let source = &document[marker + MARKER.len()..];
    let mut values =
        serde_json::Deserializer::from_slice(source).into_iter::<Vec<RawCargoTimingUnit>>();
    let raw = values
        .next()
        .transpose()
        .map_err(|_| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-timing-json"))?
        .ok_or_else(|| BuildFailure::new(BuildFailureCode::CommandFailed, "cargo-timing-json"))?;
    if !source[values.byte_offset()..].starts_with(b";") || raw.len() > MAX_CARGO_UNITS {
        return Err(BuildFailure::new(
            BuildFailureCode::CommandFailed,
            "cargo-timing-boundary",
        ));
    }
    raw.into_iter()
        .map(|unit| {
            for value in [unit.name.as_str(), unit.target.as_str(), unit.mode.as_str()] {
                if value.len() > 1024 || value.contains(['\n', '\r', '\0']) {
                    return Err(BuildFailure::new(
                        BuildFailureCode::CommandFailed,
                        "cargo-timing-value",
                    ));
                }
            }
            if unit
                .version
                .as_ref()
                .is_some_and(|version| version.len() > 128 || version.contains(['\n', '\r', '\0']))
            {
                return Err(BuildFailure::new(
                    BuildFailureCode::CommandFailed,
                    "cargo-timing-value",
                ));
            }
            Ok(CargoTimingUnitReportV2 {
                role: role.into(),
                name: unit.name,
                version: unit.version,
                target: unit.target,
                mode: unit.mode,
                start_seconds: valid_timing_number(unit.start)?,
                duration_seconds: valid_timing_number(unit.duration)?,
            })
        })
        .collect()
}

fn valid_timing_number(value: serde_json::Number) -> Result<String, BuildFailure> {
    if value
        .as_f64()
        .is_some_and(|value| value.is_finite() && value >= 0.0)
    {
        Ok(value.to_string())
    } else {
        Err(BuildFailure::new(
            BuildFailureCode::CommandFailed,
            "cargo-timing-number",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_output_reader_enforces_line_and_utf8_bounds() {
        let mut valid = BufReader::new(b"first\r\nsecond".as_slice());
        assert_eq!(
            read_bounded_utf8_line(&mut valid, 16).unwrap(),
            Some("first".into())
        );
        assert_eq!(
            read_bounded_utf8_line(&mut valid, 16).unwrap(),
            Some("second".into())
        );
        assert_eq!(read_bounded_utf8_line(&mut valid, 16).unwrap(), None);
        let mut oversized = BufReader::new(b"12345\n".as_slice());
        assert!(read_bounded_utf8_line(&mut oversized, 4).is_err());
        let mut invalid = BufReader::new([0xff, b'\n'].as_slice());
        assert!(read_bounded_utf8_line(&mut invalid, 4).is_err());
    }

    #[test]
    fn cargo_timing_parser_reads_only_the_literal_unit_array() {
        let document = br#"<script>
const UNIT_DATA = [{"name":"crate]name","version":"1.0.0","target":"","mode":"todo","start":0.12,"duration":1.5}];
globalThis.must_not_run = true;
</script>"#;
        let units = parse_cargo_timing_units("worker", document).unwrap();
        assert_eq!(units.len(), 1);
        assert_eq!(units[0].role, "worker");
        assert_eq!(units[0].name, "crate]name");
        assert_eq!(units[0].start_seconds, "0.12");
        assert_eq!(units[0].duration_seconds, "1.5");
        assert!(
            parse_cargo_timing_units("worker", b"const UNIT_DATA = [process.exit()];").is_err()
        );
        assert!(parse_cargo_timing_units("worker", b"const UNIT_DATA = [] trailing").is_err());
    }
}
