//! Candidate B: an owned, bounded SFTP v3 browse/read engine.
//!
//! One engine owns one SFTP channel. It has no background task: replies are
//! read only while the owner awaits them, so every in-flight request, open
//! handle and buffered byte is visible in this struct. Replies are attributed
//! by request id; handles are tracked by a local incarnation so a server that
//! reuses handle bytes after CLOSE can never receive a stale request for the
//! new directory. Dropping an in-progress future leaves the bookkeeping
//! consistent (`drain_all` + `close_all_handles` settle it), except an
//! interrupted send, which poisons the channel because framing may be lost.

pub mod wire;

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::time::Duration;

use bytes::{Buf, Bytes, BytesMut};
use russh::client::Msg;
use russh::{Channel, ChannelMsg};
use tokio::time::Instant;

use wire::{Attrs, Limits, Req, Status, WireError};

/// Largest single transport chunk accepted into the reassembly buffer. russh
/// itself refuses SSH packets above 256 KiB plus headroom.
const MAX_TRANSPORT_CHUNK: usize = 300 * 1024;

pub enum PipeEvent {
    Data(Bytes),
    Stderr(usize),
    Eof,
    Closed,
    Other(&'static str),
}

/// The byte channel under the engine: a russh channel in the application,
/// an in-memory duplex in unit tests.
pub trait Pipe: Send {
    fn send(&mut self, frame: Bytes) -> impl Future<Output = Result<(), String>> + Send;
    fn recv(&mut self) -> impl Future<Output = PipeEvent> + Send;
}

pub struct RusshPipe {
    pub ch: Channel<Msg>,
}

impl Pipe for RusshPipe {
    async fn send(&mut self, frame: Bytes) -> Result<(), String> {
        self.ch.data(&frame[..]).await.map_err(|e| e.to_string())
    }
    async fn recv(&mut self) -> PipeEvent {
        match self.ch.wait().await {
            Some(ChannelMsg::Data { data }) => PipeEvent::Data(data),
            Some(ChannelMsg::ExtendedData { data, .. }) => PipeEvent::Stderr(data.len()),
            Some(ChannelMsg::Eof) => PipeEvent::Eof,
            Some(ChannelMsg::Close) | None => PipeEvent::Closed,
            Some(ChannelMsg::Success) => PipeEvent::Other("success"),
            Some(ChannelMsg::Failure) => PipeEvent::Other("failure"),
            Some(ChannelMsg::ExitStatus { .. }) => PipeEvent::Other("exit-status"),
            Some(ChannelMsg::WindowAdjusted { .. }) => PipeEvent::Other("window-adjusted"),
            Some(_) => PipeEvent::Other("other"),
        }
    }
}

// Variant fields are reported through Debug/Display in scenario output.
#[allow(dead_code)]
#[derive(Debug)]
pub enum EngineError {
    Wire(WireError),
    PacketTooLarge { declared: u32, limit: u32 },
    UnknownReplyId(u32),
    UnexpectedReply { op: Op, kind: u8 },
    ChannelEnded(&'static str),
    SubsystemRefused,
    Deadline,
    Poisoned(String),
    Pipe(String),
    TooManyOutstanding,
    Busy,
    HandleNotSettled { inflight: u32 },
    UnknownHandle,
}

impl std::fmt::Display for EngineError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl From<WireError> for EngineError {
    fn from(e: WireError) -> Self {
        EngineError::Wire(e)
    }
}

type R<T> = Result<T, EngineError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    OpenDir,
    ReadDir,
    Close,
    Lstat,
    RealPath,
    Open,
    Read,
    Extended,
}

#[derive(Clone, Copy, Debug)]
struct Pending {
    /// Kept for diagnostics; attribution itself is by request id.
    #[allow(dead_code)]
    op: Op,
    handle: Option<u64>,
}

struct HandleState {
    raw: Vec<u8>,
    inflight: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HandleRef(u64);

struct Frame {
    kind: u8,
    payload: Bytes,
}

#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub requests: u64,
    pub replies: u64,
    pub frames: u64,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub stderr_bytes: u64,
    pub max_rx_buffer: usize,
    pub max_outstanding_seen: usize,
}

pub struct Engine<P: Pipe> {
    pipe: P,
    pub limits: Limits,
    rx: BytesMut,
    next_id: u32,
    outstanding: HashMap<u32, Pending>,
    parked: HashMap<u32, (Pending, Frame)>,
    handles: HashMap<u64, HandleState>,
    next_incarnation: u64,
    poisoned: Option<String>,
    subsystem_confirmed: bool,
    pub stats: Stats,
    pub server_version: u32,
    pub extensions: Vec<(Vec<u8>, Vec<u8>)>,
}

#[derive(Clone, Copy, Debug)]
pub struct ListOptions {
    pub readahead: u32,
    pub deadline: Instant,
    /// Spike-only cancellation trigger: stop issuing once this many entries arrived.
    pub stop_after_entries: Option<u64>,
}

#[derive(Clone, Debug, Default)]
pub struct ListReport {
    pub opendir_status: Option<Status>,
    pub entries: u64,
    pub dot_entries: u64,
    pub batches: u64,
    pub readdir_requests: u64,
    pub eof_seq: Option<u64>,
    pub eof_arrived_before_earlier_reply: u64,
    pub max_buffered_out_of_order: usize,
    pub names_after_eof: u64,
    pub drained_after_cancel: u64,
    pub cancelled: Option<&'static str>,
    pub error_status: Option<Status>,
    pub close_status: Option<Status>,
    pub first_batch_ms: Option<f64>,
    pub total_ms: f64,
}

impl ListReport {
    /// What the end of this pass can honestly claim (design §6.4).
    pub fn completeness_basis(&self) -> &'static str {
        if self.cancelled.is_some() || self.error_status.is_some() {
            "Partial"
        } else if self.names_after_eof > 0 {
            "Unknown"
        } else if self.eof_seq.is_some() {
            // OpenSSH may have skipped lstat failures before EOF.
            "ServerReported"
        } else {
            "Unknown"
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "opendirStatus": self.opendir_status.as_ref().map(|s| s.code_name()),
            "entries": self.entries,
            "dotEntries": self.dot_entries,
            "batches": self.batches,
            "readdirRequests": self.readdir_requests,
            "eofSeq": self.eof_seq,
            "eofArrivedBeforeEarlierReply": self.eof_arrived_before_earlier_reply,
            "maxBufferedOutOfOrder": self.max_buffered_out_of_order,
            "namesAfterEof": self.names_after_eof,
            "drainedAfterCancel": self.drained_after_cancel,
            "cancelled": self.cancelled,
            "errorStatus": self.error_status.as_ref().map(|s| s.code_name()),
            "closeStatus": self.close_status.as_ref().map(|s| s.code_name()),
            "completenessBasis": self.completeness_basis(),
            "firstBatchMs": self.first_batch_ms,
            "totalMs": self.total_ms,
        })
    }
}

fn is_dot(name: &[u8]) -> bool {
    name == b"." || name == b".."
}

impl<P: Pipe> Engine<P> {
    /// Send INIT and wait for VERSION (protocol 3 only).
    pub async fn start(pipe: P, limits: Limits, deadline: Instant) -> R<Self> {
        let mut e = Self {
            pipe,
            limits,
            rx: BytesMut::with_capacity(64 * 1024),
            next_id: 1,
            outstanding: HashMap::new(),
            parked: HashMap::new(),
            handles: HashMap::new(),
            next_incarnation: 1,
            poisoned: None,
            subsystem_confirmed: false,
            stats: Stats::default(),
            server_version: 0,
            extensions: Vec::new(),
        };
        e.write(Req::new(wire::FXP_INIT).u32(3).finish()).await?;
        let (kind, payload) = e.read_raw(deadline).await?;
        if kind != wire::FXP_VERSION {
            return Err(EngineError::Wire(WireError::UnexpectedType {
                expected: "VERSION",
                got: kind,
            }));
        }
        let mut r = wire::Rd::new(&payload);
        e.server_version = r.u32("version")?;
        while r.remaining() > 0 {
            if e.extensions.len() as u32 >= e.limits.max_version_extensions {
                return Err(EngineError::Wire(WireError::TooMany {
                    what: "version extensions",
                    declared: e.extensions.len() as u64 + 1,
                    limit: e.limits.max_version_extensions as u64,
                }));
            }
            let name = r
                .string("extension name", e.limits.max_extension_bytes)?
                .to_vec();
            let data = r
                .string("extension data", e.limits.max_extension_bytes)?
                .to_vec();
            e.extensions.push((name, data));
        }
        if e.server_version != 3 {
            return Err(EngineError::Wire(WireError::UnexpectedType {
                expected: "version 3",
                got: 0,
            }));
        }
        Ok(e)
    }

    pub fn outstanding(&self) -> usize {
        self.outstanding.len()
    }
    pub fn open_handles(&self) -> usize {
        self.handles.len()
    }
    pub fn is_poisoned(&self) -> Option<&str> {
        self.poisoned.as_deref()
    }
    fn poison(&mut self, why: String) {
        if self.poisoned.is_none() {
            self.poisoned = Some(why);
        }
    }

    async fn write(&mut self, frame: Bytes) -> R<()> {
        if let Some(p) = &self.poisoned {
            return Err(EngineError::Poisoned(p.clone()));
        }
        let n = frame.len() as u64;
        // A send interrupted half-way would desynchronise framing.
        self.poisoned = Some("send interrupted".into());
        let r = self.pipe.send(frame).await;
        self.poisoned = None;
        match r {
            Ok(()) => {
                self.stats.bytes_out += n;
                Ok(())
            }
            Err(e) => {
                self.poison(format!("send failed: {e}"));
                Err(EngineError::Pipe(e))
            }
        }
    }

    fn alloc_id(&mut self) -> u32 {
        loop {
            let id = self.next_id;
            self.next_id = self.next_id.wrapping_add(1);
            if !self.outstanding.contains_key(&id) && !self.parked.contains_key(&id) {
                return id;
            }
        }
    }

    async fn request(
        &mut self,
        op: Op,
        handle: Option<u64>,
        build: impl FnOnce(u32) -> Bytes,
    ) -> R<u32> {
        if let Some(p) = &self.poisoned {
            return Err(EngineError::Poisoned(p.clone()));
        }
        if self.outstanding.len() + self.parked.len() >= self.limits.max_outstanding as usize {
            return Err(EngineError::TooManyOutstanding);
        }
        if let Some(h) = handle {
            let st = self.handles.get_mut(&h).ok_or(EngineError::UnknownHandle)?;
            st.inflight += 1;
        }
        let id = self.alloc_id();
        self.outstanding.insert(id, Pending { op, handle });
        self.stats.requests += 1;
        self.stats.max_outstanding_seen =
            self.stats.max_outstanding_seen.max(self.outstanding.len());
        let frame = build(id);
        self.write(frame).await?;
        Ok(id)
    }

    fn try_extract(&mut self) -> R<Option<(u8, Bytes)>> {
        if self.rx.len() < 4 {
            return Ok(None);
        }
        let len = u32::from_be_bytes([self.rx[0], self.rx[1], self.rx[2], self.rx[3]]);
        if len > self.limits.max_packet_len {
            self.poison("oversize reply".into());
            return Err(EngineError::PacketTooLarge {
                declared: len,
                limit: self.limits.max_packet_len,
            });
        }
        if len == 0 {
            self.poison("empty frame".into());
            return Err(EngineError::Wire(WireError::Truncated("frame type")));
        }
        let total = 4 + len as usize;
        if self.rx.len() < total {
            return Ok(None);
        }
        let mut f = self.rx.split_to(total);
        f.advance(4);
        let kind = f[0];
        f.advance(1);
        Ok(Some((kind, f.freeze())))
    }

    async fn read_raw(&mut self, deadline: Instant) -> R<(u8, Bytes)> {
        loop {
            if let Some(p) = &self.poisoned {
                return Err(EngineError::Poisoned(p.clone()));
            }
            if let Some(fr) = self.try_extract()? {
                self.stats.frames += 1;
                return Ok(fr);
            }
            let ev = match tokio::time::timeout_at(deadline, self.pipe.recv()).await {
                Ok(ev) => ev,
                Err(_) => return Err(EngineError::Deadline),
            };
            match ev {
                PipeEvent::Data(d) => {
                    if self.rx.len() + d.len()
                        > 4 + self.limits.max_packet_len as usize + MAX_TRANSPORT_CHUNK
                    {
                        self.poison("reassembly bound".into());
                        return Err(EngineError::PacketTooLarge {
                            declared: (self.rx.len() + d.len()) as u32,
                            limit: self.limits.max_packet_len,
                        });
                    }
                    self.stats.bytes_in += d.len() as u64;
                    self.rx.extend_from_slice(&d);
                    self.stats.max_rx_buffer = self.stats.max_rx_buffer.max(self.rx.len());
                }
                PipeEvent::Stderr(n) => self.stats.stderr_bytes += n as u64,
                PipeEvent::Eof => {
                    self.poison("server eof".into());
                    return Err(EngineError::ChannelEnded("eof"));
                }
                PipeEvent::Closed => {
                    self.poison("channel closed".into());
                    return Err(EngineError::ChannelEnded("closed"));
                }
                PipeEvent::Other("success") => self.subsystem_confirmed = true,
                PipeEvent::Other("failure") if !self.subsystem_confirmed => {
                    self.poison("subsystem refused".into());
                    return Err(EngineError::SubsystemRefused);
                }
                PipeEvent::Other(_) => {}
            }
        }
    }

    /// Read one reply frame from the wire and attribute it to its request.
    async fn read_reply(&mut self, deadline: Instant) -> R<(u32, Pending, Frame)> {
        let (kind, payload) = self.read_raw(deadline).await?;
        if payload.len() < 4 {
            self.poison("reply without id".into());
            return Err(EngineError::Wire(WireError::Truncated("reply id")));
        }
        let id = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
        let Some(pending) = self.outstanding.remove(&id) else {
            self.poison(format!("reply for unknown id {id}"));
            return Err(EngineError::UnknownReplyId(id));
        };
        if let Some(st) = pending.handle.and_then(|h| self.handles.get_mut(&h)) {
            st.inflight -= 1;
        }
        self.stats.replies += 1;
        Ok((
            id,
            pending,
            Frame {
                kind,
                payload: payload.slice(4..),
            },
        ))
    }

    /// Wait for the reply to `id`, parking replies to other outstanding requests.
    async fn reply(&mut self, id: u32, deadline: Instant) -> R<(Pending, Frame)> {
        if let Some(x) = self.parked.remove(&id) {
            return Ok(x);
        }
        loop {
            let (got, pending, frame) = self.read_reply(deadline).await?;
            if got == id {
                return Ok((pending, frame));
            }
            self.parked.insert(got, (pending, frame));
        }
    }

    /// Collect (and discard) every outstanding reply. Required before CLOSE.
    pub async fn drain_all(&mut self, deadline: Instant) -> R<u64> {
        let mut n = self.parked.len() as u64;
        self.parked.clear();
        while !self.outstanding.is_empty() {
            self.read_reply(deadline).await?;
            n += 1;
        }
        Ok(n)
    }

    fn status_of(&self, frame: &Frame, op: Op) -> R<Status> {
        if frame.kind != wire::FXP_STATUS {
            return Err(EngineError::UnexpectedReply {
                op,
                kind: frame.kind,
            });
        }
        Ok(wire::read_status(&frame.payload, &self.limits)?)
    }

    async fn path_request(&mut self, op: Op, kind: u8, path: &[u8], deadline: Instant) -> R<Frame> {
        if path.len() > self.limits.max_path_len as usize {
            return Err(EngineError::Wire(WireError::TooLong {
                what: "request path",
                declared: path.len() as u64,
                limit: self.limits.max_path_len as u64,
            }));
        }
        let id = self
            .request(op, None, |id| Req::new(kind).u32(id).string(path).finish())
            .await?;
        let (_, frame) = self.reply(id, deadline).await?;
        Ok(frame)
    }

    pub async fn lstat(&mut self, path: &[u8], deadline: Instant) -> R<Result<Attrs, Status>> {
        self.attrs_request(Op::Lstat, wire::FXP_LSTAT, path, deadline)
            .await
    }

    async fn attrs_request(
        &mut self,
        op: Op,
        kind: u8,
        path: &[u8],
        deadline: Instant,
    ) -> R<Result<Attrs, Status>> {
        let frame = self.path_request(op, kind, path, deadline).await?;
        match frame.kind {
            wire::FXP_ATTRS => {
                let mut r = wire::Rd::new(&frame.payload);
                let a = wire::read_attrs(&mut r, &self.limits)?;
                r.end("attrs")?;
                Ok(Ok(a))
            }
            _ => Ok(Err(self.status_of(&frame, op)?)),
        }
    }

    pub async fn realpath(&mut self, path: &[u8], deadline: Instant) -> R<Result<Vec<u8>, Status>> {
        let frame = self
            .path_request(Op::RealPath, wire::FXP_REALPATH, path, deadline)
            .await?;
        match frame.kind {
            wire::FXP_NAME => {
                let mut out = None;
                let mut limits = self.limits;
                limits.max_name_len = self.limits.max_path_len;
                let n = wire::visit_names(&frame.payload, &limits, |e| {
                    out = Some(e.filename.to_vec())
                })?;
                if n != 1 {
                    return Err(EngineError::Wire(WireError::TooMany {
                        what: "realpath names",
                        declared: n as u64,
                        limit: 1,
                    }));
                }
                Ok(Ok(out.unwrap_or_default()))
            }
            _ => Ok(Err(self.status_of(&frame, Op::RealPath)?)),
        }
    }

    fn adopt_handle(&mut self, frame: &Frame, op: Op) -> R<HandleRef> {
        let mut r = wire::Rd::new(&frame.payload);
        let raw = r.string("handle", self.limits.max_handle_len)?.to_vec();
        r.end("handle")?;
        let _ = op;
        let inc = self.next_incarnation;
        self.next_incarnation += 1;
        self.handles.insert(inc, HandleState { raw, inflight: 0 });
        Ok(HandleRef(inc))
    }

    pub async fn opendir(
        &mut self,
        path: &[u8],
        deadline: Instant,
    ) -> R<Result<HandleRef, Status>> {
        let frame = self
            .path_request(Op::OpenDir, wire::FXP_OPENDIR, path, deadline)
            .await?;
        match frame.kind {
            wire::FXP_HANDLE => Ok(Ok(self.adopt_handle(&frame, Op::OpenDir)?)),
            _ => Ok(Err(self.status_of(&frame, Op::OpenDir)?)),
        }
    }

    /// OPEN for reading only (pflags READ, empty attrs).
    pub async fn open_read(
        &mut self,
        path: &[u8],
        deadline: Instant,
    ) -> R<Result<HandleRef, Status>> {
        let id = self
            .request(Op::Open, None, |id| {
                Req::new(wire::FXP_OPEN)
                    .u32(id)
                    .string(path)
                    .u32(0x0000_0001)
                    .u32(0)
                    .finish()
            })
            .await?;
        let (_, frame) = self.reply(id, deadline).await?;
        match frame.kind {
            wire::FXP_HANDLE => Ok(Ok(self.adopt_handle(&frame, Op::Open)?)),
            _ => Ok(Err(self.status_of(&frame, Op::Open)?)),
        }
    }

    fn raw_handle(&self, h: HandleRef) -> R<Vec<u8>> {
        self.handles
            .get(&h.0)
            .map(|s| s.raw.clone())
            .ok_or(EngineError::UnknownHandle)
    }

    /// Send a READ without waiting (pipelining); pair with `await_read`.
    pub async fn send_read(&mut self, h: HandleRef, offset: u64, len: u32) -> R<u32> {
        let raw = self.raw_handle(h)?;
        self.request(Op::Read, Some(h.0), |id| {
            Req::new(wire::FXP_READ)
                .u32(id)
                .string(&raw)
                .u64(offset)
                .u32(len)
                .finish()
        })
        .await
    }

    pub async fn await_read(
        &mut self,
        id: u32,
        max_len: u32,
        deadline: Instant,
    ) -> R<Result<Bytes, Status>> {
        let (_, frame) = self.reply(id, deadline).await?;
        match frame.kind {
            wire::FXP_DATA => {
                let mut r = wire::Rd::new(&frame.payload);
                let d = r.string("data", max_len)?;
                r.end("data")?;
                let start = frame.payload.len() - d.len();
                Ok(Ok(frame.payload.slice(start..)))
            }
            _ => Ok(Err(self.status_of(&frame, Op::Read)?)),
        }
    }

    /// CLOSE a handle. Refused while requests on it are still unanswered:
    /// the invariant is collect every reply, then CLOSE, then wait for STATUS.
    pub async fn close(&mut self, h: HandleRef, deadline: Instant) -> R<Status> {
        let st = self.handles.get(&h.0).ok_or(EngineError::UnknownHandle)?;
        if st.inflight != 0 {
            return Err(EngineError::HandleNotSettled {
                inflight: st.inflight,
            });
        }
        let raw = st.raw.clone();
        // Retire the incarnation before sending: nothing can reference it again.
        self.handles.remove(&h.0);
        let id = self
            .request(Op::Close, None, |id| {
                Req::new(wire::FXP_CLOSE).u32(id).string(&raw).finish()
            })
            .await?;
        let (_, frame) = self.reply(id, deadline).await?;
        self.status_of(&frame, Op::Close)
    }

    /// Settle after an abandoned operation: drain replies, then close every handle.
    pub async fn close_all_handles(&mut self, deadline: Instant) -> R<Vec<Status>> {
        self.drain_all(deadline).await?;
        let hs: Vec<u64> = self.handles.keys().copied().collect();
        let mut out = Vec::new();
        for h in hs {
            out.push(self.close(HandleRef(h), deadline).await?);
        }
        Ok(out)
    }

    /// `limits@openssh.com`: [max packet, max read, max write, max open handles].
    pub async fn openssh_limits(&mut self, deadline: Instant) -> R<Option<[u64; 4]>> {
        if !self
            .extensions
            .iter()
            .any(|(n, _)| n == b"limits@openssh.com")
        {
            return Ok(None);
        }
        let id = self
            .request(Op::Extended, None, |id| {
                Req::new(wire::FXP_EXTENDED)
                    .u32(id)
                    .string(b"limits@openssh.com")
                    .finish()
            })
            .await?;
        let (_, frame) = self.reply(id, deadline).await?;
        if frame.kind != wire::FXP_EXTENDED_REPLY {
            return Ok(None);
        }
        let mut r = wire::Rd::new(&frame.payload);
        let v = [
            r.u64("max packet")?,
            r.u64("max read")?,
            r.u64("max write")?,
            r.u64("max handles")?,
        ];
        Ok(Some(v))
    }

    /// One bounded directory pass with READDIR read-ahead.
    ///
    /// Batches are delivered strictly in request order even when replies
    /// arrive out of order; an EOF is only acted on after every earlier
    /// READDIR has been answered and delivered. After EOF or cancellation no
    /// new READDIR is issued, the remaining replies are collected, then CLOSE
    /// is sent and its STATUS awaited.
    pub async fn list_dir(
        &mut self,
        path: &[u8],
        opts: ListOptions,
        mut visit: impl FnMut(&[u8], &Attrs),
    ) -> R<ListReport> {
        if !self.outstanding.is_empty() || !self.parked.is_empty() {
            return Err(EngineError::Busy);
        }
        let t0 = Instant::now();
        let mut rep = ListReport::default();
        let h = match self.opendir(path, opts.deadline).await? {
            Ok(h) => h,
            Err(st) => {
                rep.opendir_status = Some(st);
                rep.total_ms = t0.elapsed().as_secs_f64() * 1000.0;
                return Ok(rep);
            }
        };
        let raw = self.raw_handle(h)?;
        let readahead = opts
            .readahead
            .clamp(1, self.limits.max_outstanding.saturating_sub(1).max(1));
        let mut next_seq: u64 = 0;
        let mut deliver_seq: u64 = 0;
        let mut seq_of: HashMap<u32, u64> = HashMap::new();
        let mut arrived: BTreeMap<u64, Frame> = BTreeMap::new();
        let mut eof_arrived = false;
        let mut stop_issuing: Option<&'static str> = None;
        loop {
            while stop_issuing.is_none() && !eof_arrived && (seq_of.len() as u32) < readahead {
                let r = raw.clone();
                let id = self
                    .request(Op::ReadDir, Some(h.0), |id| {
                        Req::new(wire::FXP_READDIR).u32(id).string(&r).finish()
                    })
                    .await?;
                seq_of.insert(id, next_seq);
                next_seq += 1;
                rep.readdir_requests += 1;
            }
            if seq_of.is_empty() {
                break;
            }
            let (id, _pending, frame) = self.read_reply(opts.deadline).await?;
            let Some(seq) = seq_of.remove(&id) else {
                return Err(EngineError::UnknownReplyId(id));
            };
            if frame.kind == wire::FXP_STATUS && seq > deliver_seq && !eof_arrived {
                // EOF (or error) overtook an earlier, still-unanswered READDIR.
                rep.eof_arrived_before_earlier_reply += 1;
            }
            if frame.kind == wire::FXP_STATUS {
                eof_arrived = true;
            }
            arrived.insert(seq, frame);
            rep.max_buffered_out_of_order = rep.max_buffered_out_of_order.max(arrived.len());
            while let Some(frame) = arrived.remove(&deliver_seq) {
                match frame.kind {
                    wire::FXP_NAME => {
                        rep.batches += 1;
                        if rep.first_batch_ms.is_none() {
                            rep.first_batch_ms = Some(t0.elapsed().as_secs_f64() * 1000.0);
                        }
                        if rep.eof_seq.is_some() {
                            rep.names_after_eof += 1;
                            wire::visit_names(&frame.payload, &self.limits, |_| {})?;
                        } else if stop_issuing.is_some() {
                            let n = wire::visit_names(&frame.payload, &self.limits, |_| {})?;
                            rep.drained_after_cancel += n as u64;
                        } else {
                            let limits = self.limits;
                            wire::visit_names(&frame.payload, &limits, |e| {
                                if is_dot(e.filename) {
                                    rep.dot_entries += 1;
                                } else {
                                    rep.entries += 1;
                                    visit(e.filename, &e.attrs);
                                }
                            })?;
                            if opts
                                .stop_after_entries
                                .is_some_and(|stop| rep.entries >= stop)
                            {
                                stop_issuing = Some("stopAfterEntries");
                            }
                        }
                    }
                    wire::FXP_STATUS => {
                        let st = wire::read_status(&frame.payload, &self.limits)?;
                        if st.code == wire::FX_EOF {
                            if rep.eof_seq.is_none() {
                                rep.eof_seq = Some(deliver_seq);
                            }
                        } else if rep.error_status.is_none() {
                            rep.error_status = Some(st);
                            stop_issuing.get_or_insert("errorStatus");
                        }
                    }
                    other => {
                        return Err(EngineError::UnexpectedReply {
                            op: Op::ReadDir,
                            kind: other,
                        });
                    }
                }
                deliver_seq += 1;
            }
        }
        rep.cancelled = stop_issuing.filter(|s| *s != "errorStatus");
        rep.close_status = Some(self.close(h, opts.deadline).await?);
        rep.total_ms = t0.elapsed().as_secs_f64() * 1000.0;
        Ok(rep)
    }
}

#[derive(Debug)]
pub struct RetireReport {
    pub abandoned_requests: usize,
    pub abandoned_handles: usize,
    pub eof_sent: bool,
    pub server_close_confirmed: bool,
    pub forced_close_sent: bool,
    pub discarded_messages: u64,
    pub waited_ms: f64,
}

impl RetireReport {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "abandonedRequests": self.abandoned_requests,
            "abandonedHandles": self.abandoned_handles,
            "eofSent": self.eof_sent,
            "serverCloseConfirmed": self.server_close_confirmed,
            "forcedCloseSent": self.forced_close_sent,
            "discardedMessages": self.discarded_messages,
            "waitedMs": self.waited_ms,
        })
    }
}

impl Engine<RusshPipe> {
    /// Retire this channel without touching sibling channels.
    ///
    /// Graceful path: send EOF only. OpenSSH's sftp-server exits on stdin EOF
    /// (closing every handle it holds) and sshd then sends exit-status, EOF and
    /// CLOSE; russh forwards that server-initiated CLOSE and frees its channel
    /// entry. Forced path (no server CLOSE within `wait`, e.g. a stopped
    /// server): send CLOSE ourselves. russh 0.65 removes its protocol entry on
    /// a client-initiated CLOSE and then ignores the server's CLOSE as "not
    /// established", so that confirmation is never observable and the
    /// session-level sender entry stays until the connection ends.
    pub async fn retire(self, wait: Duration) -> RetireReport {
        let t0 = Instant::now();
        let abandoned_requests = self.outstanding.len() + self.parked.len();
        let abandoned_handles = self.handles.len();
        let mut pipe = self.pipe;
        let eof_sent = pipe.ch.eof().await.is_ok();
        let deadline = t0 + wait;
        let mut confirmed = false;
        let mut discarded = 0;
        loop {
            match tokio::time::timeout_at(deadline, pipe.ch.wait()).await {
                Ok(Some(ChannelMsg::Close)) | Ok(None) => {
                    confirmed = true;
                    break;
                }
                Ok(Some(_)) => discarded += 1,
                Err(_) => break,
            }
        }
        let forced_close_sent = !confirmed && pipe.ch.close().await.is_ok();
        RetireReport {
            abandoned_requests,
            abandoned_handles,
            eof_sent,
            server_close_confirmed: confirmed,
            forced_close_sent,
            discarded_messages: discarded,
            waited_ms: t0.elapsed().as_secs_f64() * 1000.0,
        }
    }

    /// The pre-change retirement order (EOF and CLOSE together), kept to
    /// measure russh's handling of a client-initiated CLOSE.
    pub async fn retire_close_first(self, wait: Duration) -> RetireReport {
        let t0 = Instant::now();
        let abandoned_requests = self.outstanding.len() + self.parked.len();
        let abandoned_handles = self.handles.len();
        let mut pipe = self.pipe;
        let eof_sent = pipe.ch.eof().await.is_ok();
        let forced_close_sent = pipe.ch.close().await.is_ok();
        let deadline = t0 + wait;
        let mut confirmed = false;
        let mut discarded = 0;
        loop {
            match tokio::time::timeout_at(deadline, pipe.ch.wait()).await {
                Ok(Some(ChannelMsg::Close)) | Ok(None) => {
                    confirmed = true;
                    break;
                }
                Ok(Some(_)) => discarded += 1,
                Err(_) => break,
            }
        }
        RetireReport {
            abandoned_requests,
            abandoned_handles,
            eof_sent,
            server_close_confirmed: confirmed,
            forced_close_sent,
            discarded_messages: discarded,
            waited_ms: t0.elapsed().as_secs_f64() * 1000.0,
        }
    }
}

#[cfg(test)]
mod tests;
