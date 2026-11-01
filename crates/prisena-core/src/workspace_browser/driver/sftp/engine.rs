//! One SFTP channel's protocol state.
//!
//! The engine has no background task: replies are read only while the
//! owning operation awaits them, so every outstanding request, open handle
//! and buffered byte is visible here. Replies are attributed by request id;
//! handles are tracked by a local incarnation, so a server that reuses
//! handle bytes after CLOSE (OpenSSH's slots are LIFO) can never receive a
//! stale request for a newer directory or file. A file handle (OPEN for
//! reading, WP12) is tracked exactly like a directory handle: its READs and
//! FSTATs count as in flight on it, and CLOSE waits for every one of their
//! replies. An unknown reply id, an oversize or malformed frame, an
//! interrupted send or an unexpected channel end poisons the channel: its
//! framing can no longer be trusted, and it is retired.

use std::collections::HashMap;
use std::future::Future;

use tokio::time::{Instant, timeout_at};

use super::wire::{self, ProtocolLimits, Request, WireError};

/// Largest transport chunk the reassembly buffer accepts on top of one
/// partial frame. russh refuses SSH packets above 256 KiB plus headroom.
pub(super) const MAX_TRANSPORT_CHUNK: usize = 300 * 1024;

pub(crate) enum PipeEvent {
    Data(Vec<u8>),
    /// Extended (stderr) bytes, counted and discarded.
    Stderr(usize),
    Eof,
    Closed,
    /// Subsystem request accepted / refused.
    Success,
    Failure,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct PipeError;

/// The byte channel under an engine: a russh channel in the application, a
/// scripted in-memory server in unit tests.
pub(crate) trait Pipe: Send + 'static {
    fn send(&mut self, frame: &[u8]) -> impl Future<Output = Result<(), PipeError>> + Send;
    /// Must be cancel-safe: dropping a pending call loses no event.
    fn recv(&mut self) -> impl Future<Output = PipeEvent> + Send;
    fn send_eof(&mut self) -> impl Future<Output = Result<(), PipeError>> + Send;
    fn send_close(&mut self) -> impl Future<Output = Result<(), PipeError>> + Send;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Op {
    OpenDir,
    ReadDir,
    Close,
    Lstat,
    RealPath,
    /// OPEN with `SSH_FXF_READ` only (WP12 captured copies).
    Open,
    Read,
    Fstat,
    /// An EXTENDED request naming an extension (`limits@openssh.com`).
    Extended,
}

impl Op {
    fn kind(self) -> u8 {
        match self {
            Self::OpenDir => wire::FXP_OPENDIR,
            Self::ReadDir => wire::FXP_READDIR,
            Self::Close => wire::FXP_CLOSE,
            Self::Lstat => wire::FXP_LSTAT,
            Self::RealPath => wire::FXP_REALPATH,
            Self::Open => wire::FXP_OPEN,
            Self::Read => wire::FXP_READ,
            Self::Fstat => wire::FXP_FSTAT,
            Self::Extended => wire::FXP_EXTENDED,
        }
    }
}

/// The fields a request carries after its one string (path, handle or
/// extension name). Only these shapes exist: nothing writes or sets
/// attributes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Tail {
    None,
    /// OPEN: `pflags` = `SSH_FXF_READ` and an empty ATTRS (flags 0).
    OpenForReading,
    /// READ: the offset and the length asked for.
    Read {
        offset: u64,
        length: u32,
    },
}

/// A local handle incarnation; never the server's handle bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(super) struct HandleRef(u64);

struct HandleState {
    raw: Vec<u8>,
    inflight: u32,
}

#[derive(Clone, Copy, Debug)]
struct Pending {
    op: Op,
    handle: Option<HandleRef>,
}

/// One attributed reply: `payload` follows the request id.
pub(super) struct Reply {
    pub id: u32,
    pub op: Op,
    pub kind: u8,
    pub payload: Vec<u8>,
    /// Length prefix plus frame: the SFTP bytes this reply consumed.
    pub frame_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum EngineError {
    Wire(WireError),
    PacketTooLarge { declared: u64, limit: u64 },
    UnknownReplyId(u32),
    UnexpectedReply { op: Op, kind: u8 },
    ChannelEnded,
    SubsystemRefused,
    Pipe,
    Poisoned,
    Deadline,
    TooManyOutstanding,
    UnknownHandle,
    HandleBusy { inflight: u32 },
    RequestTooLong,
}

impl From<WireError> for EngineError {
    fn from(error: WireError) -> Self {
        Self::Wire(error)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct EngineStats {
    pub requests: u64,
    pub replies: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub stderr_bytes: u64,
    pub max_rx_buffer: usize,
    pub max_outstanding: usize,
}

/// What retiring a channel observed (russh R1: only a server-initiated CLOSE
/// is visible; a client-first CLOSE's confirmation never is).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Retired {
    pub abandoned_requests: usize,
    pub abandoned_handles: usize,
    /// Channel messages attempted (EOF, forced CLOSE): cleanup calls.
    pub messages: u64,
    pub eof_sent: bool,
    pub server_close_seen: bool,
    pub forced_close_sent: bool,
    pub late_bytes: u64,
}

pub(super) struct Engine<P: Pipe> {
    pipe: P,
    limits: ProtocolLimits,
    rx: Vec<u8>,
    next_id: u32,
    outstanding: HashMap<u32, Pending>,
    handles: HashMap<HandleRef, HandleState>,
    next_incarnation: u64,
    poisoned: bool,
    subsystem_confirmed: bool,
    stats: EngineStats,
    extensions: Vec<Vec<u8>>,
}

impl<P: Pipe> Engine<P> {
    /// Send INIT and require VERSION 3 before `deadline`.
    pub(super) async fn start(
        pipe: P,
        limits: ProtocolLimits,
        deadline: Instant,
    ) -> Result<Self, EngineError> {
        let mut engine = Self {
            pipe,
            limits,
            rx: Vec::new(),
            next_id: 1,
            outstanding: HashMap::new(),
            handles: HashMap::new(),
            next_incarnation: 1,
            poisoned: false,
            subsystem_confirmed: false,
            stats: EngineStats::default(),
            extensions: Vec::new(),
        };
        let init = Request::new(wire::FXP_INIT)
            .u32(wire::SFTP_VERSION)
            .finish();
        engine.write(&init, deadline).await?;
        let (kind, payload, _) = match timeout_at(deadline, engine.read_frame()).await {
            Ok(frame) => frame?,
            Err(_) => {
                engine.poisoned = true;
                return Err(EngineError::Deadline);
            }
        };
        if kind != wire::FXP_VERSION {
            engine.poisoned = true;
            return Err(WireError::UnexpectedType {
                expected: "VERSION",
                got: kind,
            }
            .into());
        }
        engine.extensions = wire::read_version(&payload, &engine.limits).inspect_err(|_| {
            engine.poisoned = true;
        })?;
        Ok(engine)
    }

    pub(super) fn limits(&self) -> &ProtocolLimits {
        &self.limits
    }

    pub(super) fn outstanding(&self) -> usize {
        self.outstanding.len()
    }

    pub(super) fn open_handles(&self) -> usize {
        self.handles.len()
    }

    pub(super) fn is_poisoned(&self) -> bool {
        self.poisoned
    }

    /// An interrupted frame still belongs to its dispatched request.
    pub(super) fn partial_reply_id(&self) -> Option<u32> {
        let bytes: [u8; 4] = self.rx.get(5..9)?.try_into().ok()?;
        let id = u32::from_be_bytes(bytes);
        self.outstanding.contains_key(&id).then_some(id)
    }

    pub(super) fn buffered_bytes(&self) -> usize {
        self.rx.capacity()
    }

    pub(super) fn stats(&self) -> EngineStats {
        self.stats
    }

    pub(super) fn extensions(&self) -> &[Vec<u8>] {
        &self.extensions
    }

    /// Whether VERSION advertised the named extension.
    pub(super) fn has_extension(&self, name: &[u8]) -> bool {
        self.extensions.iter().any(|extension| extension == name)
    }

    /// Requests in flight on `handle` (none for an unknown incarnation).
    pub(super) fn inflight_on(&self, handle: HandleRef) -> u32 {
        self.handles.get(&handle).map_or(0, |state| state.inflight)
    }

    async fn write(&mut self, frame: &[u8], deadline: Instant) -> Result<(), EngineError> {
        if self.poisoned {
            return Err(EngineError::Poisoned);
        }
        // A send abandoned half-way would desynchronise framing: the channel
        // stays poisoned unless the send completes.
        self.poisoned = true;
        match timeout_at(deadline, self.pipe.send(frame)).await {
            Ok(Ok(())) => {
                self.poisoned = false;
                self.stats.bytes_out += frame.len() as u64;
                Ok(())
            }
            Ok(Err(PipeError)) => Err(EngineError::Pipe),
            Err(_) => Err(EngineError::Deadline),
        }
    }

    fn allocate_id(&mut self) -> u32 {
        loop {
            let id = self.next_id;
            self.next_id = self.next_id.wrapping_add(1);
            if !self.outstanding.contains_key(&id) {
                return id;
            }
        }
    }

    /// Send one request carrying `argument` (a path, or `handle`'s raw bytes
    /// when `argument` is None). Returns its id; the reply is attributed by
    /// `next_reply`.
    pub(super) async fn send(
        &mut self,
        op: Op,
        handle: Option<HandleRef>,
        argument: Option<&[u8]>,
        deadline: Instant,
    ) -> Result<u32, EngineError> {
        self.send_request(op, handle, argument, Tail::None, deadline)
            .await
    }

    /// OPEN `path` for reading only (`SSH_FXF_READ`, no attributes). A
    /// HANDLE reply is adopted as a fresh incarnation (`adopt_handle`).
    pub(super) async fn open_for_reading(
        &mut self,
        path: &[u8],
        deadline: Instant,
    ) -> Result<u32, EngineError> {
        self.send_request(Op::Open, None, Some(path), Tail::OpenForReading, deadline)
            .await
    }

    /// READ `length` bytes at `offset` of an open file handle; in flight on
    /// that handle until its reply is read.
    pub(super) async fn read(
        &mut self,
        handle: HandleRef,
        offset: u64,
        length: u32,
        deadline: Instant,
    ) -> Result<u32, EngineError> {
        self.send_request(
            Op::Read,
            Some(handle),
            None,
            Tail::Read { offset, length },
            deadline,
        )
        .await
    }

    /// FSTAT an open file handle; in flight on that handle until answered.
    pub(super) async fn fstat(
        &mut self,
        handle: HandleRef,
        deadline: Instant,
    ) -> Result<u32, EngineError> {
        self.send_request(Op::Fstat, Some(handle), None, Tail::None, deadline)
            .await
    }

    /// One EXTENDED request naming `extension`, without further fields.
    pub(super) async fn extended(
        &mut self,
        extension: &[u8],
        deadline: Instant,
    ) -> Result<u32, EngineError> {
        self.send_request(Op::Extended, None, Some(extension), Tail::None, deadline)
            .await
    }

    async fn send_request(
        &mut self,
        op: Op,
        handle: Option<HandleRef>,
        argument: Option<&[u8]>,
        tail: Tail,
        deadline: Instant,
    ) -> Result<u32, EngineError> {
        if self.poisoned {
            return Err(EngineError::Poisoned);
        }
        if self.outstanding.len() >= self.limits.max_outstanding as usize {
            return Err(EngineError::TooManyOutstanding);
        }
        let raw = match (handle, argument) {
            (Some(handle), None) => self
                .handles
                .get(&handle)
                .map(|state| state.raw.clone())
                .ok_or(EngineError::UnknownHandle)?,
            (None, Some(path)) if path.len() <= self.limits.max_path as usize => path.to_vec(),
            (None, Some(_)) => return Err(EngineError::RequestTooLong),
            _ => return Err(EngineError::UnknownHandle),
        };
        let id = self.allocate_id();
        let request = Request::new(op.kind()).u32(id).string(&raw);
        let frame = match tail {
            Tail::None => request,
            Tail::OpenForReading => request.u32(wire::FXF_READ).u32(0),
            Tail::Read { offset, length } => request.u64(offset).u32(length),
        }
        .finish();
        if let Some(state) = handle.and_then(|handle| self.handles.get_mut(&handle)) {
            state.inflight += 1;
        }
        self.outstanding.insert(id, Pending { op, handle });
        self.stats.requests += 1;
        self.stats.max_outstanding = self.stats.max_outstanding.max(self.outstanding.len());
        self.write(&frame, deadline).await?;
        Ok(id)
    }

    /// Adopt a HANDLE reply as a fresh local incarnation.
    pub(super) fn adopt_handle(&mut self, payload: &[u8]) -> Result<HandleRef, EngineError> {
        let raw = wire::read_handle(payload, &self.limits)
            .inspect_err(|_| self.poisoned = true)?
            .to_vec();
        let incarnation = HandleRef(self.next_incarnation);
        self.next_incarnation += 1;
        self.handles
            .insert(incarnation, HandleState { raw, inflight: 0 });
        Ok(incarnation)
    }

    /// CLOSE a handle. Refused while requests on it are unanswered: collect
    /// every reply, then CLOSE, then await its STATUS. The incarnation is
    /// retired before sending, so nothing can reference it again.
    pub(super) async fn close(
        &mut self,
        handle: HandleRef,
        deadline: Instant,
    ) -> Result<u32, EngineError> {
        let state = self
            .handles
            .get(&handle)
            .ok_or(EngineError::UnknownHandle)?;
        if state.inflight != 0 {
            return Err(EngineError::HandleBusy {
                inflight: state.inflight,
            });
        }
        let raw = state.raw.clone();
        self.handles.remove(&handle);
        self.send(Op::Close, None, Some(&raw), deadline).await
    }

    /// Forget a handle whose CLOSE cannot be sent (poisoned channel or no
    /// cleanup allowance); the server releases it with the channel.
    pub(super) fn abandon_handles(&mut self) -> usize {
        let count = self.handles.len();
        self.handles.clear();
        count
    }

    fn poison<T>(&mut self, error: EngineError) -> Result<T, EngineError> {
        self.poisoned = true;
        Err(error)
    }

    fn try_extract(&mut self) -> Result<Option<(u8, Vec<u8>, u64)>, EngineError> {
        if self.rx.len() < 4 {
            return Ok(None);
        }
        let length = u32::from_be_bytes([self.rx[0], self.rx[1], self.rx[2], self.rx[3]]);
        if length > self.limits.max_packet {
            return self.poison(EngineError::PacketTooLarge {
                declared: u64::from(length),
                limit: u64::from(self.limits.max_packet),
            });
        }
        if length == 0 {
            return self.poison(WireError::Truncated("frame type").into());
        }
        let total = 4 + length as usize;
        if self.rx.len() < total {
            return Ok(None);
        }
        let kind = self.rx[4];
        let payload = self.rx[5..total].to_vec();
        self.rx.drain(..total);
        if self.rx.is_empty() && self.rx.capacity() > 64 * 1024 {
            self.rx = Vec::new();
        }
        Ok(Some((kind, payload, total as u64)))
    }

    /// Next whole frame. Cancel-safe: the only await is `Pipe::recv`, and
    /// buffered bytes stay in `rx` across calls.
    async fn read_frame(&mut self) -> Result<(u8, Vec<u8>, u64), EngineError> {
        loop {
            if self.poisoned {
                return Err(EngineError::Poisoned);
            }
            if let Some(frame) = self.try_extract()? {
                return Ok(frame);
            }
            match self.pipe.recv().await {
                PipeEvent::Data(data) => {
                    if self.rx.len() + data.len()
                        > 4 + self.limits.max_packet as usize + MAX_TRANSPORT_CHUNK
                    {
                        return self.poison(EngineError::PacketTooLarge {
                            declared: (self.rx.len() + data.len()) as u64,
                            limit: u64::from(self.limits.max_packet),
                        });
                    }
                    self.stats.bytes_in += data.len() as u64;
                    self.rx.extend_from_slice(&data);
                    self.stats.max_rx_buffer = self.stats.max_rx_buffer.max(self.rx.len());
                }
                PipeEvent::Stderr(length) => self.stats.stderr_bytes += length as u64,
                PipeEvent::Eof | PipeEvent::Closed => {
                    return self.poison(EngineError::ChannelEnded);
                }
                PipeEvent::Success => self.subsystem_confirmed = true,
                PipeEvent::Failure if !self.subsystem_confirmed => {
                    return self.poison(EngineError::SubsystemRefused);
                }
                PipeEvent::Failure | PipeEvent::Other => {}
            }
        }
    }

    /// Read and attribute the next reply. Cancel-safe (see `read_frame`).
    pub(super) async fn next_reply(&mut self) -> Result<Reply, EngineError> {
        let (kind, payload, frame_bytes) = self.read_frame().await?;
        if payload.len() < 4 {
            return self.poison(WireError::Truncated("reply id").into());
        }
        let id = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
        let Some(pending) = self.outstanding.remove(&id) else {
            return self.poison(EngineError::UnknownReplyId(id));
        };
        if let Some(state) = pending
            .handle
            .and_then(|handle| self.handles.get_mut(&handle))
        {
            state.inflight = state.inflight.saturating_sub(1);
        }
        self.stats.replies += 1;
        Ok(Reply {
            id,
            op: pending.op,
            kind,
            payload: payload[4..].to_vec(),
            frame_bytes,
        })
    }

    /// Retire the channel without touching any other, sending at most
    /// `messages` channel messages (the cleanup allowance's calls): EOF first,
    /// so the server (OpenSSH sftp-server exits on stdin EOF, closing its
    /// handles) initiates the CLOSE that russh can confirm; if none arrives by
    /// `wait` and a message remains before `force_by`, send CLOSE ourselves
    /// (its confirmation is never visible: russh R1). No message is sent once
    /// its deadline has passed (`timeout_at` would still poll an immediately
    /// ready send); with none, the channel ends with its connection.
    pub(super) async fn retire(
        mut self,
        wait: Instant,
        force_by: Instant,
        messages: u64,
    ) -> Retired {
        let mut retired = Retired {
            abandoned_requests: self.outstanding.len(),
            abandoned_handles: self.handles.len(),
            ..Retired::default()
        };
        if messages == 0 || Instant::now() >= wait {
            return retired;
        }
        retired.messages = 1;
        retired.eof_sent = matches!(timeout_at(wait, self.pipe.send_eof()).await, Ok(Ok(())));
        loop {
            match timeout_at(wait, self.pipe.recv()).await {
                Ok(PipeEvent::Closed) => {
                    retired.server_close_seen = true;
                    break;
                }
                Ok(PipeEvent::Data(data)) => retired.late_bytes += data.len() as u64,
                Ok(PipeEvent::Stderr(length)) => retired.late_bytes += length as u64,
                Ok(_) => {}
                Err(_) => break,
            }
        }
        if !retired.server_close_seen && messages >= 2 && Instant::now() < force_by {
            retired.messages = 2;
            retired.forced_close_sent = matches!(
                timeout_at(force_by, self.pipe.send_close()).await,
                Ok(Ok(()))
            );
        }
        retired
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use tokio::sync::mpsc;

    use super::*;

    pub(in super::super) struct ScriptPipe {
        pub tx: mpsc::UnboundedSender<Vec<u8>>,
        pub rx: mpsc::UnboundedReceiver<PipeEvent>,
    }

    impl Pipe for ScriptPipe {
        async fn send(&mut self, frame: &[u8]) -> Result<(), PipeError> {
            self.tx.send(frame.to_vec()).map_err(|_| PipeError)
        }
        async fn recv(&mut self) -> PipeEvent {
            self.rx.recv().await.unwrap_or(PipeEvent::Closed)
        }
        async fn send_eof(&mut self) -> Result<(), PipeError> {
            Ok(())
        }
        async fn send_close(&mut self) -> Result<(), PipeError> {
            Ok(())
        }
    }

    fn deadline() -> Instant {
        Instant::now() + Duration::from_secs(5)
    }

    fn frame(kind: u8, id: Option<u32>, body: &[u8]) -> Vec<u8> {
        let mut frame = vec![0, 0, 0, 0, kind];
        if let Some(id) = id {
            frame.extend_from_slice(&id.to_be_bytes());
        }
        frame.extend_from_slice(body);
        let length = (frame.len() - 4) as u32;
        frame[0..4].copy_from_slice(&length.to_be_bytes());
        frame
    }

    fn status(id: u32, code: u32) -> Vec<u8> {
        let mut body = code.to_be_bytes().to_vec();
        body.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0]);
        frame(wire::FXP_STATUS, Some(id), &body)
    }

    fn handle(id: u32, raw: &[u8]) -> Vec<u8> {
        let mut body = (raw.len() as u32).to_be_bytes().to_vec();
        body.extend_from_slice(raw);
        frame(wire::FXP_HANDLE, Some(id), &body)
    }

    type Requests = Arc<Mutex<Vec<(u8, u32, Vec<u8>)>>>;

    /// Engine over a server that answers INIT, then hands every later
    /// request to `script`, whose frames are delivered in the given order.
    async fn engine_with(
        script: impl FnMut(u8, u32, &[u8]) -> Vec<Vec<u8>> + Send + 'static,
    ) -> (Engine<ScriptPipe>, Requests) {
        let (engine, requests, _) = engine_with_frames(script).await;
        (engine, requests)
    }

    /// As [`engine_with`], also keeping every whole request frame.
    async fn engine_with_frames(
        mut script: impl FnMut(u8, u32, &[u8]) -> Vec<Vec<u8>> + Send + 'static,
    ) -> (Engine<ScriptPipe>, Requests, Arc<Mutex<Vec<Vec<u8>>>>) {
        let (client_tx, mut server_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (server_tx, client_rx) = mpsc::unbounded_channel::<PipeEvent>();
        let requests: Requests = Arc::default();
        let frames: Arc<Mutex<Vec<Vec<u8>>>> = Arc::default();
        let log = Arc::clone(&requests);
        let frame_log = Arc::clone(&frames);
        tokio::spawn(async move {
            while let Some(request) = server_rx.recv().await {
                let kind = request[4];
                let replies = if kind == wire::FXP_INIT {
                    vec![frame(wire::FXP_VERSION, None, &3u32.to_be_bytes())]
                } else {
                    frame_log.lock().unwrap().push(request.clone());
                    let id = u32::from_be_bytes(request[5..9].try_into().unwrap());
                    let length = u32::from_be_bytes(request[9..13].try_into().unwrap()) as usize;
                    let argument = request[13..13 + length].to_vec();
                    log.lock().unwrap().push((kind, id, argument.clone()));
                    script(kind, id, &argument)
                };
                for reply in replies {
                    if server_tx.send(PipeEvent::Data(reply)).is_err() {
                        return;
                    }
                }
            }
        });
        let pipe = ScriptPipe {
            tx: client_tx,
            rx: client_rx,
        };
        let engine = Engine::start(pipe, ProtocolLimits::PROTOTYPE, deadline())
            .await
            .unwrap();
        (engine, requests, frames)
    }

    #[tokio::test]
    async fn file_reads_encode_open_read_and_fstat_and_close_waits_for_them() {
        let mut held = Vec::new();
        let (mut engine, requests, frames) = engine_with_frames(move |kind, id, _| match kind {
            wire::FXP_OPEN => vec![handle(id, b"F")],
            wire::FXP_READ | wire::FXP_FSTAT => {
                held.push(id);
                Vec::new()
            }
            // An unrelated LSTAT releases the held replies, newest first.
            wire::FXP_LSTAT => held
                .drain(..)
                .rev()
                .map(|id| status(id, wire::FX_EOF))
                .chain([status(id, wire::FX_OK)])
                .collect(),
            _ => vec![status(id, wire::FX_OK)],
        })
        .await;
        engine
            .open_for_reading(b"/data/a.parquet", deadline())
            .await
            .unwrap();
        let reply = engine.next_reply().await.unwrap();
        assert_eq!(reply.op, Op::Open);
        let file = engine.adopt_handle(&reply.payload).unwrap();
        engine
            .read(file, 1 << 33, 32 * 1024, deadline())
            .await
            .unwrap();
        engine.fstat(file, deadline()).await.unwrap();
        assert_eq!(engine.inflight_on(file), 2);
        assert_eq!(
            engine.close(file, deadline()).await,
            Err(EngineError::HandleBusy { inflight: 2 })
        );
        engine
            .send(Op::Lstat, None, Some(b"/x"), deadline())
            .await
            .unwrap();
        let mut ops = Vec::new();
        for _ in 0..3 {
            ops.push(engine.next_reply().await.unwrap().op);
        }
        assert_eq!(ops, vec![Op::Fstat, Op::Read, Op::Lstat]);
        assert_eq!(engine.inflight_on(file), 0);
        engine.close(file, deadline()).await.unwrap();
        assert_eq!(engine.next_reply().await.unwrap().op, Op::Close);

        let frames = frames.lock().unwrap().clone();
        // OPEN: path, pflags READ only, empty ATTRS.
        let open = &frames[0];
        assert_eq!(open[4], wire::FXP_OPEN);
        assert_eq!(&open[13..13 + 15], b"/data/a.parquet");
        assert_eq!(&open[28..32], &wire::FXF_READ.to_be_bytes());
        assert_eq!(&open[32..36], &0u32.to_be_bytes());
        assert_eq!(open.len(), 36);
        // READ: handle bytes, then the offset and the length.
        let read = &frames[1];
        assert_eq!(read[4], wire::FXP_READ);
        assert_eq!(&read[13..14], b"F");
        assert_eq!(&read[14..22], &(1u64 << 33).to_be_bytes());
        assert_eq!(&read[22..26], &(32u32 * 1024).to_be_bytes());
        assert_eq!(read.len(), 26);
        // FSTAT: the handle only.
        assert_eq!(frames[2][4], wire::FXP_FSTAT);
        assert_eq!(&frames[2][13..], b"F");
        let kinds: Vec<u8> = requests.lock().unwrap().iter().map(|r| r.0).collect();
        assert_eq!(
            kinds,
            vec![
                wire::FXP_OPEN,
                wire::FXP_READ,
                wire::FXP_FSTAT,
                wire::FXP_LSTAT,
                wire::FXP_CLOSE
            ]
        );
        // The closed incarnation can never be read again.
        assert_eq!(
            engine.read(file, 0, 1, deadline()).await,
            Err(EngineError::UnknownHandle)
        );
    }

    #[tokio::test]
    async fn an_extended_request_names_its_extension() {
        let (mut engine, requests, frames) =
            engine_with_frames(|_, id, _| vec![status(id, wire::FX_OP_UNSUPPORTED)]).await;
        assert!(!engine.has_extension(wire::LIMITS_EXTENSION));
        engine
            .extended(wire::LIMITS_EXTENSION, deadline())
            .await
            .unwrap();
        assert_eq!(engine.next_reply().await.unwrap().op, Op::Extended);
        let frames = frames.lock().unwrap().clone();
        assert_eq!(frames[0][4], wire::FXP_EXTENDED);
        assert_eq!(&frames[0][13..], wire::LIMITS_EXTENSION);
        assert_eq!(requests.lock().unwrap()[0].2, wire::LIMITS_EXTENSION);
    }

    #[tokio::test]
    async fn replies_are_attributed_by_id_whatever_their_arrival_order() {
        let mut held = Vec::new();
        let (mut engine, _) = engine_with(move |_, id, _| {
            held.push(id);
            if held.len() == 3 {
                // Answer the third request first, then the first two.
                held.drain(..)
                    .rev()
                    .map(|id| status(id, wire::FX_OK))
                    .collect()
            } else {
                Vec::new()
            }
        })
        .await;
        let ids = [
            engine
                .send(Op::Lstat, None, Some(b"/a"), deadline())
                .await
                .unwrap(),
            engine
                .send(Op::Lstat, None, Some(b"/b"), deadline())
                .await
                .unwrap(),
            engine
                .send(Op::RealPath, None, Some(b"."), deadline())
                .await
                .unwrap(),
        ];
        let mut arrived = Vec::new();
        for _ in 0..3 {
            let reply = engine.next_reply().await.unwrap();
            arrived.push((reply.id, reply.op));
        }
        assert_eq!(
            arrived,
            vec![
                (ids[2], Op::RealPath),
                (ids[1], Op::Lstat),
                (ids[0], Op::Lstat)
            ]
        );
        assert_eq!(engine.outstanding(), 0);
    }

    #[tokio::test]
    async fn a_reply_for_an_unknown_id_poisons_the_channel() {
        let (mut engine, _) =
            engine_with(|_, id, _| vec![status(id.wrapping_add(77), wire::FX_OK)]).await;
        engine
            .send(Op::Lstat, None, Some(b"/x"), deadline())
            .await
            .unwrap();
        assert!(matches!(
            engine.next_reply().await,
            Err(EngineError::UnknownReplyId(_))
        ));
        assert!(engine.is_poisoned());
        assert!(matches!(
            engine.send(Op::Lstat, None, Some(b"/y"), deadline()).await,
            Err(EngineError::Poisoned)
        ));
    }

    #[tokio::test]
    async fn an_oversize_declared_reply_is_refused_at_its_length_header() {
        let (mut engine, _) = engine_with(|_, id, _| {
            let mut header = 0x2000_0000u32.to_be_bytes().to_vec(); // 512 MiB
            header.push(wire::FXP_NAME);
            header.extend_from_slice(&id.to_be_bytes());
            vec![header]
        })
        .await;
        engine
            .send(Op::Lstat, None, Some(b"/x"), deadline())
            .await
            .unwrap();
        let error = engine.next_reply().await.err().unwrap();
        assert_eq!(
            error,
            EngineError::PacketTooLarge {
                declared: 0x2000_0000,
                limit: 256 * 1024
            }
        );
        assert!(
            engine.buffered_bytes() < 1024,
            "nothing was reserved for it"
        );
    }

    #[tokio::test]
    async fn a_retired_incarnation_never_reaches_a_reused_handle() {
        let (mut engine, requests) = engine_with(|kind, id, _| match kind {
            // The server hands out identical handle bytes for both directories.
            wire::FXP_OPENDIR => vec![handle(id, b"\x00\x00\x00\x00")],
            _ => vec![status(id, wire::FX_OK)],
        })
        .await;
        engine
            .send(Op::OpenDir, None, Some(b"/a"), deadline())
            .await
            .unwrap();
        let reply = engine.next_reply().await.unwrap();
        let first = engine.adopt_handle(&reply.payload).unwrap();
        engine.close(first, deadline()).await.unwrap();
        engine.next_reply().await.unwrap();
        engine
            .send(Op::OpenDir, None, Some(b"/b"), deadline())
            .await
            .unwrap();
        let reply = engine.next_reply().await.unwrap();
        let second = engine.adopt_handle(&reply.payload).unwrap();
        assert_ne!(first, second);
        let sent = requests.lock().unwrap().len();
        assert_eq!(
            engine
                .send(Op::ReadDir, Some(first), None, deadline())
                .await,
            Err(EngineError::UnknownHandle)
        );
        assert_eq!(
            requests.lock().unwrap().len(),
            sent,
            "nothing was sent for the stale incarnation"
        );
        assert!(
            engine
                .send(Op::ReadDir, Some(second), None, deadline())
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn close_waits_for_every_reply_on_its_handle() {
        let mut held = Vec::new();
        let (mut engine, requests) = engine_with(move |kind, id, _| match kind {
            wire::FXP_OPENDIR => vec![handle(id, b"H")],
            wire::FXP_READDIR => {
                held.push(id);
                Vec::new()
            }
            wire::FXP_LSTAT => held
                .drain(..)
                .map(|id| status(id, wire::FX_EOF))
                .chain([status(id, wire::FX_OK)])
                .collect(),
            _ => vec![status(id, wire::FX_OK)],
        })
        .await;
        engine
            .send(Op::OpenDir, None, Some(b"/d"), deadline())
            .await
            .unwrap();
        let reply = engine.next_reply().await.unwrap();
        let directory = engine.adopt_handle(&reply.payload).unwrap();
        engine
            .send(Op::ReadDir, Some(directory), None, deadline())
            .await
            .unwrap();
        assert_eq!(
            engine.close(directory, deadline()).await,
            Err(EngineError::HandleBusy { inflight: 1 })
        );
        // An unrelated request releases the held READDIR's reply first.
        engine
            .send(Op::Lstat, None, Some(b"/x"), deadline())
            .await
            .unwrap();
        engine.next_reply().await.unwrap();
        engine.next_reply().await.unwrap();
        engine.close(directory, deadline()).await.unwrap();
        assert_eq!(engine.next_reply().await.unwrap().op, Op::Close);
        assert_eq!(engine.open_handles(), 0);
        let kinds: Vec<u8> = requests
            .lock()
            .unwrap()
            .iter()
            .map(|request| request.0)
            .collect();
        assert_eq!(kinds.last(), Some(&wire::FXP_CLOSE));
    }

    #[tokio::test]
    async fn a_dropped_wait_loses_nothing_and_the_late_reply_is_still_attributed() {
        let (mut engine, _) = engine_with(|_, _, _| Vec::new()).await;
        let id = engine
            .send(Op::Lstat, None, Some(b"/x"), deadline())
            .await
            .unwrap();
        // The wait is dropped (a stop raced it); the reply arrives later.
        assert!(
            tokio::time::timeout(Duration::from_millis(50), engine.next_reply())
                .await
                .is_err()
        );
        assert_eq!(
            engine.outstanding(),
            1,
            "the dropped wait kept the request accounted"
        );
        assert!(!engine.is_poisoned());
        // Feed the late reply through the pipe directly, split mid-frame.
        let late = status(id, wire::FX_NO_SUCH_FILE);
        let (feed, receiver) = mpsc::unbounded_channel();
        feed.send(PipeEvent::Data(late[..3].to_vec())).unwrap();
        feed.send(PipeEvent::Data(late[3..].to_vec())).unwrap();
        engine.pipe.rx = receiver;
        let reply = engine.next_reply().await.unwrap();
        assert_eq!((reply.id, reply.kind), (id, wire::FXP_STATUS));
        assert_eq!(engine.outstanding(), 0);
    }

    #[tokio::test]
    async fn an_eof_from_the_server_ends_the_channel_and_retire_counts_late_bytes() {
        let (client_tx, _server_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (server_tx, client_rx) = mpsc::unbounded_channel::<PipeEvent>();
        server_tx
            .send(PipeEvent::Data(frame(
                wire::FXP_VERSION,
                None,
                &3u32.to_be_bytes(),
            )))
            .unwrap();
        let mut engine = Engine::start(
            ScriptPipe {
                tx: client_tx,
                rx: client_rx,
            },
            ProtocolLimits::PROTOTYPE,
            deadline(),
        )
        .await
        .unwrap();
        // Part of a length header, then the server's EOF.
        server_tx.send(PipeEvent::Data(vec![0; 3])).unwrap();
        server_tx.send(PipeEvent::Eof).unwrap();
        assert_eq!(
            engine.next_reply().await.err(),
            Some(EngineError::ChannelEnded)
        );
        server_tx.send(PipeEvent::Data(vec![1; 7])).unwrap();
        server_tx.send(PipeEvent::Closed).unwrap();
        let retired = engine.retire(deadline(), deadline(), 2).await;
        assert!(retired.eof_sent && retired.server_close_seen && !retired.forced_close_sent);
        assert_eq!(retired.late_bytes, 7);
    }

    #[tokio::test]
    async fn a_subsystem_refusal_before_version_is_reported() {
        let (client_tx, _server_rx) = mpsc::unbounded_channel::<Vec<u8>>();
        let (server_tx, client_rx) = mpsc::unbounded_channel::<PipeEvent>();
        server_tx.send(PipeEvent::Failure).unwrap();
        let result = Engine::start(
            ScriptPipe {
                tx: client_tx,
                rx: client_rx,
            },
            ProtocolLimits::PROTOTYPE,
            deadline(),
        )
        .await;
        assert_eq!(result.err(), Some(EngineError::SubsystemRefused));
    }
}
