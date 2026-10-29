//! rustls client configuration with an explicit ring provider.
//!
//! The provider is passed explicitly: with both ring and aws-lc-rs compiled
//! into one graph (the Worker's Delta plugin enables aws-lc-rs), rustls has no
//! unambiguous process default and `ClientConfig::builder()` would panic.

use std::sync::Arc;

use rustls::client::Resumption;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, WebPkiSupportedAlgorithms};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme,
};

/// How the server certificate is trusted.
#[derive(Clone, Debug)]
pub enum Trust {
    /// WebPKI path validation to these roots, including the host name.
    Roots(Vec<CertificateDer<'static>>),
    /// Exact end-entity certificate (SHA-256 of its DER). Handshake signatures
    /// are still verified with the provider algorithms; the name is not.
    PinnedLeafSha256([u8; 32]),
}

pub fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

pub fn client_config(trust: &Trust, resumption: bool) -> Result<Arc<ClientConfig>, Error> {
    client_config_with(trust, resumption, false)
}

/// `tls12_only` restricts the client to TLS 1.2 (session-ID/ticket
/// resumption instead of TLS 1.3 PSK tickets).
pub fn client_config_with(
    trust: &Trust,
    resumption: bool,
    tls12_only: bool,
) -> Result<Arc<ClientConfig>, Error> {
    let provider = provider();
    let builder = ClientConfig::builder_with_provider(provider.clone());
    let builder = if tls12_only {
        builder.with_protocol_versions(&[&rustls::version::TLS12])?
    } else {
        builder.with_safe_default_protocol_versions()?
    };
    let mut config = match trust {
        Trust::Roots(roots) => {
            let mut store = RootCertStore::empty();
            for root in roots {
                store.add(root.clone())?;
            }
            builder
                .with_root_certificates(Arc::new(store))
                .with_no_client_auth()
        }
        Trust::PinnedLeafSha256(pin) => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedLeaf {
                pin: *pin,
                algorithms: provider.signature_verification_algorithms,
            }))
            .with_no_client_auth(),
    };
    // One cache per Session: the data connections resume the control
    // connection's session (vsftpd require_ssl_reuse, ProFTPD default).
    config.resumption = if resumption {
        Resumption::in_memory_sessions(32)
    } else {
        Resumption::disabled()
    };
    Ok(Arc::new(config))
}

pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    let mut out = [0; 32];
    out.copy_from_slice(digest.as_ref());
    out
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn parse_hex32(text: &str) -> Option<[u8; 32]> {
    let text = text.trim();
    if text.len() != 64 {
        return None;
    }
    let mut out = [0; 32];
    for (index, chunk) in text.as_bytes().chunks(2).enumerate() {
        let pair = std::str::from_utf8(chunk).ok()?;
        out[index] = u8::from_str_radix(pair, 16).ok()?;
    }
    Some(out)
}

/// Reads PEM certificates with the pki-types decoder already in the graph.
pub fn certificates_from_pem(pem: &[u8]) -> Result<Vec<CertificateDer<'static>>, String> {
    use rustls::pki_types::pem::PemObject;
    let out = CertificateDer::pem_slice_iter(pem)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("invalid PEM certificate: {error:?}"))?;
    if out.is_empty() {
        return Err("no certificate in PEM input".into());
    }
    Ok(out)
}

#[derive(Debug)]
struct PinnedLeaf {
    pin: [u8; 32],
    algorithms: WebPkiSupportedAlgorithms,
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
        if sha256(end_entity.as_ref()) == self.pin {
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

/// Observable facts of one TLS connection, for evidence.
#[derive(Clone, Debug, Default)]
#[cfg_attr(feature = "harness", derive(serde::Serialize))]
pub struct TlsFacts {
    pub version: String,
    pub cipher: String,
    pub handshake: String,
}

impl TlsFacts {
    pub fn of(connection: &rustls::ClientConnection) -> Self {
        Self {
            version: connection
                .protocol_version()
                .map(|version| format!("{version:?}"))
                .unwrap_or_default(),
            cipher: connection
                .negotiated_cipher_suite()
                .map(|suite| format!("{:?}", suite.suite()))
                .unwrap_or_default(),
            handshake: connection
                .handshake_kind()
                .map(|kind| format!("{kind:?}"))
                .unwrap_or_default(),
        }
    }
}
