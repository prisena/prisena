//! Native HDFS keytab ownership and the versioned PSHK Vault envelope.

use core::fmt;
use prisena_hdfs_contract::Principal;
use zeroize::Zeroizing;

use crate::{AuthFailure, KeyConfirmation, MAX_HDFS_KEYTAB_BYTES, confirm_keytab};

const MAGIC: &[u8; 4] = b"PSHK";
const VERSION: u8 = 1;
const HEADER_BYTES: usize = 13;
const MAX_PRINCIPAL_BYTES: usize = 1024;
const MAX_PAYLOAD_BYTES: usize = HEADER_BYTES + MAX_PRINCIPAL_BYTES + MAX_HDFS_KEYTAB_BYTES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HdfsCredentialError {
    InvalidEnvelope,
    ClientMismatch,
    Keytab(AuthFailure),
    Allocation,
}

impl fmt::Display for HdfsCredentialError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEnvelope => formatter.write_str("Invalid HDFS credential envelope"),
            Self::ClientMismatch => {
                formatter.write_str("HDFS Vault credential belongs to a different client")
            }
            Self::Keytab(failure) => failure.fmt(formatter),
            Self::Allocation => {
                formatter.write_str("Unable to allocate the bounded HDFS credential envelope")
            }
        }
    }
}

impl core::error::Error for HdfsCredentialError {}

/// One validated native input with zeroizing storage and an explicit client.
pub struct NativeHdfsCredential {
    client: Principal,
    raw: Zeroizing<Vec<u8>>,
}

impl NativeHdfsCredential {
    pub fn new(client: &Principal, raw: Zeroizing<Vec<u8>>) -> Result<Self, HdfsCredentialError> {
        confirm_keytab(client, &raw).map_err(HdfsCredentialError::Keytab)?;
        Ok(Self {
            client: client.clone(),
            raw,
        })
    }

    pub fn client(&self) -> &Principal {
        &self.client
    }

    /// Encode the archived PSHK v1 layout into a zeroizing Vault payload.
    pub fn into_vault_payload(self) -> Result<Zeroizing<Vec<u8>>, HdfsCredentialError> {
        let client = self.client.as_str().as_bytes();
        let bytes = HEADER_BYTES + client.len() + self.raw.len();
        let mut payload = Zeroizing::new(Vec::new());
        payload
            .try_reserve_exact(bytes)
            .map_err(|_| HdfsCredentialError::Allocation)?;
        payload.extend_from_slice(MAGIC);
        payload.push(VERSION);
        payload.extend_from_slice(&(client.len() as u32).to_be_bytes());
        payload.extend_from_slice(&(self.raw.len() as u32).to_be_bytes());
        payload.extend_from_slice(client);
        payload.extend_from_slice(&self.raw);
        Ok(payload)
    }
}

/// A native credential view tied to the original zeroizing Vault payload.
pub struct HdfsKeytabView<'a> {
    bytes: &'a [u8],
    confirmation: KeyConfirmation,
}

impl<'a> HdfsKeytabView<'a> {
    pub fn keytab(&self) -> &'a [u8] {
        self.bytes
    }

    pub fn confirmation(&self) -> KeyConfirmation {
        self.confirmation
    }
}

/// Validate the entire stored envelope and keytab against the explicit client.
pub fn borrow_vault_keytab<'a>(
    expected: &Principal,
    payload: &'a Zeroizing<Vec<u8>>,
) -> Result<HdfsKeytabView<'a>, HdfsCredentialError> {
    if !(HEADER_BYTES..=MAX_PAYLOAD_BYTES).contains(&payload.len())
        || &payload[..4] != MAGIC
        || payload[4] != VERSION
    {
        return Err(HdfsCredentialError::InvalidEnvelope);
    }
    let client_bytes = u32::from_be_bytes(
        payload[5..9]
            .try_into()
            .map_err(|_| HdfsCredentialError::InvalidEnvelope)?,
    ) as usize;
    let keytab_bytes = u32::from_be_bytes(
        payload[9..13]
            .try_into()
            .map_err(|_| HdfsCredentialError::InvalidEnvelope)?,
    ) as usize;
    if !(1..=MAX_PRINCIPAL_BYTES).contains(&client_bytes)
        || !(2..=MAX_HDFS_KEYTAB_BYTES).contains(&keytab_bytes)
        || HEADER_BYTES + client_bytes + keytab_bytes != payload.len()
    {
        return Err(HdfsCredentialError::InvalidEnvelope);
    }
    let (stored, raw) = payload[HEADER_BYTES..].split_at(client_bytes);
    if stored != expected.as_str().as_bytes() {
        return Err(HdfsCredentialError::ClientMismatch);
    }
    let confirmation = confirm_keytab(expected, raw).map_err(HdfsCredentialError::Keytab)?;
    Ok(HdfsKeytabView {
        bytes: raw,
        confirmation,
    })
}
