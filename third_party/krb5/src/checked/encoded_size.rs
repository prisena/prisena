//! Checked, allocation-free encoded-size bounds for the selected finite path.
//! These are frame combination bounds, not smaller service Ticket field limits
//! or a whole-allocator charge. Dynamic nonce/sequence/microsecond INTEGERs use
//! their greatest selected width; actual output is always checked again.

use super::{CheckedError, MAX_CONTROL_BYTES, MAX_SERVICE_TICKET_BYTES, principal_shape};
#[cfg(feature = "prisena-host-acquisition")]
use crate::client::Credentials;
use crate::client::Principal;
use crate::profile::Enctype;

type Result<T> = core::result::Result<T, CheckedError>;
fn sum(values: &[usize]) -> Result<usize> {
    values.iter().try_fold(0usize, |sum, value| {
        sum.checked_add(*value).ok_or(CheckedError::Bounds)
    })
}
fn tlv(content: usize) -> Result<usize> {
    let length_bytes = if content < 128 {
        1
    } else {
        1 + usize::try_from((usize::BITS - content.leading_zeros()).div_ceil(8))
            .map_err(|_| CheckedError::Bounds)?
    };
    sum(&[1, length_bytes, content])
}
fn integer(value: u64) -> Result<usize> {
    let bits = 64 - value.leading_zeros();
    let payload = usize::try_from((bits + 1).div_ceil(8))
        .map_err(|_| CheckedError::Bounds)?
        .max(1);
    tlv(payload)
}
fn field(inner: usize) -> Result<usize> {
    tlv(inner)
}
fn application_sequence(fields: &[usize]) -> Result<usize> {
    tlv(tlv(sum(fields)?)?)
}
fn principal(value: &Principal) -> Result<usize> {
    principal_shape(value)?;
    let component_bytes = value.components.iter().try_fold(0usize, |sum, value| {
        sum.checked_add(tlv(value.len())?)
            .ok_or(CheckedError::Bounds)
    })?;
    let name_type = u64::try_from(value.name_type).map_err(|_| CheckedError::Identity)?;
    tlv(sum(&[
        field(integer(name_type)?)?,
        field(tlv(component_bytes)?)?,
    ])?)
}
fn encryption_key(profile: Enctype) -> Result<usize> {
    tlv(sum(&[
        field(integer(profile.as_i32() as u64)?)?,
        field(tlv(profile.ke_len())?)?,
    ])?)
}
fn encrypted_data(profile: Enctype, cipher_bytes: usize) -> Result<usize> {
    tlv(sum(&[
        field(integer(profile.as_i32() as u64)?)?,
        field(tlv(cipher_bytes)?)?,
    ])?)
}
fn authenticator(client: &Principal, gss: bool, profile: Enctype) -> Result<usize> {
    let checksum = tlv(sum(&[
        field(integer(if gss { 0x8003 } else { 20 })?)?,
        field(tlv(24)?)?,
    ])?)?;
    let mut bytes = sum(&[
        field(integer(5)?)?,
        field(tlv(client.realm.len())?)?,
        field(principal(client)?)?,
        field(checksum)?,
        field(integer(999_999)?)?,
        field(tlv(15)?)?,
    ])?;
    if gss {
        bytes = sum(&[
            bytes,
            field(encryption_key(profile)?)?,
            field(integer(0x3fff_ffff)?)?,
        ])?;
    }
    application_sequence(&[bytes])
}
fn ap_req(ticket_bytes: usize, authenticator_plain: usize, profile: Enctype) -> Result<usize> {
    if ticket_bytes == 0 || ticket_bytes > MAX_SERVICE_TICKET_BYTES {
        return Err(CheckedError::Bounds);
    }
    let ciphertext = sum(&[authenticator_plain, profile.overhead()])?;
    application_sequence(&[
        field(integer(5)?)?,
        field(integer(14)?)?,
        field(tlv(5)?)?,
        field(ticket_bytes)?,
        field(encrypted_data(profile, ciphertext)?)?,
    ])
}
fn fit(bytes: usize) -> Result<usize> {
    if bytes == 0 || bytes > MAX_CONTROL_BYTES {
        return Err(CheckedError::Bounds);
    }
    Ok(bytes)
}
/// Bound the complete GSS initial token before entropy, key derivation or encode.
pub(crate) fn gss_initial(
    client: &Principal,
    ticket_bytes: usize,
    profile: Enctype,
) -> Result<usize> {
    fit(tlv(sum(&[
        11,
        2,
        ap_req(ticket_bytes, authenticator(client, true, profile)?, profile)?,
    ])?)?)
}

#[cfg(feature = "prisena-host-acquisition")]
fn request_body(client: Option<&Principal>, server: &Principal) -> Result<usize> {
    let mut bytes = sum(&[
        field(tlv(5)?)?,
        field(tlv(server.realm.len())?)?,
        field(principal(server)?)?,
        field(tlv(15)?)?,
        field(integer(0x7fff_ffff)?)?,
        field(tlv(integer(20)?)?)?,
    ])?;
    if let Some(client) = client {
        bytes = sum(&[bytes, field(principal(client)?)?])?;
    }
    tlv(bytes)
}
#[cfg(feature = "prisena-host-acquisition")]
fn pa_entry(kind: i32, value_bytes: usize) -> Result<usize> {
    let kind = u64::try_from(kind).map_err(|_| CheckedError::Encoding)?;
    tlv(sum(&[field(integer(kind)?)?, field(tlv(value_bytes)?)?])?)
}
#[cfg(feature = "prisena-host-acquisition")]
fn kdc_request(body: usize, pa_entries: usize) -> Result<usize> {
    let mut bytes = sum(&[field(integer(5)?)?, field(integer(12)?)?, field(body)?])?;
    if pa_entries != 0 {
        bytes = sum(&[bytes, field(tlv(pa_entries)?)?])?;
    }
    fit(application_sequence(&[bytes])?)
}
/// Exact selected AS dimensions plus max-width generated INTEGERs.
#[cfg(feature = "prisena-host-acquisition")]
pub(crate) fn as_request(
    client: &Principal,
    server: &Principal,
    preauth: &[(i32, Vec<u8>)],
    info_pa: bool,
) -> Result<usize> {
    let mut pa_entries = preauth.iter().try_fold(0usize, |total, (kind, bytes)| {
        total
            .checked_add(pa_entry(*kind, bytes.len())?)
            .ok_or(CheckedError::Bounds)
    })?;
    if info_pa {
        pa_entries = sum(&[pa_entries, pa_entry(149, 0)?])?;
    }
    kdc_request(request_body(Some(client), server)?, pa_entries)
}
/// Bound selected same-realm plain TGS before body, Authenticator or AP-REQ encode.
#[cfg(feature = "prisena-host-acquisition")]
pub(crate) fn tgs_request(tgt: &Credentials, server: &Principal) -> Result<usize> {
    if tgt.session_key.enctype() != 20
        || tgt.session_key.bytes().len() != 32
        || tgt.ticket_enctype != 20
    {
        return Err(CheckedError::Algorithm);
    }
    let profile = Enctype::Aes256CtsHmacSha384192;
    let ap = ap_req(tgt.ticket.len(), authenticator(&tgt.client, false, profile)?, profile)?;
    kdc_request(request_body(None, server)?, pa_entry(1, ap)?)
}
