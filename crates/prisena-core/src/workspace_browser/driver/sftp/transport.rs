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
//! actually read, can be killed so the session task's I/O fails at once (a
//! pending handshake is therefore completed, never dropped with a detached
//! task), and owns the [`ExitGuard`] whose drop marks the session task's
//! actual exit.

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
    Algorithm, EcdsaCurve, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate,
};
use russh::{ChannelMsg, Disconnect, Preferred, cipher, compression, kex, mac};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio::time::{Instant, sleep_until, timeout_at};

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
    /// Longest wait for the replies of dispatched requests after a stop,
    /// within the cleanup deadline; a silent server is then retired.
    pub settle_wait: Duration,
    /// How long retirement waits for the server's CLOSE after EOF (R1).
    pub retire_wait: Duration,
    /// How long a graceful DISCONNECT may take before the socket is killed.
    pub disconnect_grace: Duration,
    /// After the socket is killed, how long (even past the cleanup deadline)
    /// the Driver waits to observe the session task's exit before reporting
    /// it as unexited, paid work. No I/O happens in this window.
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

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Shared between a [`TrackedStream`] and its connection.
#[derive(Default)]
pub(super) struct StreamShared {
    killed: AtomicBool,
    wakers: Mutex<[Option<Waker>; 2]>,
    bytes_in: AtomicU64,
    bytes_out: AtomicU64,
}

const READ: usize = 0;
const WRITE: usize = 1;

impl StreamShared {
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
        self.bytes_in.load(Ordering::Relaxed)
    }

    pub(super) fn bytes_out(&self) -> u64 {
        self.bytes_out.load(Ordering::Relaxed)
    }
}

pub(super) struct TrackedStream {
    inner: TcpStream,
    shared: Arc<StreamShared>,
    _exit: ExitGuard,
}

impl AsyncRead for TrackedStream {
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
        let before = buf.filled().len();
        let poll = Pin::new(&mut this.inner).poll_read(cx, buf);
        if let Poll::Ready(Ok(())) = poll {
            let read = (buf.filled().len() - before) as u64;
            this.shared.bytes_in.fetch_add(read, Ordering::Relaxed);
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
/// and the operation's stop handle and wall deadline.
pub(crate) struct ConnectRequest<'a> {
    pub grant: &'a SftpGrant,
    pub limits: &'a TransportLimits,
    /// The operation's wall deadline (OperationExpired).
    pub deadline: Instant,
    pub stop: &'a SftpStop,
}

pub(crate) struct ConnectFailure {
    pub failure: BrowserFailure,
    pub host_key: Option<(ObservedHostKey, HostKeyDecision)>,
    pub authentication_attempted: bool,
    pub source_bytes: u64,
    /// Work that had not exited when connect returned; paid until it does.
    pub pending: Option<ExitWatch>,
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
    fn sent_bytes(&self) -> u64;
    /// A transport-level cause for a channel end (e.g. a refused rekey).
    fn fault(&self) -> Option<BrowserFailure>;
    fn live(&self) -> LiveResources;
    /// End the connection. Graceful sends DISCONNECT first; every path then
    /// kills the socket and awaits the session task until `deadline`. None
    /// means it actually exited; otherwise the returned watch stays live.
    fn close(
        self,
        graceful: bool,
        deadline: Instant,
    ) -> impl Future<Output = Option<ExitWatch>> + Send;
}

pub(crate) struct RusshTransport;

pub(crate) struct RusshConnection {
    handle: Handle<SftpHandler>,
    shared: Arc<StreamShared>,
    watch: ExitWatch,
    rekey_refused: Arc<AtomicBool>,
    observed: ObservedHostKey,
    disconnect_grace: Duration,
    join_grace: Duration,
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

impl RusshTransport {
    async fn resolve(
        host: &str,
        port: u16,
        stop: &SftpStop,
        connect_by: Instant,
        expired: BrowserFailure,
    ) -> Result<Vec<SocketAddr>, ConnectFailure> {
        let refused = |failure, pending| ConnectFailure {
            failure,
            host_key: None,
            authentication_attempted: false,
            source_bytes: 0,
            pending,
        };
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

    /// Authenticate with the Grant's material only. A key is decoded here
    /// (off the runtime: bcrypt) and dropped right after the call (R7).
    async fn authenticate(
        handle: &mut Handle<SftpHandler>,
        grant: &SftpGrant,
    ) -> Result<(), BrowserFailure> {
        let result = match &grant.secret {
            SftpSecret::Password(password) => {
                handle
                    .authenticate_password(grant.username.clone(), password.as_str())
                    .await
            }
            SftpSecret::PrivateKey {
                openssh,
                passphrase,
            } => {
                let text = openssh.clone();
                let passphrase = passphrase.clone();
                let key = tokio::task::spawn_blocking(move || {
                    decode_for_authentication(
                        &text,
                        passphrase.as_ref().map(|value| value.as_str()),
                    )
                })
                .await
                .map_err(|_| failure(BrowserErrorCode::Protocol))??;
                let key = PrivateKeyWithHashAlg::new(Arc::new(key), None);
                handle
                    .authenticate_publickey(grant.username.clone(), key)
                    .await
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
        let refused = |failure, host_key, source_bytes, pending| ConnectFailure {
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
                    return Err(refused(failure(BrowserErrorCode::Cancelled), None, 0, None));
                }
                Raced::Expired => return Err(refused(expired, None, 0, None)),
            }
        }
        let Some(tcp) = tcp else {
            return Err(refused(
                failure(BrowserErrorCode::EndpointUnavailable),
                None,
                0,
                None,
            ));
        };
        let _ = tcp.set_nodelay(true);
        let (watch, guard) = exit_pair(LiveResources {
            sockets: 1,
            tasks: 1,
            ..LiveResources::default()
        });
        let shared = Arc::new(StreamShared::default());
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
                let pending =
                    teardown(handle, &shared, &watch, None, deadline, limits.join_grace).await;
                return Err(refused(failure, host_key, shared.bytes_in(), pending));
            }
            (Err(error), interrupted) => {
                let failure =
                    interrupted.unwrap_or_else(|| Self::classify_handshake(&error, decision));
                let pending = (!watch.exited()).then_some(watch);
                return Err(refused(failure, host_key, shared.bytes_in(), pending));
            }
        };
        let observed = match host_key {
            Some((observed, HostKeyDecision::Matched)) => observed,
            other => {
                // russh admits the exchange only through `check_server_key`;
                // without a recorded Matched decision the trust is unproven.
                let pending =
                    teardown(handle, &shared, &watch, None, deadline, limits.join_grace).await;
                return Err(refused(
                    failure(BrowserErrorCode::TrustChanged),
                    other,
                    shared.bytes_in(),
                    pending,
                ));
            }
        };
        let authenticated =
            match race(stop, connect_by, Self::authenticate(&mut handle, grant)).await {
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
                disconnect_grace: limits.disconnect_grace,
                join_grace: limits.join_grace,
            }),
            Err(failure) => {
                let pending =
                    teardown(handle, &shared, &watch, None, deadline, limits.join_grace).await;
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

/// End a session: optionally DISCONNECT within `graceful`, then kill the
/// socket and await the session task until `deadline`. None means it
/// actually exited; otherwise the watch stays live until it does.
async fn teardown(
    mut handle: Handle<SftpHandler>,
    shared: &StreamShared,
    watch: &ExitWatch,
    graceful: Option<Instant>,
    deadline: Instant,
    join_grace: Duration,
) -> Option<ExitWatch> {
    if let Some(grace) = graceful {
        let grace = grace.min(deadline);
        let disconnected =
            timeout_at(grace, handle.disconnect(Disconnect::ByApplication, "", "")).await;
        if matches!(disconnected, Ok(Ok(()))) && timeout_at(grace, &mut handle).await.is_ok() {
            return None;
        }
    }
    shared.kill();
    let join_by = deadline.max(Instant::now() + join_grace);
    if timeout_at(join_by, &mut handle).await.is_ok() || watch.exited() {
        None
    } else {
        Some(watch.clone())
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
        let channel = match timeout_at(deadline, self.handle.channel_open_session()).await {
            Ok(Ok(channel)) => channel,
            Ok(Err(russh::Error::ChannelOpenFailure(_))) => {
                return Err(failure(BrowserErrorCode::EndpointUnavailable));
            }
            Ok(Err(error)) => return Err(RusshTransport::classify_session(&error)),
            Err(_) => return Err(expired()),
        };
        match timeout_at(deadline, channel.request_subsystem(true, "sftp")).await {
            Ok(Ok(())) => Ok(RusshPipe { channel }),
            Ok(Err(error)) => Err(RusshTransport::classify_session(&error)),
            Err(_) => Err(expired()),
        }
    }

    fn source_bytes(&self) -> u64 {
        self.shared.bytes_in()
    }

    fn sent_bytes(&self) -> u64 {
        self.shared.bytes_out()
    }

    fn fault(&self) -> Option<BrowserFailure> {
        self.rekey_refused
            .load(Ordering::SeqCst)
            .then(|| failure(BrowserErrorCode::Protocol))
    }

    fn live(&self) -> LiveResources {
        self.watch.live()
    }

    async fn close(self, graceful: bool, deadline: Instant) -> Option<ExitWatch> {
        let grace = graceful.then(|| Instant::now() + self.disconnect_grace);
        teardown(
            self.handle,
            &self.shared,
            &self.watch,
            grace,
            deadline,
            self.join_grace,
        )
        .await
    }
}
