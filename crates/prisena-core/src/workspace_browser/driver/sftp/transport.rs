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
        code,
        limiting_axis: None,
    }
}

/// The peer sent more than its input allowance (hostile or broken input).
pub(super) fn protocol_input() -> BrowserFailure {
    BrowserFailure {
        code: BrowserErrorCode::Protocol,
        limiting_axis: Some(BrowserLimitReason::ProtocolInput),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Shared between a [`TrackedStream`] and its connection.
pub(super) struct StreamShared {
    killed: AtomicBool,
    wakers: Mutex<[Option<Waker>; 2]>,
    bytes_in: AtomicU64,
    bytes_out: AtomicU64,
    /// Cumulative bound on `bytes_in`, set by the owner before each phase
    /// (handshake, each dispatch, each cleanup action).
    input_limit: AtomicU64,
    /// Bytes past the bound were waiting: the peer sent more than granted.
    input_exhausted: AtomicBool,
}

const READ: usize = 0;
const WRITE: usize = 1;

impl StreamShared {
    pub(super) fn new(input_limit: u64) -> Self {
        Self {
            killed: AtomicBool::new(false),
            wakers: Mutex::new([None, None]),
            bytes_in: AtomicU64::new(0),
            bytes_out: AtomicU64::new(0),
            input_limit: AtomicU64::new(input_limit),
            input_exhausted: AtomicBool::new(false),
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

    fn register(&self, slot: usize, waker: &Waker) {
        let mut wakers = lock(&self.wakers);
        match &wakers[slot] {
            Some(current) if current.will_wake(waker) => {}
            _ => wakers[slot] = Some(waker.clone()),
        }
    }

    pub(super) fn bytes_in(&self) -> u64 {
        self.bytes_in.load(Ordering::SeqCst)
    }

    pub(super) fn bytes_out(&self) -> u64 {
        self.bytes_out.load(Ordering::SeqCst)
    }

    /// Set the cumulative read bound. Lowering it never undoes a read; a
    /// read parked at the old bound re-checks the new one.
    pub(super) fn set_input_limit(&self, limit: u64) {
        self.input_limit.store(limit, Ordering::SeqCst);
        let waker = lock(&self.wakers)[READ].clone();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    pub(super) fn input_exhausted(&self) -> bool {
        self.input_exhausted.load(Ordering::SeqCst)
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
    /// Reads at most the remaining input allowance. At the allowance it only
    /// peeks: a waiting byte means the peer exceeded what was granted, so the
    /// stream is killed (the session ends) and the owner reports
    /// ProtocolInput; nothing past the allowance is ever consumed.
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        this.shared.register(READ, cx.waker());
        if this.shared.killed() {
            return Poll::Ready(Err(io::ErrorKind::ConnectionAborted.into()));
        }
        let allowed = this
            .shared
            .input_limit
            .load(Ordering::SeqCst)
            .saturating_sub(this.shared.bytes_in());
        if allowed == 0 {
            let mut probe = [0u8; 1];
            let mut probe = ReadBuf::new(&mut probe);
            return match this.inner.poll_peek(cx, &mut probe) {
                Poll::Ready(Ok(0)) => Poll::Ready(Ok(())),
                Poll::Ready(Ok(_)) => {
                    this.shared.input_exhausted.store(true, Ordering::SeqCst);
                    this.shared.kill();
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
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        data: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        this.shared.register(WRITE, cx.waker());
        if this.shared.killed() {
            return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into()));
        }
        let poll = Pin::new(&mut this.inner).poll_write(cx, data);
        if let Poll::Ready(Ok(written)) = poll {
            this.shared
                .bytes_out
                .fetch_add(written as u64, Ordering::Relaxed);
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
    /// A transport-level cause for a channel end (input past its allowance,
    /// a refused rekey).
    fn fault(&self) -> Option<BrowserFailure>;
    fn live(&self) -> LiveResources;
    /// End the connection: with `disconnect`, send DISCONNECT and let the
    /// server end the session until that instant; then kill the socket. It
    /// does not wait for the session task: joining is the caller's cleanup.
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
            stop,
            input_limit,
        } = request;
        let budget = Instant::now() + limits.connect;
        let (connect_by, expired) = if budget < deadline {
            (budget, failure(BrowserErrorCode::EndpointUnavailable))
        } else {
            (
                deadline,
                BrowserFailure {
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
                    if shared.input_exhausted() {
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
                let failure = if shared.input_exhausted() {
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
            code: BrowserErrorCode::OperationExpired,
            limiting_axis: Some(BrowserLimitReason::Deadline),
        };
        let classify = |error: &russh::Error| {
            if self.shared.input_exhausted() {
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

    fn fault(&self) -> Option<BrowserFailure> {
        if self.shared.input_exhausted() {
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
        if let Some(by) = disconnect {
            let sent = timeout_at(by, handle.disconnect(Disconnect::ByApplication, "", "")).await;
            if matches!(sent, Ok(Ok(()))) {
                // The server ends the session; observed only until `by`.
                let _ = timeout_at(by, &mut handle).await;
            }
        }
        let unexited = abort_session(handle, &self.shared, &self.watch);
        Closed {
            unexited,
            bytes_in: self.shared.bytes_in(),
            bytes_out: self.shared.bytes_out(),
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
        assert!(shared.input_exhausted());
        assert_eq!(shared.bytes_in(), 20_000);
        assert!(
            stream.read(&mut buffer).await.is_err(),
            "the stream stays dead"
        );
        drop(stream);
        assert!(watch.exited());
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
