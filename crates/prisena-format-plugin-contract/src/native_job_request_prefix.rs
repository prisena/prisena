//! Private same-channel request routing data. A decoded tag, digest, size or
//! registration is never native Source authority, a payer or an allowance.
//! Native routes must find the real canonical original before body allocation;
//! ordinary routes must consume the actual control-plane registration once.
use crate::grpc::{CONTROL_ENCODED_MESSAGE_BYTES, valid_descriptor_ticket, valid_wire_id};
pub const PREFIX_BYTES: usize = 256;
pub const REGISTRATION_BYTES: usize = 1024;
pub const REGISTRATION_METADATA: &str = "x-prisena-job-request-registration";
pub const REGISTRATION_VERSION: &str = "v1";
pub const MAX_BODY_BYTES: usize = CONTROL_ENCODED_MESSAGE_BYTES;
pub const MAX_RAW_MESSAGE_BYTES: usize = PREFIX_BYTES + MAX_BODY_BYTES;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Length,
    Magic,
    Version,
    Reserved,
    Identity,
    Body,
    Selector,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Selector {
    NativeSubmit = 1,
    KnownJob = 2,
    OrdinaryRegistered = 3,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Prefix<'a> {
    pub selector: Selector,
    pub request: u64,
    pub connection_epoch: u64,
    pub body_bytes: u32,
    pub body_sha256: [u8; 32],
    pub metadata_ticket: Option<&'a str>,
    pub registered_id: Option<&'a str>,
}
fn body(request: u64, epoch: u64, bytes: u32, sha: &[u8; 32]) -> Result<(), Error> {
    if request == 0 || epoch == 0 {
        return Err(Error::Identity);
    }
    if bytes == 0 || bytes as usize > MAX_BODY_BYTES || sha == &[0; 32] {
        return Err(Error::Body);
    }
    Ok(())
}
fn id_write(out: &mut [u8], id: Option<&str>) -> Result<(), Error> {
    if id.is_some_and(|id| !valid_wire_id(id, 128)) {
        return Err(Error::Identity);
    }
    slot_write(out, id)
}
// Container syntax only. The selected role validates its own domain before
// encoding and after decoding; this is never an alternate wire-ID validator.
fn slot_write(out: &mut [u8], id: Option<&str>) -> Result<(), Error> {
    out.fill(0);
    if let Some(id) = id {
        if id.is_empty() || id.len() > 128 {
            return Err(Error::Identity);
        }
        out[0] = id.len() as u8;
        out[1..1 + id.len()].copy_from_slice(id.as_bytes());
    }
    Ok(())
}
fn id_read(raw: &[u8]) -> Result<Option<&str>, Error> {
    let id = slot_read(raw)?;
    if id.is_some_and(|id| !valid_wire_id(id, 128)) {
        return Err(Error::Identity);
    }
    Ok(id)
}
fn slot_read(raw: &[u8]) -> Result<Option<&str>, Error> {
    let len = raw[0] as usize;
    if len > 128 || raw[1 + len..].iter().any(|b| *b != 0) {
        return Err(Error::Reserved);
    }
    if len == 0 {
        return Ok(None);
    }
    let id = std::str::from_utf8(&raw[1..1 + len]).map_err(|_| Error::Identity)?;
    Ok(Some(id))
}
impl Prefix<'_> {
    fn validate(&self) -> Result<(), Error> {
        body(
            self.request,
            self.connection_epoch,
            self.body_bytes,
            &self.body_sha256,
        )?;
        match self.selector {
            Selector::NativeSubmit
                if self.registered_id.is_none()
                    && self.metadata_ticket.is_some_and(valid_descriptor_ticket) =>
            {
                Ok(())
            }
            Selector::KnownJob
                if self.metadata_ticket.is_none()
                    && self.registered_id.is_some_and(|id| valid_wire_id(id, 128)) =>
            {
                Ok(())
            }
            Selector::OrdinaryRegistered
                if self.metadata_ticket.is_none()
                    && self.registered_id.is_some_and(|id| valid_wire_id(id, 96)) =>
            {
                Ok(())
            }
            _ => Err(Error::Selector),
        }
    }
    pub fn encode(&self, out: &mut [u8; PREFIX_BYTES]) -> Result<(), Error> {
        self.validate()?;
        out.fill(0);
        out[..8].copy_from_slice(b"PRJREQ01");
        out[8] = 1;
        out[9] = self.selector as u8;
        out[12..20].copy_from_slice(&self.request.to_be_bytes());
        out[20..28].copy_from_slice(&self.connection_epoch.to_be_bytes());
        out[28..32].copy_from_slice(&self.body_bytes.to_be_bytes());
        out[32..64].copy_from_slice(&self.body_sha256);
        if let Some(ticket) = self.metadata_ticket {
            out[64..96].copy_from_slice(ticket.as_bytes());
        }
        id_write(&mut out[96..225], self.registered_id)?;
        Ok(())
    }
    pub fn decode(raw: &[u8]) -> Result<Prefix<'_>, Error> {
        if raw.len() != PREFIX_BYTES {
            return Err(Error::Length);
        }
        if &raw[..8] != b"PRJREQ01" {
            return Err(Error::Magic);
        }
        if raw[8] != 1 {
            return Err(Error::Version);
        }
        if raw[10..12].iter().chain(&raw[225..]).any(|b| *b != 0) {
            return Err(Error::Reserved);
        }
        let selector = match raw[9] {
            1 => Selector::NativeSubmit,
            2 => Selector::KnownJob,
            3 => Selector::OrdinaryRegistered,
            _ => return Err(Error::Selector),
        };
        let ticket = if raw[64..96].iter().all(|b| *b == 0) {
            None
        } else {
            Some(std::str::from_utf8(&raw[64..96]).map_err(|_| Error::Identity)?)
        };
        let value = Prefix {
            selector,
            request: u64::from_be_bytes(raw[12..20].try_into().unwrap()),
            connection_epoch: u64::from_be_bytes(raw[20..28].try_into().unwrap()),
            body_bytes: u32::from_be_bytes(raw[28..32].try_into().unwrap()),
            body_sha256: raw[32..64].try_into().unwrap(),
            metadata_ticket: ticket,
            registered_id: id_read(&raw[96..225])?,
        };
        value.validate()?;
        Ok(value)
    }
}
/// The trusted Host's actual ordinary role, selected before its source/native
/// branch can enqueue a request. There is deliberately no ReaderRange variant.
/// This can describe ordinary routing only; it cannot issue a native original.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum OrdinaryRole {
    LocalDescriptor = 1,
    CapturedCopyDescriptor = 2,
    RemoteGrant = 3,
    ExistingSession = 4,
    SourceFree = 5,
    ExistingJob = 6,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Registration<'a> {
    pub role: OrdinaryRole,
    pub request: u64,
    pub connection_epoch: u64,
    pub body_bytes: u32,
    pub body_sha256: [u8; 32],
    pub source_reference: Option<&'a str>,
    pub selector: Option<&'a str>,
    pub operation_key: Option<&'a str>,
    pub window: Option<&'a str>,
}
impl Registration<'_> {
    fn validate(&self) -> Result<(), Error> {
        body(
            self.request,
            self.connection_epoch,
            self.body_bytes,
            &self.body_sha256,
        )?;
        for id in [self.source_reference, self.operation_key, self.window]
            .into_iter()
            .flatten()
        {
            if !valid_wire_id(id, 128) {
                return Err(Error::Identity);
            }
        }
        let descriptor = matches!(
            self.role,
            OrdinaryRole::LocalDescriptor
                | OrdinaryRole::CapturedCopyDescriptor
                | OrdinaryRole::SourceFree
        );
        if !descriptor && self.selector.is_some_and(|id| !valid_wire_id(id, 128)) {
            return Err(Error::Identity);
        }
        let submit = self.operation_key.is_some() && self.window.is_some();
        match self.role {
            OrdinaryRole::LocalDescriptor | OrdinaryRole::CapturedCopyDescriptor
                if submit
                    && self.source_reference.is_some()
                    && self.selector.is_some_and(valid_descriptor_ticket) =>
            {
                Ok(())
            }
            OrdinaryRole::RemoteGrant
                if submit && self.source_reference.is_some() && self.selector.is_some() =>
            {
                Ok(())
            }
            OrdinaryRole::ExistingSession if submit && self.selector.is_some() => Ok(()),
            OrdinaryRole::SourceFree
                if submit
                    && self.source_reference.is_none()
                    && self.selector.is_none_or(valid_descriptor_ticket) =>
            {
                Ok(())
            }
            OrdinaryRole::ExistingJob
                if !submit
                    && self.operation_key.is_none()
                    && self.window.is_none()
                    && self.source_reference.is_none()
                    && self.selector.is_some() =>
            {
                Ok(())
            }
            _ => Err(Error::Selector),
        }
    }
    pub fn matches_prefix(&self, prefix: &Prefix<'_>) -> bool {
        prefix.selector == Selector::OrdinaryRegistered
            && self.request == prefix.request
            && self.connection_epoch == prefix.connection_epoch
            && self.body_bytes == prefix.body_bytes
            && self.body_sha256 == prefix.body_sha256
    }
    pub fn encode(&self, out: &mut [u8; REGISTRATION_BYTES]) -> Result<(), Error> {
        self.validate()?;
        out.fill(0);
        out[..8].copy_from_slice(b"PRJREG01");
        out[8] = 1;
        out[9] = self.role as u8;
        out[12..20].copy_from_slice(&self.request.to_be_bytes());
        out[20..28].copy_from_slice(&self.connection_epoch.to_be_bytes());
        out[28..32].copy_from_slice(&self.body_bytes.to_be_bytes());
        out[32..64].copy_from_slice(&self.body_sha256);
        id_write(&mut out[64..193], self.source_reference)?;
        slot_write(&mut out[193..322], self.selector)?;
        id_write(&mut out[322..451], self.operation_key)?;
        id_write(&mut out[451..580], self.window)?;
        Ok(())
    }
    pub fn decode(raw: &[u8]) -> Result<Registration<'_>, Error> {
        if raw.len() != REGISTRATION_BYTES {
            return Err(Error::Length);
        }
        if &raw[..8] != b"PRJREG01" {
            return Err(Error::Magic);
        }
        if raw[8] != 1 {
            return Err(Error::Version);
        }
        if raw[10..12].iter().chain(&raw[580..]).any(|b| *b != 0) {
            return Err(Error::Reserved);
        }
        let role = match raw[9] {
            1 => OrdinaryRole::LocalDescriptor,
            2 => OrdinaryRole::CapturedCopyDescriptor,
            3 => OrdinaryRole::RemoteGrant,
            4 => OrdinaryRole::ExistingSession,
            5 => OrdinaryRole::SourceFree,
            6 => OrdinaryRole::ExistingJob,
            _ => return Err(Error::Selector),
        };
        let value = Registration {
            role,
            request: u64::from_be_bytes(raw[12..20].try_into().unwrap()),
            connection_epoch: u64::from_be_bytes(raw[20..28].try_into().unwrap()),
            body_bytes: u32::from_be_bytes(raw[28..32].try_into().unwrap()),
            body_sha256: raw[32..64].try_into().unwrap(),
            source_reference: id_read(&raw[64..193])?,
            selector: slot_read(&raw[193..322])?,
            operation_key: id_read(&raw[322..451])?,
            window: id_read(&raw[451..580])?,
        };
        value.validate()?;
        Ok(value)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_selector_prefix_is_exact_and_preserves_whole_existing_body_cap() {
        let p = Prefix {
            selector: Selector::NativeSubmit,
            request: 1,
            connection_epoch: 2,
            body_bytes: MAX_BODY_BYTES as u32,
            body_sha256: [1; 32],
            metadata_ticket: Some("0123456789abcdef0123456789abcdef"),
            registered_id: None,
        };
        let mut wire = [0; PREFIX_BYTES];
        p.encode(&mut wire).unwrap();
        assert_eq!(Prefix::decode(&wire).unwrap(), p);
        assert_eq!(
            MAX_RAW_MESSAGE_BYTES,
            PREFIX_BYTES + CONTROL_ENCODED_MESSAGE_BYTES
        );
        for offset in [10, 11, 225, 255] {
            let mut bad = wire;
            bad[offset] = 1;
            assert!(Prefix::decode(&bad).is_err());
        }
        let mut bad = p;
        bad.request = 0;
        assert!(bad.encode(&mut wire).is_err());
        let mut bad = p;
        bad.body_bytes += 1;
        assert!(bad.encode(&mut wire).is_err());
    }
    #[test]
    fn ordinary_management_registration_is_data_bound_to_exact_request_not_native_currency() {
        let r = Registration {
            role: OrdinaryRole::RemoteGrant,
            request: 7,
            connection_epoch: 2,
            body_bytes: 51,
            body_sha256: [3; 32],
            source_reference: Some("remote-source"),
            selector: Some("revision"),
            operation_key: Some("parquet.open"),
            window: Some("window"),
        };
        let mut wire = [0; REGISTRATION_BYTES];
        r.encode(&mut wire).unwrap();
        assert_eq!(Registration::decode(&wire).unwrap(), r);
        let p = Prefix {
            selector: Selector::OrdinaryRegistered,
            request: 7,
            connection_epoch: 2,
            body_bytes: 51,
            body_sha256: [3; 32],
            metadata_ticket: None,
            registered_id: Some("actual-stage-receipt"),
        };
        assert!(r.matches_prefix(&p));
        let mut wrong = p;
        wrong.request += 1;
        assert!(!r.matches_prefix(&wrong));
        let mut wrong = p;
        wrong.body_sha256[0] ^= 1;
        assert!(!r.matches_prefix(&wrong));
        wire[9] = 7;
        assert!(Registration::decode(&wire).is_err());
    }

    #[test]
    fn ordinary_descriptor_registration_roundtrips_every_legal_hex_leading_character() {
        for leading in "0123456789abcdef".chars() {
            let ticket = format!("{leading}{}", "a".repeat(31));
            assert!(valid_descriptor_ticket(&ticket));
            for role in [
                OrdinaryRole::LocalDescriptor,
                OrdinaryRole::CapturedCopyDescriptor,
                OrdinaryRole::SourceFree,
            ] {
                let value = Registration {
                    role,
                    request: 1,
                    connection_epoch: 2,
                    body_bytes: 1,
                    body_sha256: [1; 32],
                    source_reference: if role == OrdinaryRole::SourceFree {
                        None
                    } else {
                        Some("source")
                    },
                    selector: Some(&ticket),
                    operation_key: Some("parquet.open"),
                    window: Some("window"),
                };
                let mut bytes = [0; REGISTRATION_BYTES];
                value
                    .encode(&mut bytes)
                    .expect("the actual descriptor-ticket alphabet is valid for descriptor roles");
                assert_eq!(Registration::decode(&bytes).unwrap(), value);
            }
        }
    }

    #[test]
    fn source_free_registration_keeps_existing_absent_descriptor_selector() {
        let value = Registration {
            role: OrdinaryRole::SourceFree,
            request: 1,
            connection_epoch: 2,
            body_bytes: 1,
            body_sha256: [1; 32],
            source_reference: None,
            selector: None,
            operation_key: Some("parquet.generate"),
            window: Some("window"),
        };
        let mut bytes = [0; REGISTRATION_BYTES];
        value.encode(&mut bytes).unwrap();
        assert_eq!(Registration::decode(&bytes).unwrap(), value);
    }
    #[test]
    fn ordinary_registration_keeps_other_identifiers_strict_and_refuses_malformed_tickets() {
        let template = Registration {
            role: OrdinaryRole::LocalDescriptor,
            request: 1,
            connection_epoch: 2,
            body_bytes: 1,
            body_sha256: [1; 32],
            source_reference: Some("source"),
            selector: Some("0aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"),
            operation_key: Some("parquet.open"),
            window: Some("window"),
        };
        let mut bytes = [0; REGISTRATION_BYTES];
        for bad in [
            "0aaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "0aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "0AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
            "0gaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            assert!(!valid_descriptor_ticket(bad));
            let mut value = template;
            value.selector = Some(bad);
            assert!(value.encode(&mut bytes).is_err());
        }
        for role in [
            OrdinaryRole::RemoteGrant,
            OrdinaryRole::ExistingSession,
            OrdinaryRole::ExistingJob,
        ] {
            let mut value = template;
            value.role = role;
            if role == OrdinaryRole::ExistingJob {
                value.operation_key = None;
                value.window = None;
                value.source_reference = None;
            }
            assert!(
                value.encode(&mut bytes).is_err(),
                "descriptor alphabet does not widen ordinary wire IDs"
            );
        }
        for field in 0..3 {
            let mut value = template;
            match field {
                0 => value.source_reference = Some("0source"),
                1 => value.operation_key = Some("0operation"),
                _ => value.window = Some("0window"),
            };
            assert!(value.encode(&mut bytes).is_err());
        }
        template.encode(&mut bytes).unwrap();
        let valid = bytes;
        for (at, value) in [(193, 129), (194, b'g'), (194, b'A'), (226, 1)] {
            let mut bad = valid;
            bad[at] = value;
            assert!(Registration::decode(&bad).is_err());
        }
        let mut wrong_role = valid;
        wrong_role[9] = OrdinaryRole::RemoteGrant as u8;
        assert!(Registration::decode(&wrong_role).is_err());
        let mut wrong_id = valid;
        wrong_id[65] = b'0';
        assert!(Registration::decode(&wrong_id).is_err());
    }
}
