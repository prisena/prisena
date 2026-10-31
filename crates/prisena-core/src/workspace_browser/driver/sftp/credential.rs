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
//! (russh R7); ssh-key zeroizes decrypted key material on drop. A protected
//! key's key-derivation work is bounded at admission ([`MAX_KDF_ROUNDS`]), so
//! no declared work factor can occupy a blocking thread for long.

use russh::keys::ssh_key::{Algorithm, Kdf, PrivateKey};
use zeroize::Zeroizing;

use super::super::super::contract::{BindingRevision, BrowserFailure};
use super::super::super::wire::BrowserErrorCode;
use super::trust::HostKeyPin;

pub(crate) const MAX_PRIVATE_KEY_TEXT: usize = 16 * 1024;
pub(crate) const MAX_SECRET_TEXT: usize = 4 * 1024;
pub(super) const MAX_HOST: usize = 253;
pub(super) const MAX_USERNAME: usize = 256;

/// Largest bcrypt-pbkdf work factor admitted for a protected key (WP10a
/// prototype value, pending D8). `ssh-keygen` writes 16 rounds by default and
/// `-a 100` is the usual hardening advice. Measured on Apple Silicon, one
/// decryption costs about 7 ms of one core per round in a release build
/// (two bcrypt blocks: the AES-256 key and IV), so 128 rounds is about 0.9 s
/// and 16 about 0.1 s. A larger declared factor (the format allows up to
/// `u32::MAX`) is refused before any connection.
pub(super) const MAX_KDF_ROUNDS: u32 = 128;
/// OpenSSH writes a 16-byte salt; the format bounds it only by the key text.
pub(super) const MAX_KDF_SALT: usize = 64;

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
        qualification_reason: None,
        omissions: Default::default(),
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

/// An admitted key's decryption work: none for a plain key; for a protected
/// one, bcrypt-pbkdf within [`MAX_KDF_ROUNDS`] and a cipher ssh-key can
/// decrypt. Read from the container's cleartext header only.
fn bounded_decryption(key: &PrivateKey) -> bool {
    if !key.is_encrypted() {
        return true;
    }
    let bounded_kdf = match key.kdf() {
        Kdf::Bcrypt { salt, rounds } => {
            (1..=MAX_KDF_ROUNDS).contains(rounds) && (1..=MAX_KDF_SALT).contains(&salt.len())
        }
        _ => false,
    };
    bounded_kdf && key.cipher().key_and_iv_size().is_some()
}

/// Parses only the OpenSSH container's public part (the private section of
/// a protected key stays ciphertext) and refuses every non-v1 algorithm and
/// every unbounded key-derivation work factor.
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
    if admitted_user_key(&key.algorithm()) && bounded_decryption(&key) {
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

/// Public facts of a selected key, read from the container's cleartext header
/// only: its algorithm and whether a passphrase protects it (WP10b import).
pub(crate) struct PrivateKeyHeader {
    pub algorithm: String,
    pub encrypted: bool,
}

/// Why an import refuses a secret before it reaches the vault (WP10b).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ImportRefusal {
    /// Not an admitted v1 key: RSA, DSA, security-key, certificate, another
    /// format, an unbounded key derivation, or an oversize text.
    Unsupported,
    PassphraseRequired,
    PassphraseIncorrect,
    /// Empty or oversize text, or a passphrase for an unprotected key.
    Invalid,
}

/// The same header admission `prepare` applies, at import time: an RSA key
/// is refused here, before the vault, exactly as it is before a connection.
pub(crate) fn inspect_private_key(openssh: &str) -> Result<PrivateKeyHeader, ImportRefusal> {
    admit_private_key(openssh, None).map_err(|_| ImportRefusal::Unsupported)?;
    let key =
        PrivateKey::from_openssh(openssh.as_bytes()).map_err(|_| ImportRefusal::Unsupported)?;
    Ok(PrivateKeyHeader {
        algorithm: key.algorithm().as_str().to_owned(),
        encrypted: key.is_encrypted(),
    })
}

/// Import-time admission of a whole secret (WP10b): the Driver's own bounds
/// and, for a protected key, one trial decryption, so a wrong or missing
/// passphrase never reaches the vault. The decrypted key is dropped at once
/// (ssh-key zeroizes it). CPU-bound for a protected key (bounded by
/// [`MAX_KDF_ROUNDS`]): run it off the async runtime.
pub(crate) fn admit_for_storage(secret: &SftpSecret) -> Result<(), ImportRefusal> {
    match secret {
        SftpSecret::Password(password) => {
            if password.is_empty() || password.len() > MAX_SECRET_TEXT {
                return Err(ImportRefusal::Invalid);
            }
            Ok(())
        }
        SftpSecret::PrivateKey {
            openssh,
            passphrase,
        } => {
            if passphrase
                .as_ref()
                .is_some_and(|value| value.is_empty() || value.len() > MAX_SECRET_TEXT)
            {
                return Err(ImportRefusal::Invalid);
            }
            let header = inspect_private_key(openssh)?;
            match (header.encrypted, passphrase) {
                (false, None) => Ok(()),
                (false, Some(_)) => Err(ImportRefusal::Invalid),
                (true, None) => Err(ImportRefusal::PassphraseRequired),
                (true, Some(passphrase)) => decode_for_authentication(openssh, Some(passphrase))
                    .map(drop)
                    .map_err(|failure| match failure.code {
                        BrowserErrorCode::Unauthorized => ImportRefusal::PassphraseIncorrect,
                        _ => ImportRefusal::Unsupported,
                    }),
            }
        }
    }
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
    if !admitted_user_key(&key.algorithm()) || !bounded_decryption(&key) {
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
pub(crate) mod tests {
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
    pub(crate) fn generated_key(
        algorithm: Algorithm,
        passphrase: Option<&str>,
    ) -> Zeroizing<String> {
        generated_key_with_rounds(algorithm, passphrase, 1)
    }

    /// As [`generated_key`], with `rounds` bcrypt-pbkdf rounds.
    pub(crate) fn generated_key_with_rounds(
        algorithm: Algorithm,
        passphrase: Option<&str>,
        rounds: u32,
    ) -> Zeroizing<String> {
        let mut rng = super::super::tests::OsRng;
        let key = PrivateKey::random(&mut rng, algorithm).unwrap();
        let key = match passphrase {
            Some(passphrase) => {
                let mut salt = vec![0u8; 16];
                getrandom::fill(&mut salt).unwrap();
                key.encrypt_with(
                    Cipher::Aes256Ctr,
                    Kdf::Bcrypt { salt, rounds },
                    0x5eed_5eed,
                    passphrase,
                )
                .unwrap()
            }
            None => key,
        };
        key.to_openssh(LineEnding::LF).unwrap()
    }

    /// `text` (a protected OpenSSH key) with its bcrypt rounds replaced, so a
    /// work factor can be tested without running it: admission only parses.
    pub(crate) fn with_kdf_rounds(text: &str, rounds: u32) -> Zeroizing<String> {
        let key = PrivateKey::from_openssh(text.as_bytes()).unwrap();
        let Kdf::Bcrypt { salt, .. } = key.kdf() else {
            panic!("a protected key");
        };
        let mut bytes = key.to_bytes().unwrap();
        // "openssh-key-v1\0", string cipher, string "bcrypt", string options
        // (string salt, uint32 rounds).
        let cipher = key.cipher().as_str().len();
        let at = 15 + 4 + cipher + 4 + "bcrypt".len() + 4 + 4 + salt.len();
        bytes[at..at + 4].copy_from_slice(&rounds.to_be_bytes());
        PrivateKey::from_bytes(&bytes)
            .unwrap()
            .to_openssh(LineEnding::LF)
            .unwrap()
    }

    /// A structurally valid OpenSSH RSA key container with random numbers.
    /// It is generated at run time and never a usable RSA key: the refusal
    /// reads only the container's algorithm.
    pub(crate) fn synthetic_rsa_key() -> Zeroizing<String> {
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
    fn an_unbounded_key_derivation_is_refused_before_any_work() {
        let text = generated_key(Algorithm::Ed25519, Some("pw"));
        for (rounds, admitted) in [
            (1, true),
            (MAX_KDF_ROUNDS, true),
            (MAX_KDF_ROUNDS + 1, false),
            (u32::MAX, false),
            (0, false),
        ] {
            let patched = with_kdf_rounds(&text, rounds);
            let admission = admit(
                material(key_secret(patched.clone(), Some("pw"))),
                &binding(),
            );
            assert_eq!(admission.is_ok(), admitted, "{rounds} rounds");
            if !admitted {
                assert_eq!(
                    admission.err().unwrap().code,
                    BrowserErrorCode::UnsupportedPath
                );
                // The decode path checks the same bound before any KDF work:
                // u32::MAX rounds would otherwise run for days.
                let started = std::time::Instant::now();
                assert_eq!(
                    decode_for_authentication(&patched, Some("pw"))
                        .unwrap_err()
                        .code,
                    BrowserErrorCode::UnsupportedPath
                );
                assert!(started.elapsed() < std::time::Duration::from_secs(1));
            }
        }
    }

    #[test]
    fn import_admission_applies_the_driver_rules_and_verifies_the_passphrase() {
        let protected = generated_key(Algorithm::Ed25519, Some("right"));
        let header = inspect_private_key(&protected).unwrap();
        assert_eq!(header.algorithm, "ssh-ed25519");
        assert!(header.encrypted);
        let plain = generated_key(
            Algorithm::Ecdsa {
                curve: EcdsaCurve::NistP256,
            },
            None,
        );
        assert!(!inspect_private_key(&plain).unwrap().encrypted);
        assert_eq!(
            admit_for_storage(&key_secret(protected.clone(), Some("right"))),
            Ok(())
        );
        assert_eq!(admit_for_storage(&key_secret(plain.clone(), None)), Ok(()));
        assert_eq!(
            admit_for_storage(&key_secret(protected.clone(), Some("wrong"))),
            Err(ImportRefusal::PassphraseIncorrect)
        );
        assert_eq!(
            admit_for_storage(&key_secret(protected.clone(), None)),
            Err(ImportRefusal::PassphraseRequired)
        );
        assert_eq!(
            admit_for_storage(&key_secret(plain, Some("unused"))),
            Err(ImportRefusal::Invalid)
        );
        // RSA and an unbounded work factor are refused before the vault, by
        // the same header rule that refuses them before a connection.
        let rsa = synthetic_rsa_key();
        assert!(matches!(
            inspect_private_key(&rsa),
            Err(ImportRefusal::Unsupported)
        ));
        assert_eq!(
            admit_for_storage(&key_secret(rsa, None)),
            Err(ImportRefusal::Unsupported)
        );
        let slow = with_kdf_rounds(&protected, MAX_KDF_ROUNDS + 1);
        let started = std::time::Instant::now();
        assert_eq!(
            admit_for_storage(&key_secret(slow, Some("right"))),
            Err(ImportRefusal::Unsupported)
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(
            admit_for_storage(&SftpSecret::Password(Zeroizing::new(String::new()))),
            Err(ImportRefusal::Invalid)
        );
        assert_eq!(
            admit_for_storage(&SftpSecret::Password(Zeroizing::new(
                "p".repeat(MAX_SECRET_TEXT + 1)
            ))),
            Err(ImportRefusal::Invalid)
        );
        assert_eq!(
            admit_for_storage(&SftpSecret::Password(Zeroizing::new("pw".into()))),
            Ok(())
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
