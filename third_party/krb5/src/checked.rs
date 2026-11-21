//! Prisena's finite, service-only credential import and initiator boundary.
//!
//! The caller must authenticate and authorize the supplied Host/KDC metadata.
//! An opaque Ticket exposes its service name and encryption type, not its client,
//! flags or times. This module provides no acquisition, IPC grant, allocation
//! funding, cancellation, sequence window, SASL layer or application authority.

pub(crate) mod encoded_size;

use crate::client::{ClientError, Credentials, Principal};
use crate::initiator::KRB5_MECH_OID;
use crate::key::Key;
use core::fmt;
use zeroize::{Zeroize, Zeroizing};

/// Maximum complete service Ticket DER, independent of a containing IPC frame.
pub const MAX_SERVICE_TICKET_BYTES: usize = 64 * 1024;
/// Maximum complete GSS control token and decrypted AP-REP body.
pub const MAX_CONTROL_BYTES: usize = 64 * 1024;
const MAX_COMPONENTS: usize = 8;
const MAX_TEXT_BYTES: usize = 255;
const MAX_CANONICAL_PRINCIPAL_BYTES: usize = 1024;
// GeneralizedTime uses exactly four decimal year digits in this cohort.
const MAX_UNIX_SECONDS: i64 = 253_402_300_799;
const ENCTYPE: i32 = 20;
const KEY_BYTES: usize = 32;
// Forwardable, forwarded, proxiable, proxy, may-postdate, postdated, invalid,
// renewable. Other Ticket flags confer no additional local authority here.
const FORBIDDEN_FLAGS: u32 = 0x7f80_0000;

/// Fixed errors contain no input, principal, ticket, key or upstream message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CheckedError {
    /// A byte or collection dimension exceeds the selected finite contract.
    Bounds,
    /// Complete canonical DER or the exact supported schema is required.
    Encoding,
    /// An admitted principal does not match the expected named identity.
    Identity,
    /// The Ticket is not for an ordinary service in the same realm.
    Service,
    /// An actual key or encrypted-data role does not meet enctype20 policy.
    Algorithm,
    /// Delegatable, proxy, renewable or postdated material is not imported.
    Flags,
    /// Caller or credential validity is invalid, absent or expired.
    Validity,
}
impl fmt::Display for CheckedError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Bounds => "checked credential bounds",
            Self::Encoding => "checked credential encoding",
            Self::Identity => "checked credential identity",
            Self::Service => "checked service credential required",
            Self::Algorithm => "checked enctype20 key policy",
            Self::Flags => "checked credential flags",
            Self::Validity => "checked credential validity",
        })
    }
}
impl std::error::Error for CheckedError {}
impl From<CheckedError> for ClientError {
    fn from(error: CheckedError) -> Self {
        Self::Protocol(error.to_string())
    }
}
type Result<T> = core::result::Result<T, CheckedError>;

/// A caller-supplied Unix timestamp, used for both validation and Authenticator.
/// This value does not provide a trustworthy clock by itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CheckedTime {
    seconds: i64,
    microseconds: u32,
}
impl CheckedTime {
    /// Refuse pre-epoch time and a noncanonical microsecond component.
    pub fn new(seconds: i64, microseconds: u32) -> Result<Self> {
        if !(0..=MAX_UNIX_SECONDS).contains(&seconds) || microseconds >= 1_000_000 {
            return Err(CheckedError::Validity);
        }
        Ok(Self {
            seconds,
            microseconds,
        })
    }
    /// The admitted Unix seconds, without another clock read.
    pub fn seconds(self) -> i64 {
        self.seconds
    }
    /// The admitted fractional microseconds.
    pub fn microseconds(self) -> u32 {
        self.microseconds
    }
}

/// Borrowed metadata and secret spans from the authenticated native supply.
/// No Debug, serialization or owned secret copy exists in this view.
pub struct ServiceCredentialParts<'a> {
    /// Client named by the already authenticated Host/KDC reply.
    pub client: &'a Principal,
    /// Service named by the already authenticated Host/KDC reply.
    pub service: &'a Principal,
    /// Complete opaque Ticket, retained verbatim after strict preflight.
    pub ticket: &'a [u8],
    /// Ticket encryption metadata echoed by the authenticated producer.
    pub ticket_enctype: i32,
    /// Actual session-key type reported by the authenticated producer.
    pub session_key_enctype: i32,
    /// Actual session-key octets, borrowed until import finishes.
    pub session_key: &'a [u8],
    /// Ticket flags reported by the authenticated producer.
    pub flags: u32,
    /// Actual authentication time in Unix seconds.
    pub authtime: i64,
    /// Actual optional ticket start time in Unix seconds.
    pub starttime: Option<i64>,
    /// Actual issuer expiration time in Unix seconds.
    pub endtime: i64,
    /// Actual optional renewable horizon; this route requires None.
    pub renew_till: Option<i64>,
}

/// Immutable single-owner checked service material; no raw Credentials escape.
/// Drop wipes this Ticket buffer and the Key's owned byte buffer. This is not a
/// claim about all caller, allocator, crypto or encoded temporary copies.
pub struct CheckedServiceCredential {
    credentials: Credentials,
}
impl fmt::Debug for CheckedServiceCredential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CheckedServiceCredential(<redacted>)")
    }
}
impl Drop for CheckedServiceCredential {
    fn drop(&mut self) {
        self.credentials.ticket.zeroize();
    }
}
impl CheckedServiceCredential {
    /// Validate every borrowed field before making bounded owned copies.
    /// `expected_client` and `expected_service` are independent caller authority;
    /// this constructor cannot authenticate that authority or the supplied times.
    pub fn import(
        parts: ServiceCredentialParts<'_>,
        expected_client: &Principal,
        expected_service: &Principal,
        now: CheckedTime,
    ) -> Result<Self> {
        Self::preflight(&parts, expected_client, expected_service, now)?;
        // No secret copy occurs before all complete-input and policy checks.
        let session_key =
            Key::new(ENCTYPE, parts.session_key.to_vec()).map_err(|_| CheckedError::Algorithm)?;
        let mut ticket = Zeroizing::new(parts.ticket.to_vec());
        let credentials = Credentials {
            client: parts.client.clone(),
            server: parts.service.clone(),
            session_key,
            ticket: core::mem::take(&mut *ticket),
            ticket_enctype: ENCTYPE,
            flags: parts.flags,
            authtime: parts.authtime,
            starttime: parts.starttime,
            endtime: parts.endtime,
            renew_till: None,
        };
        Ok(Self { credentials })
    }
    /// Allocation-free complete validation for a finite service-only supply.
    /// Native callers preflight every member before any import materialization.
    /// This authenticates neither caller authority nor supplied issuer metadata.
    pub fn preflight(
        parts: &ServiceCredentialParts<'_>,
        expected_client: &Principal,
        expected_service: &Principal,
        now: CheckedTime,
    ) -> Result<()> {
        principal_shape(parts.client)?;
        principal_shape(parts.service)?;
        principal_shape(expected_client)?;
        principal_shape(expected_service)?;
        if parts.client.name_type != 1
            || expected_client.name_type != 1
            || !same_identity(parts.client, expected_client)
            || !same_identity(parts.service, expected_service)
        {
            return Err(CheckedError::Identity);
        }
        if parts.client.realm != parts.service.realm
            || !(1..=3).contains(&parts.service.name_type)
            || !(1..=3).contains(&expected_service.name_type)
            || parts
                .service
                .components
                .first()
                .is_none_or(|c| c == "krbtgt" || c == "WELLKNOWN")
        {
            return Err(CheckedError::Service);
        }
        if parts.ticket.is_empty() || parts.ticket.len() > MAX_SERVICE_TICKET_BYTES {
            return Err(CheckedError::Bounds);
        }
        if parts.ticket_enctype != ENCTYPE
            || parts.session_key_enctype != ENCTYPE
            || parts.session_key.len() != KEY_BYTES
        {
            return Err(CheckedError::Algorithm);
        }
        if parts.flags & FORBIDDEN_FLAGS != 0 || parts.renew_till.is_some() {
            return Err(CheckedError::Flags);
        }
        validity(parts.authtime, parts.starttime, parts.endtime, now)?;
        preflight_ticket(parts.ticket, expected_service)?;
        Ok(())
    }

    /// Borrow only this already checked service's fields for private native
    /// encoding. The immutable original service owner outlives every span.
    /// No TGT, raw Credentials, keytab, serialization or ambient acquisition API
    /// escapes. Consumers separately fund every retained delivery copy.
    pub fn service_parts(&self) -> ServiceCredentialParts<'_> {
        ServiceCredentialParts {
            client: &self.credentials.client,
            service: &self.credentials.server,
            ticket: &self.credentials.ticket,
            ticket_enctype: self.credentials.ticket_enctype,
            session_key_enctype: self.credentials.session_key.enctype(),
            session_key: self.credentials.session_key.bytes(),
            flags: self.credentials.flags,
            authtime: self.credentials.authtime,
            starttime: self.credentials.starttime,
            endtime: self.credentials.endtime,
            renew_till: self.credentials.renew_till,
        }
    }

    /// Recheck issuer validity before context creation, without refreshing it.
    pub fn validate_at(&self, now: CheckedTime) -> Result<()> {
        validity(
            self.credentials.authtime,
            self.credentials.starttime,
            self.credentials.endtime,
            now,
        )
    }
    /// Exact immutable non-secret client identity admitted by this constructor.
    pub fn client(&self) -> &Principal {
        &self.credentials.client
    }
    /// Exact immutable non-secret service identity admitted by this constructor.
    pub fn service(&self) -> &Principal {
        &self.credentials.server
    }
    /// The actual issuer end time, not a renewal or local deadline promise.
    pub fn endtime(&self) -> i64 {
        self.credentials.endtime
    }
    pub(crate) fn credentials(&self) -> &Credentials {
        &self.credentials
    }
}

fn same_identity(left: &Principal, right: &Principal) -> bool {
    left.realm == right.realm && left.components == right.components
}
fn text_shape(text: &str) -> Result<()> {
    if text.is_empty() || text.len() > MAX_TEXT_BYTES {
        return Err(CheckedError::Bounds);
    }
    if text.chars().any(char::is_control) {
        return Err(CheckedError::Encoding);
    }
    Ok(())
}
pub(crate) fn principal_shape(principal: &Principal) -> Result<()> {
    text_shape(&principal.realm)?;
    if !principal.realm.is_ascii()
        || principal.components.is_empty()
        || principal.components.len() > MAX_COMPONENTS
    {
        return Err(CheckedError::Bounds);
    }
    let mut canonical_bytes = 1usize;
    for text in principal
        .components
        .iter()
        .chain(core::iter::once(&principal.realm))
    {
        text_shape(text)?;
        for byte in text.bytes() {
            canonical_bytes = canonical_bytes
                .checked_add(if matches!(byte, b'/' | b'@' | b'\\') {
                    2
                } else {
                    1
                })
                .ok_or(CheckedError::Bounds)?;
        }
    }
    canonical_bytes = canonical_bytes
        .checked_add(principal.components.len() - 1)
        .ok_or(CheckedError::Bounds)?;
    if canonical_bytes > MAX_CANONICAL_PRINCIPAL_BYTES {
        return Err(CheckedError::Bounds);
    }
    Ok(())
}
fn validity(authtime: i64, starttime: Option<i64>, endtime: i64, now: CheckedTime) -> Result<()> {
    let start = starttime.unwrap_or(authtime);
    if !(0..=MAX_UNIX_SECONDS).contains(&authtime)
        || endtime > MAX_UNIX_SECONDS
        || start < authtime
        || start > now.seconds
        || endtime <= start
        || endtime <= now.seconds
    {
        return Err(CheckedError::Validity);
    }
    Ok(())
}

// The known schema has fixed depth <=8 and <=64 TLVs for a maximum8-component
// principal. No recursive generic decoder or allocator is used in this pass.
pub(crate) struct Cursor<'a> {
    pub(crate) bytes: &'a [u8],
}
impl<'a> Cursor<'a> {
    pub(crate) fn next(&mut self) -> Result<(u8, &'a [u8])> {
        let bytes = self.bytes;
        if bytes.len() < 2 || bytes[0] & 31 == 31 {
            return Err(CheckedError::Encoding);
        }
        let (length, header) = match bytes[1] {
            short if short < 128 => (usize::from(short), 2),
            long => {
                let count = usize::from(long & 127);
                if count == 0 || count > 4 || bytes.len() < 2 + count || bytes[2] == 0 {
                    return Err(CheckedError::Encoding);
                }
                let mut length = 0usize;
                for byte in &bytes[2..2 + count] {
                    length = length
                        .checked_mul(256)
                        .and_then(|v| v.checked_add(usize::from(*byte)))
                        .ok_or(CheckedError::Bounds)?;
                }
                if length < 128 {
                    return Err(CheckedError::Encoding);
                }
                (length, 2 + count)
            }
        };
        let end = header.checked_add(length).ok_or(CheckedError::Bounds)?;
        let content = bytes.get(header..end).ok_or(CheckedError::Encoding)?;
        self.bytes = &bytes[end..];
        Ok((bytes[0], content))
    }
}
pub(crate) fn unwrap(bytes: &[u8], expected_tag: u8) -> Result<&[u8]> {
    let mut cursor = Cursor { bytes };
    let (tag, content) = cursor.next()?;
    if tag != expected_tag || !cursor.bytes.is_empty() {
        return Err(CheckedError::Encoding);
    }
    Ok(content)
}
pub(crate) fn fields<const N: usize>(bytes: &[u8]) -> Result<[Option<&[u8]>; N]> {
    let mut slots = [None; N];
    let mut cursor = Cursor { bytes };
    let mut previous = None;
    while !cursor.bytes.is_empty() {
        let (tag, content) = cursor.next()?;
        if tag & 0xe0 != 0xa0 {
            return Err(CheckedError::Encoding);
        }
        let field = usize::from(tag & 31);
        if field >= N || previous.is_some_and(|old| field <= old) {
            return Err(CheckedError::Encoding);
        }
        slots[field] = Some(content);
        previous = Some(field);
    }
    Ok(slots)
}
pub(crate) fn required<'a, const N: usize>(
    fields: &[Option<&'a [u8]>; N],
    field: usize,
) -> Result<&'a [u8]> {
    fields
        .get(field)
        .and_then(|entry| *entry)
        .ok_or(CheckedError::Encoding)
}
pub(crate) fn integer(bytes: &[u8]) -> Result<u64> {
    let bytes = unwrap(bytes, 2)?;
    if bytes.is_empty()
        || bytes.len() > 9
        || bytes[0] & 128 != 0
        || (bytes.len() > 1 && bytes[0] == 0 && bytes[1] & 128 == 0)
    {
        return Err(CheckedError::Encoding);
    }
    let mut result = 0u64;
    for byte in bytes {
        result = result
            .checked_mul(256)
            .and_then(|v| v.checked_add(u64::from(*byte)))
            .ok_or(CheckedError::Bounds)?;
    }
    Ok(result)
}
pub(crate) fn text(bytes: &[u8]) -> Result<&str> {
    let text = core::str::from_utf8(unwrap(bytes, 0x1b)?).map_err(|_| CheckedError::Encoding)?;
    text_shape(text)?;
    Ok(text)
}
pub(crate) fn encrypted_data_for(bytes: &[u8], allowed: &[i32]) -> Result<i32> {
    let fields = fields::<3>(unwrap(bytes, 0x30)?)?;
    let enctype = i32::try_from(integer(required(&fields, 0)?)?)
        .map_err(|_| CheckedError::Algorithm)?;
    if !allowed.contains(&enctype) {
        return Err(CheckedError::Algorithm);
    }
    let profile = crate::profile::Enctype::from_i32(enctype).map_err(|_| CheckedError::Algorithm)?;
    if let Some(version) = fields[1] {
        u32::try_from(integer(version)?).map_err(|_| CheckedError::Bounds)?;
    }
    let cipher = unwrap(required(&fields, 2)?, 4)?;
    if !(profile.overhead()..=MAX_CONTROL_BYTES).contains(&cipher.len()) {
        return Err(CheckedError::Bounds);
    }
    Ok(enctype)
}

pub(crate) fn preflight_ticket(ticket: &[u8], service: &Principal) -> Result<()> {
    preflight_ticket_for(ticket, service, &[ENCTYPE]).map(|_| ())
}

pub(crate) fn preflight_ticket_for(
    ticket: &[u8],
    service: &Principal,
    allowed: &[i32],
) -> Result<i32> {
    let fields = fields::<4>(unwrap(unwrap(ticket, 0x61)?, 0x30)?)?;
    if integer(required(&fields, 0)?)? != 5 {
        return Err(CheckedError::Encoding);
    }
    if text(required(&fields, 1)?)? != service.realm {
        return Err(CheckedError::Identity);
    }
    let name = self::fields::<2>(unwrap(required(&fields, 2)?, 0x30)?)?;
    // Name type is an advisory hint; exact realm/components name the service.
    if !(1..=3).contains(&integer(required(&name, 0)?)?) {
        return Err(CheckedError::Service);
    }
    let mut cursor = Cursor {
        bytes: unwrap(required(&name, 1)?, 0x30)?,
    };
    for expected in &service.components {
        let (tag, bytes) = cursor.next()?;
        if tag != 0x1b
            || core::str::from_utf8(bytes).map_err(|_| CheckedError::Encoding)? != expected
        {
            return Err(CheckedError::Identity);
        }
    }
    if !cursor.bytes.is_empty() {
        return Err(CheckedError::Identity);
    }
    encrypted_data_for(required(&fields, 3)?, allowed)
}

pub(crate) fn preflight_ap_rep(token: &[u8], session_enctype: i32) -> crate::client::Result<()> {
    fn check(token: &[u8], session_enctype: i32) -> Result<()> {
        if token.is_empty() || token.len() > MAX_CONTROL_BYTES {
            return Err(CheckedError::Bounds);
        }
        let body = unwrap(token, 0x60)?;
        let body = body
            .strip_prefix(&KRB5_MECH_OID)
            .and_then(|body| body.strip_prefix(&[2, 0]))
            .ok_or(CheckedError::Encoding)?;
        let fields = fields::<3>(unwrap(unwrap(body, 0x6f)?, 0x30)?)?;
        if integer(required(&fields, 0)?)? != 5 || integer(required(&fields, 1)?)? != 15 {
            return Err(CheckedError::Encoding);
        }
        encrypted_data_for(required(&fields, 2)?, &[session_enctype]).map(|_| ())
    }
    check(token, session_enctype).map_err(Into::into)
}
pub(crate) fn preflight_ap_rep_plain(plain: &[u8], enctypes: &[i32]) -> crate::client::Result<()> {
    fn check(plain: &[u8], enctypes: &[i32]) -> Result<()> {
        if plain.is_empty() || plain.len() > MAX_CONTROL_BYTES {
            return Err(CheckedError::Bounds);
        }
        let fields = fields::<4>(unwrap(unwrap(plain, 0x7b)?, 0x30)?)?;
        let time = unwrap(required(&fields, 0)?, 0x18)?;
        if time.len() != 15 || time[14] != b'Z' || !time[..14].iter().all(u8::is_ascii_digit) {
            return Err(CheckedError::Encoding);
        }
        if integer(required(&fields, 1)?)? >= 1_000_000 {
            return Err(CheckedError::Validity);
        }
        if let Some(key) = fields[2] {
            let key = self::fields::<2>(unwrap(key, 0x30)?)?;
            let enctype = i32::try_from(integer(required(&key, 0)?)?)
                .map_err(|_| CheckedError::Algorithm)?;
            let profile = crate::profile::Enctype::from_i32(enctype)
                .map_err(|_| CheckedError::Algorithm)?;
            if !enctypes.contains(&enctype)
                || unwrap(required(&key, 1)?, 4)?.len() != profile.ke_len()
            {
                return Err(CheckedError::Algorithm);
            }
        }
        u32::try_from(integer(required(&fields, 3)?)?).map_err(|_| CheckedError::Bounds)?;
        Ok(())
    }
    check(plain, enctypes).map_err(Into::into)
}
