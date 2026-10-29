//! Vault-static SFTP material and its admission (D6, v1).
//!
//! Admitted: an Ed25519 or ECDSA (P-256/384/521) private key in OpenSSH
//! format, optionally passphrase-protected, or a password. Refused locally,
//! from the key's unencrypted public header and before any connection: RSA
//! (its signing path is the RUSTSEC-2023-0071 prerelease `rsa` crate, which
//! this build does not compile), DSA, security-key and certificate keys, and
//! other key formats. Nothing about a refused key reaches a server. There is
//! no ssh-agent, `~/.ssh` read or key discovery: material arrives only from
//! the native vault source through [`super::SftpBindingSource`].
//!
//! The decoded private key exists only for the authentication call
//! (`decode_for_authentication`), shortening how long a secret copy is held
//! (russh R7); ssh-key zeroizes decrypted key material on drop.

use russh::keys::ssh_key::{Algorithm, PrivateKey};
use zeroize::Zeroizing;

use super::super::super::contract::{BindingRevision, BrowserFailure};
use super::super::super::wire::BrowserErrorCode;
use super::trust::HostKeyPin;

pub(super) const MAX_PRIVATE_KEY_TEXT: usize = 16 * 1024;
pub(super) const MAX_SECRET_TEXT: usize = 4 * 1024;
pub(super) const MAX_HOST: usize = 253;
pub(super) const MAX_USERNAME: usize = 256;

pub(crate) enum SftpSecret {
    Password(Zeroizing<String>),
    PrivateKey {
        openssh: Zeroizing<String>,
        passphrase: Option<Zeroizing<String>>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct SftpEndpoint {
    pub host: String,
    pub port: u16,
}

/// What WP10b's vault-backed source returns for one original Binding: the
/// non-secret endpoint and user, the secret, and the confirmed host-key pin
/// of the Binding's trust epoch (None before first confirmation).
pub(crate) struct SftpMaterial {
    pub endpoint: SftpEndpoint,
    pub username: String,
    pub secret: SftpSecret,
    pub host_key: Option<HostKeyPin>,
}

/// The contract's move-only Grant: no Clone, Debug or serde. It owns only
/// vault-static material for the exact original Binding; no connection,
/// token or read authority.
pub(crate) struct SftpGrant {
    pub(super) binding: BindingRevision,
    pub(super) endpoint: SftpEndpoint,
    pub(super) username: String,
    pub(super) secret: SftpSecret,
    pub(super) pin: Option<HostKeyPin>,
}

fn refuse(code: BrowserErrorCode) -> BrowserFailure {
    BrowserFailure {
        code,
        limiting_axis: None,
    }
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= MAX_HOST
        && host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b':'))
}

fn valid_text(text: &str, max: usize) -> bool {
    !text.is_empty() && text.len() <= max && !text.chars().any(char::is_control)
}

/// The only user-key algorithms v1 admits.
pub(super) fn admitted_user_key(algorithm: &Algorithm) -> bool {
    matches!(algorithm, Algorithm::Ed25519 | Algorithm::Ecdsa { .. })
}

/// Parses only the OpenSSH container's public part (the private section of
/// a protected key stays ciphertext) and refuses every non-v1 algorithm.
fn admit_private_key(
    openssh: &str,
    passphrase: Option<&Zeroizing<String>>,
) -> Result<(), BrowserFailure> {
    if openssh.len() > MAX_PRIVATE_KEY_TEXT
        || passphrase.is_some_and(|passphrase| passphrase.len() > MAX_SECRET_TEXT)
    {
        return Err(refuse(BrowserErrorCode::UnsupportedPath));
    }
    let key = PrivateKey::from_openssh(openssh.as_bytes())
        .map_err(|_| refuse(BrowserErrorCode::UnsupportedPath))?;
    if admitted_user_key(&key.algorithm()) {
        Ok(())
    } else {
        Err(refuse(BrowserErrorCode::UnsupportedPath))
    }
}

/// Bound and admit the source's material for `binding` before any I/O.
pub(super) fn admit(
    material: SftpMaterial,
    binding: &BindingRevision,
) -> Result<SftpGrant, BrowserFailure> {
    if !valid_host(&material.endpoint.host)
        || material.endpoint.port == 0
        || !valid_text(&material.username, MAX_USERNAME)
    {
        return Err(refuse(BrowserErrorCode::UnsupportedPath));
    }
    match &material.secret {
        SftpSecret::Password(password) => {
            if password.is_empty() || password.len() > MAX_SECRET_TEXT {
                return Err(refuse(BrowserErrorCode::UnsupportedPath));
            }
        }
        SftpSecret::PrivateKey {
            openssh,
            passphrase,
        } => admit_private_key(openssh, passphrase.as_ref())?,
    }
    Ok(SftpGrant {
        binding: binding.clone(),
        endpoint: material.endpoint,
        username: material.username,
        secret: material.secret,
        pin: material.host_key,
    })
}

/// Decode (and decrypt) an admitted key for one authentication call. A
/// missing or wrong passphrase fails here, locally, before the public key is
/// offered to the server. CPU-bound (bcrypt KDF): run off the async runtime.
pub(super) fn decode_for_authentication(
    openssh: &str,
    passphrase: Option<&str>,
) -> Result<PrivateKey, BrowserFailure> {
    let key = PrivateKey::from_openssh(openssh.as_bytes())
        .map_err(|_| refuse(BrowserErrorCode::UnsupportedPath))?;
    if !admitted_user_key(&key.algorithm()) {
        return Err(refuse(BrowserErrorCode::UnsupportedPath));
    }
    if !key.is_encrypted() {
        return Ok(key);
    }
    let passphrase = passphrase.ok_or_else(|| refuse(BrowserErrorCode::Unauthorized))?;
    key.decrypt(passphrase.as_bytes())
        .map_err(|_| refuse(BrowserErrorCode::Unauthorized))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::workspace_browser::wire::BrowserErrorCode;
    use russh::keys::ssh_key::private::{KeypairData, RsaKeypair, RsaPrivateKey};
    use russh::keys::ssh_key::public::RsaPublicKey;
    use russh::keys::ssh_key::{Cipher, EcdsaCurve, Kdf, LineEnding, Mpint};

    pub(in super::super) fn binding() -> BindingRevision {
        BindingRevision {
            connection: "connection-sftp".into(),
            revision: "revision-1".into(),
            binding: "binding-1".into(),
            endpoint: "sftp://127.0.0.1:22".into(),
            trust_epoch: 1,
        }
    }

    /// A runtime-generated user key in OpenSSH format, optionally protected.
    /// One bcrypt round keeps debug-build tests fast; the format and cipher
    /// are those `ssh-keygen` writes.
    pub(in super::super) fn generated_key(
        algorithm: Algorithm,
        passphrase: Option<&str>,
    ) -> Zeroizing<String> {
        let mut rng = super::super::tests::OsRng;
        let key = PrivateKey::random(&mut rng, algorithm).unwrap();
        let key = match passphrase {
            Some(passphrase) => {
                let mut salt = vec![0u8; 16];
                getrandom::fill(&mut salt).unwrap();
                key.encrypt_with(
                    Cipher::Aes256Ctr,
                    Kdf::Bcrypt { salt, rounds: 1 },
                    0x5eed_5eed,
                    passphrase,
                )
                .unwrap()
            }
            None => key,
        };
        key.to_openssh(LineEnding::LF).unwrap()
    }

    /// A structurally valid OpenSSH RSA key container with random numbers.
    /// It is generated at run time and never a usable RSA key: the refusal
    /// reads only the container's algorithm.
    pub(in super::super) fn synthetic_rsa_key() -> Zeroizing<String> {
        let random = |length: usize| {
            let mut bytes = vec![0u8; length];
            getrandom::fill(&mut bytes).unwrap();
            bytes[0] |= 0x80;
            Mpint::from_positive_bytes(&bytes)
        };
        let public =
            RsaPublicKey::new(Mpint::from_positive_bytes(&[1, 0, 1]), random(384)).unwrap();
        let private =
            RsaPrivateKey::new(random(384), random(192), random(192), random(192)).unwrap();
        let keypair = RsaKeypair::new(public, private).unwrap();
        PrivateKey::new(KeypairData::Rsa(keypair), "synthetic")
            .unwrap()
            .to_openssh(LineEnding::LF)
            .unwrap()
    }

    pub(in super::super) fn material(secret: SftpSecret) -> SftpMaterial {
        SftpMaterial {
            endpoint: SftpEndpoint {
                host: "127.0.0.1".into(),
                port: 22,
            },
            username: "browse".into(),
            secret,
            host_key: None,
        }
    }

    fn key_secret(openssh: Zeroizing<String>, passphrase: Option<&str>) -> SftpSecret {
        SftpSecret::PrivateKey {
            openssh,
            passphrase: passphrase.map(|text| Zeroizing::new(text.to_owned())),
        }
    }

    #[test]
    fn ed25519_and_ecdsa_keys_with_or_without_passphrase_are_admitted() {
        for algorithm in [
            Algorithm::Ed25519,
            Algorithm::Ecdsa {
                curve: EcdsaCurve::NistP256,
            },
            Algorithm::Ecdsa {
                curve: EcdsaCurve::NistP384,
            },
        ] {
            for passphrase in [None, Some("correct horse")] {
                let text = generated_key(algorithm.clone(), passphrase);
                let grant = admit(material(key_secret(text.clone(), passphrase)), &binding())
                    .unwrap_or_else(|failure| panic!("{algorithm:?} {passphrase:?}: {failure:?}"));
                assert_eq!(grant.binding, binding());
                let key = decode_for_authentication(&text, passphrase).unwrap();
                assert!(!key.is_encrypted());
                assert_eq!(key.algorithm(), algorithm);
            }
        }
        assert!(
            admit(
                material(SftpSecret::Password(Zeroizing::new("pw".into()))),
                &binding()
            )
            .is_ok()
        );
    }

    #[test]
    fn rsa_and_foreign_formats_are_refused_before_any_connection() {
        let rsa = synthetic_rsa_key();
        assert!(rsa.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"));
        let failure = admit(material(key_secret(rsa.clone(), None)), &binding())
            .err()
            .expect("RSA is refused");
        assert_eq!(failure.code, BrowserErrorCode::UnsupportedPath);
        assert_eq!(
            decode_for_authentication(&rsa, None).unwrap_err().code,
            BrowserErrorCode::UnsupportedPath,
            "even a direct decode refuses RSA before an authentication call"
        );
        // Foreign PEM labels around random bytes, built at run time: the
        // refusal reads only the container format, so no key material is needed.
        let armored = |label: &str| {
            let mut body = [0u8; 48];
            getrandom::fill(&mut body).unwrap();
            format!(
                "-----BEGIN {label}-----\n{}\n-----END {label}-----\n",
                hex::encode(body)
            )
        };
        for foreign in [
            armored("RSA PRIVATE KEY"),
            armored("PRIVATE KEY"),
            "PuTTY-User-Key-File-3: ssh-ed25519\n".to_owned(),
            "not a key".to_owned(),
        ] {
            let failure = admit(
                material(key_secret(Zeroizing::new(foreign.clone()), None)),
                &binding(),
            )
            .err()
            .expect("foreign format is refused");
            assert_eq!(failure.code, BrowserErrorCode::UnsupportedPath, "{foreign}");
        }
        let huge = Zeroizing::new("A".repeat(MAX_PRIVATE_KEY_TEXT + 1));
        assert!(admit(material(key_secret(huge, None)), &binding()).is_err());
    }

    #[test]
    fn a_wrong_or_missing_passphrase_fails_locally_as_unauthorized() {
        let text = generated_key(Algorithm::Ed25519, Some("right"));
        // Admission reads only the public header: the passphrase is not
        // checked (and the private section not decrypted) before authentication.
        assert!(
            admit(
                material(key_secret(text.clone(), Some("wrong"))),
                &binding()
            )
            .is_ok()
        );
        assert_eq!(
            decode_for_authentication(&text, Some("wrong"))
                .unwrap_err()
                .code,
            BrowserErrorCode::Unauthorized
        );
        assert_eq!(
            decode_for_authentication(&text, None).unwrap_err().code,
            BrowserErrorCode::Unauthorized
        );
    }

    #[test]
    fn endpoint_user_and_secret_text_are_bounded() {
        let mut bad_host = material(SftpSecret::Password(Zeroizing::new("pw".into())));
        bad_host.endpoint.host = "host name".into();
        assert!(admit(bad_host, &binding()).is_err());
        let mut no_port = material(SftpSecret::Password(Zeroizing::new("pw".into())));
        no_port.endpoint.port = 0;
        assert!(admit(no_port, &binding()).is_err());
        let mut control_user = material(SftpSecret::Password(Zeroizing::new("pw".into())));
        control_user.username = "a\nb".into();
        assert!(admit(control_user, &binding()).is_err());
        let empty = material(SftpSecret::Password(Zeroizing::new(String::new())));
        assert!(admit(empty, &binding()).is_err());
        let long = material(SftpSecret::Password(Zeroizing::new(
            "p".repeat(MAX_SECRET_TEXT + 1),
        )));
        assert!(admit(long, &binding()).is_err());
    }
}
