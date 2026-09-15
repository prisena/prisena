use std::any::Any;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::{
    AccountingAxisV1, ArtifactIdentity, CandidateAuditV1, CommitCandidateV1, DescriptorAccessV1,
    HostPortRequestV1, HostPortResponseV1, OperationAccountingV1, OperationCatalogV1,
    OperationConnectV1, OperationContractIdentity, OperationControlMessageV1,
    OperationDeclarationV1, OperationFailureCodeV1, OperationFailureV1, OperationFrameHeaderV1,
    OperationFrameKindV1, OperationFrameLaneV1, OperationGrantKindV1, OperationOwnerV1,
    OperationProtocolPolicyV1, OperationStartV1, Sha256Digest,
    managed_operation_protocol_policy_v1, operation_accounting_sha256, operation_catalog_sha256,
    read_operation_frame, validate_operation_catalog_v1, write_operation_frame,
};

use crate::candidate::CandidateRegistry;
use crate::wire::{descriptor_is_read_only, receive_descriptor, streams_are_distinct};

pub type WorkerSubject = Arc<dyn Any + Send + Sync>;

pub struct WorkerRuntimeConfig {
    pub operation_contract: OperationContractIdentity,
    pub operation_catalog: OperationCatalogV1,
    pub artifact: ArtifactIdentity,
    pub launch_nonce: String,
    pub process_epoch: String,
    pub connection_epoch: u64,
    pub policy: OperationProtocolPolicyV1,
}

pub enum AdapterOutcome {
    Result(Vec<u8>),
    PreparedCandidate {
        response: Vec<u8>,
        audit: CandidateAuditV1,
        subject: WorkerSubject,
    },
}

pub trait FormatWorkerAdapter: Send + Sync + 'static {
    fn invoke(
        &self,
        operation_key: &str,
        owner: &OperationOwnerV1,
        request: &[u8],
        context: &OperationContext,
    ) -> Result<AdapterOutcome, OperationFailureV1>;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RuntimeError {
    InvalidConfiguration,
    HandshakeRejected,
    ProtocolFailure,
    TransportFailure,
    WorkerLost,
}

pub struct WorkerRuntime {
    control: UnixStream,
    data: UnixStream,
    config: WorkerRuntimeConfig,
    adapter: Arc<dyn FormatWorkerAdapter>,
}

impl WorkerRuntime {
    pub fn new(
        control: UnixStream,
        data: UnixStream,
        config: WorkerRuntimeConfig,
        adapter: Arc<dyn FormatWorkerAdapter>,
    ) -> Result<Self, RuntimeError> {
        if config.connection_epoch == 0
            || !streams_are_distinct(&control, &data).unwrap_or(false)
            || config.policy != managed_operation_protocol_policy_v1()
            || validate_operation_catalog_v1(
                &config.operation_catalog,
                &config.operation_contract,
                &config.policy,
            )
            .is_err()
        {
            return Err(RuntimeError::InvalidConfiguration);
        }
        Ok(Self {
            control,
            data,
            config,
            adapter,
        })
    }

    pub fn run(mut self) -> Result<(), RuntimeError> {
        let (connect_header, connect) = read_control(
            &mut self.control,
            self.config.connection_epoch,
            &self.config.policy,
        )
        .map_err(|_| RuntimeError::TransportFailure)?;
        self.control
            .set_write_timeout(Some(Duration::from_millis(
                self.config.policy.drain_timeout_millis,
            )))
            .map_err(|_| RuntimeError::TransportFailure)?;
        self.data
            .set_write_timeout(Some(Duration::from_millis(100)))
            .map_err(|_| RuntimeError::TransportFailure)?;
        if connect_header.operation_id != 0 || connect_header.correlation_id != 0 {
            return Err(RuntimeError::HandshakeRejected);
        }
        let OperationControlMessageV1::ConnectRequest { connect } = connect else {
            return Err(RuntimeError::HandshakeRejected);
        };
        let expected = OperationConnectV1 {
            operation_contract: self.config.operation_contract.clone(),
            operation_catalog_sha256: operation_catalog_sha256(&self.config.operation_catalog),
            artifact: self.config.artifact.clone(),
            launch_nonce: self.config.launch_nonce.clone(),
            process_epoch: self.config.process_epoch.clone(),
            connection_nonce: connect.connection_nonce.clone(),
        };
        if connect != expected {
            return Err(RuntimeError::HandshakeRejected);
        }
        write_control(
            &mut self.control,
            self.config.connection_epoch,
            0,
            0,
            &OperationControlMessageV1::ConnectHello { connect: expected },
            &self.config.policy,
        )
        .map_err(|_| RuntimeError::TransportFailure)?;

        let control_writer = Arc::new(Mutex::new(
            self.control
                .try_clone()
                .map_err(|_| RuntimeError::TransportFailure)?,
        ));
        let data_writer = Arc::new(Mutex::new(
            self.data
                .try_clone()
                .map_err(|_| RuntimeError::TransportFailure)?,
        ));
        let candidates = Arc::new(Mutex::new(CandidateRegistry::with_maximum(
            self.config.policy.max_terminal_handles,
        )));
        let next_subject = Arc::new(AtomicU64::new(1));
        let operations = Arc::new(Mutex::new(BTreeMap::new()));
        let terminal_operations = Arc::new(Mutex::new(BTreeSet::new()));
        let port_responses = Arc::new(Mutex::new(BTreeMap::new()));
        let active = Arc::new((Mutex::new(0), Condvar::new()));
        let (jobs, workers) = runtime_workers(
            self.config.policy.max_concurrent_operations,
            self.config.policy.max_queued_operations,
            RuntimeWorkerShared {
                adapter: self.adapter,
                control_writer: Arc::clone(&control_writer),
                data_writer: Arc::clone(&data_writer),
                policy: self.config.policy,
                connection_epoch: self.config.connection_epoch,
                candidates: Arc::clone(&candidates),
                operations: Arc::clone(&operations),
                terminal_operations: Arc::clone(&terminal_operations),
                port_responses: Arc::clone(&port_responses),
                active: Arc::clone(&active),
            },
        );
        let shared = Arc::new(RuntimeState {
            policy: self.config.policy,
            connection_epoch: self.config.connection_epoch,
            operation_contract: self.config.operation_contract,
            catalog_sha256: operation_catalog_sha256(&self.config.operation_catalog),
            declarations: self
                .config
                .operation_catalog
                .operations
                .into_iter()
                .map(|operation| (operation.operation_key.clone(), operation))
                .collect(),
            pending: Mutex::new(BTreeMap::new()),
            operations,
            terminal_operations,
            port_responses,
            jobs: Mutex::new(Some(jobs)),
            control_writer,
            fatal: Mutex::new(None),
            shutdown_result: Mutex::new(None),
            shutdown_thread: Mutex::new(None),
            active,
            shutting_down: AtomicBool::new(false),
            candidates,
            next_subject,
        });
        let data_state = Arc::clone(&shared);
        let mut data_reader = self
            .data
            .try_clone()
            .map_err(|_| RuntimeError::TransportFailure)?;
        let data_thread = thread::spawn(move || data_loop(&mut data_reader, &data_state));

        let mut outcome = control_loop(&mut self.control, &shared);
        shared.shutting_down.store(true, Ordering::Release);
        if let Ok(mut jobs) = shared.jobs.lock() {
            jobs.take();
        }
        let _ = self.data.shutdown(std::net::Shutdown::Both);
        let _ = data_thread.join();
        for worker in workers.handles {
            let _ = worker.join();
        }
        if let Ok(mut shutdown) = shared.shutdown_thread.lock()
            && let Some(shutdown) = shutdown.take()
        {
            let _ = shutdown.join();
        }
        if outcome == Err(RuntimeError::WorkerLost)
            && let Ok(mut fatal) = shared.fatal.lock()
            && let Some(error) = fatal.take()
        {
            outcome = Err(error);
        }
        outcome
    }
}

struct RuntimeState {
    policy: OperationProtocolPolicyV1,
    connection_epoch: u64,
    operation_contract: OperationContractIdentity,
    catalog_sha256: Sha256Digest,
    declarations: BTreeMap<String, OperationDeclarationV1>,
    pending: Mutex<BTreeMap<u64, PendingOperation>>,
    operations: Arc<Mutex<BTreeMap<u64, RuntimeOperationState>>>,
    terminal_operations: Arc<Mutex<BTreeSet<u64>>>,
    port_responses: Arc<Mutex<BTreeMap<(u64, u64), PortResponseAssembly>>>,
    jobs: Mutex<Option<mpsc::SyncSender<RuntimeJob>>>,
    control_writer: Arc<Mutex<UnixStream>>,
    fatal: Mutex<Option<RuntimeError>>,
    shutdown_result: Mutex<Option<Result<(), RuntimeError>>>,
    shutdown_thread: Mutex<Option<thread::JoinHandle<()>>>,
    active: Arc<(Mutex<usize>, Condvar)>,
    shutting_down: AtomicBool,
    candidates: Arc<Mutex<CandidateRegistry<WorkerSubject>>>,
    next_subject: Arc<AtomicU64>,
}

#[derive(Default)]
struct PendingOperation {
    start: Option<OperationStartV1>,
    payload: Vec<u8>,
    payload_complete: bool,
    descriptors: BTreeMap<String, OwnedFd>,
}

struct RuntimeOperationState {
    cancellation: Arc<AtomicBool>,
    revocation: Arc<AtomicBool>,
    accounting: Arc<Mutex<RuntimeAccounting>>,
    cancellable: bool,
}

struct RuntimeJob {
    operation_id: u64,
    start: OperationStartV1,
    payload: Vec<u8>,
    descriptors: BTreeMap<String, OwnedFd>,
    cancellation: Arc<AtomicBool>,
    revocation: Arc<AtomicBool>,
    accounting: Arc<Mutex<RuntimeAccounting>>,
    declaration: OperationDeclarationV1,
}

struct RuntimeWorkers {
    handles: Vec<thread::JoinHandle<()>>,
}

#[derive(Clone)]
struct RuntimeWorkerShared {
    adapter: Arc<dyn FormatWorkerAdapter>,
    control_writer: Arc<Mutex<UnixStream>>,
    data_writer: Arc<Mutex<UnixStream>>,
    policy: OperationProtocolPolicyV1,
    connection_epoch: u64,
    candidates: Arc<Mutex<CandidateRegistry<WorkerSubject>>>,
    operations: Arc<Mutex<BTreeMap<u64, RuntimeOperationState>>>,
    terminal_operations: Arc<Mutex<BTreeSet<u64>>>,
    port_responses: Arc<Mutex<BTreeMap<(u64, u64), PortResponseAssembly>>>,
    active: Arc<(Mutex<usize>, Condvar)>,
}

fn runtime_workers(
    count: u16,
    queued: u16,
    shared: RuntimeWorkerShared,
) -> (mpsc::SyncSender<RuntimeJob>, RuntimeWorkers) {
    let (sender, receiver) = mpsc::sync_channel(usize::from(queued));
    let receiver = Arc::new(Mutex::new(receiver));
    let mut handles = Vec::new();
    for _ in 0..count {
        let receiver = Arc::clone(&receiver);
        let worker_shared = shared.clone();
        handles.push(thread::spawn(move || {
            loop {
                let job = match receiver.lock() {
                    Ok(receiver) => receiver.recv(),
                    Err(_) => return,
                };
                let Ok(job) = job else { return };
                execute_job(job, &worker_shared);
            }
        }));
    }
    (sender, RuntimeWorkers { handles })
}

fn control_loop(control: &mut UnixStream, state: &Arc<RuntimeState>) -> Result<(), RuntimeError> {
    loop {
        let (header, message) = match read_control(control, state.connection_epoch, &state.policy) {
            Ok(frame) => frame,
            Err(error) => {
                if state.shutting_down.load(Ordering::Acquire)
                    && let Ok(mut result) = state.shutdown_result.lock()
                    && let Some(result) = result.take()
                {
                    return result;
                }
                return Err(if error.kind() == io::ErrorKind::InvalidData {
                    RuntimeError::ProtocolFailure
                } else {
                    RuntimeError::WorkerLost
                });
            }
        };
        match message {
            OperationControlMessageV1::Start { start } => {
                accept_start(header.operation_id, header.correlation_id, start, state)?;
            }
            OperationControlMessageV1::DescriptorGrant { grant_id, access } => {
                if access != DescriptorAccessV1::ReadOnlyFile {
                    return Err(RuntimeError::ProtocolFailure);
                }
                let descriptor =
                    receive_descriptor(control).map_err(|_| RuntimeError::ProtocolFailure)?;
                if !descriptor_is_read_only(descriptor.as_raw_fd())
                    .map_err(|_| RuntimeError::ProtocolFailure)?
                {
                    return Err(RuntimeError::ProtocolFailure);
                }
                attach_descriptor(
                    header.operation_id,
                    header.correlation_id,
                    grant_id,
                    descriptor,
                    state,
                )?;
            }
            OperationControlMessageV1::Cancel { cancellation_nonce } => {
                if !valid_owner_id(&cancellation_nonce) {
                    return Err(RuntimeError::ProtocolFailure);
                }
                cancel_operation(header.operation_id, header.correlation_id, state)?
            }
            OperationControlMessageV1::Revoke { revocation_nonce } => {
                if !valid_owner_id(&revocation_nonce) {
                    return Err(RuntimeError::ProtocolFailure);
                }
                revoke_operation(header.operation_id, header.correlation_id, state)?
            }
            OperationControlMessageV1::PortResponse { response } => {
                accept_port_response(header.operation_id, header.correlation_id, response, state)?;
            }
            OperationControlMessageV1::CommitCandidate { commit } => {
                commit_candidate(header.operation_id, header.correlation_id, commit, state)?;
            }
            OperationControlMessageV1::AbortCandidate { candidate_id } => {
                if header.operation_id == 0 || header.correlation_id != 0 {
                    return Err(RuntimeError::ProtocolFailure);
                }
                state
                    .candidates
                    .lock()
                    .map_err(|_| RuntimeError::ProtocolFailure)?
                    .abort(header.operation_id, &candidate_id)
                    .map_err(|_| RuntimeError::ProtocolFailure)?;
            }
            OperationControlMessageV1::ReleaseSubject { subject_id } => {
                if header.operation_id == 0 || header.correlation_id != 0 {
                    return Err(RuntimeError::ProtocolFailure);
                }
                state
                    .candidates
                    .lock()
                    .map_err(|_| RuntimeError::ProtocolFailure)?
                    .release(header.operation_id, &subject_id)
                    .map_err(|_| RuntimeError::ProtocolFailure)?;
            }
            OperationControlMessageV1::Shutdown { shutdown_nonce } => {
                if header.operation_id != 0
                    || header.correlation_id != 0
                    || !valid_owner_id(&shutdown_nonce)
                    || state.shutting_down.swap(true, Ordering::AcqRel)
                {
                    return Err(RuntimeError::ProtocolFailure);
                }
                if let Ok(operations) = state.operations.lock() {
                    for operation in operations.values() {
                        if operation.cancellable {
                            operation.cancellation.store(true, Ordering::Release);
                        }
                    }
                }
                let shutdown_state = Arc::clone(state);
                let shutdown = thread::Builder::new()
                    .name("format-worker-shutdown".into())
                    .spawn(move || {
                        let result = wait_for_drain(&shutdown_state).and_then(|_| {
                            send_control(
                                &shutdown_state,
                                0,
                                0,
                                &OperationControlMessageV1::Stopped {
                                    shutdown_nonce,
                                    clean: true,
                                },
                            )
                        });
                        if let Ok(mut stored) = shutdown_state.shutdown_result.lock() {
                            *stored = Some(result);
                        }
                        if let Ok(writer) = shutdown_state.control_writer.lock() {
                            let direction = if result.is_ok() {
                                std::net::Shutdown::Read
                            } else {
                                std::net::Shutdown::Both
                            };
                            let _ = writer.shutdown(direction);
                        }
                    })
                    .map_err(|_| RuntimeError::ProtocolFailure)?;
                *state
                    .shutdown_thread
                    .lock()
                    .map_err(|_| RuntimeError::ProtocolFailure)? = Some(shutdown);
            }
            _ => return Err(RuntimeError::ProtocolFailure),
        }
    }
}

fn accept_start(
    operation_id: u64,
    correlation_id: u64,
    start: OperationStartV1,
    state: &Arc<RuntimeState>,
) -> Result<(), RuntimeError> {
    if operation_id == 0 || correlation_id != 0 {
        return Err(RuntimeError::ProtocolFailure);
    }
    if state.shutting_down.load(Ordering::Acquire)
        || start.operation_contract != state.operation_contract
        || start.operation_catalog_sha256 != state.catalog_sha256
    {
        return Err(RuntimeError::ProtocolFailure);
    }
    let declaration = state
        .declarations
        .get(&start.operation_key)
        .ok_or(RuntimeError::ProtocolFailure)?;
    if declaration.function_id != start.function_id
        || declaration.class != start.class
        || declaration.request_schema_sha256 != start.request_schema_sha256
        || start.request_bytes > declaration.max_request_bytes
        || start.deadline_millis == 0
        || start.deadline_millis > state.policy.default_deadline_millis
        || start.budget.host_requests > state.policy.max_host_requests_per_operation
        || !owner_matches(start.class, &start.owner)
        || !grants_match(declaration, &start.grants)
    {
        return Err(RuntimeError::ProtocolFailure);
    }
    {
        let terminal = state
            .terminal_operations
            .lock()
            .map_err(|_| RuntimeError::ProtocolFailure)?;
        if terminal.contains(&operation_id) || terminal.len() >= state.policy.max_terminal_handles {
            return Err(RuntimeError::ProtocolFailure);
        }
        drop(terminal);
        let mut operations = state
            .operations
            .lock()
            .map_err(|_| RuntimeError::ProtocolFailure)?;
        if operations.contains_key(&operation_id)
            || operations.len()
                >= usize::from(state.policy.max_concurrent_operations)
                    + usize::from(state.policy.max_queued_operations)
        {
            return Err(RuntimeError::ProtocolFailure);
        }
        operations.insert(
            operation_id,
            RuntimeOperationState {
                cancellation: Arc::new(AtomicBool::new(false)),
                revocation: Arc::new(AtomicBool::new(false)),
                accounting: Arc::new(Mutex::new(RuntimeAccounting::new(start.budget.clone())?)),
                cancellable: declaration.cancellable,
            },
        );
    }
    let mut pending = state
        .pending
        .lock()
        .map_err(|_| RuntimeError::ProtocolFailure)?;
    let assembly = pending.entry(operation_id).or_default();
    if assembly.start.is_some() {
        return Err(RuntimeError::ProtocolFailure);
    }
    assembly.payload_complete |= start.request_bytes == 0;
    assembly.start = Some(start);
    drop(pending);
    maybe_schedule(operation_id, state)
}

fn attach_descriptor(
    operation_id: u64,
    correlation_id: u64,
    grant_id: String,
    descriptor: OwnedFd,
    state: &Arc<RuntimeState>,
) -> Result<(), RuntimeError> {
    if operation_id == 0 || correlation_id != 0 {
        return Err(RuntimeError::ProtocolFailure);
    }
    let mut pending = state
        .pending
        .lock()
        .map_err(|_| RuntimeError::ProtocolFailure)?;
    let assembly = pending
        .get_mut(&operation_id)
        .ok_or(RuntimeError::ProtocolFailure)?;
    let start = assembly
        .start
        .as_ref()
        .ok_or(RuntimeError::ProtocolFailure)?;
    if !start.grants.iter().any(|grant| {
        grant.grant_id == grant_id && grant.kind == OperationGrantKindV1::LocalFileRead
    }) || assembly.descriptors.insert(grant_id, descriptor).is_some()
    {
        return Err(RuntimeError::ProtocolFailure);
    }
    drop(pending);
    maybe_schedule(operation_id, state)
}

fn data_loop(data: &mut UnixStream, state: &Arc<RuntimeState>) {
    loop {
        let frame = read_operation_frame(
            data,
            OperationFrameLaneV1::Data,
            state.connection_epoch,
            &state.policy,
        );
        let (header, payload) = match frame {
            Ok(frame) => frame,
            Err(error) => {
                if state.shutting_down.load(Ordering::Acquire)
                    && error.kind() != io::ErrorKind::InvalidData
                {
                    return;
                }
                let error = if error.kind() == io::ErrorKind::InvalidData {
                    RuntimeError::ProtocolFailure
                } else {
                    RuntimeError::WorkerLost
                };
                set_fatal(state, error);
                if let Ok(writer) = state.control_writer.lock() {
                    let _ = writer.shutdown(std::net::Shutdown::Both);
                }
                return;
            }
        };
        let result = match header.kind {
            OperationFrameKindV1::RequestChunk => accept_request_chunk(header, payload, state),
            OperationFrameKindV1::PortResponseChunk => {
                accept_port_response_chunk(header, payload, state)
            }
            _ => Err(RuntimeError::ProtocolFailure),
        };
        if let Err(error) = result {
            set_fatal(state, error);
            if let Ok(writer) = state.control_writer.lock() {
                let _ = writer.shutdown(std::net::Shutdown::Both);
            }
            return;
        }
    }
}

fn accept_request_chunk(
    header: OperationFrameHeaderV1,
    payload: Vec<u8>,
    state: &Arc<RuntimeState>,
) -> Result<(), RuntimeError> {
    if header.operation_id == 0 || header.correlation_id != 0 {
        return Err(RuntimeError::ProtocolFailure);
    }
    let mut pending = state
        .pending
        .lock()
        .map_err(|_| RuntimeError::ProtocolFailure)?;
    if !pending.contains_key(&header.operation_id)
        && pending.len()
            >= usize::from(state.policy.max_concurrent_operations)
                + usize::from(state.policy.max_queued_operations)
    {
        return Err(RuntimeError::ProtocolFailure);
    }
    let in_flight = pending
        .values()
        .map(|pending| pending.payload.len())
        .sum::<usize>();
    let assembly = pending.entry(header.operation_id).or_default();
    if assembly.payload_complete
        || assembly.payload.len().saturating_add(payload.len())
            > state.policy.max_private_payload_bytes as usize
        || in_flight.saturating_add(payload.len()) > state.policy.max_in_flight_data_bytes as usize
    {
        return Err(RuntimeError::ProtocolFailure);
    }
    assembly.payload.extend_from_slice(&payload);
    if header.flags & prisena_format_plugin_contract::OPERATION_FRAME_FINAL != 0 {
        assembly.payload_complete = true;
    }
    if let Some(start) = &assembly.start
        && (assembly.payload.len() != start.request_bytes as usize && assembly.payload_complete
            || assembly.payload.len() > start.request_bytes as usize)
    {
        return Err(RuntimeError::ProtocolFailure);
    }
    drop(pending);
    maybe_schedule(header.operation_id, state)
}

fn maybe_schedule(operation_id: u64, state: &Arc<RuntimeState>) -> Result<(), RuntimeError> {
    let ready = {
        let mut pending = state
            .pending
            .lock()
            .map_err(|_| RuntimeError::ProtocolFailure)?;
        let Some(assembly) = pending.get(&operation_id) else {
            return Ok(());
        };
        let Some(start) = &assembly.start else {
            return Ok(());
        };
        let expected_descriptors = start
            .grants
            .iter()
            .filter(|grant| grant.kind == OperationGrantKindV1::LocalFileRead)
            .count();
        if !assembly.payload_complete
            || assembly.payload.len() != start.request_bytes as usize
            || assembly.descriptors.len() != expected_descriptors
        {
            return Ok(());
        }
        pending.remove(&operation_id)
    };
    let Some(assembly) = ready else { return Ok(()) };
    let start = assembly.start.ok_or(RuntimeError::ProtocolFailure)?;
    let operation = state
        .operations
        .lock()
        .map_err(|_| RuntimeError::ProtocolFailure)?;
    let operation_state = operation
        .get(&operation_id)
        .ok_or(RuntimeError::ProtocolFailure)?;
    let declaration = state
        .declarations
        .get(&start.operation_key)
        .cloned()
        .ok_or(RuntimeError::ProtocolFailure)?;
    let job = RuntimeJob {
        operation_id,
        start,
        payload: assembly.payload,
        descriptors: assembly.descriptors,
        cancellation: Arc::clone(&operation_state.cancellation),
        revocation: Arc::clone(&operation_state.revocation),
        accounting: Arc::clone(&operation_state.accounting),
        declaration,
    };
    drop(operation);
    let sender = state
        .jobs
        .lock()
        .map_err(|_| RuntimeError::ProtocolFailure)?
        .clone()
        .ok_or(RuntimeError::WorkerLost)?;
    let (active, _) = &*state.active;
    *active.lock().map_err(|_| RuntimeError::ProtocolFailure)? += 1;
    if sender.try_send(job).is_err() {
        let mut active = active.lock().map_err(|_| RuntimeError::ProtocolFailure)?;
        *active = active.saturating_sub(1);
        return Err(RuntimeError::ProtocolFailure);
    }
    Ok(())
}

fn cancel_operation(
    operation_id: u64,
    correlation_id: u64,
    state: &Arc<RuntimeState>,
) -> Result<(), RuntimeError> {
    if operation_id == 0 || correlation_id != 0 {
        return Err(RuntimeError::ProtocolFailure);
    }
    let operations = state
        .operations
        .lock()
        .map_err(|_| RuntimeError::ProtocolFailure)?;
    if let Some(operation) = operations.get(&operation_id) {
        if !operation.cancellable {
            return Err(RuntimeError::ProtocolFailure);
        }
        operation.cancellation.store(true, Ordering::Release);
        return Ok(());
    }
    drop(operations);
    if state
        .terminal_operations
        .lock()
        .map_err(|_| RuntimeError::ProtocolFailure)?
        .contains(&operation_id)
    {
        Ok(())
    } else {
        Err(RuntimeError::ProtocolFailure)
    }
}

fn revoke_operation(
    operation_id: u64,
    correlation_id: u64,
    state: &Arc<RuntimeState>,
) -> Result<(), RuntimeError> {
    if operation_id == 0 || correlation_id != 0 {
        return Err(RuntimeError::ProtocolFailure);
    }
    let operations = state
        .operations
        .lock()
        .map_err(|_| RuntimeError::ProtocolFailure)?;
    if let Some(operation) = operations.get(&operation_id) {
        operation.revocation.store(true, Ordering::Release);
        return Ok(());
    }
    drop(operations);
    if state
        .terminal_operations
        .lock()
        .map_err(|_| RuntimeError::ProtocolFailure)?
        .contains(&operation_id)
    {
        Ok(())
    } else {
        Err(RuntimeError::ProtocolFailure)
    }
}

fn accept_port_response(
    operation_id: u64,
    correlation_id: u64,
    response: HostPortResponseV1,
    state: &Arc<RuntimeState>,
) -> Result<(), RuntimeError> {
    if operation_id == 0 || correlation_id == 0 || !valid_port_response(&response, &state.policy) {
        return Err(RuntimeError::ProtocolFailure);
    }
    let mut responses = state
        .port_responses
        .lock()
        .map_err(|_| RuntimeError::ProtocolFailure)?;
    let assembly = responses
        .get_mut(&(operation_id, correlation_id))
        .ok_or(RuntimeError::ProtocolFailure)?;
    if assembly.response.replace(response).is_some() {
        return Err(RuntimeError::ProtocolFailure);
    }
    let complete = complete_port_response(assembly)?;
    if complete {
        responses.remove(&(operation_id, correlation_id));
    }
    Ok(())
}

fn valid_port_response(response: &HostPortResponseV1, policy: &OperationProtocolPolicyV1) -> bool {
    match response {
        HostPortResponseV1::Bytes { bytes } => *bytes <= policy.data_chunk_bytes,
        HostPortResponseV1::Entries { entries } => {
            entries.len() <= usize::from(policy.max_list_entries)
                && entries.iter().all(|entry| {
                    entry.len() <= policy.max_relative_path_bytes
                        && !entry.contains(['\0', '\n', '\r'])
                })
        }
        HostPortResponseV1::Written { bytes } | HostPortResponseV1::HelperResult { bytes } => {
            *bytes <= policy.max_in_flight_data_bytes
        }
        HostPortResponseV1::Reservation {
            reservation_id,
            reserved,
        } => valid_owner_id(reservation_id) && parse_decimal(reserved).is_ok(),
        HostPortResponseV1::Settled { reservation_id } => valid_owner_id(reservation_id),
        HostPortResponseV1::Rejected { failure } => valid_owner_id(&failure.subject),
    }
}

fn accept_port_response_chunk(
    header: OperationFrameHeaderV1,
    payload: Vec<u8>,
    state: &Arc<RuntimeState>,
) -> Result<(), RuntimeError> {
    if header.operation_id == 0 || header.correlation_id == 0 {
        return Err(RuntimeError::ProtocolFailure);
    }
    let mut responses = state
        .port_responses
        .lock()
        .map_err(|_| RuntimeError::ProtocolFailure)?;
    let in_flight = responses
        .values()
        .map(|response| response.bytes.len())
        .sum::<usize>();
    let assembly = responses
        .get_mut(&(header.operation_id, header.correlation_id))
        .ok_or(RuntimeError::ProtocolFailure)?;
    if assembly.complete
        || assembly.bytes.len().saturating_add(payload.len())
            > state.policy.max_in_flight_data_bytes as usize
        || in_flight.saturating_add(payload.len()) > state.policy.max_in_flight_data_bytes as usize
    {
        return Err(RuntimeError::ProtocolFailure);
    }
    assembly.bytes.extend_from_slice(&payload);
    if header.flags & prisena_format_plugin_contract::OPERATION_FRAME_FINAL != 0 {
        assembly.complete = true;
    }
    let complete = complete_port_response(assembly)?;
    if complete {
        responses.remove(&(header.operation_id, header.correlation_id));
    }
    Ok(())
}

struct PortResponseAssembly {
    response: Option<HostPortResponseV1>,
    bytes: Vec<u8>,
    complete: bool,
    sender: Option<mpsc::Sender<Result<PortReply, OperationFailureV1>>>,
}

fn complete_port_response(assembly: &mut PortResponseAssembly) -> Result<bool, RuntimeError> {
    let Some(response) = &assembly.response else {
        return Ok(false);
    };
    let expected_bytes = match response {
        HostPortResponseV1::Bytes { bytes } | HostPortResponseV1::HelperResult { bytes } => *bytes,
        _ => 0,
    };
    if expected_bytes == 0 {
        assembly.complete = true;
    }
    if !assembly.complete {
        return Ok(false);
    }
    if assembly.bytes.len() != expected_bytes as usize {
        return Err(RuntimeError::ProtocolFailure);
    }
    let result = match response.clone() {
        HostPortResponseV1::Rejected { failure } => Err(failure),
        response => Ok(PortReply {
            response,
            bytes: std::mem::take(&mut assembly.bytes),
        }),
    };
    if let Some(sender) = assembly.sender.take() {
        let _ = sender.send(result);
    }
    Ok(true)
}

fn execute_job(job: RuntimeJob, shared: &RuntimeWorkerShared) {
    let subject = match &job.start.owner {
        OperationOwnerV1::Session { session_id, .. } => shared
            .candidates
            .lock()
            .ok()
            .and_then(|candidates| candidates.subject_for_session(session_id)),
        _ => None,
    };
    let context = OperationContext {
        operation_id: job.operation_id,
        start: job.start.clone(),
        descriptors: job
            .descriptors
            .into_iter()
            .map(|(key, descriptor)| (key, File::from(descriptor)))
            .collect(),
        cancellation: job.cancellation,
        revocation: job.revocation,
        accounting: job.accounting,
        next_request: AtomicU64::new(1),
        last_progress: Mutex::new(None),
        port_responses: Arc::clone(&shared.port_responses),
        control_writer: Arc::clone(&shared.control_writer),
        data_writer: Arc::clone(&shared.data_writer),
        policy: shared.policy,
        connection_epoch: shared.connection_epoch,
        subject,
    };
    let session_subject_missing =
        matches!(job.start.owner, OperationOwnerV1::Session { .. }) && context.subject.is_none();
    let outcome = if session_subject_missing {
        Err(failure(OperationFailureCodeV1::OwnerMismatch, "subject"))
    } else if let Err(error) = context.check_cancelled() {
        Err(error)
    } else {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            shared.adapter.invoke(
                &job.start.operation_key,
                &job.start.owner,
                &job.payload,
                &context,
            )
        }))
        .unwrap_or_else(|_| Err(failure(OperationFailureCodeV1::AdapterFailed, "adapter")))
    };
    let outcome = context.check_cancelled().map_or_else(Err, |_| outcome);
    match outcome {
        Ok(AdapterOutcome::Result(response)) => {
            if let Err(error) = context.rollback_open_reservations() {
                let _ = send_failure(job.operation_id, error, shared);
            } else if job.declaration.class
                == prisena_format_plugin_contract::OperationClassV1::Open
            {
                let _ = send_failure(
                    job.operation_id,
                    failure(OperationFailureCodeV1::CandidateMismatch, "candidate"),
                    shared,
                );
            } else if send_result(job.operation_id, &job.declaration, response, shared).is_err() {
                let _ = send_failure(
                    job.operation_id,
                    failure(OperationFailureCodeV1::ResourceExhausted, "data-lane"),
                    shared,
                );
            }
        }
        Ok(AdapterOutcome::PreparedCandidate {
            response,
            audit,
            subject,
        }) => {
            let audit_valid = job.declaration.class
                == prisena_format_plugin_contract::OperationClassV1::Open
                && valid_candidate_audit(&audit, &context);
            let prepared = audit_valid
                && shared
                    .candidates
                    .lock()
                    .ok()
                    .and_then(|mut candidates| {
                        candidates
                            .prepare(job.operation_id, audit.clone(), subject)
                            .ok()
                    })
                    .is_some();
            if prepared {
                let delivered = send_control_with(
                    &shared.control_writer,
                    shared.connection_epoch,
                    job.operation_id,
                    0,
                    &OperationControlMessageV1::PreparedCandidate {
                        audit: audit.clone(),
                    },
                    &shared.policy,
                )
                .and_then(|_| send_result(job.operation_id, &job.declaration, response, shared));
                if delivered.is_err() {
                    if let Ok(mut candidates) = shared.candidates.lock() {
                        let _ = candidates.abort(job.operation_id, &audit.candidate_id);
                    }
                    let _ = send_failure(
                        job.operation_id,
                        failure(OperationFailureCodeV1::ResourceExhausted, "data-lane"),
                        shared,
                    );
                }
            } else {
                let error = context
                    .rollback_open_reservations()
                    .err()
                    .unwrap_or_else(|| {
                        failure(OperationFailureCodeV1::CandidateMismatch, "candidate")
                    });
                let _ = send_failure(job.operation_id, error, shared);
            }
        }
        Err(error) => {
            let error = context.rollback_open_reservations().err().unwrap_or(error);
            let _ = send_failure(job.operation_id, error, shared);
        }
    }
    let accounting = context
        .accounting_snapshot()
        .unwrap_or_else(|_| OperationAccountingV1::zero());
    let _ = send_control_with(
        &shared.control_writer,
        shared.connection_epoch,
        job.operation_id,
        0,
        &OperationControlMessageV1::Drained { accounting },
        &shared.policy,
    );
    if let Ok(mut terminal) = shared.terminal_operations.lock() {
        terminal.insert(job.operation_id);
    }
    if let Ok(mut operations) = shared.operations.lock() {
        operations.remove(&job.operation_id);
    }
    let (active, condition) = &*shared.active;
    if let Ok(mut active) = active.lock() {
        *active = active.saturating_sub(1);
        condition.notify_all();
    }
}

fn valid_candidate_audit(audit: &CandidateAuditV1, context: &OperationContext) -> bool {
    let Ok(current) = parse_decimal(&audit.current_arena_bytes) else {
        return false;
    };
    let Ok(whole) = parse_decimal(&audit.whole_subject_bytes) else {
        return false;
    };
    let Ok(accounting) = context.accounting_snapshot() else {
        return false;
    };
    let Ok(retained) = parse_decimal(&accounting.retained_reserved_bytes) else {
        return false;
    };
    valid_owner_id(&audit.candidate_id)
        && current <= whole
        && whole <= retained
        && accounting.open_reservations == 0
        && audit.accounting_sha256 == operation_accounting_sha256(&accounting)
}

fn send_result(
    operation_id: u64,
    declaration: &OperationDeclarationV1,
    response: Vec<u8>,
    shared: &RuntimeWorkerShared,
) -> Result<(), RuntimeError> {
    if response.len() > declaration.max_response_bytes as usize {
        return send_failure(
            operation_id,
            failure(OperationFailureCodeV1::ResourceExhausted, "response"),
            shared,
        );
    }
    send_control_with(
        &shared.control_writer,
        shared.connection_epoch,
        operation_id,
        0,
        &OperationControlMessageV1::Result {
            response_schema_sha256: declaration.response_schema_sha256.clone(),
            bytes: response.len() as u32,
        },
        &shared.policy,
    )?;
    send_chunks_with(
        &shared.data_writer,
        shared.connection_epoch,
        operation_id,
        0,
        OperationFrameKindV1::ResultChunk,
        &response,
        &shared.policy,
    )
}

fn send_failure(
    operation_id: u64,
    mut error: OperationFailureV1,
    shared: &RuntimeWorkerShared,
) -> Result<(), RuntimeError> {
    if !valid_owner_id(&error.subject) {
        error.subject = "operation".into();
    }
    send_control_with(
        &shared.control_writer,
        shared.connection_epoch,
        operation_id,
        0,
        &OperationControlMessageV1::Failure { failure: error },
        &shared.policy,
    )
}

fn commit_candidate(
    operation_id: u64,
    correlation_id: u64,
    commit: CommitCandidateV1,
    state: &Arc<RuntimeState>,
) -> Result<(), RuntimeError> {
    if operation_id == 0
        || correlation_id != 0
        || !valid_owner_id(&commit.claim_id)
        || !valid_owner_id(&commit.session_id)
        || !state
            .terminal_operations
            .lock()
            .map_err(|_| RuntimeError::ProtocolFailure)?
            .contains(&operation_id)
    {
        return Err(RuntimeError::ProtocolFailure);
    }
    let mut candidates = state
        .candidates
        .lock()
        .map_err(|_| RuntimeError::ProtocolFailure)?;
    let acknowledgement = match candidates
        .committed_acknowledgement(operation_id, &commit)
        .map_err(|_| RuntimeError::ProtocolFailure)?
    {
        Some(acknowledgement) => acknowledgement,
        None => {
            let sequence = state
                .next_subject
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                    current.checked_add(1)
                })
                .map_err(|_| RuntimeError::ProtocolFailure)?;
            let subject_id = format!("subject-{}-{}", state.connection_epoch, sequence);
            candidates
                .commit(operation_id, &commit, subject_id)
                .map_err(|_| RuntimeError::ProtocolFailure)?
        }
    };
    drop(candidates);
    send_control(
        state,
        operation_id,
        0,
        &OperationControlMessageV1::CommitAcknowledged { acknowledgement },
    )
}

fn wait_for_drain(state: &Arc<RuntimeState>) -> Result<(), RuntimeError> {
    let deadline =
        std::time::Instant::now() + Duration::from_millis(state.policy.drain_timeout_millis);
    loop {
        let pending_empty = state
            .pending
            .lock()
            .map_err(|_| RuntimeError::ProtocolFailure)?
            .is_empty();
        let operations_empty = state
            .operations
            .lock()
            .map_err(|_| RuntimeError::ProtocolFailure)?
            .is_empty();
        let port_responses_empty = state
            .port_responses
            .lock()
            .map_err(|_| RuntimeError::ProtocolFailure)?
            .is_empty();
        let candidates_empty = {
            let candidates = state
                .candidates
                .lock()
                .map_err(|_| RuntimeError::ProtocolFailure)?;
            candidates.prepared_count() == 0 && candidates.committed_count() == 0
        };
        let (active, condition) = &*state.active;
        let active = active.lock().map_err(|_| RuntimeError::ProtocolFailure)?;
        if *active == 0
            && pending_empty
            && operations_empty
            && port_responses_empty
            && candidates_empty
        {
            return Ok(());
        }
        let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) else {
            return Err(RuntimeError::WorkerLost);
        };
        let _ = condition
            .wait_timeout(active, remaining.min(Duration::from_millis(10)))
            .map_err(|_| RuntimeError::ProtocolFailure)?;
    }
}

fn send_control(
    state: &RuntimeState,
    operation_id: u64,
    correlation_id: u64,
    message: &OperationControlMessageV1,
) -> Result<(), RuntimeError> {
    send_control_with(
        &state.control_writer,
        state.connection_epoch,
        operation_id,
        correlation_id,
        message,
        &state.policy,
    )
}

fn send_control_with(
    writer: &Arc<Mutex<UnixStream>>,
    connection_epoch: u64,
    operation_id: u64,
    correlation_id: u64,
    message: &OperationControlMessageV1,
    policy: &OperationProtocolPolicyV1,
) -> Result<(), RuntimeError> {
    let mut writer = writer.lock().map_err(|_| RuntimeError::TransportFailure)?;
    write_control(
        &mut writer,
        connection_epoch,
        operation_id,
        correlation_id,
        message,
        policy,
    )
    .map_err(|_| RuntimeError::TransportFailure)
}

fn send_chunks_with(
    writer: &Arc<Mutex<UnixStream>>,
    connection_epoch: u64,
    operation_id: u64,
    correlation_id: u64,
    kind: OperationFrameKindV1,
    bytes: &[u8],
    policy: &OperationProtocolPolicyV1,
) -> Result<(), RuntimeError> {
    if bytes.is_empty() {
        return Ok(());
    }
    let mut writer = writer.lock().map_err(|_| RuntimeError::TransportFailure)?;
    let chunks = bytes.chunks(policy.data_chunk_bytes as usize);
    let count = chunks.len();
    for (index, chunk) in chunks.enumerate() {
        write_operation_frame(
            &mut *writer,
            OperationFrameHeaderV1::data(
                kind,
                connection_epoch,
                operation_id,
                correlation_id,
                index + 1 == count,
            ),
            chunk,
            policy,
        )
        .map_err(|_| RuntimeError::TransportFailure)?;
    }
    Ok(())
}

fn read_control(
    reader: &mut UnixStream,
    connection_epoch: u64,
    policy: &OperationProtocolPolicyV1,
) -> io::Result<(OperationFrameHeaderV1, OperationControlMessageV1)> {
    let (header, payload) = read_operation_frame(
        reader,
        OperationFrameLaneV1::Control,
        connection_epoch,
        policy,
    )?;
    let message = serde_json::from_slice(&payload)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid control metadata"))?;
    Ok((header, message))
}

fn write_control(
    writer: &mut UnixStream,
    connection_epoch: u64,
    operation_id: u64,
    correlation_id: u64,
    message: &OperationControlMessageV1,
    policy: &OperationProtocolPolicyV1,
) -> io::Result<()> {
    let payload = serde_json::to_vec(message)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid control metadata"))?;
    write_operation_frame(
        writer,
        OperationFrameHeaderV1::control(connection_epoch, operation_id, correlation_id),
        &payload,
        policy,
    )
}

fn owner_matches(
    class: prisena_format_plugin_contract::OperationClassV1,
    owner: &OperationOwnerV1,
) -> bool {
    use prisena_format_plugin_contract::OperationClassV1;
    match (class, owner) {
        (
            OperationClassV1::Open,
            OperationOwnerV1::Opening {
                window_id,
                open_request_id,
            },
        ) => valid_owner_id(window_id) && valid_owner_id(open_request_id),
        (
            OperationClassV1::RetainedProjection
            | OperationClassV1::LiveRead
            | OperationClassV1::EngineExecution,
            OperationOwnerV1::Session {
                window_id,
                session_id,
            },
        ) => valid_owner_id(window_id) && valid_owner_id(session_id),
        (
            OperationClassV1::Generation,
            OperationOwnerV1::Generation {
                window_id,
                generation_id,
            },
        ) => valid_owner_id(window_id) && valid_owner_id(generation_id),
        (OperationClassV1::Control, OperationOwnerV1::Process { process_id }) => {
            valid_owner_id(process_id)
        }
        _ => false,
    }
}

fn valid_owner_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-'))
        && !value.contains("..")
}

fn grants_match(
    declaration: &OperationDeclarationV1,
    grants: &[prisena_format_plugin_contract::OperationGrantV1],
) -> bool {
    let expected = declaration
        .required_grants
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    let actual = grants
        .iter()
        .map(|grant| grant.kind)
        .collect::<BTreeSet<_>>();
    let grant_ids = grants
        .iter()
        .map(|grant| grant.grant_id.as_str())
        .collect::<BTreeSet<_>>();
    expected == actual
        && grants.len() == actual.len()
        && grants.len() == grant_ids.len()
        && grants.iter().all(|grant| valid_owner_id(&grant.grant_id))
}

fn set_fatal(state: &RuntimeState, error: RuntimeError) {
    if let Ok(mut fatal) = state.fatal.lock() {
        fatal.get_or_insert(error);
    }
}

fn failure(code: OperationFailureCodeV1, subject: &str) -> OperationFailureV1 {
    OperationFailureV1 {
        code,
        subject: subject.into(),
    }
}

struct RuntimeAccounting {
    budget: ParsedBudget,
    source_requested: u64,
    source_completed: u64,
    working_reserved: u64,
    retained_reserved: u64,
    output_completed: u64,
    host_requests: u16,
    reservations: BTreeMap<String, (AccountingAxisV1, u64)>,
}

struct ParsedBudget {
    source_bytes: u64,
    working_bytes: u64,
    retained_bytes: u64,
    output_bytes: u64,
    host_requests: u16,
}

impl RuntimeAccounting {
    fn new(
        budget: prisena_format_plugin_contract::OperationBudgetV1,
    ) -> Result<Self, RuntimeError> {
        Ok(Self {
            budget: ParsedBudget {
                source_bytes: parse_decimal(&budget.source_bytes)?,
                working_bytes: parse_decimal(&budget.working_bytes)?,
                retained_bytes: parse_decimal(&budget.retained_bytes)?,
                output_bytes: parse_decimal(&budget.output_bytes)?,
                host_requests: budget.host_requests,
            },
            source_requested: 0,
            source_completed: 0,
            working_reserved: 0,
            retained_reserved: 0,
            output_completed: 0,
            host_requests: 0,
            reservations: BTreeMap::new(),
        })
    }

    fn snapshot(&self) -> OperationAccountingV1 {
        OperationAccountingV1 {
            source_requested_bytes: self.source_requested.to_string(),
            source_completed_bytes: self.source_completed.to_string(),
            working_reserved_bytes: self.working_reserved.to_string(),
            retained_reserved_bytes: self.retained_reserved.to_string(),
            output_completed_bytes: self.output_completed.to_string(),
            host_requests: self.host_requests,
            open_reservations: self.reservations.len().min(u16::MAX as usize) as u16,
        }
    }
}

pub struct OperationContext {
    operation_id: u64,
    start: OperationStartV1,
    descriptors: BTreeMap<String, File>,
    cancellation: Arc<AtomicBool>,
    revocation: Arc<AtomicBool>,
    accounting: Arc<Mutex<RuntimeAccounting>>,
    next_request: AtomicU64,
    last_progress: Mutex<Option<Instant>>,
    port_responses: Arc<Mutex<BTreeMap<(u64, u64), PortResponseAssembly>>>,
    control_writer: Arc<Mutex<UnixStream>>,
    data_writer: Arc<Mutex<UnixStream>>,
    policy: OperationProtocolPolicyV1,
    connection_epoch: u64,
    subject: Option<WorkerSubject>,
}

struct PortReply {
    response: HostPortResponseV1,
    bytes: Vec<u8>,
}

impl OperationContext {
    /// Access the committed format-private value after the runtime has checked
    /// the host Session identity against the candidate commit.
    pub fn subject<T: Any + Send + Sync>(&self) -> Option<&T> {
        self.subject.as_ref()?.downcast_ref::<T>()
    }

    pub fn grant_id(&self, kind: OperationGrantKindV1) -> Result<&str, OperationFailureV1> {
        let mut matches = self.start.grants.iter().filter(|grant| grant.kind == kind);
        let grant = matches
            .next()
            .ok_or_else(|| failure(OperationFailureCodeV1::InvalidGrant, "grant"))?;
        if matches.next().is_some() {
            return Err(failure(OperationFailureCodeV1::InvalidGrant, "grant"));
        }
        Ok(&grant.grant_id)
    }

    pub fn cancelled(&self) -> bool {
        self.cancellation.load(Ordering::Acquire)
    }

    pub fn revoked(&self) -> bool {
        self.revocation.load(Ordering::Acquire)
    }

    pub fn check_cancelled(&self) -> Result<(), OperationFailureV1> {
        if self.revoked() {
            Err(failure(OperationFailureCodeV1::GrantRevoked, "grant"))
        } else if self.cancelled() {
            Err(failure(OperationFailureCodeV1::Cancelled, "operation"))
        } else {
            Ok(())
        }
    }

    pub fn report_progress(
        &self,
        phase: &str,
        completed: u64,
        total: Option<u64>,
    ) -> Result<(), OperationFailureV1> {
        self.check_cancelled()?;
        if !valid_owner_id(phase) || total.is_some_and(|total| completed > total) {
            return Err(failure(
                OperationFailureCodeV1::MalformedMetadata,
                "progress",
            ));
        }
        let now = Instant::now();
        let terminal = total == Some(completed);
        let mut last = self
            .last_progress
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::AdapterFailed, "progress"))?;
        if !terminal
            && last.is_some_and(|last| {
                now.saturating_duration_since(last)
                    < Duration::from_millis(self.policy.progress_interval_millis)
            })
        {
            return Ok(());
        }
        *last = Some(now);
        drop(last);
        send_control_with(
            &self.control_writer,
            self.connection_epoch,
            self.operation_id,
            0,
            &OperationControlMessageV1::Progress {
                phase: phase.into(),
                completed: completed.to_string(),
                total: total.map(|total| total.to_string()),
            },
            &self.policy,
        )
        .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "progress"))
    }

    pub fn read_local_file(
        &self,
        grant_id: &str,
        offset: u64,
        length: u32,
    ) -> Result<Vec<u8>, OperationFailureV1> {
        self.check_cancelled()?;
        if length == 0 || length > self.policy.data_chunk_bytes {
            return Err(failure(
                OperationFailureCodeV1::ResourceExhausted,
                "local-read",
            ));
        }
        let file = self
            .descriptors
            .get(grant_id)
            .ok_or_else(|| failure(OperationFailureCodeV1::InvalidGrant, "local-file"))?;
        let mut bytes = vec![0_u8; length as usize];
        let read = file
            .read_at(&mut bytes, offset)
            .map_err(|_| failure(OperationFailureCodeV1::SourceRejected, "local-file"))?;
        bytes.truncate(read);
        self.observe_source(u64::from(length), read as u64)?;
        self.check_cancelled()?;
        Ok(bytes)
    }

    pub fn read_remote(
        &self,
        grant_id: &str,
        offset: u64,
        length: u32,
    ) -> Result<Vec<u8>, OperationFailureV1> {
        if length == 0 || length > self.policy.data_chunk_bytes {
            return Err(failure(
                OperationFailureCodeV1::ResourceExhausted,
                "remote-read",
            ));
        }
        let reply = match self.port_request(
            HostPortRequestV1::RemoteRead {
                grant_id: grant_id.into(),
                offset: offset.to_string(),
                length,
            },
            None,
        ) {
            Ok(reply) => reply,
            Err(error) => {
                self.observe_source(u64::from(length), 0)?;
                return Err(error);
            }
        };
        if !matches!(reply.response, HostPortResponseV1::Bytes { .. }) {
            return Err(failure(
                OperationFailureCodeV1::MalformedMetadata,
                "remote-read",
            ));
        }
        self.observe_source(u64::from(length), reply.bytes.len() as u64)?;
        Ok(reply.bytes)
    }

    pub fn list_remote(
        &self,
        grant_id: &str,
        prefix: &str,
        limit: u16,
    ) -> Result<Vec<String>, OperationFailureV1> {
        let reply = self.port_request(
            HostPortRequestV1::RemoteList {
                grant_id: grant_id.into(),
                prefix: prefix.into(),
                limit,
            },
            None,
        )?;
        let HostPortResponseV1::Entries { entries } = reply.response else {
            return Err(failure(
                OperationFailureCodeV1::MalformedMetadata,
                "remote-list",
            ));
        };
        Ok(entries)
    }

    pub fn read_directory_file(
        &self,
        grant_id: &str,
        relative_path: &str,
        offset: u64,
        length: u32,
    ) -> Result<Vec<u8>, OperationFailureV1> {
        if length == 0 || length > self.policy.data_chunk_bytes {
            return Err(failure(
                OperationFailureCodeV1::ResourceExhausted,
                "directory-read",
            ));
        }
        let reply = match self.port_request(
            HostPortRequestV1::DirectoryRead {
                grant_id: grant_id.into(),
                relative_path: relative_path.into(),
                offset: offset.to_string(),
                length,
            },
            None,
        ) {
            Ok(reply) => reply,
            Err(error) => {
                self.observe_source(u64::from(length), 0)?;
                return Err(error);
            }
        };
        if !matches!(reply.response, HostPortResponseV1::Bytes { .. }) {
            return Err(failure(
                OperationFailureCodeV1::MalformedMetadata,
                "directory-read",
            ));
        }
        self.observe_source(u64::from(length), reply.bytes.len() as u64)?;
        Ok(reply.bytes)
    }

    pub fn write_output(
        &self,
        grant_id: &str,
        relative_path: &str,
        bytes: &[u8],
    ) -> Result<(), OperationFailureV1> {
        let length = u32::try_from(bytes.len())
            .map_err(|_| failure(OperationFailureCodeV1::ResourceExhausted, "output"))?;
        let reply = self.port_request(
            HostPortRequestV1::OutputWrite {
                grant_id: grant_id.into(),
                relative_path: relative_path.into(),
                bytes: length,
            },
            Some(bytes.to_vec()),
        )?;
        if !matches!(reply.response, HostPortResponseV1::Written { bytes } if bytes == length) {
            return Err(failure(OperationFailureCodeV1::MalformedMetadata, "output"));
        }
        let mut accounting = self
            .accounting
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::AdapterFailed, "accounting"))?;
        let next = accounting
            .output_completed
            .checked_add(u64::from(length))
            .ok_or_else(|| failure(OperationFailureCodeV1::AccountingRejected, "output"))?;
        if next > accounting.budget.output_bytes {
            return Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "output",
            ));
        }
        accounting.output_completed = next;
        drop(accounting);
        self.send_accounting()
    }

    pub fn invoke_helper(
        &self,
        grant_id: &str,
        helper_id: &str,
        request: &[u8],
    ) -> Result<Vec<u8>, OperationFailureV1> {
        let length = u32::try_from(request.len())
            .map_err(|_| failure(OperationFailureCodeV1::ResourceExhausted, "helper"))?;
        let reply = self.port_request(
            HostPortRequestV1::HelperInvoke {
                grant_id: grant_id.into(),
                helper_id: helper_id.into(),
                bytes: length,
            },
            Some(request.to_vec()),
        )?;
        if !matches!(reply.response, HostPortResponseV1::HelperResult { .. }) {
            return Err(failure(OperationFailureCodeV1::MalformedMetadata, "helper"));
        }
        Ok(reply.bytes)
    }

    pub fn reserve(
        &self,
        axis: AccountingAxisV1,
        amount: u64,
    ) -> Result<String, OperationFailureV1> {
        let reply = self.port_request(
            HostPortRequestV1::Reserve {
                axis,
                amount: amount.to_string(),
            },
            None,
        )?;
        let HostPortResponseV1::Reservation {
            reservation_id,
            reserved,
        } = reply.response
        else {
            return Err(failure(
                OperationFailureCodeV1::MalformedMetadata,
                "reservation",
            ));
        };
        if parse_decimal_failure(&reserved)? != amount {
            return Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "reservation",
            ));
        }
        let mut accounting = self
            .accounting
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::AdapterFailed, "accounting"))?;
        let next = match axis {
            AccountingAxisV1::WorkingBytes => accounting.working_reserved.checked_add(amount),
            AccountingAxisV1::RetainedBytes => accounting.retained_reserved.checked_add(amount),
        }
        .ok_or_else(|| failure(OperationFailureCodeV1::AccountingRejected, "reservation"))?;
        let maximum = match axis {
            AccountingAxisV1::WorkingBytes => accounting.budget.working_bytes,
            AccountingAxisV1::RetainedBytes => accounting.budget.retained_bytes,
        };
        if next > maximum {
            return Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "reservation",
            ));
        }
        if accounting
            .reservations
            .insert(reservation_id.clone(), (axis, amount))
            .is_some()
        {
            return Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "reservation",
            ));
        }
        match axis {
            AccountingAxisV1::WorkingBytes => accounting.working_reserved = next,
            AccountingAxisV1::RetainedBytes => accounting.retained_reserved = next,
        }
        drop(accounting);
        self.send_accounting()?;
        Ok(reservation_id)
    }

    pub fn settle(&self, reservation_id: &str, actual: u64) -> Result<(), OperationFailureV1> {
        self.settle_inner(reservation_id, actual, false)
    }

    fn settle_inner(
        &self,
        reservation_id: &str,
        actual: u64,
        allow_cancelled: bool,
    ) -> Result<(), OperationFailureV1> {
        let accounting = self
            .accounting
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::AdapterFailed, "accounting"))?;
        let (_, reserved) = accounting
            .reservations
            .get(reservation_id)
            .ok_or_else(|| failure(OperationFailureCodeV1::AccountingRejected, "settlement"))?;
        if actual > *reserved {
            return Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "settlement",
            ));
        }
        drop(accounting);
        let reply = self.port_request_inner(
            HostPortRequestV1::Settle {
                reservation_id: reservation_id.into(),
                actual: actual.to_string(),
            },
            None,
            allow_cancelled,
        )?;
        if !matches!(reply.response, HostPortResponseV1::Settled { reservation_id: ref value } if value == reservation_id)
        {
            return Err(failure(
                OperationFailureCodeV1::MalformedMetadata,
                "settlement",
            ));
        }
        self.accounting
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::AdapterFailed, "accounting"))?
            .reservations
            .remove(reservation_id)
            .ok_or_else(|| failure(OperationFailureCodeV1::AccountingRejected, "settlement"))?;
        self.send_accounting()
    }

    fn rollback_open_reservations(&self) -> Result<(), OperationFailureV1> {
        let reservations = self
            .accounting
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::AdapterFailed, "accounting"))?
            .reservations
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        for reservation in reservations {
            self.settle_inner(&reservation, 0, true)?;
        }
        Ok(())
    }

    pub fn accounting_snapshot(&self) -> Result<OperationAccountingV1, OperationFailureV1> {
        self.accounting
            .lock()
            .map(|accounting| accounting.snapshot())
            .map_err(|_| failure(OperationFailureCodeV1::AdapterFailed, "accounting"))
    }

    fn observe_source(&self, requested: u64, completed: u64) -> Result<(), OperationFailureV1> {
        let mut accounting = self
            .accounting
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::AdapterFailed, "accounting"))?;
        let next_requested = accounting
            .source_requested
            .checked_add(requested)
            .ok_or_else(|| failure(OperationFailureCodeV1::AccountingRejected, "source"))?;
        let next_completed = accounting
            .source_completed
            .checked_add(completed)
            .ok_or_else(|| failure(OperationFailureCodeV1::AccountingRejected, "source"))?;
        if completed > requested
            || next_requested > accounting.budget.source_bytes
            || next_completed > next_requested
        {
            return Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "source",
            ));
        }
        accounting.source_requested = next_requested;
        accounting.source_completed = next_completed;
        drop(accounting);
        self.send_accounting()
    }

    fn port_request(
        &self,
        request: HostPortRequestV1,
        bytes: Option<Vec<u8>>,
    ) -> Result<PortReply, OperationFailureV1> {
        self.port_request_inner(request, bytes, false)
    }

    fn port_request_inner(
        &self,
        request: HostPortRequestV1,
        bytes: Option<Vec<u8>>,
        allow_cancelled: bool,
    ) -> Result<PortReply, OperationFailureV1> {
        if !allow_cancelled {
            self.check_cancelled()?;
        }
        let declared_bytes = match &request {
            HostPortRequestV1::OutputWrite { bytes, .. }
            | HostPortRequestV1::HelperInvoke { bytes, .. } => *bytes as usize,
            _ => 0,
        };
        let actual_bytes = bytes.as_ref().map_or(0, Vec::len);
        if declared_bytes != actual_bytes
            || actual_bytes > self.policy.max_in_flight_data_bytes as usize
        {
            return Err(failure(
                OperationFailureCodeV1::ResourceExhausted,
                "port-payload",
            ));
        }
        let correlation_id = self.next_request.fetch_add(1, Ordering::Relaxed);
        if correlation_id == 0 {
            return Err(failure(
                OperationFailureCodeV1::ResourceExhausted,
                "request-id",
            ));
        }
        let (sender, receiver) = mpsc::channel();
        let mut responses = self
            .port_responses
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::AdapterFailed, "port"))?;
        if responses.len() >= self.policy.max_terminal_handles
            || responses.contains_key(&(self.operation_id, correlation_id))
        {
            return Err(failure(
                OperationFailureCodeV1::ResourceExhausted,
                "port-responses",
            ));
        }
        {
            let mut accounting = self
                .accounting
                .lock()
                .map_err(|_| failure(OperationFailureCodeV1::AdapterFailed, "accounting"))?;
            let next = accounting.host_requests.saturating_add(1);
            let reserved_cleanup = accounting
                .reservations
                .len()
                .saturating_add(usize::from(matches!(
                    &request,
                    HostPortRequestV1::Reserve { .. }
                )))
                .saturating_sub(usize::from(matches!(
                    &request,
                    HostPortRequestV1::Settle { .. }
                )));
            if next > accounting.budget.host_requests
                || usize::from(next).saturating_add(reserved_cleanup)
                    > usize::from(accounting.budget.host_requests)
            {
                return Err(failure(
                    OperationFailureCodeV1::AccountingRejected,
                    "host-requests",
                ));
            }
            accounting.host_requests = next;
        }
        responses.insert(
            (self.operation_id, correlation_id),
            PortResponseAssembly {
                response: None,
                bytes: Vec::new(),
                complete: false,
                sender: Some(sender),
            },
        );
        drop(responses);
        if send_control_with(
            &self.control_writer,
            self.connection_epoch,
            self.operation_id,
            correlation_id,
            &OperationControlMessageV1::PortRequest { request },
            &self.policy,
        )
        .is_err()
        {
            self.remove_port_response(correlation_id);
            return Err(failure(OperationFailureCodeV1::WorkerLost, "port"));
        }
        if let Some(bytes) = bytes
            && send_chunks_with(
                &self.data_writer,
                self.connection_epoch,
                self.operation_id,
                correlation_id,
                OperationFrameKindV1::PortRequestChunk,
                &bytes,
                &self.policy,
            )
            .is_err()
        {
            self.remove_port_response(correlation_id);
            return Err(failure(OperationFailureCodeV1::WorkerLost, "port"));
        }
        let deadline =
            std::time::Instant::now() + Duration::from_millis(self.start.deadline_millis);
        loop {
            if !allow_cancelled && let Err(error) = self.check_cancelled() {
                self.remove_port_response(correlation_id);
                return Err(error);
            }
            let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now()) else {
                self.remove_port_response(correlation_id);
                return Err(failure(OperationFailureCodeV1::DeadlineExceeded, "port"));
            };
            match receiver.recv_timeout(remaining.min(Duration::from_millis(10))) {
                Ok(result) => {
                    if !allow_cancelled && let Err(error) = self.check_cancelled() {
                        return Err(error);
                    }
                    return result;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.remove_port_response(correlation_id);
                    return Err(failure(OperationFailureCodeV1::WorkerLost, "port"));
                }
            }
        }
    }

    fn remove_port_response(&self, correlation_id: u64) {
        if let Ok(mut responses) = self.port_responses.lock()
            && let Some(response) = responses.get_mut(&(self.operation_id, correlation_id))
        {
            response.sender = None;
        }
    }

    fn send_accounting(&self) -> Result<(), OperationFailureV1> {
        let accounting = self.accounting_snapshot()?;
        send_control_with(
            &self.control_writer,
            self.connection_epoch,
            self.operation_id,
            0,
            &OperationControlMessageV1::Accounting { accounting },
            &self.policy,
        )
        .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "accounting"))
    }
}

fn parse_decimal(value: &str) -> Result<u64, RuntimeError> {
    if value.is_empty()
        || (value.len() > 1 && value.starts_with('0'))
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(RuntimeError::ProtocolFailure);
    }
    value.parse().map_err(|_| RuntimeError::ProtocolFailure)
}

fn parse_decimal_failure(value: &str) -> Result<u64, OperationFailureV1> {
    parse_decimal(value).map_err(|_| failure(OperationFailureCodeV1::MalformedMetadata, "decimal"))
}
