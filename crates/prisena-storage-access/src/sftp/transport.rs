//! The archived SSH algorithm and host-key policy on a single owned socket.

use std::borrow::Cow;
use std::net::ToSocketAddrs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, Handle};
use russh::keys::{
    Algorithm, EcdsaCurve, PrivateKeyWithHashAlg, PublicKey, PublicKeyOrCertificate,
};
use russh::{Channel, ChannelMsg, Preferred, cipher, compression, kex, mac};
use tokio::net::TcpStream;
use tokio::time::{Instant, timeout_at};
use tokio_util::sync::DropGuard;

use crate::{IoContext, SignInPermit, StorageFailure, lock};

use super::admission::{observe, observe_cleanup};
use super::credential::{SftpAuthentication, SftpSecret};
use super::socket::{BoundedSocket, CONTROL_BYTES, SocketControl};
use super::trust::{self, HostKeyDecision, HostKeyPin, ObservedHostKey};
use super::{SftpBindingSource, SftpBrowseStep, SftpEndpoint};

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

type Observation = Arc<Mutex<Option<(ObservedHostKey, HostKeyDecision)>>>;

/// The russh client handler: host-key decision, rekey refusal and refusal of
/// every channel the server tries to open towards this client.
struct SftpHandler {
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

fn client_config() -> client::Config {
    client::Config {
        preferred: Preferred {
            kex: Cow::Borrowed(KEX),
            host_key_certificates: Cow::Borrowed(&[]),
            key: Cow::Borrowed(HOST_KEYS),
            cipher: Cow::Borrowed(CIPHERS),
            mac: Cow::Borrowed(MACS),
            compression: Cow::Borrowed(&[compression::NONE]),
        },
        inactivity_timeout: Some(Duration::from_secs(60)),
        keepalive_interval: Some(Duration::from_secs(15)),
        keepalive_max: 3,
        nodelay: true,
        window_size: 2 * 1024 * 1024,
        maximum_packet_size: 32 * 1024,
        channel_buffer_size: 100,
        ..Default::default()
    }
}

pub(super) struct SftpConnection {
    pub(super) channel: Channel<client::Msg>,
    pub(super) control: Arc<SocketControl>,
    session: Handle<SftpHandler>,
    rekey_refused: Arc<AtomicBool>,
    _cancel: DropGuard,
}

impl SftpConnection {
    pub(super) fn failure(&self) -> StorageFailure {
        self.control.failure().unwrap_or(StorageFailure::Protocol)
    }

    pub(super) async fn send_eof(&mut self) -> Result<(), StorageFailure> {
        self.control.expect_reply(0);
        self.channel.eof().await.map_err(|_| self.failure())?;
        loop {
            match self.channel.wait().await {
                Some(ChannelMsg::Close) | None => return Ok(()),
                Some(ChannelMsg::Data { .. }) => return Err(StorageFailure::Protocol),
                Some(_) => {}
            }
        }
    }

    async fn join(&mut self, deadline: Instant) -> Result<(), StorageFailure> {
        self.control.cancellation().cancel();
        let join_by = (Instant::now() + Duration::from_millis(250)).min(deadline);
        timeout_at(join_by, &mut self.session)
            .await
            .map(|_| ())
            .map_err(|_| StorageFailure::Deadline)
    }

    pub(super) async fn retire_local(mut self, deadline: Instant) {
        let _ = self.join(deadline).await;
    }

    /// Close the one channel EOF-first. An unreadable or silent connection
    /// is retired within the original operation deadline.
    pub(super) async fn finish(mut self, io: &IoContext) -> Result<(), StorageFailure> {
        let deadline: Instant = io.deadline().into();
        let wait = (Instant::now() + Duration::from_secs(2)).min(deadline);
        let control = Arc::clone(&self.control);
        let eof = observe_cleanup(
            io,
            &control,
            SftpBrowseStep::SendEof,
            2 * CONTROL_BYTES,
            wait,
            self.send_eof(),
        )
        .await;
        if let Err(error) = eof
            && (error != StorageFailure::Deadline
                || Instant::now() >= deadline
                || self.control.failure().is_some())
        {
            return Err(error);
        }
        // R1: on silence retire the TCP socket locally. A client-first CLOSE
        // has no visible confirmation and could outlive its transport ticket.
        observe(io, SftpBrowseStep::JoinConnection, 0, self.join(deadline)).await?;
        if self.rekey_refused.load(Ordering::Acquire) {
            return Err(StorageFailure::Protocol);
        }
        if let Some(failure) = self.control.failure() {
            return Err(failure);
        }
        io.checkpoint()
    }
}

async fn connect_tcp(
    endpoint: &SftpEndpoint,
    io: &IoContext,
    auth: &SignInPermit,
) -> Result<TcpStream, StorageFailure> {
    let host = endpoint.host.clone();
    let port = endpoint.port;
    let auth = auth.clone();
    let addresses = io
        .run_blocking(move |work| {
            let _auth = auth;
            work.checkpoint()?;
            let addresses = (host.as_str(), port)
                .to_socket_addrs()
                .map_err(|_| StorageFailure::EndpointUnavailable)?
                .take(8)
                .collect::<Vec<_>>();
            work.checkpoint()?;
            Ok(addresses)
        })
        .await?;
    for address in addresses {
        let connected = observe(io, SftpBrowseStep::Request, 0, async {
            io.attempt()?;
            Ok(TcpStream::connect(address).await.ok())
        })
        .await?;
        if let Some(stream) = connected {
            stream
                .set_nodelay(true)
                .map_err(|_| StorageFailure::EndpointUnavailable)?;
            return Ok(stream);
        }
    }
    Err(StorageFailure::EndpointUnavailable)
}

pub(super) async fn open(
    endpoint: &SftpEndpoint,
    pin: Option<HostKeyPin>,
    material: SftpSecret,
    source: &Arc<dyn SftpBindingSource>,
    io: &IoContext,
) -> Result<SftpConnection, StorageFailure> {
    // A queued operation may already hold a secret when an earlier handshake
    // records a key change. Recheck after taking the connection's sign-in slot.
    let gate = io.reserve_sign_in().await?;
    let owner = Arc::clone(source);
    io.run_blocking(move |work| owner.authorize_connect(work.session_key()))
        .await?;
    let sign_in = observe(io, SftpBrowseStep::Authenticate, 0, async {
        io.debit_sign_in(gate, io.reserve_last_sftp_attempt())
    })
    .await?;
    let connect_by = (Instant::now() + Duration::from_secs(5)).min(io.deadline().into());
    let control = SocketControl::new();
    let cancel = control.cancellation().drop_guard();
    let observed: Observation = Arc::default();
    let rekey_refused = Arc::new(AtomicBool::new(false));
    let handler = SftpHandler {
        pin,
        observation: Arc::clone(&observed),
        kex_rounds: 0,
        rekey_refused: Arc::clone(&rekey_refused),
    };
    let handshake = timeout_at(connect_by, async {
        let tcp = connect_tcp(endpoint, io, &sign_in).await?;
        observe(io, SftpBrowseStep::Request, 2 * CONTROL_BYTES, async {
            let socket = BoundedSocket::new(tcp, io, Arc::clone(&control))?;
            Ok(client::connect_stream(Arc::new(client_config()), socket, handler).await)
        })
        .await
    })
    .await;
    let observed = lock(&observed).take();
    let checked_host_key = observed.is_some();
    if let Some((key, decision)) = observed {
        let source = Arc::clone(source);
        io.run_blocking(move |work| source.observe_host_key(work.session_key(), key, decision))
            .await?;
        if !decision.accepts() {
            return Err(StorageFailure::TrustChanged);
        }
    }
    let mut session = handshake
        .map_err(|_| {
            if connect_by == io.deadline().into() {
                StorageFailure::Deadline
            } else {
                StorageFailure::EndpointUnavailable
            }
        })??
        .map_err(|error| {
            control.failure().unwrap_or(match error {
                russh::Error::NoCommonAlgo { .. } => StorageFailure::UnsupportedConfiguration,
                _ => StorageFailure::EndpointUnavailable,
            })
        })?;
    if !checked_host_key {
        return Err(StorageFailure::TrustChanged);
    }
    io.checkpoint()?;
    // The private key is decrypted only after the host key has matched.
    let authentication = io
        .run_blocking(move |_| material.prepare().map_err(Into::into))
        .await?;
    let authenticated = observe(io, SftpBrowseStep::Request, 2 * CONTROL_BYTES, async {
        control.expect_reply(0);
        match authentication {
            SftpAuthentication::Password(password) => {
                session
                    .authenticate_password(&endpoint.username, password.as_str())
                    .await
            }
            SftpAuthentication::PrivateKey(key) => {
                session
                    .authenticate_publickey(
                        &endpoint.username,
                        PrivateKeyWithHashAlg::new(key, None),
                    )
                    .await
            }
        }
        .map_err(|_| control.failure().unwrap_or(StorageFailure::Protocol))
    })
    .await?;
    if !authenticated.success() {
        return Err(StorageFailure::Unauthorized {
            method_mismatch: false,
        });
    }
    io.checkpoint()?;
    let mut channel = observe(io, SftpBrowseStep::Request, 2 * CONTROL_BYTES, async {
        control.expect_reply(0);
        session
            .channel_open_session()
            .await
            .map_err(|_| control.failure().unwrap_or(StorageFailure::Protocol))
    })
    .await?;
    observe(io, SftpBrowseStep::Request, 2 * CONTROL_BYTES, async {
        control.expect_reply(0);
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|_| control.failure().unwrap_or(StorageFailure::Protocol))?;
        loop {
            match channel.wait().await {
                Some(ChannelMsg::Success) => return Ok(()),
                Some(
                    ChannelMsg::Data { .. }
                    | ChannelMsg::ExtendedData { .. }
                    | ChannelMsg::Failure
                    | ChannelMsg::Close
                    | ChannelMsg::Eof,
                )
                | None => {
                    return Err(control.failure().unwrap_or(StorageFailure::Protocol));
                }
                Some(_) => {}
            }
        }
    })
    .await?;
    Ok(SftpConnection {
        channel,
        control,
        session,
        rekey_refused,
        _cancel: cancel,
    })
}
