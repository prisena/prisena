//! The Host endpoint of one authorized reading Job's Range Channel.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use prisena_format_plugin_contract::OperationFailureV1;
use prisena_format_plugin_contract::range_channel::{
    Failure, FailureCode, HEADER_BYTES, Header, Kind, LimitAxis, MAX_UNANSWERED_READS, Request,
};
use prisena_storage_access::{
    BoundFile, LimitAxis as StorageLimit, RangeReply, ReadRangeRequest, RequestScope,
    StorageAccess, StorageError, StorageFailure,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Notify, mpsc, watch};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

#[cfg(test)]
mod tests;

const FAILURE_DELIVERY_GRACE: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RangeServiceEnd {
    Drained,
    PeerClosed { unfinished: bool },
    Canceled,
    Released,
    Failed(StorageFailure),
}

#[derive(Clone, Debug)]
enum Stop {
    Drain,
    Cancel,
    Release,
    Fail(StorageFailure),
}

/// The caller owns the lifetime and authorized source. The service holds
/// each admitted read's permit and bytes through its response write.
pub struct HostRangeService {
    commands: mpsc::UnboundedSender<Stop>,
    terminal: watch::Receiver<Option<RangeServiceEnd>>,
}

impl HostRangeService {
    pub(crate) fn spawn(
        socket: tokio::net::UnixStream,
        storage: Arc<StorageAccess>,
        scope: RequestScope,
        file: BoundFile,
        deadline_ns: u64,
        owner_released: CancellationToken,
    ) -> Self {
        Self::start(socket, storage, scope, file, deadline_ns, owner_released)
    }

    fn start(
        socket: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
        storage: Arc<StorageAccess>,
        scope: RequestScope,
        file: BoundFile,
        deadline_ns: u64,
        owner_released: CancellationToken,
    ) -> Self {
        let (commands, stops) = mpsc::unbounded_channel();
        let (end, terminal) = watch::channel(None);
        tokio::spawn(async move {
            let result = run(
                socket,
                storage,
                scope,
                file,
                deadline_ns,
                stops,
                owner_released,
            )
            .await;
            end.send_replace(Some(result));
        });
        Self { commands, terminal }
    }

    pub fn cancel(&self) {
        let _ = self.commands.send(Stop::Cancel);
    }

    pub fn release(&self) {
        let _ = self.commands.send(Stop::Release);
    }

    pub fn fail(&self, reason: StorageFailure) {
        let _ = self.commands.send(Stop::Fail(reason));
    }

    /// Stop intake and wait for quiescence without ending the operation.
    /// Core uses that operation's remaining envelope for the final stat.
    pub async fn drain(&self) -> RangeServiceEnd {
        let _ = self.commands.send(Stop::Drain);
        self.ended().await
    }

    pub async fn ended(&self) -> RangeServiceEnd {
        let mut terminal = self.terminal.clone();
        loop {
            if let Some(outcome) = terminal.borrow_and_update().clone() {
                return outcome;
            }
            if terminal.changed().await.is_err() {
                return RangeServiceEnd::Failed(StorageFailure::Internal);
            }
        }
    }
}

impl Drop for HostRangeService {
    fn drop(&mut self) {
        self.release();
    }
}

#[derive(Default)]
struct Outstanding {
    requests: Mutex<BTreeMap<u64, Request>>,
    changed: Notify,
}

impl Outstanding {
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<u64, Request>> {
        self.requests
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn admit(&self, request: Request) -> Result<(), StorageFailure> {
        let mut entries = self.lock();
        if entries.len() == MAX_UNANSWERED_READS {
            return Err(StorageFailure::Protocol);
        }
        entries.insert(request.id, request);
        Ok(())
    }

    fn finish(&self, id: u64) {
        self.lock().remove(&id);
        self.changed.notify_waiters();
    }

    fn unfinished(&self) -> bool {
        !self.lock().is_empty()
    }

    async fn idle(&self) {
        loop {
            let changed = self.changed.notified();
            if !self.unfinished() {
                return;
            }
            changed.await;
        }
    }
}

async fn run(
    socket: impl AsyncRead + AsyncWrite + Unpin,
    storage: Arc<StorageAccess>,
    scope: RequestScope,
    file: BoundFile,
    deadline_ns: u64,
    mut stops: mpsc::UnboundedReceiver<Stop>,
    owner_released: CancellationToken,
) -> RangeServiceEnd {
    let (mut reader, mut writer) = tokio::io::split(socket);
    let (reads, incoming) = mpsc::channel(MAX_UNANSWERED_READS);
    let (responses, outgoing) = mpsc::channel(MAX_UNANSWERED_READS);
    let outstanding = Outstanding::default();
    let writing = AtomicBool::new(false);
    let intake_closed = CancellationToken::new();
    let mut tasks = JoinSet::new();

    let outcome = tokio::select! {
        biased;
        () = owner_released.cancelled() => RangeServiceEnd::Released,
        result = stop(&mut stops, &intake_closed, &outstanding) => result,
        _ = tokio::time::sleep_until(scope.operation.deadline().into()) =>
            RangeServiceEnd::Failed(StorageFailure::Deadline),
        result = receive_reads(&mut reader, reads, &outstanding, &intake_closed,
            file.witness.file_len(), deadline_ns) => result,
        result = dispatch_reads(incoming, responses, &mut tasks, &storage, scope, &file) => result,
        result = send_responses(&mut writer, outgoing, &outstanding, &writing) => result,
    };

    match &outcome {
        RangeServiceEnd::Drained | RangeServiceEnd::PeerClosed { unfinished: false } => {}
        _ => storage.cancel_operation(scope.operation),
    }
    if !writing.load(Ordering::Relaxed) {
        let terminal = match &outcome {
            RangeServiceEnd::Canceled => Some(Failure {
                code: FailureCode::Canceled,
                axis: None,
            }),
            RangeServiceEnd::Failed(reason) => Some(range_failure(reason)),
            _ => None,
        };
        if let Some(terminal) = terminal {
            let pending = std::mem::take(&mut *outstanding.lock());
            let _ = tokio::time::timeout(FAILURE_DELIVERY_GRACE, async {
                for request in pending.into_values() {
                    write_frame(&mut writer, request, Kind::Failed(terminal), &[]).await?;
                }
                Ok::<_, RangeServiceEnd>(())
            })
            .await;
        }
    }
    // If a Data frame was only partially written, close the socket rather
    // than inserting another header into its body or blocking the stop.
    drop(reader);
    drop(writer);
    while tasks.join_next().await.is_some() {}
    outcome
}

async fn stop(
    input: &mut mpsc::UnboundedReceiver<Stop>,
    intake_closed: &CancellationToken,
    outstanding: &Outstanding,
) -> RangeServiceEnd {
    let mut draining = false;
    loop {
        tokio::select! {
            biased;
            command = input.recv() => match command {
                Some(Stop::Drain) => {
                    intake_closed.cancel();
                    draining = true;
                }
                Some(Stop::Cancel) => return RangeServiceEnd::Canceled,
                Some(Stop::Release) | None => return RangeServiceEnd::Released,
                Some(Stop::Fail(reason)) => return RangeServiceEnd::Failed(reason),
            },
            () = outstanding.idle(), if draining => return RangeServiceEnd::Drained,
        }
    }
}

async fn receive_reads(
    reader: &mut (impl AsyncRead + Unpin),
    output: mpsc::Sender<Request>,
    outstanding: &Outstanding,
    intake_closed: &CancellationToken,
    source_length: u64,
    deadline_ns: u64,
) -> RangeServiceEnd {
    let mut previous = 0;
    loop {
        let mut bytes = [0; HEADER_BYTES];
        let request = tokio::select! {
            biased;
            () = intake_closed.cancelled() => return std::future::pending().await,
            result = read_request(reader, &mut bytes, source_length, deadline_ns, previous) => result,
        };
        let request = match request {
            Ok(Some(request)) => request,
            Ok(None) => {
                return RangeServiceEnd::PeerClosed {
                    unfinished: outstanding.unfinished(),
                };
            }
            Err(reason) => return RangeServiceEnd::Failed(reason),
        };
        previous = request.id;
        if let Err(failure) = outstanding.admit(request) {
            return RangeServiceEnd::Failed(failure);
        }
        if output.send(request).await.is_err() {
            return RangeServiceEnd::Failed(StorageFailure::Internal);
        }
    }
}

async fn read_request(
    reader: &mut (impl AsyncRead + Unpin),
    header: &mut [u8; HEADER_BYTES],
    source_length: u64,
    deadline_ns: u64,
    previous: u64,
) -> Result<Option<Request>, StorageFailure> {
    match reader.read(&mut header[..1]).await {
        Ok(0) => return Ok(None),
        Ok(_) => {}
        Err(_) => return Ok(None),
    }
    reader
        .read_exact(&mut header[1..])
        .await
        .map_err(|_| StorageFailure::Protocol)?;
    Header::decode(header)
        .and_then(|decoded| decoded.validate_read(source_length, deadline_ns, previous))
        .map(Some)
        .map_err(|_| StorageFailure::Protocol)
}

type Response = (Request, Result<RangeReply, Failure>);
type ReadTask = (Request, Result<RangeReply, StorageError>);

async fn dispatch_reads(
    mut incoming: mpsc::Receiver<Request>,
    output: mpsc::Sender<Response>,
    tasks: &mut JoinSet<ReadTask>,
    storage: &Arc<StorageAccess>,
    scope: RequestScope,
    file: &BoundFile,
) -> RangeServiceEnd {
    loop {
        tokio::select! {
            Some(request) = incoming.recv() => {
                let storage = storage.clone();
                let file = file.clone();
                tasks.spawn(async move {
                    let result = storage.read_range(ReadRangeRequest {
                        scope, file, offset: request.offset, length: request.length,
                    }).await;
                    (request, result)
                });
            }
            Some(joined) = tasks.join_next(), if !tasks.is_empty() => {
                let Ok((request, reply)) = joined else {
                    return RangeServiceEnd::Failed(StorageFailure::Internal);
                };
                let reply = match reply {
                    Ok(bytes) => Ok(bytes),
                    Err(refusal) if stops_job(&refusal.reason) => return RangeServiceEnd::Failed(refusal.reason),
                    Err(refusal) => Err(range_failure(&refusal.reason)),
                };
                if output.send((request, reply)).await.is_err() {
                    return RangeServiceEnd::PeerClosed { unfinished: true };
                }
            }
            else => return RangeServiceEnd::PeerClosed { unfinished: false },
        }
    }
}

async fn send_responses(
    writer: &mut (impl AsyncWrite + Unpin),
    mut input: mpsc::Receiver<Response>,
    outstanding: &Outstanding,
    writing: &AtomicBool,
) -> RangeServiceEnd {
    while let Some((request, outcome)) = input.recv().await {
        writing.store(true, Ordering::Relaxed);
        let sent = match outcome {
            Ok(reply) => write_frame(writer, request, Kind::Data, reply.value.as_bytes()).await,
            Err(failure) => write_frame(writer, request, Kind::Failed(failure), &[]).await,
        };
        if let Err(end) = sent {
            return end;
        }
        outstanding.finish(request.id);
        writing.store(false, Ordering::Relaxed);
    }
    RangeServiceEnd::PeerClosed {
        unfinished: outstanding.unfinished(),
    }
}

async fn write_frame(
    writer: &mut (impl AsyncWrite + Unpin),
    request: Request,
    kind: Kind,
    bytes: &[u8],
) -> Result<(), RangeServiceEnd> {
    let header = Header { request, kind };
    if header.body_len() as usize != bytes.len() {
        return Err(RangeServiceEnd::Failed(StorageFailure::Internal));
    }
    let header = header
        .encode()
        .map_err(|_| RangeServiceEnd::Failed(StorageFailure::Internal))?;
    writer
        .write_all(&header)
        .await
        .map_err(|_| RangeServiceEnd::PeerClosed { unfinished: true })?;
    writer
        .write_all(bytes)
        .await
        .map_err(|_| RangeServiceEnd::PeerClosed { unfinished: true })?;
    Ok(())
}

fn stops_job(reason: &StorageFailure) -> bool {
    matches!(
        reason,
        StorageFailure::Deadline
            | StorageFailure::Unauthorized { .. }
            | StorageFailure::Revoked
            | StorageFailure::TrustChanged
            | StorageFailure::UnsupportedSource(_)
            | StorageFailure::ProtectionInsufficient(_)
    )
}

pub fn range_failure(reason: &StorageFailure) -> Failure {
    use StorageFailure::*;
    let (code, axis) = match reason {
        Canceled => (FailureCode::Canceled, None),
        Deadline => (FailureCode::Deadline, None),
        EndpointUnavailable => (FailureCode::EndpointUnavailable, None),
        SourceChanged => (FailureCode::SourceChanged, None),
        Limit(axis) => (
            FailureCode::Limit,
            Some(match axis {
                StorageLimit::RangeLength => LimitAxis::RangeLength,
                StorageLimit::LogicalRequests => LimitAxis::LogicalRequests,
                StorageLimit::PhysicalAttempts => LimitAxis::PhysicalAttempts,
                StorageLimit::SourceBytes => LimitAxis::SourceBytes,
                StorageLimit::WireBytes => LimitAxis::WireBytes,
                StorageLimit::JobQueue => LimitAxis::JobQueue,
                StorageLimit::ProcessQueue => LimitAxis::ProcessQueue,
                StorageLimit::SignInAttempts => LimitAxis::SignInAttempts,
                StorageLimit::DirectoryEntries => LimitAxis::DirectoryEntries,
                StorageLimit::ProtocolInput => LimitAxis::ProtocolInput,
            }),
        ),
        PermissionDenied => (FailureCode::PermissionDenied, None),
        Unauthorized { .. } => (FailureCode::Unauthorized, None),
        Protocol => (FailureCode::Protocol, None),
        Internal => (FailureCode::Internal, None),
        CredentialUnavailable => (FailureCode::CredentialUnavailable, None),
        Revoked => (FailureCode::Revoked, None),
        TrustChanged => (FailureCode::TrustChanged, None),
        NotFound => (FailureCode::NotFound, None),
        CredentialExpired => (FailureCode::CredentialExpired, None),
        UnsupportedSource(_) => (FailureCode::UnsupportedSource, None),
        ProtectionInsufficient(_) => (FailureCode::ProtectionInsufficient, None),
        Throttled => (FailureCode::Throttled, None),
    };
    Failure { code, axis }
}

/// Fixed public labels for a failure the Host has fenced at Job scope.
pub fn range_job_failure(reason: &StorageFailure) -> OperationFailureV1 {
    use StorageFailure::*;
    let (code, subject) = match reason {
        Canceled => ("canceled", "source"),
        Deadline => ("readDeadlineExceeded", "source"),
        EndpointUnavailable => ("sourceUnavailable", "source"),
        SourceChanged => ("sourceChanged", "revision"),
        Limit(axis) => match axis {
            StorageLimit::RangeLength => ("readRangeLimit", "range-length"),
            StorageLimit::LogicalRequests => ("readRequestLimit", "logical-requests"),
            StorageLimit::PhysicalAttempts => ("readRequestLimit", "physical-attempts"),
            StorageLimit::SourceBytes => ("readByteLimit", "source-bytes"),
            StorageLimit::WireBytes => ("readByteLimit", "wire-bytes"),
            StorageLimit::JobQueue => ("resourceLimit", "job-range-queue"),
            StorageLimit::ProcessQueue => ("resourceLimit", "process-range-queue"),
            StorageLimit::SignInAttempts => ("readRequestLimit", "sign-in-attempts"),
            StorageLimit::DirectoryEntries => ("resourceLimit", "directory-entries"),
            StorageLimit::ProtocolInput => ("resourceLimit", "protocol-input"),
        },
        PermissionDenied => ("sourcePermissionDenied", "source"),
        Unauthorized {
            method_mismatch: true,
        } => ("sourceAuthenticationFailed", "authentication-method"),
        Unauthorized {
            method_mismatch: false,
        } => ("sourceAuthenticationFailed", "credential"),
        Protocol => ("sourceProtocolError", "source"),
        Internal => ("sourceUnavailable", "storage-access"),
        CredentialUnavailable => ("credentialUnavailable", "credential"),
        Revoked => ("connectionRevisionRevoked", "source"),
        TrustChanged => ("sourceTrustChanged", "source"),
        NotFound => ("objectUnavailable", "source"),
        CredentialExpired => ("credentialExpired", "credential"),
        UnsupportedSource(kind) => (
            "unsupportedSource",
            match kind {
                prisena_storage_access::UnsupportedSource::ErasureCoded => "erasure-coded",
                prisena_storage_access::UnsupportedSource::EncryptionZone => "encryption-zone",
                prisena_storage_access::UnsupportedSource::Symlink => "symlink",
                prisena_storage_access::UnsupportedSource::UnderConstruction => {
                    "under-construction"
                }
            },
        ),
        ProtectionInsufficient(_) => ("sourceProtectionInsufficient", "protection"),
        Throttled => ("sourceUnavailable", "throttled"),
    };
    OperationFailureV1 {
        code: code.into(),
        subject: subject.into(),
        ..Default::default()
    }
}
