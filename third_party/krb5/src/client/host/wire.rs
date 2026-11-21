//! Allocation-free preflight of the selected Host KDC request/reply schemas.
use crate::Principal;
use crate::checked::{self, CheckedError, Cursor, fields, integer, required, text, unwrap};

use super::KDC_ERR_PREAUTH_REQUIRED;

type Result<T> = core::result::Result<T, CheckedError>;
pub(super) const MAX_MESSAGE: usize = 64 * 1024;
const MAX_NODES: usize = 4096;
const MAX_DEPTH: usize = 16;
const MAX_PA: usize = 32;
const MAX_PA_BYTES: usize = 16 * 1024;

fn walk(bytes: &[u8], depth: usize, nodes: &mut usize) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(CheckedError::Bounds);
    }
    let mut cursor = Cursor { bytes };
    while !cursor.bytes.is_empty() {
        *nodes = nodes.checked_add(1).ok_or(CheckedError::Bounds)?;
        if *nodes > MAX_NODES {
            return Err(CheckedError::Bounds);
        }
        let (tag, contents) = cursor.next()?;
        if tag & 0x20 != 0 {
            walk(contents, depth + 1, nodes)?;
        } else if tag == 2
            && (contents.is_empty()
                || contents.len() > 9
                || (contents.len() > 1 && contents[0] == 0 && contents[1] & 128 == 0)
                || (contents.len() > 1 && contents[0] == 255 && contents[1] & 128 != 0))
        {
            return Err(CheckedError::Encoding);
        }
    }
    Ok(())
}
fn complete(bytes: &[u8]) -> Result<()> {
    if bytes.is_empty() || bytes.len() > MAX_MESSAGE {
        return Err(CheckedError::Bounds);
    }
    walk(bytes, 0, &mut 0)
}
fn principal(bytes: &[u8], expected: &Principal) -> Result<()> {
    let name = fields::<2>(unwrap(bytes, 0x30)?)?;
    let hint = integer(required(&name, 0)?)?;
    if !(1..=3).contains(&hint) {
        return Err(CheckedError::Identity);
    }
    let mut cursor = Cursor {
        bytes: unwrap(required(&name, 1)?, 0x30)?,
    };
    for component in &expected.components {
        let (tag, bytes) = cursor.next()?;
        if tag != 0x1b || bytes != component.as_bytes() {
            return Err(CheckedError::Identity);
        }
    }
    if !cursor.bytes.is_empty() {
        return Err(CheckedError::Identity);
    }
    Ok(())
}
fn enctype_info(bytes: &[u8], info2: bool) -> Result<()> {
    complete(bytes)?;
    let mut cursor = Cursor {
        bytes: unwrap(bytes, 0x30)?,
    };
    let mut entries = 0usize;
    while !cursor.bytes.is_empty() {
        entries += 1;
        if entries > 16 {
            return Err(CheckedError::Bounds);
        }
        let (tag, bytes) = cursor.next()?;
        if tag != 0x30 {
            return Err(CheckedError::Encoding);
        }
        let f = fields::<3>(bytes)?;
        u16::try_from(integer(required(&f, 0)?)?).map_err(|_| CheckedError::Bounds)?;
        if let Some(salt) = f[1] {
            let salt = unwrap(salt, if info2 { 0x1b } else { 4 })?;
            if salt.len() > 1024 {
                return Err(CheckedError::Bounds);
            }
        }
        if let Some(params) = f[2]
            && (!info2 || unwrap(params, 4)?.len() != 4)
        {
            return Err(CheckedError::Encoding);
        }
    }
    Ok(())
}
fn padata(bytes: &[u8], incoming: bool, enctypes: &[i32]) -> Result<()> {
    complete(bytes)?;
    let mut cursor = Cursor {
        bytes: unwrap(bytes, 0x30)?,
    };
    let mut count = 0usize;
    let mut total = 0usize;
    let mut seen = [0u64; MAX_PA];
    while !cursor.bytes.is_empty() {
        count += 1;
        if count > MAX_PA {
            return Err(CheckedError::Bounds);
        }
        let (tag, value) = cursor.next()?;
        if tag != 0x30 {
            return Err(CheckedError::Encoding);
        }
        let f = fields::<3>(value)?;
        if f[0].is_some() {
            return Err(CheckedError::Encoding);
        }
        let kind = integer(required(&f, 1)?)?;
        if seen[..count - 1].contains(&kind) {
            return Err(CheckedError::Encoding);
        }
        seen[count - 1] = kind;
        let value = unwrap(required(&f, 2)?, 4)?;
        total = total.checked_add(value.len()).ok_or(CheckedError::Bounds)?;
        if total > MAX_PA_BYTES {
            return Err(CheckedError::Bounds);
        }
        match kind {
            11 => enctype_info(value, false)?,
            19 => enctype_info(value, true)?,
            3 | 133 => {
                if value.len() > 4096 {
                    return Err(CheckedError::Bounds);
                }
            }
            2 if !incoming => {
                checked::encrypted_data_for(value, enctypes)?;
            }
            2 | 136 if incoming => {
                if !value.is_empty() {
                    return Err(CheckedError::Encoding);
                }
            }
            149 if !incoming => {
                if !value.is_empty() {
                    return Err(CheckedError::Encoding);
                }
            }
            149 if incoming => {
                complete(value)?;
                let c = fields::<2>(unwrap(value, 0x30)?)?;
                let kind = integer(required(&c, 0)?)?;
                let checksum = unwrap(required(&c, 1)?, 4)?;
                let enctype = match kind {
                    15 => 17,
                    16 => 18,
                    19 => 19,
                    20 => 20,
                    _ => return Err(CheckedError::Algorithm),
                };
                let profile = crate::profile::Enctype::from_i32(enctype)
                    .map_err(|_| CheckedError::Algorithm)?;
                if !enctypes.contains(&enctype) || checksum.len() != profile.checksum_len() {
                    return Err(CheckedError::Algorithm);
                }
            }
            // PA-TGS-REQ carries an AP-REQ, examined separately below.
            1 if !incoming => {
                complete(value)?;
                let a = fields::<5>(unwrap(unwrap(value, 0x6e)?, 0x30)?)?;
                if integer(required(&a, 0)?)? != 5 || integer(required(&a, 1)?)? != 14 {
                    return Err(CheckedError::Encoding);
                }
                flags(required(&a, 2)?)?;
                // Its Ticket is separately checked against the expected TGT by
                // the request preflight.
                required(&a, 3)?;
                checked::encrypted_data_for(required(&a, 4)?, enctypes)?;
            }
            _ => return Err(CheckedError::Encoding),
        }
    }
    Ok(())
}
fn flags(bytes: &[u8]) -> Result<u32> {
    let value = unwrap(bytes, 3)?;
    if value.len() != 5 || value[0] != 0 {
        return Err(CheckedError::Encoding);
    }
    Ok(u32::from_be_bytes(
        value[1..].try_into().map_err(|_| CheckedError::Encoding)?,
    ))
}
fn time(bytes: &[u8]) -> Result<()> {
    let value = unwrap(bytes, 0x18)?;
    if value.len() != 15 || value[14] != b'Z' || !value[..14].iter().all(u8::is_ascii_digit) {
        return Err(CheckedError::Encoding);
    }
    Ok(())
}

pub(super) fn request(
    bytes: &[u8],
    client: &Principal,
    service: &Principal,
    tgt: &Principal,
    as_request: bool,
    enctypes: &[i32],
    exchange_keys: &[i32],
) -> Result<()> {
    complete(bytes)?;
    let message = if as_request { 10 } else { 12 };
    let f = fields::<5>(unwrap(unwrap(bytes, 0x60 | message)?, 0x30)?)?;
    if f[0].is_some()
        || integer(required(&f, 1)?)? != 5
        || integer(required(&f, 2)?)? != u64::from(message)
    {
        return Err(CheckedError::Encoding);
    }
    if let Some(pa) = f[3] {
        padata(pa, false, exchange_keys)?;
        if !as_request {
            let mut cursor = Cursor {
                bytes: unwrap(pa, 0x30)?,
            };
            let (tag, value) = cursor.next()?;
            if tag != 0x30 || !cursor.bytes.is_empty() {
                return Err(CheckedError::Encoding);
            }
            let p = fields::<3>(value)?;
            if integer(required(&p, 1)?)? != 1 {
                return Err(CheckedError::Encoding);
            }
            let a = fields::<5>(unwrap(unwrap(unwrap(required(&p, 2)?, 4)?, 0x6e)?, 0x30)?)?;
            checked::preflight_ticket_for(required(&a, 3)?, tgt, enctypes)?;
        }
    } else if !as_request {
        return Err(CheckedError::Encoding);
    }
    let body = fields::<12>(unwrap(required(&f, 4)?, 0x30)?)?;
    let options = flags(required(&body, 0)?)?;
    // No canonicalization/referral, forwarding, proxy, postdating or renewal.
    if options != 0 {
        return Err(CheckedError::Flags);
    }
    if as_request {
        principal(required(&body, 1)?, client)?;
    } else if body[1].is_some() {
        return Err(CheckedError::Encoding);
    }
    if text(required(&body, 2)?)? != service.realm {
        return Err(CheckedError::Identity);
    }
    principal(required(&body, 3)?, service)?;
    if body[4].is_some()
        || body[6].is_some()
        || body[9].is_some()
        || body[10].is_some()
        || body[11].is_some()
    {
        return Err(CheckedError::Encoding);
    }
    time(required(&body, 5)?)?;
    u32::try_from(integer(required(&body, 7)?)?).map_err(|_| CheckedError::Bounds)?;
    let mut list = Cursor {
        bytes: unwrap(required(&body, 8)?, 0x30)?,
    };
    for enctype in enctypes {
        let (tag, number) = list.next()?;
        let enctype = u8::try_from(*enctype).map_err(|_| CheckedError::Algorithm)?;
        if tag != 2 || number != [enctype] {
            return Err(CheckedError::Algorithm);
        }
    }
    if !list.bytes.is_empty() {
        return Err(CheckedError::Algorithm);
    }
    Ok(())
}

pub(super) fn reply(
    bytes: &[u8],
    client: &Principal,
    service: &Principal,
    as_reply: bool,
    ticket_enctypes: &[i32],
    exchange_keys: &[i32],
    opaque_terminal_errors: bool,
) -> Result<Option<i32>> {
    complete(bytes)?;
    if bytes.first() == Some(&0x7e) {
        let f = fields::<13>(unwrap(unwrap(bytes, 0x7e)?, 0x30)?)?;
        if integer(required(&f, 0)?)? != 5 || integer(required(&f, 1)?)? != 30 {
            return Err(CheckedError::Encoding);
        }
        // Only this expected-realm/service error may influence the AS loop.
        if text(required(&f, 9)?)? != service.realm {
            return Err(CheckedError::Identity);
        }
        principal(required(&f, 10)?, service)?;
        time(required(&f, 4)?)?;
        if integer(required(&f, 5)?)? >= 1_000_000 {
            return Err(CheckedError::Encoding);
        }
        let code = i32::try_from(integer(required(&f, 6)?)?).map_err(|_| CheckedError::Bounds)?;
        if let Some(realm) = f[7]
            && text(realm)? != client.realm
        {
            return Err(CheckedError::Identity);
        }
        if let Some(name) = f[8] {
            principal(name, client)?;
        }
        if let Some(error_text) = f[11]
            && unwrap(error_text, 0x1b)?.len() > 1024
        {
            return Err(CheckedError::Bounds);
        }
        if let Some(data) = f[12] {
            let data = unwrap(data, 4)?;
            if !opaque_terminal_errors || (as_reply && code == KDC_ERR_PREAUTH_REQUIRED) {
                padata(data, true, exchange_keys)?;
            } else if data.len() > MAX_PA_BYTES {
                return Err(CheckedError::Bounds);
            }
        }
        return Ok(Some(code));
    }
    let message = if as_reply { 11 } else { 13 };
    let f = fields::<7>(unwrap(unwrap(bytes, 0x60 | message)?, 0x30)?)?;
    if integer(required(&f, 0)?)? != 5 || integer(required(&f, 1)?)? != u64::from(message) {
        return Err(CheckedError::Encoding);
    }
    if let Some(pa) = f[2] {
        padata(pa, true, exchange_keys)?;
    }
    if text(required(&f, 3)?)? != client.realm {
        return Err(CheckedError::Identity);
    }
    principal(required(&f, 4)?, client)?;
    checked::preflight_ticket_for(required(&f, 5)?, service, ticket_enctypes)?;
    checked::encrypted_data_for(required(&f, 6)?, exchange_keys)?;
    Ok(None)
}

pub(super) fn plain(bytes: &[u8], service: &Principal, enctypes: &[i32]) -> Result<()> {
    complete(bytes)?;
    // RFC 4120 section5.4.2 permits the historical EncTGSRepPart tag in
    // either AS-REP or TGS-REP. Accept only the two identical-schema KDC
    // envelopes; outer phase, key usage and all inner checks stay separate.
    let app = match bytes.first() {
        Some(0x79) => 0x79,
        Some(0x7a) => 0x7a,
        _ => return Err(CheckedError::Encoding),
    };
    let f = fields::<13>(unwrap(unwrap(bytes, app)?, 0x30)?)?;
    let key = fields::<2>(unwrap(required(&f, 0)?, 0x30)?)?;
    let enctype = i32::try_from(integer(required(&key, 0)?)?).map_err(|_| CheckedError::Algorithm)?;
    let profile = crate::profile::Enctype::from_i32(enctype).map_err(|_| CheckedError::Algorithm)?;
    if !enctypes.contains(&enctype) || unwrap(required(&key, 1)?, 4)?.len() != profile.ke_len() {
        return Err(CheckedError::Algorithm);
    }
    let mut last = Cursor {
        bytes: unwrap(required(&f, 1)?, 0x30)?,
    };
    let mut count = 0;
    while !last.bytes.is_empty() {
        count += 1;
        if count > 16 {
            return Err(CheckedError::Bounds);
        }
        let (tag, value) = last.next()?;
        if tag != 0x30 {
            return Err(CheckedError::Encoding);
        }
        let l = fields::<2>(value)?;
        required(&l, 0)?;
        time(required(&l, 1)?)?;
    }
    u32::try_from(integer(required(&f, 2)?)?).map_err(|_| CheckedError::Bounds)?;
    if let Some(expiry) = f[3] {
        time(expiry)?;
    }
    if flags(required(&f, 4)?)? & 0x7f80_0000 != 0 {
        return Err(CheckedError::Flags);
    }
    for field in [5, 7] {
        time(required(&f, field)?)?;
    }
    if let Some(start) = f[6] {
        time(start)?;
    }
    if f[8].is_some() || f[11].is_some() {
        return Err(CheckedError::Flags);
    }
    if text(required(&f, 9)?)? != service.realm {
        return Err(CheckedError::Identity);
    }
    principal(required(&f, 10)?, service)?;
    if let Some(pa) = f[12] {
        padata(pa, true, enctypes)?;
    }
    Ok(())
}
