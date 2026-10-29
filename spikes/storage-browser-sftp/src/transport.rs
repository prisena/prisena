//! russh transport used by candidates A (russh-sftp), B (owned codec) and E
//! (openssh-sftp-client engine).
//!
//! Policy encoded here (D6): explicit algorithm lists without SHA-1/ssh-rsa,
//! no compression, host-key decision through `trust::decide`, credentials
//! only from in-memory values. The code never calls russh's opt-in ambient
//! helpers (`load_secret_key`, `known_hosts`, `AgentClient::connect_env`).

use std::borrow::Cow;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh::client::{self, AuthResult, Handle};
use russh::keys::{Algorithm, EcdsaCurve, HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use russh::{Preferred, cipher, compression, kex, mac};
use zeroize::Zeroizing;

use crate::trust::{self, ObservedHostKey, TrustDecision};

pub const HARDENED_KEX: &[kex::Name] = &[
    kex::MLKEM768X25519_SHA256,
    kex::CURVE25519,
    kex::CURVE25519_PRE_RFC_8731,
    kex::EXTENSION_SUPPORT_AS_CLIENT,
    kex::EXTENSION_OPENSSH_STRICT_KEX_AS_CLIENT,
];

pub const HARDENED_HOST_KEYS: &[Algorithm] = &[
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
    Algorithm::Rsa {
        hash: Some(HashAlg::Sha512),
    },
    Algorithm::Rsa {
        hash: Some(HashAlg::Sha256),
    },
    // Deliberately absent: Algorithm::Rsa { hash: None } (ssh-rsa, SHA-1).
];

pub const HARDENED_CIPHERS: &[cipher::Name] = &[
    cipher::CHACHA20_POLY1305,
    cipher::AES_256_GCM,
    cipher::AES_128_GCM,
];

pub const HARDENED_MACS: &[mac::Name] = &[mac::HMAC_SHA512_ETM, mac::HMAC_SHA256_ETM];

#[derive(Clone, Copy, Debug)]
pub struct TransportLimits {
    /// russh `channel_buffer_size`: unprocessed messages per channel before
    /// the whole session stops reading the socket.
    pub channel_buffer_messages: usize,
    pub window_size: u32,
    pub maximum_packet_size: u32,
}

impl Default for TransportLimits {
    fn default() -> Self {
        Self {
            channel_buffer_messages: 100,
            window_size: 2 * 1024 * 1024,
            maximum_packet_size: 32 * 1024,
        }
    }
}

pub fn hardened_config(limits: TransportLimits) -> client::Config {
    client::Config {
        preferred: Preferred {
            kex: Cow::Borrowed(HARDENED_KEX),
            host_key_certificates: Cow::Borrowed(&[]),
            key: Cow::Borrowed(HARDENED_HOST_KEYS),
            cipher: Cow::Borrowed(HARDENED_CIPHERS),
            mac: Cow::Borrowed(HARDENED_MACS),
            compression: Cow::Borrowed(&[compression::NONE]),
        },
        inactivity_timeout: Some(Duration::from_secs(120)),
        keepalive_interval: Some(Duration::from_secs(15)),
        keepalive_max: 3,
        nodelay: true,
        window_size: limits.window_size,
        maximum_packet_size: limits.maximum_packet_size,
        channel_buffer_size: limits.channel_buffer_messages,
        ..Default::default()
    }
}

/// Records what the server presented and applies the pin.
pub struct PinningHandler {
    pin: Option<String>,
    report: Arc<Mutex<Option<(ObservedHostKey, TrustDecision)>>>,
    pub check_calls: Arc<std::sync::atomic::AtomicU32>,
}

impl client::Handler for PinningHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        self.check_calls
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (observed, decision) = match key {
            PublicKeyOrCertificate::PublicKey { key, .. } => {
                let blob = key.to_bytes().map_err(|_| russh::Error::UnknownKey)?;
                let observed = ObservedHostKey {
                    algorithm: key.algorithm().to_string(),
                    fingerprint: trust::fingerprint_sha256(&blob),
                };
                let decision = trust::decide(self.pin.as_deref(), &observed);
                (observed, decision)
            }
            PublicKeyOrCertificate::Certificate(cert) => (
                ObservedHostKey {
                    algorithm: cert.algorithm().to_string(),
                    fingerprint: "certificate".into(),
                },
                TrustDecision::CertificateRefused,
            ),
        };
        let accept = decision.accepts();
        *self.report.lock().expect("report lock") = Some((observed, decision));
        Ok(accept)
    }
}

pub struct Connected {
    pub handle: Handle<PinningHandler>,
    pub observed: ObservedHostKey,
    pub decision: TrustDecision,
}

#[derive(Debug)]
pub struct ConnectFailure {
    pub error: String,
    pub observed: Option<ObservedHostKey>,
    pub decision: Option<TrustDecision>,
}

pub async fn connect(
    addr: &str,
    pin: Option<&str>,
    limits: TransportLimits,
) -> Result<Connected, ConnectFailure> {
    connect_with(addr, pin, hardened_config(limits)).await
}

pub async fn connect_with(
    addr: &str,
    pin: Option<&str>,
    config: client::Config,
) -> Result<Connected, ConnectFailure> {
    let report = Arc::new(Mutex::new(None));
    let handler = PinningHandler {
        pin: pin.map(str::to_owned),
        report: report.clone(),
        check_calls: Default::default(),
    };
    let stream = tokio::time::timeout(Duration::from_secs(5), tokio::net::TcpStream::connect(addr))
        .await
        .map_err(|_| ConnectFailure {
            error: "tcp connect timeout".into(),
            observed: None,
            decision: None,
        })?
        .map_err(|e| ConnectFailure {
            error: format!("tcp connect: {e}"),
            observed: None,
            decision: None,
        })?;
    stream.set_nodelay(true).ok();
    let result = tokio::time::timeout(
        Duration::from_secs(10),
        client::connect_stream(Arc::new(config), stream, handler),
    )
    .await;
    let taken = report.lock().expect("report lock").take();
    match result {
        Ok(Ok(handle)) => {
            let (observed, decision) = taken.expect("check_server_key ran before success");
            Ok(Connected {
                handle,
                observed,
                decision,
            })
        }
        Ok(Err(e)) => Err(ConnectFailure {
            error: format!("{e:?}"),
            observed: taken.as_ref().map(|t| t.0.clone()),
            decision: taken.map(|t| t.1),
        }),
        Err(_) => Err(ConnectFailure {
            error: "ssh handshake timeout".into(),
            observed: taken.as_ref().map(|t| t.0.clone()),
            decision: taken.map(|t| t.1),
        }),
    }
}

/// In-memory credential material, as a vault would hand it to the transport.
pub enum Credential {
    Password(Zeroizing<String>),
    Key {
        openssh_text: Zeroizing<String>,
        passphrase: Option<Zeroizing<String>>,
    },
}

#[derive(Debug)]
pub enum AuthOutcome {
    Success,
    Rejected(String),
    KeyDecodeFailed(String),
}

impl AuthOutcome {
    pub fn label(&self) -> String {
        match self {
            AuthOutcome::Success => "success".into(),
            AuthOutcome::Rejected(m) => format!("rejected: {m}"),
            AuthOutcome::KeyDecodeFailed(m) => format!("keyDecodeFailed: {m}"),
        }
    }
}

pub async fn authenticate(
    handle: &mut Handle<PinningHandler>,
    user: &str,
    credential: &Credential,
) -> Result<AuthOutcome, russh::Error> {
    match credential {
        Credential::Password(pw) => {
            let r = handle.authenticate_password(user, pw.as_str()).await?;
            Ok(auth_outcome(r))
        }
        Credential::Key {
            openssh_text,
            passphrase,
        } => {
            let key = match russh::keys::decode_secret_key(
                openssh_text.as_str(),
                passphrase.as_ref().map(|p| p.as_str()),
            ) {
                Ok(k) => k,
                Err(e) => return Ok(AuthOutcome::KeyDecodeFailed(e.to_string())),
            };
            let hash = if key.algorithm().is_rsa() {
                // Prefer the server's advertised rsa-sha2-*; never fall back to SHA-1.
                match handle.best_supported_rsa_hash().await? {
                    Some(Some(h)) => Some(h),
                    _ => Some(HashAlg::Sha512),
                }
            } else {
                None
            };
            let r = handle
                .authenticate_publickey(user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
                .await?;
            Ok(auth_outcome(r))
        }
    }
}

fn auth_outcome(r: AuthResult) -> AuthOutcome {
    match r {
        AuthResult::Success => AuthOutcome::Success,
        AuthResult::Failure {
            remaining_methods,
            partial_success,
        } => AuthOutcome::Rejected(format!(
            "remaining={remaining_methods:?} partial={partial_success}"
        )),
    }
}

/// Connect with the pinned fingerprint and authenticate with a password.
pub async fn connect_authenticated(
    addr: &str,
    pin: &str,
    user: &str,
    credential: &Credential,
    limits: TransportLimits,
) -> Handle<PinningHandler> {
    let mut c = connect(addr, Some(pin), limits)
        .await
        .expect("pinned connect");
    let outcome = authenticate(&mut c.handle, user, credential)
        .await
        .expect("auth io");
    assert!(
        matches!(outcome, AuthOutcome::Success),
        "auth failed: {outcome:?}"
    );
    c.handle
}

/// Open a session channel and request the `sftp` subsystem (never a shell or exec).
pub async fn open_sftp_channel(
    handle: &Handle<PinningHandler>,
) -> Result<russh::Channel<client::Msg>, russh::Error> {
    let ch = handle.channel_open_session().await?;
    ch.request_subsystem(true, "sftp").await?;
    Ok(ch)
}
