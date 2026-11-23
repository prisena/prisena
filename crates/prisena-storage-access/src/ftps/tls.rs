//! The archived FTPS leaf-pin policy, scoped to one control connection.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rustls::client::Resumption;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::WebPkiSupportedAlgorithms;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, Error, OtherError, SignatureScheme,
};
use sha2::{Digest, Sha256};

use crate::{FtpsFailure, StorageFailure, lock};

use super::certificate::ObservedCertificate;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CertificateDecision {
    Matched,
    FirstContact,
    Changed,
}

pub(super) fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

#[derive(Default)]
pub(super) struct LeafObservation(
    std::sync::Mutex<Option<(ObservedCertificate, CertificateDecision)>>,
);

impl LeafObservation {
    pub(super) fn take(&self) -> Option<(ObservedCertificate, CertificateDecision)> {
        lock(&self.0).take()
    }
}

pub(super) fn operation_config(
    pin: Option<[u8; 32]>,
) -> Result<(Arc<ClientConfig>, Arc<LeafObservation>), StorageFailure> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let observation = Arc::new(LeafObservation::default());
    let verifier = Arc::new(LeafVerifier {
        pin,
        algorithms: provider.signature_verification_algorithms,
        observation: Arc::clone(&observation),
        control_verified: AtomicBool::new(false),
    });
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| StorageFailure::UnsupportedConfiguration)?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    // The cache belongs to the original control connection. The same verifier
    // and session cache allow only its own passive data channels to resume.
    config.resumption = Resumption::in_memory_sessions(32);
    Ok((Arc::new(config), observation))
}

struct LeafVerifier {
    pin: Option<[u8; 32]>,
    algorithms: WebPkiSupportedAlgorithms,
    observation: Arc<LeafObservation>,
    control_verified: AtomicBool,
}

impl fmt::Debug for LeafVerifier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("FtpsLeafVerifier")
            .field("pinned", &self.pin.is_some())
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
struct LeafRefusal(FtpsFailure);

impl fmt::Display for LeafRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FTPS server certificate refused")
    }
}

impl std::error::Error for LeafRefusal {}

fn refusal(reason: FtpsFailure) -> Error {
    Error::InvalidCertificate(CertificateError::Other(OtherError(Arc::new(LeafRefusal(
        reason,
    )))))
}

impl LeafVerifier {
    fn decide(
        &self,
        certificate: &CertificateDer<'_>,
        signature: Result<HandshakeSignatureValid, Error>,
    ) -> Result<HandshakeSignatureValid, Error> {
        let data = self.control_verified.load(Ordering::Acquire);
        let verified = signature.map_err(|error| {
            refusal(if data {
                FtpsFailure::DataCertificateMismatch
            } else if matches!(
                error,
                Error::InvalidCertificate(CertificateError::BadSignature)
            ) {
                FtpsFailure::CertificateKeyNotProven
            } else {
                FtpsFailure::CertificateUnusable
            })
        })?;
        let presented = sha256(certificate.as_ref());
        if data {
            return if self.pin == Some(presented) {
                Ok(verified)
            } else {
                Err(refusal(FtpsFailure::DataCertificateMismatch))
            };
        }
        // The verifier reaches this point only after possession of the leaf's
        // private key was proved. Data handshakes never publish observations.
        let decision = match self.pin {
            None => CertificateDecision::FirstContact,
            Some(pin) if pin == presented => CertificateDecision::Matched,
            Some(_) => CertificateDecision::Changed,
        };
        *lock(&self.observation.0) =
            Some((ObservedCertificate::of(certificate.as_ref()), decision));
        if decision != CertificateDecision::Matched {
            return Err(Error::InvalidCertificate(
                CertificateError::ApplicationVerificationFailure,
            ));
        }
        self.control_verified.store(true, Ordering::Release);
        Ok(verified)
    }
}

impl ServerCertVerifier for LeafVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        if end_entity.as_ref().is_empty() {
            return Err(refusal(FtpsFailure::CertificateUnusable));
        }
        // rustls invokes the signature callback before the handshake can finish.
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.decide(
            cert,
            rustls::crypto::verify_tls12_signature(message, cert, signature, &self.algorithms),
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.decide(
            cert,
            rustls::crypto::verify_tls13_signature(message, cert, signature, &self.algorithms),
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.algorithms.supported_schemes()
    }
}

pub(super) fn failure(error: &io::Error, data: bool) -> StorageFailure {
    let Some(error) = error
        .get_ref()
        .and_then(|error| error.downcast_ref::<Error>())
    else {
        return StorageFailure::EndpointUnavailable;
    };
    match error {
        Error::InvalidCertificate(CertificateError::Other(OtherError(inner))) => inner
            .downcast_ref::<LeafRefusal>()
            .map_or(StorageFailure::TrustChanged, |refused| {
                StorageFailure::Ftps(refused.0)
            }),
        Error::InvalidCertificate(_) if data => {
            StorageFailure::Ftps(FtpsFailure::DataCertificateMismatch)
        }
        Error::InvalidCertificate(_) => StorageFailure::TrustChanged,
        _ => StorageFailure::Protocol,
    }
}
