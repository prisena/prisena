//! Native-only SFTP secret ownership and its distinct vault envelope (D6).
//! No filesystem, network, acquisition, serde or WebView interface.
//!
//! A secret is a password or an OpenSSH private key with an optional
//! passphrase. It enters only through the owner-Window native sheet, is
//! admitted by the WP10a Driver's own rules before the vault (RSA, DSA,
//! security-key and certificate keys, other formats and unbounded key
//! derivations are refused; a protected key is trial-decrypted so a wrong
//! passphrase never reaches the vault), and is stored as one PSSH version 1
//! envelope. S3's PSKC and HDFS's PSHK decoders never accept it, and it never
//! accepts theirs. Owners are zeroizing; no byte-erasure promise follows.

use crate::connection_registry::{
    MAX_NATIVE_CREDENTIAL_PAYLOAD_BYTES, NativeCredentialPayload, NativeStaticCredentialError,
};
use crate::sftp_settings::SftpAuthenticationMethodV1;
use crate::workspace_browser::driver::sftp::{
    ImportRefusal, MAX_PRIVATE_KEY_TEXT, MAX_SECRET_TEXT, SftpSecret, admit_for_storage,
    inspect_private_key,
};
use std::fmt;
use zeroize::Zeroizing;

const MAGIC: &[u8; 4] = b"PSSH";
const VERSION: u8 = 1;
const KIND_PASSWORD: u8 = 1;
const KIND_PRIVATE_KEY: u8 = 2;
/// Magic, version, kind, secret length and passphrase length (or absent).
const HEADER_BYTES: usize = 14;
const ABSENT_PASSPHRASE: u32 = u32::MAX;
/// The largest envelope: header, key text and passphrase, far below 64 KiB.
pub const MAX_SFTP_CREDENTIAL_PAYLOAD_BYTES: usize =
    HEADER_BYTES + MAX_PRIVATE_KEY_TEXT + MAX_SECRET_TEXT;
const _: () = assert!(MAX_SFTP_CREDENTIAL_PAYLOAD_BYTES <= MAX_NATIVE_CREDENTIAL_PAYLOAD_BYTES);
/// The native key-file read bound: the Driver's own key-text limit, so a
/// larger file is refused before any byte of it is read.
pub const MAX_SFTP_PRIVATE_KEY_FILE_BYTES: usize = MAX_PRIVATE_KEY_TEXT;

/// A refused native SFTP secret. It never names or echoes the value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeSftpCredentialError {
    Invalid,
    /// RSA, DSA, security-key or certificate keys, other formats, or a key
    /// derivation above the Driver's bound.
    UnsupportedKey,
    PassphraseRequired,
    PassphraseIncorrect,
}

impl From<ImportRefusal> for NativeSftpCredentialError {
    fn from(refusal: ImportRefusal) -> Self {
        match refusal {
            ImportRefusal::Unsupported => Self::UnsupportedKey,
            ImportRefusal::PassphraseRequired => Self::PassphraseRequired,
            ImportRefusal::PassphraseIncorrect => Self::PassphraseIncorrect,
            ImportRefusal::Invalid => Self::Invalid,
        }
    }
}

/// The public header of a selected private key, for the native sheet only.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SftpPrivateKeyFacts {
    pub algorithm: String,
    pub encrypted: bool,
}

/// One admitted native secret. No Debug/Clone/serde or secret getter; the
/// selected key file is never retained.
pub struct NativeSftpCredential {
    secret: SftpSecret,
}

impl NativeSftpCredential {
    pub fn password(password: Zeroizing<String>) -> Result<Self, NativeSftpCredentialError> {
        let secret = SftpSecret::Password(password);
        admit_for_storage(&secret)?;
        Ok(Self { secret })
    }

    /// Header facts of a selected key: whether to ask for a passphrase.
    pub fn inspect_private_key(
        openssh: &str,
    ) -> Result<SftpPrivateKeyFacts, NativeSftpCredentialError> {
        let header = inspect_private_key(openssh)?;
        Ok(SftpPrivateKeyFacts {
            algorithm: header.algorithm,
            encrypted: header.encrypted,
        })
    }

    /// Complete admission, including a trial decryption of a protected key
    /// (bounded bcrypt work). Call it off the async runtime.
    pub fn private_key(
        openssh: Zeroizing<String>,
        passphrase: Option<Zeroizing<String>>,
    ) -> Result<Self, NativeSftpCredentialError> {
        let secret = SftpSecret::PrivateKey {
            openssh,
            passphrase,
        };
        admit_for_storage(&secret)?;
        Ok(Self { secret })
    }

    pub fn method(&self) -> SftpAuthenticationMethodV1 {
        method(&self.secret)
    }

    pub(crate) fn into_payload(
        self,
    ) -> Result<NativeCredentialPayload, NativeStaticCredentialError> {
        let (kind, secret, passphrase) = match &self.secret {
            SftpSecret::Password(password) => (KIND_PASSWORD, password.as_bytes(), None),
            SftpSecret::PrivateKey {
                openssh,
                passphrase,
            } => (
                KIND_PRIVATE_KEY,
                openssh.as_bytes(),
                passphrase.as_ref().map(|value| value.as_bytes()),
            ),
        };
        let invalid = |_| NativeStaticCredentialError::Invalid;
        let secret_length = u32::try_from(secret.len()).map_err(invalid)?;
        let passphrase_length = match passphrase {
            Some(passphrase) => u32::try_from(passphrase.len()).map_err(invalid)?,
            None => ABSENT_PASSPHRASE,
        };
        let length = HEADER_BYTES
            .checked_add(secret.len())
            .and_then(|length| length.checked_add(passphrase.map_or(0, <[u8]>::len)))
            .filter(|length| *length <= MAX_SFTP_CREDENTIAL_PAYLOAD_BYTES)
            .ok_or(NativeStaticCredentialError::Invalid)?;
        let mut encoded = Zeroizing::new(Vec::new());
        encoded
            .try_reserve_exact(length)
            .map_err(|_| NativeStaticCredentialError::Invalid)?;
        encoded.extend_from_slice(MAGIC);
        encoded.push(VERSION);
        encoded.push(kind);
        encoded.extend_from_slice(&secret_length.to_be_bytes());
        encoded.extend_from_slice(&passphrase_length.to_be_bytes());
        encoded.extend_from_slice(secret);
        if let Some(passphrase) = passphrase {
            encoded.extend_from_slice(passphrase);
        }
        NativeCredentialPayload::from_zeroizing(encoded)
    }
}

impl fmt::Debug for NativeSftpCredential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NativeSftpCredential([REDACTED])")
    }
}

fn method(secret: &SftpSecret) -> SftpAuthenticationMethodV1 {
    match secret {
        SftpSecret::Password(_) => SftpAuthenticationMethodV1::Password,
        SftpSecret::PrivateKey { .. } => SftpAuthenticationMethodV1::OpenSshPrivateKey,
    }
}

/// Decode the exact committed envelope for the configured method into the
/// Driver's zeroizing secret. Only native acquisition may call this; the
/// Driver's own `prepare` admission still runs before any connection.
pub(crate) fn sftp_secret_from_payload(
    expected: SftpAuthenticationMethodV1,
    payload: &NativeCredentialPayload,
) -> Result<SftpSecret, NativeStaticCredentialError> {
    let invalid = NativeStaticCredentialError::Invalid;
    let bytes = payload.as_bytes();
    if bytes.len() < HEADER_BYTES
        || bytes.len() > MAX_SFTP_CREDENTIAL_PAYLOAD_BYTES
        || bytes.get(..4) != Some(MAGIC.as_slice())
        || bytes[4] != VERSION
    {
        return Err(invalid);
    }
    let field = |offset: usize| -> Result<u32, NativeStaticCredentialError> {
        let field: [u8; 4] = bytes
            .get(offset..offset + 4)
            .ok_or(invalid)?
            .try_into()
            .map_err(|_| invalid)?;
        Ok(u32::from_be_bytes(field))
    };
    let secret_length = usize::try_from(field(6)?).map_err(|_| invalid)?;
    let passphrase_length = field(10)?;
    let (kind, maximum) = match expected {
        SftpAuthenticationMethodV1::Password => (KIND_PASSWORD, MAX_SECRET_TEXT),
        SftpAuthenticationMethodV1::OpenSshPrivateKey => (KIND_PRIVATE_KEY, MAX_PRIVATE_KEY_TEXT),
    };
    if bytes[5] != kind || !(1..=maximum).contains(&secret_length) {
        return Err(invalid);
    }
    let passphrase_length = match (kind, passphrase_length) {
        (_, ABSENT_PASSPHRASE) => None,
        (KIND_PRIVATE_KEY, length) => {
            let length = usize::try_from(length).map_err(|_| invalid)?;
            if !(1..=MAX_SECRET_TEXT).contains(&length) {
                return Err(invalid);
            }
            Some(length)
        }
        _ => return Err(invalid),
    };
    let secret_end = HEADER_BYTES.checked_add(secret_length).ok_or(invalid)?;
    let end = secret_end
        .checked_add(passphrase_length.unwrap_or(0))
        .ok_or(invalid)?;
    if end != bytes.len() {
        return Err(invalid);
    }
    let text = |range: std::ops::Range<usize>| {
        std::str::from_utf8(&bytes[range])
            .map(|text| Zeroizing::new(text.to_owned()))
            .map_err(|_| invalid)
    };
    let secret = text(HEADER_BYTES..secret_end)?;
    Ok(match kind {
        KIND_PASSWORD => SftpSecret::Password(secret),
        _ => SftpSecret::PrivateKey {
            openssh: secret,
            passphrase: passphrase_length
                .map(|_| text(secret_end..end))
                .transpose()?,
        },
    })
}

/// Validate a committed envelope for its configured method: framing, bounds
/// and the key's header admission. It decrypts nothing and lends no secret.
pub fn validate_sftp_credential_payload(
    expected: SftpAuthenticationMethodV1,
    payload: &NativeCredentialPayload,
) -> Result<(), NativeStaticCredentialError> {
    match sftp_secret_from_payload(expected, payload)? {
        SftpSecret::Password(_) => Ok(()),
        SftpSecret::PrivateKey { openssh, .. } => inspect_private_key(&openssh)
            .map(drop)
            .map_err(|_| NativeStaticCredentialError::Invalid),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_browser::driver::sftp::tests_support::{
        generated_key, generated_key_with_rounds, synthetic_rsa_key,
    };
    use russh::keys::ssh_key::Algorithm;

    fn password(text: &str) -> NativeSftpCredential {
        NativeSftpCredential::password(Zeroizing::new(text.to_owned())).unwrap()
    }

    #[test]
    fn password_and_key_envelopes_round_trip_for_their_own_method_only() {
        let payload = password("correct horse").into_payload().unwrap();
        assert_eq!(&payload.as_bytes()[..4], b"PSSH");
        let SftpSecret::Password(decoded) =
            sftp_secret_from_payload(SftpAuthenticationMethodV1::Password, &payload).unwrap()
        else {
            panic!("a password envelope");
        };
        assert_eq!(decoded.as_str(), "correct horse");
        assert!(
            sftp_secret_from_payload(SftpAuthenticationMethodV1::OpenSshPrivateKey, &payload)
                .is_err(),
            "a password never authenticates as a key"
        );

        let key = generated_key(Algorithm::Ed25519, Some("right"));
        let credential =
            NativeSftpCredential::private_key(key.clone(), Some(Zeroizing::new("right".into())))
                .unwrap();
        assert_eq!(
            credential.method(),
            SftpAuthenticationMethodV1::OpenSshPrivateKey
        );
        let payload = credential.into_payload().unwrap();
        assert!(payload.as_bytes().len() <= MAX_SFTP_CREDENTIAL_PAYLOAD_BYTES);
        let SftpSecret::PrivateKey {
            openssh,
            passphrase,
        } = sftp_secret_from_payload(SftpAuthenticationMethodV1::OpenSshPrivateKey, &payload)
            .unwrap()
        else {
            panic!("a key envelope");
        };
        assert_eq!(openssh.as_str(), key.as_str());
        assert_eq!(
            passphrase.as_ref().map(|value| value.as_str()),
            Some("right")
        );
        assert!(
            validate_sftp_credential_payload(
                SftpAuthenticationMethodV1::OpenSshPrivateKey,
                &payload
            )
            .is_ok()
        );
        assert!(
            validate_sftp_credential_payload(SftpAuthenticationMethodV1::Password, &payload)
                .is_err()
        );
        let plain =
            NativeSftpCredential::private_key(generated_key(Algorithm::Ed25519, None), None)
                .unwrap()
                .into_payload()
                .unwrap();
        assert!(matches!(
            sftp_secret_from_payload(SftpAuthenticationMethodV1::OpenSshPrivateKey, &plain),
            Ok(SftpSecret::PrivateKey {
                passphrase: None,
                ..
            })
        ));
    }

    #[test]
    fn admission_refuses_rsa_unbounded_derivation_and_wrong_passphrases_before_the_vault() {
        let rsa = synthetic_rsa_key();
        assert_eq!(
            NativeSftpCredential::inspect_private_key(&rsa).unwrap_err(),
            NativeSftpCredentialError::UnsupportedKey
        );
        assert_eq!(
            NativeSftpCredential::private_key(rsa, None).unwrap_err(),
            NativeSftpCredentialError::UnsupportedKey
        );
        let protected = generated_key(Algorithm::Ed25519, Some("right"));
        assert!(
            NativeSftpCredential::inspect_private_key(&protected)
                .unwrap()
                .encrypted
        );
        assert_eq!(
            NativeSftpCredential::private_key(
                protected.clone(),
                Some(Zeroizing::new("wrong".into()))
            )
            .unwrap_err(),
            NativeSftpCredentialError::PassphraseIncorrect
        );
        assert_eq!(
            NativeSftpCredential::private_key(protected, None).unwrap_err(),
            NativeSftpCredentialError::PassphraseRequired
        );
        // 129 rounds: refused from the header, before any key derivation.
        let slow = generated_key_with_rounds(Algorithm::Ed25519, Some("pw"), 1);
        let slow =
            crate::workspace_browser::driver::sftp::tests_support::with_kdf_rounds(&slow, 129);
        assert_eq!(
            NativeSftpCredential::private_key(slow, Some(Zeroizing::new("pw".into()))).unwrap_err(),
            NativeSftpCredentialError::UnsupportedKey
        );
        assert_eq!(
            NativeSftpCredential::password(Zeroizing::new(String::new())).unwrap_err(),
            NativeSftpCredentialError::Invalid
        );
        assert_eq!(
            NativeSftpCredential::password(Zeroizing::new("p".repeat(MAX_SECRET_TEXT + 1)))
                .unwrap_err(),
            NativeSftpCredentialError::Invalid
        );
        let oversize = Zeroizing::new("A".repeat(MAX_PRIVATE_KEY_TEXT + 1));
        assert_eq!(
            NativeSftpCredential::private_key(oversize, None).unwrap_err(),
            NativeSftpCredentialError::UnsupportedKey
        );
        assert_eq!(
            format!("{:?}", password("sentinel-secret")),
            "NativeSftpCredential([REDACTED])"
        );
    }

    #[test]
    fn decoding_is_bounded_and_refuses_foreign_or_malformed_envelopes() {
        let method = SftpAuthenticationMethodV1::Password;
        let valid = password("pw").into_payload().unwrap();
        let mut bytes = valid.as_bytes().to_vec();
        let decode = |bytes: &[u8]| {
            sftp_secret_from_payload(
                method,
                &NativeCredentialPayload::new(bytes.to_vec()).unwrap(),
            )
        };
        assert!(decode(&bytes).is_ok());
        for (index, value) in [(0, b'X'), (4, 2), (5, KIND_PRIVATE_KEY)] {
            let mut changed = bytes.clone();
            changed[index] = value;
            assert!(decode(&changed).is_err(), "byte {index}");
        }
        // A password with a passphrase, a truncation and a trailing byte.
        let mut with_passphrase = bytes.clone();
        with_passphrase[10..14].copy_from_slice(&1u32.to_be_bytes());
        with_passphrase.push(b'x');
        assert!(decode(&with_passphrase).is_err());
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        bytes.push(0);
        assert!(decode(&bytes).is_err());
        // Declared lengths beyond the payload never allocate or read past it.
        let mut huge = valid.as_bytes().to_vec();
        huge[6..10].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(decode(&huge).is_err());
        assert!(decode(b"PSKC\x02").is_err());
        assert!(decode(b"PSHK\x01").is_err());
        // Non-UTF-8 secret bytes are refused, not lossily decoded.
        let mut binary = valid.as_bytes().to_vec();
        let last = binary.len() - 1;
        binary[last] = 0xff;
        assert!(decode(&binary).is_err());
    }
}
