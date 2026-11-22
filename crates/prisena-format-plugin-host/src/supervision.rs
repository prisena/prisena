//! Start one Worker process for one described plugin and prove its Hello.
//!
//! The Host spawns `prisena-default-worker --plugin <id>` with three inherited
//! Unix streams, the startup channel and the two gRPC lanes, and one Unix
//! datagram socket, the descriptor lane that carries every local source the
//! Host opens for an Open (ADR-0165). Over the startup channel it sends a
//! [`WorkerStartupRequestV2`] and requires a
//! [`WorkerStartupHelloV2`] with its own build identity and protocol version,
//! the requested plugin and provider, the fresh nonce and epoch, and exactly
//! the operation catalog the binary described at application start (ADR-0155).
//! Nothing is hashed; code signing remains the tool for tamper resistance.

use std::collections::BTreeSet;
use std::ffi::CString;
use std::fmt;
use std::fs::File;
use std::io::{self, PipeWriter, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{UnixDatagram, UnixStream};
use std::path::Path;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::{
    BUILD_ID, MAX_STARTUP_FRAME_BYTES, STARTUP_HELLO_TIMEOUT_MILLIS,
    STARTUP_SHUTDOWN_TIMEOUT_MILLIS, StartupAdmissionDiagnosticCode, WORKER_PROTOCOL_VERSION,
    WorkerStartupHelloV2, WorkerStartupRequestV2, WorkerStartupShutdownV1, WorkerStartupStoppedV1,
    managed_operation_protocol_policy_v1, worker_memory::WorkerMemoryCeilingV1,
};

use crate::description::{BuildMismatch, DescribedPlugin};
use crate::memory_ceiling::MemoryCeiling;
use crate::scratch_directory::ScratchDirectory;
#[cfg(test)]
use crate::worker_log::WorkerLogEvent;
use crate::worker_log::{WorkerExit, WorkerLog};
use crate::{WorkerConnection, WorkerConnectionConfig, WorkerConnectionError};

static NEXT_PROCESS_EPOCH: AtomicU64 = AtomicU64::new(1);
static NEXT_CONNECTION_EPOCH: AtomicU64 = AtomicU64::new(1);
const NONCE_BYTES: usize = 32;
const CHILD_CONTROL_FD: libc::c_int = 198;
const CHILD_OPERATION_CONTROL_FD: libc::c_int = 199;
const CHILD_OPERATION_DATA_FD: libc::c_int = 200;
const CHILD_DESCRIPTOR_LANE_FD: libc::c_int = 201;
const CHILD_DIAGNOSTIC_FD: libc::c_int = 202;
const CHILD_SCRATCH_FD: libc::c_int = 203;
const CHILD_WORKER_LOG_FD: libc::c_int = 204;
const CHILD_WORKER_MEMORY_FD: libc::c_int = 205;

/// Why one start attempt failed: a bounded diagnostic for the capability
/// directory and a human-readable line for the Host's log.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct StartFailure {
    pub code: StartupAdmissionDiagnosticCode,
    pub subject: String,
    pub message: String,
}

impl StartFailure {
    fn new(
        code: StartupAdmissionDiagnosticCode,
        subject: &str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code,
            subject: subject.into(),
            message: message.into(),
        }
    }
}

/// One supervised Worker process whose Hello and both gRPC lanes succeeded.
pub(crate) struct StartedWorker {
    process: ProcessHandle,
    control: UnixStream,
    launch_nonce: String,
    process_epoch: String,
    connection: Arc<WorkerConnection>,
    diagnostic_binding: Option<Arc<crate::streaming_diagnostics::Binding>>,
    memory_ceiling: Option<Arc<MemoryCeiling>>,
}

impl StartedWorker {
    pub(crate) fn process_epoch(&self) -> &str {
        &self.process_epoch
    }

    pub(crate) fn canonicalize_diagnostic_epoch(&self, epoch: &str) {
        if let Some(binding) = &self.diagnostic_binding {
            binding.canonicalize(epoch);
        }
    }
    pub(crate) fn connection(&self) -> Arc<WorkerConnection> {
        Arc::clone(&self.connection)
    }

    pub(crate) fn is_live(&mut self) -> bool {
        self.process.is_running().unwrap_or(false)
            && control_is_idle(&self.control).unwrap_or(false)
            && self.connection.is_live()
    }

    /// Poll only while the supervisor owns this attempt's ProcessHandle.
    pub(crate) fn monitor_live(&mut self) -> bool {
        let Some(memory) = &self.memory_ceiling else {
            return self.is_live();
        };
        // WNOHANG is the only wait here. Reaping also resolves a pending
        // watchdog decision before directory or Job failure classification.
        if !self.process.is_running().unwrap_or(false) {
            return false;
        }
        if memory.watchdog_pending() {
            return true;
        }
        if !self.connection.is_live() || !control_is_idle(&self.control).unwrap_or(false) {
            return false;
        }
        if let Some(pid) = self.process.pid
            && memory.sample_exceeds_trigger(pid)
        {
            if !self.process.is_running().unwrap_or(false) {
                return false;
            }
            memory.request_watchdog_stop(|| self.process.signal_group());
        }
        true
    }

    /// Drain the operation lanes, then send the correlated Shutdown frame and
    /// reap the process within the fixed deadlines. Any failure kills the
    /// process group instead.
    pub(crate) fn shutdown(mut self) -> Result<(), ()> {
        if self
            .memory_ceiling
            .as_ref()
            .is_some_and(|memory| memory.retiring())
        {
            self.abort();
            return Err(());
        }
        let lanes_clean = self
            .connection
            .shutdown_timeout()
            .ok()
            .and_then(|timeout| {
                let connection = Arc::clone(&self.connection);
                let deadline = Instant::now() + timeout;
                let (finished, completion) = std::sync::mpsc::sync_channel(1);
                std::thread::spawn(move || {
                    let _ = finished.send(connection.shutdown_until(deadline));
                });
                completion
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .ok()
            })
            .is_some_and(|outcome| outcome.is_ok());
        let deadline = Instant::now() + Duration::from_millis(STARTUP_SHUTDOWN_TIMEOUT_MILLIS);
        let clean = lanes_clean
            && self
                .begin_shutdown(deadline)
                .and_then(|nonce| self.finish_shutdown(&nonce, deadline))
                .is_ok();
        if clean {
            Ok(())
        } else {
            self.abort();
            Err(())
        }
    }

    fn begin_shutdown(&mut self, deadline: Instant) -> io::Result<String> {
        let shutdown_nonce =
            random_nonce().map_err(|_| io::Error::other("could not create shutdown nonce"))?;
        let frame = encode_frame(&WorkerStartupShutdownV1 {
            launch_nonce: self.launch_nonce.clone(),
            process_epoch: self.process_epoch.clone(),
            shutdown_nonce: shutdown_nonce.clone(),
        })?;
        write_all_until(&mut self.control, &frame, deadline)?;
        Ok(shutdown_nonce)
    }

    fn finish_shutdown(&mut self, shutdown_nonce: &str, deadline: Instant) -> io::Result<()> {
        let stopped: WorkerStartupStoppedV1 = read_json_frame_until(&mut self.control, deadline)?;
        if stopped.launch_nonce != self.launch_nonce
            || stopped.process_epoch != self.process_epoch
            || stopped.shutdown_nonce != shutdown_nonce
            || !stopped.clean
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "uncorrelated worker stop",
            ));
        }
        let _ = self.control.shutdown(std::net::Shutdown::Both);
        let status = self.process.wait_until(deadline)?;
        if exited_successfully(status) && self.process.group_is_empty() {
            self.process.cleanup_scratch()?;
            Ok(())
        } else {
            Err(io::Error::other("worker exited unsuccessfully"))
        }
    }

    fn abort(&mut self) {
        self.connection.abort();
        let _ = self.control.shutdown(std::net::Shutdown::Both);
        self.process.kill_group_and_reap();
    }
}

impl Drop for StartedWorker {
    fn drop(&mut self) {
        self.abort();
    }
}

#[derive(Default)]
pub(crate) struct WorkerLaunchOptions {
    pub(crate) developer_detail: bool,
    pub(crate) delta_memory_ceiling: bool,
    #[cfg(feature = "harness-inherit-stderr")]
    pub(crate) caller_stderr: Option<OwnedFd>,
}

impl WorkerLaunchOptions {
    pub(crate) fn memory_policy(&self, plugin_id: &str) -> Option<WorkerMemoryCeilingV1> {
        (self.delta_memory_ceiling && plugin_id == "delta")
            .then_some(WorkerMemoryCeilingV1::DeltaDevelopment)
    }
}

#[cfg(feature = "harness-inherit-stderr")]
pub(crate) fn blocking_caller_stderr() -> io::Result<OwnedFd> {
    let descriptor = duplicate_spawn_source(libc::STDERR_FILENO)?;
    check_blocking_stderr(descriptor.as_raw_fd())?;
    Ok(descriptor)
}

/// Start `executable --plugin <id>` and require its exact Hello within one
/// shared five-second deadline, then attach both gRPC lanes.
pub(crate) fn start_worker(
    executable: &Path,
    plugin: &DescribedPlugin,
    log: &Arc<WorkerLog>,
    options: &WorkerLaunchOptions,
) -> Result<StartedWorker, StartFailure> {
    let launch = |detail: fmt::Arguments<'_>| {
        StartFailure::new(
            StartupAdmissionDiagnosticCode::WorkerLaunchFailed,
            &plugin.plugin_id,
            format!(
                "could not start format Worker {} for plugin {}: {detail}",
                executable.display(),
                plugin.plugin_id
            ),
        )
    };
    let launch_io = |stage: &str, error: io::Error| {
        let kind = error.kind();
        match error.raw_os_error() {
            Some(code) => launch(format_args!("{stage} ({kind:?}, OS error {code})")),
            None => launch(format_args!("{stage} ({kind:?})")),
        }
    };
    let launch_nonce =
        random_nonce().map_err(|error| launch(format_args!("no randomness ({error})")))?;
    let process_epoch =
        next_process_epoch().map_err(|_| launch(format_args!("epochs exhausted")))?;
    let connection_epoch =
        next_connection_epoch().map_err(|_| launch(format_args!("epochs exhausted")))?;
    let request = WorkerStartupRequestV2 {
        build_id: BUILD_ID.into(),
        protocol_version: WORKER_PROTOCOL_VERSION.into(),
        plugin_id: plugin.plugin_id.clone(),
        launch_nonce: launch_nonce.clone(),
        process_epoch: process_epoch.clone(),
        memory_ceiling: options.memory_policy(&plugin.plugin_id),
    };
    let scratch =
        ScratchDirectory::create().map_err(|error| launch_io("scratch creation", error))?;
    let (memory_ceiling, child_memory) = match request.memory_ceiling {
        Some(policy) => {
            let (memory, file) = MemoryCeiling::create(policy, &scratch)
                .map_err(|error| launch_io("Worker memory record", error))?;
            let memory = Arc::new(memory);
            log.attach_memory(&memory);
            (Some(memory), Some(file))
        }
        None => (None, None),
    };
    let (control, child_control) =
        UnixStream::pair().map_err(|error| launch_io("startup socket pair", error))?;
    let (operation_control, child_operation_control) =
        UnixStream::pair().map_err(|error| launch_io("operation control socket pair", error))?;
    let (operation_data, child_operation_data) =
        UnixStream::pair().map_err(|error| launch_io("operation data socket pair", error))?;
    let (descriptor_lane, child_descriptor_lane) =
        UnixDatagram::pair().map_err(|error| launch_io("descriptor socket pair", error))?;
    // Optional configuration failure never changes the business launch.
    let diagnostic_pair = prisena_worker_diagnostics::pair().ok();
    let diagnostic_endpoint = diagnostic_pair
        .as_ref()
        .and_then(|(host, _)| host.try_clone().ok())
        .and_then(|host| prisena_worker_diagnostics::Endpoint::host(host).ok());
    control
        .set_nonblocking(true)
        .map_err(|error| launch_io("startup socket configuration", error))?;
    let deadline = Instant::now() + Duration::from_millis(STARTUP_HELLO_TIMEOUT_MILLIS);
    let diagnostic_generation = crate::streaming_diagnostics::bootstrap_generation();
    let mut diagnostic_startup = Vec::with_capacity(2);
    let spawn_start = (diagnostic_generation != 0).then(prisena_worker_diagnostics::monotonic_ns);
    let child_log = log.start_reader();
    let mut process = spawn_worker(
        executable,
        &plugin.plugin_id,
        [
            &child_control,
            &child_operation_control,
            &child_operation_data,
        ],
        &child_descriptor_lane,
        scratch,
        OptionalDescriptors {
            diagnostics: diagnostic_pair
                .as_ref()
                .filter(|_| diagnostic_endpoint.is_some())
                .map(|(_, child)| (child, diagnostic_generation)),
            log: child_log.as_ref(),
            memory: child_memory.as_ref(),
            #[cfg(feature = "harness-inherit-stderr")]
            caller_stderr: options.caller_stderr.as_ref(),
        },
        connection_epoch,
    )
    .map_err(|error| launch(format_args!("{error}")))?;
    process.log = Some(Arc::clone(log));
    if let Some(start) = spawn_start {
        diagnostic_startup.push((
            crate::streaming_diagnostics::NativeStartupStage::PosixSpawn,
            start,
            prisena_worker_diagnostics::monotonic_ns(),
        ));
    }
    drop((
        child_control,
        child_operation_control,
        child_operation_data,
        child_descriptor_lane,
        child_log,
        child_memory,
    ));
    let mut control = control;
    if let Err(failure) = exchange_hello(&mut control, &request, plugin, deadline) {
        process.kill_group_and_reap();
        return Err(failure);
    }
    if !process.is_running().unwrap_or(false) || !control_is_idle(&control).unwrap_or(false) {
        process.kill_group_and_reap();
        return Err(StartFailure::new(
            StartupAdmissionDiagnosticCode::WorkerProtocolFailure,
            &plugin.plugin_id,
            format!(
                "format Worker for plugin {} exited or wrote extra startup bytes after its Hello",
                plugin.plugin_id
            ),
        ));
    }
    let lanes_start = (diagnostic_generation != 0).then(prisena_worker_diagnostics::monotonic_ns);
    let connection = WorkerConnection::connect_until(
        operation_control,
        operation_data,
        WorkerConnectionConfig {
            operation_contract: plugin.operation_catalog.operation_contract.clone(),
            operation_catalog: plugin.operation_catalog.clone(),
            launch_nonce: launch_nonce.clone(),
            process_epoch: process_epoch.clone(),
            connection_epoch,
            selected_function_ids: plugin.functions.iter().cloned().collect::<BTreeSet<_>>(),
            policy: managed_operation_protocol_policy_v1(),
        },
        options.developer_detail,
        deadline,
    );
    let connection = match connection {
        Ok(connection) => connection,
        Err(error) => {
            process.kill_group_and_reap();
            let code = if error == WorkerConnectionError::HandshakeTimeout {
                StartupAdmissionDiagnosticCode::WorkerHelloTimeout
            } else {
                StartupAdmissionDiagnosticCode::WorkerProtocolFailure
            };
            return Err(StartFailure::new(
                code,
                &plugin.plugin_id,
                format!(
                    "format Worker for plugin {} did not attach its gRPC lanes ({error:?})",
                    plugin.plugin_id
                ),
            ));
        }
    };
    if let Some(start) = lanes_start {
        diagnostic_startup.push((
            crate::streaming_diagnostics::NativeStartupStage::LaneConnect,
            start,
            prisena_worker_diagnostics::monotonic_ns(),
        ));
    }
    drop(diagnostic_pair);
    connection.attach_descriptor_lane(descriptor_lane);
    connection.attach_development_log(log);
    if let Some(memory) = &memory_ceiling {
        connection.attach_memory(memory);
    }
    let diagnostic_binding = diagnostic_endpoint.and_then(|endpoint| {
        let binding = crate::streaming_diagnostics::register(
            &endpoint,
            &plugin.provider_id,
            &process_epoch,
            diagnostic_generation,
            diagnostic_startup,
        )?;
        connection.attach_diagnostics(endpoint, binding.clone());
        Some(binding)
    });
    Ok(StartedWorker {
        process,
        control,
        launch_nonce,
        process_epoch,
        connection: Arc::new(connection),
        diagnostic_binding,
        memory_ceiling,
    })
}

/// Send the startup request and admit the Worker's Hello.
fn exchange_hello(
    control: &mut UnixStream,
    request: &WorkerStartupRequestV2,
    plugin: &DescribedPlugin,
    deadline: Instant,
) -> Result<(), StartFailure> {
    let transport = |error: io::Error| {
        let (code, detail) = if error.kind() == io::ErrorKind::TimedOut {
            (
                StartupAdmissionDiagnosticCode::WorkerHelloTimeout,
                format!("no Hello within {STARTUP_HELLO_TIMEOUT_MILLIS} ms"),
            )
        } else {
            (
                StartupAdmissionDiagnosticCode::WorkerProtocolFailure,
                format!("unreadable Hello ({error})"),
            )
        };
        StartFailure::new(
            code,
            &plugin.plugin_id,
            format!("format Worker for plugin {}: {detail}", plugin.plugin_id),
        )
    };
    let frame = encode_frame(request).map_err(transport)?;
    write_all_until(control, &frame, deadline).map_err(transport)?;
    let hello: WorkerStartupHelloV2 =
        read_json_frame_until(control, deadline).map_err(transport)?;
    check_hello(&hello, request, plugin)
}

/// The Host requires its own build identity and protocol, the requested
/// plugin and provider, the fresh nonce and epoch, and the operation
/// catalog and private payload schema admitted from `--describe`.
pub(crate) fn check_hello(
    hello: &WorkerStartupHelloV2,
    request: &WorkerStartupRequestV2,
    plugin: &DescribedPlugin,
) -> Result<(), StartFailure> {
    let mismatch = |subject: &str, message: String| {
        StartFailure::new(
            StartupAdmissionDiagnosticCode::WorkerIdentityMismatch,
            subject,
            message,
        )
    };
    if hello.build_id != BUILD_ID || hello.protocol_version != WORKER_PROTOCOL_VERSION {
        let build = BuildMismatch::new(&hello.build_id);
        return Err(mismatch(&build.subject(), build.message()));
    }
    if hello.plugin_id != request.plugin_id
        || hello.provider_id != plugin.provider_id
        || hello.launch_nonce != request.launch_nonce
        || hello.process_epoch != request.process_epoch
        || hello.memory_ceiling != request.memory_ceiling
    {
        return Err(mismatch(
            &plugin.plugin_id,
            format!(
                "format Worker answered for another plugin, provider or launch than {}; rebuild the application",
                plugin.plugin_id
            ),
        ));
    }
    if hello.operation_catalog != plugin.operation_catalog {
        return Err(mismatch(
            &plugin.plugin_id,
            format!(
                "format Worker binary changed since it was described (plugin {} now declares another operation catalog); restart the application",
                plugin.plugin_id
            ),
        ));
    }
    if hello.private_payload_schema_sha256.as_ref() != Some(&plugin.private_payload_schema_sha256) {
        return Err(mismatch(
            &plugin.plugin_id,
            format!(
                "format Worker binary changed since it was described (plugin {} now declares another private payload schema); rebuild the application",
                plugin.plugin_id
            ),
        ));
    }
    Ok(())
}

struct ProcessHandle {
    pid: Option<libc::pid_t>,
    process_group: Option<libc::pid_t>,
    scratch: Option<ScratchDirectory>,
    wait_status: Option<libc::c_int>,
    log: Option<Arc<WorkerLog>>,
    host_kill_requested: bool,
}

impl ProcessHandle {
    fn is_running(&mut self) -> io::Result<bool> {
        match self.try_wait()? {
            Some(_) => Ok(false),
            None => Ok(true),
        }
    }

    fn try_wait(&mut self) -> io::Result<Option<libc::c_int>> {
        let Some(pid) = self.pid else {
            return self.wait_status.map(Some).ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "worker exit was not observed")
            });
        };
        if let Some(memory) = self.log.as_ref().and_then(|log| log.memory())
            && memory.watchdog_pending()
        {
            memory.sample_exceeds_trigger(pid);
        }
        let mut status = 0;
        loop {
            let result = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
            if result == pid {
                self.observe_exit(status);
                return Ok(Some(status));
            }
            if result == 0 {
                return Ok(None);
            }
            if result < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                if error.raw_os_error() == Some(libc::ECHILD) {
                    self.pid = None;
                }
                if let Some(memory) = self.log.as_ref().and_then(|log| log.memory()) {
                    memory.observe_exit(None);
                }
                return Err(error);
            }
        }
    }

    fn wait_until(&mut self, deadline: Instant) -> io::Result<libc::c_int> {
        loop {
            if let Some(status) = self.try_wait()? {
                return Ok(status);
            }
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "worker did not exit",
                ));
            };
            std::thread::sleep(remaining.min(Duration::from_millis(5)));
        }
    }

    fn signal_group(&mut self) -> bool {
        let requested = self
            .process_group
            .is_some_and(|group| (unsafe { libc::kill(-group, libc::SIGKILL) }) == 0);
        self.host_kill_requested |= self.pid.is_some() && requested;
        requested
    }

    fn kill_group_and_reap(&mut self) {
        if let Some(pid) = self.pid {
            if let Some(memory) = self.log.as_ref().and_then(|log| log.memory())
                && memory.retiring()
            {
                memory.sample_exceeds_trigger(pid);
            }
            // Prefer an exit already observable before the cleanup signal.
            let _ = self.try_wait();
        }
        self.signal_group();
        if let Some(pid) = self.pid {
            let mut status = 0;
            if let Some(memory) = self.log.as_ref().and_then(|log| log.memory())
                && memory.retiring()
            {
                memory.sample_exceeds_trigger(pid);
            }
            loop {
                let result = unsafe { libc::waitpid(pid, &mut status, 0) };
                if result == pid {
                    self.observe_exit(status);
                    break;
                }
                if result < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD) {
                    self.pid = None;
                    break;
                }
                if result < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                    break;
                }
            }
        }
        if let Some(memory) = self.log.as_ref().and_then(|log| log.memory()) {
            memory.observe_exit(None);
        }
        if let Err(error) = self.cleanup_scratch() {
            eprintln!("prisena format worker: reaped scratch cleanup incomplete ({error})");
        }
    }

    fn observe_exit(&mut self, status: libc::c_int) {
        self.pid = None;
        self.wait_status = Some(status);
        if let Some(log) = &self.log {
            let exit = WorkerExit::from_wait_status(status);
            if let Some(memory) = log.memory() {
                memory.observe_exit(exit);
            }
            if let Some(exit) = exit {
                log.observe_exit(exit, self.host_kill_requested);
            }
        }
    }

    fn cleanup_scratch(&mut self) -> io::Result<()> {
        if self.pid.is_some() || !self.group_is_empty() {
            return Err(io::Error::other("Worker group termination is unproved"));
        }
        if let Some(scratch) = &mut self.scratch {
            scratch.permit_after_reap();
            scratch.cleanup()?;
        }
        self.scratch = None;
        Ok(())
    }

    fn group_is_empty(&mut self) -> bool {
        let Some(process_group) = self.process_group else {
            return true;
        };
        if unsafe { libc::kill(-process_group, 0) } < 0
            && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
        {
            self.process_group = None;
            true
        } else {
            false
        }
    }
}

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        self.kill_group_and_reap();
        if let Some(log) = &self.log {
            log.end();
        }
    }
}

fn exited_successfully(status: libc::c_int) -> bool {
    libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0
}

struct SpawnFileActions {
    value: libc::posix_spawn_file_actions_t,
}

impl SpawnFileActions {
    fn new() -> io::Result<Self> {
        let mut value = std::mem::MaybeUninit::uninit();
        spawn_result(unsafe { libc::posix_spawn_file_actions_init(value.as_mut_ptr()) })?;
        Ok(Self {
            value: unsafe { value.assume_init() },
        })
    }

    fn inherit(&mut self, source: libc::c_int, target: libc::c_int) -> io::Result<()> {
        spawn_result(unsafe {
            libc::posix_spawn_file_actions_adddup2(&mut self.value, source, target)
        })?;
        spawn_result(unsafe { libc::posix_spawn_file_actions_addclose(&mut self.value, source) })
    }
}

impl Drop for SpawnFileActions {
    fn drop(&mut self) {
        unsafe { libc::posix_spawn_file_actions_destroy(&mut self.value) };
    }
}

struct SpawnAttributes {
    value: libc::posix_spawnattr_t,
}

impl SpawnAttributes {
    fn new() -> io::Result<Self> {
        let mut value = std::mem::MaybeUninit::uninit();
        spawn_result(unsafe { libc::posix_spawnattr_init(value.as_mut_ptr()) })?;
        Ok(Self {
            value: unsafe { value.assume_init() },
        })
    }
}

impl Drop for SpawnAttributes {
    fn drop(&mut self) {
        unsafe { libc::posix_spawnattr_destroy(&mut self.value) };
    }
}

#[derive(Clone, Copy, Default)]
struct OptionalDescriptors<'a> {
    diagnostics: Option<(&'a UnixDatagram, u64)>,
    log: Option<&'a PipeWriter>,
    memory: Option<&'a File>,
    #[cfg(feature = "harness-inherit-stderr")]
    caller_stderr: Option<&'a OwnedFd>,
}

/// Spawn a plugin in its own process group with an empty environment, `/` as
/// working directory and `/dev/null` as the default for standard streams.
/// Give it the mandatory Host-owned lanes and scratch directory at fixed
/// descriptors.
fn spawn_worker(
    path: &Path,
    plugin_id: &str,
    child_streams: [&UnixStream; 3],
    child_descriptor_lane: &UnixDatagram,
    mut scratch: ScratchDirectory,
    optional: OptionalDescriptors<'_>,
    connection_epoch: u64,
) -> io::Result<ProcessHandle> {
    let [child_control, child_operation_control, child_operation_data] = child_streams;
    // All sources live above every fixed target before actions overwrite any FD.
    // Otherwise a parent source in that range can alias another child lane.
    let sources = [
        child_control.as_raw_fd(),
        child_operation_control.as_raw_fd(),
        child_operation_data.as_raw_fd(),
        child_descriptor_lane.as_raw_fd(),
        scratch.descriptor().as_raw_fd(),
    ]
    .map(duplicate_spawn_source);
    let sources = sources.into_iter().collect::<io::Result<Vec<_>>>()?;
    let diagnostic_generation = optional.diagnostics.map_or(0, |(_, generation)| generation);
    let diagnostic_source = optional
        .diagnostics
        .and_then(|(socket, _)| duplicate_spawn_source(socket.as_raw_fd()).ok());
    let log_source = optional
        .log
        .and_then(|pipe| duplicate_spawn_source(pipe.as_raw_fd()).ok());
    let memory_source = optional
        .memory
        .map(|file| duplicate_spawn_source(file.as_raw_fd()))
        .transpose()?;
    let executable = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "worker path contains NUL"))?;
    let mut arguments = [
        CString::new("--plugin"),
        CString::new(plugin_id),
        CString::new("--startup-fd"),
        CString::new(CHILD_CONTROL_FD.to_string()),
        CString::new("--operation-control-fd"),
        CString::new(CHILD_OPERATION_CONTROL_FD.to_string()),
        CString::new("--operation-data-fd"),
        CString::new(CHILD_OPERATION_DATA_FD.to_string()),
        CString::new("--descriptor-fd"),
        CString::new(CHILD_DESCRIPTOR_LANE_FD.to_string()),
        CString::new("--connection-epoch"),
        CString::new(connection_epoch.to_string()),
        CString::new("--scratch-fd"),
        CString::new(CHILD_SCRATCH_FD.to_string()),
        CString::new("--scratch-path"),
        CString::new(scratch.path().as_os_str().as_bytes()),
    ]
    .into_iter()
    .collect::<Vec<_>>();
    if diagnostic_source.is_some() {
        arguments.extend([
            CString::new("--diagnostic-fd"),
            CString::new(CHILD_DIAGNOSTIC_FD.to_string()),
            CString::new("--diagnostic-generation"),
            CString::new(diagnostic_generation.to_string()),
        ]);
    }
    if log_source.is_some() {
        arguments.extend([
            CString::new("--worker-log-fd"),
            CString::new(CHILD_WORKER_LOG_FD.to_string()),
        ]);
    }
    if memory_source.is_some() {
        arguments.extend([
            CString::new("--worker-memory-fd"),
            CString::new(CHILD_WORKER_MEMORY_FD.to_string()),
        ]);
    }
    let arguments = arguments
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "argument contains NUL"))?;
    let dev_null = CString::new("/dev/null").expect("static path has no NUL");
    let root_directory = CString::new("/").expect("static path has no NUL");
    let mut actions = SpawnFileActions::new()?;
    for (fd, flags) in [
        (libc::STDIN_FILENO, libc::O_RDONLY),
        (libc::STDOUT_FILENO, libc::O_WRONLY),
        (libc::STDERR_FILENO, libc::O_WRONLY),
    ] {
        #[cfg(feature = "harness-inherit-stderr")]
        if fd == libc::STDERR_FILENO
            && let Some(stderr) = optional.caller_stderr
        {
            check_blocking_stderr(stderr.as_raw_fd())?;
            actions.inherit(stderr.as_raw_fd(), fd)?;
            continue;
        }
        spawn_result(unsafe {
            libc::posix_spawn_file_actions_addopen(
                &mut actions.value,
                fd,
                dev_null.as_ptr(),
                flags,
                0,
            )
        })?;
    }
    for (socket, target) in [
        (sources[0].as_raw_fd(), CHILD_CONTROL_FD),
        (sources[1].as_raw_fd(), CHILD_OPERATION_CONTROL_FD),
        (sources[2].as_raw_fd(), CHILD_OPERATION_DATA_FD),
        (sources[3].as_raw_fd(), CHILD_DESCRIPTOR_LANE_FD),
        (sources[4].as_raw_fd(), CHILD_SCRATCH_FD),
    ] {
        actions.inherit(socket, target)?;
    }
    if let Some(source) = &memory_source {
        actions.inherit(source.as_raw_fd(), CHILD_WORKER_MEMORY_FD)?;
    }
    for (source, target, fallback) in [
        (
            diagnostic_source.as_ref(),
            CHILD_DIAGNOSTIC_FD,
            OptionalDescriptors {
                diagnostics: None,
                ..optional
            },
        ),
        (
            log_source.as_ref(),
            CHILD_WORKER_LOG_FD,
            OptionalDescriptors {
                log: None,
                ..optional
            },
        ),
    ] {
        if let Some(source) = source
            && actions.inherit(source.as_raw_fd(), target).is_err()
        {
            // Rebuild the actions without the failed optional lane.
            return spawn_worker(
                path,
                plugin_id,
                child_streams,
                child_descriptor_lane,
                scratch,
                fallback,
                connection_epoch,
            );
        }
    }
    spawn_result(unsafe {
        posix_spawn_file_actions_addchdir_np(&mut actions.value, root_directory.as_ptr())
    })?;

    let mut attributes = SpawnAttributes::new()?;
    let flags = spawn_attribute_flags();
    spawn_result(unsafe { libc::posix_spawnattr_setflags(&mut attributes.value, flags) })?;
    spawn_result(unsafe { libc::posix_spawnattr_setpgroup(&mut attributes.value, 0) })?;

    let mut argv = std::iter::once(executable.as_ptr().cast_mut())
        .chain(
            arguments
                .iter()
                .map(|argument| argument.as_ptr().cast_mut()),
        )
        .chain(std::iter::once(ptr::null_mut()))
        .collect::<Vec<_>>();
    let mut envp = [ptr::null_mut::<libc::c_char>()];
    let mut pid = 0;
    spawn_result(unsafe {
        libc::posix_spawn(
            &mut pid,
            executable.as_ptr(),
            &actions.value,
            &attributes.value,
            argv.as_mut_ptr(),
            envp.as_mut_ptr(),
        )
    })?;
    scratch.defer_until_reaped();
    Ok(ProcessHandle {
        pid: Some(pid),
        process_group: Some(pid),
        scratch: Some(scratch),
        wait_status: None,
        log: None,
        host_kill_requested: false,
    })
}

fn duplicate_spawn_source(fd: libc::c_int) -> io::Result<OwnedFd> {
    let fd = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, CHILD_WORKER_MEMORY_FD + 1) };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        // SAFETY: fcntl returned a new owned descriptor.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}

#[cfg(feature = "harness-inherit-stderr")]
fn check_blocking_stderr(fd: libc::c_int) -> io::Result<()> {
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 {
        return Err(io::Error::last_os_error());
    }
    if flags & libc::O_NONBLOCK != 0
        || !matches!(flags & libc::O_ACCMODE, libc::O_WRONLY | libc::O_RDWR)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Worker stderr requires a writable, blocking caller descriptor",
        ));
    }
    Ok(())
}

fn spawn_attribute_flags() -> libc::c_short {
    // CLOEXEC_DEFAULT is an Apple extension and is the shipping macOS path.
    // Other Unix targets only build the host for workspace checks and unit
    // tests; they rely on Rust-owned descriptors already carrying FD_CLOEXEC.
    #[cfg(target_vendor = "apple")]
    let flags = libc::POSIX_SPAWN_CLOEXEC_DEFAULT | libc::POSIX_SPAWN_SETPGROUP;
    #[cfg(not(target_vendor = "apple"))]
    let flags = libc::POSIX_SPAWN_SETPGROUP;
    flags as libc::c_short
}

unsafe extern "C" {
    fn posix_spawn_file_actions_addchdir_np(
        actions: *mut libc::posix_spawn_file_actions_t,
        path: *const libc::c_char,
    ) -> libc::c_int;
}

fn spawn_result(result: libc::c_int) -> io::Result<()> {
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result))
    }
}

fn read_json_frame_until<T: serde::de::DeserializeOwned>(
    stream: &mut UnixStream,
    deadline: Instant,
) -> io::Result<T> {
    let mut header = [0u8; 4];
    read_exact_until(stream, &mut header, deadline)?;
    let length = u32::from_be_bytes(header) as usize;
    if length == 0 || length > MAX_STARTUP_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid startup frame length",
        ));
    }
    let mut payload = vec![0; length];
    read_exact_until(stream, &mut payload, deadline)?;
    serde_json::from_slice(&payload).map_err(|error| invalid_startup_message(&error))
}

fn encode_frame(value: &impl serde::Serialize) -> io::Result<Vec<u8>> {
    let payload = serde_json::to_vec(value).map_err(|error| invalid_startup_message(&error))?;
    if payload.is_empty() || payload.len() > MAX_STARTUP_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "startup frame too large",
        ));
    }
    let length = u32::try_from(payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "startup frame too large"))?;
    let mut frame = Vec::with_capacity(4 + payload.len());
    frame.extend_from_slice(&length.to_be_bytes());
    frame.extend_from_slice(&payload);
    Ok(frame)
}

fn invalid_startup_message(error: &serde_json::Error) -> io::Error {
    use serde_json::error::Category;

    let message = match error.classify() {
        Category::Io => "invalid startup message (JSON I/O)",
        Category::Syntax => "invalid startup message (JSON syntax)",
        Category::Data => "invalid startup message (schema mismatch)",
        Category::Eof => "invalid startup message (incomplete JSON)",
    };
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn read_exact_until(
    stream: &mut UnixStream,
    buffer: &mut [u8],
    deadline: Instant,
) -> io::Result<()> {
    let mut offset = 0usize;
    while offset < buffer.len() {
        match stream.read(&mut buffer[offset..]) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "worker closed",
                ));
            }
            Ok(read) => offset += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                poll_until(stream.as_raw_fd(), libc::POLLIN, deadline)?;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn write_all_until(stream: &mut UnixStream, buffer: &[u8], deadline: Instant) -> io::Result<()> {
    let mut offset = 0usize;
    while offset < buffer.len() {
        match stream.write(&buffer[offset..]) {
            Ok(0) => return Err(io::Error::new(io::ErrorKind::WriteZero, "worker closed")),
            Ok(written) => offset += written,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                poll_until(stream.as_raw_fd(), libc::POLLOUT, deadline)?;
            }
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn poll_until(fd: libc::c_int, events: libc::c_short, deadline: Instant) -> io::Result<()> {
    loop {
        let timeout = poll_timeout(deadline)?;
        let mut descriptor = libc::pollfd {
            fd,
            events,
            revents: 0,
        };
        let result = unsafe { libc::poll(&mut descriptor, 1, timeout) };
        if result > 0 {
            if descriptor.revents & libc::POLLNVAL != 0 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "invalid worker fd",
                ));
            }
            if descriptor.revents & (events | libc::POLLHUP | libc::POLLERR) != 0 {
                return Ok(());
            }
            continue;
        }
        if result == 0 {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "worker deadline"));
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

fn poll_timeout(deadline: Instant) -> io::Result<libc::c_int> {
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "worker deadline"))?;
    let millis = remaining.as_millis();
    let rounded = millis + u128::from(remaining.subsec_nanos() % 1_000_000 != 0);
    Ok(rounded.min(libc::c_int::MAX as u128) as libc::c_int)
}

fn control_is_idle(stream: &UnixStream) -> io::Result<bool> {
    let mut byte = 0u8;
    let result = unsafe {
        libc::recv(
            stream.as_raw_fd(),
            (&mut byte as *mut u8).cast(),
            1,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    if result == 0 {
        return Ok(false);
    }
    if result > 0 {
        return Ok(false);
    }
    let error = io::Error::last_os_error();
    let raw = error.raw_os_error();
    if raw == Some(libc::EAGAIN) || raw == Some(libc::EWOULDBLOCK) {
        Ok(true)
    } else {
        Err(error)
    }
}

fn random_nonce() -> Result<String, getrandom::Error> {
    let mut bytes = [0u8; NONCE_BYTES];
    getrandom::fill(&mut bytes)?;
    Ok(hex(&bytes))
}

fn next_process_epoch() -> Result<String, ()> {
    let value = NEXT_PROCESS_EPOCH
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
            value.checked_add(1)
        })
        .map_err(|_| ())?;
    Ok(format!("epoch-{value}"))
}

fn next_connection_epoch() -> Result<u64, ()> {
    NEXT_CONNECTION_EPOCH
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
            value.checked_add(1)
        })
        .map_err(|_| ())
}

fn hex(bytes: &[u8]) -> String {
    let mut value = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        write!(&mut value, "{byte:02x}").expect("writing to String cannot fail");
    }
    value
}

#[cfg(test)]
mod tests {
    use prisena_format_plugin_contract::{
        MAX_ID_BYTES, MAX_OPERATION_CATALOG_BYTES, MAX_PROCESS_EPOCH_BYTES,
    };

    use super::*;
    use crate::description::tests::described_plugin;

    fn request(plugin: &DescribedPlugin) -> WorkerStartupRequestV2 {
        WorkerStartupRequestV2 {
            build_id: BUILD_ID.into(),
            protocol_version: WORKER_PROTOCOL_VERSION.into(),
            plugin_id: plugin.plugin_id.clone(),
            launch_nonce: "e".repeat(64),
            process_epoch: "epoch-7".into(),
            memory_ceiling: None,
        }
    }

    fn hello(plugin: &DescribedPlugin, request: &WorkerStartupRequestV2) -> WorkerStartupHelloV2 {
        WorkerStartupHelloV2 {
            build_id: BUILD_ID.into(),
            protocol_version: WORKER_PROTOCOL_VERSION.into(),
            plugin_id: plugin.plugin_id.clone(),
            provider_id: plugin.provider_id.clone(),
            operation_catalog: plugin.operation_catalog.clone(),
            private_payload_schema_sha256: Some(plugin.private_payload_schema_sha256.clone()),
            launch_nonce: request.launch_nonce.clone(),
            process_epoch: request.process_epoch.clone(),
            memory_ceiling: None,
        }
    }

    #[test]
    fn nonce_is_random_shaped_and_epochs_are_monotonic() {
        let first_nonce = random_nonce().unwrap();
        let second_nonce = random_nonce().unwrap();
        assert_eq!(first_nonce.len(), NONCE_BYTES * 2);
        assert_ne!(first_nonce, second_nonce);
        let first = next_process_epoch().unwrap();
        let second = next_process_epoch().unwrap();
        let parse = |value: &str| {
            value
                .strip_prefix("epoch-")
                .unwrap()
                .parse::<u64>()
                .unwrap()
        };
        assert!(parse(&second) > parse(&first));
    }

    #[test]
    fn framing_rejects_zero_and_oversized_lengths() {
        let (mut reader, mut writer) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        writer.write_all(&0u32.to_be_bytes()).unwrap();
        assert!(
            read_json_frame_until::<serde_json::Value>(
                &mut reader,
                Instant::now() + Duration::from_secs(1)
            )
            .is_err()
        );

        let (mut reader, mut writer) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        writer
            .write_all(&((MAX_STARTUP_FRAME_BYTES as u32) + 1).to_be_bytes())
            .unwrap();
        assert!(
            read_json_frame_until::<serde_json::Value>(
                &mut reader,
                Instant::now() + Duration::from_secs(1)
            )
            .is_err()
        );
    }

    #[test]
    fn startup_frames_classify_json_without_exposing_the_peer_value() {
        for (payload, expected) in [
            (&b"@"[..], "invalid startup message (JSON syntax)"),
            (
                &br#""private peer value""#[..],
                "invalid startup message (schema mismatch)",
            ),
            (&b" "[..], "invalid startup message (incomplete JSON)"),
        ] {
            let (mut reader, mut writer) = UnixStream::pair().unwrap();
            reader.set_nonblocking(true).unwrap();
            writer
                .write_all(&(payload.len() as u32).to_be_bytes())
                .unwrap();
            writer.write_all(payload).unwrap();
            let error =
                read_json_frame_until::<u32>(&mut reader, Instant::now() + Duration::from_secs(1))
                    .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
            assert_eq!(error.to_string(), expected);
        }
    }

    #[test]
    fn a_maximal_hello_fits_one_startup_frame() {
        let plugin = described_plugin("parquet");
        let request = request(&plugin);
        let mut hello = hello(&plugin, &request);
        hello.plugin_id = "p".repeat(MAX_ID_BYTES);
        hello.provider_id = "q".repeat(MAX_ID_BYTES);
        hello.process_epoch = "e".repeat(MAX_PROCESS_EPOCH_BYTES);
        let catalog = serde_json::to_vec(&hello.operation_catalog).unwrap().len();
        let overhead = encode_frame(&hello).unwrap().len() - catalog;
        assert!(overhead + MAX_OPERATION_CATALOG_BYTES as usize <= MAX_STARTUP_FRAME_BYTES + 4);
    }

    #[test]
    fn hello_from_another_build_is_refused_with_both_identities() {
        let plugin = described_plugin("parquet");
        let request = request(&plugin);
        let mut stale = hello(&plugin, &request);
        stale.build_id = "0123456789abcdef".into();
        stale.private_payload_schema_sha256 = None;
        let failure = check_hello(&stale, &request, &plugin).unwrap_err();
        assert_eq!(
            failure.code,
            StartupAdmissionDiagnosticCode::WorkerIdentityMismatch
        );
        assert_eq!(
            failure.subject,
            format!("worker-0123456789abcdef-host-{BUILD_ID}")
        );
        assert_eq!(
            failure.message,
            format!(
                "Worker binary is from another build (worker 0123456789abcdef, host {BUILD_ID}); rebuild the application"
            )
        );

        let mut protocol = hello(&plugin, &request);
        protocol.protocol_version = "prisena-worker-protocol-v0".into();
        assert_eq!(
            check_hello(&protocol, &request, &plugin).unwrap_err().code,
            StartupAdmissionDiagnosticCode::WorkerIdentityMismatch
        );
        // An unusable identity is never echoed into the bounded subject.
        let mut garbage = hello(&plugin, &request);
        garbage.build_id = "../../etc".into();
        assert_eq!(
            check_hello(&garbage, &request, &plugin)
                .unwrap_err()
                .subject,
            format!("worker-unknown-host-{BUILD_ID}")
        );
    }

    #[test]
    fn hello_must_name_the_plugin_launch_and_described_catalog() {
        let plugin = described_plugin("parquet");
        let request = request(&plugin);
        check_hello(&hello(&plugin, &request), &request, &plugin).unwrap();
        let mutations: [fn(&mut WorkerStartupHelloV2); 5] = [
            |hello| hello.plugin_id = "parquet-second".into(),
            |hello| hello.provider_id = "prisena.plugin.other.v1".into(),
            |hello| hello.launch_nonce = "f".repeat(64),
            |hello| hello.process_epoch = "epoch-8".into(),
            |hello| {
                hello.operation_catalog.operations.pop();
            },
        ];
        for mutate in mutations {
            let mut changed = hello(&plugin, &request);
            mutate(&mut changed);
            let failure = check_hello(&changed, &request, &plugin).unwrap_err();
            assert_eq!(
                failure.code,
                StartupAdmissionDiagnosticCode::WorkerIdentityMismatch
            );
            assert!(failure.message.contains("parquet"));
        }
    }

    #[test]
    fn hello_must_match_the_described_private_payload_schema() {
        let plugin = described_plugin("parquet");
        let request = request(&plugin);
        let mut changed = hello(&plugin, &request);
        for digest in [
            None,
            Some(prisena_format_plugin_contract::Sha256Digest("b".repeat(64))),
        ] {
            changed.private_payload_schema_sha256 = digest;
            let failure = check_hello(&changed, &request, &plugin).unwrap_err();
            assert_eq!(
                failure.code,
                StartupAdmissionDiagnosticCode::WorkerIdentityMismatch
            );
            assert_eq!(failure.subject, "parquet");
            assert!(failure.message.contains("private payload schema"));
        }
    }

    #[test]
    fn startup_exchange_reads_a_real_frame_and_refuses_a_stale_worker() {
        let plugin = described_plugin("parquet");
        let request = request(&plugin);
        let (mut host, mut worker) = UnixStream::pair().unwrap();
        host.set_nonblocking(true).unwrap();
        let mut stale = hello(&plugin, &request);
        stale.build_id = "fedcba9876543210".into();
        let peer = std::thread::spawn(move || {
            let mut header = [0u8; 4];
            worker.read_exact(&mut header).unwrap();
            let mut body = vec![0; u32::from_be_bytes(header) as usize];
            worker.read_exact(&mut body).unwrap();
            let received: WorkerStartupRequestV2 = serde_json::from_slice(&body).unwrap();
            assert_eq!(received.build_id, BUILD_ID);
            worker.write_all(&encode_frame(&stale).unwrap()).unwrap();
        });
        let failure = exchange_hello(
            &mut host,
            &request,
            &plugin,
            Instant::now() + Duration::from_secs(5),
        )
        .unwrap_err();
        peer.join().unwrap();
        assert_eq!(
            failure.subject,
            format!("worker-fedcba9876543210-host-{BUILD_ID}")
        );

        let (mut host, _silent) = UnixStream::pair().unwrap();
        host.set_nonblocking(true).unwrap();
        assert_eq!(
            exchange_hello(
                &mut host,
                &request,
                &plugin,
                Instant::now() + Duration::from_millis(50)
            )
            .unwrap_err()
            .code,
            StartupAdmissionDiagnosticCode::WorkerHelloTimeout
        );
    }

    #[test]
    #[cfg(feature = "harness-inherit-stderr")]
    fn caller_stderr_must_be_writable_and_blocking() {
        let (reader, writer) = std::io::pipe().unwrap();
        assert_eq!(
            check_blocking_stderr(reader.as_raw_fd())
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        let fd = writer.as_raw_fd();
        check_blocking_stderr(fd).unwrap();

        let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
        assert!(flags >= 0);
        assert_eq!(
            unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) },
            0
        );
        assert_eq!(
            check_blocking_stderr(fd).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_ne!(
            unsafe { libc::fcntl(fd, libc::F_GETFL) } & libc::O_NONBLOCK,
            0
        );
    }

    #[test]
    fn a_missing_executable_is_a_retryable_launch_failure_naming_the_path() {
        let tree = tempfile::tempdir().unwrap();
        let executable = tree.path().join("prisena-default-worker");
        let log = Arc::new(WorkerLog::new(1));
        let Err(failure) = start_worker(
            &executable,
            &described_plugin("parquet"),
            &log,
            &WorkerLaunchOptions::default(),
        ) else {
            panic!("a missing executable cannot start");
        };
        assert_eq!(
            failure.code,
            StartupAdmissionDiagnosticCode::WorkerLaunchFailed
        );
        assert!(failure.message.contains(&executable.display().to_string()));
    }

    #[test]
    #[ignore = "subprocess fixture invoked by scratch lifetime unit tests"]
    fn scratch_lifecycle_child() {
        let Some(path) = std::env::var_os("PRISENA_SCRATCH_LIFECYCLE_PATH") else {
            return;
        };
        let path = std::path::PathBuf::from(path);
        std::fs::create_dir(path.join("nested")).unwrap();
        std::fs::write(path.join("nested/private-data"), b"scratch payload").unwrap();
        std::fs::write(path.join("ready"), b"ready").unwrap();
        if std::env::var_os("PRISENA_SCRATCH_LIFECYCLE_WAIT").is_some() {
            loop {
                std::thread::park();
            }
        }
    }

    fn scratch_child(mut scratch: ScratchDirectory, wait: bool) -> ProcessHandle {
        use std::os::unix::process::CommandExt;

        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--ignored",
                "--exact",
                "supervision::tests::scratch_lifecycle_child",
                "--nocapture",
            ])
            .env("PRISENA_SCRATCH_LIFECYCLE_PATH", scratch.path())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .process_group(0);
        if wait {
            command.env("PRISENA_SCRATCH_LIFECYCLE_WAIT", "1");
        }
        let child = command.spawn().unwrap();
        let pid = child.id() as libc::pid_t;
        // ProcessHandle is the sole waitpid/termination owner from here.
        drop(child);
        scratch.defer_until_reaped();
        ProcessHandle {
            pid: Some(pid),
            process_group: Some(pid),
            scratch: Some(scratch),
            wait_status: None,
            log: None,
            host_kill_requested: false,
        }
    }

    #[test]
    fn host_removes_scratch_after_normal_exit_and_after_sigkill() {
        for wait in [false, true] {
            let scratch = ScratchDirectory::create().unwrap();
            let path = scratch.path().to_owned();
            let mut process = scratch_child(scratch, wait);
            let deadline = Instant::now() + Duration::from_secs(5);
            while !path.join("ready").exists() {
                assert!(Instant::now() < deadline, "scratch child did not start");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(process.cleanup_scratch().is_err());
            assert!(path.join("nested/private-data").exists());
            let log = Arc::new(WorkerLog::new(1));
            process.log = Some(Arc::clone(&log));
            if wait {
                process.kill_group_and_reap();
            } else {
                assert!(exited_successfully(process.wait_until(deadline).unwrap()));
                process.cleanup_scratch().unwrap();
            }
            assert!(!path.exists());
            assert!(process.scratch.is_none());
            let exited = process.try_wait().unwrap().unwrap();
            assert_eq!(process.try_wait().unwrap(), Some(exited));
            assert_eq!(log.snapshot().records.len(), 1);
            assert_eq!(
                log.snapshot().records[0].event,
                WorkerLogEvent::Exited {
                    exit: if wait {
                        WorkerExit::Signal(libc::SIGKILL)
                    } else {
                        WorkerExit::Status(0)
                    },
                    host_kill_requested: wait,
                }
            );
        }
    }

    #[test]
    fn failed_spawn_and_exited_startup_leave_no_scratch() {
        for executable in ["/prisena-test-does-not-exist", "/usr/bin/false"] {
            let scratch = ScratchDirectory::create().unwrap();
            let path = scratch.path().to_owned();
            std::fs::write(path.join("private-data"), b"scratch payload").unwrap();
            let (_host, startup) = UnixStream::pair().unwrap();
            let (_host_control, control) = UnixStream::pair().unwrap();
            let (_host_data, data) = UnixStream::pair().unwrap();
            let (_host_descriptors, descriptors) = UnixDatagram::pair().unwrap();
            match spawn_worker(
                Path::new(executable),
                "fixture",
                [&startup, &control, &data],
                &descriptors,
                scratch,
                OptionalDescriptors::default(),
                1,
            ) {
                Ok(mut process) => {
                    assert!(!exited_successfully(
                        process
                            .wait_until(Instant::now() + Duration::from_secs(5))
                            .unwrap()
                    ));
                    process.kill_group_and_reap();
                }
                Err(_) => assert_eq!(executable, "/prisena-test-does-not-exist"),
            }
            assert!(!path.exists());
        }
    }
}
