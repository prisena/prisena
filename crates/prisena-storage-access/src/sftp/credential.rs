//! The bounded OpenSSH credential admission from the archived SFTP Driver.

use std::sync::Arc;

use russh::keys::ssh_key::{Algorithm, Kdf, PrivateKey};
use zeroize::Zeroizing;

use crate::StorageFailure;

pub const MAX_PRIVATE_KEY_TEXT: usize = 16 * 1024;
pub const MAX_SECRET_TEXT: usize = 4 * 1024;

const MAX_KDF_ROUNDS: u32 = 128;
const MAX_KDF_SALT: usize = 64;

/// Owned material for one SSH authentication.
pub enum SftpSecret {
    Password(Zeroizing<String>),
    PrivateKey {
        openssh: Zeroizing<String>,
        passphrase: Option<Zeroizing<String>>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SftpKeyImportError {
    Unsupported,
    PassphraseRequired,
    PassphraseIncorrect,
}

fn parse_key(openssh: &str) -> Result<PrivateKey, SftpKeyImportError> {
    if openssh.len() > MAX_PRIVATE_KEY_TEXT {
        return Err(SftpKeyImportError::Unsupported);
    }
    let key = PrivateKey::from_openssh(openssh.as_bytes())
        .map_err(|_| SftpKeyImportError::Unsupported)?;
    if !matches!(
        key.algorithm(),
        Algorithm::Ed25519 | Algorithm::Ecdsa { .. }
    ) {
        return Err(SftpKeyImportError::Unsupported);
    }
    if key.is_encrypted()
        && (!matches!(key.kdf(), Kdf::Bcrypt { salt, rounds }
            if (1..=MAX_KDF_ROUNDS).contains(rounds) && (1..=MAX_KDF_SALT).contains(&salt.len()))
            || key.cipher().key_and_iv_size().is_none())
    {
        return Err(SftpKeyImportError::Unsupported);
    }
    Ok(key)
}

/// Inspect the unencrypted OpenSSH header before asking for a passphrase.
pub fn sftp_key_needs_passphrase(openssh: &str) -> Result<bool, SftpKeyImportError> {
    parse_key(openssh).map(|key| key.is_encrypted())
}

/// The native selection sheet presents these facts before accepting a key.
#[derive(Debug, Eq, PartialEq)]
pub struct SftpKeyHeader {
    pub algorithm: String,
    pub encrypted: bool,
}

pub fn inspect_sftp_key(openssh: &str) -> Result<SftpKeyHeader, SftpKeyImportError> {
    let key = parse_key(openssh)?;
    Ok(SftpKeyHeader {
        algorithm: key.algorithm().as_str().to_owned(),
        encrypted: key.is_encrypted(),
    })
}

pub(super) enum SftpAuthentication {
    Password(Zeroizing<String>),
    PrivateKey(Arc<PrivateKey>),
}

impl SftpSecret {
    /// Trial-decrypt on the bounded blocking pool before committing to the
    /// vault. Dropping the returned authentication values drops plaintext.
    pub fn check_for_storage(self) -> Result<(), SftpKeyImportError> {
        self.prepare().map(drop)
    }

    /// Refuse unsupported key algorithms or derivation costs before TCP.
    pub(super) fn validate(&self) -> Result<(), SftpKeyImportError> {
        match self {
            Self::Password(value) if !value.is_empty() && value.len() <= MAX_SECRET_TEXT => Ok(()),
            Self::Password(_) => Err(SftpKeyImportError::Unsupported),
            Self::PrivateKey {
                openssh,
                passphrase,
            } => {
                if passphrase
                    .as_ref()
                    .is_some_and(|value| value.len() > MAX_SECRET_TEXT)
                {
                    return Err(SftpKeyImportError::Unsupported);
                }
                let key = parse_key(openssh)?;
                if key.is_encrypted() && passphrase.is_none() {
                    return Err(SftpKeyImportError::PassphraseRequired);
                }
                Ok(())
            }
        }
    }

    pub(super) fn prepare(self) -> Result<SftpAuthentication, SftpKeyImportError> {
        match self {
            Self::Password(password) => {
                if password.is_empty() || password.len() > MAX_SECRET_TEXT {
                    return Err(SftpKeyImportError::Unsupported);
                }
                Ok(SftpAuthentication::Password(password))
            }
            Self::PrivateKey {
                openssh,
                passphrase,
            } => {
                if passphrase
                    .as_ref()
                    .is_some_and(|value| value.len() > MAX_SECRET_TEXT)
                {
                    return Err(SftpKeyImportError::Unsupported);
                }
                let key = parse_key(&openssh)?;
                let key = if key.is_encrypted() {
                    let passphrase = passphrase.ok_or(SftpKeyImportError::PassphraseRequired)?;
                    key.decrypt(passphrase.as_bytes())
                        .map_err(|_| SftpKeyImportError::PassphraseIncorrect)?
                } else {
                    key
                };
                Ok(SftpAuthentication::PrivateKey(Arc::new(key)))
            }
        }
    }
}

impl From<SftpKeyImportError> for StorageFailure {
    fn from(error: SftpKeyImportError) -> Self {
        match error {
            SftpKeyImportError::Unsupported => Self::UnsupportedConfiguration,
            SftpKeyImportError::PassphraseRequired | SftpKeyImportError::PassphraseIncorrect => {
                Self::Unauthorized {
                    method_mismatch: false,
                }
            }
        }
    }
}
