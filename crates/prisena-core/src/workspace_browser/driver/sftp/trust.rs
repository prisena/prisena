//! Host-key trust decisions (D6). First contact never trusts automatically:
//! the observed algorithm and SHA-256 fingerprint are reported for explicit
//! confirmation (WP10b owns the record and its UI). A pinned key that differs
//! stops the connection and requires the user to verify. Nothing here reads
//! known_hosts, `~/.ssh/config` or any other ambient file; certificates and
//! certificate authorities are not trusted in v1.

use russh::keys::{HashAlg, PublicKey, PublicKeyOrCertificate};

/// The algorithm name is a host-key wire name, never longer than this.
const MAX_ALGORITHM_NAME: usize = 64;

/// A confirmed host key: wire algorithm name and SHA-256 of its public key
/// blob (the digest `ssh-keygen -lf` prints as `SHA256:<base64>`). Both must
/// match; a key of another algorithm is a change, never a match.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct HostKeyPin {
    algorithm: String,
    sha256: [u8; 32],
}

impl HostKeyPin {
    pub(crate) fn new(algorithm: &str, sha256: [u8; 32]) -> Option<Self> {
        (!algorithm.is_empty()
            && algorithm.len() <= MAX_ALGORITHM_NAME
            && algorithm.bytes().all(|byte| byte.is_ascii_graphic()))
        .then(|| Self {
            algorithm: algorithm.to_owned(),
            sha256,
        })
    }

    /// The pin a user confirms from an observation.
    pub(crate) fn confirm(observed: &ObservedHostKey) -> Self {
        Self {
            algorithm: observed.algorithm.clone(),
            sha256: observed.sha256,
        }
    }

    pub(crate) fn algorithm(&self) -> &str {
        &self.algorithm
    }

    pub(crate) fn sha256(&self) -> [u8; 32] {
        self.sha256
    }
}

/// What the server presented during key exchange, after russh verified the
/// exchange signature with it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ObservedHostKey {
    pub algorithm: String,
    pub sha256: [u8; 32],
    /// `SHA256:<unpadded base64>`, the text a user compares out of band.
    pub fingerprint: String,
    pub certificate: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum HostKeyDecision {
    /// The pinned key: the connection may continue to authentication.
    Matched,
    /// No pin yet: refuse and report the key for explicit confirmation.
    FirstContact,
    /// A different key than the pin: stop and require verification.
    Changed,
    /// A certificate was offered; v1 trusts no certificate authority.
    CertificateRefused,
}

impl HostKeyDecision {
    pub(crate) fn accepts(self) -> bool {
        self == Self::Matched
    }
}

pub(crate) fn decide(pin: Option<&HostKeyPin>, observed: &ObservedHostKey) -> HostKeyDecision {
    if observed.certificate {
        return HostKeyDecision::CertificateRefused;
    }
    match pin {
        None => HostKeyDecision::FirstContact,
        Some(pin) if pin.algorithm == observed.algorithm && pin.sha256 == observed.sha256 => {
            HostKeyDecision::Matched
        }
        Some(_) => HostKeyDecision::Changed,
    }
}

pub(super) fn observe_public_key(key: &PublicKey) -> Option<ObservedHostKey> {
    let algorithm = key.algorithm().as_str().to_owned();
    if algorithm.len() > MAX_ALGORITHM_NAME {
        return None;
    }
    let fingerprint = key.fingerprint(HashAlg::Sha256);
    let text = fingerprint.to_string();
    let sha256 = fingerprint.sha256()?;
    Some(ObservedHostKey {
        algorithm,
        sha256,
        fingerprint: text,
        certificate: false,
    })
}

pub(super) fn observe(key: &PublicKeyOrCertificate) -> Option<ObservedHostKey> {
    match key {
        PublicKeyOrCertificate::PublicKey { key, .. } => observe_public_key(key),
        PublicKeyOrCertificate::Certificate(certificate) => {
            let key = PublicKey::from(certificate.public_key().clone());
            observe_public_key(&key).map(|observed| ObservedHostKey {
                certificate: true,
                ..observed
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use russh::keys::{Algorithm, PrivateKey};

    fn observed(key: &PrivateKey) -> ObservedHostKey {
        observe_public_key(key.public_key()).unwrap()
    }

    #[test]
    fn first_contact_refuses_pins_match_and_any_change_stops() {
        let mut rng = super::super::tests::OsRng;
        let original = PrivateKey::random(&mut rng, Algorithm::Ed25519).unwrap();
        let rotated = PrivateKey::random(&mut rng, Algorithm::Ed25519).unwrap();
        let seen = observed(&original);
        assert!(seen.fingerprint.starts_with("SHA256:"));
        assert_eq!(
            seen.fingerprint,
            original
                .public_key()
                .fingerprint(HashAlg::Sha256)
                .to_string()
        );
        assert_eq!(seen.algorithm, "ssh-ed25519");

        assert_eq!(decide(None, &seen), HostKeyDecision::FirstContact);
        assert!(!decide(None, &seen).accepts());
        let pin = HostKeyPin::confirm(&seen);
        assert_eq!(decide(Some(&pin), &seen), HostKeyDecision::Matched);
        assert!(decide(Some(&pin), &seen).accepts());
        assert_eq!(
            decide(Some(&pin), &observed(&rotated)),
            HostKeyDecision::Changed
        );

        // Same digest under another algorithm name is still a change.
        let renamed = HostKeyPin::new("ecdsa-sha2-nistp256", seen.sha256).unwrap();
        assert_eq!(decide(Some(&renamed), &seen), HostKeyDecision::Changed);
        let certificate = ObservedHostKey {
            certificate: true,
            ..seen.clone()
        };
        assert_eq!(
            decide(Some(&pin), &certificate),
            HostKeyDecision::CertificateRefused
        );
        assert!(HostKeyPin::new("", [0; 32]).is_none());
        assert!(HostKeyPin::new("bad name", [0; 32]).is_none());
    }

    #[test]
    fn ecdsa_keys_are_observed_with_their_curve_name() {
        let mut rng = super::super::tests::OsRng;
        let key = PrivateKey::random(
            &mut rng,
            Algorithm::Ecdsa {
                curve: russh::keys::EcdsaCurve::NistP256,
            },
        )
        .unwrap();
        assert_eq!(observed(&key).algorithm, "ecdsa-sha2-nistp256");
    }
}
