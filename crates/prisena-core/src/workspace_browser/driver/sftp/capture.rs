//! SFTP captured-copy transport (WP12b; ADR-0242 items 2 to 4, 7 and 8).
//!
//! `SftpCaptureTransport` implements the kernel's `CaptureTransport` over the
//! WP10a Driver's own parts: the russh transport and its pinned host-key
//! decision, the bounded engine and codec, cleanup tickets and quarantined
//! work. A capture is a separate finite Host operation, never a
//! `NamespaceWork`, and never shares a browsing connection (russh R2: one
//! busy channel stalls its whole connection).
//!
//! - `prepare` admits the request for SFTP and acquires the original
//!   Binding's vault-static material once; it does no network I/O. The
//!   material must carry the confirmed pin: a copy never performs first
//!   contact. Its bytes must stay below russh's rekey threshold
//!   (`REKEY_SAFE_BYTES`, R4) and its wall below `REKEY_SAFE_WALL`.
//! - `run` debits the capture's one connection attempt before DNS and TCP,
//!   makes one new connection with the pin, then: `limits@openssh.com` (when
//!   VERSION offers it) with the first `LSTAT`; `LSTAT` checked before `OPEN`
//!   (a symlink, directory or special file is never opened); `OPEN` for
//!   reading only and its `FSTAT` admitted; pipelined `READ`s attributed by
//!   request id, written by offset and hashed in offset order by the sink,
//!   with bounded re-requests of short replies and one `FSTAT` revalidation
//!   per `revalidation_bytes` boundary; `READ` at `size` must answer
//!   `SSH_FX_EOF`; the final `FSTAT` must match; `CLOSE` must answer `OK`;
//!   the final `LSTAT` must still report the same regular file.
//! - `finish` settles under cleanup tickets: collect every outstanding
//!   reply (their data is discarded), `CLOSE` a handle still open and await
//!   its `STATUS`, retire the channel EOF-first, disconnect and join. Nothing
//!   moves while no ticket is live; work that has not exited stays paid
//!   (`Quarantined`).
//!
//! Bounds while copying (ADR-0242 item 7, R2/R3): data `READ`s ask for at
//! most `ReadLimits::chunk` (narrowed by the capture's `max_write_bytes` and
//! the server's `max-read-length`); at most `ReadLimits::inflight` are in
//! flight; their reply bytes, with any control reply in flight, fit both
//! the SSH receive window and the russh channel queue; the requested bytes
//! in flight fit the transport's share of the paid memory; every request
//! lies below the sink's window; the out-of-order bytes the sink may then
//! hold, with their per-chunk charge, keep room for the request at the
//! contiguous end, so a re-request there can always be sent; and the
//! connection reads nothing past the outstanding replies' input credit plus
//! a control allowance.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use tokio::time::{Instant, sleep_until, timeout_at};

use crate::captured_copy::{
    CaptureAdmission, CaptureAuthority, CaptureCheck, CaptureChecks, CaptureCounters,
    CaptureDetail, CaptureEnd, CaptureFailure, CaptureFailureCode, CaptureLimits,
    CaptureObservation, CaptureOperation, CaptureProtocol, CaptureRequest, CaptureSettlement,
    CaptureSink, CaptureTransferred, CaptureTransport, LengthExpectation, ObservedKind,
    ObservedSize, PENDING_CHUNK_OVERHEAD_BYTES, RequestRefusal, SizeBasis,
};
use crate::connection_registry::sftp_access::SftpAcquisitionError;

use super::super::super::contract::{
    BindingRevision, CleanupAction, CleanupTicket, OperationId, StopReason, WorkCost,
};
use super::super::super::policy::Policy;
use super::super::super::wire::{BrowserModifiedTime, BrowserTimePrecision};
use super::account::{ExitWatch, OperationRemainder};
use super::credential::{self, SftpGrant, SftpMaterial};
use super::engine::{Engine, EngineError, HandleRef, Op, Reply, Retired};
use super::operation::{
    CLEANUP_MESSAGE_BYTES, CONTROL_INPUT_BYTES, HANDSHAKE_INPUT_BYTES, engine_failure, input_credit,
};
use super::transport::{
    ConnectRequest, REKEY_SAFE_BYTES, REKEY_SAFE_WALL, RusshTransport, SftpConnection,
    SftpTransport, Traffic, TransportLimits,
};
use super::trust::{HostKeyDecision, ObservedHostKey};
use super::wire::{self, Attrs, ProtocolLimits, ServerLimits};
use super::{SftpStop, instant_at};

impl<S: SftpCaptureSource, T: SftpTransport> SftpCaptureSource for Arc<super::DriverShared<S, T>> {
    async fn acquire(
        &self,
        binding: &BindingRevision,
    ) -> Result<SftpMaterial, SftpAcquisitionError> {
        SftpCaptureSource::acquire(&self.source, binding).await
    }

    fn report_host_key(
        &self,
        binding: &BindingRevision,
        observed: &ObservedHostKey,
        decision: HostKeyDecision,
    ) {
        SftpCaptureSource::report_host_key(&self.source, binding, observed, decision);
    }
}

impl<S: Send + Sync + 'static, T: SftpTransport> SftpTransport for Arc<super::DriverShared<S, T>> {
    type Connection = T::Connection;

    async fn connect(
        &self,
        request: ConnectRequest<'_>,
    ) -> Result<Self::Connection, super::transport::ConnectFailure> {
        self.transport.connect(request).await
    }
}

impl<S: super::SftpBindingSource + SftpCaptureSource, T: SftpTransport> super::SftpDriver<S, T> {
    #[cfg(test)]
    pub(crate) fn capture_available_permits(&self) -> usize {
        self.connections.available_permits()
    }

    /// Reuses the installed Driver and its original Binding pool; it creates
    /// a separate connection, without cloning or exposing any credential.
    pub(crate) fn capture_transport(
        &self,
        config: SftpCaptureConfig,
    ) -> Result<impl CaptureTransport, CaptureFailure> {
        SftpCaptureTransport::new(config, self.shared.clone(), self.shared.clone())
    }

    pub(crate) async fn capture_permit(
        &self,
        stop: &SftpStop,
        deadline: super::Tick,
    ) -> Result<tokio::sync::OwnedSemaphorePermit, CaptureFailure> {
        tokio::select! {
            _ = stop.stopped() => Err(CaptureFailure::stopped(stop.reason().unwrap_or(StopReason::Cancelled))),
            permit = timeout_at(instant_at(&*self.shared.clock, deadline), self.connections.clone().acquire_owned()) => {
                permit.map_err(|_| CaptureFailure::stopped(StopReason::Deadline))?
                    .map_err(|_| protocol("sftp.permit"))
            }
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// What a capture needs from the application (WP12f implements it over the
/// connection registry, the vault and the host-key observation store): the
/// original Binding's vault-static material, acquired once per capture, and
/// where key-exchange observations are reported. A capture reports exactly
/// as browsing does, so a changed key can be verified in Connections.
pub(crate) trait SftpCaptureSource: Send + Sync + 'static {
    /// Local, bounded acquisition (`begin_sftp_acquisition`, then `resolve`).
    /// No network I/O; a vault lock or absence is a typed refusal.
    fn acquire(
        &self,
        binding: &BindingRevision,
    ) -> impl Future<Output = Result<SftpMaterial, SftpAcquisitionError>> + Send;

    /// Every key-exchange observation and its decision. Called without locks
    /// held; must not block.
    fn report_host_key(
        &self,
        binding: &BindingRevision,
        observed: &ObservedHostKey,
        decision: HostKeyDecision,
    );
}

/// The SFTP read bounds of one capture (ADR-0242 item 7, research §8). These
/// are D8 proposals, adopted under the owner's 2026-10-31 delegation; WP-P
/// measurement may revise them (the in-flight count to 64).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ReadLimits {
    /// Bytes one data `READ` asks for. A capture narrows it to its
    /// `max_write_bytes` and to the server's `limits@openssh.com`
    /// `max-read-length`.
    pub chunk: u32,
    /// Data `READ`s in flight at once.
    pub inflight: u32,
    /// Re-requests of one `READ`'s remainder after short replies.
    pub short_reads_per_request: u32,
    /// Short replies one capture tolerates in all.
    pub short_reads_total: u64,
}

impl ReadLimits {
    pub(crate) const PROPOSED: Self = Self {
        chunk: 32 * 1024,
        inflight: 32,
        short_reads_per_request: 4,
        short_reads_total: 1024,
    };
}

/// Non-data requests that can be in flight beside the data `READ`s: one
/// periodic `FSTAT` while copying; two in the control phases, with no data.
const CONTROL_REQUESTS: u32 = 2;

/// Control replies one capture asks for besides its periodic revalidations:
/// `limits@openssh.com`, two `LSTAT`s, `OPEN`, two `FSTAT`s and `CLOSE`.
const CONTROL_REPLIES: u64 = 7;

/// What one control reply of a conforming server takes on the wire, SSH
/// framing included, for the static rekey-safety check: an ATTRS, HANDLE,
/// STATUS or limits reply is well under 1 KiB. A larger reply is still read
/// only within its request's input credit, and the connection's absolute
/// traffic bound stays `REKEY_SAFE_BYTES` whatever the server sends. A D8
/// proposal, adopted under the owner's 2026-10-31 delegation (ADR-0242);
/// WP-P measurement may revise it.
const CONTROL_REPLY_ALLOWANCE: u64 = 4 * 1024;

/// What one SSH packet adds around the message it carries, for the static
/// rekey-safety check of what the client writes: the packet and padding
/// lengths, the message type, a CHANNEL_DATA's channel number and data
/// length, at most one cipher block of padding and the largest MAC
/// (`hmac-sha2-512-etm`, 64 bytes) come to under 100 bytes. A D8 proposal,
/// adopted under the owner's 2026-10-31 delegation (ADR-0242); WP-P
/// measurement may revise it.
const SSH_PACKET_OVERHEAD: u64 = 128;

/// What the client may write while the connection is established: version
/// exchange, key exchange (an ML-KEM public key included), authentication
/// (a signature), channel and subsystem requests and INIT, about 6 KiB
/// against OpenSSH 10.3p1. A D8 proposal, adopted under the owner's
/// 2026-10-31 delegation (ADR-0242); WP-P measurement may revise it.
const HANDSHAKE_OUTPUT_BYTES: u64 = 64 * 1024;

/// Captures whose counters a transport keeps for diagnostics and the
/// harness; older ones are forgotten. A D8 proposal, adopted under the
/// owner's 2026-10-31 delegation (ADR-0242); WP-P measurement may revise it.
const REMEMBERED_CAPTURES: usize = 4;

/// One SFTP capture transport's configuration: the Driver's protocol and
/// transport bounds and the capture read bounds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SftpCaptureConfig {
    pub protocol: ProtocolLimits,
    pub transport: TransportLimits,
    pub read: ReadLimits,
}

fn incoherent() -> CaptureFailure {
    CaptureFailure::request(CaptureFailureCode::Protocol, RequestRefusal::Limits)
}

/// A DATA reply's bytes for `length` data bytes.
fn data_reply_bytes(length: u64) -> u64 {
    length.saturating_add(wire::DATA_FRAME_OVERHEAD)
}

/// Input credit for one data `READ`'s reply: the frame plus an eighth for SSH
/// framing (CHANNEL_DATA headers, padding and MAC when the server splits it
/// into small packets), as the browse operation's `input_credit`.
fn data_credit(length: u64) -> u64 {
    let reply = data_reply_bytes(length);
    reply.saturating_add(reply / 8)
}

/// What one out-of-order chunk of `length` bytes costs the sink's reorder
/// budget.
fn charge(length: u64) -> u64 {
    length.saturating_add(PENDING_CHUNK_OVERHEAD_BYTES)
}

impl SftpCaptureConfig {
    pub(crate) fn prototype() -> Self {
        Self {
            protocol: ProtocolLimits::PROTOTYPE,
            transport: TransportLimits::PROTOTYPE,
            read: ReadLimits::PROPOSED,
        }
    }

    /// The Driver's bounds narrowed by the Browser policy, as
    /// `SftpDriverConfig::from_policy` narrows them; never widened.
    pub(crate) fn from_policy(policy: &Policy) -> Result<Self, CaptureFailure> {
        let mut config = Self::prototype();
        config.protocol = config
            .protocol
            .within(&policy.protocol)
            .map_err(|_| incoherent())?;
        config.protocol.max_path = config
            .protocol
            .max_path
            .min(u32::try_from(policy.locators.locator_bytes).unwrap_or(u32::MAX));
        config.transport.connect = config.transport.connect.min(policy.slice.connect);
        config.validate()?;
        Ok(config)
    }

    /// The largest reply a control request (LSTAT, OPEN, FSTAT, CLOSE,
    /// EXTENDED) may receive.
    fn control_reply_bytes(&self) -> u64 {
        u64::from(self.protocol.max_packet) + 4
    }

    /// Reply bytes in flight must fit both the SSH receive window and the
    /// russh channel queue (R2/R3).
    pub(crate) fn reply_window(&self) -> u64 {
        u64::from(self.transport.window_size).min(self.transport.channel_queue_bytes())
    }

    /// Internal coherence: a DATA reply of one chunk fits the engine's frame
    /// bound; the in-flight READs and the control requests fit the engine's
    /// outstanding bound; and a full in-flight window of DATA replies with
    /// one control reply fits the receive window and the channel queue.
    pub(crate) fn validate(&self) -> Result<(), CaptureFailure> {
        self.protocol.validate().map_err(|_| incoherent())?;
        let read = &self.read;
        let chunk = u64::from(read.chunk);
        let coherent = read.chunk >= 1
            && data_reply_bytes(chunk) - 4 <= u64::from(self.protocol.max_packet)
            && read.inflight >= 1
            && read
                .inflight
                .checked_add(CONTROL_REQUESTS)
                .is_some_and(|requests| requests <= self.protocol.max_outstanding)
            && u64::from(read.inflight)
                .saturating_mul(data_reply_bytes(chunk))
                .saturating_add(self.control_reply_bytes())
                <= self.reply_window()
            && read.short_reads_per_request >= 1;
        if coherent { Ok(()) } else { Err(incoherent()) }
    }

    /// The largest data `READ` frame the client writes: length, type, id,
    /// the handle string (at most `max_handle` bytes), offset and length.
    fn read_request_bytes(&self) -> u64 {
        4 + 1 + 4 + 4 + u64::from(self.protocol.max_handle) + 8 + 4
    }

    /// The largest control request frame the client writes: a path (at most
    /// `max_path`), a handle or the extension name, plus OPEN's flags and
    /// empty attributes.
    fn control_request_bytes(&self) -> u64 {
        let argument = u64::from(self.protocol.max_path)
            .max(u64::from(self.protocol.max_handle))
            .max(wire::LIMITS_EXTENSION.len() as u64);
        4 + 1 + 4 + 4 + argument + 4 + 4
    }

    /// The traffic, read and written together, that a capture of `bytes`
    /// with `chunk`-sized READs needs from a conforming server.
    ///
    /// - Read: the handshake allowance; every DATA reply with its framing
    ///   credit, re-requests included; the control replies and periodic
    ///   revalidations; the control allowance.
    /// - Written: the handshake allowance; every data and control request
    ///   frame (handles at their upper bound) in its own SSH packet; the
    ///   WINDOW_ADJUSTs russh sends (one per half receive window read) and
    ///   the keepalives of the whole wall.
    /// - The cleanup allowance.
    ///
    /// It must stay below `REKEY_SAFE_BYTES`: russh starts a re-exchange
    /// after 1 GiB read or 1 GiB written (R4), and a legitimate copy is never
    /// cut by the connection's traffic bound.
    fn required_traffic(&self, limits: &CaptureLimits, chunk: u64, bytes: u64) -> u64 {
        let reads = bytes
            .div_ceil(chunk.max(1))
            .saturating_add(1)
            .saturating_add(self.read.short_reads_total);
        let data = bytes.saturating_add(reads.saturating_mul(wire::DATA_FRAME_OVERHEAD));
        let controls = CONTROL_REPLIES.saturating_add(bytes / limits.revalidation_bytes.max(1));
        let read = limits
            .handshake_input_bytes
            .min(HANDSHAKE_INPUT_BYTES)
            .saturating_add(data.saturating_add(data / 8))
            .saturating_add(controls.saturating_mul(CONTROL_REPLY_ALLOWANCE))
            .saturating_add(CONTROL_INPUT_BYTES);
        let window_adjusts = read / (u64::from(self.transport.window_size) / 2).max(1) + 1;
        let keepalives = limits.wall.as_secs() / self.transport.keepalive.as_secs().max(1) + 1;
        let written = HANDSHAKE_OUTPUT_BYTES
            .saturating_add(
                reads.saturating_mul(
                    self.read_request_bytes()
                        .saturating_add(SSH_PACKET_OVERHEAD),
                ),
            )
            .saturating_add(
                controls.saturating_mul(
                    self.control_request_bytes()
                        .saturating_add(SSH_PACKET_OVERHEAD),
                ),
            )
            .saturating_add(
                window_adjusts
                    .saturating_add(keepalives)
                    .saturating_mul(SSH_PACKET_OVERHEAD),
            );
        read.saturating_add(written)
            .saturating_add(limits.cleanup.bytes)
    }
}

/// Requests one capture sent, by kind.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct RequestCounts {
    pub limits: u64,
    pub lstat: u64,
    pub open: u64,
    pub fstat: u64,
    pub read: u64,
    pub read_at_size: u64,
    pub close: u64,
}

/// Counters of one capture, for diagnostics, tests and the container
/// harness; never a payment and never published.
#[derive(Clone, Debug, Default)]
pub(crate) struct CaptureStats {
    pub host_key: Option<HostKeyDecision>,
    pub connected: bool,
    pub server_limits: Option<ServerLimits>,
    /// The data `READ` length the capture used.
    pub chunk: u64,
    pub requests: RequestCounts,
    pub max_inflight_reads: usize,
    /// Largest DATA reply bytes in flight together (R2/R3).
    pub max_inflight_reply_bytes: u64,
    /// Largest data bytes requested and not yet answered.
    pub max_inflight_bytes: u64,
    /// Largest reorder charge the sink could have reached: out-of-order
    /// chunks it held plus every READ in flight arriving out of order.
    pub max_reorder_charge: u64,
    /// Largest distance from the contiguous end to a requested byte's end:
    /// never past the sink's window (`reorder_bytes`).
    pub max_window_lead: u64,
    pub short_reads: u64,
    pub revalidations: u64,
    pub completed: Option<bool>,
    pub stopped_with_inflight: usize,
    pub late_replies: u64,
    pub abandoned_requests: usize,
    pub close_sent: bool,
    pub close_status: Option<u32>,
    pub cleanup_refused: Vec<CleanupAction>,
    pub cleanup_short: Vec<CleanupAction>,
    pub retired: Option<Retired>,
    pub disconnect_sent: bool,
    pub transport_exited: Option<bool>,
    /// Network bytes the connection read in all.
    pub source_bytes: u64,
}

struct CaptureShared<S, T> {
    config: SftpCaptureConfig,
    source: S,
    transport: T,
    stats: Mutex<VecDeque<(OperationId, Arc<Mutex<CaptureStats>>)>>,
}

/// The SFTP `CaptureTransport` (WP12b). The caller (WP12f) holds each
/// capture's concurrency reservation and the Binding's operation permit; this
/// transport never acquires them.
pub(crate) struct SftpCaptureTransport<S, T = RusshTransport> {
    shared: Arc<CaptureShared<S, T>>,
}

impl<S: SftpCaptureSource, T: SftpTransport> SftpCaptureTransport<S, T> {
    pub(crate) fn new(
        config: SftpCaptureConfig,
        source: S,
        transport: T,
    ) -> Result<Self, CaptureFailure> {
        config.validate()?;
        Ok(Self {
            shared: Arc::new(CaptureShared {
                config,
                source,
                transport,
                stats: Mutex::new(VecDeque::new()),
            }),
        })
    }

    pub(crate) fn config(&self) -> &SftpCaptureConfig {
        &self.shared.config
    }

    /// The counters of a recent capture (the last few prepared ones).
    pub(crate) fn stats(&self, capture: OperationId) -> Option<CaptureStats> {
        lock(&self.shared.stats)
            .iter()
            .find(|(id, _)| *id == capture)
            .map(|(_, stats)| lock(stats).clone())
    }

    fn remember(&self, capture: OperationId) -> Arc<Mutex<CaptureStats>> {
        let stats = Arc::new(Mutex::new(CaptureStats::default()));
        let mut remembered = lock(&self.shared.stats);
        remembered.retain(|(id, _)| *id != capture);
        if remembered.len() >= REMEMBERED_CAPTURES {
            remembered.pop_front();
        }
        remembered.push_back((capture, Arc::clone(&stats)));
        stats
    }

    /// Local admission of a request for SFTP, before any acquisition: the
    /// protocol, a wall that ends before russh's one-hour rekey, a locator
    /// the codec encodes, and input that stays below the rekey threshold.
    /// Returns the data READ length.
    fn admit(&self, request: &CaptureRequest) -> Result<u64, CaptureFailure> {
        if request.protocol() != CaptureProtocol::Sftp {
            return Err(CaptureFailure::request(
                CaptureFailureCode::Protocol,
                RequestRefusal::Mismatch,
            ));
        }
        let limits = request.limits();
        limits.validate()?;
        let config = &self.shared.config;
        if limits.wall > REKEY_SAFE_WALL {
            return Err(incoherent());
        }
        if request.target().locator().len() > config.protocol.max_path as usize {
            return Err(CaptureFailure::request(
                CaptureFailureCode::UnsupportedPath,
                RequestRefusal::PathTooLong,
            ));
        }
        let chunk = u64::from(config.read.chunk).min(limits.max_write_bytes);
        // One copy's traffic, read and written, stays below russh's rekey
        // threshold (R4), with every frame and allowance.
        if limits.max_bytes >= REKEY_SAFE_BYTES
            || config.required_traffic(limits, chunk, limits.max_bytes) > REKEY_SAFE_BYTES
        {
            return Err(incoherent());
        }
        Ok(chunk)
    }
}

fn stopped_with(stop: &SftpStop) -> CaptureFailure {
    CaptureFailure::stopped(stop.reason().unwrap_or(StopReason::Cancelled))
}

impl<S: SftpCaptureSource, T: SftpTransport> CaptureTransport for SftpCaptureTransport<S, T> {
    type Stop = SftpStop;
    type Capture = SftpCapture<S, T>;

    fn protocol(&self) -> CaptureProtocol {
        CaptureProtocol::Sftp
    }

    fn new_stop_handle(&self, _capture: OperationId) -> SftpStop {
        SftpStop::new()
    }

    async fn prepare(
        &self,
        request: CaptureRequest,
        stop: SftpStop,
        authority: Arc<CaptureAuthority>,
    ) -> Result<SftpCapture<S, T>, CaptureFailure> {
        if stop.is_stopped() {
            return Err(stopped_with(&stop));
        }
        let chunk = self.admit(&request)?;
        // The vault read is local and awaited to completion, never dropped
        // half-way: a refusal then holds nothing.
        let material = self
            .shared
            .source
            .acquire(request.binding())
            .await
            .map_err(CaptureFailure::from_sftp_acquisition)?;
        // Material the Driver cannot use is unusable vault material.
        let grant = credential::admit(material, request.binding()).map_err(|_| {
            CaptureFailure::transport(
                CaptureFailureCode::CredentialUnavailable,
                "sftp.admit",
                None,
            )
        })?;
        if grant.pin.is_none() {
            // Never first contact: the grant (and its secret) drops here.
            return Err(CaptureFailure::transport(
                CaptureFailureCode::TrustChanged,
                "sftp.pin",
                None,
            ));
        }
        if stop.is_stopped() {
            return Err(stopped_with(&stop));
        }
        let stats = self.remember(request.id());
        lock(&stats).chunk = chunk;
        Ok(SftpCapture {
            locator: request.target().locator().to_vec(),
            shared: Arc::clone(&self.shared),
            request,
            stop,
            authority,
            chunk,
            grant: Some(grant),
            connection: None,
            engine: None,
            pending_work: Vec::new(),
            handle: None,
            outstanding: HashMap::new(),
            outstanding_credit: 0,
            network_accounted: 0,
            cost: WorkCost::default(),
            counters: CaptureCounters::default(),
            cleanup_failed: false,
            stats,
        })
    }
}

/// What a request in flight was for. A reply is handled by what it answers,
/// whatever order replies arrive in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Pending {
    Limits,
    Lstat,
    Open,
    Fstat,
    Data(Slot),
    ReadAtSize { offset: u64, length: u32 },
    Close,
}

/// One data READ: its offset and length, and how many short replies came
/// before it for the same range.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Slot {
    offset: u64,
    length: u32,
    attempt: u32,
}

struct Outstanding {
    pending: Pending,
    /// Input reserved for its reply.
    credit: u64,
}

type PipeOf<T> = <<T as SftpTransport>::Connection as SftpConnection>::Pipe;

/// One prepared SFTP capture (`CaptureOperation`).
pub(crate) struct SftpCapture<S, T: SftpTransport> {
    shared: Arc<CaptureShared<S, T>>,
    request: CaptureRequest,
    locator: Vec<u8>,
    stop: SftpStop,
    authority: Arc<CaptureAuthority>,
    /// The data READ length (narrowed by the server's limits).
    chunk: u64,
    /// The acquired material, until `connect` has used it.
    grant: Option<SftpGrant>,
    connection: Option<T::Connection>,
    engine: Option<Engine<PipeOf<T>>>,
    /// Work a failed connect left running; joined by `finish`.
    pending_work: Vec<ExitWatch>,
    handle: Option<HandleRef>,
    outstanding: HashMap<u32, Outstanding>,
    outstanding_credit: u64,
    network_accounted: u64,
    cost: WorkCost,
    counters: CaptureCounters,
    cleanup_failed: bool,
    stats: Arc<Mutex<CaptureStats>>,
}

fn transport_failure(code: CaptureFailureCode, step: &'static str) -> CaptureFailure {
    CaptureFailure::transport(code, step, None)
}

fn protocol(step: &'static str) -> CaptureFailure {
    transport_failure(CaptureFailureCode::Protocol, step)
}

/// A STATUS answering a request before the transfer began (the first
/// `LSTAT`, `OPEN`, the admission `FSTAT`). OpenSSH folds ENOENT, ENOTDIR and
/// ELOOP into NO_SUCH_FILE: missing or not accessible, never told apart.
fn status_before(code: u32, step: &'static str) -> CaptureFailure {
    let failure = match code {
        wire::FX_NO_SUCH_FILE | wire::FX_FAILURE => CaptureFailureCode::SourceUnavailable,
        wire::FX_PERMISSION_DENIED => CaptureFailureCode::SourceAccessDenied,
        wire::FX_NO_CONNECTION | wire::FX_CONNECTION_LOST => {
            CaptureFailureCode::EndpointUnavailable
        }
        _ => CaptureFailureCode::Protocol,
    };
    CaptureFailure::transport(failure, step, Some(code))
}

/// A STATUS answering a check after the transfer began (a periodic or final
/// `FSTAT`, the final `LSTAT`): the file changed or is gone.
fn status_after(code: u32, step: &'static str) -> CaptureFailure {
    let failure = match code {
        wire::FX_NO_SUCH_FILE | wire::FX_FAILURE | wire::FX_PERMISSION_DENIED => {
            CaptureFailureCode::SourceChanged
        }
        wire::FX_NO_CONNECTION | wire::FX_CONNECTION_LOST => {
            CaptureFailureCode::EndpointUnavailable
        }
        _ => CaptureFailureCode::Protocol,
    };
    CaptureFailure::transport(failure, step, Some(code))
}

/// A STATUS answering a data `READ`: EOF before `size` means the file became
/// shorter; an error leaves bytes missing.
fn status_read(code: u32, step: &'static str) -> CaptureFailure {
    let failure = match code {
        wire::FX_EOF => CaptureFailureCode::SourceChanged,
        wire::FX_NO_CONNECTION | wire::FX_CONNECTION_LOST => {
            CaptureFailureCode::EndpointUnavailable
        }
        wire::FX_FAILURE | wire::FX_PERMISSION_DENIED | wire::FX_NO_SUCH_FILE => {
            CaptureFailureCode::Incomplete
        }
        _ => CaptureFailureCode::Protocol,
    };
    CaptureFailure::transport(failure, step, Some(code))
}

/// Attributes exactly as reported: an absent size or mtime stays absent (the
/// kernel refuses it), v3 mtimes are whole seconds, and SFTP v3 has no
/// object identity.
fn observation(attrs: &Attrs) -> CaptureObservation {
    CaptureObservation {
        kind: match attrs.permissions.map(|mode| mode & wire::S_IFMT) {
            Some(wire::S_IFREG) => ObservedKind::RegularFile,
            Some(wire::S_IFDIR) => ObservedKind::Directory,
            Some(wire::S_IFLNK) => ObservedKind::Symlink,
            Some(_) => ObservedKind::Other,
            None => ObservedKind::Unknown,
        },
        size: attrs.size.map(|bytes| ObservedSize {
            bytes,
            basis: SizeBasis::Exact,
        }),
        modified: attrs.mtime.map(|seconds| BrowserModifiedTime {
            unix_seconds: i64::from(seconds),
            nanoseconds: 0,
            precision: BrowserTimePrecision::Seconds,
        }),
        unique: None,
    }
}

/// The data plan of one copy: what is requested, in flight, waiting to be
/// re-requested and held out of order by the sink.
struct Plan {
    size: u64,
    chunk: u64,
    /// The first byte never requested.
    next: u64,
    /// Remainders of short replies, by offset.
    retries: BTreeMap<u64, Slot>,
    /// Data READs in flight, by offset (requests never overlap).
    inflight: BTreeMap<u64, Slot>,
    inflight_bytes: u64,
    inflight_charge: u64,
    inflight_reply_bytes: u64,
    /// Chunks written out of order and not yet contiguous: the sink's waiting
    /// chunks, by offset and length.
    received: BTreeMap<u64, u64>,
    received_charge: u64,
    interval: u64,
    /// The next interior boundary whose revalidation is not yet sent.
    next_boundary: u64,
    /// A periodic FSTAT is in flight.
    revalidating: bool,
    short_reads: u64,
}

impl Plan {
    fn new(size: u64, chunk: u64, interval: u64) -> Self {
        Self {
            size,
            chunk,
            next: 0,
            retries: BTreeMap::new(),
            inflight: BTreeMap::new(),
            inflight_bytes: 0,
            inflight_charge: 0,
            inflight_reply_bytes: 0,
            received: BTreeMap::new(),
            received_charge: 0,
            interval,
            next_boundary: interval,
            revalidating: false,
            short_reads: 0,
        }
    }

    /// Every byte accepted, nothing in flight or waiting, and every interior
    /// boundary revalidated.
    fn done(&self, contiguous: u64) -> bool {
        contiguous == self.size
            && self.inflight.is_empty()
            && self.retries.is_empty()
            && !self.revalidating
            && self.next_boundary >= self.size
    }

    /// The next READ to send: the lowest remainder first (the most urgent),
    /// then the next new range. `true` marks a new range.
    fn candidate(&self) -> Option<(Slot, bool)> {
        if let Some(slot) = self.retries.values().next() {
            return Some((*slot, false));
        }
        (self.next < self.size).then(|| {
            let length = self.chunk.min(self.size - self.next);
            (
                Slot {
                    offset: self.next,
                    length: u32::try_from(length).unwrap_or(u32::MAX),
                    attempt: 0,
                },
                true,
            )
        })
    }

    fn issued(&mut self, slot: Slot, fresh: bool) {
        let length = u64::from(slot.length);
        if fresh {
            self.next = self.next.saturating_add(length);
        } else {
            self.retries.remove(&slot.offset);
        }
        self.inflight.insert(slot.offset, slot);
        self.inflight_bytes += length;
        self.inflight_charge += charge(length);
        self.inflight_reply_bytes += data_reply_bytes(length);
    }

    fn answered(&mut self, slot: Slot) {
        if self.inflight.remove(&slot.offset).is_some() {
            let length = u64::from(slot.length);
            self.inflight_bytes -= length;
            self.inflight_charge -= charge(length);
            self.inflight_reply_bytes -= data_reply_bytes(length);
        }
    }

    /// Mirrors the sink after a write at `offset`: chunks before its new
    /// contiguous end were committed, later ones wait.
    fn written(&mut self, offset: u64, length: u64, contiguous: u64) {
        self.received.insert(offset, length);
        self.received_charge += charge(length);
        while let Some(entry) = self.received.first_entry() {
            if *entry.key() >= contiguous {
                break;
            }
            let length = entry.remove();
            self.received_charge -= charge(length);
        }
    }

    /// The reorder charge every READ in flight could add, but the one at the
    /// contiguous end, which the sink commits without holding.
    fn deferrable_charge(&self, contiguous: u64) -> u64 {
        let urgent = self
            .inflight
            .get(&contiguous)
            .map_or(0, |slot| charge(u64::from(slot.length)));
        self.received_charge + self.inflight_charge - urgent
    }
}

impl<S: SftpCaptureSource, T: SftpTransport> SftpCapture<S, T> {
    fn stats(&self) -> MutexGuard<'_, CaptureStats> {
        lock(&self.stats)
    }

    fn stopped(&self) -> CaptureFailure {
        stopped_with(&self.stop)
    }

    fn check_stop(&self) -> Result<(), CaptureFailure> {
        if self.stop.is_stopped() {
            Err(self.stopped())
        } else {
            Ok(())
        }
    }

    /// The capture's wall: every network wait of `run` ends by it.
    fn wall(&self) -> Instant {
        instant_at(self.authority.clock(), self.authority.deadline())
    }

    fn limits(&self) -> &CaptureLimits {
        self.request.limits()
    }

    fn control_credit(&self) -> u64 {
        input_credit(&self.shared.config.protocol)
    }

    fn deadline_failure(step: &'static str) -> CaptureFailure {
        transport_failure(CaptureFailureCode::Deadline, step)
    }

    /// An engine error as a capture failure; a channel that ended because of
    /// a transport fault (input past its allowance, a refused rekey) reports
    /// that fault, and a stop reports the stop.
    fn engine_error(&self, error: &EngineError, step: &'static str) -> CaptureFailure {
        if self.stop.is_stopped() {
            return self.stopped();
        }
        let fault = self
            .connection
            .as_ref()
            .and_then(|connection| connection.fault());
        CaptureFailure::from_browser(&engine_failure(error, fault), step)
    }

    /// Before any read can need it: the connection may read what it has
    /// read, every outstanding reply's credit (plus `extra` for a request
    /// about to be sent) and the control allowance, never past the rekey
    /// threshold.
    fn grant_input(&self, extra: u64) {
        if let Some(connection) = &self.connection {
            let limit = connection
                .source_bytes()
                .saturating_add(self.outstanding_credit)
                .saturating_add(extra)
                .saturating_add(CONTROL_INPUT_BYTES)
                .min(REKEY_SAFE_BYTES);
            connection.set_input_limit(limit);
        }
    }

    /// Charges what the connection read since the last account to the
    /// capture's source bytes (and late bytes in cleanup).
    fn account_received(&mut self, received: u64, late: bool) -> u64 {
        let bytes = received.saturating_sub(self.network_accounted);
        self.network_accounted = self.network_accounted.max(received);
        self.cost.source_bytes = self.cost.source_bytes.saturating_add(bytes);
        if late {
            self.cost.late_bytes = self.cost.late_bytes.saturating_add(bytes);
        }
        bytes
    }

    fn received_now(&self) -> u64 {
        self.connection
            .as_ref()
            .map_or(self.network_accounted, |connection| {
                connection.source_bytes()
            })
    }

    /// Connect (DNS, TCP, the SSH handshake with the pinned host key,
    /// authentication), open one SFTP channel and run INIT/VERSION, within
    /// the connect budget and the handshake input allowance.
    async fn establish(&mut self) -> Result<(), CaptureFailure> {
        let shared = Arc::clone(&self.shared);
        let wall = self.wall();
        let connect_by =
            (Instant::now() + self.limits().connect.min(shared.config.transport.connect)).min(wall);
        let input_limit = self
            .limits()
            .handshake_input_bytes
            .min(HANDSHAKE_INPUT_BYTES);
        self.cost.logical_requests += 1;
        self.cost.physical_attempts += 1;
        let Some(grant) = self.grant.as_ref() else {
            return Err(protocol("sftp.grant"));
        };
        let result = shared
            .transport
            .connect(ConnectRequest {
                grant,
                limits: &shared.config.transport,
                deadline: wall,
                connect_deadline: connect_by,
                stop: &self.stop,
                input_limit,
            })
            .await;
        // The secret was needed only to authenticate: it is dropped (and
        // zeroized) now, whatever the outcome.
        self.grant = None;
        let binding = self.request.binding().clone();
        match result {
            Ok(mut connection) => {
                if let Some(observed) = connection.observed_host_key() {
                    shared
                        .source
                        .report_host_key(&binding, observed, HostKeyDecision::Matched);
                }
                self.stats().host_key = Some(HostKeyDecision::Matched);
                self.cost.authentications = 1;
                let protocol_limits = shared.config.protocol;
                let opened = tokio::select! {
                    biased;
                    () = self.stop.stopped() => Err(stopped_with(&self.stop)),
                    () = sleep_until(connect_by) => Err(if Instant::now() >= wall {
                        Self::deadline_failure("sftp.channel")
                    } else {
                        transport_failure(CaptureFailureCode::EndpointUnavailable, "sftp.channel")
                    }),
                    opened = open_channel(&mut connection, protocol_limits, connect_by) => opened,
                };
                // Read and written together, the connection never reaches
                // russh's rekey thresholds: a write or read past this ends
                // it (R4).
                connection.set_traffic_limit(REKEY_SAFE_BYTES);
                self.connection = Some(connection);
                let received = self.received_now();
                self.account_received(received, false);
                let engine = opened?;
                self.engine = Some(engine);
                self.stats().connected = true;
                // From now on the connection may read only what outstanding
                // replies and control traffic need.
                self.grant_input(0);
                Ok(())
            }
            Err(failure) => {
                if let Some((observed, decision)) = &failure.host_key {
                    shared.source.report_host_key(&binding, observed, *decision);
                    self.stats().host_key = Some(*decision);
                }
                if failure.authentication_attempted {
                    self.cost.authentications = 1;
                }
                self.cost.source_bytes =
                    self.cost.source_bytes.saturating_add(failure.source_bytes);
                self.pending_work.extend(failure.pending);
                if self.stop.is_stopped() {
                    return Err(self.stopped());
                }
                Err(CaptureFailure::from_browser(
                    &failure.failure,
                    "sftp.connect",
                ))
            }
        }
    }

    /// Send one request under its input credit (granted before it is sent).
    /// Sends are bounded by the wall and never raced with a stop: a half-sent
    /// frame would poison the channel.
    async fn dispatch(&mut self, pending: Pending) -> Result<u32, CaptureFailure> {
        // Nothing new is sent after a stop or the wall. A send already begun
        // keeps its request: it is answered and collected in cleanup.
        self.check_stop()?;
        if Instant::now() >= self.wall() {
            return Err(Self::deadline_failure("sftp.send"));
        }
        let credit = match pending {
            Pending::Data(slot) => data_credit(u64::from(slot.length)),
            Pending::ReadAtSize { length, .. } => data_credit(u64::from(length)),
            _ => self.control_credit(),
        };
        let deadline = self.wall();
        self.grant_input(credit);
        let handle = self.handle;
        let Self {
            engine, locator, ..
        } = &mut *self;
        let Some(engine) = engine.as_mut() else {
            return Err(protocol("sftp.engine"));
        };
        let file = || handle.ok_or_else(|| protocol("sftp.handle"));
        let sent = match pending {
            Pending::Limits => engine.extended(wire::LIMITS_EXTENSION, deadline).await,
            Pending::Lstat => {
                engine
                    .send(Op::Lstat, None, Some(locator.as_slice()), deadline)
                    .await
            }
            Pending::Open => engine.open_for_reading(locator, deadline).await,
            Pending::Fstat => engine.fstat(file()?, deadline).await,
            Pending::Data(slot) => {
                engine
                    .read(file()?, slot.offset, slot.length, deadline)
                    .await
            }
            Pending::ReadAtSize { offset, length } => {
                engine.read(file()?, offset, length, deadline).await
            }
            Pending::Close => engine.close(file()?, deadline).await,
        };
        if pending == Pending::Close && !matches!(sent, Err(EngineError::HandleBusy { .. })) {
            // The engine retired the incarnation before sending.
            self.handle = None;
        }
        match sent {
            Ok(id) => {
                self.outstanding.insert(id, Outstanding { pending, credit });
                self.outstanding_credit += credit;
                self.cost.logical_requests += 1;
                self.cost.physical_attempts += 1;
                self.counters.requests += 1;
                let mut stats = self.stats();
                let counts = &mut stats.requests;
                match pending {
                    Pending::Limits => counts.limits += 1,
                    Pending::Lstat => counts.lstat += 1,
                    Pending::Open => counts.open += 1,
                    Pending::Fstat => counts.fstat += 1,
                    Pending::Data(_) => counts.read += 1,
                    Pending::ReadAtSize { .. } => counts.read_at_size += 1,
                    Pending::Close => {
                        counts.close += 1;
                        stats.close_sent = true;
                    }
                }
                Ok(id)
            }
            Err(error) => {
                self.grant_input(0);
                Err(self.engine_error(&error, "sftp.send"))
            }
        }
    }

    /// Await the next reply, raced only with a stop and the wall
    /// (`next_reply` is cancel-safe). Its request's credit is spent.
    async fn next_reply(&mut self) -> Result<(Pending, Reply), CaptureFailure> {
        let wall = self.wall();
        let Self { engine, stop, .. } = &mut *self;
        let Some(engine) = engine.as_mut() else {
            return Err(protocol("sftp.engine"));
        };
        let reply = tokio::select! {
            biased;
            () = stop.stopped() => return Err(stopped_with(stop)),
            () = sleep_until(wall) => return Err(Self::deadline_failure("sftp.reply")),
            reply = engine.next_reply() => reply,
        };
        let reply = reply.map_err(|error| self.engine_error(&error, "sftp.reply"))?;
        let Some(outstanding) = self.outstanding.remove(&reply.id) else {
            return Err(protocol("sftp.reply"));
        };
        self.outstanding_credit -= outstanding.credit;
        let received = self.received_now();
        self.account_received(received, false);
        self.cost.decoded_bytes = self
            .cost
            .decoded_bytes
            .saturating_add(reply.payload.len() as u64);
        self.grant_input(0);
        Ok((outstanding.pending, reply))
    }

    fn read_status(&self, reply: &Reply, step: &'static str) -> Result<u32, CaptureFailure> {
        wire::read_status(&reply.payload, &self.shared.config.protocol)
            .map(|status| status.code)
            .map_err(|_| protocol(step))
    }

    /// An ATTRS reply as an observation; a STATUS is mapped by `status`.
    fn observed(
        &self,
        reply: &Reply,
        step: &'static str,
        status: fn(u32, &'static str) -> CaptureFailure,
    ) -> Result<CaptureObservation, CaptureFailure> {
        match reply.kind {
            wire::FXP_ATTRS => wire::read_attrs_reply(&reply.payload, &self.shared.config.protocol)
                .map(|attrs| observation(&attrs))
                .map_err(|_| protocol(step)),
            wire::FXP_STATUS => Err(status(self.read_status(reply, step)?, step)),
            _ => Err(protocol(step)),
        }
    }

    /// `limits@openssh.com` (when VERSION offers it) with the first `LSTAT`,
    /// in one round trip. A server limit narrows the data READ length; a
    /// refusal of the extension leaves the configured bounds.
    async fn negotiate_and_observe_name(&mut self) -> Result<CaptureObservation, CaptureFailure> {
        let offered = self
            .engine
            .as_ref()
            .is_some_and(|engine| engine.has_extension(wire::LIMITS_EXTENSION));
        let mut expected = 1;
        if offered {
            self.dispatch(Pending::Limits).await?;
            expected += 1;
        }
        self.dispatch(Pending::Lstat).await?;
        let mut name = None;
        for _ in 0..expected {
            let (pending, reply) = self.next_reply().await?;
            match pending {
                Pending::Limits => match reply.kind {
                    wire::FXP_EXTENDED_REPLY => {
                        let limits = wire::read_server_limits(&reply.payload)
                            .map_err(|_| protocol("sftp.limits"))?;
                        if limits.max_read_length > 0 {
                            self.chunk = self.chunk.min(limits.max_read_length);
                        }
                        let mut stats = self.stats();
                        stats.server_limits = Some(limits);
                        stats.chunk = self.chunk;
                    }
                    wire::FXP_STATUS => {
                        self.read_status(&reply, "sftp.limits")?;
                    }
                    _ => return Err(protocol("sftp.limits")),
                },
                Pending::Lstat => {
                    name = Some(self.observed(&reply, "sftp.lstat", status_before)?);
                }
                _ => return Err(protocol("sftp.lstat")),
            }
        }
        name.ok_or_else(|| protocol("sftp.lstat"))
    }

    /// With the actual size and the negotiated READ length, the copy's
    /// traffic, read and written, must still stay below the rekey threshold
    /// (R4): refused before OPEN, so before any data READ.
    fn admit_traffic(&self, size: u64) -> Result<(), CaptureFailure> {
        let required = self
            .shared
            .config
            .required_traffic(self.limits(), self.chunk, size);
        if required > REKEY_SAFE_BYTES {
            return Err(protocol("sftp.limits"));
        }
        Ok(())
    }

    async fn open(&mut self) -> Result<(), CaptureFailure> {
        self.dispatch(Pending::Open).await?;
        let (pending, reply) = self.next_reply().await?;
        if pending != Pending::Open {
            return Err(protocol("sftp.open"));
        }
        match reply.kind {
            wire::FXP_HANDLE => {
                let adopted = match self.engine.as_mut() {
                    Some(engine) => engine.adopt_handle(&reply.payload),
                    None => return Err(protocol("sftp.engine")),
                };
                let handle = adopted.map_err(|error| self.engine_error(&error, "sftp.open"))?;
                self.handle = Some(handle);
                Ok(())
            }
            wire::FXP_STATUS => Err(status_before(
                self.read_status(&reply, "sftp.open")?,
                "sftp.open",
            )),
            _ => Err(protocol("sftp.open")),
        }
    }

    /// The handle's `FSTAT` before any data byte.
    async fn observe_handle(&mut self) -> Result<CaptureObservation, CaptureFailure> {
        self.dispatch(Pending::Fstat).await?;
        let (pending, reply) = self.next_reply().await?;
        if pending != Pending::Fstat {
            return Err(protocol("sftp.fstat"));
        }
        self.observed(&reply, "sftp.fstat", status_before)
    }

    /// Whether `slot` may be sent now (see the module guide's bounds).
    fn can_issue(&self, plan: &Plan, sink: &CaptureSink, slot: Slot, fresh: bool) -> bool {
        let config = &self.shared.config;
        let length = u64::from(slot.length);
        let end = slot.offset.saturating_add(length);
        let contiguous = sink.contiguous();
        let controls = self.outstanding.len().saturating_sub(plan.inflight.len()) as u64;
        let reorder = self.limits().reorder_bytes;
        let headroom = charge(plan.chunk);
        let budget = if slot.offset == contiguous {
            reorder
        } else {
            reorder.saturating_sub(headroom)
        };
        // Read and written so far, what outstanding replies may still bring,
        // this READ and a possible revalidation in both directions, and the
        // control allowance: below the rekey threshold.
        let sent = self
            .connection
            .as_ref()
            .map_or(0, |connection| connection.sent_bytes());
        let traffic = self
            .received_now()
            .saturating_add(sent)
            .saturating_add(self.outstanding_credit)
            .saturating_add(data_credit(length))
            .saturating_add(config.read_request_bytes() + SSH_PACKET_OVERHEAD)
            .saturating_add(self.control_credit())
            .saturating_add(config.control_request_bytes() + SSH_PACKET_OVERHEAD)
            .saturating_add(CONTROL_INPUT_BYTES);
        plan.inflight.len() < config.read.inflight as usize
            && plan
                .inflight_reply_bytes
                .saturating_add(data_reply_bytes(length))
                .saturating_add(controls.saturating_mul(config.control_reply_bytes()))
                <= config.reply_window()
            && plan.inflight_bytes.saturating_add(length) <= self.limits().transport_memory_bytes()
            && (!fresh || end <= sink.window_end())
            && plan
                .deferrable_charge(contiguous)
                .saturating_add(charge(length))
                <= budget
            && !(plan.revalidating && end >= plan.next_boundary)
            && traffic <= REKEY_SAFE_BYTES
    }

    /// Sends every READ the bounds allow, and each boundary's `FSTAT` right
    /// after the READ that reaches it.
    async fn issue(&mut self, plan: &mut Plan, sink: &CaptureSink) -> Result<(), CaptureFailure> {
        while let Some((slot, fresh)) = plan.candidate() {
            if !self.can_issue(plan, sink, slot, fresh) {
                break;
            }
            self.dispatch(Pending::Data(slot)).await?;
            plan.issued(slot, fresh);
            let lead = slot
                .offset
                .saturating_add(u64::from(slot.length))
                .saturating_sub(sink.contiguous());
            if fresh
                && !plan.revalidating
                && plan.next_boundary < plan.size
                && plan.next >= plan.next_boundary
            {
                self.dispatch(Pending::Fstat).await?;
                plan.revalidating = true;
                plan.next_boundary = plan.next_boundary.saturating_add(plan.interval);
            }
            let mut stats = self.stats();
            stats.max_window_lead = stats.max_window_lead.max(lead);
            stats.max_inflight_reads = stats.max_inflight_reads.max(plan.inflight.len());
            stats.max_inflight_reply_bytes = stats
                .max_inflight_reply_bytes
                .max(plan.inflight_reply_bytes);
            stats.max_inflight_bytes = stats.max_inflight_bytes.max(plan.inflight_bytes);
            stats.max_reorder_charge = stats
                .max_reorder_charge
                .max(plan.received_charge + plan.inflight_charge);
        }
        Ok(())
    }

    async fn on_data(
        &mut self,
        slot: Slot,
        reply: Reply,
        plan: &mut Plan,
        sink: &mut CaptureSink,
    ) -> Result<(), CaptureFailure> {
        plan.answered(slot);
        match reply.kind {
            wire::FXP_DATA => {}
            wire::FXP_STATUS => {
                return Err(status_read(
                    self.read_status(&reply, "sftp.read")?,
                    "sftp.read",
                ));
            }
            _ => return Err(protocol("sftp.read")),
        }
        let data =
            wire::read_data(&reply.payload, slot.length).map_err(|_| protocol("sftp.data"))?;
        if data.is_empty() {
            return Err(protocol("sftp.data"));
        }
        let received = data.len() as u64;
        write_or_stop(&self.stop, sink.write_at(slot.offset, data)).await?;
        plan.written(slot.offset, received, sink.contiguous());
        if received < u64::from(slot.length) {
            plan.short_reads += 1;
            self.counters.short_reads += 1;
            self.stats().short_reads += 1;
            let read = &self.shared.config.read;
            if slot.attempt.saturating_add(1) > read.short_reads_per_request
                || plan.short_reads > read.short_reads_total
            {
                return Err(transport_failure(
                    CaptureFailureCode::Incomplete,
                    "sftp.shortRead",
                ));
            }
            let offset = slot.offset + received;
            plan.retries.insert(
                offset,
                Slot {
                    offset,
                    length: slot.length - u32::try_from(received).unwrap_or(slot.length),
                    attempt: slot.attempt + 1,
                },
            );
        }
        Ok(())
    }

    /// The pipelined data phase: every byte of `[0, size)` through the sink,
    /// one revalidation per interior boundary.
    async fn copy(&mut self, sink: &mut CaptureSink) -> Result<(), CaptureFailure> {
        let LengthExpectation::Exact(size) = sink.expectation() else {
            return Err(protocol("sftp.size"));
        };
        let mut plan = Plan::new(size, self.chunk, self.limits().revalidation_bytes);
        loop {
            self.check_stop()?;
            if plan.done(sink.contiguous()) {
                return Ok(());
            }
            self.issue(&mut plan, sink).await?;
            if self.outstanding.is_empty() {
                // Nothing in flight and nothing sendable: a broken bound.
                return Err(protocol("sftp.read"));
            }
            let (pending, reply) = self.next_reply().await?;
            match pending {
                Pending::Data(slot) => self.on_data(slot, reply, &mut plan, sink).await?,
                Pending::Fstat => {
                    let revalidated = self.observed(&reply, "sftp.fstat", status_after)?;
                    sink.revalidate(&revalidated)?;
                    plan.revalidating = false;
                    self.stats().revalidations += 1;
                }
                _ => return Err(protocol("sftp.read")),
            }
        }
    }

    /// `READ` at `size` must answer `SSH_FX_EOF` and the final `FSTAT` must
    /// match the admitted observation, in one round trip.
    async fn verify_end(&mut self, sink: &CaptureSink, size: u64) -> Result<(), CaptureFailure> {
        let length = u32::try_from(self.chunk).unwrap_or(u32::MAX);
        self.dispatch(Pending::ReadAtSize {
            offset: size,
            length,
        })
        .await?;
        self.dispatch(Pending::Fstat).await?;
        for _ in 0..2 {
            let (pending, reply) = self.next_reply().await?;
            match pending {
                Pending::ReadAtSize { .. } => match reply.kind {
                    wire::FXP_STATUS => {
                        let code = self.read_status(&reply, "sftp.readAtSize")?;
                        if code != wire::FX_EOF {
                            return Err(status_read(code, "sftp.readAtSize"));
                        }
                    }
                    // Data at `size`: the file grew.
                    wire::FXP_DATA => {
                        return Err(transport_failure(
                            CaptureFailureCode::SourceChanged,
                            "sftp.readAtSize",
                        ));
                    }
                    _ => return Err(protocol("sftp.readAtSize")),
                },
                Pending::Fstat => {
                    let after = self.observed(&reply, "sftp.fstat", status_after)?;
                    if let Some(field) = sink.admitted().first_difference(&after) {
                        return Err(CaptureFailure::new(
                            CaptureFailureCode::SourceChanged,
                            CaptureDetail::Changed(field),
                        ));
                    }
                }
                _ => return Err(protocol("sftp.readAtSize")),
            }
        }
        Ok(())
    }

    /// `CLOSE` (every reply on the handle is collected) must answer `OK`, and
    /// the final `LSTAT`, pipelined behind it, must still report the same
    /// regular file. Returns that final observation.
    async fn close_and_recheck(
        &mut self,
        sink: &CaptureSink,
    ) -> Result<CaptureObservation, CaptureFailure> {
        self.dispatch(Pending::Close).await?;
        self.dispatch(Pending::Lstat).await?;
        let mut after = None;
        for _ in 0..2 {
            let (pending, reply) = self.next_reply().await?;
            match pending {
                Pending::Close => {
                    let code = match reply.kind {
                        wire::FXP_STATUS => self.read_status(&reply, "sftp.close")?,
                        _ => return Err(protocol("sftp.close")),
                    };
                    self.stats().close_status = Some(code);
                    if code != wire::FX_OK {
                        return Err(CaptureFailure::transport(
                            CaptureFailureCode::Protocol,
                            "sftp.close",
                            Some(code),
                        ));
                    }
                }
                Pending::Lstat => {
                    let name = self.observed(&reply, "sftp.lstat", status_after)?;
                    if let Some(field) = sink.admitted().first_difference(&name) {
                        return Err(CaptureFailure::new(
                            CaptureFailureCode::SourceChanged,
                            CaptureDetail::Changed(field),
                        ));
                    }
                    after = Some(name);
                }
                _ => return Err(protocol("sftp.close")),
            }
        }
        after.ok_or_else(|| protocol("sftp.lstat"))
    }

    async fn transfer(
        &mut self,
        mut admission: CaptureAdmission,
    ) -> Result<CaptureTransferred, CaptureFailure> {
        // A stopped capture never debits its attempt.
        self.check_stop()?;
        self.authority.admit_connection_attempt()?;
        self.establish().await?;
        let mut checks = CaptureChecks::default();
        let name = self.negotiate_and_observe_name().await?;
        // Refused here, before OPEN: not a regular file, no size, too large,
        // no mtime. Nothing is opened and no data byte read.
        let LengthExpectation::Exact(size) = admission.check(&name)? else {
            return Err(protocol("sftp.size"));
        };
        self.admit_traffic(size)?;
        checks.insert(CaptureCheck::NameBefore);
        self.open().await?;
        let handle = self.observe_handle().await?;
        let mut sink = admission.admit(&handle)?;
        checks.insert(CaptureCheck::HandleBefore);
        self.copy(&mut sink).await?;
        checks.insert(CaptureCheck::PeriodicHandle);
        self.verify_end(&sink, size).await?;
        checks.insert(CaptureCheck::EndOfFileAtSize);
        checks.insert(CaptureCheck::HandleAfter);
        let after = self.close_and_recheck(&sink).await?;
        checks.insert(CaptureCheck::HandleClosed);
        checks.insert(CaptureCheck::NameAfter);
        Ok(CaptureTransferred {
            sink,
            after,
            checks,
            counters: self.counters,
        })
    }

    // ---- settlement ------------------------------------------------------------

    /// The connection already ended at a bound (input or cleanup traffic) or
    /// by a refused rekey: nothing is sent on it again.
    fn connection_ended(&self) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|connection| connection.fault().is_some())
    }

    fn channel_usable(&self) -> bool {
        !self.connection_ended()
            && self
                .engine
                .as_ref()
                .is_some_and(|engine| !engine.is_poisoned())
    }

    /// Stop the connection's traffic and return its exact count. Cleanup
    /// pauses before its first ticket and at the end of every step.
    fn pause_traffic(&self) -> Traffic {
        self.connection
            .as_ref()
            .map_or(Traffic::default(), |connection| connection.pause())
    }

    /// One cleanup step's hard bound, opened only once its ticket is
    /// admitted: from `mark` the connection may move at most `bytes` read and
    /// written together; the drain may read only what outstanding replies
    /// and control traffic need.
    fn bound_cleanup(&self, mark: Traffic, bytes: u64, drain: bool) {
        if let Some(connection) = &self.connection {
            connection.set_traffic_limit(mark.total().saturating_add(bytes));
            let input = if drain {
                connection
                    .source_bytes()
                    .saturating_add(self.outstanding_credit)
                    .saturating_add(CONTROL_INPUT_BYTES)
            } else {
                u64::MAX
            };
            connection.set_input_limit(input);
            connection.resume();
        }
    }

    /// The earliest of the ticket's deadline and `wait` from now.
    fn ticket_deadline(&self, ticket: &CleanupTicket, wait: Duration) -> Instant {
        instant_at(self.authority.clock(), ticket.allowance.deadline).min(Instant::now() + wait)
    }

    fn complete_cleanup(&mut self, ticket: CleanupTicket, cost: WorkCost) {
        let action = ticket.action;
        let over = cost.cleanup_bytes > ticket.allowance.bytes
            || cost.cleanup_calls > ticket.allowance.calls;
        if self.authority.complete_cleanup(ticket, cost).is_err() || over {
            self.cleanup_failed = true;
            self.stats().cleanup_refused.push(action);
        }
    }

    /// Collect every outstanding reply (`ConsumeFinalControlReply`: their
    /// reserved credit pays for them, the ticket only for other traffic),
    /// then `CLOSE` a handle still open and await its `STATUS`
    /// (`CloseOwnedHandle`). A handle that arrives late is adopted, so the
    /// server's handle is closed too.
    async fn settle_protocol(&mut self, cleanup: &mut WorkCost, mark: &mut Traffic) {
        if !self.channel_usable() {
            return;
        }
        let settle_wait = self.shared.config.transport.settle_wait;
        if !self.outstanding.is_empty() {
            match self
                .authority
                .admit_cleanup(CleanupAction::ConsumeFinalControlReply)
            {
                Ok(ticket) => {
                    let deadline = self.ticket_deadline(&ticket, settle_wait);
                    // The input the outstanding requests reserved when they
                    // were sent: it pays for what they bring now, and no
                    // more.
                    let late_budget = self
                        .outstanding_credit
                        .min(REKEY_SAFE_BYTES.saturating_sub(mark.received));
                    while !self.outstanding.is_empty() && Instant::now() < deadline {
                        self.bound_cleanup(
                            *mark,
                            ticket.allowance.bytes.saturating_add(late_budget),
                            true,
                        );
                        let Some(engine) = self.engine.as_mut() else {
                            break;
                        };
                        let Ok(Ok(reply)) = timeout_at(deadline, engine.next_reply()).await else {
                            break;
                        };
                        let Some(outstanding) = self.outstanding.remove(&reply.id) else {
                            break;
                        };
                        self.outstanding_credit -= outstanding.credit;
                        self.stats().late_replies += 1;
                        match outstanding.pending {
                            Pending::Open if reply.kind == wire::FXP_HANDLE => {
                                if let Some(engine) = self.engine.as_mut()
                                    && let Ok(handle) = engine.adopt_handle(&reply.payload)
                                {
                                    self.handle = Some(handle);
                                }
                            }
                            Pending::Close => {
                                if let Ok(status) =
                                    wire::read_status(&reply.payload, &self.shared.config.protocol)
                                {
                                    self.stats().close_status = Some(status.code);
                                }
                            }
                            _ => {}
                        }
                    }
                    // Paused before the ticket completes: nothing moves until
                    // the next ticket is admitted.
                    let now = self.pause_traffic();
                    let used = now.since(*mark);
                    *mark = now;
                    // What was read is paid by the outstanding requests'
                    // credit up to that credit; everything else (what was
                    // written, and anything read beyond the credit) is this
                    // ticket's, so the cleanup allowance is never used twice.
                    let credited = used.received.min(late_budget);
                    self.network_accounted = self.network_accounted.max(now.received);
                    self.cost.source_bytes = self.cost.source_bytes.saturating_add(credited);
                    self.cost.late_bytes = self.cost.late_bytes.saturating_add(credited);
                    let ticket_cost = WorkCost {
                        cleanup_bytes: used.total().saturating_sub(credited),
                        ..WorkCost::default()
                    };
                    self.complete_cleanup(ticket, ticket_cost);
                    add_cost(cleanup, &ticket_cost);
                }
                Err(_) => self
                    .stats()
                    .cleanup_refused
                    .push(CleanupAction::ConsumeFinalControlReply),
            }
        }
        let Some(handle) = self.handle else {
            return;
        };
        if self.cleanup_failed || !self.outstanding.is_empty() || !self.channel_usable() {
            // Not every reply was collected, or the channel can no longer be
            // trusted: it is retired instead.
            return;
        }
        match self
            .authority
            .admit_cleanup(CleanupAction::CloseOwnedHandle)
        {
            Ok(ticket) => {
                let deadline = self.ticket_deadline(&ticket, settle_wait);
                let mut close = WorkCost::default();
                if ticket.allowance.calls >= 1
                    && ticket.allowance.bytes >= CLEANUP_MESSAGE_BYTES
                    && Instant::now() < deadline
                {
                    self.bound_cleanup(*mark, ticket.allowance.bytes, false);
                    close.cleanup_calls = 1;
                    let closed = match self.engine.as_mut() {
                        Some(engine) => engine.close(handle, deadline).await.ok(),
                        None => None,
                    };
                    self.handle = None;
                    if let Some(id) = closed {
                        self.stats().close_sent = true;
                        let reply = match self.engine.as_mut() {
                            Some(engine) => timeout_at(deadline, engine.next_reply()).await.ok(),
                            None => None,
                        };
                        if let Some(Ok(reply)) = reply
                            && reply.id == id
                            && let Ok(status) =
                                wire::read_status(&reply.payload, &self.shared.config.protocol)
                        {
                            self.stats().close_status = Some(status.code);
                        }
                    }
                } else {
                    self.stats()
                        .cleanup_short
                        .push(CleanupAction::CloseOwnedHandle);
                }
                let now = self.pause_traffic();
                let used = now.since(*mark);
                *mark = now;
                close.cleanup_bytes = used.total();
                self.complete_cleanup(ticket, close);
                add_cost(cleanup, &close);
            }
            Err(_) => self
                .stats()
                .cleanup_refused
                .push(CleanupAction::CloseOwnedHandle),
        }
    }

    /// Retire the channel and end the connection under one
    /// `CloseOwnedChannel` ticket: EOF first (R1), a forced CLOSE only when
    /// the server stays silent and a call remains, then DISCONNECT if a call
    /// still remains; nothing after the ticket's deadline. Without a ticket,
    /// or short of its allowance, nothing is sent and the socket is killed
    /// locally.
    async fn close_connection(
        &mut self,
        cleanup: &mut WorkCost,
        mark: &mut Traffic,
    ) -> (Option<ExitWatch>, u64) {
        let engine = self.engine.take();
        if self.connection.is_none() {
            drop(engine);
            return (None, 0);
        }
        let transport = self.shared.config.transport;
        let mut disconnect = None;
        let mut charged = None;
        let admitted = if self.cleanup_failed || self.connection_ended() {
            None
        } else {
            Some(
                self.authority
                    .admit_cleanup(CleanupAction::CloseOwnedChannel),
            )
        };
        match admitted {
            None => drop(engine),
            Some(Ok(ticket)) => {
                let deadline = self
                    .ticket_deadline(&ticket, transport.retire_wait + transport.disconnect_grace);
                let messages = if Instant::now() >= deadline {
                    0
                } else {
                    ticket
                        .allowance
                        .calls
                        .min(ticket.allowance.bytes / CLEANUP_MESSAGE_BYTES)
                        .min(3)
                };
                if messages == 0 {
                    self.stats()
                        .cleanup_short
                        .push(CleanupAction::CloseOwnedChannel);
                } else {
                    self.bound_cleanup(*mark, ticket.allowance.bytes, false);
                }
                let mut used_messages = 0;
                match engine {
                    Some(engine) if !engine.is_poisoned() && messages > 0 => {
                        let mut engine = engine;
                        engine.abandon_handles();
                        let channel_messages = if messages >= 3 { 2 } else { 1 };
                        let wait = (Instant::now() + transport.retire_wait).min(deadline);
                        let retired = engine.retire(wait, deadline, channel_messages).await;
                        used_messages = retired.messages;
                        self.stats().retired = Some(retired);
                    }
                    other => drop(other),
                }
                let now = Instant::now();
                if used_messages < messages && now < deadline {
                    disconnect = Some((now + transport.disconnect_grace).min(deadline));
                    used_messages += 1;
                }
                charged = Some((ticket, used_messages));
            }
            Some(Err(_)) => {
                self.stats()
                    .cleanup_refused
                    .push(CleanupAction::CloseOwnedChannel);
                drop(engine);
            }
        }
        self.stats().disconnect_sent = disconnect.is_some();
        let Some(connection) = self.connection.take() else {
            return (None, 0);
        };
        // `close` pauses before it kills the socket: these counts are final.
        let closed = connection.close(disconnect).await;
        let now = Traffic {
            sent: closed.bytes_out,
            received: closed.bytes_in,
        };
        let used = now.since(*mark);
        *mark = now;
        if let Some((ticket, calls)) = charged {
            let channel = WorkCost {
                cleanup_calls: calls,
                cleanup_bytes: used.total(),
                ..WorkCost::default()
            };
            self.complete_cleanup(ticket, channel);
            add_cost(cleanup, &channel);
        } else if used.total() > 0 {
            // Paused without a ticket, nothing should have moved; whatever
            // did is still cleanup cost.
            add_cost(
                cleanup,
                &WorkCost {
                    cleanup_bytes: used.total(),
                    ..WorkCost::default()
                },
            );
        }
        (closed.unexited, closed.bytes_in)
    }

    /// Wait (no I/O) for unexited work under one `JoinOwnedTask` ticket; what
    /// still runs afterwards stays paid.
    async fn join_tasks(&mut self, watches: Vec<ExitWatch>) -> Vec<ExitWatch> {
        let unexited: Vec<ExitWatch> = watches
            .into_iter()
            .filter(|watch| !watch.exited())
            .collect();
        if unexited.is_empty() {
            return unexited;
        }
        match self.authority.admit_cleanup(CleanupAction::JoinOwnedTask) {
            Ok(ticket) => {
                let deadline =
                    self.ticket_deadline(&ticket, self.shared.config.transport.join_grace);
                let joined = unexited.len().min(ticket.allowance.tasks as usize);
                for watch in unexited.iter().take(joined) {
                    let _ = timeout_at(deadline, watch.wait()).await;
                }
                if joined < unexited.len() {
                    self.stats()
                        .cleanup_short
                        .push(CleanupAction::JoinOwnedTask);
                }
                self.complete_cleanup(ticket, WorkCost::default());
            }
            Err(_) => self
                .stats()
                .cleanup_refused
                .push(CleanupAction::JoinOwnedTask),
        }
        unexited
            .into_iter()
            .filter(|watch| !watch.exited())
            .collect()
    }
}

/// One sink write; a stop ends a write that waits. The write is polled
/// first, so it has accepted or refused its bytes before a stop can drop it
/// (the sink's cancellation contract); a dropped write fails the capture and
/// is never retried.
pub(super) async fn write_or_stop(
    stop: &SftpStop,
    write: impl Future<Output = Result<(), CaptureFailure>>,
) -> Result<(), CaptureFailure> {
    tokio::select! {
        biased;
        written = write => written,
        () = stop.stopped() => Err(stopped_with(stop)),
    }
}

fn add_cost(total: &mut WorkCost, delta: &WorkCost) {
    total.authentications += delta.authentications;
    total.logical_requests += delta.logical_requests;
    total.physical_attempts += delta.physical_attempts;
    total.retries += delta.retries;
    total.read_ahead += delta.read_ahead;
    total.source_bytes += delta.source_bytes;
    total.late_bytes += delta.late_bytes;
    total.decoded_bytes += delta.decoded_bytes;
    total.entries += delta.entries;
    total.cleanup_calls += delta.cleanup_calls;
    total.cleanup_bytes += delta.cleanup_bytes;
}

/// Open the capture's SFTP channel and run INIT/VERSION on it.
async fn open_channel<C: SftpConnection>(
    connection: &mut C,
    protocol_limits: ProtocolLimits,
    deadline: Instant,
) -> Result<Engine<C::Pipe>, CaptureFailure> {
    let pipe = connection
        .open_sftp(deadline)
        .await
        .map_err(|failure| CaptureFailure::from_browser(&failure, "sftp.channel"))?;
    Engine::start(pipe, protocol_limits, deadline)
        .await
        .map_err(|error| {
            CaptureFailure::from_browser(&engine_failure(&error, connection.fault()), "sftp.init")
        })
}

impl<S: SftpCaptureSource, T: SftpTransport> CaptureOperation for SftpCapture<S, T> {
    async fn run(
        &mut self,
        admission: CaptureAdmission,
    ) -> Result<CaptureTransferred, CaptureFailure> {
        let result = self.transfer(admission).await;
        let result = match result {
            Err(_) if self.stop.is_stopped() => {
                self.stats().stopped_with_inflight = self.outstanding.len();
                Err(self.stopped())
            }
            other => other,
        };
        self.stats().completed = Some(result.is_ok());
        result
    }

    async fn finish(mut self, end: CaptureEnd) -> CaptureSettlement {
        if end != CaptureEnd::Completed {
            self.stats().completed.get_or_insert(false);
        }
        let mut cleanup = WorkCost::default();
        // Paused until cleanup admission; in-flight replies, even partial
        // frames, keep the credit they were sent with.
        let mut mark = self.pause_traffic();
        self.account_received(mark.received, false);
        self.settle_protocol(&mut cleanup, &mut mark).await;
        let abandoned = self.outstanding.len();
        self.outstanding.clear();
        self.outstanding_credit = 0;
        self.stats().abandoned_requests = abandoned;
        let (session, network_bytes) = self.close_connection(&mut cleanup, &mut mark).await;
        // Material of a capture that never connected is dropped here.
        drop(self.grant.take());
        let mut watches = std::mem::take(&mut self.pending_work);
        watches.extend(session);
        let unexited = self.join_tasks(watches).await;
        {
            let mut stats = self.stats();
            stats.transport_exited = Some(unexited.is_empty());
            stats.source_bytes = network_bytes;
        }
        let mut cost = self.cost;
        add_cost(&mut cost, &cleanup);
        if unexited.is_empty() {
            CaptureSettlement::released(cost)
        } else {
            CaptureSettlement::quarantined(
                Box::new(OperationRemainder::new(unexited, Vec::new())),
                cost,
            )
        }
    }
}
