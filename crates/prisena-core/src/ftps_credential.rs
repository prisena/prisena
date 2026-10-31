//! Native-only FTPS password ownership and its distinct vault envelope (D7).
//! No filesystem, network, acquisition, serde or WebView interface.
//!
//! An FTPS secret is one password. It enters only through the owner-Window
//! native sheet and is admitted by the WP11a Driver's own rule before the
//! vault: CR, LF and NUL cannot travel on an FTP control line, so such a
//! password is refused here rather than at the first connection. It is
//! stored as one PFTP version 1 envelope; S3's PSKC, HDFS's PSHK and SFTP's
//! PSSH decoders never accept it, and it never accepts theirs. The user name
//! is non-secret settings state (`ftps_settings`). Owners are zeroizing; no
//! byte-erasure promise follows.

use crate::connection_registry::{
    MAX_NATIVE_CREDENTIAL_PAYLOAD_BYTES, NativeCredentialPayload, NativeStaticCredentialError,
};
use std::fmt;
use zeroize::Zeroizing;

const MAGIC: &[u8; 4] = b"PFTP";
const VERSION: u8 = 1;
/// Magic, version and the password length (big-endian `u32`).
const HEADER_BYTES: usize = 9;
/// The SFTP password bound (WP10b): far above real passwords, far below a
/// control-reply line budget a server would accept.
pub const MAX_FTPS_PASSWORD_BYTES: usize = 4 * 1024;
/// The largest envelope, far below the vault's 64 KiB payload limit.
pub const MAX_FTPS_CREDENTIAL_PAYLOAD_BYTES: usize = HEADER_BYTES + MAX_FTPS_PASSWORD_BYTES;
const _: () = assert!(MAX_FTPS_CREDENTIAL_PAYLOAD_BYTES <= MAX_NATIVE_CREDENTIAL_PAYLOAD_BYTES);

/// A refused native FTPS password. It never names or echoes the value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeFtpsCredentialError {
    /// Empty or longer than [`MAX_FTPS_PASSWORD_BYTES`].
    Invalid,
    /// Holds CR, LF or NUL, which an FTP control line cannot carry.
    Unrepresentable,
}

fn admit(password: &[u8]) -> Result<(), NativeFtpsCredentialError> {
    if password.is_empty() || password.len() > MAX_FTPS_PASSWORD_BYTES {
        return Err(NativeFtpsCredentialError::Invalid);
    }
    if password
        .iter()
        .any(|byte| matches!(byte, b'\r' | b'\n' | 0))
    {
        return Err(NativeFtpsCredentialError::Unrepresentable);
    }
    Ok(())
}

/// One admitted native password. No Debug/Clone/serde or secret getter.
pub struct NativeFtpsCredential {
    password: Zeroizing<String>,
}

impl NativeFtpsCredential {
    pub fn password(password: Zeroizing<String>) -> Result<Self, NativeFtpsCredentialError> {
        admit(password.as_bytes())?;
        Ok(Self { password })
    }

    pub(crate) fn into_payload(
        self,
    ) -> Result<NativeCredentialPayload, NativeStaticCredentialError> {
        let password = self.password.as_bytes();
        let length =
            u32::try_from(password.len()).map_err(|_| NativeStaticCredentialError::Invalid)?;
        let total = HEADER_BYTES
            .checked_add(password.len())
            .filter(|total| *total <= MAX_FTPS_CREDENTIAL_PAYLOAD_BYTES)
            .ok_or(NativeStaticCredentialError::Invalid)?;
        let mut encoded = Zeroizing::new(Vec::new());
        encoded
            .try_reserve_exact(total)
            .map_err(|_| NativeStaticCredentialError::Invalid)?;
        encoded.extend_from_slice(MAGIC);
        encoded.push(VERSION);
        encoded.extend_from_slice(&length.to_be_bytes());
        encoded.extend_from_slice(password);
        NativeCredentialPayload::from_zeroizing(encoded)
    }
}

impl fmt::Debug for NativeFtpsCredential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NativeFtpsCredential([REDACTED])")
    }
}

/// Decode the exact committed envelope into the Driver's zeroizing password
/// bytes. Only native acquisition may call this; the Driver's own control
/// line check still runs before any credential is written.
pub(crate) fn ftps_password_from_payload(
    payload: &NativeCredentialPayload,
) -> Result<Zeroizing<Vec<u8>>, NativeStaticCredentialError> {
    let invalid = NativeStaticCredentialError::Invalid;
    let bytes = payload.as_bytes();
    if bytes.len() < HEADER_BYTES
        || bytes.len() > MAX_FTPS_CREDENTIAL_PAYLOAD_BYTES
        || bytes.get(..4) != Some(MAGIC.as_slice())
        || bytes[4] != VERSION
    {
        return Err(invalid);
    }
    let length: [u8; 4] = bytes[5..9].try_into().map_err(|_| invalid)?;
    let length = usize::try_from(u32::from_be_bytes(length)).map_err(|_| invalid)?;
    if HEADER_BYTES.checked_add(length) != Some(bytes.len()) {
        return Err(invalid);
    }
    let password = &bytes[HEADER_BYTES..];
    if std::str::from_utf8(password).is_err() || admit(password).is_err() {
        return Err(invalid);
    }
    Ok(Zeroizing::new(password.to_vec()))
}

/// Validate a committed envelope: framing, bounds and the control-line rule.
/// It lends no secret.
pub fn validate_ftps_credential_payload(
    payload: &NativeCredentialPayload,
) -> Result<(), NativeStaticCredentialError> {
    ftps_password_from_payload(payload).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn password(text: &str) -> NativeFtpsCredential {
        NativeFtpsCredential::password(Zeroizing::new(text.to_owned())).unwrap()
    }

    fn decode(bytes: &[u8]) -> Result<Zeroizing<Vec<u8>>, NativeStaticCredentialError> {
        ftps_password_from_payload(&NativeCredentialPayload::new(bytes.to_vec()).unwrap())
    }

    #[test]
    fn the_password_envelope_round_trips_and_is_bounded() {
        let payload = password("correct horse").into_payload().unwrap();
        assert_eq!(&payload.as_bytes()[..4], b"PFTP");
        assert_eq!(payload.as_bytes().len(), HEADER_BYTES + 13);
        assert_eq!(
            ftps_password_from_payload(&payload).unwrap().as_slice(),
            b"correct horse"
        );
        assert!(validate_ftps_credential_payload(&payload).is_ok());
        let longest = password(&"p".repeat(MAX_FTPS_PASSWORD_BYTES))
            .into_payload()
            .unwrap();
        assert_eq!(longest.as_bytes().len(), MAX_FTPS_CREDENTIAL_PAYLOAD_BYTES);
        assert_eq!(
            format!("{:?}", password("sentinel-secret")),
            "NativeFtpsCredential([REDACTED])"
        );
    }

    #[test]
    fn admission_refuses_empty_oversize_and_control_line_breaking_passwords() {
        let refused =
            |text: &str| NativeFtpsCredential::password(Zeroizing::new(text.to_owned())).map(drop);
        assert_eq!(refused(""), Err(NativeFtpsCredentialError::Invalid));
        assert_eq!(
            refused(&"p".repeat(MAX_FTPS_PASSWORD_BYTES + 1)),
            Err(NativeFtpsCredentialError::Invalid)
        );
        for text in ["a\rb", "a\nPASS x", "a\0b"] {
            assert_eq!(
                refused(text),
                Err(NativeFtpsCredentialError::Unrepresentable),
                "{text:?}"
            );
        }
        assert!(refused("tab\tand spaces are fine é").is_ok());
    }

    #[test]
    fn decoding_refuses_foreign_or_malformed_envelopes_without_reading_past_them() {
        let valid = password("pw").into_payload().unwrap();
        let bytes = valid.as_bytes().to_vec();
        assert!(decode(&bytes).is_ok());
        for (index, value) in [(0, b'X'), (4, 2)] {
            let mut changed = bytes.clone();
            changed[index] = value;
            assert!(decode(&changed).is_err(), "byte {index}");
        }
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        let mut trailing = bytes.clone();
        trailing.push(b'x');
        assert!(decode(&trailing).is_err());
        let mut huge = bytes.clone();
        huge[5..9].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(decode(&huge).is_err());
        let mut empty = bytes.clone();
        empty.truncate(HEADER_BYTES);
        empty[5..9].copy_from_slice(&0u32.to_be_bytes());
        assert!(decode(&empty).is_err(), "an empty password");
        // Other protocols' envelopes are never an FTPS password.
        assert!(decode(b"PSKC\x02not-ftps").is_err());
        assert!(decode(b"PSHK\x01not-ftps").is_err());
        assert!(decode(b"PSSH\x01\x01\x00\x00\x00\x02\xff\xff\xff\xffpw").is_err());
        // A stored control-line break or non-UTF-8 byte is refused.
        let mut broken = bytes.clone();
        let last = broken.len() - 1;
        broken[last] = b'\n';
        assert!(decode(&broken).is_err());
        broken[last] = 0xff;
        assert!(decode(&broken).is_err());
        // And the SFTP decoder never reads an FTPS envelope as a password.
        assert!(
            crate::sftp_credential::validate_sftp_credential_payload(
                crate::sftp_settings::SftpAuthenticationMethodV1::Password,
                &valid
            )
            .is_err()
        );
    }
}
