//! Worker endpoint of the per-Job Range Channel.

use std::collections::HashMap;
use std::os::fd::{AsRawFd, OwnedFd};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use prisena_format_plugin_contract::range_channel::{
    Failure, HEADER_BYTES, Header, Kind, MAX_RANGE_BYTES, MAX_UNANSWERED_READS, Request,
};
use rustix::net::getpeername;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RangeReadError {
    Failed(Failure),
    Canceled,
    Deadline,
    Protocol,
    Closed,
    InvalidRange,
    Allocation,
}

impl std::fmt::Display for RangeReadError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Failed(failure) => write!(formatter, "range refused: {:?}", failure),
            Self::Canceled => formatter.write_str("range Job canceled"),
            Self::Deadline => formatter.write_str("range Job deadline elapsed"),
            Self::Protocol => formatter.write_str("invalid Range Channel response"),
            Self::Closed => formatter.write_str("Range Channel closed"),
            Self::InvalidRange => formatter.write_str("read outside the bound source"),
            Self::Allocation => formatter.write_str("range result allocation failed"),
        }
    }
}

impl std::error::Error for RangeReadError {}

type RangeResult<T> = Result<T, RangeReadError>;

// ADR-0299's longest frozen reading envelope is Query's 300 seconds.
const MAX_READING_DEADLINE_NS: u64 = 300_000_000_000;

/// The unique runtime owner. Adapter clones may request bytes but cannot keep
/// the socket alive after the runtime drops this owner.
pub(crate) struct RangeChannel {
    client: RangeClient,
    close: CancellationToken,
}

impl RangeChannel {
    pub(crate) fn from_descriptor(
        fd: OwnedFd,
        length: u64,
        deadline_ns: u64,
        cancellation: CancellationToken,
    ) -> RangeResult<Self> {
        if crate::native::validate_unix_socket(fd.as_raw_fd(), libc::SOCK_STREAM).is_err()
            || getpeername(&fd).is_err()
        {
            return Err(RangeReadError::Protocol);
        }
        let anchor = Instant::now();
        let now = monotonic_ns().ok_or(RangeReadError::Protocol)?;
        let remaining = deadline_ns
            .checked_sub(now)
            .filter(|value| (1..=MAX_READING_DEADLINE_NS).contains(value))
            .ok_or(RangeReadError::Deadline)?;
        let deadline = anchor
            .checked_add(Duration::from_nanos(remaining))
            .ok_or(RangeReadError::Deadline)?;
        let stream = std::os::unix::net::UnixStream::from(fd);
        stream
            .set_nonblocking(true)
            .map_err(|_| RangeReadError::Closed)?;
        let stream =
            tokio::net::UnixStream::from_std(stream).map_err(|_| RangeReadError::Closed)?;
        Ok(Self::spawn(
            stream,
            length,
            deadline_ns,
            deadline,
            cancellation,
        ))
    }

    fn spawn(
        stream: impl AsyncRead + AsyncWrite + Send + Unpin + 'static,
        length: u64,
        deadline_ns: u64,
        deadline: Instant,
        cancellation: CancellationToken,
    ) -> Self {
        let (tx, rx) = mpsc::channel(MAX_UNANSWERED_READS);
        let state = Arc::new(State::default());
        let close = CancellationToken::new();
        let client = RangeClient {
            inner: Arc::new(ClientState {
                state: state.clone(),
                slots: Arc::new(Semaphore::new(MAX_UNANSWERED_READS)),
                tx,
                length,
                cancellation,
                deadline,
            }),
        };
        let channel = Self { client, close };
        tokio::spawn(drive(
            stream,
            rx,
            state,
            deadline_ns,
            deadline,
            channel.client.inner.cancellation.clone(),
            channel.close.clone(),
        ));
        channel
    }

    pub(crate) fn client(&self) -> RangeClient {
        self.client.clone()
    }

    pub(crate) fn completion_error(&self) -> Option<RangeReadError> {
        self.client.check_completion().err()
    }
}

impl Drop for RangeChannel {
    fn drop(&mut self) {
        self.close.cancel();
    }
}

#[derive(Default)]
struct State {
    pending: Mutex<HashMap<u64, Pending>>,
    stopped: CancellationToken,
    terminal: OnceLock<RangeReadError>,
    sealed: AtomicBool,
}

impl State {
    fn expected(&self, id: u64) -> Option<(Request, bool)> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&id)
            .map(|pending| (pending.request, pending.reply.is_closed()))
    }

    fn take(&self, id: u64) -> Option<Pending> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&id)
    }

    fn insert(&self, pending: Pending) {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(pending.request.id, pending);
    }

    fn record_terminal(&self, error: RangeReadError) {
        let _ = self.terminal.set(error);
    }

    fn finish_close(&self) {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.stopped.cancel();
    }
}

/// A cloneable handle for one Job's already delegated range source.
#[derive(Clone)]
pub struct RangeClient {
    // Adapter contexts carry only this pointer. Keep the channel machinery
    // off the stack of every local and remote adapter callback.
    inner: Arc<ClientState>,
}

struct ClientState {
    state: Arc<State>,
    slots: Arc<Semaphore>,
    tx: mpsc::Sender<Outgoing>,
    length: u64,
    cancellation: CancellationToken,
    deadline: Instant,
}

impl RangeClient {
    pub fn deadline(&self) -> std::time::Instant {
        self.inner.deadline.into_std()
    }

    pub async fn read_range(&self, offset: u64, length: usize) -> RangeResult<Vec<u8>> {
        self.check_new_read()?;
        if offset
            .checked_add(length as u64)
            .is_none_or(|end| end > self.inner.length)
        {
            return Err(RangeReadError::InvalidRange);
        }
        if length == 0 {
            return Ok(Vec::new());
        }
        if length <= MAX_RANGE_BYTES as usize {
            return self.read_one(offset, length as u32).await;
        }
        let mut output = Vec::new();
        while output.len() < length {
            let positional_offset = offset + output.len() as u64;
            let chunk = (length - output.len()).min(MAX_RANGE_BYTES as usize);
            let bytes = self.read_one(positional_offset, chunk as u32).await?;
            output
                .try_reserve(bytes.len())
                .map_err(|_| RangeReadError::Allocation)?;
            output.extend_from_slice(&bytes);
        }
        Ok(output)
    }

    async fn read_one(&self, offset: u64, length: u32) -> RangeResult<Vec<u8>> {
        let slot = tokio::select! {
            biased;
            error = self.end_reason() => return Err(error),
            slot = self.inner.slots.clone().acquire_owned() => slot.map_err(|_| RangeReadError::Closed)?,
        };
        self.check_new_read()?;
        let (reply, received) = oneshot::channel();
        let request = Outgoing {
            offset,
            length,
            reply,
            slot,
        };
        if self.inner.tx.send(request).await.is_err() {
            return Err(self.end_reason().await);
        }
        // Once queued, the driver owns the slot and consumes the response
        // even if the receiver is dropped.
        match received.await {
            Ok(reply) => {
                self.check_job()?;
                reply
            }
            Err(_) => Err(self.end_reason().await),
        }
    }

    fn check_job(&self) -> RangeResult<()> {
        if self.inner.cancellation.is_cancelled() {
            return Err(RangeReadError::Canceled);
        }
        if Instant::now() >= self.inner.deadline {
            return Err(RangeReadError::Deadline);
        }
        Ok(())
    }

    fn check_completion(&self) -> RangeResult<()> {
        self.check_job()?;
        self.inner.state.terminal.get().copied().map_or(Ok(()), Err)
    }

    fn check_new_read(&self) -> RangeResult<()> {
        self.check_completion()?;
        if self.inner.state.sealed.load(Ordering::Acquire) {
            return Err(RangeReadError::Closed);
        }
        Ok(())
    }

    async fn end_reason(&self) -> RangeReadError {
        tokio::select! {
            biased;
            _ = self.inner.cancellation.cancelled() => RangeReadError::Canceled,
            _ = tokio::time::sleep_until(self.inner.deadline) => RangeReadError::Deadline,
            _ = self.inner.state.stopped.cancelled() => self.inner.state.terminal.get().copied().unwrap_or(RangeReadError::Closed),
        }
    }

    /// Seal new reads and wait for every on-wire or abandoned request to
    /// receive its reply. The runtime retains the endpoint until the snapshot.
    pub(crate) async fn drain(&self) -> RangeResult<()> {
        self.inner.state.sealed.store(true, Ordering::Release);
        let drained = tokio::select! {
            biased;
            error = self.end_reason() => Err(error),
            slots = self.inner.slots.acquire_many(MAX_UNANSWERED_READS as u32) => {
                let _slots = slots.map_err(|_| RangeReadError::Closed)?;
                self.check_completion()
            }
        };
        if drained.is_err() {
            self.inner.state.stopped.cancelled().await;
        }
        drained
    }
}

struct Outgoing {
    offset: u64,
    length: u32,
    reply: oneshot::Sender<RangeResult<Vec<u8>>>,
    slot: OwnedSemaphorePermit,
}

struct Pending {
    request: Request,
    reply: oneshot::Sender<RangeResult<Vec<u8>>>,
    _slot: OwnedSemaphorePermit,
}

async fn drive<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    mut rx: mpsc::Receiver<Outgoing>,
    state: Arc<State>,
    deadline_ns: u64,
    deadline: Instant,
    cancellation: CancellationToken,
    close: CancellationToken,
) {
    let error = {
        let (reader, writer) = tokio::io::split(stream);
        tokio::select! {
            biased;
            _ = cancellation.cancelled() => RangeReadError::Canceled,
            _ = tokio::time::sleep_until(deadline) => RangeReadError::Deadline,
            _ = close.cancelled() => RangeReadError::Closed,
            result = read_responses(reader, &state) => result,
            result = write_requests(writer, &mut rx, &state, deadline_ns) => result,
        }
    };
    // The losing writer future may have left queued senders in the inbox.
    // Their permits and the outstanding permits leave after the cause is known.
    state.record_terminal(error);
    drop(rx);
    state.finish_close();
}

async fn write_requests(
    mut writer: impl AsyncWrite + Unpin,
    input: &mut mpsc::Receiver<Outgoing>,
    state: &State,
    deadline_ns: u64,
) -> RangeReadError {
    let mut id = 0_u64;
    while let Some(outgoing) = input.recv().await {
        let Some(next) = id.checked_add(1) else {
            state.record_terminal(RangeReadError::Protocol);
            return RangeReadError::Protocol;
        };
        id = next;
        let request = Request {
            id,
            offset: outgoing.offset,
            length: outgoing.length,
            deadline_ns,
        };
        let Ok(header) = (Header {
            kind: Kind::Read,
            request,
        })
        .encode() else {
            state.record_terminal(RangeReadError::Protocol);
            return RangeReadError::Protocol;
        };
        state.insert(Pending {
            request,
            reply: outgoing.reply,
            _slot: outgoing.slot,
        });
        if writer.write_all(&header).await.is_err() {
            return RangeReadError::Closed;
        }
    }
    RangeReadError::Closed
}

async fn read_responses(mut reader: impl AsyncRead + Unpin, state: &State) -> RangeReadError {
    loop {
        if let Err(error) = read_response(&mut reader, state).await {
            return error;
        }
    }
}

async fn read_response(reader: &mut (impl AsyncRead + Unpin), state: &State) -> RangeResult<()> {
    let mut bytes = [0; HEADER_BYTES];
    reader
        .read_exact(&mut bytes)
        .await
        .map_err(|_| RangeReadError::Closed)?;
    let header = Header::decode(&bytes).map_err(|_| RangeReadError::Protocol)?;
    // Keep the slot in the pending map until the response is complete.
    // On a protocol or I/O failure the driver records its terminal reason
    // before releasing these permits, even for an abandoned last read.
    let (expected, abandoned) = state
        .expected(header.request.id)
        .ok_or(RangeReadError::Protocol)?;
    header
        .validate_response(expected)
        .map_err(|_| RangeReadError::Protocol)?;
    let reply = match header.kind {
        Kind::Data if abandoned => {
            discard(reader, header.body_len() as usize).await?;
            None
        }
        Kind::Data => {
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(header.body_len() as usize)
                .map_err(|_| RangeReadError::Allocation)?;
            bytes.resize(header.body_len() as usize, 0);
            reader
                .read_exact(&mut bytes)
                .await
                .map_err(|_| RangeReadError::Closed)?;
            Some(Ok(bytes))
        }
        Kind::Failed(failure) => Some(Err(RangeReadError::Failed(failure))),
        Kind::Read => return Err(RangeReadError::Protocol),
    };
    let pending = state
        .take(header.request.id)
        .ok_or(RangeReadError::Protocol)?;
    if let Some(reply) = reply {
        let _ = pending.reply.send(reply);
    }
    Ok(())
}

async fn discard(reader: &mut (impl AsyncRead + Unpin), mut bytes: usize) -> RangeResult<()> {
    let mut buffer = [0; 8 * 1024];
    while bytes != 0 {
        let length = bytes.min(buffer.len());
        reader
            .read_exact(&mut buffer[..length])
            .await
            .map_err(|_| RangeReadError::Closed)?;
        bytes -= length;
    }
    Ok(())
}

pub(crate) fn monotonic_ns() -> Option<u64> {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: time is a valid writable timespec and the clock ID is constant.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) } != 0 {
        return None;
    }
    u64::try_from(time.tv_sec)
        .ok()?
        .checked_mul(1_000_000_000)?
        .checked_add(u64::try_from(time.tv_nsec).ok()?)
}
