//! Design-correctness tests of the SFTP captured-copy transport (WP12b,
//! ADR-0242) against a scripted in-memory SFTP file server, through the
//! kernel's `capture`: B-R3, B-R4, B-R5, B-R6, B-R7, B-R9, B-R12 (logic),
//! B-R15 and B-R17 (acquisition and trust), B-R18 (SFTP side), B-R22, and
//! the R2/R3 in-flight bound. These are not protocol-library evidence: the
//! container harness (`harness.rs`, `capture-*`) runs the real OpenSSH.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::time::Instant;
use zeroize::Zeroizing;

use crate::captured_copy::tests_support::{CountedAttempts, Harness, test_request};
use crate::captured_copy::{
    CaptureChecks, CaptureDetail, CaptureFailure, CaptureFailureCode, CaptureLimits,
    CaptureOutcome, CaptureProtocol, CaptureResources, CaptureTransport, LengthBasis,
    ObservedField, RequestRefusal,
};
use crate::connection_registry::ConnectionAvailability;
use crate::connection_registry::sftp_access::SftpAcquisitionError;
use crate::workspace_browser::contract::{
    BindingRevision, CleanupAction, CleanupLimits, LiveResources, OperationId, StopHandle,
    StopReason,
};

use super::account::ExitGuard;
use super::capture::{
    CaptureStats, SftpCaptureConfig, SftpCaptureSource, SftpCaptureTransport, write_or_stop,
};
use super::credential::{SftpEndpoint, SftpMaterial, SftpSecret};
use super::tests::{
    ChannelEvent, IDLE_REQUEST, MemTransport, MemWire, Request, Script, SendGate, ServeOptions,
    SharedMem, frame, handle, status,
};
use super::transport::{REKEY_SAFE_BYTES, REKEY_SAFE_WALL};
use super::trust::{HostKeyDecision, HostKeyPin, ObservedHostKey};
use super::wire::{self, ServerLimits};
use super::{SftpStop, TransportLimits};

const PATH: &[u8] = b"/data/a.parquet";
const MTIME: u32 = 1_793_000_000;

/// The WP12b file protocol script shared by the application Open Copy test.
pub(crate) fn host_file_script(content: &[u8]) -> Script {
    FileServer::new(content)
        .with(|state| state.inodes[0].mtime = 1_700_000_001)
        .script()
}
/// The capture id `test_request` uses.
const CAPTURE: OperationId = OperationId(7);

fn pattern(length: usize) -> Vec<u8> {
    (0..length)
        .map(|index| (index.wrapping_mul(31) ^ (index / 251)) as u8)
        .collect()
}

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// Small coherent limits that cross several revalidation boundaries with a
/// few hundred KiB: 8 KiB writes, a 64 KiB reorder budget, an `FSTAT` every
/// 96 KiB, a 2 s cleanup grace.
fn capture_limits() -> CaptureLimits {
    CaptureLimits {
        max_bytes: 4 * 1024 * 1024,
        wall: Duration::from_secs(30),
        connect: Duration::from_secs(5),
        handshake_input_bytes: 64 * 1024,
        max_write_bytes: 8 * 1024,
        reorder_bytes: 64 * 1024,
        memory_bytes: 256 * 1024,
        revalidation_bytes: 96 * 1024,
        cleanup: CleanupLimits {
            calls: 8,
            bytes: 64 * 1024,
            tasks: 4,
            grace: Duration::from_secs(2),
        },
    }
}

/// 4 KiB READs, eight in flight; short cleanup waits.
fn config() -> SftpCaptureConfig {
    let mut config = SftpCaptureConfig::prototype();
    config.read.chunk = 4 * 1024;
    config.read.inflight = 8;
    config.transport.settle_wait = Duration::from_secs(2);
    config.transport.retire_wait = Duration::from_millis(200);
    config
}

// ---- scripted file server ------------------------------------------------------

/// One server-side file object.
#[derive(Clone, Debug)]
struct Inode {
    content: Vec<u8>,
    mode: u32,
    mtime: u32,
    /// A size attribute other than the content's length (attributes and
    /// data disagree).
    reported_size: Option<u64>,
    report_size: bool,
    report_mtime: bool,
}

impl Inode {
    fn file(content: &[u8]) -> Self {
        Self {
            content: content.to_vec(),
            mode: wire::S_IFREG | 0o644,
            mtime: MTIME,
            reported_size: None,
            report_size: true,
            report_mtime: true,
        }
    }

    fn attrs(&self, id: u32, mode: u32) -> Vec<u8> {
        let mut flags = wire::ATTR_PERMISSIONS;
        if self.report_size {
            flags |= wire::ATTR_SIZE;
        }
        if self.report_mtime {
            flags |= wire::ATTR_ACMODTIME;
        }
        let mut body = flags.to_be_bytes().to_vec();
        if self.report_size {
            let size = self.reported_size.unwrap_or(self.content.len() as u64);
            body.extend_from_slice(&size.to_be_bytes());
        }
        body.extend_from_slice(&mode.to_be_bytes());
        if self.report_mtime {
            body.extend_from_slice(&(self.mtime - 10).to_be_bytes());
            body.extend_from_slice(&self.mtime.to_be_bytes());
        }
        frame(wire::FXP_ATTRS, Some(id), &body)
    }
}

/// A change of the server's file during a capture.
#[derive(Clone, Debug)]
enum Change {
    /// The named file grows; its mtime moves.
    Append(Vec<u8>),
    /// The named file shrinks; its mtime moves.
    Truncate(u64),
    /// Only the mtime moves.
    Touch,
    /// Same size, in place, the mtime restored (`touch -r`): no observation
    /// can see it (B-R4).
    RewriteRestore { at: u64, bytes: Vec<u8> },
    /// Another file is renamed over the name; open handles keep theirs.
    RenameOver(Inode),
    /// The name now reports another type (a symlink, a directory).
    Rekind(u32),
}

#[derive(Clone, Copy, Debug)]
enum When {
    /// Once this many data bytes were served.
    Served(u64),
    /// When the first request of this kind arrives, before it is answered.
    Request(u8),
}

#[derive(Clone, Copy, Debug)]
enum Order {
    Sequential,
    /// READ replies are held and delivered newest first, `batch` at a time
    /// (or when the server goes idle).
    Reverse(usize),
    /// READ replies are held and delivered in a seeded permutation.
    Shuffle {
        batch: usize,
        seed: u64,
    },
}

type Hook = Box<dyn FnOnce() + Send>;

/// A change to the scripted server's setup.
type Tune = fn(&mut FileState);

struct FileState {
    path: Vec<u8>,
    inodes: Vec<Inode>,
    /// The inode the path names; none: NO_SUCH_FILE.
    name: Option<usize>,
    /// The type LSTAT reports for the name, when it differs from the inode.
    name_mode: Option<u32>,
    handles: HashMap<Vec<u8>, usize>,
    next_handle: u32,
    limits: Option<ServerLimits>,
    /// `(request offset, bytes returned)`: one short reply each.
    short: Vec<(u64, u64)>,
    /// Every READ starting at a multiple of `.0` returns at most `.1` bytes.
    short_aligned: Option<(u64, u64)>,
    /// Every READ returns at most this many bytes.
    short_every: Option<u64>,
    order: Order,
    held: Vec<Vec<u8>>,
    /// Stop answering anything once this many data bytes were served.
    stall_after: Option<u64>,
    stalled: bool,
    changes: Vec<(When, Change)>,
    /// `(kind, ordinal among that kind, STATUS code)`.
    fail: Vec<(u8, usize, u32)>,
    oversize_data: bool,
    empty_data: bool,
    /// Hold every FSTAT reply after the first (the revalidations and the
    /// final one) until the server is idle.
    delay_revalidations: bool,
    /// Hold every READ reply from this ordinal on until the server is idle.
    delay_reads_from: Option<usize>,
    delayed: Vec<Vec<u8>>,
    /// Bytes of each HANDLE the server returns (at least 4).
    handle_length: usize,
    hooks: Vec<(u8, Hook)>,
    served: u64,
    counts: HashMap<u8, usize>,
    log: Vec<Request>,
}

#[derive(Clone)]
struct FileServer(Arc<Mutex<FileState>>);

impl FileServer {
    fn new(content: &[u8]) -> Self {
        Self(Arc::new(Mutex::new(FileState {
            path: PATH.to_vec(),
            inodes: vec![Inode::file(content)],
            name: Some(0),
            name_mode: None,
            handles: HashMap::new(),
            next_handle: 0,
            limits: None,
            short: Vec::new(),
            short_aligned: None,
            short_every: None,
            order: Order::Sequential,
            held: Vec::new(),
            stall_after: None,
            stalled: false,
            changes: Vec::new(),
            fail: Vec::new(),
            oversize_data: false,
            empty_data: false,
            delay_revalidations: false,
            delay_reads_from: None,
            delayed: Vec::new(),
            handle_length: 4,
            hooks: Vec::new(),
            served: 0,
            counts: HashMap::new(),
            log: Vec::new(),
        })))
    }

    fn state(&self) -> MutexGuard<'_, FileState> {
        self.0.lock().unwrap()
    }

    fn with(self, tune: impl FnOnce(&mut FileState)) -> Self {
        tune(&mut self.state());
        self
    }

    /// Calls `hook` when the first request of `kind` arrives.
    fn on_request(&self, kind: u8, hook: impl FnOnce() + Send + 'static) {
        self.state().hooks.push((kind, Box::new(hook)));
    }

    fn requests(&self) -> Vec<Request> {
        self.state().log.clone()
    }

    fn kinds(&self) -> Vec<u8> {
        self.requests().iter().map(|request| request.kind).collect()
    }

    /// `(offset, length)` of every READ received.
    fn reads(&self) -> Vec<(u64, u32)> {
        self.requests()
            .iter()
            .filter(|request| request.kind == wire::FXP_READ)
            .map(|request| {
                let offset = u64::from_be_bytes(request.rest[0..8].try_into().unwrap());
                let length = u32::from_be_bytes(request.rest[8..12].try_into().unwrap());
                (offset, length)
            })
            .collect()
    }

    fn script(&self) -> Script {
        let state = Arc::clone(&self.0);
        Box::new(move |request, _| state.lock().unwrap().answer(request))
    }
}

/// A deterministic permutation (xorshift) for shuffled delivery.
fn permute(frames: &mut [Vec<u8>], seed: &mut u64) {
    for index in (1..frames.len()).rev() {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        let other = (*seed % (index as u64 + 1)) as usize;
        frames.swap(index, other);
    }
}

fn data_frame(id: u32, data: &[u8]) -> Vec<u8> {
    let mut body = (data.len() as u32).to_be_bytes().to_vec();
    body.extend_from_slice(data);
    frame(wire::FXP_DATA, Some(id), &body)
}

impl FileState {
    fn flush(&mut self) -> Vec<Vec<u8>> {
        let mut held = std::mem::take(&mut self.held);
        match &mut self.order {
            Order::Sequential => {}
            Order::Reverse(_) => held.reverse(),
            Order::Shuffle { seed, .. } => permute(&mut held, seed),
        }
        held
    }

    fn apply(&mut self, change: Change) {
        let named = self.name.unwrap_or(0);
        match change {
            Change::Append(bytes) => {
                let inode = &mut self.inodes[named];
                inode.content.extend_from_slice(&bytes);
                inode.mtime += 1;
            }
            Change::Truncate(length) => {
                let inode = &mut self.inodes[named];
                inode.content.truncate(length as usize);
                inode.mtime += 1;
            }
            Change::Touch => self.inodes[named].mtime += 1,
            Change::RewriteRestore { at, bytes } => {
                let inode = &mut self.inodes[named];
                for (index, byte) in bytes.into_iter().enumerate() {
                    if let Some(slot) = inode.content.get_mut(at as usize + index) {
                        *slot = byte;
                    }
                }
            }
            Change::RenameOver(inode) => {
                self.inodes.push(inode);
                self.name = Some(self.inodes.len() - 1);
            }
            Change::Rekind(mode) => self.name_mode = Some(mode),
        }
    }

    fn apply_due(&mut self, due: impl Fn(&When) -> bool) {
        let mut index = 0;
        while index < self.changes.len() {
            if due(&self.changes[index].0) {
                let (_, change) = self.changes.remove(index);
                self.apply(change);
            } else {
                index += 1;
            }
        }
    }

    fn answer(&mut self, request: &Request) -> Vec<Vec<u8>> {
        if request.kind == IDLE_REQUEST {
            let mut replies = self.flush();
            replies.append(&mut self.delayed);
            return replies;
        }
        self.log.push(request.clone());
        let ordinal = {
            let count = self.counts.entry(request.kind).or_insert(0);
            *count += 1;
            *count - 1
        };
        while let Some(index) = self
            .hooks
            .iter()
            .position(|(kind, _)| *kind == request.kind)
        {
            let (_, hook) = self.hooks.remove(index);
            hook();
        }
        self.apply_due(|when| matches!(when, When::Request(kind) if *kind == request.kind));
        if self.stalled {
            return Vec::new();
        }
        let injected = self
            .fail
            .iter()
            .find(|(kind, nth, _)| *kind == request.kind && *nth == ordinal)
            .map(|(_, _, code)| *code);
        let reply = match injected {
            Some(code) => status(request.id, code),
            None => self.reply(request),
        };
        if request.kind == wire::FXP_FSTAT && ordinal >= 1 && self.delay_revalidations {
            self.delayed.push(reply);
            return self.flush();
        }
        if request.kind == wire::FXP_READ
            && self.delay_reads_from.is_some_and(|from| ordinal >= from)
        {
            self.delayed.push(reply);
            return self.flush();
        }
        if request.kind == wire::FXP_READ {
            let served = self.served;
            self.apply_due(|when| matches!(when, When::Served(at) if *at <= served));
            if self.stall_after.is_some_and(|at| self.served >= at) {
                self.stalled = true;
            }
            match self.order {
                Order::Sequential => {}
                Order::Reverse(batch) | Order::Shuffle { batch, .. } => {
                    self.held.push(reply);
                    return if self.held.len() >= batch {
                        self.flush()
                    } else {
                        Vec::new()
                    };
                }
            }
        }
        let mut replies = self.flush();
        replies.push(reply);
        replies
    }

    fn reply(&mut self, request: &Request) -> Vec<u8> {
        let id = request.id;
        match request.kind {
            wire::FXP_EXTENDED => match self.limits {
                Some(limits) if request.argument == wire::LIMITS_EXTENSION => {
                    let mut body = Vec::new();
                    for value in [
                        limits.max_packet_length,
                        limits.max_read_length,
                        limits.max_write_length,
                        limits.max_open_handles,
                    ] {
                        body.extend_from_slice(&value.to_be_bytes());
                    }
                    frame(wire::FXP_EXTENDED_REPLY, Some(id), &body)
                }
                _ => status(id, wire::FX_OP_UNSUPPORTED),
            },
            wire::FXP_LSTAT => match self.name {
                Some(inode) if request.argument == self.path => {
                    let inode = &self.inodes[inode];
                    inode.attrs(id, self.name_mode.unwrap_or(inode.mode))
                }
                _ => status(id, wire::FX_NO_SUCH_FILE),
            },
            wire::FXP_OPEN => match self.name {
                Some(inode) if request.argument == self.path => {
                    self.next_handle += 1;
                    let mut raw = self.next_handle.to_be_bytes().to_vec();
                    raw.resize(self.handle_length.max(4), b'h');
                    self.handles.insert(raw.clone(), inode);
                    handle(id, &raw)
                }
                _ => status(id, wire::FX_NO_SUCH_FILE),
            },
            wire::FXP_FSTAT => match self.handles.get(&request.argument) {
                Some(inode) => {
                    let inode = &self.inodes[*inode];
                    inode.attrs(id, inode.mode)
                }
                None => status(id, wire::FX_FAILURE),
            },
            wire::FXP_READ => {
                let Some(inode) = self.handles.get(&request.argument).copied() else {
                    return status(id, wire::FX_FAILURE);
                };
                let offset = u64::from_be_bytes(request.rest[0..8].try_into().unwrap());
                let length = u64::from(u32::from_be_bytes(request.rest[8..12].try_into().unwrap()));
                let content_length = self.inodes[inode].content.len() as u64;
                if offset >= content_length {
                    return status(id, wire::FX_EOF);
                }
                let mut end = (offset + length).min(content_length);
                if let Some(index) = self.short.iter().position(|(at, _)| *at == offset) {
                    let (_, returned) = self.short.remove(index);
                    end = end.min(offset + returned);
                }
                if let Some((aligned, returned)) = self.short_aligned
                    && offset % aligned == 0
                {
                    end = end.min(offset + returned);
                }
                if let Some(returned) = self.short_every {
                    end = end.min(offset + returned);
                }
                let mut data = self.inodes[inode].content[offset as usize..end as usize].to_vec();
                if self.oversize_data {
                    data.extend_from_slice(&[0; 16]);
                }
                if self.empty_data {
                    data.clear();
                }
                self.served += data.len() as u64;
                data_frame(id, &data)
            }
            wire::FXP_CLOSE => match self.handles.remove(&request.argument) {
                Some(_) => status(id, wire::FX_OK),
                None => status(id, wire::FX_FAILURE),
            },
            _ => status(id, wire::FX_OP_UNSUPPORTED),
        }
    }
}

// ---- fixture ---------------------------------------------------------------------

/// Vault and observation-store stand-in.
struct Source {
    pin: Option<HostKeyPin>,
    refusal: Mutex<Option<SftpAcquisitionError>>,
    acquisitions: AtomicUsize,
    reports: Mutex<Vec<(ObservedHostKey, HostKeyDecision)>>,
}

impl SftpCaptureSource for Arc<Source> {
    async fn acquire(
        &self,
        _binding: &BindingRevision,
    ) -> Result<SftpMaterial, SftpAcquisitionError> {
        self.acquisitions.fetch_add(1, Ordering::SeqCst);
        if let Some(refusal) = *self.refusal.lock().unwrap() {
            return Err(refusal);
        }
        Ok(SftpMaterial {
            endpoint: SftpEndpoint {
                host: "127.0.0.1".into(),
                port: 22,
            },
            username: "browse".into(),
            secret: SftpSecret::Password(Zeroizing::new("fixture-password".into())),
            host_key: self.pin.clone(),
        })
    }

    fn report_host_key(
        &self,
        _binding: &BindingRevision,
        observed: &ObservedHostKey,
        decision: HostKeyDecision,
    ) {
        self.reports
            .lock()
            .unwrap()
            .push((observed.clone(), decision));
    }
}

struct Fixture {
    server: FileServer,
    source: Arc<Source>,
    mem: Arc<MemTransport>,
    wires: Arc<Mutex<Vec<Arc<MemWire>>>>,
    held: Arc<Mutex<Vec<ExitGuard>>>,
    transport: SftpCaptureTransport<Arc<Source>, SharedMem>,
}

impl Fixture {
    fn new(server: FileServer) -> Self {
        Self::with(server, config(), |_| {})
    }

    /// `tune` runs after the source's pin was taken from the server's key,
    /// so changing `host_key` there presents a changed key.
    fn with(
        server: FileServer,
        config: SftpCaptureConfig,
        tune: impl FnOnce(&mut MemTransport),
    ) -> Self {
        let mut mem = MemTransport::new(server.script());
        let pin = Some(mem.pin());
        tune(&mut mem);
        let shared = SharedMem::new(mem);
        let source = Arc::new(Source {
            pin,
            refusal: Mutex::new(None),
            acquisitions: AtomicUsize::new(0),
            reports: Mutex::default(),
        });
        Self {
            mem: Arc::clone(&shared.transport),
            wires: Arc::clone(&shared.wires),
            held: Arc::clone(&shared.held),
            transport: SftpCaptureTransport::new(config, Arc::clone(&source), shared).unwrap(),
            server,
            source,
        }
    }

    fn harness(&self, limits: CaptureLimits) -> Harness<SftpStop> {
        Harness::new(
            &self.transport,
            test_request(CaptureProtocol::Sftp, b"a.parquet", limits, None),
        )
    }

    async fn run(&self, limits: CaptureLimits) -> (CaptureOutcome, Harness<SftpStop>) {
        let harness = self.harness(limits);
        let outcome = harness.run(&self.transport).await;
        (outcome, harness)
    }

    fn stats(&self) -> CaptureStats {
        self.transport
            .stats(CAPTURE)
            .expect("the capture's counters")
    }

    fn channel(&self) -> Vec<ChannelEvent> {
        self.mem.channel_log()
    }

    fn connects(&self) -> usize {
        self.mem.connects.load(Ordering::SeqCst)
    }

    fn wire(&self) -> Arc<MemWire> {
        Arc::clone(self.wires.lock().unwrap().last().expect("a connection"))
    }
}

fn failure_of(outcome: &CaptureOutcome) -> CaptureFailure {
    *outcome.result.as_ref().expect_err("the capture fails")
}

fn released(outcome: &CaptureOutcome) -> bool {
    matches!(outcome.settlement.resources, CaptureResources::Released)
        && !outcome.settlement.faults.any()
        && outcome.settlement.live() == LiveResources::default()
}

fn transport_step(failure: CaptureFailure) -> Option<(&'static str, Option<u32>)> {
    match failure.detail() {
        CaptureDetail::Transport { step, code } => Some((step, code)),
        _ => None,
    }
}

// ---- a successful capture ----------------------------------------------------------

#[tokio::test]
async fn a_capture_seals_the_exact_bytes_over_one_dedicated_connection() {
    // B-R1 (design side): every byte, hashed in offset order, through one
    // connection attempt, with the LSTAT → OPEN → FSTAT → READ … → READ at
    // size → FSTAT → CLOSE → LSTAT sequence and one FSTAT per boundary.
    let content = pattern(400 * 1024 + 123);
    let fixture = Fixture::new(FileServer::new(&content));
    let (outcome, harness) = fixture.run(capture_limits()).await;
    let copy = outcome.result.as_ref().expect("the capture succeeds");
    assert_eq!(copy.content.bytes(), content.as_slice());
    assert_eq!(copy.witness.sha256(), &sha(&content));
    assert_eq!(copy.witness.length(), content.len() as u64);
    assert_eq!(copy.witness.basis(), LengthBasis::Exact);
    assert_eq!(
        copy.witness.revision(),
        format!("sha256:{}", hex::encode(sha(&content)))
    );
    // Interior boundaries at 96, 192, 288 and 384 KiB.
    assert_eq!(copy.witness.revalidations(), 4);
    assert_eq!(copy.witness.data_connections(), 0);
    let required = CaptureChecks::required(CaptureProtocol::Sftp);
    assert_eq!(copy.witness.checks().first_missing(required), None);
    assert_eq!(copy.witness.counters().short_reads, 0);
    assert_eq!(harness.attempts.used(), 1);
    assert_eq!(fixture.connects(), 1);
    assert_eq!(fixture.source.acquisitions.load(Ordering::SeqCst), 1);
    assert_eq!(
        fixture
            .source
            .reports
            .lock()
            .unwrap()
            .iter()
            .map(|(_, decision)| *decision)
            .collect::<Vec<_>>(),
        vec![HostKeyDecision::Matched]
    );
    assert!(released(&outcome));
    assert_eq!(outcome.settlement.cost.authentications, 1);
    assert!(outcome.settlement.cost.source_bytes > content.len() as u64);

    // The protocol sequence, and nothing that could write.
    let kinds = fixture.server.kinds();
    let first = |kind: u8| kinds.iter().position(|seen| *seen == kind).unwrap();
    let last = |kind: u8| kinds.iter().rposition(|seen| *seen == kind).unwrap();
    assert!(first(wire::FXP_LSTAT) < first(wire::FXP_OPEN));
    assert!(first(wire::FXP_OPEN) < first(wire::FXP_FSTAT));
    assert!(first(wire::FXP_FSTAT) < first(wire::FXP_READ));
    assert!(last(wire::FXP_READ) < last(wire::FXP_FSTAT));
    assert!(last(wire::FXP_FSTAT) < first(wire::FXP_CLOSE));
    assert!(first(wire::FXP_CLOSE) < last(wire::FXP_LSTAT));
    assert!(kinds.iter().all(|kind| matches!(
        *kind,
        wire::FXP_LSTAT | wire::FXP_OPEN | wire::FXP_FSTAT | wire::FXP_READ | wire::FXP_CLOSE
    )));
    let open = fixture
        .server
        .requests()
        .into_iter()
        .find(|request| request.kind == wire::FXP_OPEN)
        .unwrap();
    assert_eq!(open.argument, PATH);
    assert_eq!(open.rest, [wire::FXF_READ.to_be_bytes(), [0; 4]].concat());
    // Data READs tile [0, size) exactly; the last READ is the one at size.
    let reads = fixture.server.reads();
    let (at_size, data) = reads.split_last().unwrap();
    assert_eq!(at_size.0, content.len() as u64);
    let mut next = 0;
    for (offset, length) in data {
        assert_eq!(*offset, next);
        assert!(*length as u64 <= 4 * 1024);
        next += u64::from(*length);
    }
    assert_eq!(next, content.len() as u64);
    // FSTATs: admission, four boundaries, final.
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == wire::FXP_FSTAT)
            .count(),
        6
    );
    assert_eq!(copy.witness.counters().requests, kinds.len() as u64);

    let stats = fixture.stats();
    assert_eq!(stats.chunk, 4 * 1024);
    assert_eq!(stats.max_inflight_reads, 8);
    assert_eq!(stats.revalidations, 4);
    assert_eq!(stats.close_status, Some(wire::FX_OK));
    assert!(stats.retired.is_some_and(|retired| retired.eof_sent));
    assert_eq!(stats.transport_exited, Some(true));
    // The channel ends EOF-first after the last request.
    let channel = fixture.channel();
    assert_eq!(channel.last(), Some(&ChannelEvent::Eof));

    let reports = harness.progress.reports();
    assert_eq!(reports.first().map(|report| report.copied), Some(0));
    assert_eq!(
        reports.last().map(|report| report.copied),
        Some(content.len() as u64)
    );
    assert!(
        reports
            .windows(2)
            .all(|pair| pair[0].copied < pair[1].copied)
    );
}

#[tokio::test]
async fn in_flight_replies_fit_the_receive_window_and_the_channel_queue() {
    // R2/R3: the DATA reply bytes in flight, with a control reply, never
    // exceed the 2 MiB window or the russh queue, at the D8 32 × 32 KiB.
    let content = pattern(3 * 1024 * 1024 + 7);
    let mut limits = capture_limits();
    limits.max_write_bytes = 256 * 1024;
    limits.reorder_bytes = 2 * 1024 * 1024;
    limits.memory_bytes = 8 * 1024 * 1024;
    limits.revalidation_bytes = 2 * 1024 * 1024 + 256 * 1024 + 1;
    let fixture = Fixture::with(
        FileServer::new(&content),
        SftpCaptureConfig::prototype(),
        |_| {},
    );
    let (outcome, _) = fixture.run(limits).await;
    assert_eq!(
        outcome.result.as_ref().unwrap().witness.sha256(),
        &sha(&content)
    );
    let stats = fixture.stats();
    let config = SftpCaptureConfig::prototype();
    assert_eq!(stats.chunk, 32 * 1024);
    assert_eq!(stats.max_inflight_reads, 32);
    assert!(stats.max_inflight_reply_bytes <= config.reply_window());
    assert!(stats.max_inflight_reply_bytes <= u64::from(config.transport.window_size));
    assert!(stats.max_inflight_reply_bytes <= config.transport.channel_queue_bytes());
    assert!(stats.max_inflight_bytes <= limits.transport_memory_bytes());
    assert!(stats.max_reorder_charge <= limits.reorder_bytes);
    assert!(stats.max_window_lead <= limits.reorder_bytes);
    // The connection was never granted more than its replies' credit plus
    // the control allowance above what it had read.
    let wire = fixture.wire();
    assert!(!wire.exhausted.load(Ordering::SeqCst));
}

#[tokio::test]
async fn an_empty_file_and_a_size_on_a_boundary_need_no_extra_revalidation() {
    // An empty file: no data READ, READ at 0 is EOF, both FSTATs match.
    let fixture = Fixture::new(FileServer::new(&[]));
    let (outcome, _) = fixture.run(capture_limits()).await;
    let copy = outcome.result.as_ref().expect("an empty copy");
    assert_eq!(copy.witness.length(), 0);
    assert_eq!(copy.witness.sha256(), &sha(&[]));
    assert_eq!(fixture.server.reads(), vec![(0, 4 * 1024)]);
    assert_eq!(copy.witness.revalidations(), 0);

    // A size that is a multiple of the interval: only interior boundaries.
    let content = pattern(192 * 1024);
    let fixture = Fixture::new(FileServer::new(&content));
    let (outcome, _) = fixture.run(capture_limits()).await;
    let copy = outcome.result.as_ref().unwrap();
    assert_eq!(copy.witness.sha256(), &sha(&content));
    assert_eq!(copy.witness.revalidations(), 1);
}

#[tokio::test]
async fn a_late_revalidation_holds_the_reads_below_the_next_boundary() {
    // Every boundary's FSTAT reply waits until the server is idle: the
    // copy must not read up to the next boundary meanwhile (the sink would
    // refuse a missed revalidation), and each reply is matched to its own
    // boundary.
    let content = pattern(400 * 1024 + 9);
    let server = FileServer::new(&content).with(|state| state.delay_revalidations = true);
    let fixture = Fixture::with(server, config(), idle_flush);
    let (outcome, _) = fixture.run(capture_limits()).await;
    let copy = outcome.result.as_ref().expect("the capture succeeds");
    assert_eq!(copy.witness.sha256(), &sha(&content));
    assert_eq!(copy.witness.revalidations(), 4);
    let stats = fixture.stats();
    assert!(stats.max_window_lead <= capture_limits().reorder_bytes);
}

#[tokio::test]
async fn the_server_limit_narrows_the_read_length() {
    let content = pattern(50 * 1000 + 3);
    let server = FileServer::new(&content).with(|state| {
        state.limits = Some(ServerLimits {
            max_packet_length: 34_000,
            max_read_length: 1_000,
            max_write_length: 32_768,
            max_open_handles: 0,
        });
    });
    let limits_offered = |mem: &mut MemTransport| {
        mem.serve = ServeOptions {
            version_extensions: vec![(wire::LIMITS_EXTENSION.to_vec(), b"1".to_vec())],
            ..ServeOptions::default()
        };
    };
    let fixture = Fixture::with(server, config(), limits_offered);
    let (outcome, _) = fixture.run(capture_limits()).await;
    assert_eq!(
        outcome.result.as_ref().unwrap().witness.sha256(),
        &sha(&content)
    );
    assert!(
        fixture
            .server
            .reads()
            .iter()
            .all(|(_, length)| *length <= 1_000)
    );
    let stats = fixture.stats();
    assert_eq!(stats.chunk, 1_000);
    assert_eq!(stats.requests.limits, 1);
    assert_eq!(
        stats.server_limits.map(|limits| limits.max_read_length),
        Some(1_000)
    );
    // The extension is asked for with the first LSTAT, before OPEN.
    let kinds = fixture.server.kinds();
    assert_eq!(&kinds[..2], &[wire::FXP_EXTENDED, wire::FXP_LSTAT]);

    // A server that refuses the extension keeps the configured length.
    let fixture = Fixture::with(FileServer::new(&content), config(), limits_offered);
    let (outcome, _) = fixture.run(capture_limits()).await;
    assert!(outcome.result.is_ok());
    assert_eq!(fixture.stats().chunk, 4 * 1024);
    assert_eq!(fixture.stats().server_limits, None);

    // Without the extension in VERSION it is never asked for.
    let fixture = Fixture::new(FileServer::new(&content));
    let (outcome, _) = fixture.run(capture_limits()).await;
    assert!(outcome.result.is_ok());
    assert!(!fixture.server.kinds().contains(&wire::FXP_EXTENDED));
}

// ---- B-R9: order, short replies, early EOF, data at size ---------------------------

fn idle_flush(mem: &mut MemTransport) {
    mem.serve.idle_flush = Some(Duration::from_millis(2));
}

#[tokio::test]
async fn out_of_order_replies_are_placed_by_offset_and_hashed_in_order() {
    let content = pattern(300 * 1024 + 11);
    for order in [
        Order::Reverse(8),
        Order::Shuffle {
            batch: 6,
            seed: 0x5eed,
        },
    ] {
        let server = FileServer::new(&content).with(|state| state.order = order);
        let fixture = Fixture::with(server, config(), idle_flush);
        let (outcome, harness) = fixture.run(capture_limits()).await;
        let copy = outcome.result.as_ref().expect("the capture succeeds");
        assert_eq!(copy.content.bytes(), content.as_slice(), "{order:?}");
        assert_eq!(copy.witness.sha256(), &sha(&content));
        assert_eq!(copy.witness.revalidations(), 3);
        let reports = harness.progress.reports();
        assert!(
            reports
                .windows(2)
                .all(|pair| pair[0].copied < pair[1].copied)
        );
        let stats = fixture.stats();
        assert!(stats.max_reorder_charge > 0, "{order:?}");
        assert!(stats.max_reorder_charge <= capture_limits().reorder_bytes);
        assert!(released(&outcome));
    }
}

#[tokio::test]
async fn reordered_and_short_replies_never_deadlock_or_overflow_the_reorder_budget() {
    // Many seeded runs: shuffled batches with a short first reply to every
    // original READ. Each succeeds with the exact bytes; the sink's reorder
    // budget is never exceeded (it would refuse), and the contiguous end is
    // always re-requestable.
    let content = pattern(200 * 1024 + 1);
    for seed in 1..=12u64 {
        let server = FileServer::new(&content).with(|state| {
            state.order = Order::Shuffle {
                batch: 1 + (seed as usize % 8),
                seed: seed * 7919,
            };
            state.short_aligned = Some((4 * 1024, 1 + seed * 97));
        });
        let fixture = Fixture::with(server, config(), idle_flush);
        let (outcome, _) = fixture.run(capture_limits()).await;
        let copy = outcome
            .result
            .as_ref()
            .unwrap_or_else(|failure| panic!("seed {seed}: {failure:?}"));
        assert_eq!(copy.witness.sha256(), &sha(&content), "seed {seed}");
        // 50 full READs answered short; the last, 1-byte READ is whole.
        assert_eq!(copy.witness.counters().short_reads, 50, "seed {seed}");
        assert!(fixture.stats().max_reorder_charge <= capture_limits().reorder_bytes);
    }
}

#[tokio::test]
async fn the_contiguous_end_stays_re_requestable_when_the_reorder_budget_binds() {
    // The reorder budget, not the in-flight count, bounds the requests: 32
    // READs of 4 KiB could be in flight, but the 64 KiB window holds 15.
    // Replies come back newest first and some are short away from the
    // contiguous end, so their remainders become the contiguous end only
    // later, when every other byte of the window is already held or in
    // flight. Each still finds room (the headroom kept for it); without it
    // the copy would stall until its wall.
    let content = pattern(512 * 1024);
    for (batch, aligned) in [(12usize, 12u64), (15, 20), (9, 28)] {
        let server = FileServer::new(&content).with(|state| {
            state.order = Order::Reverse(batch);
            state.short_aligned = Some((aligned * 1024, 1_000));
        });
        let mut wide = config();
        wide.read.inflight = 32;
        let fixture = Fixture::with(server, wide, idle_flush);
        let mut limits = capture_limits();
        limits.wall = Duration::from_secs(5);
        limits.connect = Duration::from_secs(2);
        limits.memory_bytes = 1024 * 1024;
        limits.revalidation_bytes = 200 * 1024;
        let (outcome, _) = fixture.run(limits).await;
        let copy = outcome
            .result
            .as_ref()
            .unwrap_or_else(|failure| panic!("batch {batch}: {failure:?}"));
        assert_eq!(copy.witness.sha256(), &sha(&content));
        let stats = fixture.stats();
        assert!(stats.max_inflight_reads < 32, "the budget bound first");
        assert!(stats.max_reorder_charge <= limits.reorder_bytes);
        assert!(copy.witness.counters().short_reads > 0);
    }
}

#[tokio::test]
async fn short_replies_are_re_requested_within_their_bounds() {
    let content = pattern(64 * 1024);
    let server = FileServer::new(&content).with(|state| {
        state.short = vec![(0, 100), (100, 1), (8 * 1024, 4095), (20 * 1024, 7)];
    });
    let fixture = Fixture::new(server);
    let (outcome, _) = fixture.run(capture_limits()).await;
    let copy = outcome.result.as_ref().unwrap();
    assert_eq!(copy.content.bytes(), content.as_slice());
    assert_eq!(copy.witness.counters().short_reads, 4);
    // The remainder of each short reply was asked for exactly.
    let reads = fixture.server.reads();
    assert!(reads.contains(&(100, 4 * 1024 - 100)));
    assert!(reads.contains(&(101, 4 * 1024 - 101)));
    assert!(reads.contains(&(12 * 1024 - 1, 1)));

    // A server that keeps answering short exhausts one READ's re-requests.
    let server = FileServer::new(&content).with(|state| state.short_every = Some(512));
    let fixture = Fixture::new(server);
    let (outcome, _) = fixture.run(capture_limits()).await;
    let failure = failure_of(&outcome);
    assert_eq!(failure.code(), CaptureFailureCode::Incomplete);
    assert_eq!(transport_step(failure), Some(("sftp.shortRead", None)));
    assert!(released(&outcome));

    // And the capture-wide total of short replies is bounded too.
    let server = FileServer::new(&content).with(|state| {
        state.short_aligned = Some((4 * 1024, 2048));
    });
    let mut bounded = config();
    bounded.read.short_reads_total = 3;
    let fixture = Fixture::with(server, bounded, |_| {});
    let (outcome, _) = fixture.run(capture_limits()).await;
    assert_eq!(failure_of(&outcome).code(), CaptureFailureCode::Incomplete);
    assert!(fixture.stats().short_reads <= 4);
}

#[tokio::test]
async fn eof_before_the_size_and_data_at_the_size_are_changes() {
    // The attributes promise more than the data holds: EOF arrives first.
    let content = pattern(40 * 1024);
    let server = FileServer::new(&content).with(|state| {
        state.inodes[0].reported_size = Some(48 * 1024);
    });
    let fixture = Fixture::new(server);
    let (outcome, _) = fixture.run(capture_limits()).await;
    let failure = failure_of(&outcome);
    assert_eq!(failure.code(), CaptureFailureCode::SourceChanged);
    assert_eq!(
        transport_step(failure),
        Some(("sftp.read", Some(wire::FX_EOF)))
    );
    assert!(released(&outcome));

    // The data goes on past the size: READ at size returns DATA.
    let server = FileServer::new(&content).with(|state| {
        state.inodes[0].reported_size = Some(36 * 1024);
    });
    let fixture = Fixture::new(server);
    let (outcome, _) = fixture.run(capture_limits()).await;
    let failure = failure_of(&outcome);
    assert_eq!(failure.code(), CaptureFailureCode::SourceChanged);
    assert_eq!(transport_step(failure), Some(("sftp.readAtSize", None)));
    assert_eq!(fixture.server.reads().last().unwrap().0, 36 * 1024);
}

#[tokio::test]
async fn oversized_or_empty_data_is_a_protocol_failure() {
    let content = pattern(16 * 1024);
    for tune in [
        (|state: &mut FileState| state.oversize_data = true) as Tune,
        |state: &mut FileState| state.empty_data = true,
    ] {
        let fixture = Fixture::new(FileServer::new(&content).with(tune));
        let (outcome, _) = fixture.run(capture_limits()).await;
        let failure = failure_of(&outcome);
        assert_eq!(failure.code(), CaptureFailureCode::Protocol);
        assert_eq!(transport_step(failure), Some(("sftp.data", None)));
        assert!(released(&outcome));
    }
}

// ---- B-R3, B-R4, B-R5: changes ---------------------------------------------------

#[tokio::test]
async fn changes_during_a_capture_fail_without_a_copy() {
    let content = pattern(300 * 1024);
    let cases: Vec<(&str, When, Change)> = vec![
        (
            "append",
            When::Served(40 * 1024),
            Change::Append(vec![1; 10]),
        ),
        (
            "truncate",
            When::Served(40 * 1024),
            Change::Truncate(200 * 1024),
        ),
        ("touch", When::Served(40 * 1024), Change::Touch),
        (
            "rename over",
            When::Served(40 * 1024),
            Change::RenameOver(Inode::file(&pattern(299 * 1024))),
        ),
    ];
    for (label, when, change) in cases {
        let server = FileServer::new(&content).with(|state| state.changes = vec![(when, change)]);
        let fixture = Fixture::new(server);
        let (outcome, _) = fixture.run(capture_limits()).await;
        let failure = failure_of(&outcome);
        assert_eq!(failure.code(), CaptureFailureCode::SourceChanged, "{label}");
        assert!(released(&outcome), "{label}");
        let stats = fixture.stats();
        match label {
            // The handle's size and mtime moved: the next boundary's FSTAT
            // sees it before the transfer ends.
            "append" | "touch" => {
                assert!(
                    matches!(failure.detail(), CaptureDetail::Changed(_)),
                    "{label}: {failure:?}"
                );
                let requested: u64 = fixture
                    .server
                    .reads()
                    .iter()
                    .map(|(_, length)| u64::from(*length))
                    .sum();
                assert!(requested < content.len() as u64, "{label}: ended early");
                assert_eq!(stats.revalidations, 0, "{label}: the first boundary saw it");
            }
            // Data stops before the size (or the boundary sees the size).
            "truncate" => {}
            // The open handle still reads the old file; only the final LSTAT
            // sees the new name binding.
            "rename over" => {
                assert_eq!(
                    failure.detail(),
                    CaptureDetail::Changed(ObservedField::Size)
                );
                assert_eq!(stats.close_status, Some(wire::FX_OK));
                assert_eq!(
                    fixture.server.kinds().last(),
                    Some(&wire::FXP_LSTAT),
                    "{label}"
                );
            }
            _ => unreachable!(),
        }
    }
}

#[tokio::test]
async fn a_same_size_rewrite_with_a_restored_mtime_is_only_observed() {
    // B-R4: no observation can see it; the copy holds what was read, and
    // its witness claims only the observational checks.
    let content = pattern(200 * 1024);
    let rewritten = vec![0xEE; 4096];
    let server = FileServer::new(&content).with(|state| {
        state.changes = vec![(
            When::Served(40 * 1024),
            Change::RewriteRestore {
                at: 150 * 1024,
                bytes: rewritten.clone(),
            },
        )];
    });
    let fixture = Fixture::new(server);
    let (outcome, _) = fixture.run(capture_limits()).await;
    let copy = outcome.result.as_ref().expect("undetectable by design");
    let mut mixed = content.clone();
    mixed[150 * 1024..150 * 1024 + 4096].copy_from_slice(&rewritten);
    assert_eq!(copy.content.bytes(), mixed.as_slice());
    assert_ne!(copy.witness.sha256(), &sha(&content));
    assert_eq!(copy.witness.before(), copy.witness.after());
}

#[tokio::test]
async fn a_name_swapped_between_lstat_and_open_is_a_change() {
    // B-R5: another file renamed over the name between LSTAT and OPEN: the
    // handle's FSTAT differs from the name's LSTAT, before any data byte.
    let content = pattern(100 * 1024);
    let server = FileServer::new(&content).with(|state| {
        state.changes = vec![(
            When::Request(wire::FXP_OPEN),
            Change::RenameOver(Inode::file(&pattern(99 * 1024))),
        )];
    });
    let fixture = Fixture::new(server);
    let (outcome, harness) = fixture.run(capture_limits()).await;
    let failure = failure_of(&outcome);
    assert_eq!(failure.code(), CaptureFailureCode::SourceChanged);
    assert_eq!(
        failure.detail(),
        CaptureDetail::Changed(ObservedField::Size)
    );
    assert!(fixture.server.reads().is_empty(), "no data byte was read");
    assert!(harness.progress.reports().is_empty());
    // The opened handle is still closed in cleanup.
    let stats = fixture.stats();
    assert!(stats.close_sent);
    assert_eq!(stats.close_status, Some(wire::FX_OK));
    assert!(released(&outcome));

    // Swapped for a file with the same size and mtime: a known limit.
    let mut twin = Inode::file(&pattern(100 * 1024));
    twin.content.reverse();
    let server = FileServer::new(&content).with(|state| {
        state.changes = vec![(When::Request(wire::FXP_OPEN), Change::RenameOver(twin))];
    });
    let fixture = Fixture::new(server);
    let (outcome, _) = fixture.run(capture_limits()).await;
    assert!(
        outcome.result.is_ok(),
        "same size and mtime cannot be told apart"
    );
}

// ---- B-R6, B-R7: refusals before any data byte -----------------------------------

#[tokio::test]
async fn symlinks_directories_and_special_files_are_never_opened() {
    let content = pattern(1024);
    for mode in [
        wire::S_IFLNK | 0o777,
        wire::S_IFDIR | 0o755,
        0o010_000 | 0o644, // FIFO
        0o020_000 | 0o644, // character device
    ] {
        let server = FileServer::new(&content).with(|state| state.name_mode = Some(mode));
        let fixture = Fixture::new(server);
        let (outcome, _) = fixture.run(capture_limits()).await;
        assert_eq!(
            failure_of(&outcome).code(),
            CaptureFailureCode::NotRegularFile,
            "{mode:o}"
        );
        assert_eq!(fixture.server.kinds(), vec![wire::FXP_LSTAT], "{mode:o}");
        assert!(released(&outcome));
    }
    // A name that becomes a directory between LSTAT and OPEN: its handle is
    // refused before any data byte.
    let server = FileServer::new(&content).with(|state| {
        state.changes = vec![(
            When::Request(wire::FXP_OPEN),
            Change::RenameOver(Inode {
                mode: wire::S_IFDIR | 0o755,
                ..Inode::file(&content)
            }),
        )];
    });
    let fixture = Fixture::new(server);
    let (outcome, _) = fixture.run(capture_limits()).await;
    assert_eq!(
        failure_of(&outcome).code(),
        CaptureFailureCode::NotRegularFile
    );
    assert!(fixture.server.reads().is_empty());
}

#[tokio::test]
async fn profile_refusals_read_no_data_byte() {
    let content = pattern(8 * 1024);
    let cases: Vec<(Tune, CaptureFailureCode)> = vec![
        (
            |state| state.inodes[0].reported_size = Some(4 * 1024 * 1024 + 1),
            CaptureFailureCode::TooLarge,
        ),
        (
            |state| state.inodes[0].report_size = false,
            CaptureFailureCode::SizeUnavailable,
        ),
        (
            |state| state.inodes[0].report_mtime = false,
            CaptureFailureCode::WitnessUnavailable,
        ),
    ];
    for (tune, code) in cases {
        let fixture = Fixture::new(FileServer::new(&content).with(tune));
        let (outcome, harness) = fixture.run(capture_limits()).await;
        assert_eq!(failure_of(&outcome).code(), code);
        assert_eq!(fixture.server.kinds(), vec![wire::FXP_LSTAT], "{code:?}");
        assert!(harness.progress.reports().is_empty());
        assert!(released(&outcome));
    }
}

#[tokio::test]
async fn status_replies_keep_their_meaning() {
    let content = pattern(64 * 1024);
    let cases: Vec<(u8, usize, u32, CaptureFailureCode, &str)> = vec![
        // Before the transfer.
        (
            wire::FXP_LSTAT,
            0,
            wire::FX_NO_SUCH_FILE,
            CaptureFailureCode::SourceUnavailable,
            "sftp.lstat",
        ),
        (
            wire::FXP_LSTAT,
            0,
            wire::FX_PERMISSION_DENIED,
            CaptureFailureCode::SourceAccessDenied,
            "sftp.lstat",
        ),
        (
            wire::FXP_OPEN,
            0,
            wire::FX_PERMISSION_DENIED,
            CaptureFailureCode::SourceAccessDenied,
            "sftp.open",
        ),
        (
            wire::FXP_OPEN,
            0,
            wire::FX_NO_SUCH_FILE,
            CaptureFailureCode::SourceUnavailable,
            "sftp.open",
        ),
        // During and after it.
        (
            wire::FXP_READ,
            3,
            wire::FX_FAILURE,
            CaptureFailureCode::Incomplete,
            "sftp.read",
        ),
        (
            wire::FXP_READ,
            3,
            wire::FX_CONNECTION_LOST,
            CaptureFailureCode::EndpointUnavailable,
            "sftp.read",
        ),
        (
            wire::FXP_READ,
            16,
            wire::FX_FAILURE,
            CaptureFailureCode::Incomplete,
            "sftp.readAtSize",
        ),
        (
            wire::FXP_CLOSE,
            0,
            wire::FX_FAILURE,
            CaptureFailureCode::Protocol,
            "sftp.close",
        ),
        (
            wire::FXP_LSTAT,
            1,
            wire::FX_NO_SUCH_FILE,
            CaptureFailureCode::SourceChanged,
            "sftp.lstat",
        ),
        (
            wire::FXP_FSTAT,
            1,
            wire::FX_FAILURE,
            CaptureFailureCode::SourceChanged,
            "sftp.fstat",
        ),
    ];
    for (kind, nth, code, expected, step) in cases {
        let server = FileServer::new(&content).with(|state| state.fail = vec![(kind, nth, code)]);
        let fixture = Fixture::new(server);
        let (outcome, _) = fixture.run(capture_limits()).await;
        let failure = failure_of(&outcome);
        assert_eq!(failure.code(), expected, "{kind} #{nth} status {code}");
        assert_eq!(transport_step(failure), Some((step, Some(code))));
        assert!(released(&outcome), "{kind} #{nth} status {code}");
        if kind == wire::FXP_OPEN {
            assert!(fixture.server.reads().is_empty());
        }
    }
}

// ---- B-R12: stop and cleanup -------------------------------------------------------

#[tokio::test]
async fn a_stop_collects_every_reply_then_closes_and_retires() {
    let content = pattern(400 * 1024);
    let fixture = Fixture::new(FileServer::new(&content));
    let harness = fixture.harness(capture_limits());
    let stopper = harness.control.stopper();
    harness.progress.on_report(move |report| {
        if report.copied >= 100 * 1024 {
            stopper(StopReason::Cancelled);
        }
    });
    let outcome = harness.run(&fixture.transport).await;
    let failure = failure_of(&outcome);
    assert_eq!(failure.code(), CaptureFailureCode::Canceled);
    assert!(failure.is_stop());
    let stats = fixture.stats();
    assert!(stats.stopped_with_inflight > 0);
    assert_eq!(stats.late_replies as usize, stats.stopped_with_inflight);
    assert_eq!(stats.abandoned_requests, 0);
    assert!(stats.close_sent);
    assert_eq!(stats.close_status, Some(wire::FX_OK));
    let retired = stats.retired.expect("retired");
    assert!(retired.eof_sent && retired.server_close_seen);
    assert!(released(&outcome));
    // Nothing more was read after the stop's replies were collected: the
    // CLOSE follows the last READ, then the channel's EOF.
    let channel = fixture.channel();
    let close = channel
        .iter()
        .rposition(|event| *event == ChannelEvent::Request(wire::FXP_CLOSE))
        .unwrap();
    assert!(!channel[close..].contains(&ChannelEvent::Request(wire::FXP_READ)));
    assert_eq!(channel.last(), Some(&ChannelEvent::Eof));
    // The late replies are paid by their own requests; the drain ticket pays
    // only for what else moved.
    let cost = outcome.settlement.cost;
    assert!(cost.late_bytes > 0);
    assert!(cost.cleanup_bytes <= capture_limits().cleanup.bytes);
    // CLOSE and the channel's EOF; the drain sends nothing.
    assert_eq!(cost.cleanup_calls, 2);
}

#[tokio::test]
async fn a_handle_that_arrives_after_a_stop_is_closed_in_cleanup() {
    let content = pattern(64 * 1024);
    let fixture = Fixture::new(FileServer::new(&content));
    let harness = fixture.harness(capture_limits());
    let stopper = harness.control.stopper();
    fixture
        .server
        .on_request(wire::FXP_OPEN, move || stopper(StopReason::Cancelled));
    let outcome = harness.run(&fixture.transport).await;
    assert_eq!(failure_of(&outcome).code(), CaptureFailureCode::Canceled);
    assert!(fixture.server.reads().is_empty());
    let stats = fixture.stats();
    assert_eq!(stats.late_replies, 1, "the HANDLE was collected");
    assert!(stats.close_sent);
    assert_eq!(stats.close_status, Some(wire::FX_OK));
    assert!(
        fixture.server.state().handles.is_empty(),
        "the server's handle closed"
    );
    assert!(released(&outcome));
}

/// Stops the capture once the server has stalled.
fn stop_when_stalled(server: &FileServer, stopper: Arc<dyn Fn(StopReason) + Send + Sync>) {
    let state = Arc::clone(&server.0);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(5)).await;
            if state.lock().unwrap().stalled {
                tokio::time::sleep(Duration::from_millis(20)).await;
                stopper(StopReason::Cancelled);
                return;
            }
        }
    });
}

#[tokio::test]
async fn a_silent_server_is_retired_without_its_replies() {
    // A stopped sftp-server: no reply ever comes. The drain ends at its
    // wait, the handle is not closed (replies are missing), and the channel
    // retires EOF-first; with one call per ticket no forced CLOSE follows.
    let content = pattern(400 * 1024);
    let server = FileServer::new(&content).with(|state| state.stall_after = Some(64 * 1024));
    let mut quick = config();
    quick.transport.settle_wait = Duration::from_millis(150);
    quick.transport.retire_wait = Duration::from_millis(100);
    let fixture = Fixture::with(server, quick, |mem| mem.silent_close = true);
    let mut limits = capture_limits();
    limits.cleanup.grace = Duration::from_secs(1);
    let harness = fixture.harness(limits);
    stop_when_stalled(&fixture.server, harness.control.stopper());
    let started = Instant::now();
    let outcome = harness.run(&fixture.transport).await;
    assert_eq!(failure_of(&outcome).code(), CaptureFailureCode::Canceled);
    assert!(started.elapsed() < Duration::from_secs(3));
    let stats = fixture.stats();
    assert!(stats.stopped_with_inflight > 0);
    assert_eq!(stats.late_replies, 0);
    assert_eq!(stats.abandoned_requests, stats.stopped_with_inflight);
    assert!(!stats.close_sent, "never CLOSE with replies outstanding");
    let retired = stats.retired.expect("retired");
    assert!(retired.eof_sent && !retired.server_close_seen && !retired.forced_close_sent);
    assert!(
        released(&outcome),
        "the session task exited on the socket's end"
    );
}

#[tokio::test]
async fn nothing_is_sent_after_the_cleanup_deadline() {
    // The drain's wait outlasts the whole cleanup grace: no ticket is
    // admitted after the deadline, so no EOF is sent and the socket ends
    // locally.
    let content = pattern(400 * 1024);
    let server = FileServer::new(&content).with(|state| state.stall_after = Some(64 * 1024));
    let fixture = Fixture::with(server, config(), |mem| mem.silent_close = true);
    let mut limits = capture_limits();
    limits.cleanup.grace = Duration::from_millis(300);
    let harness = fixture.harness(limits);
    stop_when_stalled(&fixture.server, harness.control.stopper());
    let started = Instant::now();
    let outcome = harness.run(&fixture.transport).await;
    assert_eq!(failure_of(&outcome).code(), CaptureFailureCode::Canceled);
    assert!(started.elapsed() < Duration::from_secs(2));
    let stats = fixture.stats();
    assert!(!stats.close_sent);
    assert!(stats.retired.is_none());
    assert!(
        stats
            .cleanup_refused
            .contains(&CleanupAction::CloseOwnedChannel)
    );
    assert!(!fixture.channel().contains(&ChannelEvent::Eof));
    assert!(released(&outcome));
}

#[tokio::test]
async fn exhausted_cleanup_sends_nothing_and_unexited_work_stays_paid() {
    let content = pattern(200 * 1024);
    let fixture = Fixture::with(FileServer::new(&content), config(), |mem| {
        mem.hold_exit = true;
    });
    let mut limits = capture_limits();
    limits.cleanup.calls = 0;
    let harness = fixture.harness(limits);
    let stopper = harness.control.stopper();
    harness.progress.on_report(move |report| {
        if report.copied >= 32 * 1024 {
            stopper(StopReason::Revoked);
        }
    });
    let outcome = harness.run(&fixture.transport).await;
    assert_eq!(failure_of(&outcome).code(), CaptureFailureCode::Revoked);
    let stats = fixture.stats();
    assert!(!stats.close_sent);
    assert!(stats.retired.is_none());
    assert!(
        !fixture.channel().contains(&ChannelEvent::Eof),
        "no cleanup message without a ticket"
    );
    assert!(stats.cleanup_refused.len() >= 2);
    assert_eq!(outcome.settlement.cost.cleanup_calls, 0);
    // The session task has not exited: it stays paid until it does.
    assert!(matches!(
        outcome.settlement.resources,
        CaptureResources::Quarantined(_)
    ));
    assert!(outcome.settlement.live().tasks >= 1);
    fixture.held.lock().unwrap().clear();
    assert_eq!(outcome.settlement.live(), LiveResources::default());
}

#[tokio::test]
async fn a_completion_after_a_stop_is_refused() {
    let content = pattern(40 * 1024);
    let fixture = Fixture::new(FileServer::new(&content));
    let harness = fixture.harness(capture_limits());
    let stopper = harness.control.stopper();
    let total = content.len() as u64;
    harness.progress.on_report(move |report| {
        if report.copied == total {
            stopper(StopReason::Cancelled);
        }
    });
    let outcome = harness.run(&fixture.transport).await;
    assert_eq!(failure_of(&outcome).code(), CaptureFailureCode::Canceled);
    assert!(released(&outcome));
}

#[tokio::test]
async fn the_wall_stops_a_stalled_capture() {
    let content = pattern(200 * 1024);
    let server = FileServer::new(&content).with(|state| state.stall_after = Some(16 * 1024));
    let fixture = Fixture::new(server);
    let mut limits = capture_limits();
    limits.wall = Duration::from_millis(400);
    limits.connect = Duration::from_millis(300);
    limits.cleanup.grace = Duration::from_millis(200);
    let started = Instant::now();
    let (outcome, _) = fixture.run(limits).await;
    assert_eq!(failure_of(&outcome).code(), CaptureFailureCode::Deadline);
    assert!(started.elapsed() < Duration::from_secs(3));
    assert!(released(&outcome));
}

// ---- B-R17, B-R15, B-R18: trust, acquisition, attempts ------------------------------

#[tokio::test]
async fn a_changed_host_key_stops_before_authentication() {
    let content = pattern(1024);
    let fixture = Fixture::with(FileServer::new(&content), config(), |mem| {
        mem.host_key.sha256 = [9; 32];
    });
    let (outcome, harness) = fixture.run(capture_limits()).await;
    let failure = failure_of(&outcome);
    assert_eq!(failure.code(), CaptureFailureCode::TrustChanged);
    assert_eq!(
        harness.attempts.used(),
        1,
        "the attempt counts like a sign-in"
    );
    assert_eq!(outcome.settlement.cost.authentications, 0);
    assert!(fixture.server.kinds().is_empty());
    let reports = fixture.source.reports.lock().unwrap().clone();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].1, HostKeyDecision::Changed);
    assert_eq!(fixture.stats().host_key, Some(HostKeyDecision::Changed));
    assert!(released(&outcome));
}

#[tokio::test]
async fn first_contact_is_refused_before_any_connection() {
    let content = pattern(1024);
    let mut fixture = Fixture::new(FileServer::new(&content));
    let source = Arc::new(Source {
        pin: None,
        refusal: Mutex::new(None),
        acquisitions: AtomicUsize::new(0),
        reports: Mutex::default(),
    });
    let shared = SharedMem::new(MemTransport::new(fixture.server.script()));
    fixture.mem = Arc::clone(&shared.transport);
    fixture.transport = SftpCaptureTransport::new(config(), Arc::clone(&source), shared).unwrap();
    let (outcome, harness) = fixture.run(capture_limits()).await;
    let failure = failure_of(&outcome);
    assert_eq!(failure.code(), CaptureFailureCode::TrustChanged);
    assert_eq!(transport_step(failure), Some(("sftp.pin", None)));
    assert_eq!(fixture.connects(), 0);
    assert_eq!(harness.attempts.used(), 0);
    assert_eq!(source.acquisitions.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn acquisition_refusals_keep_their_meaning_and_never_connect() {
    let content = pattern(1024);
    for (refusal, code) in [
        (
            SftpAcquisitionError::ConfigurationChanged,
            CaptureFailureCode::ConnectionChanged,
        ),
        (
            SftpAcquisitionError::TrustUnresolved,
            CaptureFailureCode::TrustChanged,
        ),
        (
            SftpAcquisitionError::CredentialUnavailable(ConnectionAvailability::Revoked),
            CaptureFailureCode::Revoked,
        ),
        (
            SftpAcquisitionError::CredentialUnavailable(ConnectionAvailability::Unavailable),
            CaptureFailureCode::CredentialUnavailable,
        ),
        (
            SftpAcquisitionError::ObservationCapacity,
            CaptureFailureCode::Busy,
        ),
    ] {
        let fixture = Fixture::new(FileServer::new(&content));
        *fixture.source.refusal.lock().unwrap() = Some(refusal);
        let (outcome, harness) = fixture.run(capture_limits()).await;
        assert_eq!(failure_of(&outcome).code(), code, "{refusal:?}");
        assert_eq!(fixture.connects(), 0);
        assert_eq!(harness.attempts.used(), 0);
        assert!(
            fixture.transport.stats(CAPTURE).is_none(),
            "nothing prepared"
        );
    }
}

#[tokio::test]
async fn issued_material_finishes_its_copy_after_the_binding_changes() {
    // B-R15 (transport side): the capture acquires once; an edit of the
    // Connection after that does not stop it. WP12f refuses its delivery.
    let content = pattern(200 * 1024);
    let fixture = Fixture::new(FileServer::new(&content));
    let harness = fixture.harness(capture_limits());
    let source = Arc::clone(&fixture.source);
    harness.progress.on_report(move |report| {
        if report.copied >= 40 * 1024 {
            *source.refusal.lock().unwrap() = Some(SftpAcquisitionError::ConfigurationChanged);
        }
    });
    let outcome = harness.run(&fixture.transport).await;
    assert_eq!(
        outcome.result.as_ref().unwrap().witness.sha256(),
        &sha(&content)
    );
    assert_eq!(fixture.source.acquisitions.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_used_up_attempt_budget_refuses_before_any_connection() {
    let content = pattern(1024);
    let fixture = Fixture::new(FileServer::new(&content));
    let harness = Harness::with_attempts(
        &fixture.transport,
        test_request(CaptureProtocol::Sftp, b"a.parquet", capture_limits(), None),
        CountedAttempts::new(0),
    );
    let outcome = harness.run(&fixture.transport).await;
    assert_eq!(
        failure_of(&outcome).code(),
        CaptureFailureCode::ConnectionAttemptLimit
    );
    assert_eq!(fixture.connects(), 0);
    assert!(released(&outcome));
}

#[tokio::test]
async fn one_attempt_whatever_the_connection_does() {
    let content = pattern(1024);
    let refused = Fixture::with(FileServer::new(&content), config(), |mem| {
        mem.refuse_authentication = true;
    });
    let (outcome, harness) = refused.run(capture_limits()).await;
    assert_eq!(
        failure_of(&outcome).code(),
        CaptureFailureCode::Unauthorized
    );
    assert_eq!(harness.attempts.used(), 1);
    assert_eq!(outcome.settlement.cost.authentications, 1);
    assert_eq!(refused.connects(), 1, "never retried");
}

// ---- B-R22 and the input bound -------------------------------------------------------

#[tokio::test]
async fn captures_stay_below_the_rekey_threshold() {
    let content = pattern(1024);
    let fixture = Fixture::new(FileServer::new(&content));
    let mut limits = capture_limits();
    limits.max_bytes = REKEY_SAFE_BYTES;
    let (outcome, _) = fixture.run(limits).await;
    assert_eq!(
        failure_of(&outcome),
        CaptureFailure::request(CaptureFailureCode::Protocol, RequestRefusal::Limits)
    );
    assert_eq!(fixture.source.acquisitions.load(Ordering::SeqCst), 0);
    // So is a wall past russh's one-hour rekey.
    let mut limits = capture_limits();
    limits.wall = REKEY_SAFE_WALL + Duration::from_secs(1);
    let (outcome, _) = fixture.run(limits).await;
    assert_eq!(failure_of(&outcome).code(), CaptureFailureCode::Protocol);
    // The D8 proposal (512 MiB per copy, 10 minutes) fits.
    let mut limits = capture_limits();
    limits.max_bytes = 512 * 1024 * 1024;
    limits.wall = Duration::from_secs(600);
    let (outcome, _) = fixture.run(limits).await;
    assert!(outcome.result.is_ok());
}

#[tokio::test]
async fn a_server_rekey_mid_transfer_fails_as_protocol() {
    let content = pattern(200 * 1024);
    let fixture = Fixture::new(FileServer::new(&content));
    let harness = fixture.harness(capture_limits());
    let wires = Arc::clone(&fixture.wires);
    harness.progress.on_report(move |report| {
        if report.copied >= 40 * 1024
            && let Some(wire) = wires.lock().unwrap().last()
        {
            wire.rekey();
        }
    });
    let outcome = harness.run(&fixture.transport).await;
    let failure = failure_of(&outcome);
    assert_eq!(failure.code(), CaptureFailureCode::Protocol);
    assert!(outcome.result.is_err(), "no partial copy");
    let stats = fixture.stats();
    assert!(!stats.close_sent, "nothing is sent on an ended session");
    assert!(stats.retired.is_none());
    assert!(released(&outcome));
}

#[tokio::test]
async fn input_past_the_outstanding_credit_ends_the_connection() {
    // A server that floods stderr while READs wait: the connection reads
    // nothing past its granted input and ends as a Protocol failure.
    let content = pattern(64 * 1024);
    let fixture = Fixture::with(FileServer::new(&content), config(), |mem| {
        mem.stderr_flood = Some((wire::FXP_READ, 8 * 1024 * 1024));
    });
    let (outcome, _) = fixture.run(capture_limits()).await;
    assert_eq!(failure_of(&outcome).code(), CaptureFailureCode::Protocol);
    let wire = fixture.wire();
    assert!(wire.exhausted.load(Ordering::SeqCst));
    assert!(
        wire.bytes_in.load(Ordering::SeqCst) <= wire.max_limit.load(Ordering::SeqCst),
        "never read past the allowance"
    );
    assert!(released(&outcome));
}

// ---- review regressions (Codex, 2026-11-01) ----------------------------------------

#[tokio::test]
async fn nothing_new_is_sent_after_a_stop_that_arrives_during_a_send() {
    // The first data READ's send is held; a stop arrives; the send then
    // completes. That READ keeps its reply, which cleanup collects, but no
    // further READ or FSTAT is sent.
    let content = pattern(200 * 1024);
    let gate = SendGate::new(wire::FXP_READ);
    let fixture = Fixture::with(FileServer::new(&content), config(), |mem| {
        mem.serve.send_gate = Some(Arc::clone(&gate));
    });
    let harness = fixture.harness(capture_limits());
    let stopper = harness.control.stopper();
    let stop_during_send = async {
        gate.reached().await;
        stopper(StopReason::Cancelled);
        gate.release();
    };
    let (outcome, ()) = tokio::join!(harness.run(&fixture.transport), stop_during_send);
    assert_eq!(failure_of(&outcome).code(), CaptureFailureCode::Canceled);
    let kinds = fixture.server.kinds();
    let count = |kind: u8| kinds.iter().filter(|seen| **seen == kind).count();
    assert_eq!(
        count(wire::FXP_READ),
        1,
        "only the READ whose send had begun"
    );
    assert_eq!(count(wire::FXP_FSTAT), 1, "only the admission FSTAT");
    let stats = fixture.stats();
    assert_eq!(stats.requests.read, 1);
    assert_eq!(stats.late_replies, 1, "the begun READ kept its reply");
    assert_eq!(stats.close_status, Some(wire::FX_OK));
    // After the held READ the client sent only cleanup: CLOSE, then EOF.
    let channel = fixture.channel();
    let read = channel
        .iter()
        .position(|event| *event == ChannelEvent::Request(wire::FXP_READ))
        .unwrap();
    assert_eq!(
        &channel[read + 1..],
        &[ChannelEvent::Request(wire::FXP_CLOSE), ChannelEvent::Eof]
    );
    assert!(released(&outcome));
}

#[tokio::test]
async fn a_read_length_too_small_for_the_rekey_budget_is_refused_before_any_data() {
    // 512 MiB with a negotiated READ length of 64 bytes and 256-byte handles
    // would write over 2 GiB of READ requests, past russh's 1 GiB write
    // re-key: refused before OPEN, having written only the handshake, the
    // limits request and the LSTAT.
    let content = pattern(1024);
    let server = FileServer::new(&content).with(|state| {
        state.inodes[0].reported_size = Some(512 * 1024 * 1024);
        state.handle_length = 256;
        state.limits = Some(ServerLimits {
            max_packet_length: 34_000,
            max_read_length: 64,
            max_write_length: 32_768,
            max_open_handles: 0,
        });
    });
    let fixture = Fixture::with(server, config(), |mem| {
        mem.serve.version_extensions = vec![(wire::LIMITS_EXTENSION.to_vec(), b"1".to_vec())];
    });
    let mut limits = capture_limits();
    limits.max_bytes = 512 * 1024 * 1024;
    limits.revalidation_bytes = 64 * 1024 * 1024;
    limits.wall = Duration::from_secs(600);
    let (outcome, harness) = fixture.run(limits).await;
    let failure = failure_of(&outcome);
    assert_eq!(failure.code(), CaptureFailureCode::Protocol);
    assert_eq!(transport_step(failure), Some(("sftp.limits", None)));
    assert_eq!(
        fixture.server.kinds(),
        vec![wire::FXP_EXTENDED, wire::FXP_LSTAT]
    );
    assert!(harness.progress.reports().is_empty());
    let wire = fixture.wire();
    assert!(
        wire.bytes_out.load(Ordering::SeqCst) < 1024,
        "nothing written beyond two small requests"
    );
    assert!(released(&outcome));

    // The same size with the configured 4 KiB READs fits the budget: the
    // capture goes on to OPEN (and fails later only because this file's data
    // ends early).
    let server = FileServer::new(&content).with(|state| {
        state.inodes[0].reported_size = Some(512 * 1024 * 1024);
    });
    let fixture = Fixture::new(server);
    let (outcome, _) = fixture.run(limits).await;
    assert_eq!(
        failure_of(&outcome).code(),
        CaptureFailureCode::SourceChanged
    );
    assert!(fixture.server.kinds().contains(&wire::FXP_OPEN));
}

#[tokio::test]
async fn the_connection_is_bounded_below_the_rekey_thresholds_while_it_copies() {
    // What is read and written together stays below REKEY_SAFE_BYTES on the
    // connection itself, not only in the budget.
    let content = pattern(64 * 1024);
    let fixture = Fixture::new(FileServer::new(&content));
    let harness = fixture.harness(capture_limits());
    let seen = Arc::new(Mutex::new(None::<(u64, u64)>));
    {
        let wires = Arc::clone(&fixture.wires);
        let seen = Arc::clone(&seen);
        harness.progress.on_report(move |_| {
            if let Some(wire) = wires.lock().unwrap().last() {
                *seen.lock().unwrap() = Some((
                    wire.traffic_limit.load(Ordering::SeqCst),
                    wire.input_limit.load(Ordering::SeqCst),
                ));
            }
        });
    }
    let outcome = harness.run(&fixture.transport).await;
    assert!(outcome.result.is_ok());
    let (traffic, input) = seen.lock().unwrap().expect("observed while copying");
    assert_eq!(traffic, REKEY_SAFE_BYTES);
    assert!(input <= REKEY_SAFE_BYTES);
}

#[tokio::test]
async fn late_replies_never_use_the_cleanup_allowance_twice() {
    // One 4 KiB READ is in flight when the capture stops; before its DATA the
    // server sends about 900 bytes more than that READ's credit. The READ's
    // credit pays for its credit's worth and the excess is the drain
    // ticket's: with a 1 KiB allowance nothing is left for CLOSE or EOF, and
    // the accounting says so.
    let content = pattern(8 * 1024);
    let reply = 4096 + wire::DATA_FRAME_OVERHEAD;
    let late_credit = reply + reply / 8;
    let excess = 900;
    let server = FileServer::new(&content).with(|state| state.delay_reads_from = Some(1));
    let mut two = config();
    two.read.inflight = 2;
    let fixture = Fixture::with(server, two, |mem| {
        mem.serve.idle_flush = Some(Duration::from_millis(2));
        mem.serve.idle_stderr = Some(late_credit + excess - reply);
    });
    let mut limits = capture_limits();
    limits.cleanup.bytes = 1024;
    let harness = fixture.harness(limits);
    let stopper = harness.control.stopper();
    harness.progress.on_report(move |report| {
        if report.copied >= 4096 {
            stopper(StopReason::Cancelled);
        }
    });
    let outcome = harness.run(&fixture.transport).await;
    assert_eq!(failure_of(&outcome).code(), CaptureFailureCode::Canceled);
    let stats = fixture.stats();
    assert_eq!(stats.stopped_with_inflight, 1);
    assert_eq!(stats.late_replies, 1);
    let cost = outcome.settlement.cost;
    assert_eq!(cost.late_bytes, late_credit, "the credit's worth, no more");
    assert_eq!(cost.cleanup_bytes, excess, "the excess is cleanup traffic");
    assert!(!stats.close_sent, "124 bytes are left: no CLOSE fits");
    assert!(
        stats
            .cleanup_short
            .contains(&CleanupAction::CloseOwnedHandle)
    );
    assert!(!fixture.channel().contains(&ChannelEvent::Eof));
    assert!(!outcome.settlement.faults.any());
    assert!(released(&outcome));
}

/// A sink write that waits forever, counting its polls and its drop.
struct WaitingWrite {
    polls: Arc<AtomicUsize>,
    dropped: Arc<AtomicBool>,
}

impl Future for WaitingWrite {
    type Output = Result<(), CaptureFailure>;

    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.polls.fetch_add(1, Ordering::SeqCst);
        Poll::Pending
    }
}

impl Drop for WaitingWrite {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

#[tokio::test]
async fn a_write_that_waits_is_ended_by_a_stop_and_fails_the_capture() {
    // The sink's cancellation contract (WP12a): a write polled once has
    // accepted or refused its bytes. A stop drops a waiting write, and the
    // transport fails with the stop's code instead of writing again.
    let stop = SftpStop::new();
    let polls = Arc::new(AtomicUsize::new(0));
    let dropped = Arc::new(AtomicBool::new(false));
    let write = WaitingWrite {
        polls: Arc::clone(&polls),
        dropped: Arc::clone(&dropped),
    };
    let stopper = stop.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(5)).await;
        stopper.request_stop(StopReason::Revoked);
    });
    let result = write_or_stop(&stop, write).await;
    assert_eq!(result, Err(CaptureFailure::stopped(StopReason::Revoked)));
    assert!(polls.load(Ordering::SeqCst) >= 1, "polled before the stop");
    assert!(
        dropped.load(Ordering::SeqCst),
        "dropped, never polled again"
    );
}

#[tokio::test]
async fn a_stop_during_a_write_fails_the_capture_without_retrying_it() {
    // A stop that arrives while a reply is written: the capture fails, no
    // byte is accepted after that write, and no range is asked for again.
    let content = pattern(200 * 1024);
    let fixture = Fixture::new(FileServer::new(&content));
    let harness = fixture.harness(capture_limits());
    let stopper = harness.control.stopper();
    let stopped_at = Arc::new(AtomicU64::new(0));
    {
        let stopped_at = Arc::clone(&stopped_at);
        harness.progress.on_report(move |report| {
            if report.copied >= 40 * 1024 && stopped_at.load(Ordering::SeqCst) == 0 {
                stopped_at.store(report.copied, Ordering::SeqCst);
                stopper(StopReason::Cancelled);
            }
        });
    }
    let outcome = harness.run(&fixture.transport).await;
    assert_eq!(failure_of(&outcome).code(), CaptureFailureCode::Canceled);
    let at = stopped_at.load(Ordering::SeqCst);
    assert_eq!(
        harness
            .progress
            .reports()
            .last()
            .map(|report| report.copied),
        Some(at)
    );
    let mut offsets: Vec<u64> = fixture
        .server
        .reads()
        .iter()
        .map(|(offset, _)| *offset)
        .collect();
    let sent = offsets.len();
    offsets.sort_unstable();
    offsets.dedup();
    assert_eq!(offsets.len(), sent, "no READ was sent again");
    assert!(released(&outcome));
}

// ---- configuration --------------------------------------------------------------------

#[test]
fn configurations_keep_replies_within_the_engine_and_the_window() {
    assert!(SftpCaptureConfig::prototype().validate().is_ok());
    let refused = |tune: fn(&mut SftpCaptureConfig)| {
        let mut config = SftpCaptureConfig::prototype();
        tune(&mut config);
        config.validate().is_err()
    };
    // A DATA reply must fit the engine's frame bound.
    assert!(refused(|config| config.read.chunk = 256 * 1024));
    assert!(refused(|config| config.read.chunk = 0));
    // In-flight READs and control requests fit the engine's outstanding bound.
    assert!(refused(|config| config.read.inflight = 63));
    assert!(refused(|config| config.read.inflight = 0));
    // R2/R3: a full window of replies fits the receive window and the queue.
    assert!(refused(|config| config.read.inflight = 62));
    assert!(refused(|config| config.transport.window_size = 512 * 1024));
    assert!(refused(
        |config| config.transport.channel_buffer_messages = 16
    ));
    assert!(refused(|config| config.read.short_reads_per_request = 0));
    // 64 in flight after measurement needs a larger queue than 100 × 32 KiB.
    let mut wider = SftpCaptureConfig::prototype();
    wider.read.inflight = 60;
    wider.protocol.max_outstanding = 64;
    assert!(wider.validate().is_err());
    wider.transport.window_size = 4 * 1024 * 1024;
    wider.transport.channel_buffer_messages = 128;
    assert!(wider.validate().is_ok());
    // The D8 values.
    let read = SftpCaptureConfig::prototype().read;
    assert_eq!(
        (
            read.chunk,
            read.inflight,
            read.short_reads_per_request,
            read.short_reads_total
        ),
        (32 * 1024, 32, 4, 1024)
    );
    let transport = TransportLimits::PROTOTYPE;
    assert_eq!(
        SftpCaptureConfig::prototype().reply_window(),
        u64::from(transport.window_size).min(transport.channel_queue_bytes())
    );
}

#[test]
fn the_policy_only_narrows_a_capture_configuration() {
    use crate::workspace_browser::contract::{BrowserPolicy, PolicyEpoch};
    let policy = crate::workspace_browser::policy::Policy::resolve(&BrowserPolicy::proposed_v1(
        PolicyEpoch(1),
    ))
    .unwrap();
    let config = SftpCaptureConfig::from_policy(&policy).unwrap();
    let prototype = SftpCaptureConfig::prototype();
    assert!(config.protocol.max_packet <= prototype.protocol.max_packet);
    assert!(config.protocol.max_path <= prototype.protocol.max_path);
    assert!(config.transport.connect <= prototype.transport.connect);
    assert_eq!(config.read, prototype.read);
}

#[tokio::test]
async fn a_locator_the_codec_cannot_carry_is_refused_before_acquisition() {
    let content = pattern(1024);
    let mut narrow = config();
    narrow.protocol.max_path = 8;
    let fixture = Fixture::with(FileServer::new(&content), narrow, |_| {});
    let (outcome, _) = fixture.run(capture_limits()).await;
    assert_eq!(
        failure_of(&outcome),
        CaptureFailure::request(
            CaptureFailureCode::UnsupportedPath,
            RequestRefusal::PathTooLong
        )
    );
    assert_eq!(fixture.source.acquisitions.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_ftps_request_is_not_this_transport() {
    let fixture = Fixture::new(FileServer::new(&pattern(16)));
    let request = test_request(CaptureProtocol::Ftps, b"a.parquet", capture_limits(), None);
    assert_eq!(fixture.transport.protocol(), CaptureProtocol::Sftp);
    let stop = fixture.transport.new_stop_handle(request.id());
    let authority = crate::captured_copy::CaptureAuthority::new(
        &request,
        crate::captured_copy::tests_support::test_clock(),
        CountedAttempts::new(4),
    )
    .unwrap();
    let refused = fixture.transport.prepare(request, stop, authority).await;
    assert_eq!(
        refused.err(),
        Some(CaptureFailure::request(
            CaptureFailureCode::Protocol,
            RequestRefusal::Mismatch
        ))
    );
    assert_eq!(fixture.source.acquisitions.load(Ordering::SeqCst), 0);
}
