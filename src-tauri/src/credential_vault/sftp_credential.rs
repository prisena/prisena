//! Native-only PSSH v1 framing from the archived SFTP credential owner.

use prisena_core::workspace_root::{
    MAX_PRIVATE_KEY_TEXT, MAX_SECRET_TEXT, SftpAuthenticationMethodV1, SftpKeyHeader,
    SftpKeyImportError, SftpSecret, inspect_sftp_key,
};
use zeroize::Zeroizing;

const MAGIC: &[u8; 4] = b"PSSH";
const VERSION: u8 = 1;
const PASSWORD: u8 = 1;
const PRIVATE_KEY: u8 = 2;
const HEADER_BYTES: usize = 14;
const ABSENT_PASSPHRASE: u32 = u32::MAX;
const MAX_PAYLOAD_BYTES: usize = HEADER_BYTES + MAX_PRIVATE_KEY_TEXT + MAX_SECRET_TEXT;
const _: () = assert!(MAX_PAYLOAD_BYTES <= prisena_credential_vault::MAX_PAYLOAD_BYTES);

pub(crate) const MAX_SFTP_PRIVATE_KEY_FILE_BYTES: usize = MAX_PRIVATE_KEY_TEXT;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NativeSftpCredentialError {
    Invalid,
    UnsupportedKey,
    PassphraseRequired,
    PassphraseIncorrect,
}

impl From<SftpKeyImportError> for NativeSftpCredentialError {
    fn from(error: SftpKeyImportError) -> Self {
        match error {
            SftpKeyImportError::Unsupported => Self::UnsupportedKey,
            SftpKeyImportError::PassphraseRequired => Self::PassphraseRequired,
            SftpKeyImportError::PassphraseIncorrect => Self::PassphraseIncorrect,
        }
    }
}

/// One validated, zeroizing envelope for the native Settings transaction.
pub(crate) struct NativeSftpCredential {
    method: SftpAuthenticationMethodV1,
    payload: Zeroizing<Vec<u8>>,
}

impl NativeSftpCredential {
    pub(crate) fn password(password: Zeroizing<String>) -> Result<Self, NativeSftpCredentialError> {
        if password.is_empty() || password.len() > MAX_SECRET_TEXT {
            return Err(NativeSftpCredentialError::Invalid);
        }
        let payload = pack(PASSWORD, password.as_bytes(), None)?;
        Ok(Self {
            method: SftpAuthenticationMethodV1::Password,
            payload,
        })
    }

    pub(crate) fn inspect_private_key(
        openssh: &str,
    ) -> Result<SftpKeyHeader, NativeSftpCredentialError> {
        inspect_sftp_key(openssh).map_err(Into::into)
    }

    /// Run the bounded trial decryption before accepting a private key.
    pub(crate) fn private_key(
        openssh: Zeroizing<String>,
        passphrase: Option<Zeroizing<String>>,
    ) -> Result<Self, NativeSftpCredentialError> {
        if openssh.len() > MAX_PRIVATE_KEY_TEXT
            || passphrase
                .as_ref()
                .is_some_and(|value| value.is_empty() || value.len() > MAX_SECRET_TEXT)
        {
            return Err(NativeSftpCredentialError::UnsupportedKey);
        }
        let payload = pack(
            PRIVATE_KEY,
            openssh.as_bytes(),
            passphrase.as_ref().map(|value| value.as_bytes()),
        )?;
        SftpSecret::PrivateKey {
            openssh,
            passphrase,
        }
        .check_for_storage()?;
        Ok(Self {
            method: SftpAuthenticationMethodV1::OpenSshPrivateKey,
            payload,
        })
    }

    pub(crate) fn method(&self) -> SftpAuthenticationMethodV1 {
        self.method
    }

    pub(crate) fn payload(&self) -> &[u8] {
        self.payload.as_slice()
    }
}

fn pack(
    kind: u8,
    secret: &[u8],
    passphrase: Option<&[u8]>,
) -> Result<Zeroizing<Vec<u8>>, NativeSftpCredentialError> {
    let invalid = NativeSftpCredentialError::Invalid;
    let length = HEADER_BYTES + secret.len() + passphrase.map_or(0, <[u8]>::len);
    if length > MAX_PAYLOAD_BYTES {
        return Err(invalid);
    }
    let secret_length = u32::try_from(secret.len()).map_err(|_| invalid)?;
    let phrase_length = passphrase
        .map(|value| u32::try_from(value.len()))
        .transpose()
        .map_err(|_| invalid)?
        .unwrap_or(ABSENT_PASSPHRASE);
    let mut encoded = Zeroizing::new(Vec::new());
    encoded.try_reserve_exact(length).map_err(|_| invalid)?;
    encoded.extend_from_slice(MAGIC);
    encoded.extend_from_slice(&[VERSION, kind]);
    encoded.extend_from_slice(&secret_length.to_be_bytes());
    encoded.extend_from_slice(&phrase_length.to_be_bytes());
    encoded.extend_from_slice(secret);
    if let Some(phrase) = passphrase {
        encoded.extend_from_slice(phrase);
    }
    Ok(encoded)
}

pub(crate) fn decode_sftp_secret(
    expected: SftpAuthenticationMethodV1,
    bytes: &[u8],
) -> Result<SftpSecret, NativeSftpCredentialError> {
    let invalid = NativeSftpCredentialError::Invalid;
    if bytes.len() < HEADER_BYTES
        || bytes.len() > MAX_PAYLOAD_BYTES
        || bytes.get(..4) != Some(MAGIC.as_slice())
        || bytes[4] != VERSION
    {
        return Err(invalid);
    }
    let field = |offset: usize| -> Result<u32, NativeSftpCredentialError> {
        let value = bytes.get(offset..offset + 4).ok_or(invalid)?;
        Ok(u32::from_be_bytes(value.try_into().map_err(|_| invalid)?))
    };
    let length = usize::try_from(field(6)?).map_err(|_| invalid)?;
    let (kind, maximum) = match expected {
        SftpAuthenticationMethodV1::Password => (PASSWORD, MAX_SECRET_TEXT),
        SftpAuthenticationMethodV1::OpenSshPrivateKey => (PRIVATE_KEY, MAX_PRIVATE_KEY_TEXT),
    };
    if bytes[5] != kind || !(1..=maximum).contains(&length) {
        return Err(invalid);
    }
    let phrase_length = match field(10)? {
        ABSENT_PASSPHRASE => None,
        length if kind == PRIVATE_KEY && (1..=MAX_SECRET_TEXT as u32).contains(&length) => {
            Some(length as usize)
        }
        _ => return Err(invalid),
    };
    let secret_end = HEADER_BYTES + length;
    if secret_end + phrase_length.unwrap_or(0) != bytes.len() {
        return Err(invalid);
    }
    let text = |range: std::ops::Range<usize>| {
        std::str::from_utf8(&bytes[range])
            .map(|value| Zeroizing::new(value.to_owned()))
            .map_err(|_| invalid)
    };
    let secret = text(HEADER_BYTES..secret_end)?;
    Ok(match expected {
        SftpAuthenticationMethodV1::Password => SftpSecret::Password(secret),
        SftpAuthenticationMethodV1::OpenSshPrivateKey => SftpSecret::PrivateKey {
            openssh: secret,
            passphrase: phrase_length
                .map(|_| text(secret_end..bytes.len()))
                .transpose()?,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archived_password_envelope_round_trips_and_is_bound_to_the_configured_method() {
        let credential =
            NativeSftpCredential::password(Zeroizing::new(" fixture password ".into())).unwrap();
        let bytes = credential.payload();
        assert_eq!(&bytes[..6], b"PSSH\x01\x01");
        assert_eq!(&bytes[10..14], [0xff; 4]);
        let SftpSecret::Password(password) =
            decode_sftp_secret(credential.method(), bytes).unwrap()
        else {
            panic!("password must use the password envelope")
        };
        assert_eq!(password.as_str(), " fixture password ");
        assert!(matches!(
            decode_sftp_secret(SftpAuthenticationMethodV1::OpenSshPrivateKey, bytes),
            Err(NativeSftpCredentialError::Invalid)
        ));
        let mut wrong_protocol = Zeroizing::new(bytes.to_vec());
        wrong_protocol[..4].copy_from_slice(b"PSKC");
        assert!(matches!(
            decode_sftp_secret(credential.method(), wrong_protocol.as_slice()),
            Err(NativeSftpCredentialError::Invalid)
        ));
    }
}
