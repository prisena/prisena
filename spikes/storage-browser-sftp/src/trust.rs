//! Host-key trust decisions shared by every candidate.
//!
//! D6: first contact never trusts automatically. The caller receives the
//! observed algorithm and SHA-256 fingerprint and must confirm it explicitly;
//! afterwards a different key stops the connection. Nothing here reads
//! known_hosts or any other ambient file.

use base64::Engine as _;
use sha2::{Digest, Sha256};

/// `SHA256:<unpadded base64>` over the SSH wire-format public key blob, the
/// same text `ssh-keygen -lf` prints.
pub fn fingerprint_sha256(blob: &[u8]) -> String {
    let digest = Sha256::digest(blob);
    format!(
        "SHA256:{}",
        base64::engine::general_purpose::STANDARD_NO_PAD.encode(digest)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObservedHostKey {
    pub algorithm: String,
    pub fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrustDecision {
    /// No pin yet: refuse, report the key for explicit confirmation.
    FirstContactRefused,
    /// Pinned key matched.
    Matched,
    /// Pinned key differs: stop and require the user to verify.
    ChangedRefused,
    /// A certificate was offered; v1 trusts no certificate authority.
    CertificateRefused,
}

pub fn decide(pin: Option<&str>, observed: &ObservedHostKey) -> TrustDecision {
    match pin {
        None => TrustDecision::FirstContactRefused,
        Some(p) if p == observed.fingerprint => TrustDecision::Matched,
        Some(_) => TrustDecision::ChangedRefused,
    }
}

impl TrustDecision {
    pub fn accepts(&self) -> bool {
        matches!(self, TrustDecision::Matched)
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            TrustDecision::FirstContactRefused => "firstContactRefused",
            TrustDecision::Matched => "matched",
            TrustDecision::ChangedRefused => "changedRefused",
            TrustDecision::CertificateRefused => "certificateRefused",
        }
    }
}
