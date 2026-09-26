use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CString;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::{
    MAX_STARTUP_FRAME_BYTES, STARTUP_HELLO_TIMEOUT_MILLIS, STARTUP_SHUTDOWN_TIMEOUT_MILLIS,
    StartupAdmissionDiagnostic, StartupAdmissionDiagnosticCode, StartupAdmissionEnvelope,
    StartupAdmissionState, WorkerStartupHelloV1, WorkerStartupRequestV1, WorkerStartupShutdownV1,
    WorkerStartupStoppedV1, managed_operation_protocol_policy_v1,
};

use crate::admission::{
    AdmissionOutcome, AdmittedFormat, BlockedInventory, InventoryProvider, PendingWorkerInventory,
    ReadyInventory, admit_inventory,
};
use crate::catalog::HostCatalog;
use crate::diagnostic::diagnostic;
use crate::secure_fs::verify_open_file_stamp;
use crate::{RecognitionOutcome, RecognitionRoot};
use crate::{WorkerConnection, WorkerConnectionConfig};

static NEXT_PROCESS_EPOCH: AtomicU64 = AtomicU64::new(1);
static NEXT_CONNECTION_EPOCH: AtomicU64 = AtomicU64::new(1);
const NONCE_BYTES: usize = 32;
const CHILD_CONTROL_FD: libc::c_int = 198;
const CHILD_OPERATION_CONTROL_FD: libc::c_int = 199;
const CHILD_OPERATION_DATA_FD: libc::c_int = 200;

/// The only public startup terminal. A caller can publish the application
/// after `Ready`; every admission or worker failure is represented by
/// `Blocked` and retains no callable format provider.
pub enum StartupOutcome {
    Ready(StartedInventory),
    Blocked(BlockedInventory),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FunctionRuntimeStatus {
    Available,
    NotSelected,
    WorkerEpochFailed,
    AmbiguousProvider,
}

/// One fully started inventory, whether its selected providers are
/// supervised workers, or a mixture of both.
pub struct StartedInventory {
    inner: Box<StartedInventoryInner>,
}

struct StartedInventoryInner {
    ready: ReadyInventory,
    workers: BTreeMap<String, WorkerProcess>,
}

impl StartedInventory {
    fn new(ready: ReadyInventory, workers: BTreeMap<String, WorkerProcess>) -> Self {
        Self {
            inner: Box::new(StartedInventoryInner { ready, workers }),
        }
    }

    pub fn startup_envelope(&self) -> &StartupAdmissionEnvelope {
        self.inner.ready.startup_envelope()
    }

    pub fn formats(&self) -> impl ExactSizeIterator<Item = &AdmittedFormat> {
        self.inner.ready.formats()
    }

    pub fn format(&self, format_id: &str) -> Option<&AdmittedFormat> {
        self.inner.ready.format(format_id)
    }

    pub fn format_for_provider(
        &self,
        worker_group_id: &str,
        format_id: &str,
    ) -> Option<&AdmittedFormat> {
        self.inner
            .ready
            .format_for_provider(worker_group_id, format_id)
    }

    pub fn recognize_relative(
        &self,
        root: &RecognitionRoot,
        candidate_relative_path: &Path,
    ) -> RecognitionOutcome {
        self.inner
            .ready
            .recognize_relative(root, candidate_relative_path)
    }

    pub fn recognition_catalog(&self) -> crate::RecognitionCatalog {
        self.inner.ready.recognition_catalog()
    }

    pub fn presentation(&self) -> StartupAdmissionState {
        self.inner.ready.presentation()
    }

    pub fn is_function_selected(&self, function_id: &str) -> bool {
        self.inner
            .ready
            .startup_envelope()
            .functions
            .iter()
            .any(|function| {
                function.function_id == function_id
                    && function.decision
                        == prisena_format_plugin_contract::FormatFunctionDecisionKind::Available
            })
    }

    /// Recheck the selected function's worker epoch at an operation boundary.
    /// A crash does not rewrite the immutable selection to NotSelected.
    pub fn function_runtime_status(&mut self, function_id: &str) -> FunctionRuntimeStatus {
        if !self.is_function_selected(function_id) {
            return FunctionRuntimeStatus::NotSelected;
        }
        let mut owners = self
            .inner
            .ready
            .worker_groups()
            .filter(|group| {
                group
                    .selected_function_ids
                    .iter()
                    .any(|id| id == function_id)
            })
            .map(|group| group.worker_group_id.clone());
        let worker_group = owners.next();
        if owners.next().is_some() {
            return FunctionRuntimeStatus::AmbiguousProvider;
        }
        drop(owners);
        match worker_group {
            Some(worker_group_id) => {
                self.function_runtime_status_for_provider(&worker_group_id, function_id)
            }
            None => FunctionRuntimeStatus::NotSelected,
        }
    }

    pub fn function_runtime_status_for_provider(
        &mut self,
        worker_group_id: &str,
        function_id: &str,
    ) -> FunctionRuntimeStatus {
        let selected = self.inner.ready.worker_groups().any(|group| {
            group.worker_group_id == worker_group_id
                && group
                    .selected_function_ids
                    .iter()
                    .any(|id| id == function_id)
        });
        if !selected {
            return FunctionRuntimeStatus::NotSelected;
        }
        match self.inner.workers.get_mut(worker_group_id) {
            Some(worker) => {
                if worker.is_live() {
                    FunctionRuntimeStatus::Available
                } else {
                    FunctionRuntimeStatus::WorkerEpochFailed
                }
            }
            None => FunctionRuntimeStatus::WorkerEpochFailed,
        }
    }

    pub fn worker_epochs_are_live(&mut self) -> bool {
        self.inner.workers.values_mut().all(WorkerProcess::is_live)
    }

    /// Connected operation lanes keyed by their admitted worker group. The
    /// returned Arcs share the exact supervised epoch; callers cannot attach a
    /// replacement process or alter its catalog.
    pub fn worker_connections(&self) -> Vec<(String, Arc<WorkerConnection>)> {
        self.inner
            .workers
            .iter()
            .filter_map(|(worker_group_id, worker)| {
                worker
                    .operation
                    .as_ref()
                    .map(|connection| (worker_group_id.clone(), Arc::clone(connection)))
            })
            .collect()
    }

    pub fn worker_epoch(&self, worker_group_id: &str) -> Option<&str> {
        self.inner
            .workers
            .get(worker_group_id)
            .map(|worker| worker.process_epoch.as_str())
    }

    pub fn shutdown(mut self) -> Result<(), StartupAdmissionDiagnostic> {
        let clean = shutdown_workers(&mut self.inner.workers);
        self.inner.workers.clear();
        if clean {
            Ok(())
        } else {
            Err(diagnostic(
                StartupAdmissionDiagnosticCode::WorkerShutdownFailure,
                "worker",
            ))
        }
    }
}

impl Drop for StartedInventory {
    fn drop(&mut self) {
        for worker in self.inner.workers.values_mut() {
            worker.abort();
        }
    }
}

/// Admit and completely verify the fixed inventory (every package, artifact,
/// declaration and recognizer) without starting any worker. Build-time
/// verification uses it where launching every Worker is a separate lane.
pub fn verify_inventory(
    provider: &impl InventoryProvider,
    catalog: &HostCatalog,
) -> Result<(), BlockedInventory> {
    match admit_inventory(provider, catalog) {
        AdmissionOutcome::Ready(_) | AdmissionOutcome::PendingWorkers(_) => Ok(()),
        AdmissionOutcome::Blocked(blocked) => Err(blocked),
    }
}

/// Admit the fixed inventory and start every selected worker as one cohort.
/// There is deliberately no embedded fallback after a selected worker fails.
pub fn start_inventory(provider: &impl InventoryProvider, catalog: &HostCatalog) -> StartupOutcome {
    start_inventory_inner(provider, catalog, false)
}

/// Admit, start and attach the operation sockets for every worker package.
/// Worker packages without the verified operation-catalog artifact block the
/// entire selected cohort before application publication.
pub fn start_inventory_with_operations(
    provider: &impl InventoryProvider,
    catalog: &HostCatalog,
) -> StartupOutcome {
    start_inventory_inner(provider, catalog, true)
}

fn start_inventory_inner(
    provider: &impl InventoryProvider,
    catalog: &HostCatalog,
    attach_operations: bool,
) -> StartupOutcome {
    match admit_inventory(provider, catalog) {
        AdmissionOutcome::Ready(ready) => {
            StartupOutcome::Ready(StartedInventory::new(ready, BTreeMap::new()))
        }
        AdmissionOutcome::PendingWorkers(pending) => {
            match supervise_pending_workers(pending, attach_operations) {
                Ok(started) => StartupOutcome::Ready(started),
                Err(blocked) => StartupOutcome::Blocked(blocked),
            }
        }
        AdmissionOutcome::Blocked(blocked) => StartupOutcome::Blocked(blocked),
    }
}

pub(crate) fn supervise_pending_workers(
    mut pending: PendingWorkerInventory,
    attach_operations: bool,
) -> Result<StartedInventory, BlockedInventory> {
    let worker_group_ids = pending.worker_group_ids();
    let mut workers = BTreeMap::new();
    for worker_group_id in worker_group_ids {
        match start_worker(&mut pending, &worker_group_id, attach_operations) {
            Ok(worker) => {
                workers.insert(worker_group_id, worker);
            }
            Err(code) => {
                let clean = shutdown_workers(&mut workers);
                let mut diagnostics = vec![diagnostic(code, &worker_group_id)];
                if !clean {
                    diagnostics.push(diagnostic(
                        StartupAdmissionDiagnosticCode::WorkerShutdownFailure,
                        "worker",
                    ));
                }
                return Err(BlockedInventory { diagnostics });
            }
        }
    }
    let failed_group = workers
        .iter_mut()
        .find_map(|(worker_group_id, worker)| (!worker.is_live()).then(|| worker_group_id.clone()));
    if let Some(failed_group) = failed_group {
        let clean = shutdown_workers(&mut workers);
        let mut diagnostics = vec![diagnostic(
            StartupAdmissionDiagnosticCode::WorkerLaunchFailed,
            &failed_group,
        )];
        if !clean {
            diagnostics.push(diagnostic(
                StartupAdmissionDiagnosticCode::WorkerShutdownFailure,
                &failed_group,
            ));
        }
        return Err(BlockedInventory { diagnostics });
    }
    Ok(StartedInventory::new(
        pending.finalize_after_supervision(),
        workers,
    ))
}

fn start_worker(
    pending: &mut PendingWorkerInventory,
    worker_group_id: &str,
    attach_operations: bool,
) -> Result<WorkerProcess, StartupAdmissionDiagnosticCode> {
    let launch = pending
        .prepare_worker_launch(worker_group_id)
        .map_err(|_| StartupAdmissionDiagnosticCode::WorkerLaunchFailed)?;
    let launch_nonce = random_nonce()?;
    let process_epoch = next_process_epoch()?;
    let operation_catalog = if attach_operations {
        Some(
            launch
                .operation_catalog
                .clone()
                .ok_or(StartupAdmissionDiagnosticCode::WorkerProtocolFailure)?,
        )
    } else {
        None
    };
    let connection_epoch = operation_catalog
        .as_ref()
        .map(|_| next_connection_epoch())
        .transpose()?;
    let (operation_control, child_operation_control, operation_data, child_operation_data) =
        if operation_catalog.is_some() {
            let (control, child_control) = UnixStream::pair()
                .map_err(|_| StartupAdmissionDiagnosticCode::WorkerLaunchFailed)?;
            let (data, child_data) = UnixStream::pair()
                .map_err(|_| StartupAdmissionDiagnosticCode::WorkerLaunchFailed)?;
            (
                Some(control),
                Some(child_control),
                Some(data),
                Some(child_data),
            )
        } else {
            (None, None, None, None)
        };
    let request = WorkerStartupRequestV1 {
        startup_contract: launch.startup_contract.clone(),
        function_catalog_sha256: launch.function_catalog_sha256.clone(),
        artifact: launch.artifact.clone(),
        worker_group_id: launch.worker_group_id.clone(),
        format_ids: launch.format_ids.clone(),
        provided_functions: launch.provided_function_ids.clone(),
        selected_function_ids: launch.selected_function_ids.clone(),
        compiled_private_roles: launch.compiled_private_roles.clone(),
        build_groups: launch.build_groups.clone(),
        launch_nonce: launch_nonce.clone(),
        process_epoch: process_epoch.clone(),
    };
    let expected_hello = WorkerStartupHelloV1 {
        startup_contract: request.startup_contract.clone(),
        function_catalog_sha256: request.function_catalog_sha256.clone(),
        artifact: request.artifact.clone(),
        worker_group_id: request.worker_group_id.clone(),
        format_ids: request.format_ids.clone(),
        provided_functions: request.provided_functions.clone(),
        selected_function_ids: request.selected_function_ids.clone(),
        compiled_private_roles: request.compiled_private_roles.clone(),
        build_groups: request.build_groups.clone(),
        launch_nonce: request.launch_nonce.clone(),
        process_epoch: request.process_epoch.clone(),
    };
    let request_frame = encode_frame(&request)
        .map_err(|_| StartupAdmissionDiagnosticCode::WorkerProtocolFailure)?;
    let (control, child_control) =
        UnixStream::pair().map_err(|_| StartupAdmissionDiagnosticCode::WorkerLaunchFailed)?;
    control
        .set_nonblocking(true)
        .map_err(|_| StartupAdmissionDiagnosticCode::WorkerLaunchFailed)?;

    // Rebind the retained root immediately before spawn. macOS posix_spawn
    // rejects an executable named through /dev/fd with EACCES, so the verified
    // descriptor remains CLOEXEC as an identity witness while spawn uses this
    // private canonical path. The post-Hello rebind below detects replacement;
    // signed/read-only distribution is still required to close the narrow
    // verify-to-posix_spawn path race against a hostile local mutator.
    let executable_path = pending
        .executable_path_if_unchanged(&launch)
        .map_err(|_| StartupAdmissionDiagnosticCode::WorkerLaunchFailed)?;
    let deadline = Instant::now() + Duration::from_millis(STARTUP_HELLO_TIMEOUT_MILLIS);
    let process = spawn_worker(
        &executable_path,
        &child_control,
        child_operation_control.as_ref(),
        child_operation_data.as_ref(),
        connection_epoch,
    )
    .map_err(|_| StartupAdmissionDiagnosticCode::WorkerLaunchFailed)?;
    drop(child_control);
    drop(child_operation_control);
    drop(child_operation_data);
    let mut worker = WorkerProcess {
        process,
        control,
        launch_nonce,
        process_epoch,
        pending_shutdown_nonce: None,
        operation: None,
    };
    if let Err(error) = write_all_until(&mut worker.control, &request_frame, deadline) {
        let code = timeout_or_protocol(error);
        worker.abort();
        return Err(code);
    }
    let hello: WorkerStartupHelloV1 = match read_json_frame_until(&mut worker.control, deadline) {
        Ok(hello) => hello,
        Err(error) => {
            let code = if verify_open_file_stamp(&launch.descriptor, launch.verified_stamp).is_err()
                || pending.executable_path_if_unchanged(&launch).is_err()
            {
                StartupAdmissionDiagnosticCode::WorkerLaunchFailed
            } else {
                timeout_or_protocol(error)
            };
            worker.abort();
            return Err(code);
        }
    };
    if hello != expected_hello {
        worker.abort();
        return Err(StartupAdmissionDiagnosticCode::WorkerIdentityMismatch);
    }
    if verify_open_file_stamp(&launch.descriptor, launch.verified_stamp).is_err()
        || pending.executable_path_if_unchanged(&launch).is_err()
    {
        worker.abort();
        return Err(StartupAdmissionDiagnosticCode::WorkerLaunchFailed);
    }
    if !worker.process.is_running().unwrap_or(false) {
        worker.abort();
        return Err(StartupAdmissionDiagnosticCode::WorkerLaunchFailed);
    }
    if !control_is_idle(&worker.control).unwrap_or(false) {
        worker.abort();
        return Err(StartupAdmissionDiagnosticCode::WorkerProtocolFailure);
    }
    if let Some(operation_catalog) = operation_catalog {
        let connection = WorkerConnection::connect_until(
            operation_control.expect("operation control exists with its catalog"),
            operation_data.expect("operation data exists with its catalog"),
            WorkerConnectionConfig {
                operation_contract: operation_catalog.operation_contract.clone(),
                operation_catalog,
                artifact: request.artifact.clone(),
                launch_nonce: request.launch_nonce.clone(),
                process_epoch: request.process_epoch.clone(),
                connection_epoch: connection_epoch.expect("operation epoch exists"),
                selected_function_ids: request
                    .selected_function_ids
                    .iter()
                    .cloned()
                    .collect::<BTreeSet<_>>(),
                policy: managed_operation_protocol_policy_v1(),
            },
            deadline,
        )
        .map_err(|error| match error {
            crate::WorkerConnectionError::HandshakeTimeout => {
                StartupAdmissionDiagnosticCode::WorkerHelloTimeout
            }
            _ => StartupAdmissionDiagnosticCode::WorkerProtocolFailure,
        })?;
        worker.operation = Some(Arc::new(connection));
    }
    drop(launch);
    Ok(worker)
}

fn timeout_or_protocol(error: io::Error) -> StartupAdmissionDiagnosticCode {
    if error.kind() == io::ErrorKind::TimedOut {
        StartupAdmissionDiagnosticCode::WorkerHelloTimeout
    } else {
        StartupAdmissionDiagnosticCode::WorkerProtocolFailure
    }
}

fn shutdown_workers(workers: &mut BTreeMap<String, WorkerProcess>) -> bool {
    let mut clean = true;
    let operation_shutdowns = workers
        .values()
        .filter_map(|worker| worker.operation.as_ref().map(Arc::clone))
        .map(|operation| {
            let (finished, completion) = std::sync::mpsc::sync_channel(1);
            let timeout = operation.shutdown_timeout();
            let deadline = timeout.map(|timeout| Instant::now() + timeout);
            std::thread::spawn(move || {
                let outcome = deadline.and_then(|deadline| operation.shutdown_until(deadline));
                let _ = finished.send(outcome);
            });
            (completion, deadline)
        })
        .collect::<Vec<_>>();
    for (completion, deadline) in operation_shutdowns {
        let Ok(deadline) = deadline else {
            clean = false;
            continue;
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        if !matches!(completion.recv_timeout(remaining), Ok(Ok(()))) {
            clean = false;
        }
    }
    let deadline = Instant::now() + Duration::from_millis(STARTUP_SHUTDOWN_TIMEOUT_MILLIS);
    for worker in workers.values_mut() {
        if worker.begin_shutdown(deadline).is_err() {
            clean = false;
        }
    }
    for worker in workers.values_mut() {
        if worker.finish_shutdown(deadline).is_err() {
            clean = false;
        }
    }
    if !clean {
        for worker in workers.values_mut() {
            worker.abort();
        }
    }
    clean
}

struct WorkerProcess {
    process: ProcessHandle,
    control: UnixStream,
    launch_nonce: String,
    process_epoch: String,
    pending_shutdown_nonce: Option<String>,
    operation: Option<Arc<WorkerConnection>>,
}

impl WorkerProcess {
    fn is_live(&mut self) -> bool {
        self.process.is_running().unwrap_or(false)
            && control_is_idle(&self.control).unwrap_or(false)
            && self
                .operation
                .as_ref()
                .is_none_or(|connection| connection.is_live())
    }

    fn begin_shutdown(&mut self, deadline: Instant) -> io::Result<()> {
        let shutdown_nonce =
            random_nonce().map_err(|_| io::Error::other("could not create shutdown nonce"))?;
        let shutdown = WorkerStartupShutdownV1 {
            launch_nonce: self.launch_nonce.clone(),
            process_epoch: self.process_epoch.clone(),
            shutdown_nonce: shutdown_nonce.clone(),
        };
        let frame = encode_frame(&shutdown)?;
        write_all_until(&mut self.control, &frame, deadline)?;
        self.pending_shutdown_nonce = Some(shutdown_nonce);
        Ok(())
    }

    fn finish_shutdown(&mut self, deadline: Instant) -> io::Result<()> {
        let expected_shutdown_nonce = self
            .pending_shutdown_nonce
            .take()
            .ok_or_else(|| io::Error::other("shutdown was not sent"))?;
        let stopped: WorkerStartupStoppedV1 = read_json_frame_until(&mut self.control, deadline)?;
        if stopped.launch_nonce != self.launch_nonce
            || stopped.process_epoch != self.process_epoch
            || stopped.shutdown_nonce != expected_shutdown_nonce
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
            Ok(())
        } else {
            Err(io::Error::other("worker exited unsuccessfully"))
        }
    }

    fn abort(&mut self) {
        if let Some(operation) = &self.operation {
            operation.abort();
        }
        let _ = self.control.shutdown(std::net::Shutdown::Both);
        self.process.kill_group_and_reap();
    }
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        self.abort();
    }
}

struct ProcessHandle {
    pid: Option<libc::pid_t>,
    process_group: Option<libc::pid_t>,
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
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "worker was already reaped",
            ));
        };
        let mut status = 0;
        loop {
            let result = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
            if result == pid {
                self.pid = None;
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
                    return Err(error);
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

    fn kill_group_and_reap(&mut self) {
        if let Some(process_group) = self.process_group.take()
            && unsafe { libc::kill(-process_group, libc::SIGKILL) } < 0
        {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ESRCH) {
                let _ = error;
            }
        }
        let Some(pid) = self.pid else {
            return;
        };
        let mut status = 0;
        loop {
            let result = unsafe { libc::waitpid(pid, &mut status, 0) };
            if result == pid
                || (result < 0 && io::Error::last_os_error().raw_os_error() == Some(libc::ECHILD))
            {
                break;
            }
            if result < 0 && io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                break;
            }
        }
        self.pid = None;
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

fn spawn_worker(
    path: &Path,
    child_control: &UnixStream,
    child_operation_control: Option<&UnixStream>,
    child_operation_data: Option<&UnixStream>,
    connection_epoch: Option<u64>,
) -> io::Result<ProcessHandle> {
    let executable = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "worker path contains NUL"))?;
    let startup_flag = CString::new("--startup-fd").expect("static argument has no NUL");
    let startup_fd = CString::new(CHILD_CONTROL_FD.to_string()).expect("fd has no NUL");
    let operation_control_flag =
        CString::new("--operation-control-fd").expect("static argument has no NUL");
    let operation_control_fd =
        CString::new(CHILD_OPERATION_CONTROL_FD.to_string()).expect("fd has no NUL");
    let operation_data_flag =
        CString::new("--operation-data-fd").expect("static argument has no NUL");
    let operation_data_fd =
        CString::new(CHILD_OPERATION_DATA_FD.to_string()).expect("fd has no NUL");
    let connection_epoch_flag =
        CString::new("--connection-epoch").expect("static argument has no NUL");
    let connection_epoch_value = CString::new(connection_epoch.unwrap_or_default().to_string())
        .expect("numeric epoch has no NUL");
    let dev_null = CString::new("/dev/null").expect("static path has no NUL");
    let root_directory = CString::new("/").expect("static path has no NUL");
    let mut actions = SpawnFileActions::new()?;
    for (fd, flags) in [
        (libc::STDIN_FILENO, libc::O_RDONLY),
        (libc::STDOUT_FILENO, libc::O_WRONLY),
        (libc::STDERR_FILENO, libc::O_WRONLY),
    ] {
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
    spawn_result(unsafe {
        libc::posix_spawn_file_actions_adddup2(
            &mut actions.value,
            child_control.as_raw_fd(),
            CHILD_CONTROL_FD,
        )
    })?;
    if child_control.as_raw_fd() != CHILD_CONTROL_FD {
        spawn_result(unsafe {
            libc::posix_spawn_file_actions_addclose(&mut actions.value, child_control.as_raw_fd())
        })?;
    }
    for (stream, target) in [
        (child_operation_control, CHILD_OPERATION_CONTROL_FD),
        (child_operation_data, CHILD_OPERATION_DATA_FD),
    ] {
        if let Some(stream) = stream {
            spawn_result(unsafe {
                libc::posix_spawn_file_actions_adddup2(
                    &mut actions.value,
                    stream.as_raw_fd(),
                    target,
                )
            })?;
            if stream.as_raw_fd() != target {
                spawn_result(unsafe {
                    libc::posix_spawn_file_actions_addclose(&mut actions.value, stream.as_raw_fd())
                })?;
            }
        }
    }
    spawn_result(unsafe {
        posix_spawn_file_actions_addchdir_np(&mut actions.value, root_directory.as_ptr())
    })?;

    let mut attributes = SpawnAttributes::new()?;
    let flags = spawn_attribute_flags();
    spawn_result(unsafe { libc::posix_spawnattr_setflags(&mut attributes.value, flags) })?;
    spawn_result(unsafe { libc::posix_spawnattr_setpgroup(&mut attributes.value, 0) })?;

    let mut argv = vec![
        executable.as_ptr().cast_mut(),
        startup_flag.as_ptr().cast_mut(),
        startup_fd.as_ptr().cast_mut(),
    ];
    match (
        child_operation_control,
        child_operation_data,
        connection_epoch,
    ) {
        (Some(_), Some(_), Some(_)) => argv.extend([
            operation_control_flag.as_ptr().cast_mut(),
            operation_control_fd.as_ptr().cast_mut(),
            operation_data_flag.as_ptr().cast_mut(),
            operation_data_fd.as_ptr().cast_mut(),
            connection_epoch_flag.as_ptr().cast_mut(),
            connection_epoch_value.as_ptr().cast_mut(),
        ]),
        (None, None, None) => {}
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "partial operation lanes",
            ));
        }
    }
    argv.push(ptr::null_mut());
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
    Ok(ProcessHandle {
        pid: Some(pid),
        process_group: Some(pid),
    })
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
    serde_json::from_slice(&payload)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid startup message"))
}

fn encode_frame(value: &impl serde::Serialize) -> io::Result<Vec<u8>> {
    let payload = serde_json::to_vec(value)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid startup message"))?;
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

fn random_nonce() -> Result<String, StartupAdmissionDiagnosticCode> {
    let mut bytes = [0u8; NONCE_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| StartupAdmissionDiagnosticCode::WorkerLaunchFailed)?;
    Ok(hex(&bytes))
}

fn next_process_epoch() -> Result<String, StartupAdmissionDiagnosticCode> {
    let value = NEXT_PROCESS_EPOCH
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
            value.checked_add(1)
        })
        .map_err(|_| StartupAdmissionDiagnosticCode::WorkerLaunchFailed)?;
    Ok(format!("epoch-{value}"))
}

fn next_connection_epoch() -> Result<u64, StartupAdmissionDiagnosticCode> {
    NEXT_CONNECTION_EPOCH
        .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
            value.checked_add(1)
        })
        .map_err(|_| StartupAdmissionDiagnosticCode::WorkerLaunchFailed)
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
    use super::*;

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
    fn maximum_admitted_startup_shape_fits_the_fixed_frame() {
        let request = serde_json::json!({
            "startupContract": {
                "startupContractVersion": "v".repeat(prisena_format_plugin_contract::MAX_ID_BYTES),
                "startupContractDigestSha256": "a".repeat(64),
            },
            "functionCatalogSha256": "b".repeat(64),
            "artifact": {
                "manifestSha256": "c".repeat(64),
                "contentSha256": "d".repeat(64),
            },
            "workerGroupId": "g".repeat(prisena_format_plugin_contract::MAX_ID_BYTES),
            "formatIds": vec!["f".repeat(prisena_format_plugin_contract::MAX_ID_BYTES); prisena_format_plugin_contract::MAX_FORMATS_PER_PROVIDER],
            "providedFunctions": vec!["p".repeat(prisena_format_plugin_contract::MAX_ID_BYTES); prisena_format_plugin_contract::MAX_FUNCTIONS],
            "selectedFunctionIds": vec!["s".repeat(prisena_format_plugin_contract::MAX_ID_BYTES); prisena_format_plugin_contract::MAX_FUNCTIONS],
            "compiledPrivateRoles": vec!["r".repeat(prisena_format_plugin_contract::MAX_ID_BYTES); prisena_format_plugin_contract::MAX_PRIVATE_ROLES_PER_PROVIDER],
            "buildGroups": vec![serde_json::json!({"formatId": "f".repeat(prisena_format_plugin_contract::MAX_ID_BYTES), "kind": "inspect"}); prisena_format_plugin_contract::MAX_BUILD_GROUPS_PER_PROVIDER],
            "launchNonce": "e".repeat(64),
            "processEpoch": "e".repeat(prisena_format_plugin_contract::MAX_PROCESS_EPOCH_BYTES),
        });
        assert!(encode_frame(&request).unwrap().len() <= MAX_STARTUP_FRAME_BYTES + 4);
    }
}
