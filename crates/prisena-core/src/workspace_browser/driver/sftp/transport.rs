//! SSH transport for the SFTP Driver: russh client, D6 policy and the
//! Driver-level mitigations of russh's known issues (see the module guide in
//! `mod.rs` for R1–R7).
//!
//! Encoded here: explicit algorithm lists (no `ssh-rsa`/SHA-1, no
//! compression, no RSA host keys because the `rsa` feature is not built), a
//! host-key decision through [`super::trust`], authentication only with the
//! Grant's in-memory material, refusal of every server-initiated channel, and
//! refusal of any key re-exchange after the first (russh does not re-check the
//! host key on rekey, R4). The code never calls russh's opt-in ambient helpers
//! (`load_secret_key`, `known_hosts`, `AgentClient::connect_env`).
//!
//! The TCP stream handed to russh is a [`TrackedStream`]: it counts the bytes
//! actually read and never reads past the owner's current input allowance (a
//! peer that sends more, e.g. an SSH_MSG_IGNORE or stderr flood, ends the
//! connection as ProtocolInput); it can be killed so the session task's I/O
//! fails at once (a pending handshake is therefore completed, never dropped
//! with a detached task); and it owns the [`ExitGuard`] whose drop marks the
//! session task's actual exit. A private key is decrypted on a blocking task
//! that owns its secret copies and its own exit guard, so a caller that stops
//! waiting for it still pays for it until it ends.

use std::borrow::Cow;
use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use russh::client::{self, AuthResult, Handle};
use russh::keys::{
    Algorithm, EcdsaCurve, PrivateKey, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate,
};
use russh::{ChannelMsg, Disconnect, Preferred, cipher, compression, kex, mac};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep_until, timeout_at};
use zeroize::Zeroizing;

use super::super::super::contract::{BrowserFailure, LiveResources};
use super::super::super::wire::{BrowserErrorCode, BrowserLimitReason};
use super::SftpStop;
use super::account::{ExitGuard, ExitWatch, exit_pair};
use super::credential::{SftpGrant, SftpSecret, decode_for_authentication};
use super::engine::{Pipe, PipeError, PipeEvent};
use super::trust::{self, HostKeyDecision, ObservedHostKey};

const KEX: &[kex::Name] = &[
    kex::MLKEM768X25519_SHA256,
    kex::CURVE25519,
    kex::CURVE25519_PRE_RFC_8731,
    kex::EXTENSION_SUPPORT_AS_CLIENT,
    kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
];

/// Ed25519 and ECDSA only. RSA host keys would need russh's `rsa` feature
/// (the RUSTSEC-2023-0071 prerelease `rsa` crate); `ssh-rsa` (SHA-1) is never
/// offered. An RSA-only endpoint therefore fails negotiation: NotQualified.
const HOST_KEYS: &[Algorithm] = &[
    Algorithm::Ed25519,
    Algorithm::Ecdsa {
        curve: EcdsaCurve::NistP256,
    },
    Algorithm::Ecdsa {
        curve: EcdsaCurve::NistP384,
    },
    Algorithm::Ecdsa {
        curve: EcdsaCurve::NistP521,
    },
];

const CIPHERS: &[cipher::Name] = &[
    cipher::CHACHA20_POLY1305,
    cipher::AES_256_GCM,
    cipher::AES_128_GCM,
];

const MACS: &[mac::Name] = &[mac::HMAC_SHA512_ETM, mac::HMAC_SHA256_ETM];

/// russh itself starts a key re-exchange after 1 GiB read or written or one
/// hour, and this Driver refuses every re-exchange (R4). One operation's
/// connection therefore ends before either: these bounds cut a pass as
/// Partial instead of failing it on a refused rekey.
pub(crate) const REKEY_SAFE_BYTES: u64 = 768 * 1024 * 1024;
pub(crate) const REKEY_SAFE_WALL: Duration = Duration::from_secs(50 * 60);

/// Transport bounds. Prototype values from WP10a-0/WP10a, not BrowserPolicy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TransportLimits {
    /// russh `channel_buffer_size`: messages one channel may queue before
    /// russh stops reading the whole connection (R2).
    pub channel_buffer_messages: usize,
    pub window_size: u32,
    pub maximum_packet_size: u32,
    /// Name lookup, TCP connect and SSH handshake together; exceeding it is
    /// EndpointUnavailable (the operation wall is OperationExpired).
    pub connect: Duration,
    pub inactivity: Duration,
    pub keepalive: Duration,
    /// Longest wait for the replies of dispatched requests after a stop, and
    /// for the CLOSE's STATUS; a silent server is then retired. Every cleanup
    /// wait is also bounded by its ticket's and the Slice's cleanup deadline.
    pub settle_wait: Duration,
    /// How long retirement waits for the server's CLOSE after EOF (R1).
    pub retire_wait: Duration,
    /// How long a graceful DISCONNECT may take before the socket is killed.
    pub disconnect_grace: Duration,
    /// How long, after the socket is killed, the Driver waits (under a
    /// `JoinOwnedTask` ticket) to observe its tasks' exit before reporting
    /// them as unexited, paid work. No I/O happens in this window.
    pub join_grace: Duration,
}

impl TransportLimits {
    pub(crate) const PROTOTYPE: Self = Self {
        channel_buffer_messages: 100,
        window_size: 2 * 1024 * 1024,
        maximum_packet_size: 32 * 1024,
        connect: Duration::from_secs(10),
        inactivity: Duration::from_secs(60),
        keepalive: Duration::from_secs(15),
        settle_wait: Duration::from_secs(5),
        retire_wait: Duration::from_secs(2),
        disconnect_grace: Duration::from_millis(500),
        join_grace: Duration::from_millis(250),
    };

    /// Bytes one channel can queue in russh before the connection stalls,
    /// assuming full-size CHANNEL_DATA packets (R2/R3 budget).
    pub(crate) fn channel_queue_bytes(&self) -> u64 {
        self.channel_buffer_messages as u64 * u64::from(self.maximum_packet_size)
    }
}

pub(super) fn client_config(limits: &TransportLimits) -> client::Config {
    client::Config {
        preferred: Preferred {
            kex: Cow::Borrowed(KEX),
            host_key_certificates: Cow::Borrowed(&[]),
            key: Cow::Borrowed(HOST_KEYS),
            cipher: Cow::Borrowed(CIPHERS),
            mac: Cow::Borrowed(MACS),
            compression: Cow::Borrowed(&[compression::NONE]),
        },
        inactivity_timeout: Some(limits.inactivity),
        keepalive_interval: Some(limits.keepalive),
        keepalive_max: 3,
        nodelay: true,
        window_size: limits.window_size,
        maximum_packet_size: limits.maximum_packet_size,
        channel_buffer_size: limits.channel_buffer_messages,
        ..Default::default()
    }
}

fn failure(code: BrowserErrorCode) -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code,
        limiting_axis: None,
    }
}

/// The peer sent more than its input allowance (hostile or broken input).
pub(super) fn protocol_input() -> BrowserFailure {
    BrowserFailure {
        qualification_reason: None,
        omissions: Default::default(),
        code: BrowserErrorCode::Protocol,
        limiting_axis: Some(BrowserLimitReason::ProtocolInput),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Network bytes a connection moved (cumulative), for measuring one cleanup
/// action.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Traffic {
    pub(crate) sent: u64,
    pub(crate) received: u64,
}

impl Traffic {
    pub(crate) fn since(self, start: Self) -> Self {
        Self {
            sent: self.sent.saturating_sub(start.sent),
            received: self.received.saturating_sub(start.received),
        }
    }

    pub(crate) fn total(self) -> u64 {
        self.sent.saturating_add(self.received)
    }
}

/// Shared between a [`TrackedStream`] and its connection.
pub(super) struct StreamShared {
    killed: AtomicBool,
    wakers: Mutex<[Option<Waker>; 2]>,
    /// While set, nothing moves: reads and writes wait (Pending) for
    /// `resume`. Cleanup pauses the stream between tickets, so no byte moves
    /// while no ticket is live and each ticket pays for exactly what moved
    /// under it.
    paused: AtomicBool,
    /// Held by every read and write while it checks the bounds, moves and
    /// counts bytes, so `pause` returns only once none is in progress.
    io: Mutex<()>,
    bytes_in: AtomicU64,
    bytes_out: AtomicU64,
    /// Cumulative bound on `bytes_in`, set by the owner before each phase
    /// (handshake, each dispatch, the drain).
    input_limit: AtomicU64,
    /// Cumulative bound on `bytes_in + bytes_out` together: unbounded while
    /// the operation browses, set by each cleanup ticket. It also covers what
    /// russh writes on its own (keepalive and global-request replies, window
    /// adjusts), not only the cleanup messages the Driver sends.
    traffic_limit: AtomicU64,
    /// Input past a bound was waiting, or a write would have passed the
    /// traffic bound: the stream was killed.
    exhausted: AtomicBool,
}

const READ: usize = 0;
const WRITE: usize = 1;

impl StreamShared {
    pub(super) fn new(input_limit: u64) -> Self {
        Self {
            killed: AtomicBool::new(false),
            wakers: Mutex::new([None, None]),
            paused: AtomicBool::new(false),
            io: Mutex::new(()),
            bytes_in: AtomicU64::new(0),
            bytes_out: AtomicU64::new(0),
            input_limit: AtomicU64::new(input_limit),
            traffic_limit: AtomicU64::new(u64::MAX),
            exhausted: AtomicBool::new(false),
        }
    }

    /// Make every later read/write fail and wake a pending one, so the
    /// session task observes the end promptly even if the peer is silent.
    pub(super) fn kill(&self) {
        self.killed.store(true, Ordering::SeqCst);
        let wakers = std::mem::take(&mut *lock(&self.wakers));
        for waker in wakers.into_iter().flatten() {
            waker.wake();
        }
    }

    fn killed(&self) -> bool {
        self.killed.load(Ordering::SeqCst)
    }

    /// A bound was reached with more to move: end the stream at once.
    fn exhaust(&self) {
        self.exhausted.store(true, Ordering::SeqCst);
        self.kill();
    }

    fn register(&self, slot: usize, waker: &Waker) {
        let mut wakers = lock(&self.wakers);
        match &wakers[slot] {
            Some(current) if current.will_wake(waker) => {}
            _ => wakers[slot] = Some(waker.clone()),
        }
    }

    fn wake_all(&self) {
        let wakers = lock(&self.wakers).clone();
        for waker in wakers.into_iter().flatten() {
            waker.wake();
        }
    }

    pub(super) fn bytes_in(&self) -> u64 {
        self.bytes_in.load(Ordering::SeqCst)
    }

    pub(super) fn bytes_out(&self) -> u64 {
        self.bytes_out.load(Ordering::SeqCst)
    }

    fn traffic(&self) -> u64 {
        self.bytes_in().saturating_add(self.bytes_out())
    }

    /// Set the cumulative read bound. Lowering it never undoes a read; a
    /// read parked at the old bound re-checks the new one.
    pub(super) fn set_input_limit(&self, limit: u64) {
        self.input_limit.store(limit, Ordering::SeqCst);
        self.wake_all();
    }

    /// Set the cumulative bound on bytes read and written together.
    pub(super) fn set_traffic_limit(&self, limit: u64) {
        self.traffic_limit.store(limit, Ordering::SeqCst);
        self.wake_all();
    }

    pub(super) fn exhausted(&self) -> bool {
        self.exhausted.load(Ordering::SeqCst)
    }

    /// Stop all movement without ending the stream. Returns, once no read or
    /// write is in progress, the bytes moved so far: they stay final until
    /// `resume` (or the stream's end).
    pub(super) fn pause(&self) -> Traffic {
        self.paused.store(true, Ordering::SeqCst);
        // A read or write that began before the flag finishes (and counts)
        // first; every later one sees the flag and waits.
        drop(lock(&self.io));
        Traffic {
            sent: self.bytes_out(),
            received: self.bytes_in(),
        }
    }

    /// Let reads and writes move again, under the bounds set before.
    pub(super) fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
        self.wake_all();
    }

    fn paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    /// Bytes a read may still take under both bounds.
    fn read_room(&self) -> u64 {
        let input = self
            .input_limit
            .load(Ordering::SeqCst)
            .saturating_sub(self.bytes_in());
        let traffic = self
            .traffic_limit
            .load(Ordering::SeqCst)
            .saturating_sub(self.traffic());
        input.min(traffic)
    }

    /// Bytes a write may still move under the traffic bound.
    fn write_room(&self) -> u64 {
        self.traffic_limit
            .load(Ordering::SeqCst)
            .saturating_sub(self.traffic())
    }
}

/// Largest read into the scratch buffer used when the allowance is smaller
/// than the caller's buffer.
const BOUNDED_READ: usize = 8 * 1024;

pub(super) struct TrackedStream {
    inner: TcpStream,
    shared: Arc<StreamShared>,
    _exit: ExitGuard,
}

impl AsyncRead for TrackedStream {
    /// Reads at most what both bounds still allow. At a bound it only peeks:
    /// a waiting byte means the peer sent more than was granted, so the
    /// stream is killed (the session ends) and the owner reports it; nothing
    /// past a bound is ever consumed. While paused it waits.
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let _io = lock(&this.shared.io);
        this.shared.register(READ, cx.waker());
        if this.shared.killed() {
            return Poll::Ready(Err(io::ErrorKind::ConnectionAborted.into()));
        }
        if this.shared.paused() {
            return Poll::Pending;
        }
        let allowed = this.shared.read_room();
        if allowed == 0 {
            let mut probe = [0u8; 1];
            let mut probe = ReadBuf::new(&mut probe);
            return match this.inner.poll_peek(cx, &mut probe) {
                Poll::Ready(Ok(0)) => Poll::Ready(Ok(())),
                Poll::Ready(Ok(_)) => {
                    this.shared.exhaust();
                    Poll::Ready(Err(io::Error::other("SSH input allowance exceeded")))
                }
                Poll::Ready(Err(error)) => Poll::Ready(Err(error)),
                Poll::Pending => Poll::Pending,
            };
        }
        if buf.remaining() as u64 <= allowed {
            let before = buf.filled().len();
            let poll = Pin::new(&mut this.inner).poll_read(cx, buf);
            if let Poll::Ready(Ok(())) = poll {
                let read = (buf.filled().len() - before) as u64;
                this.shared.bytes_in.fetch_add(read, Ordering::SeqCst);
            }
            return poll;
        }
        let mut scratch = [0u8; BOUNDED_READ];
        let take =
            usize::try_from(allowed).map_or(BOUNDED_READ, |allowed| allowed.min(BOUNDED_READ));
        let mut limited = ReadBuf::new(&mut scratch[..take]);
        let poll = Pin::new(&mut this.inner).poll_read(cx, &mut limited);
        if let Poll::Ready(Ok(())) = poll {
            let read = limited.filled();
            buf.put_slice(read);
            this.shared
                .bytes_in
                .fetch_add(read.len() as u64, Ordering::SeqCst);
        }
        poll
    }
}

impl AsyncWrite for TrackedStream {
    /// Writes only while the traffic bound has room for the whole buffer;
    /// otherwise the stream is killed instead (cleanup ends locally), so no
    /// write, the Driver's or russh's own, passes the cleanup allowance.
    /// While paused it waits.
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let _io = lock(&this.shared.io);
        this.shared.register(WRITE, cx.waker());
        if this.shared.killed() {
            return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
        }
        if this.shared.paused() {
            return Poll::Pending;
        }
        if data.len() as u64 > this.shared.write_room() {
            this.shared.exhaust();
            return Poll::Ready(Err(io::Error::other("SSH cleanup allowance exceeded")));
        }
        let poll = Pin::new(&mut this.inner).poll_write(cx, data);
        if let Poll::Ready(Ok(written)) = poll {
            this.shared
                .bytes_out
                .fetch_add(written as u64, Ordering::SeqCst);
        }
        poll
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        this.shared.register(WRITE, cx.waker());
        if this.shared.killed() {
            return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
        }
        Pin::new(&mut this.inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.shared.killed() {
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut this.inner).poll_shutdown(cx)
    }
}

type Observation = Arc<Mutex<Option<(ObservedHostKey, HostKeyDecision)>>>;

/// The russh client handler: host-key decision, rekey refusal and refusal of
/// every channel the server tries to open towards this client.
pub(super) struct SftpHandler {
    pin: Option<trust::HostKeyPin>,
    observation: Observation,
    kex_rounds: u32,
    rekey_refused: Arc<AtomicBool>,
}

impl client::Handler for SftpHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let Some(observed) = trust::observe(key) else {
            return Ok(false);
        };
        let decision = trust::decide(self.pin.as_ref(), &observed);
        *lock(&self.observation) = Some((observed, decision));
        Ok(decision.accepts())
    }

    async fn kex_done(
        &mut self,
        _shared_secret: Option<&[u8]>,
        _names: &russh::Names,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        // russh calls this for the initial exchange (before the host-key
        // check) and for every re-exchange, whose host key it does not
        // re-check (R4). This Driver never continues past one it could not
        // verify: the session ends and the operation fails as Protocol.
        self.kex_rounds += 1;
        if self.kex_rounds > 1 {
            self.rekey_refused.store(true, Ordering::SeqCst);
            return Err(russh::Error::Inconsistent);
        }
        Ok(())
    }

    async fn auth_banner(
        &mut self,
        _banner: &str,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    async fn server_channel_open_forwarded_tcpip(
        &mut self,
        channel: russh::Channel<client::Msg>,
        _connected_address: &str,
        _connected_port: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        drop((channel, reply)); // dropping the reply rejects the open
        Ok(())
    }

    async fn server_channel_open_forwarded_streamlocal(
        &mut self,
        channel: russh::Channel<client::Msg>,
        _socket_path: &str,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        drop((channel, reply));
        Ok(())
    }

    async fn server_channel_open_agent_forward(
        &mut self,
        channel: russh::Channel<client::Msg>,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        drop((channel, reply));
        Ok(())
    }

    async fn server_channel_open_session(
        &mut self,
        channel: russh::Channel<client::Msg>,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        drop((channel, reply));
        Ok(())
    }

    async fn server_channel_open_direct_tcpip(
        &mut self,
        channel: russh::Channel<client::Msg>,
        _host_to_connect: &str,
        _port_to_connect: u32,
        _originator_address: &str,
        _originator_port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        drop((channel, reply));
        Ok(())
    }

    async fn server_channel_open_direct_streamlocal(
        &mut self,
        channel: russh::Channel<client::Msg>,
        _socket_path: &str,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        drop((channel, reply));
        Ok(())
    }

    async fn server_channel_open_x11(
        &mut self,
        channel: russh::Channel<client::Msg>,
        _originator_address: &str,
        _originator_port: u32,
        reply: client::ChannelOpenHandle,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        drop((channel, reply));
        Ok(())
    }

    async fn openssh_ext_host_keys_announced(
        &mut self,
        _keys: Vec<PublicKey>,
        _session: &mut client::Session,
    ) -> Result<(), Self::Error> {
        // Announced keys are never trusted and never proven: the pin is the
        // only trust anchor, and a change is the user's decision (WP10b).
        Ok(())
    }
}

/// One SFTP subsystem channel.
pub(crate) struct RusshPipe {
    channel: russh::Channel<client::Msg>,
}

impl Pipe for RusshPipe {
    async fn send(&mut self, frame: &[u8]) -> Result<(), PipeError> {
        self.channel.data(frame).await.map_err(|_| PipeError)
    }

    async fn recv(&mut self) -> PipeEvent {
        match self.channel.wait().await {
            Some(ChannelMsg::Data { data }) => PipeEvent::Data(data.to_vec()),
            Some(ChannelMsg::ExtendedData { data, .. }) => PipeEvent::Stderr(data.len()),
            Some(ChannelMsg::Eof) => PipeEvent::Eof,
            Some(ChannelMsg::Close) | None => PipeEvent::Closed,
            Some(ChannelMsg::Success) => PipeEvent::Success,
            Some(ChannelMsg::Failure) => PipeEvent::Failure,
            Some(_) => PipeEvent::Other,
        }
    }

    async fn send_eof(&mut self) -> Result<(), PipeError> {
        self.channel.eof().await.map_err(|_| PipeError)
    }

    async fn send_close(&mut self) -> Result<(), PipeError> {
        self.channel.close().await.map_err(|_| PipeError)
    }
}

/// What `connect` needs: the Grant's material and trust pin, the bounds,
/// the operation's stop handle and wall deadline, and the input the whole
/// establishment may read.
pub(crate) struct ConnectRequest<'a> {
    pub grant: &'a SftpGrant,
    pub limits: &'a TransportLimits,
    /// The operation's wall deadline (OperationExpired).
    pub deadline: Instant,
    /// The admitted connection budget, separate from the original wall.
    pub connect_deadline: Instant,
    pub stop: &'a SftpStop,
    /// Cumulative bytes the connection may read until its owner grants more:
    /// version exchange, key exchange, authentication, channel and subsystem
    /// setup and INIT/VERSION. More input ends the connection (ProtocolInput).
    pub input_limit: u64,
}

pub(crate) struct ConnectFailure {
    pub failure: BrowserFailure,
    pub host_key: Option<(ObservedHostKey, HostKeyDecision)>,
    pub authentication_attempted: bool,
    pub source_bytes: u64,
    /// Work that had not exited when connect returned (the session task, a
    /// name lookup, a key decryption); each is paid until it actually exits.
    pub pending: Vec<ExitWatch>,
}

/// What closing a connection observed: the network bytes it moved in all,
/// and the session task when it has not exited yet.
pub(crate) struct Closed {
    pub unexited: Option<ExitWatch>,
    pub bytes_in: u64,
    pub bytes_out: u64,
}

/// The transport seam: russh in the application, scripted in unit tests.
pub(crate) trait SftpTransport: Send + Sync + 'static {
    type Connection: SftpConnection;

    fn connect(
        &self,
        request: ConnectRequest<'_>,
    ) -> impl Future<Output = Result<Self::Connection, ConnectFailure>> + Send;
}

pub(crate) trait SftpConnection: Send + 'static {
    type Pipe: Pipe;

    fn observed_host_key(&self) -> Option<&ObservedHostKey>;
    /// Open a session channel and request the `sftp` subsystem (never a
    /// shell or exec). Its reply arrives on the pipe (Success/Failure).
    fn open_sftp(
        &mut self,
        deadline: Instant,
    ) -> impl Future<Output = Result<Self::Pipe, BrowserFailure>> + Send;
    /// Bytes actually read from the network on this connection.
    fn source_bytes(&self) -> u64;
    /// Bytes actually written to the network on this connection.
    fn sent_bytes(&self) -> u64;
    /// The cumulative input bound: no read goes past it, and input waiting
    /// beyond it ends the connection as ProtocolInput.
    fn set_input_limit(&self, limit: u64);
    /// The cumulative bound on bytes read and written together (cleanup):
    /// it covers the transport's own automatic traffic as well, and reaching
    /// it with more to move ends the connection at once.
    fn set_traffic_limit(&self, limit: u64);
    /// Stop all traffic without ending the connection: reads and writes, the
    /// Driver's and the transport's own, wait until `resume`. Returns, once
    /// nothing is in progress, the bytes moved so far (final until then).
    fn pause(&self) -> Traffic;
    /// Let traffic move again under the bounds set before.
    fn resume(&self);
    /// A transport-level cause for a channel end (input past its allowance,
    /// a refused rekey).
    fn fault(&self) -> Option<BrowserFailure>;
    fn live(&self) -> LiveResources;
    /// End the connection: with `disconnect` still in the future, send
    /// DISCONNECT and let the server end the session until that instant;
    /// then kill the socket. It does not wait for the session task: joining
    /// is the caller's cleanup.
    fn close(self, disconnect: Option<Instant>) -> impl Future<Output = Closed> + Send;
}

pub(crate) struct RusshTransport;

pub(crate) struct RusshConnection {
    handle: Handle<SftpHandler>,
    shared: Arc<StreamShared>,
    watch: ExitWatch,
    rekey_refused: Arc<AtomicBool>,
    observed: ObservedHostKey,
}

enum Raced<T> {
    Done(T),
    Stopped,
    Expired,
}

async fn race<F: Future>(stop: &SftpStop, deadline: Instant, future: F) -> Raced<F::Output> {
    tokio::select! {
        biased;
        () = stop.stopped() => Raced::Stopped,
        () = sleep_until(deadline) => Raced::Expired,
        value = future => Raced::Done(value),
    }
}

/// The key-decryption task's output: the key, and the task's exit guard,
/// which drops only after the key (or failure) is consumed or dropped.
type Decoded = (Result<PrivateKey, BrowserFailure>, ExitGuard);

/// Decrypt a key for one authentication off the runtime (bcrypt-pbkdf,
/// bounded at admission by `MAX_KDF_ROUNDS`). The task owns its copies of the
/// key text and passphrase; its watch reports one task and those bytes until
/// its output is consumed or, when the caller stopped waiting, dropped by the
/// runtime after the task ends: an abandoned decryption stays paid.
pub(super) fn spawn_key_decode(
    openssh: &Zeroizing<String>,
    passphrase: Option<&Zeroizing<String>>,
) -> (ExitWatch, JoinHandle<Decoded>) {
    let text = openssh.clone();
    let passphrase = passphrase.cloned();
    let held = text.capacity() + passphrase.as_ref().map_or(0, |value| value.capacity());
    let (watch, guard) = exit_pair(LiveResources {
        bytes: held as u64,
        tasks: 1,
        ..LiveResources::default()
    });
    let task = tokio::task::spawn_blocking(move || {
        let decoded =
            decode_for_authentication(&text, passphrase.as_ref().map(|value| value.as_str()));
        drop(passphrase);
        drop(text);
        (decoded, guard)
    });
    (watch, task)
}

/// End a session at once: kill the socket (the session task then fails its
/// next I/O) and return its watch when it has not exited yet. Joining it is
/// the operation's cleanup (`JoinOwnedTask`), never a hidden wait here.
fn abort_session(
    handle: Handle<SftpHandler>,
    shared: &StreamShared,
    watch: &ExitWatch,
) -> Option<ExitWatch> {
    shared.kill();
    drop(handle);
    (!watch.exited()).then(|| watch.clone())
}

/// A name lookup that did not produce addresses, with the lookup task when it
/// has not returned yet (stop or deadline).
struct ResolveFailure {
    failure: BrowserFailure,
    pending: Option<ExitWatch>,
}

impl From<ResolveFailure> for ConnectFailure {
    fn from(refused: ResolveFailure) -> Self {
        Self {
            failure: refused.failure,
            host_key: None,
            authentication_attempted: false,
            source_bytes: 0,
            pending: refused.pending.into_iter().collect(),
        }
    }
}

impl RusshTransport {
    async fn resolve(
        host: &str,
        port: u16,
        stop: &SftpStop,
        connect_by: Instant,
        expired: BrowserFailure,
    ) -> Result<Vec<SocketAddr>, ResolveFailure> {
        let refused = |failure, pending| ResolveFailure { failure, pending };
        if let Ok(address) = host.parse::<IpAddr>() {
            return Ok(vec![SocketAddr::new(address, port)]);
        }
        // getaddrinfo blocks: its task owns an exit guard, so an abandoned
        // lookup stays paid until it actually returns.
        let (watch, guard) = exit_pair(LiveResources {
            tasks: 1,
            ..LiveResources::default()
        });
        let name = host.to_owned();
        let lookup = tokio::task::spawn_blocking(move || {
            let _guard = guard;
            (name.as_str(), port)
                .to_socket_addrs()
                .map(|addresses| addresses.take(8).collect::<Vec<_>>())
        });
        match race(stop, connect_by, lookup).await {
            Raced::Done(Ok(Ok(addresses))) if !addresses.is_empty() => Ok(addresses),
            Raced::Done(_) => Err(refused(
                failure(BrowserErrorCode::EndpointUnavailable),
                None,
            )),
            Raced::Stopped => Err(refused(failure(BrowserErrorCode::Cancelled), Some(watch))),
            Raced::Expired => Err(refused(expired, Some(watch))),
        }
    }

    fn classify_handshake(
        error: &russh::Error,
        decision: Option<HostKeyDecision>,
    ) -> BrowserFailure {
        if decision.is_some_and(|decision| !decision.accepts()) {
            return failure(BrowserErrorCode::TrustChanged);
        }
        match error {
            russh::Error::NoCommonAlgo {
                kind: russh::AlgorithmKind::Key,
                theirs,
                ..
            } if !theirs.is_empty()
                && theirs.iter().all(|name| {
                    matches!(name.as_str(), "ssh-rsa" | "rsa-sha2-256" | "rsa-sha2-512")
                }) =>
            {
                let mut failure = failure(BrowserErrorCode::UnsupportedPath);
                failure.qualification_reason = Some(crate::workspace_browser::wire::BrowserQualificationReason::RsaHostKeyNotQualified);
                failure
            }
            russh::Error::NoCommonAlgo { .. } | russh::Error::UnknownAlgo => {
                failure(BrowserErrorCode::UnsupportedPath)
            }
            russh::Error::UnknownKey | russh::Error::WrongServerSig => {
                failure(BrowserErrorCode::TrustChanged)
            }
            error => Self::classify_session(error),
        }
    }

    fn classify_session(error: &russh::Error) -> BrowserFailure {
        match error {
            russh::Error::IO(_)
            | russh::Error::Disconnect
            | russh::Error::HUP
            | russh::Error::ConnectionTimeout
            | russh::Error::KeepaliveTimeout
            | russh::Error::InactivityTimeout
            | russh::Error::SendError
            | russh::Error::RecvError
            | russh::Error::Elapsed(_)
            | russh::Error::Join(_) => failure(BrowserErrorCode::EndpointUnavailable),
            _ => failure(BrowserErrorCode::Protocol),
        }
    }

    /// Authenticate with the Grant's material only. A key comes from its
    /// decryption task (started by the caller, so the caller keeps its watch)
    /// and is dropped right after the call (R7).
    async fn authenticate(
        handle: &mut Handle<SftpHandler>,
        grant: &SftpGrant,
        decode: Option<JoinHandle<Decoded>>,
    ) -> Result<(), BrowserFailure> {
        let result = match (&grant.secret, decode) {
            (SftpSecret::Password(password), _) => {
                handle
                    .authenticate_password(grant.username.clone(), password.as_str())
                    .await
            }
            (SftpSecret::PrivateKey { .. }, Some(decode)) => {
                let (decoded, guard) = decode
                    .await
                    .map_err(|_| failure(BrowserErrorCode::Protocol))?;
                // The task has ended; its key now lives in this future.
                drop(guard);
                let key = PrivateKeyWithHashAlg::new(Arc::new(decoded?), None);
                handle
                    .authenticate_publickey(grant.username.clone(), key)
                    .await
            }
            (SftpSecret::PrivateKey { .. }, None) => {
                return Err(failure(BrowserErrorCode::Protocol));
            }
        };
        match result {
            Ok(AuthResult::Success) => Ok(()),
            Ok(AuthResult::Failure { .. }) => Err(failure(BrowserErrorCode::Unauthorized)),
            Err(error) => Err(Self::classify_session(&error)),
        }
    }
}

impl SftpTransport for RusshTransport {
    type Connection = RusshConnection;

    async fn connect(
        &self,
        request: ConnectRequest<'_>,
    ) -> Result<RusshConnection, ConnectFailure> {
        let ConnectRequest {
            grant,
            limits,
            deadline,
            connect_deadline,
            stop,
            input_limit,
        } = request;
        let budget = (Instant::now() + limits.connect).min(connect_deadline);
        let (connect_by, expired) = if budget < deadline {
            (budget, failure(BrowserErrorCode::EndpointUnavailable))
        } else {
            (
                deadline,
                BrowserFailure {
                    qualification_reason: None,
                    omissions: Default::default(),
                    code: BrowserErrorCode::OperationExpired,
                    limiting_axis: Some(BrowserLimitReason::Deadline),
                },
            )
        };
        let addresses = Self::resolve(
            &grant.endpoint.host,
            grant.endpoint.port,
            stop,
            connect_by,
            expired.clone(),
        )
        .await?;
        let refused = |failure, host_key, source_bytes, pending: Vec<ExitWatch>| ConnectFailure {
            failure,
            host_key,
            authentication_attempted: false,
            source_bytes,
            pending,
        };
        let mut tcp = None;
        for address in addresses {
            match race(stop, connect_by, TcpStream::connect(address)).await {
                Raced::Done(Ok(stream)) => {
                    tcp = Some(stream);
                    break;
                }
                Raced::Done(Err(_)) => continue,
                Raced::Stopped => {
                    return Err(refused(
                        failure(BrowserErrorCode::Cancelled),
                        None,
                        0,
                        Vec::new(),
                    ));
                }
                Raced::Expired => return Err(refused(expired, None, 0, Vec::new())),
            }
        }
        let Some(tcp) = tcp else {
            return Err(refused(
                failure(BrowserErrorCode::EndpointUnavailable),
                None,
                0,
                Vec::new(),
            ));
        };
        let _ = tcp.set_nodelay(true);
        let (watch, guard) = exit_pair(LiveResources {
            sockets: 1,
            tasks: 1,
            ..LiveResources::default()
        });
        let shared = Arc::new(StreamShared::new(input_limit));
        let stream = TrackedStream {
            inner: tcp,
            shared: Arc::clone(&shared),
            _exit: guard,
        };
        let observation: Observation = Arc::default();
        let rekey_refused = Arc::new(AtomicBool::new(false));
        let handler = SftpHandler {
            pin: grant.pin.clone(),
            observation: Arc::clone(&observation),
            kex_rounds: 0,
            rekey_refused: Arc::clone(&rekey_refused),
        };
        let handshake = client::connect_stream(Arc::new(client_config(limits)), stream, handler);
        let mut handshake = std::pin::pin!(handshake);
        // A started handshake is never dropped: on stop or expiry the socket
        // is killed and the handshake polled to its (prompt) end.
        let (result, interrupted) = match race(stop, connect_by, &mut handshake).await {
            Raced::Done(result) => (result, None),
            Raced::Stopped => {
                shared.kill();
                (handshake.await, Some(failure(BrowserErrorCode::Cancelled)))
            }
            Raced::Expired => {
                shared.kill();
                (handshake.await, Some(expired.clone()))
            }
        };
        let host_key = lock(&observation).take();
        let decision = host_key.as_ref().map(|(_, decision)| *decision);
        let mut handle = match (result, interrupted) {
            (Ok(handle), None) => handle,
            (Ok(handle), Some(failure)) => {
                let pending = abort_session(handle, &shared, &watch);
                return Err(refused(
                    failure,
                    host_key,
                    shared.bytes_in(),
                    pending.into_iter().collect(),
                ));
            }
            (Err(error), interrupted) => {
                let failure = interrupted.unwrap_or_else(|| {
                    if shared.exhausted() {
                        protocol_input()
                    } else {
                        Self::classify_handshake(&error, decision)
                    }
                });
                shared.kill();
                let pending = (!watch.exited()).then_some(watch);
                return Err(refused(
                    failure,
                    host_key,
                    shared.bytes_in(),
                    pending.into_iter().collect(),
                ));
            }
        };
        let observed = match host_key {
            Some((observed, HostKeyDecision::Matched)) => observed,
            other => {
                // russh admits the exchange only through `check_server_key`;
                // without a recorded Matched decision the trust is unproven.
                let pending = abort_session(handle, &shared, &watch);
                return Err(refused(
                    failure(BrowserErrorCode::TrustChanged),
                    other,
                    shared.bytes_in(),
                    pending.into_iter().collect(),
                ));
            }
        };
        // Only after the host key matched: the key is decrypted for this
        // authentication, on a task the caller keeps paying for.
        let (decode_watch, decode) = match &grant.secret {
            SftpSecret::PrivateKey {
                openssh,
                passphrase,
            } => {
                let (watch, task) = spawn_key_decode(openssh, passphrase.as_ref());
                (Some(watch), Some(task))
            }
            SftpSecret::Password(_) => (None, None),
        };
        let authenticated = match race(
            stop,
            connect_by,
            Self::authenticate(&mut handle, grant, decode),
        )
        .await
        {
            Raced::Done(result) => result,
            Raced::Stopped => Err(failure(BrowserErrorCode::Cancelled)),
            Raced::Expired => Err(expired),
        };
        match authenticated {
            Ok(()) => Ok(RusshConnection {
                handle,
                shared,
                watch,
                rekey_refused,
                observed,
            }),
            Err(failure) => {
                let failure = if shared.exhausted() {
                    protocol_input()
                } else {
                    failure
                };
                let mut pending: Vec<ExitWatch> =
                    abort_session(handle, &shared, &watch).into_iter().collect();
                pending.extend(decode_watch.filter(|watch| !watch.exited()));
                Err(ConnectFailure {
                    failure,
                    host_key: Some((observed, HostKeyDecision::Matched)),
                    authentication_attempted: true,
                    source_bytes: shared.bytes_in(),
                    pending,
                })
            }
        }
    }
}

impl SftpConnection for RusshConnection {
    type Pipe = RusshPipe;

    fn observed_host_key(&self) -> Option<&ObservedHostKey> {
        Some(&self.observed)
    }

    async fn open_sftp(&mut self, deadline: Instant) -> Result<RusshPipe, BrowserFailure> {
        let expired = || BrowserFailure {
            qualification_reason: None,
            omissions: Default::default(),
            code: BrowserErrorCode::OperationExpired,
            limiting_axis: Some(BrowserLimitReason::Deadline),
        };
        let classify = |error: &russh::Error| {
            if self.shared.exhausted() {
                protocol_input()
            } else {
                RusshTransport::classify_session(error)
            }
        };
        let channel = match timeout_at(deadline, self.handle.channel_open_session()).await {
            Ok(Ok(channel)) => channel,
            Ok(Err(russh::Error::ChannelOpenFailure(_))) => {
                return Err(failure(BrowserErrorCode::EndpointUnavailable));
            }
            Ok(Err(error)) => return Err(classify(&error)),
            Err(_) => return Err(expired()),
        };
        match timeout_at(deadline, channel.request_subsystem(true, "sftp")).await {
            Ok(Ok(())) => Ok(RusshPipe { channel }),
            Ok(Err(error)) => Err(classify(&error)),
            Err(_) => Err(expired()),
        }
    }

    fn source_bytes(&self) -> u64 {
        self.shared.bytes_in()
    }

    fn sent_bytes(&self) -> u64 {
        self.shared.bytes_out()
    }

    fn set_input_limit(&self, limit: u64) {
        self.shared.set_input_limit(limit);
    }

    fn set_traffic_limit(&self, limit: u64) {
        self.shared.set_traffic_limit(limit);
    }

    fn pause(&self) -> Traffic {
        self.shared.pause()
    }

    fn resume(&self) {
        self.shared.resume();
    }

    fn fault(&self) -> Option<BrowserFailure> {
        if self.shared.exhausted() {
            Some(protocol_input())
        } else if self.rekey_refused.load(Ordering::SeqCst) {
            Some(failure(BrowserErrorCode::Protocol))
        } else {
            None
        }
    }

    fn live(&self) -> LiveResources {
        self.watch.live()
    }

    async fn close(self, disconnect: Option<Instant>) -> Closed {
        let mut handle = self.handle;
        // A DISCONNECT is sent only before its deadline: `timeout_at` would
        // still poll an immediately ready send after it.
        if let Some(by) = disconnect.filter(|by| Instant::now() < *by) {
            let sent = timeout_at(by, handle.disconnect(Disconnect::ByApplication, "", "")).await;
            if matches!(sent, Ok(Ok(()))) {
                // The server ends the session; observed only until `by`.
                let _ = timeout_at(by, &mut handle).await;
            }
        }
        // Final counts: nothing moves once paused, then the socket is killed.
        let moved = self.shared.pause();
        let unexited = abort_session(handle, &self.shared, &self.watch);
        Closed {
            unexited,
            bytes_in: moved.received,
            bytes_out: moved.sent,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::super::credential::tests::{binding, generated_key_with_rounds, material};
    use super::super::credential::{self, SftpEndpoint};
    use super::super::trust::HostKeyPin;
    use super::*;

    /// A local peer that writes `bytes` (or forever, `None`) after `prefix`.
    async fn flood(prefix: Vec<u8>, packet: Vec<u8>, total: Option<usize>) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let Ok((mut peer, _)) = listener.accept().await else {
                return;
            };
            if peer.write_all(&prefix).await.is_err() {
                return;
            }
            let mut written = 0;
            while total.is_none_or(|total| written < total) {
                if peer.write_all(&packet).await.is_err() {
                    return;
                }
                written += packet.len();
            }
            // Keep the connection open until the client goes away.
            let mut sink = [0u8; 1024];
            while matches!(peer.read(&mut sink).await, Ok(read) if read > 0) {}
        });
        address
    }

    #[tokio::test]
    async fn reads_never_pass_the_input_allowance_and_excess_ends_the_stream() {
        let address = flood(Vec::new(), vec![7u8; 4096], Some(256 * 1024)).await;
        let inner = TcpStream::connect(address).await.unwrap();
        let shared = Arc::new(StreamShared::new(10_000));
        let (watch, guard) = exit_pair(LiveResources::default());
        let mut stream = TrackedStream {
            inner,
            shared: Arc::clone(&shared),
            _exit: guard,
        };
        let mut buffer = vec![0u8; 64 * 1024];
        let mut total = 0;
        while total < 10_000 {
            let read = stream.read(&mut buffer).await.unwrap();
            assert!(read > 0);
            total += read;
        }
        assert_eq!((total, shared.bytes_in()), (10_000, 10_000));
        // A larger grant is honoured exactly too.
        shared.set_input_limit(20_000);
        while total < 20_000 {
            total += stream.read(&mut buffer).await.unwrap();
        }
        assert_eq!(shared.bytes_in(), 20_000);
        // Waiting input past the allowance: nothing more is consumed and the
        // stream ends.
        let error = stream.read(&mut buffer).await.unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Other);
        assert!(shared.exhausted());
        assert_eq!(shared.bytes_in(), 20_000);
        assert!(
            stream.read(&mut buffer).await.is_err(),
            "the stream stays dead"
        );
        drop(stream);
        assert!(watch.exited());
    }

    #[tokio::test]
    async fn a_paused_stream_moves_nothing_until_resumed() {
        // Cleanup pauses the stream between tickets: waiting input is not
        // read and nothing is written (no error, nothing killed) until it
        // resumes, and the count `pause` returns stays final meanwhile.
        let address = flood(Vec::new(), vec![7u8; 1024], Some(64 * 1024)).await;
        let inner = TcpStream::connect(address).await.unwrap();
        let shared = Arc::new(StreamShared::new(u64::MAX));
        let (_watch, guard) = exit_pair(LiveResources::default());
        let mut stream = TrackedStream {
            inner,
            shared: Arc::clone(&shared),
            _exit: guard,
        };
        let mut buffer = vec![0u8; 4096];
        let read = stream.read(&mut buffer).await.unwrap() as u64;
        assert!(read > 0);
        let paused = shared.pause();
        assert_eq!(
            paused,
            Traffic {
                sent: 0,
                received: read
            }
        );
        let wait = Duration::from_millis(100);
        assert!(
            tokio::time::timeout(wait, stream.read(&mut buffer))
                .await
                .is_err(),
            "a read waits while paused"
        );
        assert!(
            tokio::time::timeout(wait, stream.write(b"ping"))
                .await
                .is_err(),
            "a write waits while paused"
        );
        assert_eq!(shared.pause(), paused, "nothing moved");
        assert!(!shared.exhausted());
        shared.resume();
        assert!(stream.read(&mut buffer).await.unwrap() > 0);
        assert_eq!(stream.write(b"ping").await.unwrap(), 4);
        let resumed = shared.pause();
        assert!(resumed.received > paused.received && resumed.sent == 4);
    }

    /// One unencrypted SSH packet (before NEWKEYS: no MAC, block size 8).
    fn plain_packet(payload: &[u8]) -> Vec<u8> {
        let mut padding = 8 - (5 + payload.len()) % 8;
        if padding < 4 {
            padding += 8;
        }
        let length = (1 + payload.len() + padding) as u32;
        let mut packet = length.to_be_bytes().to_vec();
        packet.push(padding as u8);
        packet.extend_from_slice(payload);
        packet.extend(std::iter::repeat_n(0u8, padding));
        packet
    }

    fn grant_for(address: SocketAddr, secret: SftpSecret, pin: Option<HostKeyPin>) -> SftpGrant {
        let mut material = material(secret);
        material.endpoint = SftpEndpoint {
            host: address.ip().to_string(),
            port: address.port(),
        };
        material.host_key = pin;
        credential::admit(material, &binding()).unwrap()
    }

    #[tokio::test]
    async fn a_handshake_flood_ends_at_the_handshake_allowance() {
        // A server that never finishes key exchange and floods SSH_MSG_IGNORE
        // (legal at any time without strict kex): russh would read it until
        // the connect budget; the allowance ends it after 64 KiB.
        let mut ignore = vec![2u8];
        ignore.extend_from_slice(&(16_000u32).to_be_bytes());
        ignore.extend(std::iter::repeat_n(b'i', 16_000));
        let address = flood(b"SSH-2.0-flood\r\n".to_vec(), plain_packet(&ignore), None).await;
        let grant = grant_for(
            address,
            SftpSecret::Password(Zeroizing::new("pw".into())),
            None,
        );
        let stop = SftpStop::new();
        let started = Instant::now();
        let outcome = RusshTransport
            .connect(ConnectRequest {
                grant: &grant,
                limits: &TransportLimits::PROTOTYPE,
                deadline: started + Duration::from_secs(30),
                connect_deadline: started + TransportLimits::PROTOTYPE.connect,
                stop: &stop,
                input_limit: 64 * 1024,
            })
            .await;
        let Err(failure) = outcome else {
            panic!("the flood cannot complete a handshake");
        };
        assert_eq!(failure.failure, protocol_input());
        assert!(
            failure.source_bytes <= 64 * 1024,
            "{}",
            failure.source_bytes
        );
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "not the connect budget"
        );
        assert!(!failure.authentication_attempted);
        for watch in failure.pending {
            tokio::time::timeout(Duration::from_secs(5), watch.wait())
                .await
                .expect("the killed session exits");
        }
    }

    #[tokio::test]
    async fn an_abandoned_key_decode_stays_paid_until_it_ends() {
        // 16 rounds: ~0.1 s of release CPU, ~0.4 s in a debug build; the
        // caller stops waiting at once (as `race` does on stop or deadline).
        let text = generated_key_with_rounds(Algorithm::Ed25519, Some("pw"), 16);
        let passphrase = Zeroizing::new("pw".to_owned());
        let (watch, task) = spawn_key_decode(&text, Some(&passphrase));
        drop(task);
        assert!(
            !watch.exited(),
            "dropping the join handle does not end the work"
        );
        let live = watch.live();
        assert_eq!(live.tasks, 1);
        assert!(
            live.bytes >= (text.len() + passphrase.len()) as u64,
            "the task's secret copies stay paid"
        );
        tokio::time::timeout(Duration::from_secs(30), watch.wait())
            .await
            .expect("the decode ends on its own");
        assert_eq!(watch.live(), LiveResources::default());
        // Consumed normally, the guard travels with the key and is released
        // by the consumer.
        let (watch, task) = spawn_key_decode(&text, Some(&passphrase));
        let (decoded, guard) = task.await.unwrap();
        assert!(decoded.is_ok());
        assert!(!watch.exited(), "still owned until the output is consumed");
        drop(guard);
        assert!(watch.exited());
    }
}

/// Review regressions over a real russh server on a local TCP port (no
/// container): a queued key decryption cut off by its connect budget, the
/// cleanup traffic bound against russh's automatic replies, and the pause
/// between cleanup tickets. The server's traffic starts only once the SFTP
/// channel is in use, so nothing depends on scheduling.
#[cfg(test)]
mod review_regressions {
    use std::net::Ipv4Addr;
    use std::time::Duration;

    use tokio::net::TcpListener;

    use super::super::account::{ConnectionReservation, OperationRemainder, park_until_all_exit};
    use super::super::credential::tests::{binding, generated_key, material, with_kdf_rounds};
    use super::super::credential::{self, SftpEndpoint, SftpMaterial, SftpSecret};
    use super::super::engine::Engine;
    use super::super::tests::{self as fixtures, OsRng, TestAuthority};
    use super::super::trust::HostKeyPin;
    use super::super::wire::{self, ProtocolLimits};
    use super::super::{
        BrowserClock, MonotonicBrowserClock, SftpBindingSource, SftpDriver, SftpDriverConfig,
    };
    use super::*;
    use crate::workspace_browser::contract::{
        BindingRevision, CapabilityEpoch, CleanupAction, CleanupTicket, CompletionDecision,
        DispatchTicket, DriverStep, EnumerationStart, FinishReason, NamespaceDriver,
        NamespaceOperation, NamespaceWork, NativeScope, OperationAuthority, OperationId,
        OperationSlice, RequestIntent, RequestOutcome, RetainedOwnership, Settlement,
        SettlementFacts, TicketRefusal, WorkCost,
    };

    /// Rejects every authentication and channel (russh's defaults).
    struct Refusing;

    impl russh::server::Handler for Refusing {
        type Error = russh::Error;
    }

    /// Accepts a password and the `sftp` subsystem, answers OPENDIR with a
    /// handle, READDIR with EOF and CLOSE with OK, and never closes the
    /// channel on EOF. From the SFTP CLOSE request or the client's EOF on
    /// (cleanup only: never while the client authenticates, where russh's
    /// client rejects any other message), it keeps opening session channels
    /// towards the client, which russh's client refuses on its own
    /// (CHANNEL_OPEN_FAILURE): automatic traffic both ways for as long as the
    /// client reads.
    #[derive(Default)]
    struct Pinging {
        channels: Vec<russh::Channel<russh::server::Msg>>,
        pinging: bool,
    }

    impl Pinging {
        fn start_pinging(&mut self, session: &russh::server::Session) {
            if std::mem::replace(&mut self.pinging, true) {
                return;
            }
            let handle = session.handle();
            tokio::spawn(async move {
                // Each open waits for the client's refusal; the loop ends
                // with the session.
                while let Err(russh::Error::ChannelOpenFailure(_)) =
                    handle.channel_open_session().await
                {}
            });
        }
    }

    impl russh::server::Handler for Pinging {
        type Error = russh::Error;

        async fn auth_password(
            &mut self,
            _: &str,
            _: &str,
        ) -> Result<russh::server::Auth, Self::Error> {
            Ok(russh::server::Auth::Accept)
        }

        async fn channel_open_session(
            &mut self,
            channel: russh::Channel<russh::server::Msg>,
            reply: russh::server::ChannelOpenHandle,
            _: &mut russh::server::Session,
        ) -> Result<(), Self::Error> {
            reply.accept().await;
            self.channels.push(channel);
            Ok(())
        }

        async fn subsystem_request(
            &mut self,
            channel: russh::ChannelId,
            _: &str,
            session: &mut russh::server::Session,
        ) -> Result<(), Self::Error> {
            session.channel_success(channel)?;
            Ok(())
        }

        async fn data(
            &mut self,
            channel: russh::ChannelId,
            data: &[u8],
            session: &mut russh::server::Session,
        ) -> Result<(), Self::Error> {
            let mut offset = 0;
            while offset + 5 <= data.len() {
                let length =
                    u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap()) as usize;
                if offset + 4 + length > data.len() {
                    break;
                }
                let request = &data[offset..offset + 4 + length];
                let kind = request[4];
                if kind == wire::FXP_INIT {
                    session.data(channel, vec![0, 0, 0, 5, 2, 0, 0, 0, 3])?;
                } else {
                    let id = u32::from_be_bytes(request[5..9].try_into().unwrap());
                    let response = match kind {
                        wire::FXP_OPENDIR => fixtures::handle(id, b"h"),
                        wire::FXP_READDIR => fixtures::status(id, wire::FX_EOF),
                        wire::FXP_CLOSE => fixtures::status(id, wire::FX_OK),
                        _ => fixtures::status(id, wire::FX_FAILURE),
                    };
                    session.data(channel, response)?;
                    if kind == wire::FXP_CLOSE {
                        self.start_pinging(session);
                    }
                }
                offset += 4 + length;
            }
            Ok(())
        }

        async fn channel_eof(
            &mut self,
            _: russh::ChannelId,
            session: &mut russh::server::Session,
        ) -> Result<(), Self::Error> {
            self.start_pinging(session);
            Ok(())
        }
    }

    /// One russh server connection on 127.0.0.1 and the pin of its host key.
    /// No keepalive: a server keepalive would race the client's
    /// authentication (russh's client rejects it there), so test traffic
    /// starts from the handler, after the SFTP channel is in use.
    async fn serve<H: russh::server::Handler + Send + 'static>(
        handler: H,
    ) -> (SocketAddr, HostKeyPin, tokio::task::JoinHandle<()>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let address = listener.local_addr().unwrap();
        let server_key = PrivateKey::random(&mut OsRng, Algorithm::Ed25519).unwrap();
        let pin = HostKeyPin::confirm(&trust::observe_public_key(server_key.public_key()).unwrap());
        let config = Arc::new(russh::server::Config {
            keys: vec![server_key],
            auth_rejection_time: Duration::ZERO,
            ..Default::default()
        });
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            if let Ok(session) = russh::server::run_stream(config, stream, handler).await {
                let _ = session.await;
            }
        });
        (address, pin, server)
    }

    fn material_for(address: SocketAddr, secret: SftpSecret, pin: HostKeyPin) -> SftpMaterial {
        let mut value = material(secret);
        value.endpoint = SftpEndpoint {
            host: address.ip().to_string(),
            port: address.port(),
        };
        value.host_key = Some(pin);
        value
    }

    #[test]
    fn a_queued_key_decryption_cut_off_by_its_connect_budget_stays_paid() {
        // The only blocking thread is busy, so the key decryption is still
        // queued when the 1 s connect budget ends and its join handle is
        // dropped. It stays paid (task, secret copies and the connection
        // permit parked on it) until it has actually run and ended.
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(1)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let (address, pin, server) = serve(Refusing).await;
            let key = with_kdf_rounds(&generated_key(Algorithm::Ed25519, Some("pass")), 32);
            let secret = SftpSecret::PrivateKey {
                openssh: key,
                passphrase: Some(Zeroizing::new("pass".into())),
            };
            let grant = credential::admit(material_for(address, secret, pin), &binding()).unwrap();
            let (release, released) = std::sync::mpsc::channel::<()>();
            let (started, running) = tokio::sync::oneshot::channel();
            let blocker = tokio::task::spawn_blocking(move || {
                started.send(()).unwrap();
                released.recv().unwrap();
            });
            running.await.unwrap();
            let limits = TransportLimits {
                // Ample for the handshake under parallel load; the
                // decryption cannot start before the budget ends.
                connect: Duration::from_secs(1),
                ..TransportLimits::PROTOTYPE
            };
            let stop = SftpStop::new();
            let outcome = RusshTransport
                .connect(ConnectRequest {
                    grant: &grant,
                    limits: &limits,
                    deadline: Instant::now() + Duration::from_secs(5),
                    connect_deadline: Instant::now() + limits.connect,
                    stop: &stop,
                    input_limit: 64 * 1024,
                })
                .await;
            let permits = Arc::new(tokio::sync::Semaphore::new(1));
            let permit = Arc::clone(&permits).acquire_owned().await.unwrap();
            let failure = outcome.err().expect("the connect budget ends first");
            let parked = park_until_all_exit(
                &failure.pending,
                Box::new(ConnectionReservation::new(permit)),
            );
            let remainder = OperationRemainder::new(failure.pending, vec![Box::new(parked)]);
            let before = remainder.live_resources();
            let available_before = permits.available_permits();
            // Queued behind the decryption on the single blocking thread.
            let sentinel = tokio::task::spawn_blocking(std::time::Instant::now);
            let released_at = std::time::Instant::now();
            release.send(()).unwrap();
            let after_decode = sentinel.await.unwrap();
            blocker.await.unwrap();
            server.await.unwrap();
            assert!(failure.authentication_attempted);
            assert!(matches!(
                failure.host_key,
                Some((_, HostKeyDecision::Matched))
            ));
            assert!(before.tasks >= 1, "the queued decryption stays paid");
            assert!(before.bytes > 0, "with its secret copies");
            assert_eq!(before.permits, 1, "and the permit, once");
            assert_eq!(available_before, 0);
            assert!(
                after_decode.duration_since(released_at) > Duration::from_millis(50),
                "the decryption still ran after connect returned"
            );
            assert_eq!(remainder.live_resources(), LiveResources::default());
            assert_eq!(
                permits.available_permits(),
                1,
                "released by the actual exit"
            );
        });
    }

    #[tokio::test]
    async fn the_cleanup_traffic_bound_covers_automatic_replies() {
        // On the client's EOF the peer keeps the channel open and keeps
        // opening channels towards the client, which russh refuses on its
        // own. Under a 16 KiB both-way bound the retirement's wait ends at the
        // bound, with every byte read and written counted.
        let (address, pin, server) = serve(Pinging::default()).await;
        let grant = credential::admit(
            material_for(
                address,
                SftpSecret::Password(Zeroizing::new("pw".into())),
                pin,
            ),
            &binding(),
        )
        .unwrap();
        let stop = SftpStop::new();
        let Ok(mut connection) = RusshTransport
            .connect(ConnectRequest {
                grant: &grant,
                limits: &TransportLimits::PROTOTYPE,
                deadline: Instant::now() + Duration::from_secs(5),
                connect_deadline: Instant::now() + TransportLimits::PROTOTYPE.connect,
                stop: &stop,
                input_limit: 64 * 1024,
            })
            .await
        else {
            panic!("connect to the local russh server");
        };
        connection.set_input_limit(u64::MAX);
        let pipe = connection
            .open_sftp(Instant::now() + Duration::from_secs(2))
            .await
            .unwrap();
        let engine = Engine::start(
            pipe,
            ProtocolLimits::PROTOTYPE,
            Instant::now() + Duration::from_secs(2),
        )
        .await
        .unwrap();
        let start = connection.source_bytes() + connection.sent_bytes();
        let bound = 16 * 1024;
        connection.set_traffic_limit(start + bound);
        let started = Instant::now();
        let retired = engine
            .retire(
                Instant::now() + Duration::from_secs(2),
                Instant::now() + Duration::from_secs(3),
                2,
            )
            .await;
        let closed = connection.close(None).await;
        server.await.unwrap();
        let moved = closed.bytes_in + closed.bytes_out - start;
        assert!(retired.eof_sent);
        assert!(
            moved <= bound,
            "{moved} bytes moved under a {bound}-byte bound"
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the bound, not the 2 s wait, ended it"
        );
    }

    struct Loopback {
        address: SocketAddr,
        pin: HostKeyPin,
    }

    impl SftpBindingSource for Loopback {
        async fn acquire(&self, _: &BindingRevision) -> Result<SftpMaterial, BrowserFailure> {
            Ok(material_for(
                self.address,
                SftpSecret::Password(Zeroizing::new("pw".into())),
                self.pin.clone(),
            ))
        }

        fn report_host_key(&self, _: &BindingRevision, _: &ObservedHostKey, _: HostKeyDecision) {}
    }

    struct SlowAuthentication;

    impl russh::server::Handler for SlowAuthentication {
        type Error = russh::Error;

        async fn auth_password(
            &mut self,
            _: &str,
            _: &str,
        ) -> Result<russh::server::Auth, Self::Error> {
            tokio::time::sleep(Duration::from_millis(500)).await;
            Ok(russh::server::Auth::Accept)
        }
    }

    #[tokio::test]
    async fn driver_distinguishes_connect_timeout_from_wall_expiry() {
        for (connect, wall, expected) in [
            (
                Duration::from_millis(50),
                Duration::from_secs(30),
                BrowserErrorCode::EndpointUnavailable,
            ),
            (
                Duration::from_secs(30),
                Duration::from_millis(50),
                BrowserErrorCode::OperationExpired,
            ),
        ] {
            let (address, pin, server) = serve(SlowAuthentication).await;
            let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
            let driver = SftpDriver::new(
                SftpDriverConfig::prototype(binding(), CapabilityEpoch(1)),
                Loopback { address, pin },
                RusshTransport,
                Arc::clone(&clock),
            )
            .unwrap();
            let authority = Arc::new(TestAuthority::new(clock));
            let mut limits = fixtures::slice_limits();
            limits.connect = connect;
            limits.wall = wall;
            let stop = driver.new_stop_handle(OperationId(1));
            let prepared = driver
                .prepare(
                    fixtures::request(1, b"/", NativeScope::Directory, limits),
                    stop.clone(),
                )
                .await
                .unwrap();
            let mut operation = driver
                .begin(
                    prepared.into_operation().unwrap(),
                    NamespaceWork::Enumerate(EnumerationStart::Beginning),
                    stop,
                    authority.clone(),
                )
                .ok()
                .unwrap();
            let DriverStep::Failed(failure) = operation.next(fixtures::demand()).await else {
                panic!("expected timeout")
            };
            assert_eq!(failure.code, expected);
            operation.finish(FinishReason::Failed(failure)).await;
            server.abort();
        }
    }

    #[tokio::test]
    async fn driver_finish_keeps_all_cleanup_traffic_within_its_allowance() {
        // Re-review reproduction: the production prepare → begin → next →
        // finish path against a real russh peer that pings the client from
        // its CLOSE on (refused channel opens, answered by russh on its own),
        // tickets and Slice both allowing 16,384 cleanup bytes. Everything the
        // cleanup read and wrote, automatic replies included, stays within it.
        let (address, pin, server) = serve(Pinging::default()).await;
        let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
        let driver = SftpDriver::new(
            SftpDriverConfig::prototype(binding(), CapabilityEpoch(1)),
            Loopback { address, pin },
            RusshTransport,
            Arc::clone(&clock),
        )
        .unwrap();
        let mut authority = TestAuthority::new(clock);
        authority.ticket_allowance.bytes = 16_384;
        let authority = Arc::new(authority);
        let mut requested =
            fixtures::request(1, b"/", NativeScope::Directory, fixtures::slice_limits());
        requested.cleanup.bytes = 16_384;
        let stop = driver.new_stop_handle(OperationId(1));
        let prepared = driver.prepare(requested, stop.clone()).await.unwrap();
        let mut operation = driver
            .begin(
                prepared.into_operation().unwrap(),
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                Arc::clone(&authority) as Arc<dyn OperationAuthority>,
            )
            .ok()
            .unwrap();
        assert!(matches!(
            operation.next(fixtures::demand()).await,
            DriverStep::End(_)
        ));
        let settlement = operation.finish(FinishReason::End).await.settlement;
        server.await.unwrap();
        let cleanup = authority.cleanup_cost();
        let moved = cleanup.cleanup_bytes + cleanup.late_bytes;
        assert!(moved <= 16_384, "cleanup moved {moved} bytes: {cleanup:?}");
        assert_eq!(
            (
                settlement.facts.cost.cleanup_bytes,
                settlement.facts.cost.late_bytes
            ),
            (cleanup.cleanup_bytes, cleanup.late_bytes),
            "settled as the tickets were charged"
        );
        assert_eq!(authority.outstanding_dispatches(), 0);
    }

    /// The real transport, keeping the connection's stream so a test can
    /// watch its traffic.
    struct Watched {
        stream: Arc<Mutex<Option<Arc<StreamShared>>>>,
    }

    impl SftpTransport for Watched {
        type Connection = RusshConnection;

        async fn connect(
            &self,
            request: ConnectRequest<'_>,
        ) -> Result<RusshConnection, ConnectFailure> {
            let connection = RusshTransport.connect(request).await?;
            *lock(&self.stream) = Some(Arc::clone(&connection.shared));
            Ok(connection)
        }
    }

    /// The test authority, except that admitting `CloseOwnedChannel` takes
    /// 150 ms (a descheduled operation thread) and is then refused or
    /// granted; it records what the stream moved meanwhile.
    struct SlowChannelTicket {
        inner: TestAuthority,
        stream: Arc<Mutex<Option<Arc<StreamShared>>>>,
        refuse: bool,
        moved_while_admitting: AtomicU64,
    }

    impl OperationAuthority for SlowChannelTicket {
        fn clock(&self) -> &dyn crate::workspace_browser::contract::BrowserClock {
            self.inner.clock()
        }
        fn admit_delivery(
            &self,
            ticket: &crate::workspace_browser::contract::DispatchTicket,
        ) -> Result<(), Box<crate::workspace_browser::contract::RefusedResult>> {
            self.inner.admit_delivery(ticket)
        }

        fn admit_request(
            &self,
            operation: &OperationSlice,
            intent: RequestIntent,
        ) -> Result<DispatchTicket, BrowserFailure> {
            self.inner.admit_request(operation, intent)
        }

        fn complete_request(
            &self,
            ticket: DispatchTicket,
            outcome: RequestOutcome,
        ) -> CompletionDecision {
            self.inner.complete_request(ticket, outcome)
        }

        fn admit_cleanup(
            &self,
            operation: OperationId,
            action: CleanupAction,
        ) -> Result<CleanupTicket, BrowserFailure> {
            if action == CleanupAction::CloseOwnedChannel {
                let stream = lock(&self.stream).clone().expect("connected");
                let before = stream.traffic();
                std::thread::sleep(Duration::from_millis(150));
                self.moved_while_admitting
                    .store(stream.traffic() - before, Ordering::SeqCst);
                if self.refuse {
                    return Err(BrowserFailure {
                        qualification_reason: None,
                        omissions: Default::default(),
                        code: BrowserErrorCode::Limit,
                        limiting_axis: Some(BrowserLimitReason::ResourceCapacity),
                    });
                }
            }
            self.inner.admit_cleanup(operation, action)
        }

        fn complete_cleanup(
            &self,
            ticket: CleanupTicket,
            cost: WorkCost,
        ) -> Result<(), TicketRefusal> {
            self.inner.complete_cleanup(ticket, cost)
        }

        fn settle_operation(
            &self,
            operation: OperationId,
            facts: SettlementFacts,
            remaining: Option<Box<dyn RetainedOwnership>>,
        ) -> Settlement {
            self.inner.settle_operation(operation, facts, remaining)
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 3)]
    async fn nothing_moves_while_no_cleanup_ticket_is_live() {
        // Re-review 3 (P1): the peer pings the client from its CLOSE on. The
        // CloseOwnedHandle ticket completes, then admitting CloseOwnedChannel
        // takes 150 ms and is refused or granted. The connection is paused
        // between tickets: nothing moves until a ticket is admitted (before,
        // the old ticket's allowance kept it open and a refusal left that
        // traffic unaccounted), and every cleanup byte is charged to a ticket.
        for refuse in [true, false] {
            let (address, pin, server) = serve(Pinging::default()).await;
            let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
            let stream = Arc::new(Mutex::new(None));
            let driver = SftpDriver::new(
                SftpDriverConfig::prototype(binding(), CapabilityEpoch(1)),
                Loopback { address, pin },
                Watched {
                    stream: Arc::clone(&stream),
                },
                Arc::clone(&clock),
            )
            .unwrap();
            let mut inner = TestAuthority::new(clock);
            // Ample allowances: only the pause, never a bound, keeps the
            // waiting traffic out.
            inner.ticket_allowance.bytes = 1 << 20;
            let authority = Arc::new(SlowChannelTicket {
                inner,
                stream,
                refuse,
                moved_while_admitting: AtomicU64::new(u64::MAX),
            });
            let mut requested =
                fixtures::request(1, b"/", NativeScope::Directory, fixtures::slice_limits());
            requested.cleanup.bytes = 1 << 20;
            let stop = driver.new_stop_handle(OperationId(1));
            let prepared = driver.prepare(requested, stop.clone()).await.unwrap();
            let mut operation = driver
                .begin(
                    prepared.into_operation().unwrap(),
                    NamespaceWork::Enumerate(EnumerationStart::Beginning),
                    stop,
                    Arc::clone(&authority) as Arc<dyn OperationAuthority>,
                )
                .ok()
                .unwrap();
            assert!(matches!(
                operation.next(fixtures::demand()).await,
                DriverStep::End(_)
            ));
            let settlement = operation.finish(FinishReason::End).await.settlement;
            server.await.unwrap();
            assert_eq!(
                authority.moved_while_admitting.load(Ordering::SeqCst),
                0,
                "refuse={refuse}: traffic moved while no cleanup ticket was live"
            );
            let charged = authority.inner.cleanup_cost();
            assert_eq!(
                (
                    settlement.facts.cost.cleanup_bytes,
                    settlement.facts.cost.late_bytes
                ),
                (charged.cleanup_bytes, charged.late_bytes),
                "refuse={refuse}: every cleanup byte is charged to a ticket"
            );
            assert_eq!(authority.inner.outstanding_dispatches(), 0);
        }
    }
    use crate::workspace_browser::contract as phase_contract;

    struct PhaseProbeTransport {
        stream: Arc<Mutex<Option<Arc<StreamShared>>>>,
    }

    impl SftpTransport for PhaseProbeTransport {
        type Connection = RusshConnection;
        async fn connect(
            &self,
            request: ConnectRequest<'_>,
        ) -> Result<Self::Connection, ConnectFailure> {
            let connection = RusshTransport.connect(request).await?;
            *self.stream.lock().unwrap() = Some(Arc::clone(&connection.shared));
            Ok(connection)
        }
    }

    struct PhaseProbeAuthority {
        inner: TestAuthority,
        stream: Arc<Mutex<Option<Arc<StreamShared>>>>,
        gap_traffic: AtomicU64,
        handle_ticket_completed: AtomicBool,
    }

    impl OperationAuthority for PhaseProbeAuthority {
        fn clock(&self) -> &dyn crate::workspace_browser::contract::BrowserClock {
            self.inner.clock()
        }
        fn admit_delivery(
            &self,
            ticket: &crate::workspace_browser::contract::DispatchTicket,
        ) -> Result<(), Box<crate::workspace_browser::contract::RefusedResult>> {
            self.inner.admit_delivery(ticket)
        }

        fn admit_request(
            &self,
            operation: &phase_contract::OperationSlice,
            intent: phase_contract::RequestIntent,
        ) -> Result<phase_contract::DispatchTicket, BrowserFailure> {
            self.inner.admit_request(operation, intent)
        }
        fn complete_request(
            &self,
            ticket: phase_contract::DispatchTicket,
            outcome: phase_contract::RequestOutcome,
        ) -> phase_contract::CompletionDecision {
            self.inner.complete_request(ticket, outcome)
        }
        fn admit_cleanup(
            &self,
            operation: OperationId,
            action: phase_contract::CleanupAction,
        ) -> Result<phase_contract::CleanupTicket, BrowserFailure> {
            if action == phase_contract::CleanupAction::CloseOwnedChannel {
                assert!(self.handle_ticket_completed.load(Ordering::SeqCst));
                let stream = self.stream.lock().unwrap().as_ref().unwrap().clone();
                let before = stream.traffic();
                // Simulate the operation's thread being descheduled during
                // the next short authority call. No new ticket exists and
                // the preceding handle ticket was already completed.
                std::thread::sleep(Duration::from_millis(150));
                self.gap_traffic
                    .store(stream.traffic() - before, Ordering::SeqCst);
                return Err(BrowserFailure {
                    qualification_reason: None,
                    omissions: Default::default(),
                    code: crate::workspace_browser::wire::BrowserErrorCode::Limit,
                    limiting_axis: Some(
                        crate::workspace_browser::wire::BrowserLimitReason::ResourceCapacity,
                    ),
                });
            }
            self.inner.admit_cleanup(operation, action)
        }
        fn complete_cleanup(
            &self,
            ticket: phase_contract::CleanupTicket,
            cost: phase_contract::WorkCost,
        ) -> Result<(), phase_contract::TicketRefusal> {
            if ticket.action == phase_contract::CleanupAction::CloseOwnedHandle {
                self.handle_ticket_completed.store(true, Ordering::SeqCst);
            }
            self.inner.complete_cleanup(ticket, cost)
        }
        fn settle_operation(
            &self,
            operation: OperationId,
            facts: phase_contract::SettlementFacts,
            remaining: Option<Box<dyn phase_contract::RetainedOwnership>>,
        ) -> phase_contract::Settlement {
            self.inner.settle_operation(operation, facts, remaining)
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 3)]
    async fn traffic_pauses_between_a_consumed_and_a_refused_cleanup_ticket() {
        let (address, pin, server) = serve(Pinging::default()).await;
        let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
        let stream = Arc::new(Mutex::new(None));
        let driver = SftpDriver::new(
            SftpDriverConfig::prototype(binding(), CapabilityEpoch(1)),
            Loopback { address, pin },
            PhaseProbeTransport {
                stream: Arc::clone(&stream),
            },
            Arc::clone(&clock),
        )
        .unwrap();
        let mut inner = TestAuthority::new(clock);
        inner.ticket_allowance.bytes = 16_384;
        let authority = Arc::new(PhaseProbeAuthority {
            inner,
            stream,
            gap_traffic: AtomicU64::new(0),
            handle_ticket_completed: AtomicBool::new(false),
        });
        let mut requested =
            fixtures::request(1, b"/", NativeScope::Directory, fixtures::slice_limits());
        requested.cleanup.bytes = 16_384;
        let stop = driver.new_stop_handle(OperationId(1));
        let prepared = driver.prepare(requested, stop.clone()).await.unwrap();
        let mut operation = driver
            .begin(
                prepared.into_operation().unwrap(),
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                Arc::clone(&authority) as Arc<dyn OperationAuthority>,
            )
            .ok()
            .unwrap();
        assert!(matches!(
            operation.next(fixtures::demand()).await,
            DriverStep::End(_)
        ));
        let settlement = operation.finish(FinishReason::End).await.settlement;
        server.await.unwrap();
        assert_eq!(
            authority.gap_traffic.load(Ordering::SeqCst),
            0,
            "traffic moved after the previous cleanup ticket was consumed, while the next ticket was not granted (and was then refused); cleanup charged={:?}; settlement cost={:?}",
            authority.inner.cleanup_cost(),
            settlement.facts.cost,
        );
    }

    struct ExpiredResumeTransport {
        expired: Arc<AtomicBool>,
        moved: Arc<AtomicU64>,
    }
    struct ExpiredResumeConnection {
        inner: RusshConnection,
        expired: Arc<AtomicBool>,
        moved: Arc<AtomicU64>,
    }
    impl SftpTransport for ExpiredResumeTransport {
        type Connection = ExpiredResumeConnection;
        async fn connect(
            &self,
            request: ConnectRequest<'_>,
        ) -> Result<Self::Connection, ConnectFailure> {
            Ok(ExpiredResumeConnection {
                inner: RusshTransport.connect(request).await?,
                expired: Arc::clone(&self.expired),
                moved: Arc::clone(&self.moved),
            })
        }
    }
    impl SftpConnection for ExpiredResumeConnection {
        type Pipe = RusshPipe;
        fn observed_host_key(&self) -> Option<&ObservedHostKey> {
            self.inner.observed_host_key()
        }
        async fn open_sftp(&mut self, deadline: Instant) -> Result<Self::Pipe, BrowserFailure> {
            self.inner.open_sftp(deadline).await
        }
        fn source_bytes(&self) -> u64 {
            self.inner.source_bytes()
        }
        fn sent_bytes(&self) -> u64 {
            self.inner.sent_bytes()
        }
        fn set_input_limit(&self, limit: u64) {
            self.inner.set_input_limit(limit);
        }
        fn set_traffic_limit(&self, limit: u64) {
            self.inner.set_traffic_limit(limit);
        }
        fn pause(&self) -> Traffic {
            self.inner.pause()
        }
        fn resume(&self) {
            let before = self.inner.shared.traffic();
            self.inner.resume();
            if self.expired.load(Ordering::SeqCst) {
                // The operation thread is descheduled immediately after
                // opening the gate. All traffic still uses real russh/TCP.
                std::thread::sleep(Duration::from_millis(100));
                self.moved
                    .store(self.inner.shared.traffic() - before, Ordering::SeqCst);
            }
        }
        fn fault(&self) -> Option<BrowserFailure> {
            self.inner.fault()
        }
        fn live(&self) -> LiveResources {
            self.inner.live()
        }
        async fn close(self, disconnect: Option<Instant>) -> Closed {
            self.inner.close(disconnect).await
        }
    }

    struct TicketExpiresBeforeReturn {
        inner: TestAuthority,
        expired: Arc<AtomicBool>,
    }
    impl OperationAuthority for TicketExpiresBeforeReturn {
        fn clock(&self) -> &dyn crate::workspace_browser::contract::BrowserClock {
            self.inner.clock()
        }
        fn admit_delivery(
            &self,
            ticket: &crate::workspace_browser::contract::DispatchTicket,
        ) -> Result<(), Box<crate::workspace_browser::contract::RefusedResult>> {
            self.inner.admit_delivery(ticket)
        }

        fn admit_request(
            &self,
            operation: &OperationSlice,
            intent: RequestIntent,
        ) -> Result<DispatchTicket, BrowserFailure> {
            self.inner.admit_request(operation, intent)
        }
        fn complete_request(
            &self,
            ticket: DispatchTicket,
            outcome: RequestOutcome,
        ) -> CompletionDecision {
            self.inner.complete_request(ticket, outcome)
        }
        fn admit_cleanup(
            &self,
            operation: OperationId,
            action: CleanupAction,
        ) -> Result<CleanupTicket, BrowserFailure> {
            let ticket = self.inner.admit_cleanup(operation, action)?;
            if action == CleanupAction::CloseOwnedChannel {
                // It was valid when minted (50 ms), then the caller thread
                // was descheduled before receiving it. The deadline is fixed.
                std::thread::sleep(Duration::from_millis(150));
                self.expired.store(true, Ordering::SeqCst);
            }
            Ok(ticket)
        }
        fn complete_cleanup(
            &self,
            ticket: CleanupTicket,
            cost: WorkCost,
        ) -> Result<(), TicketRefusal> {
            self.inner.complete_cleanup(ticket, cost)
        }
        fn settle_operation(
            &self,
            operation: OperationId,
            facts: SettlementFacts,
            remaining: Option<Box<dyn RetainedOwnership>>,
        ) -> Settlement {
            self.inner.settle_operation(operation, facts, remaining)
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 3)]
    async fn an_expired_cleanup_ticket_never_reopens_automatic_traffic() {
        let (address, pin, server) = serve(Pinging::default()).await;
        let clock: Arc<dyn BrowserClock> = Arc::new(MonotonicBrowserClock::new());
        let expired = Arc::new(AtomicBool::new(false));
        let moved = Arc::new(AtomicU64::new(0));
        let driver = SftpDriver::new(
            SftpDriverConfig::prototype(binding(), CapabilityEpoch(1)),
            Loopback { address, pin },
            ExpiredResumeTransport {
                expired: Arc::clone(&expired),
                moved: Arc::clone(&moved),
            },
            Arc::clone(&clock),
        )
        .unwrap();
        let mut inner = TestAuthority::new(clock);
        inner.ticket_allowance.bytes = 1 << 20;
        inner.ticket_wait = Some(Duration::from_millis(50));
        let authority = Arc::new(TicketExpiresBeforeReturn { inner, expired });
        let mut requested =
            fixtures::request(1, b"/", NativeScope::Directory, fixtures::slice_limits());
        requested.cleanup.bytes = 1 << 20;
        let stop = driver.new_stop_handle(OperationId(1));
        let prepared = driver.prepare(requested, stop.clone()).await.unwrap();
        let mut operation = driver
            .begin(
                prepared.into_operation().unwrap(),
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                Arc::clone(&authority) as Arc<dyn OperationAuthority>,
            )
            .ok()
            .unwrap();
        assert!(matches!(
            operation.next(fixtures::demand()).await,
            DriverStep::End(_)
        ));
        let settlement = operation.finish(FinishReason::End).await.settlement;
        server.await.unwrap();
        assert_eq!(
            moved.load(Ordering::SeqCst),
            0,
            "an expired CloseOwnedChannel ticket reopened automatic SSH traffic: cost={:?}",
            settlement.facts.cost
        );
    }
}
