//! Host-side HDFS authentication and strict, borrowed keytab admission.
#![forbid(unsafe_code)]

use core::fmt;
use prisena_hdfs_contract::Principal;

mod acquisition;
mod credential;
#[allow(dead_code, reason = "preserve the exact reviewed production parser")]
mod keytab;

pub use acquisition::{
    AcquiredTickets, AcquisitionFailure, BoundKeytab, KdcFailure, KdcPeer, acquire,
    acquire_nameservice,
};
pub use credential::{
    HdfsCredentialError, HdfsKeytabView, NativeHdfsCredential, borrow_vault_keytab,
};

/// Maximum keytab input admitted by the native picker and strict parser.
pub const MAX_HDFS_KEYTAB_BYTES: usize = keytab::MAX_RAW_KEYTAB_BYTES;

const AES_KEY_LENGTHS: [(i32, usize); 4] = [(20, 32), (19, 16), (18, 32), (17, 16)];

/// Fixed validation failures suitable for reporting without source data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AuthFailure {
    KeytabFormat,
    IdentityShape,
    ClientNameType,
    ClientMissing,
    CurrentVersionMissing,
    CurrentKeyMissing,
    CurrentKeyAmbiguous,
    CurrentKeyShape,
}

impl fmt::Display for AuthFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::KeytabFormat => "HDFS requires a valid bounded version 2 keytab",
            Self::IdentityShape => "HDFS requires an ordinary Kerberos client principal",
            Self::ClientNameType => "HDFS keytab client must use the ordinary principal name type",
            Self::ClientMissing => "HDFS keytab is missing the configured client principal",
            Self::CurrentVersionMissing => "HDFS keytab client has no nonzero key version",
            Self::CurrentKeyMissing => {
                "HDFS keytab client is missing an AES key at the current version"
            }
            Self::CurrentKeyAmbiguous => {
                "HDFS keytab client has duplicate AES entries at the current version"
            }
            Self::CurrentKeyShape => {
                "HDFS keytab client has an invalid AES key length at the current version"
            }
        })
    }
}

impl core::error::Error for AuthFailure {}

/// Structural selection facts from the fully validated keytab.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyConfirmation {
    pub raw_bytes: usize,
    pub inventory_entries: usize,
    pub current_kvno: u32,
    /// Zero-based ordinal among all live entries.
    pub selected_ordinal: usize,
    pub enctype: i32,
    pub key_bytes: usize,
}

/// Check the complete borrowed keytab for the explicitly configured client.
/// The result contains only lengths and selection metadata. The caller retains
/// ownership of the original bytes.
pub fn confirm_keytab(
    client: &Principal,
    raw_keytab: &[u8],
) -> Result<KeyConfirmation, AuthFailure> {
    current_keytab(client, raw_keytab).map(|admitted| admitted.confirmation)
}

#[derive(Clone, Copy)]
struct CurrentKey<'a> {
    ordinal: usize,
    enctype: i32,
    bytes: &'a [u8],
}

struct CurrentKeytab<'a> {
    confirmation: KeyConfirmation,
    keys: [Option<CurrentKey<'a>>; AES_KEY_LENGTHS.len()],
}

fn current_keytab<'a>(
    client: &Principal,
    raw_keytab: &'a [u8],
) -> Result<CurrentKeytab<'a>, AuthFailure> {
    validate_client(client)?;
    let inventory = keytab::parse_keytab_v2(raw_keytab).map_err(|_| AuthFailure::KeytabFormat)?;
    let mut current_kvno = None;
    for ordinal in 0..inventory.entry_count() {
        let entry = inventory.entry(ordinal).ok_or(AuthFailure::KeytabFormat)?;
        let principal = entry.principal();
        if !same_client(&principal, client) {
            continue;
        }
        if principal.name_type_bits() != 1 {
            return Err(AuthFailure::ClientNameType);
        }
        let version = entry.effective_kvno();
        current_kvno = Some(current_kvno.unwrap_or(0).max(version));
    }
    let current_kvno = current_kvno.ok_or(AuthFailure::ClientMissing)?;
    if current_kvno == 0 {
        return Err(AuthFailure::CurrentVersionMissing);
    }

    let mut candidates = [None; AES_KEY_LENGTHS.len()];
    for ordinal in 0..inventory.entry_count() {
        let entry = inventory.entry(ordinal).ok_or(AuthFailure::KeytabFormat)?;
        if entry.effective_kvno() != current_kvno || !same_client(&entry.principal(), client) {
            continue;
        }
        let enctype = entry.enctype_mit();
        let Some((position, &(_, length))) = AES_KEY_LENGTHS
            .iter()
            .enumerate()
            .find(|(_, (candidate, _))| *candidate == enctype)
        else {
            continue;
        };
        if entry.key_bytes().len() != length {
            return Err(AuthFailure::CurrentKeyShape);
        }
        if candidates[position].is_some() {
            return Err(AuthFailure::CurrentKeyAmbiguous);
        }
        candidates[position] = Some(CurrentKey {
            ordinal,
            enctype,
            bytes: entry.key_bytes(),
        });
    }
    let preferred = candidates
        .iter()
        .flatten()
        .next()
        .ok_or(AuthFailure::CurrentKeyMissing)?;
    Ok(CurrentKeytab {
        confirmation: KeyConfirmation {
            raw_bytes: raw_keytab.len(),
            inventory_entries: inventory.entry_count(),
            current_kvno,
            selected_ordinal: preferred.ordinal,
            enctype: preferred.enctype,
            key_bytes: preferred.bytes.len(),
        },
        keys: candidates,
    })
}

fn validate_client(client: &Principal) -> Result<(), AuthFailure> {
    if client
        .components()
        .any(|part| part.len() > keytab::MAX_TEXT_BYTES)
        || client
            .components()
            .next()
            .is_none_or(|part| matches!(part, "krbtgt" | "WELLKNOWN"))
    {
        return Err(AuthFailure::IdentityShape);
    }
    Ok(())
}

fn same_client(view: &keytab::KeytabPrincipalView<'_>, expected: &Principal) -> bool {
    view.realm() == expected.realm()
        && view.component_count() == expected.components().len()
        && expected
            .components()
            .enumerate()
            .all(|(index, part)| view.component(index) == Some(part))
}

#[cfg(test)]
mod rpc_tests;
#[cfg(test)]
mod stock_tests;
#[cfg(test)]
mod tests;
