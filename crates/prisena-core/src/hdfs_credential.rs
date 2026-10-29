//! Native-only HDFS keytab ownership and distinct vault secret envelope.
//! No filesystem, network, acquisition, serde or WebView interface.

use crate::connection_registry::{
    MAX_NATIVE_CREDENTIAL_PAYLOAD_BYTES, NativeCredentialPayload, NativeStaticCredentialError,
};
use prisena_hdfs_auth::{KeyConfirmation, confirm_keytab};
use prisena_hdfs_contract::Principal;
use zeroize::Zeroizing;

pub const MAX_HDFS_KEYTAB_BYTES: usize = 45 * 1024;
const MAGIC: &[u8; 4] = b"PSHK";
const VERSION: u8 = 1;
const HEADER_BYTES: usize = 13;
const MAX_PRINCIPAL_BYTES: usize = 1024;

/// One imported owned copy, admitted for the exact explicit client. It has no
/// Debug/Clone/serde or raw keytab getter. Its source file is never retained.
pub struct NativeHdfsCredential {
    client: Principal,
    raw: Zeroizing<Vec<u8>>,
    confirmation: KeyConfirmation,
}

impl NativeHdfsCredential {
    pub fn new(
        client_principal: &str,
        raw: Zeroizing<Vec<u8>>,
    ) -> Result<Self, NativeStaticCredentialError> {
        if !(2..=MAX_HDFS_KEYTAB_BYTES).contains(&raw.len()) {
            return Err(NativeStaticCredentialError::Invalid);
        }
        let client =
            Principal::new(client_principal).map_err(|_| NativeStaticCredentialError::Invalid)?;
        let confirmation =
            confirm_keytab(&client, &raw).map_err(|_| NativeStaticCredentialError::Invalid)?;
        Ok(Self {
            client,
            raw,
            confirmation,
        })
    }

    /// Safe native metadata only, independently checked against the complete
    /// imported bytes. It is not a remote authentication or vault-status proof.
    pub fn client_principal(&self) -> &str {
        self.client.as_str()
    }

    pub fn key_confirmation(&self) -> KeyConfirmation {
        self.confirmation
    }

    pub(crate) fn into_payload(
        self,
    ) -> Result<NativeCredentialPayload, NativeStaticCredentialError> {
        let principal = self.client.as_str().as_bytes();
        let length = HEADER_BYTES
            .checked_add(principal.len())
            .and_then(|length| length.checked_add(self.raw.len()))
            .filter(|length| *length <= MAX_NATIVE_CREDENTIAL_PAYLOAD_BYTES)
            .ok_or(NativeStaticCredentialError::Invalid)?;
        let principal_length =
            u32::try_from(principal.len()).map_err(|_| NativeStaticCredentialError::Invalid)?;
        let raw_length =
            u32::try_from(self.raw.len()).map_err(|_| NativeStaticCredentialError::Invalid)?;
        let mut encoded = Zeroizing::new(Vec::new());
        encoded
            .try_reserve_exact(length)
            .map_err(|_| NativeStaticCredentialError::Invalid)?;
        encoded.extend_from_slice(MAGIC);
        encoded.push(VERSION);
        encoded.extend_from_slice(&principal_length.to_be_bytes());
        encoded.extend_from_slice(&raw_length.to_be_bytes());
        encoded.extend_from_slice(principal);
        encoded.extend_from_slice(&self.raw);
        NativeCredentialPayload::from_zeroizing(encoded)
    }
}

/// Validate this envelope and its committed native principal before any future
/// acquisition. AWS's PSKC decoder never calls or accepts this PSHK branch.
/// This returns only safe facts; it lends no raw keytab or secret-key material.
pub fn validate_hdfs_credential_payload(
    expected_client: &str,
    payload: &NativeCredentialPayload,
) -> Result<KeyConfirmation, NativeStaticCredentialError> {
    let raw = borrowed_hdfs_keytab(expected_client, payload)?;
    let client =
        Principal::new(expected_client).map_err(|_| NativeStaticCredentialError::Invalid)?;
    confirm_keytab(&client, raw).map_err(|_| NativeStaticCredentialError::Invalid)
}

/// Borrow the exact committed envelope without copying its keytab. Only native
/// authority callers may use this; the caller owns the zeroizing payload and
/// must independently validate current key selection through auth::prepare.
pub(crate) fn borrowed_hdfs_keytab<'a>(
    expected_client: &str,
    payload: &'a NativeCredentialPayload,
) -> Result<&'a [u8], NativeStaticCredentialError> {
    let bytes = payload.as_bytes();
    if bytes.len() < HEADER_BYTES
        || bytes.len() > MAX_NATIVE_CREDENTIAL_PAYLOAD_BYTES
        || bytes.get(..4) != Some(MAGIC.as_slice())
        || bytes[4] != VERSION
    {
        return Err(NativeStaticCredentialError::Invalid);
    }
    let length = |offset: usize| -> Result<usize, NativeStaticCredentialError> {
        let field: [u8; 4] = bytes
            .get(offset..offset + 4)
            .ok_or(NativeStaticCredentialError::Invalid)?
            .try_into()
            .map_err(|_| NativeStaticCredentialError::Invalid)?;
        usize::try_from(u32::from_be_bytes(field)).map_err(|_| NativeStaticCredentialError::Invalid)
    };
    let principal_length = length(5)?;
    let raw_length = length(9)?;
    if !(1..=MAX_PRINCIPAL_BYTES).contains(&principal_length)
        || !(2..=MAX_HDFS_KEYTAB_BYTES).contains(&raw_length)
    {
        return Err(NativeStaticCredentialError::Invalid);
    }
    let raw_start = HEADER_BYTES
        .checked_add(principal_length)
        .ok_or(NativeStaticCredentialError::Invalid)?;
    let end = raw_start
        .checked_add(raw_length)
        .ok_or(NativeStaticCredentialError::Invalid)?;
    if end != bytes.len() {
        return Err(NativeStaticCredentialError::Invalid);
    }
    let text = std::str::from_utf8(&bytes[HEADER_BYTES..raw_start])
        .map_err(|_| NativeStaticCredentialError::Invalid)?;
    let stored = Principal::new(text).map_err(|_| NativeStaticCredentialError::Invalid)?;
    let expected =
        Principal::new(expected_client).map_err(|_| NativeStaticCredentialError::Invalid)?;
    if stored != expected {
        return Err(NativeStaticCredentialError::Invalid);
    }
    Ok(&bytes[raw_start..end])
}
