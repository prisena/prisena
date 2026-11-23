//! Native FTPS password admission and the archived PFTP v1 Vault envelope.

use prisena_core::workspace_root::MAX_FTPS_PASSWORD_BYTES;
use zeroize::Zeroizing;

const MAGIC: &[u8; 4] = b"PFTP";
const VERSION: u8 = 1;
const HEADER_BYTES: usize = 9;
const MAX_PAYLOAD_BYTES: usize = HEADER_BYTES + MAX_FTPS_PASSWORD_BYTES;
const _: () = assert!(MAX_PAYLOAD_BYTES <= prisena_credential_vault::MAX_PAYLOAD_BYTES);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum NativeFtpsCredentialError {
    Invalid,
    Unrepresentable,
}

fn validate(password: &[u8]) -> Result<(), NativeFtpsCredentialError> {
    if !(1..=MAX_FTPS_PASSWORD_BYTES).contains(&password.len()) {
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

pub(crate) struct NativeFtpsCredential(Zeroizing<Vec<u8>>);

impl NativeFtpsCredential {
    pub(crate) fn password(password: Zeroizing<String>) -> Result<Self, NativeFtpsCredentialError> {
        validate(password.as_bytes())?;
        let length =
            u32::try_from(password.len()).map_err(|_| NativeFtpsCredentialError::Invalid)?;
        let mut bytes = Zeroizing::new(Vec::new());
        bytes
            .try_reserve_exact(HEADER_BYTES + password.len())
            .map_err(|_| NativeFtpsCredentialError::Invalid)?;
        bytes.extend_from_slice(MAGIC);
        bytes.push(VERSION);
        bytes.extend_from_slice(&length.to_be_bytes());
        bytes.extend_from_slice(password.as_bytes());
        Ok(Self(bytes))
    }

    pub(crate) fn payload(&self) -> &[u8] {
        self.0.as_slice()
    }
}

pub(crate) fn decode_ftps_password(
    bytes: &[u8],
) -> Result<Zeroizing<String>, NativeFtpsCredentialError> {
    let invalid = NativeFtpsCredentialError::Invalid;
    if bytes.len() < HEADER_BYTES
        || bytes.len() > MAX_PAYLOAD_BYTES
        || bytes.get(..4) != Some(MAGIC.as_slice())
        || bytes[4] != VERSION
    {
        return Err(invalid);
    }
    let length = u32::from_be_bytes(bytes[5..9].try_into().map_err(|_| invalid)?) as usize;
    let password = &bytes[HEADER_BYTES..];
    if password.len() != length {
        return Err(invalid);
    }
    validate(password)?;
    std::str::from_utf8(password)
        .map(|value| Zeroizing::new(value.to_owned()))
        .map_err(|_| invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archived_ftps_envelope_round_trips_and_refuses_control_lines() {
        let credential =
            NativeFtpsCredential::password(Zeroizing::new(" fixture password ".into())).unwrap();
        assert_eq!(&credential.payload()[..5], b"PFTP\x01");
        assert_eq!(
            decode_ftps_password(credential.payload()).unwrap().as_str(),
            " fixture password "
        );
        let mut wrong_protocol = Zeroizing::new(credential.payload().to_vec());
        wrong_protocol[..4].copy_from_slice(b"PSSH");
        assert_eq!(
            decode_ftps_password(&wrong_protocol).err(),
            Some(NativeFtpsCredentialError::Invalid)
        );
        for forbidden in ["a\0b", "a\rb", "a\nb"] {
            let result = NativeFtpsCredential::password(Zeroizing::new(forbidden.into()));
            assert_eq!(
                result.err(),
                Some(NativeFtpsCredentialError::Unrepresentable)
            );
        }
    }
}
