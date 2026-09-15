use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CString;
use std::fs::File;
use std::io::{self, Write};
use std::mem;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::FileExt;
use std::os::unix::net::UnixStream;
use std::path::{Component, Path};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use prisena_format_plugin_contract::{
    AccountingAxisV1, ArtifactIdentity, CandidateAuditV1, CommitAcknowledgedV1, CommitCandidateV1,
    DescriptorAccessV1, HostPortRequestV1, HostPortResponseV1, OperationAccountingV1,
    OperationBudgetV1, OperationCatalogV1, OperationClassV1, OperationConnectV1,
    OperationContractIdentity, OperationControlMessageV1, OperationDeclarationV1,
    OperationFailureCodeV1, OperationFailureV1, OperationFrameHeaderV1, OperationFrameKindV1,
    OperationFrameLaneV1, OperationGrantKindV1, OperationGrantV1, OperationOwnerV1,
    OperationProtocolPolicyV1, OperationStartV1, Sha256Digest, candidate_audit_sha256,
    managed_operation_protocol_policy_v1, operation_accounting_sha256, operation_catalog_sha256,
    read_operation_frame, validate_operation_catalog_v1, write_operation_frame,
};

const NONCE_BYTES: usize = 32;
const MAX_PORT_THREADS: usize = 64;

pub trait RemoteSourcePort: Send + Sync + 'static {
    fn read_range(&self, offset: u64, length: u32) -> io::Result<Vec<u8>>;
    fn list(&self, prefix: &str, limit: u16) -> io::Result<Vec<String>>;
    /// Signal every in-flight call to stop. This method must be idempotent and
    /// return promptly; operation drain still waits for the call itself to return.
    fn revoke(&self);
}

pub trait HelperPort: Send + Sync + 'static {
    fn invoke(&self, request: &[u8]) -> io::Result<Vec<u8>>;
    /// Signal the owned helper and its descendants to stop. This method must be
    /// idempotent, return promptly, and make `invoke` return only after descendant
    /// drain.
    fn revoke(&self);
}

pub enum HostGrant {
    LocalFileRead(File),
    LocalDirectoryRead {
        directory: File,
        allowed_files: BTreeSet<String>,
    },
    RemoteRead(Arc<dyn RemoteSourcePort>),
    OutputTransaction(File),
    Helper {
        helper_id: String,
        port: Arc<dyn HelperPort>,
    },
    Spill(File),
}

impl HostGrant {
    fn kind(&self) -> OperationGrantKindV1 {
        match self {
            Self::LocalFileRead(_) => OperationGrantKindV1::LocalFileRead,
            Self::LocalDirectoryRead { .. } => OperationGrantKindV1::LocalDirectoryRead,
            Self::RemoteRead(_) => OperationGrantKindV1::RemoteRead,
            Self::OutputTransaction(_) => OperationGrantKindV1::OutputTransaction,
            Self::Helper { .. } => OperationGrantKindV1::Helper,
            Self::Spill(_) => OperationGrantKindV1::Spill,
        }
    }
}

pub struct WorkerConnectionConfig {
    pub operation_contract: OperationContractIdentity,
    pub operation_catalog: OperationCatalogV1,
    pub artifact: ArtifactIdentity,
    pub launch_nonce: String,
    pub process_epoch: String,
    pub connection_epoch: u64,
    pub selected_function_ids: BTreeSet<String>,
    pub policy: OperationProtocolPolicyV1,
}

pub struct HostOperationRequest {
    pub operation_key: String,
    pub owner: OperationOwnerV1,
    pub private_request: Vec<u8>,
    pub budget: OperationBudgetV1,
    pub grants: Vec<HostGrant>,
    pub deadline: Duration,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostOperationOutcome {
    pub operation_id: u64,
    pub private_response: Vec<u8>,
    pub accounting: OperationAccountingV1,
    pub candidate: Option<CandidateAuditV1>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HostOperationProgress {
    pub phase: String,
    pub completed: String,
    pub total: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkerConnectionError {
    InvalidConfiguration,
    HandshakeTimeout,
    HandshakeMismatch,
    ProtocolFailure,
    WorkerLost,
}

pub struct WorkerConnection {
    inner: Arc<ConnectionInner>,
    readers: Mutex<Vec<thread::JoinHandle<()>>>,
}

struct ConnectionInner {
    config: ConnectionConfig,
    declarations: BTreeMap<String, OperationDeclarationV1>,
    control_writer: Mutex<UnixStream>,
    data_writer: Mutex<UnixStream>,
    admission: Mutex<()>,
    operations: Mutex<BTreeMap<u64, Arc<HostOperationState>>>,
    terminal_operations: Mutex<BTreeSet<u64>>,
    request_assemblies: Mutex<BTreeMap<(u64, u64), PortRequestAssembly>>,
    next_operation: AtomicU64,
    in_flight_result_bytes: Arc<InFlightResultBytes>,
    live: AtomicBool,
    closing: AtomicBool,
    port_threads: AtomicUsize,
    stopped: Mutex<Option<mpsc::Sender<(String, bool)>>>,
}

struct ConnectionConfig {
    operation_contract: OperationContractIdentity,
    operation_catalog_sha256: Sha256Digest,
    connection_epoch: u64,
    selected_function_ids: BTreeSet<String>,
    policy: OperationProtocolPolicyV1,
}

struct HostOperationState {
    events: mpsc::Sender<HostEvent>,
    authority: Mutex<OperationAuthority>,
    ledger: Mutex<HostLedger>,
    seen_requests: Mutex<BTreeSet<u64>>,
    port_drain: Mutex<HostPortDrain>,
    last_progress: Mutex<Option<Instant>>,
    revoked: AtomicBool,
    terminal: AtomicBool,
    candidate_audit: Mutex<Option<CandidateAuditV1>>,
    committed_subject: Mutex<Option<CommitAcknowledgedV1>>,
    commit_waiter: Mutex<Option<mpsc::Sender<CommitAcknowledgedV1>>>,
}

#[derive(Default)]
struct HostPortDrain {
    active: usize,
    worker_drained: Option<OperationAccountingV1>,
}

struct OperationAuthority {
    grants: BTreeMap<String, HostGrant>,
}

struct PortRequestAssembly {
    request: Option<HostPortRequestV1>,
    bytes: Vec<u8>,
    complete: bool,
}

enum HostEvent {
    Result {
        schema: Sha256Digest,
        bytes: u32,
    },
    ResultChunk {
        bytes: AccountedChunk,
        final_chunk: bool,
    },
    Failure(OperationFailureV1),
    Candidate(CandidateAuditV1),
    Progress(HostOperationProgress),
    Drained(OperationAccountingV1),
    Lost,
}

struct AccountedChunk {
    bytes: Vec<u8>,
    in_flight: Arc<InFlightResultBytes>,
}

impl Drop for AccountedChunk {
    fn drop(&mut self) {
        if let Ok(mut in_flight) = self.in_flight.bytes.lock() {
            *in_flight = in_flight.saturating_sub(self.bytes.len());
            self.in_flight.available.notify_all();
        }
    }
}

#[derive(Default)]
struct InFlightResultBytes {
    bytes: Mutex<usize>,
    available: std::sync::Condvar,
}

impl WorkerConnection {
    pub fn operation_declarations(&self) -> impl ExactSizeIterator<Item = &OperationDeclarationV1> {
        self.inner.declarations.values()
    }

    pub fn is_live(&self) -> bool {
        self.inner.live.load(Ordering::Acquire) && !self.inner.closing.load(Ordering::Acquire)
    }

    pub fn connect(
        mut control: UnixStream,
        data: UnixStream,
        config: WorkerConnectionConfig,
    ) -> Result<Self, WorkerConnectionError> {
        if config.connection_epoch == 0
            || !streams_are_distinct(&control, &data).unwrap_or(false)
            || config.policy != managed_operation_protocol_policy_v1()
            || validate_operation_catalog_v1(
                &config.operation_catalog,
                &config.operation_contract,
                &config.policy,
            )
            .is_err()
            || config.operation_catalog.operations.iter().any(|operation| {
                !config
                    .selected_function_ids
                    .contains(&operation.function_id)
            })
        {
            return Err(WorkerConnectionError::InvalidConfiguration);
        }
        let connection_nonce =
            random_nonce().map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        let expected = OperationConnectV1 {
            operation_contract: config.operation_contract.clone(),
            operation_catalog_sha256: operation_catalog_sha256(&config.operation_catalog),
            artifact: config.artifact.clone(),
            launch_nonce: config.launch_nonce.clone(),
            process_epoch: config.process_epoch.clone(),
            connection_nonce,
        };
        control
            .set_read_timeout(Some(Duration::from_millis(
                config.policy.drain_timeout_millis,
            )))
            .map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        control
            .set_write_timeout(Some(Duration::from_millis(
                config.policy.drain_timeout_millis,
            )))
            .map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        write_control(
            &mut control,
            config.connection_epoch,
            0,
            0,
            &OperationControlMessageV1::ConnectRequest {
                connect: expected.clone(),
            },
            &config.policy,
        )
        .map_err(|_| WorkerConnectionError::HandshakeTimeout)?;
        let (header, hello) = read_control(&mut control, config.connection_epoch, &config.policy)
            .map_err(|error| {
            if matches!(
                error.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ) {
                WorkerConnectionError::HandshakeTimeout
            } else {
                WorkerConnectionError::ProtocolFailure
            }
        })?;
        if header.operation_id != 0
            || header.correlation_id != 0
            || hello != (OperationControlMessageV1::ConnectHello { connect: expected })
        {
            return Err(WorkerConnectionError::HandshakeMismatch);
        }
        control
            .set_read_timeout(None)
            .and_then(|_| {
                control.set_write_timeout(Some(Duration::from_millis(
                    config.policy.drain_timeout_millis,
                )))
            })
            .map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        data.set_write_timeout(Some(Duration::from_millis(100)))
            .map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        let control_reader = control
            .try_clone()
            .map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        let data_reader = data
            .try_clone()
            .map_err(|_| WorkerConnectionError::InvalidConfiguration)?;
        let operation_catalog_sha256 = operation_catalog_sha256(&config.operation_catalog);
        let inner = Arc::new(ConnectionInner {
            declarations: config
                .operation_catalog
                .operations
                .into_iter()
                .map(|operation| (operation.operation_key.clone(), operation))
                .collect(),
            config: ConnectionConfig {
                operation_contract: config.operation_contract,
                operation_catalog_sha256,
                connection_epoch: config.connection_epoch,
                selected_function_ids: config.selected_function_ids,
                policy: config.policy,
            },
            control_writer: Mutex::new(control),
            data_writer: Mutex::new(data),
            admission: Mutex::new(()),
            operations: Mutex::new(BTreeMap::new()),
            terminal_operations: Mutex::new(BTreeSet::new()),
            request_assemblies: Mutex::new(BTreeMap::new()),
            next_operation: AtomicU64::new(1),
            in_flight_result_bytes: Arc::new(InFlightResultBytes::default()),
            live: AtomicBool::new(true),
            closing: AtomicBool::new(false),
            port_threads: AtomicUsize::new(0),
            stopped: Mutex::new(None),
        });
        let control_inner = Arc::downgrade(&inner);
        let data_inner = Arc::downgrade(&inner);
        let readers = vec![
            thread::spawn(move || host_control_loop(control_reader, control_inner)),
            thread::spawn(move || host_data_loop(data_reader, data_inner)),
        ];
        Ok(Self {
            inner,
            readers: Mutex::new(readers),
        })
    }

    pub fn begin_call(
        &self,
        request: HostOperationRequest,
    ) -> Result<WorkerCall, OperationFailureV1> {
        let _admission = self
            .inner
            .admission
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
        if !self.inner.live.load(Ordering::Acquire) || self.inner.closing.load(Ordering::Acquire) {
            return Err(failure(OperationFailureCodeV1::WorkerLost, "worker"));
        }
        let declaration = self
            .inner
            .declarations
            .get(&request.operation_key)
            .cloned()
            .ok_or_else(|| failure(OperationFailureCodeV1::UnknownOperation, "operation"))?;
        if !self
            .inner
            .config
            .selected_function_ids
            .contains(&declaration.function_id)
        {
            return Err(failure(
                OperationFailureCodeV1::OperationNotSelected,
                "operation",
            ));
        }
        if !owner_matches(declaration.class, &request.owner) {
            return Err(failure(OperationFailureCodeV1::OwnerMismatch, "owner"));
        }
        if request.private_request.len() > declaration.max_request_bytes as usize {
            return Err(failure(
                OperationFailureCodeV1::ResourceExhausted,
                "request",
            ));
        }
        let deadline_millis = u64::try_from(request.deadline.as_millis())
            .ok()
            .filter(|value| {
                *value > 0 && *value <= self.inner.config.policy.default_deadline_millis
            })
            .ok_or_else(|| failure(OperationFailureCodeV1::DeadlineExceeded, "deadline"))?;
        if request.budget.host_requests > self.inner.config.policy.max_host_requests_per_operation {
            return Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "host-requests",
            ));
        }
        let budget = ParsedBudget::parse(&request.budget)?;
        let kinds = request
            .grants
            .iter()
            .map(HostGrant::kind)
            .collect::<BTreeSet<_>>();
        let required = declaration
            .required_grants
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if kinds != required || request.grants.len() != kinds.len() {
            return Err(failure(
                OperationFailureCodeV1::InvalidGrant,
                "grant-closure",
            ));
        }
        for grant in &request.grants {
            validate_grant(grant)?;
        }
        let operation_id = self
            .inner
            .next_operation
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current.checked_add(1)
            })
            .map_err(|_| failure(OperationFailureCodeV1::ResourceExhausted, "operation-id"))?;
        let (events, receiver) = mpsc::channel();
        let mut grants = BTreeMap::new();
        let mut descriptors = Vec::new();
        let mut declarations = Vec::new();
        for (index, grant) in request.grants.into_iter().enumerate() {
            let grant_id = format!("grant-{operation_id}-{}", index + 1);
            if let HostGrant::LocalFileRead(file) = &grant {
                descriptors.push((
                    grant_id.clone(),
                    file.try_clone()
                        .map_err(|_| failure(OperationFailureCodeV1::InvalidGrant, "local-file"))?,
                ));
            }
            declarations.push(OperationGrantV1 {
                grant_id: grant_id.clone(),
                kind: grant.kind(),
            });
            grants.insert(grant_id, grant);
        }
        let state = Arc::new(HostOperationState {
            events,
            authority: Mutex::new(OperationAuthority { grants }),
            ledger: Mutex::new(HostLedger::new(budget)),
            seen_requests: Mutex::new(BTreeSet::new()),
            port_drain: Mutex::new(HostPortDrain::default()),
            last_progress: Mutex::new(None),
            revoked: AtomicBool::new(false),
            terminal: AtomicBool::new(false),
            candidate_audit: Mutex::new(None),
            committed_subject: Mutex::new(None),
            commit_waiter: Mutex::new(None),
        });
        {
            if self
                .inner
                .terminal_operations
                .lock()
                .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?
                .len()
                >= self.inner.config.policy.max_terminal_handles
            {
                return Err(failure(
                    OperationFailureCodeV1::ResourceExhausted,
                    "terminal-operations",
                ));
            }
            let mut operations = self
                .inner
                .operations
                .lock()
                .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
            let maximum = usize::from(self.inner.config.policy.max_concurrent_operations)
                + usize::from(self.inner.config.policy.max_queued_operations);
            let active = operations
                .values()
                .filter(|operation| !operation.terminal.load(Ordering::Acquire))
                .count();
            if operations.len() >= self.inner.config.policy.max_terminal_handles
                || active >= maximum
                || operations.insert(operation_id, state).is_some()
            {
                return Err(failure(
                    OperationFailureCodeV1::ResourceExhausted,
                    "operations",
                ));
            }
        }
        let start = OperationStartV1 {
            operation_contract: self.inner.config.operation_contract.clone(),
            operation_catalog_sha256: self.inner.config.operation_catalog_sha256.clone(),
            operation_key: declaration.operation_key.clone(),
            function_id: declaration.function_id.clone(),
            class: declaration.class,
            owner: request.owner,
            request_schema_sha256: declaration.request_schema_sha256.clone(),
            request_bytes: request.private_request.len() as u32,
            deadline_millis,
            budget: request.budget,
            grants: declarations,
        };
        if let Err(error) =
            self.send_start(operation_id, &start, &request.private_request, descriptors)
        {
            self.inner
                .operations
                .lock()
                .ok()
                .and_then(|mut operations| operations.remove(&operation_id));
            mark_lost(&self.inner);
            return Err(error);
        }
        Ok(WorkerCall {
            inner: Arc::clone(&self.inner),
            operation_id,
            declaration,
            receiver: Some(receiver),
            deadline: Instant::now() + request.deadline,
            completed: false,
            candidate: None,
            retain_operation: false,
        })
    }

    pub fn call(
        &self,
        request: HostOperationRequest,
    ) -> Result<HostOperationOutcome, OperationFailureV1> {
        self.begin_call(request)?.wait()
    }

    pub fn commit_candidate(
        &self,
        operation_id: u64,
        audit: &CandidateAuditV1,
        claim_id: &str,
        session_id: &str,
    ) -> Result<CommitAcknowledgedV1, OperationFailureV1> {
        let _admission = self
            .inner
            .admission
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
        if self.inner.closing.load(Ordering::Acquire) {
            return Err(failure(OperationFailureCodeV1::Shutdown, "worker"));
        }
        if !valid_owner_id(claim_id) || !valid_owner_id(session_id) {
            return Err(failure(OperationFailureCodeV1::CandidateMismatch, "claim"));
        }
        let operation = operation(&self.inner, operation_id)
            .map_err(|_| failure(OperationFailureCodeV1::CandidateMismatch, "candidate"))?;
        if !operation.terminal.load(Ordering::Acquire)
            || operation
                .candidate_audit
                .lock()
                .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "candidate"))?
                .as_ref()
                != Some(audit)
            || operation
                .committed_subject
                .lock()
                .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "candidate"))?
                .as_ref()
                .is_some_and(|committed| {
                    committed.claim_id != claim_id || committed.session_id != session_id
                })
        {
            return Err(failure(
                OperationFailureCodeV1::CandidateMismatch,
                "candidate",
            ));
        }
        let (sender, receiver) = mpsc::channel();
        {
            let mut waiter = operation
                .commit_waiter
                .lock()
                .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
            if waiter.replace(sender).is_some() {
                return Err(failure(OperationFailureCodeV1::CandidateMismatch, "commit"));
            }
        }
        let commit = CommitCandidateV1 {
            candidate_id: audit.candidate_id.clone(),
            audit_sha256: candidate_audit_sha256(audit),
            claim_id: claim_id.into(),
            session_id: session_id.into(),
        };
        if let Err(error) = send_control(
            &self.inner,
            operation_id,
            0,
            &OperationControlMessageV1::CommitCandidate {
                commit: commit.clone(),
            },
        ) {
            operation
                .commit_waiter
                .lock()
                .ok()
                .and_then(|mut waiter| waiter.take());
            return Err(error);
        }
        let acknowledgement = match receiver.recv_timeout(Duration::from_millis(
            self.inner.config.policy.drain_timeout_millis,
        )) {
            Ok(acknowledgement) => acknowledgement,
            Err(_) => {
                if let Ok(mut waiter) = operation.commit_waiter.lock() {
                    waiter.take();
                }
                mark_lost(&self.inner);
                return Err(failure(OperationFailureCodeV1::WorkerLost, "commit"));
            }
        };
        if acknowledgement.candidate_id != commit.candidate_id
            || acknowledgement.claim_id != commit.claim_id
            || acknowledgement.session_id != commit.session_id
            || !valid_owner_id(&acknowledgement.subject_id)
        {
            return Err(failure(OperationFailureCodeV1::CandidateMismatch, "commit"));
        }
        let mut committed = operation
            .committed_subject
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "commit"))?;
        if committed
            .as_ref()
            .is_some_and(|existing| existing != &acknowledgement)
        {
            return Err(failure(OperationFailureCodeV1::CandidateMismatch, "commit"));
        }
        *committed = Some(acknowledgement.clone());
        Ok(acknowledgement)
    }

    pub fn abort_candidate(
        &self,
        operation_id: u64,
        candidate_id: &str,
    ) -> Result<(), OperationFailureV1> {
        let _admission = self
            .inner
            .admission
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
        if self.inner.closing.load(Ordering::Acquire) {
            return Err(failure(OperationFailureCodeV1::Shutdown, "worker"));
        }
        let operation = operation(&self.inner, operation_id)
            .map_err(|_| failure(OperationFailureCodeV1::CandidateMismatch, "candidate"))?;
        if operation
            .candidate_audit
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "candidate"))?
            .as_ref()
            .is_none_or(|audit| audit.candidate_id != candidate_id)
            || operation
                .committed_subject
                .lock()
                .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "candidate"))?
                .is_some()
        {
            return Err(failure(
                OperationFailureCodeV1::CandidateMismatch,
                "candidate",
            ));
        }
        send_control(
            &self.inner,
            operation_id,
            0,
            &OperationControlMessageV1::AbortCandidate {
                candidate_id: candidate_id.into(),
            },
        )?;
        self.inner
            .operations
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?
            .remove(&operation_id)
            .ok_or_else(|| failure(OperationFailureCodeV1::CandidateMismatch, "candidate"))?;
        Ok(())
    }

    pub fn release_subject(
        &self,
        operation_id: u64,
        subject_id: &str,
    ) -> Result<(), OperationFailureV1> {
        let _admission = self
            .inner
            .admission
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
        if self.inner.closing.load(Ordering::Acquire) {
            return Err(failure(OperationFailureCodeV1::Shutdown, "worker"));
        }
        let operation = operation(&self.inner, operation_id)
            .map_err(|_| failure(OperationFailureCodeV1::CandidateMismatch, "subject"))?;
        if operation
            .committed_subject
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "subject"))?
            .as_ref()
            .is_none_or(|committed| committed.subject_id != subject_id)
        {
            return Err(failure(
                OperationFailureCodeV1::CandidateMismatch,
                "subject",
            ));
        }
        send_control(
            &self.inner,
            operation_id,
            0,
            &OperationControlMessageV1::ReleaseSubject {
                subject_id: subject_id.into(),
            },
        )?;
        self.inner
            .operations
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?
            .remove(&operation_id)
            .ok_or_else(|| failure(OperationFailureCodeV1::CandidateMismatch, "subject"))?;
        Ok(())
    }

    fn send_start(
        &self,
        operation_id: u64,
        start: &OperationStartV1,
        private_request: &[u8],
        descriptors: Vec<(String, File)>,
    ) -> Result<(), OperationFailureV1> {
        let mut control = self
            .inner
            .control_writer
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
        write_control(
            &mut control,
            self.inner.config.connection_epoch,
            operation_id,
            0,
            &OperationControlMessageV1::Start {
                start: start.clone(),
            },
            &self.inner.config.policy,
        )
        .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
        for (grant_id, descriptor) in descriptors {
            write_control(
                &mut control,
                self.inner.config.connection_epoch,
                operation_id,
                0,
                &OperationControlMessageV1::DescriptorGrant {
                    grant_id,
                    access: DescriptorAccessV1::ReadOnlyFile,
                },
                &self.inner.config.policy,
            )
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
            send_descriptor(&control, descriptor.as_raw_fd())
                .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
        }
        drop(control);
        send_chunks(
            &self.inner,
            operation_id,
            0,
            OperationFrameKindV1::RequestChunk,
            private_request,
        )
    }

    pub fn shutdown(&self) -> Result<(), WorkerConnectionError> {
        let admission = self
            .inner
            .admission
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        if self.inner.closing.swap(true, Ordering::AcqRel) {
            return if self.inner.live.load(Ordering::Acquire) {
                Err(WorkerConnectionError::ProtocolFailure)
            } else {
                Ok(())
            };
        }
        revoke_active_operations(&self.inner);
        release_terminal_subjects_for_shutdown(&self.inner)
            .map_err(|_| WorkerConnectionError::WorkerLost)?;
        let deadline =
            Instant::now() + Duration::from_millis(self.inner.config.policy.drain_timeout_millis);
        let nonce = random_nonce().map_err(|_| WorkerConnectionError::ProtocolFailure)?;
        let (sender, receiver) = mpsc::channel();
        *self
            .inner
            .stopped
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)? = Some(sender);
        send_control(
            &self.inner,
            0,
            0,
            &OperationControlMessageV1::Shutdown {
                shutdown_nonce: nonce.clone(),
            },
        )
        .map_err(|_| WorkerConnectionError::WorkerLost)?;
        drop(admission);
        let stopped = receiver
            .recv_timeout(
                deadline
                    .checked_duration_since(Instant::now())
                    .ok_or(WorkerConnectionError::WorkerLost)?,
            )
            .map_err(|_| WorkerConnectionError::WorkerLost)?;
        if stopped != (nonce, true) {
            return Err(WorkerConnectionError::ProtocolFailure);
        }
        wait_for_host_drain(&self.inner, deadline)?;
        self.close_and_join(true);
        Ok(())
    }

    /// Fence this connection immediately. The startup supervisor uses this
    /// before killing a failed worker process group so other host owners cannot
    /// retain a callable stale epoch.
    pub fn abort(&self) {
        self.inner.closing.store(true, Ordering::Release);
        self.close_and_join(false);
    }

    fn close_and_join(&self, graceful: bool) {
        if graceful {
            self.inner.live.store(false, Ordering::Release);
            self.inner.in_flight_result_bytes.available.notify_all();
        } else {
            mark_lost(&self.inner);
        }
        if let Ok(control) = self.inner.control_writer.lock() {
            let _ = control.shutdown(std::net::Shutdown::Both);
        }
        if let Ok(data) = self.inner.data_writer.lock() {
            let _ = data.shutdown(std::net::Shutdown::Both);
        }
        if let Ok(mut readers) = self.readers.lock() {
            for reader in readers.drain(..) {
                let _ = reader.join();
            }
        }
    }
}

impl Drop for WorkerConnection {
    fn drop(&mut self) {
        self.close_and_join(false);
    }
}

pub struct WorkerCall {
    inner: Arc<ConnectionInner>,
    operation_id: u64,
    declaration: OperationDeclarationV1,
    receiver: Option<mpsc::Receiver<HostEvent>>,
    deadline: Instant,
    completed: bool,
    candidate: Option<CandidateAuditV1>,
    retain_operation: bool,
}

#[derive(Clone)]
pub struct WorkerCallCancellation {
    inner: Arc<ConnectionInner>,
    operation_id: u64,
    cancellable: bool,
}

impl WorkerCallCancellation {
    pub fn operation_id(&self) -> u64 {
        self.operation_id
    }

    pub fn cancel(&self) -> Result<(), OperationFailureV1> {
        cancel_worker_operation(&self.inner, self.operation_id, self.cancellable)
    }
}

impl WorkerCall {
    pub fn operation_id(&self) -> u64 {
        self.operation_id
    }

    pub fn cancellation_handle(&self) -> WorkerCallCancellation {
        WorkerCallCancellation {
            inner: Arc::clone(&self.inner),
            operation_id: self.operation_id,
            cancellable: self.declaration.cancellable,
        }
    }

    pub fn cancel(&self) -> Result<(), OperationFailureV1> {
        self.cancellation_handle().cancel()
    }

    pub fn revoke(&self) -> Result<(), OperationFailureV1> {
        let _admission = self
            .inner
            .admission
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
        if self.inner.closing.load(Ordering::Acquire) {
            return Err(failure(OperationFailureCodeV1::Shutdown, "worker"));
        }
        let operation = operation(&self.inner, self.operation_id)
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
        if operation.terminal.load(Ordering::Acquire) {
            return Err(failure(OperationFailureCodeV1::CancelTooLate, "operation"));
        }
        operation.revoked.store(true, Ordering::Release);
        let sent = send_control(
            &self.inner,
            self.operation_id,
            0,
            &OperationControlMessageV1::Revoke {
                revocation_nonce: random_nonce()
                    .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?,
            },
        );
        revoke_grants(&operation);
        sent
    }

    pub fn wait(self) -> Result<HostOperationOutcome, OperationFailureV1> {
        self.wait_with_progress(|_| {})
    }

    pub fn wait_with_progress(
        mut self,
        mut observe: impl FnMut(HostOperationProgress),
    ) -> Result<HostOperationOutcome, OperationFailureV1> {
        let mut expected = None;
        let mut response = Vec::new();
        let mut final_chunk = false;
        let mut failure_value = None;
        let mut drained = None;
        loop {
            let Some(remaining) = self.deadline.checked_duration_since(Instant::now()) else {
                return self.deadline_and_drain();
            };
            let event = match self
                .receiver
                .as_ref()
                .expect("live call retains its event receiver")
                .recv_timeout(remaining)
            {
                Ok(event) => event,
                Err(mpsc::RecvTimeoutError::Timeout) => return self.deadline_and_drain(),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.completed = true;
                    return Err(failure(OperationFailureCodeV1::WorkerLost, "worker"));
                }
            };
            match event {
                HostEvent::Result { schema, bytes } => {
                    if expected.is_some()
                        || schema != self.declaration.response_schema_sha256
                        || bytes > self.declaration.max_response_bytes
                    {
                        return Err(failure(
                            OperationFailureCodeV1::PrivateSchemaMismatch,
                            "response",
                        ));
                    }
                    expected = Some(bytes as usize);
                    final_chunk |= bytes == 0;
                }
                HostEvent::ResultChunk {
                    bytes,
                    final_chunk: final_value,
                } => {
                    if final_chunk {
                        return Err(failure(OperationFailureCodeV1::MalformedFrame, "response"));
                    }
                    response.extend_from_slice(&bytes.bytes);
                    final_chunk = final_value;
                    if response.len() > self.declaration.max_response_bytes as usize {
                        return Err(failure(
                            OperationFailureCodeV1::ResourceExhausted,
                            "response",
                        ));
                    }
                }
                HostEvent::Failure(error) => {
                    if failure_value.replace(error).is_some() {
                        return Err(failure(
                            OperationFailureCodeV1::MalformedMetadata,
                            "failure",
                        ));
                    }
                }
                HostEvent::Candidate(candidate) => {
                    if self.declaration.class != OperationClassV1::Open
                        || self.candidate.replace(candidate).is_some()
                    {
                        return Err(failure(
                            OperationFailureCodeV1::CandidateMismatch,
                            "candidate",
                        ));
                    }
                }
                HostEvent::Progress(progress) => observe(progress),
                HostEvent::Drained(final_accounting) => {
                    if drained.replace(final_accounting).is_some() {
                        return Err(failure(OperationFailureCodeV1::MalformedMetadata, "drain"));
                    }
                }
                HostEvent::Lost => {
                    self.completed = true;
                    return Err(failure(OperationFailureCodeV1::WorkerLost, "worker"));
                }
            }
            if let Some(final_accounting) = drained.clone() {
                if let Some(error) = failure_value.take() {
                    self.completed = true;
                    return Err(error);
                }
                if expected == Some(response.len()) && final_chunk {
                    if self.declaration.class == OperationClassV1::Open && self.candidate.is_none()
                    {
                        self.completed = true;
                        return Err(failure(
                            OperationFailureCodeV1::CandidateMismatch,
                            "candidate",
                        ));
                    }
                    if self.candidate.as_ref().is_some_and(|audit| {
                        !candidate_matches_accounting(audit, &final_accounting)
                    }) {
                        if let Some(candidate) = &self.candidate {
                            let _ = send_control(
                                &self.inner,
                                self.operation_id,
                                0,
                                &OperationControlMessageV1::AbortCandidate {
                                    candidate_id: candidate.candidate_id.clone(),
                                },
                            );
                        }
                        self.completed = true;
                        return Err(failure(
                            OperationFailureCodeV1::CandidateMismatch,
                            "candidate-accounting",
                        ));
                    }
                    self.completed = true;
                    self.retain_operation = self.candidate.is_some();
                    return Ok(HostOperationOutcome {
                        operation_id: self.operation_id,
                        private_response: response,
                        accounting: final_accounting,
                        candidate: self.candidate.take(),
                    });
                }
            }
        }
    }

    fn deadline_and_drain(&mut self) -> Result<HostOperationOutcome, OperationFailureV1> {
        let _ = self.cancel();
        let deadline =
            Instant::now() + Duration::from_millis(self.inner.config.policy.drain_timeout_millis);
        loop {
            let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                mark_lost(&self.inner);
                self.completed = true;
                return Err(failure(
                    OperationFailureCodeV1::DeadlineExceeded,
                    "operation",
                ));
            };
            match self
                .receiver
                .as_ref()
                .expect("live call retains its event receiver")
                .recv_timeout(remaining)
            {
                Ok(HostEvent::Drained(_)) => {
                    self.completed = true;
                    return Err(failure(
                        OperationFailureCodeV1::DeadlineExceeded,
                        "operation",
                    ));
                }
                Ok(HostEvent::Lost) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.completed = true;
                    return Err(failure(OperationFailureCodeV1::WorkerLost, "worker"));
                }
                Ok(_) => continue,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    mark_lost(&self.inner);
                    self.completed = true;
                    return Err(failure(
                        OperationFailureCodeV1::DeadlineExceeded,
                        "operation",
                    ));
                }
            }
        }
    }
}

fn cancel_worker_operation(
    inner: &Arc<ConnectionInner>,
    operation_id: u64,
    cancellable: bool,
) -> Result<(), OperationFailureV1> {
    let _admission = inner
        .admission
        .lock()
        .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
    if inner.closing.load(Ordering::Acquire) {
        return Err(failure(OperationFailureCodeV1::Shutdown, "worker"));
    }
    if !cancellable {
        return Err(failure(OperationFailureCodeV1::CancelTooLate, "operation"));
    }
    let operation = operation(inner, operation_id)
        .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?;
    if operation.terminal.load(Ordering::Acquire) {
        return Err(failure(OperationFailureCodeV1::CancelTooLate, "operation"));
    }
    operation.revoked.store(true, Ordering::Release);
    let sent = send_control(
        inner,
        operation_id,
        0,
        &OperationControlMessageV1::Cancel {
            cancellation_nonce: random_nonce()
                .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?,
        },
    );
    revoke_grants(&operation);
    sent
}

fn wait_for_host_drain(
    inner: &ConnectionInner,
    deadline: Instant,
) -> Result<(), WorkerConnectionError> {
    loop {
        let assemblies_empty = inner
            .request_assemblies
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .is_empty();
        let operations_terminal = inner
            .operations
            .lock()
            .map_err(|_| WorkerConnectionError::ProtocolFailure)?
            .values()
            .all(|operation| operation.terminal.load(Ordering::Acquire));
        if inner.port_threads.load(Ordering::Acquire) == 0
            && assemblies_empty
            && operations_terminal
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            mark_lost(inner);
            return Err(WorkerConnectionError::WorkerLost);
        }
        thread::sleep(Duration::from_millis(2));
    }
}

fn candidate_matches_accounting(
    audit: &CandidateAuditV1,
    accounting: &OperationAccountingV1,
) -> bool {
    let Ok(current) = parse_decimal(&audit.current_arena_bytes) else {
        return false;
    };
    let Ok(whole) = parse_decimal(&audit.whole_subject_bytes) else {
        return false;
    };
    let Ok(retained) = parse_decimal(&accounting.retained_reserved_bytes) else {
        return false;
    };
    current <= whole
        && whole <= retained
        && accounting.open_reservations == 0
        && audit.accounting_sha256 == operation_accounting_sha256(accounting)
}

impl Drop for WorkerCall {
    fn drop(&mut self) {
        if !self.completed {
            let cancellable = self.declaration.cancellable;
            let _ = self.cancel();
            let Some(receiver) = self.receiver.take() else {
                mark_lost(&self.inner);
                return;
            };
            let inner = Arc::clone(&self.inner);
            let operation_id = self.operation_id;
            let wait = if cancellable {
                Duration::from_millis(inner.config.policy.drain_timeout_millis)
            } else {
                self.deadline
                    .saturating_duration_since(Instant::now())
                    .saturating_add(Duration::from_millis(
                        inner.config.policy.drain_timeout_millis,
                    ))
            };
            if thread::Builder::new()
                .name(format!("format-worker-drain-{operation_id}"))
                .spawn(move || drain_abandoned_call(inner, operation_id, receiver, wait))
                .is_err()
            {
                mark_lost(&self.inner);
            }
        } else if !self.retain_operation
            && let Ok(mut operations) = self.inner.operations.lock()
        {
            operations.remove(&self.operation_id);
        }
    }
}

fn drain_abandoned_call(
    inner: Arc<ConnectionInner>,
    operation_id: u64,
    receiver: mpsc::Receiver<HostEvent>,
    wait: Duration,
) {
    let deadline = Instant::now() + wait;
    let mut expected = None;
    let mut received = 0_usize;
    let mut final_chunk = false;
    let mut failed = false;
    let mut drained = false;
    loop {
        if drained && (failed || expected == Some(received) && final_chunk) {
            if let Ok(mut operations) = inner.operations.lock() {
                operations.remove(&operation_id);
            }
            return;
        }
        let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
            mark_lost(&inner);
            return;
        };
        match receiver.recv_timeout(remaining) {
            Ok(HostEvent::Result { bytes, .. }) => {
                expected = Some(bytes as usize);
                final_chunk |= bytes == 0;
            }
            Ok(HostEvent::ResultChunk {
                bytes,
                final_chunk: final_value,
            }) => {
                received = received.saturating_add(bytes.bytes.len());
                final_chunk = final_value;
            }
            Ok(HostEvent::Failure(_)) => failed = true,
            Ok(HostEvent::Candidate(candidate)) => {
                let _ = send_control(
                    &inner,
                    operation_id,
                    0,
                    &OperationControlMessageV1::AbortCandidate {
                        candidate_id: candidate.candidate_id,
                    },
                );
            }
            Ok(HostEvent::Progress(_)) => {}
            Ok(HostEvent::Drained(_)) => drained = true,
            Ok(HostEvent::Lost) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                mark_lost(&inner);
                return;
            }
        }
    }
}

fn host_control_loop(mut reader: UnixStream, inner: Weak<ConnectionInner>) {
    loop {
        let Some(inner) = inner.upgrade() else { return };
        let frame = read_control(
            &mut reader,
            inner.config.connection_epoch,
            &inner.config.policy,
        );
        let (header, message) = match frame {
            Ok(frame) => frame,
            Err(error) => {
                if inner.closing.load(Ordering::Acquire) && shutdown_eof(&error) {
                    return;
                }
                mark_lost(&inner);
                return;
            }
        };
        if !valid_worker_control_correlation(&header, &message) {
            mark_lost(&inner);
            return;
        }
        let result = match message {
            OperationControlMessageV1::Accounting { accounting } => {
                observe_accounting(&inner, header.operation_id, accounting).map(|_| ())
            }
            OperationControlMessageV1::PortRequest { request } => {
                accept_port_request(&inner, header.operation_id, header.correlation_id, request)
            }
            OperationControlMessageV1::Result {
                response_schema_sha256,
                bytes,
            } => operation(&inner, header.operation_id).and_then(|operation| {
                send_event(
                    &operation,
                    HostEvent::Result {
                        schema: response_schema_sha256,
                        bytes,
                    },
                )
            }),
            OperationControlMessageV1::Failure { failure } => {
                if !valid_owner_id(&failure.subject) {
                    Err(())
                } else {
                    operation(&inner, header.operation_id)
                        .and_then(|operation| send_event(&operation, HostEvent::Failure(failure)))
                }
            }
            OperationControlMessageV1::PreparedCandidate { audit } => {
                operation(&inner, header.operation_id).and_then(|operation| {
                    if operation
                        .candidate_audit
                        .lock()
                        .map_err(|_| ())?
                        .replace(audit.clone())
                        .is_some()
                    {
                        return Err(());
                    }
                    if inner.closing.load(Ordering::Acquire) {
                        send_control(
                            &inner,
                            header.operation_id,
                            0,
                            &OperationControlMessageV1::AbortCandidate {
                                candidate_id: audit.candidate_id.clone(),
                            },
                        )
                        .map_err(|_| ())?;
                    }
                    send_event(&operation, HostEvent::Candidate(audit))
                })
            }
            OperationControlMessageV1::CommitAcknowledged { acknowledgement } => {
                operation(&inner, header.operation_id).and_then(|operation| {
                    operation
                        .commit_waiter
                        .lock()
                        .map_err(|_| ())?
                        .take()
                        .ok_or(())?
                        .send(acknowledgement)
                        .map_err(|_| ())
                })
            }
            OperationControlMessageV1::Drained { accounting } => {
                accept_worker_drained(&inner, header.operation_id, accounting)
            }
            OperationControlMessageV1::Stopped {
                shutdown_nonce,
                clean,
            } if header.operation_id == 0 && header.correlation_id == 0 => inner
                .stopped
                .lock()
                .map_err(|_| ())
                .and_then(|mut stopped| stopped.take().ok_or(()))
                .and_then(|stopped| stopped.send((shutdown_nonce, clean)).map_err(|_| ())),
            OperationControlMessageV1::Progress {
                phase,
                completed,
                total,
            } => operation(&inner, header.operation_id).and_then(|operation| {
                if operation.terminal.load(Ordering::Acquire) || !valid_owner_id(&phase) {
                    return Err(());
                }
                let completed_value = parse_decimal(&completed).map_err(|_| ())?;
                let total_value = total
                    .as_deref()
                    .map(parse_decimal)
                    .transpose()
                    .map_err(|_| ())?;
                if total_value.is_some_and(|total| completed_value > total) {
                    return Err(());
                }
                let now = Instant::now();
                let terminal = total_value == Some(completed_value);
                let mut last = operation.last_progress.lock().map_err(|_| ())?;
                let deliver = terminal
                    || last.is_none_or(|last| {
                        now.saturating_duration_since(last)
                            >= Duration::from_millis(inner.config.policy.progress_interval_millis)
                    });
                if deliver {
                    *last = Some(now);
                    drop(last);
                    send_event(
                        &operation,
                        HostEvent::Progress(HostOperationProgress {
                            phase,
                            completed,
                            total,
                        }),
                    )
                } else {
                    Ok(())
                }
            }),
            _ => Err(()),
        };
        if result.is_err() {
            mark_lost(&inner);
            return;
        }
    }
}

fn valid_worker_control_correlation(
    header: &OperationFrameHeaderV1,
    message: &OperationControlMessageV1,
) -> bool {
    match message {
        OperationControlMessageV1::PortRequest { .. } => {
            header.operation_id != 0 && header.correlation_id != 0
        }
        OperationControlMessageV1::Stopped { .. } => {
            header.operation_id == 0 && header.correlation_id == 0
        }
        OperationControlMessageV1::Accounting { .. }
        | OperationControlMessageV1::Progress { .. }
        | OperationControlMessageV1::PreparedCandidate { .. }
        | OperationControlMessageV1::CommitAcknowledged { .. }
        | OperationControlMessageV1::Result { .. }
        | OperationControlMessageV1::Failure { .. }
        | OperationControlMessageV1::Drained { .. } => {
            header.operation_id != 0 && header.correlation_id == 0
        }
        _ => false,
    }
}

fn host_data_loop(mut reader: UnixStream, inner: Weak<ConnectionInner>) {
    loop {
        let Some(inner) = inner.upgrade() else { return };
        let frame = read_operation_frame(
            &mut reader,
            OperationFrameLaneV1::Data,
            inner.config.connection_epoch,
            &inner.config.policy,
        );
        let (header, bytes) = match frame {
            Ok(frame) => frame,
            Err(error) => {
                if inner.closing.load(Ordering::Acquire) && shutdown_eof(&error) {
                    return;
                }
                mark_lost(&inner);
                return;
            }
        };
        let result = match header.kind {
            OperationFrameKindV1::ResultChunk if header.correlation_id == 0 => {
                match operation(&inner, header.operation_id) {
                    Ok(operation) => reserve_result_chunk(&inner, bytes).and_then(|bytes| {
                        send_event(
                            &operation,
                            HostEvent::ResultChunk {
                                bytes,
                                final_chunk: header.flags
                                    & prisena_format_plugin_contract::OPERATION_FRAME_FINAL
                                    != 0,
                            },
                        )
                    }),
                    Err(()) => match inner.terminal_operations.lock() {
                        Ok(terminal) if terminal.contains(&header.operation_id) => Ok(()),
                        _ => Err(()),
                    },
                }
            }
            OperationFrameKindV1::PortRequestChunk => accept_port_request_chunk(
                &inner,
                header.operation_id,
                header.correlation_id,
                bytes,
                header.flags & prisena_format_plugin_contract::OPERATION_FRAME_FINAL != 0,
            ),
            _ => Err(()),
        };
        if result.is_err() {
            mark_lost(&inner);
            return;
        }
    }
}

fn reserve_result_chunk(inner: &ConnectionInner, bytes: Vec<u8>) -> Result<AccountedChunk, ()> {
    let length = bytes.len();
    let mut in_flight = inner.in_flight_result_bytes.bytes.lock().map_err(|_| ())?;
    while in_flight
        .checked_add(length)
        .is_none_or(|next| next > inner.config.policy.max_in_flight_data_bytes as usize)
    {
        if !inner.live.load(Ordering::Acquire) || inner.closing.load(Ordering::Acquire) {
            return Err(());
        }
        let (next, _) = inner
            .in_flight_result_bytes
            .available
            .wait_timeout(in_flight, Duration::from_millis(100))
            .map_err(|_| ())?;
        in_flight = next;
    }
    *in_flight += length;
    drop(in_flight);
    Ok(AccountedChunk {
        bytes,
        in_flight: Arc::clone(&inner.in_flight_result_bytes),
    })
}

fn operation(inner: &ConnectionInner, operation_id: u64) -> Result<Arc<HostOperationState>, ()> {
    if operation_id == 0 {
        return Err(());
    }
    inner
        .operations
        .lock()
        .map_err(|_| ())?
        .get(&operation_id)
        .cloned()
        .ok_or(())
}

fn send_event(operation: &HostOperationState, event: HostEvent) -> Result<(), ()> {
    operation.events.send(event).map_err(|_| ())
}

fn observe_accounting(
    inner: &ConnectionInner,
    operation_id: u64,
    accounting: OperationAccountingV1,
) -> Result<Arc<HostOperationState>, ()> {
    let operation = operation(inner, operation_id)?;
    operation
        .ledger
        .lock()
        .map_err(|_| ())?
        .observe_worker(&accounting)
        .map_err(|_| ())?;
    Ok(operation)
}

fn finalize_accounting(
    inner: &ConnectionInner,
    operation_id: u64,
    accounting: &OperationAccountingV1,
) -> Result<Arc<HostOperationState>, ()> {
    let operation = operation(inner, operation_id)?;
    let revoked = operation.revoked.load(Ordering::Acquire);
    operation
        .ledger
        .lock()
        .map_err(|_| ())?
        .finalize(accounting, revoked)
        .map_err(|_| ())?;
    Ok(operation)
}

fn accept_worker_drained(
    inner: &ConnectionInner,
    operation_id: u64,
    accounting: OperationAccountingV1,
) -> Result<(), ()> {
    let operation = operation(inner, operation_id)?;
    let mut drain = operation.port_drain.lock().map_err(|_| ())?;
    if drain.worker_drained.is_some() {
        return Err(());
    }
    if drain.active == 0 {
        drop(drain);
        finalize_operation_drain(inner, operation_id, accounting)
    } else {
        drain.worker_drained = Some(accounting);
        Ok(())
    }
}

fn finish_host_port(inner: &ConnectionInner, operation_id: u64) -> Result<(), ()> {
    let operation = operation(inner, operation_id)?;
    let accounting = {
        let mut drain = operation.port_drain.lock().map_err(|_| ())?;
        if drain.active == 0 {
            return Err(());
        }
        drain.active -= 1;
        if drain.active == 0 {
            drain.worker_drained.take()
        } else {
            None
        }
    };
    if let Some(accounting) = accounting {
        finalize_operation_drain(inner, operation_id, accounting)?;
    }
    Ok(())
}

fn finalize_operation_drain(
    inner: &ConnectionInner,
    operation_id: u64,
    accounting: OperationAccountingV1,
) -> Result<(), ()> {
    let operation = finalize_accounting(inner, operation_id, &accounting)?;
    let mut terminal = inner.terminal_operations.lock().map_err(|_| ())?;
    if terminal.len() >= inner.config.policy.max_terminal_handles || !terminal.insert(operation_id)
    {
        return Err(());
    }
    drop(terminal);
    operation.terminal.store(true, Ordering::Release);
    send_event(&operation, HostEvent::Drained(accounting))
}

fn accept_port_request(
    inner: &Arc<ConnectionInner>,
    operation_id: u64,
    correlation_id: u64,
    request: HostPortRequestV1,
) -> Result<(), ()> {
    if operation_id == 0 || correlation_id == 0 {
        return Err(());
    }
    let operation = operation(inner, operation_id)?;
    {
        let mut seen = operation.seen_requests.lock().map_err(|_| ())?;
        if !seen.insert(correlation_id)
            || seen.len() > usize::from(inner.config.policy.max_host_requests_per_operation)
        {
            return Err(());
        }
    }
    operation
        .ledger
        .lock()
        .map_err(|_| ())?
        .observe_host_request()
        .map_err(|_| ())?;
    {
        let mut drain = operation.port_drain.lock().map_err(|_| ())?;
        if operation.terminal.load(Ordering::Acquire) || drain.worker_drained.is_some() {
            return Err(());
        }
        drain.active = drain.active.checked_add(1).ok_or(())?;
    }
    let expected = request_payload_bytes(&request) as usize;
    let mut assemblies = inner.request_assemblies.lock().map_err(|_| ())?;
    if !assemblies.contains_key(&(operation_id, correlation_id))
        && assemblies.len() >= inner.config.policy.max_terminal_handles
    {
        return Err(());
    }
    let assembly = assemblies
        .entry((operation_id, correlation_id))
        .or_insert_with(|| PortRequestAssembly {
            request: None,
            bytes: Vec::new(),
            complete: false,
        });
    if assembly.request.replace(request).is_some() {
        return Err(());
    }
    if expected == 0 {
        assembly.complete = true;
    }
    let ready = assembly.complete && assembly.bytes.len() == expected;
    drop(assemblies);
    if ready {
        dispatch_port_request(inner, operation_id, correlation_id)?;
    }
    Ok(())
}

fn accept_port_request_chunk(
    inner: &Arc<ConnectionInner>,
    operation_id: u64,
    correlation_id: u64,
    bytes: Vec<u8>,
    final_chunk: bool,
) -> Result<(), ()> {
    if operation_id == 0 || correlation_id == 0 {
        return Err(());
    }
    let mut assemblies = inner.request_assemblies.lock().map_err(|_| ())?;
    if !assemblies.contains_key(&(operation_id, correlation_id))
        && assemblies.len() >= inner.config.policy.max_terminal_handles
    {
        return Err(());
    }
    let in_flight = assemblies
        .values()
        .map(|assembly| assembly.bytes.len())
        .sum::<usize>();
    let assembly = assemblies
        .entry((operation_id, correlation_id))
        .or_insert_with(|| PortRequestAssembly {
            request: None,
            bytes: Vec::new(),
            complete: false,
        });
    if assembly.complete
        || assembly.bytes.len().saturating_add(bytes.len())
            > inner.config.policy.max_in_flight_data_bytes as usize
        || in_flight.saturating_add(bytes.len())
            > inner.config.policy.max_in_flight_data_bytes as usize
    {
        return Err(());
    }
    assembly.bytes.extend_from_slice(&bytes);
    assembly.complete = final_chunk;
    let ready = assembly.request.as_ref().is_some_and(|request| {
        assembly.complete && assembly.bytes.len() == request_payload_bytes(request) as usize
    });
    drop(assemblies);
    if ready {
        dispatch_port_request(inner, operation_id, correlation_id)?;
    }
    Ok(())
}

fn dispatch_port_request(
    inner: &Arc<ConnectionInner>,
    operation_id: u64,
    correlation_id: u64,
) -> Result<(), ()> {
    let assembly = inner
        .request_assemblies
        .lock()
        .map_err(|_| ())?
        .remove(&(operation_id, correlation_id))
        .ok_or(())?;
    let request = assembly.request.ok_or(())?;
    if inner.port_threads.fetch_add(1, Ordering::AcqRel) >= MAX_PORT_THREADS {
        inner.port_threads.fetch_sub(1, Ordering::AcqRel);
        let sent = send_port_rejection(
            inner,
            operation_id,
            correlation_id,
            failure(OperationFailureCodeV1::ResourceExhausted, "host-port"),
        );
        let finished = finish_host_port(inner, operation_id);
        return if sent.is_ok() && finished.is_ok() {
            Ok(())
        } else {
            Err(())
        };
    }
    let weak = Arc::downgrade(inner);
    let spawned = thread::Builder::new()
        .name(format!(
            "format-worker-port-{operation_id}-{correlation_id}"
        ))
        .spawn(move || {
            let Some(inner) = weak.upgrade() else { return };
            let result = handle_port_request(&inner, operation_id, &request, &assembly.bytes);
            let (response, bytes) = match result {
                Ok(reply) => reply,
                Err(error) => (HostPortResponseV1::Rejected { failure: error }, Vec::new()),
            };
            let sent = send_port_response(&inner, operation_id, correlation_id, response, &bytes);
            let finished = finish_host_port(&inner, operation_id);
            if sent.is_err() || finished.is_err() {
                mark_lost(&inner);
            }
            inner.port_threads.fetch_sub(1, Ordering::AcqRel);
        });
    if spawned.is_err() {
        inner.port_threads.fetch_sub(1, Ordering::AcqRel);
        let sent = send_port_rejection(
            inner,
            operation_id,
            correlation_id,
            failure(OperationFailureCodeV1::ResourceExhausted, "host-port"),
        );
        let finished = finish_host_port(inner, operation_id);
        return if sent.is_ok() && finished.is_ok() {
            Ok(())
        } else {
            Err(())
        };
    }
    Ok(())
}

fn handle_port_request(
    inner: &ConnectionInner,
    operation_id: u64,
    request: &HostPortRequestV1,
    request_bytes: &[u8],
) -> Result<(HostPortResponseV1, Vec<u8>), OperationFailureV1> {
    let operation = operation(inner, operation_id)
        .map_err(|_| failure(OperationFailureCodeV1::OwnerMismatch, "operation"))?;
    let settles_reservation = matches!(request, HostPortRequestV1::Settle { .. });
    if operation.revoked.load(Ordering::Acquire) && !settles_reservation {
        return Err(failure(OperationFailureCodeV1::GrantRevoked, "grant"));
    }
    let result =
        match request {
            HostPortRequestV1::RemoteRead {
                grant_id,
                offset,
                length,
            } => {
                if *length == 0 || *length > inner.config.policy.data_chunk_bytes {
                    return Err(failure(
                        OperationFailureCodeV1::ResourceExhausted,
                        "remote-read",
                    ));
                }
                let offset = parse_decimal(offset)?;
                let remote = {
                    let authority = operation
                        .authority
                        .lock()
                        .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "authority"))?;
                    let HostGrant::RemoteRead(remote) = authority
                        .grants
                        .get(grant_id)
                        .ok_or_else(|| failure(OperationFailureCodeV1::InvalidGrant, "remote"))?
                    else {
                        return Err(failure(OperationFailureCodeV1::InvalidGrant, "remote"));
                    };
                    Arc::clone(remote)
                };
                operation
                    .ledger
                    .lock()
                    .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "ledger"))?
                    .begin_source(u64::from(*length))?;
                let bytes = match remote.read_range(offset, *length) {
                    Ok(bytes) if bytes.len() <= *length as usize => bytes,
                    Ok(_) | Err(_) => {
                        operation
                            .ledger
                            .lock()
                            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "ledger"))?
                            .finish_source(0)?;
                        return Err(failure(OperationFailureCodeV1::SourceRejected, "remote"));
                    }
                };
                operation
                    .ledger
                    .lock()
                    .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "ledger"))?
                    .finish_source(bytes.len() as u64)?;
                (
                    HostPortResponseV1::Bytes {
                        bytes: bytes.len() as u32,
                    },
                    bytes,
                )
            }
            HostPortRequestV1::RemoteList {
                grant_id,
                prefix,
                limit,
            } => {
                if *limit == 0
                    || *limit > inner.config.policy.max_list_entries
                    || prefix.len() > inner.config.policy.max_relative_path_bytes
                    || prefix.contains(['\0', '\n', '\r'])
                {
                    return Err(failure(
                        OperationFailureCodeV1::ResourceExhausted,
                        "remote-list",
                    ));
                }
                let remote = {
                    let authority = operation
                        .authority
                        .lock()
                        .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "authority"))?;
                    let HostGrant::RemoteRead(remote) = authority
                        .grants
                        .get(grant_id)
                        .ok_or_else(|| failure(OperationFailureCodeV1::InvalidGrant, "remote"))?
                    else {
                        return Err(failure(OperationFailureCodeV1::InvalidGrant, "remote"));
                    };
                    Arc::clone(remote)
                };
                let entries = remote
                    .list(prefix, *limit)
                    .map_err(|_| failure(OperationFailureCodeV1::SourceRejected, "remote-list"))?;
                if entries.len() > usize::from(*limit)
                    || entries.iter().any(|entry| {
                        entry.len() > inner.config.policy.max_relative_path_bytes
                            || entry.contains(['\0', '\n', '\r'])
                    })
                {
                    return Err(failure(
                        OperationFailureCodeV1::ResourceExhausted,
                        "remote-list",
                    ));
                }
                let response = HostPortResponseV1::Entries { entries };
                if serde_json::to_vec(&OperationControlMessageV1::PortResponse {
                    response: response.clone(),
                })
                .map_or(true, |encoded| {
                    encoded.len() > inner.config.policy.max_control_frame_bytes as usize
                }) {
                    return Err(failure(
                        OperationFailureCodeV1::ResourceExhausted,
                        "remote-list",
                    ));
                }
                (response, Vec::new())
            }
            HostPortRequestV1::DirectoryRead {
                grant_id,
                relative_path,
                offset,
                length,
            } => {
                if *length == 0 || *length > inner.config.policy.data_chunk_bytes {
                    return Err(failure(
                        OperationFailureCodeV1::ResourceExhausted,
                        "directory-read",
                    ));
                }
                let offset = parse_decimal(offset)?;
                let file = {
                    let authority = operation
                        .authority
                        .lock()
                        .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "authority"))?;
                    let HostGrant::LocalDirectoryRead {
                        directory,
                        allowed_files,
                    } = authority.grants.get(grant_id).ok_or_else(|| {
                        failure(OperationFailureCodeV1::InvalidGrant, "directory")
                    })?
                    else {
                        return Err(failure(OperationFailureCodeV1::InvalidGrant, "directory"));
                    };
                    if !allowed_files.contains(relative_path) {
                        return Err(failure(OperationFailureCodeV1::SourceRejected, "directory"));
                    }
                    open_relative_file(directory.as_raw_fd(), relative_path, libc::O_RDONLY, 0)?
                };
                operation
                    .ledger
                    .lock()
                    .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "ledger"))?
                    .begin_source(u64::from(*length))?;
                let mut bytes = vec![0_u8; *length as usize];
                let read = match file.read_at(&mut bytes, offset) {
                    Ok(read) => read,
                    Err(_) => {
                        operation
                            .ledger
                            .lock()
                            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "ledger"))?
                            .finish_source(0)?;
                        return Err(failure(OperationFailureCodeV1::SourceRejected, "directory"));
                    }
                };
                bytes.truncate(read);
                operation
                    .ledger
                    .lock()
                    .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "ledger"))?
                    .finish_source(read as u64)?;
                (HostPortResponseV1::Bytes { bytes: read as u32 }, bytes)
            }
            HostPortRequestV1::OutputWrite {
                grant_id,
                relative_path,
                bytes,
            } => {
                if request_bytes.len() != *bytes as usize {
                    return Err(failure(OperationFailureCodeV1::MalformedFrame, "output"));
                }
                operation
                    .ledger
                    .lock()
                    .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "ledger"))?
                    .begin_output(u64::from(*bytes))?;
                let file = {
                    let authority = operation
                        .authority
                        .lock()
                        .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "authority"))?;
                    let grant = authority
                        .grants
                        .get(grant_id)
                        .ok_or_else(|| failure(OperationFailureCodeV1::InvalidGrant, "output"))?;
                    let directory = match grant {
                        HostGrant::OutputTransaction(directory) | HostGrant::Spill(directory) => {
                            directory
                        }
                        _ => {
                            return Err(failure(OperationFailureCodeV1::InvalidGrant, "output"));
                        }
                    };
                    open_relative_file(
                        directory.as_raw_fd(),
                        relative_path,
                        libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
                        0o600,
                    )
                };
                let mut file = match file {
                    Ok(file) => file,
                    Err(error) => {
                        operation
                            .ledger
                            .lock()
                            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "ledger"))?
                            .finish_output(0)?;
                        return Err(error);
                    }
                };
                if file
                    .write_all(request_bytes)
                    .and_then(|_| file.sync_all())
                    .is_err()
                {
                    operation
                        .ledger
                        .lock()
                        .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "ledger"))?
                        .finish_output(0)?;
                    return Err(failure(OperationFailureCodeV1::OutputConflict, "output"));
                }
                operation
                    .ledger
                    .lock()
                    .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "ledger"))?
                    .finish_output(u64::from(*bytes))?;
                (HostPortResponseV1::Written { bytes: *bytes }, Vec::new())
            }
            HostPortRequestV1::HelperInvoke {
                grant_id,
                helper_id,
                bytes,
            } => {
                if request_bytes.len() != *bytes as usize {
                    return Err(failure(OperationFailureCodeV1::MalformedFrame, "helper"));
                }
                let helper =
                    {
                        let authority = operation.authority.lock().map_err(|_| {
                            failure(OperationFailureCodeV1::WorkerLost, "authority")
                        })?;
                        let HostGrant::Helper {
                            helper_id: expected,
                            port,
                        } = authority.grants.get(grant_id).ok_or_else(|| {
                            failure(OperationFailureCodeV1::InvalidGrant, "helper")
                        })?
                        else {
                            return Err(failure(OperationFailureCodeV1::InvalidGrant, "helper"));
                        };
                        if helper_id != expected {
                            return Err(failure(OperationFailureCodeV1::InvalidGrant, "helper"));
                        }
                        Arc::clone(port)
                    };
                let response = helper
                    .invoke(request_bytes)
                    .map_err(|_| failure(OperationFailureCodeV1::HelperFailed, "helper"))?;
                if response.len() > inner.config.policy.max_in_flight_data_bytes as usize {
                    return Err(failure(OperationFailureCodeV1::ResourceExhausted, "helper"));
                }
                (
                    HostPortResponseV1::HelperResult {
                        bytes: response.len() as u32,
                    },
                    response,
                )
            }
            HostPortRequestV1::Reserve { axis, amount } => {
                let amount = parse_decimal(amount)?;
                let reservation_id = operation
                    .ledger
                    .lock()
                    .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "ledger"))?
                    .reserve(*axis, amount)?;
                (
                    HostPortResponseV1::Reservation {
                        reservation_id,
                        reserved: amount.to_string(),
                    },
                    Vec::new(),
                )
            }
            HostPortRequestV1::Settle {
                reservation_id,
                actual,
            } => {
                let actual = parse_decimal(actual)?;
                operation
                    .ledger
                    .lock()
                    .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "ledger"))?
                    .settle(reservation_id, actual)?;
                (
                    HostPortResponseV1::Settled {
                        reservation_id: reservation_id.clone(),
                    },
                    Vec::new(),
                )
            }
        };
    if operation.revoked.load(Ordering::Acquire) && !settles_reservation {
        return Err(failure(OperationFailureCodeV1::GrantRevoked, "grant"));
    }
    Ok(result)
}

fn send_port_response(
    inner: &ConnectionInner,
    operation_id: u64,
    correlation_id: u64,
    response: HostPortResponseV1,
    bytes: &[u8],
) -> Result<(), OperationFailureV1> {
    send_control(
        inner,
        operation_id,
        correlation_id,
        &OperationControlMessageV1::PortResponse { response },
    )?;
    send_chunks(
        inner,
        operation_id,
        correlation_id,
        OperationFrameKindV1::PortResponseChunk,
        bytes,
    )
}

fn send_port_rejection(
    inner: &ConnectionInner,
    operation_id: u64,
    correlation_id: u64,
    error: OperationFailureV1,
) -> Result<(), OperationFailureV1> {
    send_port_response(
        inner,
        operation_id,
        correlation_id,
        HostPortResponseV1::Rejected { failure: error },
        &[],
    )
}

fn request_payload_bytes(request: &HostPortRequestV1) -> u32 {
    match request {
        HostPortRequestV1::OutputWrite { bytes, .. }
        | HostPortRequestV1::HelperInvoke { bytes, .. } => *bytes,
        _ => 0,
    }
}

fn send_control(
    inner: &ConnectionInner,
    operation_id: u64,
    correlation_id: u64,
    message: &OperationControlMessageV1,
) -> Result<(), OperationFailureV1> {
    let result = inner
        .control_writer
        .lock()
        .map_err(|_| ())
        .and_then(|mut writer| {
            write_control(
                &mut writer,
                inner.config.connection_epoch,
                operation_id,
                correlation_id,
                message,
                &inner.config.policy,
            )
            .map_err(|_| ())
        });
    if result.is_err() {
        mark_lost(inner);
        Err(failure(OperationFailureCodeV1::WorkerLost, "worker"))
    } else {
        Ok(())
    }
}

fn send_chunks(
    inner: &ConnectionInner,
    operation_id: u64,
    correlation_id: u64,
    kind: OperationFrameKindV1,
    bytes: &[u8],
) -> Result<(), OperationFailureV1> {
    if bytes.is_empty() {
        return Ok(());
    }
    let result = inner
        .data_writer
        .lock()
        .map_err(|_| ())
        .and_then(|mut writer| {
            let chunks = bytes.chunks(inner.config.policy.data_chunk_bytes as usize);
            let count = chunks.len();
            for (index, chunk) in chunks.enumerate() {
                write_operation_frame(
                    &mut *writer,
                    OperationFrameHeaderV1::data(
                        kind,
                        inner.config.connection_epoch,
                        operation_id,
                        correlation_id,
                        index + 1 == count,
                    ),
                    chunk,
                    &inner.config.policy,
                )
                .map_err(|_| ())?;
            }
            Ok(())
        });
    if result.is_err() {
        mark_lost(inner);
        Err(failure(OperationFailureCodeV1::WorkerLost, "worker"))
    } else {
        Ok(())
    }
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

fn shutdown_eof(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::UnexpectedEof
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::NotConnected
    )
}

fn mark_lost(inner: &ConnectionInner) {
    if !inner.live.swap(false, Ordering::AcqRel) {
        return;
    }
    inner.in_flight_result_bytes.available.notify_all();
    if let Ok(control) = inner.control_writer.lock() {
        let _ = control.shutdown(std::net::Shutdown::Both);
    }
    if let Ok(data) = inner.data_writer.lock() {
        let _ = data.shutdown(std::net::Shutdown::Both);
    }
    let operations = inner
        .operations
        .lock()
        .map(|operations| operations.values().cloned().collect::<Vec<_>>())
        .unwrap_or_default();
    for operation in operations {
        operation.revoked.store(true, Ordering::Release);
        let _ = operation.events.send(HostEvent::Lost);
        revoke_grants(&operation);
    }
}

fn revoke_active_operations(inner: &ConnectionInner) {
    let operations = inner
        .operations
        .lock()
        .map(|operations| {
            operations
                .values()
                .filter(|operation| !operation.terminal.load(Ordering::Acquire))
                .cloned()
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for operation in operations {
        operation.revoked.store(true, Ordering::Release);
        revoke_grants(&operation);
    }
}

fn release_terminal_subjects_for_shutdown(
    inner: &ConnectionInner,
) -> Result<(), OperationFailureV1> {
    enum Release {
        Candidate(String),
        Subject(String),
    }
    let releases = inner
        .operations
        .lock()
        .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?
        .iter()
        .filter_map(|(operation_id, operation)| {
            if !operation.terminal.load(Ordering::Acquire) {
                return None;
            }
            if let Some(committed) = operation
                .committed_subject
                .lock()
                .ok()
                .and_then(|committed| committed.clone())
            {
                Some((*operation_id, Release::Subject(committed.subject_id)))
            } else {
                operation
                    .candidate_audit
                    .lock()
                    .ok()
                    .and_then(|candidate| candidate.clone())
                    .map(|candidate| (*operation_id, Release::Candidate(candidate.candidate_id)))
            }
        })
        .collect::<Vec<_>>();
    for (operation_id, release) in releases {
        let message = match release {
            Release::Candidate(candidate_id) => {
                OperationControlMessageV1::AbortCandidate { candidate_id }
            }
            Release::Subject(subject_id) => {
                OperationControlMessageV1::ReleaseSubject { subject_id }
            }
        };
        send_control(inner, operation_id, 0, &message)?;
        inner
            .operations
            .lock()
            .map_err(|_| failure(OperationFailureCodeV1::WorkerLost, "worker"))?
            .remove(&operation_id);
    }
    Ok(())
}

fn revoke_grants(operation: &HostOperationState) {
    enum Revocable {
        Remote(Arc<dyn RemoteSourcePort>),
        Helper(Arc<dyn HelperPort>),
    }
    let revocable = operation
        .authority
        .lock()
        .map(|authority| {
            authority
                .grants
                .values()
                .filter_map(|grant| match grant {
                    HostGrant::RemoteRead(remote) => Some(Revocable::Remote(Arc::clone(remote))),
                    HostGrant::Helper { port, .. } => Some(Revocable::Helper(Arc::clone(port))),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    for port in revocable {
        match port {
            Revocable::Remote(remote) => remote.revoke(),
            Revocable::Helper(helper) => helper.revoke(),
        }
    }
}

fn owner_matches(class: OperationClassV1, owner: &OperationOwnerV1) -> bool {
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

fn validate_grant(grant: &HostGrant) -> Result<(), OperationFailureV1> {
    match grant {
        HostGrant::LocalFileRead(file) => {
            let metadata = file
                .metadata()
                .map_err(|_| failure(OperationFailureCodeV1::InvalidGrant, "local-file"))?;
            if !metadata.is_file() || !descriptor_is_read_only(file.as_raw_fd())? {
                return Err(failure(OperationFailureCodeV1::InvalidGrant, "local-file"));
            }
        }
        HostGrant::LocalDirectoryRead {
            directory,
            allowed_files,
        } => {
            if !descriptor_is_directory(directory.as_raw_fd())?
                || allowed_files.is_empty()
                || allowed_files.iter().any(|path| !valid_relative_path(path))
            {
                return Err(failure(OperationFailureCodeV1::InvalidGrant, "directory"));
            }
        }
        HostGrant::OutputTransaction(directory) | HostGrant::Spill(directory) => {
            if !descriptor_is_directory(directory.as_raw_fd())? {
                return Err(failure(OperationFailureCodeV1::InvalidGrant, "output"));
            }
        }
        HostGrant::Helper { helper_id, .. } => {
            if helper_id.is_empty() || helper_id.len() > 96 {
                return Err(failure(OperationFailureCodeV1::InvalidGrant, "helper"));
            }
        }
        HostGrant::RemoteRead(_) => {}
    }
    Ok(())
}

fn descriptor_is_read_only(descriptor: RawFd) -> Result<bool, OperationFailureV1> {
    let flags = unsafe { libc::fcntl(descriptor, libc::F_GETFL) };
    if flags < 0 {
        Err(failure(OperationFailureCodeV1::InvalidGrant, "descriptor"))
    } else {
        Ok(flags & libc::O_ACCMODE == libc::O_RDONLY)
    }
}

fn descriptor_is_directory(descriptor: RawFd) -> Result<bool, OperationFailureV1> {
    let mut status = mem::MaybeUninit::<libc::stat>::zeroed();
    if unsafe { libc::fstat(descriptor, status.as_mut_ptr()) } < 0 {
        return Err(failure(OperationFailureCodeV1::InvalidGrant, "directory"));
    }
    let status = unsafe { status.assume_init() };
    Ok(status.st_mode & libc::S_IFMT == libc::S_IFDIR)
}

fn streams_are_distinct(left: &UnixStream, right: &UnixStream) -> io::Result<bool> {
    fn identity(descriptor: RawFd) -> io::Result<(libc::dev_t, libc::ino_t, libc::mode_t)> {
        let mut status = mem::MaybeUninit::<libc::stat>::zeroed();
        if unsafe { libc::fstat(descriptor, status.as_mut_ptr()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        let status = unsafe { status.assume_init() };
        Ok((status.st_dev, status.st_ino, status.st_mode))
    }
    let left = identity(left.as_raw_fd())?;
    let right = identity(right.as_raw_fd())?;
    Ok(left.2 & libc::S_IFMT == libc::S_IFSOCK
        && right.2 & libc::S_IFMT == libc::S_IFSOCK
        && (left.0, left.1) != (right.0, right.1))
}

fn open_relative_file(
    root: RawFd,
    relative_path: &str,
    flags: libc::c_int,
    mode: libc::mode_t,
) -> Result<File, OperationFailureV1> {
    if !valid_relative_path(relative_path) {
        return Err(failure(
            OperationFailureCodeV1::SourceRejected,
            "relative-path",
        ));
    }
    let components = Path::new(relative_path)
        .components()
        .map(|component| {
            let Component::Normal(component) = component else {
                unreachable!("validated relative path has only normal components")
            };
            CString::new(component.as_bytes()).expect("validated component has no NUL")
        })
        .collect::<Vec<_>>();
    let duplicated = unsafe { libc::fcntl(root, libc::F_DUPFD_CLOEXEC, 3) };
    if duplicated < 0 {
        return Err(failure(OperationFailureCodeV1::SourceRejected, "directory"));
    }
    let mut current = unsafe { OwnedFd::from_raw_fd(duplicated) };
    for component in &components[..components.len() - 1] {
        let descriptor = unsafe {
            libc::openat(
                current.as_raw_fd(),
                component.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if descriptor < 0 {
            return Err(failure(
                OperationFailureCodeV1::SourceRejected,
                "relative-path",
            ));
        }
        current = unsafe { OwnedFd::from_raw_fd(descriptor) };
    }
    let descriptor = unsafe {
        libc::openat(
            current.as_raw_fd(),
            components.last().unwrap().as_ptr(),
            flags | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            mode as libc::c_uint,
        )
    };
    if descriptor < 0 {
        let code = if io::Error::last_os_error().kind() == io::ErrorKind::AlreadyExists {
            OperationFailureCodeV1::OutputConflict
        } else {
            OperationFailureCodeV1::SourceRejected
        };
        return Err(failure(code, "relative-path"));
    }
    Ok(File::from(unsafe { OwnedFd::from_raw_fd(descriptor) }))
}

fn valid_relative_path(value: &str) -> bool {
    if value.is_empty()
        || value.len() > 512
        || value.contains(['\0', '\n', '\r', '\\'])
        || Path::new(value).is_absolute()
    {
        return false;
    }
    let components = Path::new(value)
        .components()
        .map(|component| match component {
            Component::Normal(component) => component.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>();
    components.is_some_and(|components| {
        !components.is_empty()
            && components.len() <= 24
            && components.iter().all(|component| {
                !component.is_empty() && component.len() <= 128 && *component != "."
            })
            && components.join("/") == value
    })
}

fn send_descriptor(stream: &UnixStream, descriptor: RawFd) -> io::Result<()> {
    if unsafe { libc::fcntl(descriptor, libc::F_GETFD) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let mut marker = b'F';
    let mut iov = libc::iovec {
        iov_base: (&mut marker as *mut u8).cast(),
        iov_len: 1,
    };
    let control_bytes = unsafe { libc::CMSG_SPACE(mem::size_of::<libc::c_int>() as u32) } as usize;
    let mut control = vec![0_usize; control_bytes.div_ceil(mem::size_of::<usize>())];
    let mut message = unsafe { mem::zeroed::<libc::msghdr>() };
    message.msg_iov = &mut iov;
    message.msg_iovlen = 1;
    message.msg_control = control.as_mut_ptr().cast();
    message.msg_controllen = message_control_length(control_bytes)?;
    let header = unsafe { libc::CMSG_FIRSTHDR(&message) };
    if header.is_null() {
        return Err(io::Error::other("descriptor control header unavailable"));
    }
    unsafe {
        (*header).cmsg_level = libc::SOL_SOCKET;
        (*header).cmsg_type = libc::SCM_RIGHTS;
        (*header).cmsg_len = descriptor_control_header_length();
        ptr::write_unaligned(libc::CMSG_DATA(header).cast::<libc::c_int>(), descriptor);
    }
    loop {
        let written = unsafe { libc::sendmsg(stream.as_raw_fd(), &message, libc::MSG_NOSIGNAL) };
        if written == 1 {
            return Ok(());
        }
        if written >= 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "descriptor marker was not written atomically",
            ));
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

#[cfg(target_vendor = "apple")]
fn message_control_length(bytes: usize) -> io::Result<libc::socklen_t> {
    bytes
        .try_into()
        .map_err(|_| io::Error::other("descriptor control length overflow"))
}

#[cfg(not(target_vendor = "apple"))]
fn message_control_length(bytes: usize) -> io::Result<usize> {
    Ok(bytes)
}

#[cfg(target_vendor = "apple")]
fn descriptor_control_header_length() -> libc::socklen_t {
    unsafe { libc::CMSG_LEN(mem::size_of::<libc::c_int>() as u32) }
}

#[cfg(not(target_vendor = "apple"))]
fn descriptor_control_header_length() -> usize {
    unsafe { libc::CMSG_LEN(mem::size_of::<libc::c_int>() as u32) as usize }
}

#[derive(Clone)]
struct ParsedBudget {
    source_bytes: u64,
    working_bytes: u64,
    retained_bytes: u64,
    output_bytes: u64,
    host_requests: u16,
}

impl ParsedBudget {
    fn parse(value: &OperationBudgetV1) -> Result<Self, OperationFailureV1> {
        Ok(Self {
            source_bytes: parse_decimal(&value.source_bytes)?,
            working_bytes: parse_decimal(&value.working_bytes)?,
            retained_bytes: parse_decimal(&value.retained_bytes)?,
            output_bytes: parse_decimal(&value.output_bytes)?,
            host_requests: value.host_requests,
        })
    }
}

struct HostLedger {
    budget: ParsedBudget,
    last_worker: OperationAccountingV1,
    source_requested: u64,
    source_completed: u64,
    output_started: u64,
    output_completed: u64,
    host_requests: u16,
    working_reserved: u64,
    retained_reserved: u64,
    next_reservation: u64,
    reservations: BTreeMap<String, (AccountingAxisV1, u64)>,
}

impl HostLedger {
    fn new(budget: ParsedBudget) -> Self {
        Self {
            budget,
            last_worker: OperationAccountingV1::zero(),
            source_requested: 0,
            source_completed: 0,
            output_started: 0,
            output_completed: 0,
            host_requests: 0,
            working_reserved: 0,
            retained_reserved: 0,
            next_reservation: 1,
            reservations: BTreeMap::new(),
        }
    }

    fn observe_host_request(&mut self) -> Result<(), OperationFailureV1> {
        let next = self.host_requests.saturating_add(1);
        if next > self.budget.host_requests {
            Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "host-requests",
            ))
        } else {
            self.host_requests = next;
            Ok(())
        }
    }

    fn begin_source(&mut self, requested: u64) -> Result<(), OperationFailureV1> {
        let next = self
            .source_requested
            .checked_add(requested)
            .ok_or_else(|| failure(OperationFailureCodeV1::AccountingRejected, "source"))?;
        if next > self.budget.source_bytes {
            Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "source",
            ))
        } else {
            self.source_requested = next;
            Ok(())
        }
    }

    fn finish_source(&mut self, completed: u64) -> Result<(), OperationFailureV1> {
        let next = self
            .source_completed
            .checked_add(completed)
            .ok_or_else(|| failure(OperationFailureCodeV1::AccountingRejected, "source"))?;
        if next > self.source_requested {
            Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "source",
            ))
        } else {
            self.source_completed = next;
            Ok(())
        }
    }

    fn begin_output(&mut self, bytes: u64) -> Result<(), OperationFailureV1> {
        let next = self
            .output_started
            .checked_add(bytes)
            .ok_or_else(|| failure(OperationFailureCodeV1::AccountingRejected, "output"))?;
        if next > self.budget.output_bytes {
            Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "output",
            ))
        } else {
            self.output_started = next;
            Ok(())
        }
    }

    fn finish_output(&mut self, bytes: u64) -> Result<(), OperationFailureV1> {
        let next = self
            .output_completed
            .checked_add(bytes)
            .ok_or_else(|| failure(OperationFailureCodeV1::AccountingRejected, "output"))?;
        if next > self.output_started {
            Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "output",
            ))
        } else {
            self.output_completed = next;
            Ok(())
        }
    }

    fn reserve(
        &mut self,
        axis: AccountingAxisV1,
        amount: u64,
    ) -> Result<String, OperationFailureV1> {
        let total = match axis {
            AccountingAxisV1::WorkingBytes => &mut self.working_reserved,
            AccountingAxisV1::RetainedBytes => &mut self.retained_reserved,
        };
        let next = total
            .checked_add(amount)
            .ok_or_else(|| failure(OperationFailureCodeV1::AccountingRejected, "reservation"))?;
        let maximum = match axis {
            AccountingAxisV1::WorkingBytes => self.budget.working_bytes,
            AccountingAxisV1::RetainedBytes => self.budget.retained_bytes,
        };
        if next > maximum {
            return Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "reservation",
            ));
        }
        *total = next;
        let reservation_id = format!("reservation-{}", self.next_reservation);
        self.next_reservation = self.next_reservation.saturating_add(1);
        self.reservations
            .insert(reservation_id.clone(), (axis, amount));
        Ok(reservation_id)
    }

    fn settle(&mut self, id: &str, actual: u64) -> Result<(), OperationFailureV1> {
        let (_, reserved) = self
            .reservations
            .get(id)
            .ok_or_else(|| failure(OperationFailureCodeV1::AccountingRejected, "settlement"))?;
        if actual > *reserved {
            Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "settlement",
            ))
        } else {
            self.reservations.remove(id);
            Ok(())
        }
    }

    fn observe_worker(&mut self, value: &OperationAccountingV1) -> Result<(), OperationFailureV1> {
        let current = ParsedAccounting::parse(value)?;
        let previous = ParsedAccounting::parse(&self.last_worker)?;
        if current.source_requested < previous.source_requested
            || current.source_completed < previous.source_completed
            || current.working_reserved < previous.working_reserved
            || current.retained_reserved < previous.retained_reserved
            || current.output_completed < previous.output_completed
            || current.host_requests < previous.host_requests
            || current.source_requested > self.budget.source_bytes
            || current.source_completed > current.source_requested
            || current.working_reserved > self.budget.working_bytes
            || current.retained_reserved > self.budget.retained_bytes
            || current.output_completed > self.budget.output_bytes
            || current.host_requests > self.budget.host_requests
            || current.open_reservations as usize > self.reservations.len()
        {
            return Err(failure(
                OperationFailureCodeV1::AccountingRejected,
                "accounting",
            ));
        }
        self.last_worker = value.clone();
        Ok(())
    }

    fn finalize(
        &mut self,
        value: &OperationAccountingV1,
        revoked: bool,
    ) -> Result<(), OperationFailureV1> {
        self.observe_worker(value)?;
        let current = ParsedAccounting::parse(value)?;
        if !self.reservations.is_empty()
            || current.open_reservations != 0
            || current.host_requests != self.host_requests
            || current.source_requested < self.source_requested
            || (!revoked && current.source_completed < self.source_completed)
            || (!revoked && current.output_completed != self.output_completed)
            || current.working_reserved != self.working_reserved
            || current.retained_reserved != self.retained_reserved
        {
            return Err(failure(OperationFailureCodeV1::AccountingRejected, "drain"));
        }
        Ok(())
    }
}

struct ParsedAccounting {
    source_requested: u64,
    source_completed: u64,
    working_reserved: u64,
    retained_reserved: u64,
    output_completed: u64,
    host_requests: u16,
    open_reservations: u16,
}

impl ParsedAccounting {
    fn parse(value: &OperationAccountingV1) -> Result<Self, OperationFailureV1> {
        Ok(Self {
            source_requested: parse_decimal(&value.source_requested_bytes)?,
            source_completed: parse_decimal(&value.source_completed_bytes)?,
            working_reserved: parse_decimal(&value.working_reserved_bytes)?,
            retained_reserved: parse_decimal(&value.retained_reserved_bytes)?,
            output_completed: parse_decimal(&value.output_completed_bytes)?,
            host_requests: value.host_requests,
            open_reservations: value.open_reservations,
        })
    }
}

fn parse_decimal(value: &str) -> Result<u64, OperationFailureV1> {
    if value.is_empty()
        || (value.len() > 1 && value.starts_with('0'))
        || !value.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(failure(
            OperationFailureCodeV1::MalformedMetadata,
            "decimal",
        ));
    }
    value
        .parse()
        .map_err(|_| failure(OperationFailureCodeV1::MalformedMetadata, "decimal"))
}

fn random_nonce() -> Result<String, ()> {
    let mut bytes = [0_u8; NONCE_BYTES];
    getrandom::fill(&mut bytes).map_err(|_| ())?;
    let mut value = String::with_capacity(NONCE_BYTES * 2);
    use std::fmt::Write as _;
    for byte in bytes {
        write!(&mut value, "{byte:02x}").map_err(|_| ())?;
    }
    Ok(value)
}

fn failure(code: OperationFailureCodeV1, subject: &str) -> OperationFailureV1 {
    OperationFailureV1 {
        code,
        subject: if !subject.is_empty()
            && subject.len() <= 96
            && subject.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-')
            })
            && !subject.contains("..")
        {
            subject.into()
        } else {
            "operation".into()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget() -> ParsedBudget {
        ParsedBudget {
            source_bytes: 100,
            working_bytes: 100,
            retained_bytes: 100,
            output_bytes: 100,
            host_requests: 4,
        }
    }

    #[test]
    fn ledger_rejects_regression_overrun_duplicate_settlement_and_incomplete_drain() {
        let mut ledger = HostLedger::new(budget());
        ledger.observe_host_request().unwrap();
        ledger.begin_source(20).unwrap();
        ledger.finish_source(12).unwrap();
        let reservation = ledger.reserve(AccountingAxisV1::WorkingBytes, 30).unwrap();
        let update = OperationAccountingV1 {
            source_requested_bytes: "20".into(),
            source_completed_bytes: "12".into(),
            working_reserved_bytes: "30".into(),
            retained_reserved_bytes: "0".into(),
            output_completed_bytes: "0".into(),
            host_requests: 1,
            open_reservations: 1,
        };
        ledger.observe_worker(&update).unwrap();
        let mut regression = update.clone();
        regression.source_completed_bytes = "11".into();
        assert_eq!(
            ledger.observe_worker(&regression).unwrap_err().code,
            OperationFailureCodeV1::AccountingRejected
        );
        assert_eq!(
            ledger.finalize(&update, false).unwrap_err().code,
            OperationFailureCodeV1::AccountingRejected
        );
        assert_eq!(
            ledger.settle(&reservation, 31).unwrap_err().code,
            OperationFailureCodeV1::AccountingRejected
        );
        ledger.settle(&reservation, 20).unwrap();
        assert_eq!(
            ledger.settle(&reservation, 20).unwrap_err().code,
            OperationFailureCodeV1::AccountingRejected
        );
        let mut final_update = update;
        final_update.open_reservations = 0;
        ledger.finalize(&final_update, false).unwrap();
        assert_eq!(
            ledger.begin_source(81).unwrap_err().code,
            OperationFailureCodeV1::AccountingRejected
        );
    }

    #[test]
    fn descriptor_relative_paths_are_canonical_and_bounded() {
        for valid in ["file", "nested/file.parquet", "a-b/c_d"] {
            assert!(valid_relative_path(valid), "{valid}");
        }
        for invalid in [
            "",
            "/absolute",
            "../escape",
            "nested/../escape",
            "nested//file",
            "nested/./file",
            "nested\\file",
        ] {
            assert!(!valid_relative_path(invalid), "{invalid}");
        }
    }
}
