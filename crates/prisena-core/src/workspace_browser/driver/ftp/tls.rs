//! rustls client configuration for FTPS control and data connections.
//!
//! The ring provider is passed explicitly: a combined workspace build also
//! compiles aws-lc-rs into rustls (the Worker's Delta provider), so rustls
//! has no unambiguous process default and `ClientConfig::builder()` would
//! panic. Each operation clones the Driver's verified base configuration with
//! a fresh in-memory session cache: its data connections resume the control
//! session (vsftpd `require_ssl_reuse`, ProFTPD's default), while every
//! control connection performs a full handshake and certificate check.

use std::fmt;
use std::sync::Arc;

use rustls::client::Resumption;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, CipherSuite, ClientConfig, DigitallySignedStruct, Error, HandshakeKind,
    ProtocolVersion, RootCertStore, SignatureScheme,
};
use sha2::{Digest, Sha256};

use super::certificate::ObservedCertificate;

/// How the server certificate is trusted. WP11b owns where these come from
/// (a confirmed certificate-trust record); the Driver only applies them.
#[derive(Clone)]
pub(crate) enum FtpsTrust {
    /// WebPKI path validation to exactly these roots, including the server
    /// name (DNS name or IP address) and the validity period.
    Roots(Vec<CertificateDer<'static>>),
    /// SHA-256 of the exact end-entity certificate DER. The handshake
    /// signature is still verified with the provider's algorithms; the name
    /// and validity period are not consulted, so any certificate change,
    /// renewal included, is a trust change that needs explicit repair.
    PinnedLeafSha256([u8; 32]),
    /// No certificate is trusted yet (WP11b first contact): every presented
    /// end-entity certificate is refused as a trust change and reported for
    /// explicit confirmation. The handshake stops at the certificate, before
    /// its signature check: the client has sent its ClientHello (after
    /// `AUTH TLS` in explicit mode) and then only the refusal alert.
    Unpinned,
}

impl fmt::Debug for FtpsTrust {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Roots(roots) => write!(formatter, "Roots({} certificate(s))", roots.len()),
            Self::PinnedLeafSha256(_) => formatter.write_str("PinnedLeafSha256"),
            Self::Unpinned => formatter.write_str("Unpinned"),
        }
    }
}

/// What the leaf verifier decided about one presented end-entity
/// certificate (the leaf-pin and unpinned modes; roots report nothing).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CertificateDecision {
    /// The pinned certificate: the handshake continues to its signature check.
    Matched,
    /// No certificate is trusted yet: refused and reported for confirmation.
    FirstContact,
    /// Another certificate than the pin, a renewal included: refused.
    Changed,
}

impl CertificateDecision {
    fn decide(pin: Option<[u8; 32]>, presented: [u8; 32]) -> Self {
        match pin {
            None => Self::FirstContact,
            Some(pin) if pin == presented => Self::Matched,
            Some(_) => Self::Changed,
        }
    }
}

/// Receives every decision of the leaf verifier (WP11b): the confirmation
/// sheet's observations and the trust panel's last match. It is called
/// synchronously inside the TLS handshake on the operation's task, for the
/// control connection and for every data connection that does not resume
/// its session, so it must not block or call back into the Driver.
pub(crate) trait FtpsCertificateReporter: Send + Sync {
    fn report_certificate(&self, observed: &ObservedCertificate, decision: CertificateDecision);
}

/// Negotiation knobs. Production is always TLS 1.2 and 1.3 with
/// resumption; the other values exist only for negative controls in tests.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct TlsProfile {
    tls12_only: bool,
    resumption: bool,
}

impl Default for TlsProfile {
    fn default() -> Self {
        Self {
            tls12_only: false,
            resumption: true,
        }
    }
}

#[cfg(test)]
impl TlsProfile {
    pub(crate) fn for_test(tls12_only: bool, resumption: bool) -> Self {
        Self {
            tls12_only,
            resumption,
        }
    }
}

fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// The Driver's verified, cache-free configuration. `reporter` receives the
/// leaf verifier's decisions (pinned and unpinned modes only).
pub(crate) fn base_config(
    trust: &FtpsTrust,
    profile: TlsProfile,
    reporter: Option<Arc<dyn FtpsCertificateReporter>>,
) -> Result<ClientConfig, Error> {
    let provider = provider();
    let builder = ClientConfig::builder_with_provider(provider.clone());
    let builder = if profile.tls12_only {
        builder.with_protocol_versions(&[&rustls::version::TLS12])?
    } else {
        builder.with_safe_default_protocol_versions()?
    };
    let mut config = match trust {
        FtpsTrust::Roots(roots) => {
            if roots.is_empty() {
                return Err(Error::General("no FTPS trust roots".into()));
            }
            let mut store = RootCertStore::empty();
            for root in roots {
                store.add(root.clone())?;
            }
            builder
                .with_root_certificates(Arc::new(store))
                .with_no_client_auth()
        }
        FtpsTrust::PinnedLeafSha256(pin) => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedLeaf {
                pin: Some(*pin),
                algorithms: provider.signature_verification_algorithms,
                reporter,
            }))
            .with_no_client_auth(),
        FtpsTrust::Unpinned => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedLeaf {
                pin: None,
                algorithms: provider.signature_verification_algorithms,
                reporter,
            }))
            .with_no_client_auth(),
    };
    config.resumption = Resumption::disabled();
    Ok(config)
}

/// One control connection's configuration: a fresh session cache that only
/// its own data connections share.
pub(crate) fn operation_config(base: &ClientConfig, profile: TlsProfile) -> Arc<ClientConfig> {
    let mut config = base.clone();
    // rustls sizes this cache in sessions, eight per server, and evicts a
    // server once its table is full: fewer than nine sessions would retain
    // no server at all and silently disable resumption.
    config.resumption = if profile.resumption {
        Resumption::in_memory_sessions(OPERATION_SESSIONS)
    } else {
        Resumption::disabled()
    };
    Arc::new(config)
}

const OPERATION_SESSIONS: usize = 32;

pub(crate) fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// The exact-leaf verifier; `pin: None` refuses every certificate (first
/// contact). Every decision is reported before it takes effect.
struct PinnedLeaf {
    pin: Option<[u8; 32]>,
    algorithms: WebPkiSupportedAlgorithms,
    reporter: Option<Arc<dyn FtpsCertificateReporter>>,
}

impl fmt::Debug for PinnedLeaf {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PinnedLeaf")
            .field("pinned", &self.pin.is_some())
            .field("reporter", &self.reporter.is_some())
            .finish()
    }
}

impl ServerCertVerifier for PinnedLeaf {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let observed = ObservedCertificate::of(end_entity.as_ref());
        let decision = CertificateDecision::decide(self.pin, observed.sha256);
        if let Some(reporter) = &self.reporter {
            reporter.report_certificate(&observed, decision);
        }
        if decision == CertificateDecision::Matched {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

/// Observable facts of one TLS connection.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct TlsFacts {
    pub version: Option<ProtocolVersion>,
    pub cipher: Option<CipherSuite>,
    pub handshake: Option<HandshakeKind>,
}

impl TlsFacts {
    pub(crate) fn of(connection: &rustls::ClientConnection) -> Self {
        Self {
            version: connection.protocol_version(),
            cipher: connection
                .negotiated_cipher_suite()
                .map(|suite| suite.suite()),
            handshake: connection.handshake_kind(),
        }
    }
}
