//! Allocation-free private service credential capsule. Never a WebView DTO.
//!
//! This codec grants no source, credential, confinement or payment authority.
//! Inputs and output storage belong to separately paid native owners. All bytes
//! are preflighted before the native importer may materialize any credential.

#![forbid(unsafe_code)]

use crate::hdfs_reader::{Bootstrap, Correlation, MAX_ENDPOINTS, service_binding_fingerprint};

/// Includes the length prefix, header and every service's ticket/key/metadata.
pub const MAX_CAPSULE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_TICKET_BYTES: usize = 64 * 1024;
pub const MAX_PRINCIPAL_BYTES: usize = 1024;
pub const KEY_BYTES: usize = 32;
const MAGIC: &[u8; 8] = b"PRHDFSC1";
const VERSION: u16 = 1;
const FIXED_BYTES: usize = 4 + 8 + 2 + 2 + 16 + 12 * 32 + 8 + 32 + 32 + 8 + 2 + 2;
const MEMBER_FIXED_BYTES: usize = 2 + 1 + 1 + 4 + 4 + 4 + 8 * 4 + 2 + 2 + 4 + 2 + 2;
const MAX_UNIX_SECONDS: i64 = 253_402_300_799;
const FORBIDDEN_FLAGS: u32 = 0x7f80_0000;

/// Fixed classifications never carry a source, principal, secret or peer error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Version,
    Build,
    Correlation,
    Members,
    Identity,
    Algorithm,
    Flags,
    Validity,
    Capacity,
}

/// Fixed-prefix admission before any receive-body allocation. The native lane
/// retains/charges the prefix owner and reads exactly the returned complete size.
pub fn frame_bytes_from_prefix(prefix: [u8; 4]) -> Result<usize, Error> {
    let length = (u32::from_be_bytes(prefix) as usize)
        .checked_add(4)
        .ok_or(Error::Capacity)?;
    if !(FIXED_BYTES..=MAX_CAPSULE_BYTES).contains(&length) {
        return Err(Error::Capacity);
    }
    Ok(length)
}

/// Borrowed secret fields. Deliberately has no Debug or serialization trait.
#[derive(Clone, Copy)]
pub struct Credential<'a> {
    pub client_name_type: u8,
    pub service_name_type: u8,
    pub client: &'a str,
    pub service: &'a str,
    pub ticket: &'a [u8],
    pub ticket_enctype: i32,
    pub session_key_enctype: i32,
    pub session_key: &'a [u8],
    pub flags: u32,
    pub authtime: i64,
    pub starttime: Option<i64>,
    pub endtime: i64,
    pub renew_till: Option<i64>,
}

impl Credential<'_> {
    fn validate(&self, now_unix_seconds: i64, minimum_issuer_endtime: i64) -> Result<(), Error> {
        validate_principal(self.client)?;
        validate_principal(self.service)?;
        if self.client_name_type != 1 || !(1..=3).contains(&self.service_name_type) {
            return Err(Error::Identity);
        }
        if self.ticket.is_empty() || self.ticket.len() > MAX_TICKET_BYTES {
            return Err(Error::Capacity);
        }
        if self.ticket_enctype != 20
            || self.session_key_enctype != 20
            || self.session_key.len() != KEY_BYTES
        {
            return Err(Error::Algorithm);
        }
        if self.flags & FORBIDDEN_FLAGS != 0 || self.renew_till.is_some() {
            return Err(Error::Flags);
        }
        let start = self.starttime.unwrap_or(self.authtime);
        if !(0..=MAX_UNIX_SECONDS).contains(&now_unix_seconds)
            || !(0..=MAX_UNIX_SECONDS).contains(&minimum_issuer_endtime)
            || !(0..=MAX_UNIX_SECONDS).contains(&self.authtime)
            || start < self.authtime
            || start > now_unix_seconds
            || self.endtime > MAX_UNIX_SECONDS
            || self.endtime <= start
            || self.endtime <= now_unix_seconds
            || self.endtime < minimum_issuer_endtime
        {
            return Err(Error::Validity);
        }
        Ok(())
    }
    fn encoded_bytes(&self) -> Result<usize, Error> {
        [
            self.client.len(),
            self.service.len(),
            self.ticket.len(),
            self.session_key.len(),
        ]
        .into_iter()
        .try_fold(MEMBER_FIXED_BYTES, |sum, value| {
            sum.checked_add(value).ok_or(Error::Capacity)
        })
    }
}

/// The original post-confinement native exchange's independently expected state.
/// These borrowed values are not proof that current authority remains live.
#[derive(Clone, Copy)]
pub struct Expected<'a> {
    pub bootstrap: &'a Bootstrap,
    /// Fresh one-use secret-supply nonce, independently received on the private FD.
    pub supply_nonce: [u8; 32],
    /// Frozen original local expiration, no later than either bootstrap deadline.
    pub local_deadline_ns: u64,
    /// Original admitted issuer-validity requirement, not a refreshed lifetime.
    pub minimum_issuer_endtime: i64,
}

impl Expected<'_> {
    fn validate(&self, now_ns: u64, now_unix_seconds: i64) -> Result<(), Error> {
        if self.supply_nonce.iter().all(|byte| *byte == 0) {
            return Err(Error::Correlation);
        }
        if now_ns == 0
            || self.local_deadline_ns <= now_ns
            || self.local_deadline_ns > self.bootstrap.operation_deadline_ns()
            || self.local_deadline_ns > self.bootstrap.generation_deadline_ns()
            || !(0..=MAX_UNIX_SECONDS).contains(&now_unix_seconds)
            || self.minimum_issuer_endtime <= now_unix_seconds
            || self.minimum_issuer_endtime > MAX_UNIX_SECONDS
        {
            return Err(Error::Validity);
        }
        Ok(())
    }
}

/// Exact one credential per frozen endpoint, in the bootstrap's original order.
/// Explicit shared named services remain repeated endpoint members; none vanish.
pub struct CapsuleSpec<'a> {
    pub expected: Expected<'a>,
    pub credentials: &'a [Credential<'a>],
}

impl CapsuleSpec<'_> {
    /// Complete structural/member/policy preflight without writing or allocating.
    /// Ticket DER is checked separately for every member by the native provider.
    pub fn encoded_len(&self, now_ns: u64, now_unix_seconds: i64) -> Result<usize, Error> {
        self.expected.validate(now_ns, now_unix_seconds)?;
        if self.credentials.is_empty()
            || self.credentials.len() > MAX_ENDPOINTS
            || self.credentials.len() != self.expected.bootstrap.endpoints().len()
        {
            return Err(Error::Members);
        }
        let mut length = FIXED_BYTES;
        for (credential, endpoint) in self
            .credentials
            .iter()
            .zip(self.expected.bootstrap.endpoints())
        {
            credential.validate(now_unix_seconds, self.expected.minimum_issuer_endtime)?;
            if service_binding_fingerprint(endpoint.role, endpoint.address, credential.service)
                .map_err(|_| Error::Identity)?
                != endpoint.service_binding
            {
                return Err(Error::Identity);
            }
            length = length
                .checked_add(credential.encoded_bytes()?)
                .ok_or(Error::Capacity)?;
        }
        if length > MAX_CAPSULE_BYTES {
            return Err(Error::Capacity);
        }
        Ok(length)
    }

    /// Writes only to already-paid caller storage after complete preflight.
    /// Caller wipes the entire output owner on any result, including failure.
    pub fn encode(
        &self,
        output: &mut [u8],
        now_ns: u64,
        now_unix_seconds: i64,
    ) -> Result<usize, Error> {
        let length = self.encoded_len(now_ns, now_unix_seconds)?;
        if output.len() < length {
            return Err(Error::Capacity);
        }
        let mut writer = Writer::new(&mut output[..length]);
        writer.u32(u32::try_from(length - 4).map_err(|_| Error::Capacity)?)?;
        writer.bytes(MAGIC)?;
        writer.u16(VERSION)?;
        writer.u16(0)?;
        writer.bytes(crate::BUILD_ID.as_bytes())?;
        write_correlation(&mut writer, self.expected.bootstrap.correlation())?;
        writer.bytes(&self.expected.bootstrap.digest())?;
        writer.bytes(&self.expected.supply_nonce)?;
        writer.u64(self.expected.local_deadline_ns)?;
        writer.u16(self.credentials.len() as u16)?;
        writer.u16(0)?;
        for (index, credential) in self.credentials.iter().enumerate() {
            writer.u16(index as u16)?;
            writer.u8(credential.client_name_type)?;
            writer.u8(credential.service_name_type)?;
            writer.i32(credential.ticket_enctype)?;
            writer.i32(credential.session_key_enctype)?;
            writer.u32(credential.flags)?;
            writer.i64(credential.authtime)?;
            writer.optional_time(credential.starttime)?;
            writer.i64(credential.endtime)?;
            writer.optional_time(credential.renew_till)?;
            writer.u16(credential.client.len() as u16)?;
            writer.u16(credential.service.len() as u16)?;
            writer.u32(credential.ticket.len() as u32)?;
            writer.u16(credential.session_key.len() as u16)?;
            writer.u16(0)?;
            writer.bytes(credential.client.as_bytes())?;
            writer.bytes(credential.service.as_bytes())?;
            writer.bytes(credential.ticket)?;
            writer.bytes(credential.session_key)?;
        }
        if writer.position != length {
            return Err(Error::Frame);
        }
        Ok(length)
    }
}

/// Complete borrowed capsule; no allocation, credential materialization or clone.
/// Its frame owner must remain paid and zeroizing through every view's lifetime.
pub struct Capsule<'a> {
    members: [Option<Credential<'a>>; MAX_ENDPOINTS],
    count: usize,
}
impl<'a> Capsule<'a> {
    /// Strict full-frame preflight. All reserved fields/counts/lengths are exact;
    /// unknown fields and trailing bytes are impossible in this positional schema.
    pub fn preflight(
        frame: &'a [u8],
        expected: Expected<'_>,
        now_ns: u64,
        now_unix_seconds: i64,
    ) -> Result<Self, Error> {
        expected.validate(now_ns, now_unix_seconds)?;
        if frame.len() < FIXED_BYTES || frame.len() > MAX_CAPSULE_BYTES {
            return Err(Error::Frame);
        }
        let mut reader = Reader::new(frame);
        if reader.u32()? as usize != frame.len() - 4 {
            return Err(Error::Frame);
        }
        if reader.take(8)? != MAGIC || reader.u16()? != VERSION || reader.u16()? != 0 {
            return Err(Error::Version);
        }
        if reader.take(16)? != crate::BUILD_ID.as_bytes() {
            return Err(Error::Build);
        }
        if read_correlation(&mut reader)? != *expected.bootstrap.correlation()
            || reader.array::<32>()? != expected.bootstrap.digest()
            || reader.array::<32>()? != expected.supply_nonce
            || reader.u64()? != expected.local_deadline_ns
        {
            return Err(Error::Correlation);
        }
        let count = usize::from(reader.u16()?);
        if reader.u16()? != 0
            || count == 0
            || count > MAX_ENDPOINTS
            || count != expected.bootstrap.endpoints().len()
        {
            return Err(Error::Members);
        }
        let mut members = [None; MAX_ENDPOINTS];
        for (index, (slot, endpoint)) in members[..count]
            .iter_mut()
            .zip(expected.bootstrap.endpoints())
            .enumerate()
        {
            if usize::from(reader.u16()?) != index {
                return Err(Error::Members);
            }
            let client_name_type = reader.u8()?;
            let service_name_type = reader.u8()?;
            let ticket_enctype = reader.i32()?;
            let session_key_enctype = reader.i32()?;
            let flags = reader.u32()?;
            let authtime = reader.i64()?;
            let starttime = reader.optional_time()?;
            let endtime = reader.i64()?;
            let renew_till = reader.optional_time()?;
            let client_len = usize::from(reader.u16()?);
            let service_len = usize::from(reader.u16()?);
            let ticket_len = reader.u32()? as usize;
            let key_len = usize::from(reader.u16()?);
            if reader.u16()? != 0
                || client_len == 0
                || client_len > MAX_PRINCIPAL_BYTES
                || service_len == 0
                || service_len > MAX_PRINCIPAL_BYTES
                || ticket_len == 0
                || ticket_len > MAX_TICKET_BYTES
                || key_len != KEY_BYTES
            {
                return Err(Error::Capacity);
            }
            let member_bytes = client_len
                .checked_add(service_len)
                .and_then(|n| n.checked_add(ticket_len))
                .and_then(|n| n.checked_add(key_len))
                .ok_or(Error::Capacity)?;
            if member_bytes > reader.remaining() {
                return Err(Error::Frame);
            }
            let credential = Credential {
                client_name_type,
                service_name_type,
                client: std::str::from_utf8(reader.take(client_len)?)
                    .map_err(|_| Error::Identity)?,
                service: std::str::from_utf8(reader.take(service_len)?)
                    .map_err(|_| Error::Identity)?,
                ticket: reader.take(ticket_len)?,
                ticket_enctype,
                session_key_enctype,
                session_key: reader.take(key_len)?,
                flags,
                authtime,
                starttime,
                endtime,
                renew_till,
            };
            credential.validate(now_unix_seconds, expected.minimum_issuer_endtime)?;
            if service_binding_fingerprint(endpoint.role, endpoint.address, credential.service)
                .map_err(|_| Error::Identity)?
                != endpoint.service_binding
            {
                return Err(Error::Identity);
            }
            *slot = Some(credential);
        }
        if reader.remaining() != 0 {
            return Err(Error::Frame);
        }
        Ok(Self { members, count })
    }
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    pub fn member(&self, index: usize) -> Option<Credential<'a>> {
        self.members
            .get(index)
            .copied()
            .flatten()
            .filter(|_| index < self.count)
    }
}

/// Canonical reversible spelling; no allocation or joined-text reparsing.
/// The native importer additionally compares each decoded part to original
/// structured provider identities; text membership alone grants no authority.
fn validate_principal(text: &str) -> Result<(), Error> {
    if text.is_empty() || text.len() > MAX_PRINCIPAL_BYTES {
        return Err(Error::Identity);
    }
    let mut realm = false;
    let mut components = 1;
    let mut part_bytes = 0usize;
    let mut chars = text.chars();
    while let Some(character) = chars.next() {
        let decoded = match character {
            '\\' => match chars.next() {
                Some(escaped @ ('/' | '@' | '\\')) => escaped,
                _ => return Err(Error::Identity),
            },
            '/' if !realm => {
                if part_bytes == 0 || components == 8 {
                    return Err(Error::Identity);
                }
                components += 1;
                part_bytes = 0;
                continue;
            }
            '@' if !realm => {
                if part_bytes == 0 {
                    return Err(Error::Identity);
                }
                realm = true;
                part_bytes = 0;
                continue;
            }
            '/' | '@' => return Err(Error::Identity),
            ordinary => ordinary,
        };
        if decoded.is_control() || (realm && !decoded.is_ascii()) {
            return Err(Error::Identity);
        }
        part_bytes = part_bytes
            .checked_add(decoded.len_utf8())
            .ok_or(Error::Identity)?;
        if part_bytes > 255 {
            return Err(Error::Identity);
        }
    }
    if !realm || part_bytes == 0 {
        return Err(Error::Identity);
    }
    Ok(())
}

fn write_correlation(writer: &mut Writer<'_>, value: &Correlation) -> Result<(), Error> {
    for field in [
        value.launch_nonce,
        value.reader_epoch,
        value.format_worker_epoch,
        value.format_worker_readiness,
        value.job,
        value.connection,
        value.binding,
        value.source,
        value.source_readiness,
        value.witness_fingerprint,
        value.credential_generation,
        value.funding_partition,
    ] {
        writer.bytes(&field)?;
    }
    writer.u64(value.connection_revision)
}
fn read_correlation(reader: &mut Reader<'_>) -> Result<Correlation, Error> {
    Ok(Correlation {
        launch_nonce: reader.array()?,
        reader_epoch: reader.array()?,
        format_worker_epoch: reader.array()?,
        format_worker_readiness: reader.array()?,
        job: reader.array()?,
        connection: reader.array()?,
        binding: reader.array()?,
        source: reader.array()?,
        source_readiness: reader.array()?,
        witness_fingerprint: reader.array()?,
        credential_generation: reader.array()?,
        funding_partition: reader.array()?,
        connection_revision: reader.u64()?,
    })
}
struct Writer<'a> {
    bytes: &'a mut [u8],
    position: usize,
}
impl<'a> Writer<'a> {
    fn new(bytes: &'a mut [u8]) -> Self {
        Self { bytes, position: 0 }
    }
    fn bytes(&mut self, value: &[u8]) -> Result<(), Error> {
        let end = self
            .position
            .checked_add(value.len())
            .ok_or(Error::Capacity)?;
        self.bytes
            .get_mut(self.position..end)
            .ok_or(Error::Capacity)?
            .copy_from_slice(value);
        self.position = end;
        Ok(())
    }
    fn u8(&mut self, value: u8) -> Result<(), Error> {
        self.bytes(&[value])
    }
    fn u16(&mut self, value: u16) -> Result<(), Error> {
        self.bytes(&value.to_be_bytes())
    }
    fn u32(&mut self, value: u32) -> Result<(), Error> {
        self.bytes(&value.to_be_bytes())
    }
    fn u64(&mut self, value: u64) -> Result<(), Error> {
        self.bytes(&value.to_be_bytes())
    }
    fn i32(&mut self, value: i32) -> Result<(), Error> {
        self.bytes(&value.to_be_bytes())
    }
    fn i64(&mut self, value: i64) -> Result<(), Error> {
        self.bytes(&value.to_be_bytes())
    }
    fn optional_time(&mut self, value: Option<i64>) -> Result<(), Error> {
        self.u64(value.map_or(u64::MAX, |value| value as u64))
    }
}
struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}
impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }
    fn remaining(&self) -> usize {
        self.bytes.len() - self.position
    }
    fn take(&mut self, length: usize) -> Result<&'a [u8], Error> {
        let end = self.position.checked_add(length).ok_or(Error::Frame)?;
        let result = self.bytes.get(self.position..end).ok_or(Error::Frame)?;
        self.position = end;
        Ok(result)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?.try_into().map_err(|_| Error::Frame)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, Error> {
        Ok(u16::from_be_bytes(self.array()?))
    }
    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_be_bytes(self.array()?))
    }
    fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_be_bytes(self.array()?))
    }
    fn i32(&mut self) -> Result<i32, Error> {
        Ok(i32::from_be_bytes(self.array()?))
    }
    fn i64(&mut self) -> Result<i64, Error> {
        Ok(i64::from_be_bytes(self.array()?))
    }
    fn optional_time(&mut self) -> Result<Option<i64>, Error> {
        let value = self.u64()?;
        if value == u64::MAX {
            return Ok(None);
        }
        i64::try_from(value).map(Some).map_err(|_| Error::Validity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdfs_reader::{BootstrapSpec, Budget, Endpoint, EndpointRole, Operation};
    use std::net::SocketAddr;

    // Codec-only synthetic values. They represent no native Source, Job or
    // credential authority and are never passed to the Kerberos importer.
    fn bootstrap(shared_service: bool) -> Bootstrap {
        let service = if shared_service {
            "hdfs/localhost@EXAMPLE.COM"
        } else {
            "nn/localhost@EXAMPLE.COM"
        };
        let address = SocketAddr::from(([127, 0, 0, 1], 8020));
        let dn_address = SocketAddr::from(([127, 0, 0, 1], 19967));
        let endpoints = [
            Endpoint {
                role: EndpointRole::NameNode,
                ordinal: 0,
                address,
                service_binding: service_binding_fingerprint(
                    EndpointRole::NameNode,
                    address,
                    service,
                )
                .unwrap(),
            },
            Endpoint {
                role: EndpointRole::DataNode,
                ordinal: 1,
                address: dn_address,
                service_binding: service_binding_fingerprint(
                    EndpointRole::DataNode,
                    dn_address,
                    service,
                )
                .unwrap(),
            },
        ];
        let spec = BootstrapSpec {
            correlation: Correlation {
                launch_nonce: [1; 32],
                reader_epoch: [2; 32],
                format_worker_epoch: [3; 32],
                format_worker_readiness: [4; 32],
                job: [5; 32],
                connection: [6; 32],
                binding: [7; 32],
                source: [8; 32],
                source_readiness: [9; 32],
                witness_fingerprint: [10; 32],
                credential_generation: [11; 32],
                funding_partition: [12; 32],
                connection_revision: 17,
            },
            operation_deadline_ns: 301_000_000_000,
            generation_deadline_ns: 601_000_000_000,
            budget: Budget {
                operation: Operation::Query,
                live_bytes: 128 * 1024 * 1024,
                kerberos_bytes: 16 * 1024 * 1024,
                decoded_dn_bytes: 2 * 1024 * 1024 * 1024,
                socket_stream_bytes: 3 * 1024 * 1024 * 1024,
                final_control_stream_bytes: 16 * 1024 * 1024,
                ipc_live_bytes: 8 * 1024 * 1024,
                logical_calls_and_segments: 20_000,
                physical_attempts: 30_000,
                namenode_channels: 1,
                datanode_attempts: 2,
                queued_operations: 8,
                owned_tasks: 16,
                final_control_calls: 1,
                final_control_attempts: 1,
            },
            endpoints: &endpoints[..if shared_service { 2 } else { 1 }],
        };
        let mut frame = [0_u8; 4096];
        Bootstrap::decode(spec.encode(&mut frame).unwrap(), 1_000_000_000).unwrap()
    }

    fn credential(service: &str) -> Credential<'_> {
        Credential {
            client_name_type: 1,
            service_name_type: 2,
            client: "codec-only@EXAMPLE.COM",
            service,
            // Deliberately not a real Ticket or secret. The codec treats these
            // as opaque bytes; the separate native importer must check DER.
            ticket: &[1, 2, 3, 4],
            ticket_enctype: 20,
            session_key_enctype: 20,
            session_key: &[0; KEY_BYTES],
            flags: 0,
            authtime: 900,
            starttime: Some(950),
            endtime: 3000,
            renew_till: None,
        }
    }

    fn expected(bootstrap: &Bootstrap) -> Expected<'_> {
        Expected {
            bootstrap,
            supply_nonce: [21; 32],
            local_deadline_ns: 200_000_000_000,
            minimum_issuer_endtime: 2000,
        }
    }

    #[test]
    fn nonsecret_codec_round_trip_keeps_complete_frozen_metadata() {
        let bootstrap = bootstrap(false);
        let credentials = [credential("nn/localhost@EXAMPLE.COM")];
        let spec = CapsuleSpec {
            expected: expected(&bootstrap),
            credentials: &credentials,
        };
        let length = spec.encoded_len(1_000_000_000, 1000).unwrap();
        let mut frame = vec![0; length];
        assert_eq!(spec.encode(&mut frame, 1_000_000_000, 1000), Ok(length));
        assert_eq!(
            frame_bytes_from_prefix(frame[..4].try_into().unwrap()),
            Ok(length)
        );
        let decoded =
            Capsule::preflight(&frame, expected(&bootstrap), 1_000_000_000, 1000).unwrap();
        assert_eq!(decoded.len(), 1);
        let member = decoded.member(0).unwrap();
        assert_eq!(member.client, credentials[0].client);
        assert_eq!(member.service, credentials[0].service);
        assert_eq!(member.ticket, credentials[0].ticket);
        assert_eq!(member.session_key, credentials[0].session_key);
        assert_eq!(member.authtime, 900);
        assert_eq!(member.starttime, Some(950));
        assert_eq!(member.endtime, 3000);
    }

    #[test]
    fn normal_shared_named_service_retains_each_endpoint_member() {
        let bootstrap = bootstrap(true);
        let credentials = [credential("hdfs/localhost@EXAMPLE.COM"); 2];
        let spec = CapsuleSpec {
            expected: expected(&bootstrap),
            credentials: &credentials,
        };
        let mut frame = vec![0; spec.encoded_len(1_000_000_000, 1000).unwrap()];
        spec.encode(&mut frame, 1_000_000_000, 1000).unwrap();
        let decoded =
            Capsule::preflight(&frame, expected(&bootstrap), 1_000_000_000, 1000).unwrap();
        assert_eq!(decoded.len(), 2);
        assert_eq!(decoded.member(0).unwrap().service, credentials[0].service);
        assert_eq!(decoded.member(1).unwrap().service, credentials[1].service);
        assert_eq!(decoded.member(0).unwrap().ticket, credentials[0].ticket);
        assert_eq!(decoded.member(1).unwrap().ticket, credentials[1].ticket);
    }
}
