//! rustls client configuration for FTPS control and data connections.
//!
//! The ring provider is passed explicitly: a combined workspace build also
//! compiles aws-lc-rs into rustls (the Worker's Delta provider), so rustls
//! has no unambiguous process default and `ClientConfig::builder()` would
//! panic. Each operation clones the Driver's verified base configuration with
//! a fresh in-memory session cache and, under a leaf pin, a fresh verifier:
//! its data connections resume the control session (vsftpd
//! `require_ssl_reuse`, ProFTPD's default), while every control connection
//! performs a full handshake and certificate check. The control and data
//! roles of the leaf verifier (WP11b review P1-1/P2-1) are documented on
//! `LeafVerifier`.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rustls::client::Resumption;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, CipherSuite, ClientConfig, DigitallySignedStruct, Error, HandshakeKind,
    OtherError, ProtocolVersion, RootCertStore, SignatureScheme,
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
    /// signature is verified with the provider's algorithms before the pin is
    /// consulted; the name and validity period are not, so any certificate
    /// change, renewal included, is a trust change that needs explicit repair.
    PinnedLeafSha256([u8; 32]),
    /// No certificate is trusted yet (WP11b first contact): the control
    /// connection's certificate, once its handshake signature verified, is
    /// refused as a trust change and reported for explicit confirmation. The
    /// client has then sent its ClientHello (after `AUTH TLS` in explicit
    /// mode) and, under TLS 1.3, possibly a compatibility ChangeCipherSpec; it
    /// closes the connection without guaranteeing a TLS alert. `USER` and
    /// `PASS` are never sent, and the operation acquires no credential.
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

/// What the leaf verifier decided about the control connection's
/// end-entity certificate (the leaf-pin and unpinned modes; roots report
/// nothing). A decision exists only once the handshake signature verified
/// with that certificate's key (WP11b review P2-1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum CertificateDecision {
    /// The pinned certificate: the handshake continues.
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

/// Receives the control connection's leaf decisions (WP11b): the
/// confirmation sheet's observations and the trust panel's last match. It
/// is called synchronously inside the control connection's TLS handshake on
/// the operation's task, only after the handshake signature verified, so it
/// must not block or call back into the Driver. Data connections never
/// report (WP11b review P1-1).
pub(crate) trait FtpsCertificateReporter: Send + Sync {
    fn report_certificate(&self, observed: &ObservedCertificate, decision: CertificateDecision);
}

/// Why the leaf verifier refused a certificate without a reportable
/// decision. Carried out of rustls inside the certificate error, so the
/// failure classification can tell these apart from a first contact or a
/// change, which always leave an observation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum LeafRefusal {
    /// The handshake signature did not verify with the presented
    /// certificate's key: the peer did not prove it holds the private key.
    KeyNotProven,
    /// The presented certificate cannot verify a handshake signature at
    /// all (webpki refuses it: an X.509 v1 certificate, an unsupported key
    /// or algorithm), so it could never be used once confirmed.
    Unusable,
    /// A data connection did not present the certificate the control
    /// connection verified against the pin (or could not prove its key).
    DataCertificateMismatch,
}

#[derive(Debug)]
pub(crate) struct LeafRefusalError(pub(crate) LeafRefusal);

impl fmt::Display for LeafRefusalError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "FTPS leaf certificate refused: {:?}", self.0)
    }
}

impl std::error::Error for LeafRefusalError {}

impl LeafRefusal {
    fn error(self) -> Error {
        Error::InvalidCertificate(CertificateError::Other(OtherError(Arc::new(
            LeafRefusalError(self),
        ))))
    }

    /// The refusal a rustls certificate error carries, if any.
    pub(crate) fn of(error: &Error) -> Option<Self> {
        match error {
            Error::InvalidCertificate(CertificateError::Other(OtherError(inner))) => inner
                .downcast_ref::<LeafRefusalError>()
                .map(|refusal| refusal.0),
            _ => None,
        }
    }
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

/// The leaf-pin policy of one Driver (pinned and unpinned modes): every
/// operation gets its own verifier from it, so the verifier knows which of
/// its handshakes is the control connection.
#[derive(Clone)]
pub(crate) struct LeafPolicy {
    pin: Option<[u8; 32]>,
    algorithms: WebPkiSupportedAlgorithms,
    reporter: Option<Arc<dyn FtpsCertificateReporter>>,
}

impl LeafPolicy {
    fn verifier(&self) -> Arc<LeafVerifier> {
        Arc::new(LeafVerifier {
            policy: self.clone(),
            control_verified: AtomicBool::new(false),
        })
    }
}

/// The Driver's verified, cache-free configuration, and for the leaf modes
/// the policy each operation's verifier applies. `reporter` receives the
/// control connections' decisions (pinned and unpinned modes only).
pub(crate) fn base_config(
    trust: &FtpsTrust,
    profile: TlsProfile,
    reporter: Option<Arc<dyn FtpsCertificateReporter>>,
) -> Result<(ClientConfig, Option<LeafPolicy>), Error> {
    let provider = provider();
    let builder = ClientConfig::builder_with_provider(provider.clone());
    let builder = if profile.tls12_only {
        builder.with_protocol_versions(&[&rustls::version::TLS12])?
    } else {
        builder.with_safe_default_protocol_versions()?
    };
    let leaf = |pin| LeafPolicy {
        pin,
        algorithms: provider.signature_verification_algorithms,
        reporter: reporter.clone(),
    };
    let (mut config, leaf) = match trust {
        FtpsTrust::Roots(roots) => {
            if roots.is_empty() {
                return Err(Error::General("no FTPS trust roots".into()));
            }
            let mut store = RootCertStore::empty();
            for root in roots {
                store.add(root.clone())?;
            }
            let config = builder
                .with_root_certificates(Arc::new(store))
                .with_no_client_auth();
            (config, None)
        }
        FtpsTrust::PinnedLeafSha256(pin) => {
            let policy = leaf(Some(*pin));
            let config = builder
                .dangerous()
                .with_custom_certificate_verifier(policy.verifier())
                .with_no_client_auth();
            (config, Some(policy))
        }
        FtpsTrust::Unpinned => {
            let policy = leaf(None);
            let config = builder
                .dangerous()
                .with_custom_certificate_verifier(policy.verifier())
                .with_no_client_auth();
            (config, Some(policy))
        }
    };
    config.resumption = Resumption::disabled();
    Ok((config, leaf))
}

/// One control connection's configuration: a fresh session cache that only
/// its own data connections share and, for the leaf modes, a fresh verifier
/// whose first handshake is the control connection. rustls resumes a
/// session only under the verifier instance that established it, so the
/// data connections share this one configuration (and verifier) too.
pub(crate) fn operation_config(
    base: &ClientConfig,
    profile: TlsProfile,
    leaf: Option<&LeafPolicy>,
) -> Arc<ClientConfig> {
    let mut config = base.clone();
    if let Some(leaf) = leaf {
        config.dangerous().set_certificate_verifier(leaf.verifier());
    }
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

/// The exact-leaf verifier of one operation (pinned and unpinned modes).
///
/// Its first handshake is the control connection: once the handshake
/// signature verified, it decides Matched, FirstContact or Changed, reports
/// that decision and accepts only Matched. Every later handshake of the
/// operation is one of its data connections (a resumed one calls no
/// verifier at all): it must verify its signature and present exactly the
/// pinned certificate the control connection did, and reports nothing.
///
/// Decisions are made in the signature callbacks, never in
/// `verify_server_cert`: rustls calls `verify_server_cert` and then the
/// signature callback in the same handshake step (TLS 1.3 CertificateVerify,
/// TLS 1.2 ServerHelloDone with the signed ServerKeyExchange of an ECDHE
/// suite, the only TLS 1.2 key exchange rustls offers), before the client
/// sends anything after its ClientHello. A full handshake can therefore
/// never complete without the signature callback accepting it, and nothing
/// is reported for a peer that did not prove it holds the key.
struct LeafVerifier {
    policy: LeafPolicy,
    /// The control connection matched the pin with a valid signature: every
    /// later handshake of this operation is a data connection.
    control_verified: AtomicBool,
}

impl fmt::Debug for LeafVerifier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LeafVerifier")
            .field("pinned", &self.policy.pin.is_some())
            .field("reporter", &self.policy.reporter.is_some())
            .field(
                "control_verified",
                &self.control_verified.load(Ordering::SeqCst),
            )
            .finish()
    }
}

impl LeafVerifier {
    /// The decision after the provider checked the handshake signature.
    fn decide(
        &self,
        certificate: &CertificateDer<'_>,
        signature: Result<HandshakeSignatureValid, Error>,
    ) -> Result<HandshakeSignatureValid, Error> {
        let data = self.control_verified.load(Ordering::SeqCst);
        let valid = match signature {
            Ok(valid) => valid,
            Err(error) => {
                let refusal = if data {
                    LeafRefusal::DataCertificateMismatch
                } else if matches!(
                    error,
                    Error::InvalidCertificate(CertificateError::BadSignature)
                ) {
                    LeafRefusal::KeyNotProven
                } else {
                    LeafRefusal::Unusable
                };
                return Err(refusal.error());
            }
        };
        let presented = sha256(certificate.as_ref());
        if data {
            return if self.policy.pin == Some(presented) {
                Ok(valid)
            } else {
                Err(LeafRefusal::DataCertificateMismatch.error())
            };
        }
        let decision = CertificateDecision::decide(self.policy.pin, presented);
        if let Some(reporter) = &self.policy.reporter {
            reporter.report_certificate(&ObservedCertificate::of(certificate.as_ref()), decision);
        }
        if decision == CertificateDecision::Matched {
            self.control_verified.store(true, Ordering::SeqCst);
            Ok(valid)
        } else {
            Err(Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ))
        }
    }
}

impl ServerCertVerifier for LeafVerifier {
    /// Structure only, never trust: the decision waits for the signature.
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if end_entity.as_ref().is_empty() {
            return Err(Error::InvalidCertificate(CertificateError::BadEncoding));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.decide(
            cert,
            rustls::crypto::verify_tls12_signature(message, cert, dss, &self.policy.algorithms),
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.decide(
            cert,
            rustls::crypto::verify_tls13_signature(message, cert, dss, &self.policy.algorithms),
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.policy.algorithms.supported_schemes()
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;

    use rustls::pki_types::PrivateKeyDer;
    use rustls::{ClientConnection, ServerConfig, ServerConnection};

    use super::super::test_pki::{TestPki, pki};
    use super::*;

    #[derive(Default)]
    struct Recorded(Mutex<Vec<(CertificateDecision, [u8; 32])>>);

    impl FtpsCertificateReporter for Recorded {
        fn report_certificate(
            &self,
            observed: &ObservedCertificate,
            decision: CertificateDecision,
        ) {
            self.0.lock().unwrap().push((decision, observed.sha256));
        }
    }

    /// Delegates to one operation's leaf verifier, counting its callbacks;
    /// `refuse_signature` makes every signature callback fail instead.
    #[derive(Debug)]
    struct Counting {
        inner: Arc<LeafVerifier>,
        certificates: AtomicUsize,
        signatures: AtomicUsize,
        refuse_signature: bool,
    }

    impl ServerCertVerifier for Counting {
        fn verify_server_cert(
            &self,
            end_entity: &CertificateDer<'_>,
            intermediates: &[CertificateDer<'_>],
            server_name: &ServerName<'_>,
            ocsp_response: &[u8],
            now: UnixTime,
        ) -> Result<ServerCertVerified, Error> {
            self.certificates.fetch_add(1, Ordering::SeqCst);
            self.inner.verify_server_cert(
                end_entity,
                intermediates,
                server_name,
                ocsp_response,
                now,
            )
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            self.signatures.fetch_add(1, Ordering::SeqCst);
            if self.refuse_signature {
                return Err(Error::InvalidCertificate(CertificateError::BadSignature));
            }
            self.inner.verify_tls12_signature(message, cert, dss)
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, Error> {
            self.signatures.fetch_add(1, Ordering::SeqCst);
            if self.refuse_signature {
                return Err(Error::InvalidCertificate(CertificateError::BadSignature));
            }
            self.inner.verify_tls13_signature(message, cert, dss)
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.inner.supported_verify_schemes()
        }
    }

    fn server(pki: &TestPki, tls12: bool) -> Arc<ServerConfig> {
        let builder = ServerConfig::builder_with_provider(provider());
        let builder = if tls12 {
            builder.with_protocol_versions(&[&rustls::version::TLS12])
        } else {
            builder.with_protocol_versions(&[&rustls::version::TLS13])
        }
        .unwrap();
        Arc::new(
            builder
                .with_no_client_auth()
                .with_single_cert(
                    vec![pki.leaf.clone()],
                    PrivateKeyDer::Pkcs8(pki.key.clone_key()),
                )
                .unwrap(),
        )
    }

    /// One full in-memory handshake; the first error on either side.
    fn handshake(client: &Arc<ClientConfig>, server: &Arc<ServerConfig>) -> Result<(), Error> {
        let mut client = ClientConnection::new(
            Arc::clone(client),
            ServerName::try_from("localhost").unwrap(),
        )?;
        let mut server = ServerConnection::new(Arc::clone(server))?;
        for _ in 0..16 {
            while client.wants_write() {
                let mut bytes = Vec::new();
                client.write_tls(&mut bytes).unwrap();
                let mut slice = &bytes[..];
                while !slice.is_empty() {
                    server.read_tls(&mut slice).unwrap();
                }
                server.process_new_packets()?;
            }
            while server.wants_write() {
                let mut bytes = Vec::new();
                server.write_tls(&mut bytes).unwrap();
                let mut slice = &bytes[..];
                while !slice.is_empty() {
                    client.read_tls(&mut slice).unwrap();
                }
                client.process_new_packets()?;
            }
            if !client.is_handshaking() && !server.is_handshaking() {
                return Ok(());
            }
        }
        Err(Error::General("handshake stalled".into()))
    }

    fn client(
        pin: Option<[u8; 32]>,
        tls12: bool,
        reporter: Arc<Recorded>,
        refuse_signature: bool,
    ) -> (Arc<ClientConfig>, Arc<Counting>) {
        let trust = pin.map_or(FtpsTrust::Unpinned, FtpsTrust::PinnedLeafSha256);
        let reporter: Arc<dyn FtpsCertificateReporter> = reporter;
        let (mut config, leaf) =
            base_config(&trust, TlsProfile::for_test(tls12, false), Some(reporter)).unwrap();
        let counting = Arc::new(Counting {
            inner: leaf.unwrap().verifier(),
            certificates: AtomicUsize::new(0),
            signatures: AtomicUsize::new(0),
            refuse_signature,
        });
        config
            .dangerous()
            .set_certificate_verifier(counting.clone());
        (Arc::new(config), counting)
    }

    /// WP11b review P2-1: on TLS 1.2 (ECDHE only) and TLS 1.3 alike, a full
    /// handshake reaches the signature callback after the certificate
    /// callback and cannot succeed unless it accepts: a decision made there
    /// always follows a verified signature.
    #[test]
    fn a_full_handshake_cannot_succeed_without_the_signature_callback() {
        let pki = pki();
        let pin = sha256(pki.leaf.as_ref());
        for tls12 in [true, false] {
            let server = server(&pki, tls12);
            let reported = Arc::new(Recorded::default());
            let (config, counting) = client(Some(pin), tls12, reported.clone(), false);
            handshake(&config, &server).unwrap();
            assert_eq!(counting.certificates.load(Ordering::SeqCst), 1);
            assert_eq!(
                counting.signatures.load(Ordering::SeqCst),
                1,
                "tls12={tls12}"
            );
            assert_eq!(
                *reported.0.lock().unwrap(),
                [(CertificateDecision::Matched, pin)]
            );

            let reported = Arc::new(Recorded::default());
            let (config, counting) = client(Some(pin), tls12, reported.clone(), true);
            assert!(handshake(&config, &server).is_err(), "tls12={tls12}");
            assert_eq!(counting.certificates.load(Ordering::SeqCst), 1);
            assert_eq!(counting.signatures.load(Ordering::SeqCst), 1);
            assert!(
                reported.0.lock().unwrap().is_empty(),
                "the certificate callback alone never decides"
            );
        }
    }

    /// The certificate callback is structure only: it reports nothing.
    #[test]
    fn the_certificate_callback_alone_reports_and_decides_nothing() {
        let pki = pki();
        let reported = Arc::new(Recorded::default());
        let reporter: Arc<dyn FtpsCertificateReporter> = reported.clone();
        let (_, leaf) =
            base_config(&FtpsTrust::Unpinned, TlsProfile::default(), Some(reporter)).unwrap();
        let verifier = leaf.unwrap().verifier();
        assert!(
            verifier
                .verify_server_cert(
                    &pki.leaf,
                    &[],
                    &ServerName::try_from("localhost").unwrap(),
                    &[],
                    UnixTime::now(),
                )
                .is_ok()
        );
        assert!(reported.0.lock().unwrap().is_empty());
        assert!(
            verifier
                .verify_server_cert(
                    &CertificateDer::from(Vec::new()),
                    &[],
                    &ServerName::try_from("localhost").unwrap(),
                    &[],
                    UnixTime::now(),
                )
                .is_err()
        );
    }

    /// WP11b review P1-1: after the control connection matched, every later
    /// handshake of the operation is a data connection: the pinned
    /// certificate passes silently, any other is refused as a data mismatch
    /// and never reported.
    #[test]
    fn data_handshakes_need_the_pinned_certificate_and_report_nothing() {
        let trusted = pki();
        let other = pki();
        let pin = sha256(trusted.leaf.as_ref());
        for tls12 in [true, false] {
            let reported = Arc::new(Recorded::default());
            let (config, _) = client(Some(pin), tls12, reported.clone(), false);
            handshake(&config, &server(&trusted, tls12)).unwrap();
            let refused = handshake(&config, &server(&other, tls12)).unwrap_err();
            assert_eq!(
                LeafRefusal::of(&refused),
                Some(LeafRefusal::DataCertificateMismatch),
                "tls12={tls12}: {refused:?}"
            );
            handshake(&config, &server(&trusted, tls12)).unwrap();
            assert_eq!(
                *reported.0.lock().unwrap(),
                [(CertificateDecision::Matched, pin)],
                "only the control connection reports"
            );
        }
    }

    /// First contact never accepts a control certificate, and a peer that
    /// signs with another key than its certificate's is refused before any
    /// decision.
    #[test]
    fn first_contact_refuses_after_the_signature_and_an_unproven_key_reports_nothing() {
        let trusted = pki();
        let reported = Arc::new(Recorded::default());
        let (config, _) = client(None, false, reported.clone(), false);
        let refused = handshake(&config, &server(&trusted, false)).unwrap_err();
        assert!(matches!(
            refused,
            Error::InvalidCertificate(CertificateError::ApplicationVerificationFailure)
        ));
        assert_eq!(
            *reported.0.lock().unwrap(),
            [(
                CertificateDecision::FirstContact,
                sha256(trusted.leaf.as_ref())
            )]
        );
        assert_eq!(
            LeafRefusal::of(&LeafRefusal::KeyNotProven.error()),
            Some(LeafRefusal::KeyNotProven)
        );
        assert_eq!(LeafRefusal::of(&Error::General("x".into())), None);
    }
}
