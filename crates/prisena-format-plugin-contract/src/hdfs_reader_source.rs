//! Bounded private Host-to-Reader grant and complete non-secret source baseline.
//!
//! Decoding is descriptive only. Only the inherited, validated Host control lane
//! after confined Hello may admit its predebited partition. Host creation and
//! retaining the original escrow through actual reap remain separate obligations.
#![forbid(unsafe_code)]

use super::hdfs_reader::{
    Bootstrap, Budget, Correlation, EndpointRole, service_binding_fingerprint,
};
use super::reader_range::FrozenSource;
use sha2::{Digest, Sha256};

pub const MAX_PRIVATE_BYTES: usize = 16 * 1024 * 1024;
pub const GRANT_BYTES: usize = 724;
pub const LAYOUT_PROFILE_BYTES: usize = 568;
pub const READER_REPORT_BYTES: usize = 704;
pub const FINAL_IPC_BYTES: usize = 2 * super::reader_range::HEADER_BYTES + READER_REPORT_BYTES;
pub const MAX_BLOCKS: usize = 4095;
const MAGIC: &[u8; 8] = b"PRHDFSG1";
const SOURCE_MAGIC: &[u8; 8] = b"PRHDFSF1";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Frame,
    Correlation,
    Deadline,
    Budget,
    Source,
    Capacity,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RpcShare {
    pub calls: u32,
    pub attempts: u32,
    pub stream_bytes: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DnShare {
    pub segments: u32,
    pub attempts: u32,
    pub decoded_bytes: u64,
    pub stream_bytes: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransportShares {
    pub namenode: RpcShare,
    pub datanode: DnShare,
    pub final_control: RpcShare,
}

/// Legacy Host NN assignments, kept separate from matching RPC/segment units.
/// Connections consume only the original KDC+NN connection-admission remainder;
/// DN attempts never borrow it. Every amount is supplied after original burned
/// Host assignments, with no default, refund or inferred calls*bytes remainder.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LegacyNnShare {
    pub connections: u32,
    pub calls: u32,
    pub stream_bytes: u64,
    pub logical_bytes: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LegacyNnShares {
    pub payload: LegacyNnShare,
    pub final_control: LegacyNnShare,
}
impl LegacyNnShares {
    fn validate(self) -> Result<(), Error> {
        for share in [self.payload, self.final_control] {
            if share.connections == 0
                || share.calls == 0
                || share.stream_bytes == 0
                || share.logical_bytes == 0
            {
                return Err(Error::Budget);
            }
        }
        if self
            .payload
            .connections
            .checked_add(self.final_control.connections)
            .is_none_or(|n| n > 192)
            || self
                .payload
                .calls
                .checked_add(self.final_control.calls)
                .is_none_or(|n| n > 64)
            || self
                .payload
                .stream_bytes
                .checked_add(self.final_control.stream_bytes)
                .is_none_or(|n| n > 32 * 1024 * 1024)
            || self
                .payload
                .logical_bytes
                .checked_add(self.final_control.logical_bytes)
                .is_none_or(|n| n > 512 * 1024 * 1024)
        {
            return Err(Error::Budget);
        }
        Ok(())
    }
}
impl TransportShares {
    pub fn validate(self, budget: Budget) -> Result<(), Error> {
        let n = self.namenode;
        let d = self.datanode;
        let f = self.final_control;
        if n.calls == 0
            || n.attempts < n.calls
            || n.stream_bytes == 0
            || d.attempts < d.segments
            || f.calls == 0
            || f.attempts < f.calls
            || n.calls
                .checked_add(d.segments)
                .and_then(|v| v.checked_add(f.calls))
                != Some(budget.logical_calls_and_segments)
            || n.attempts
                .checked_add(d.attempts)
                .and_then(|v| v.checked_add(f.attempts))
                != Some(budget.physical_attempts)
            || n.stream_bytes
                .checked_add(d.stream_bytes)
                .and_then(|v| v.checked_add(f.stream_bytes))
                != Some(budget.socket_stream_bytes)
            || d.decoded_bytes != budget.decoded_dn_bytes
            || f.calls != u32::from(budget.final_control_calls)
            || f.attempts != u32::from(budget.final_control_attempts)
            || f.stream_bytes != budget.final_control_stream_bytes
        {
            return Err(Error::Budget);
        }
        Ok(())
    }
}

/// A Host's explicit original predebit, not the descriptive Bootstrap Budget.
/// The native sender must obtain these amounts from its consumed original
/// escrow, never copy an unadmitted request into this message.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Grant {
    pub correlation: Correlation,
    pub bootstrap_digest: [u8; 32],
    pub supply_nonce: [u8; 32],
    pub local_deadline_ns: u64,
    pub minimum_issuer_endtime: i64,
    pub predebited: Budget,
    pub transport: TransportShares,
    pub source_bytes: u32,
    pub capsule_bytes: u32,
    pub range_requests: u32,
    /// Original remaining range-lane plus terminal-Host-report stream share.
    /// It is not the startup/private-supply stream allowance. Those bounded
    /// transfers keep their original Host startup/delivery accounting; every
    /// retained source/capsule backing ALSO consumes predebited.ipc_live_bytes.
    pub ipc_stream_bytes: u64,
    pub legacy_namenode: LegacyNnShares,
    /// Exact post-Start source-cohort measurements, checked on both native ends.
    pub layout_profile_digest: [u8; 32],
}
impl Grant {
    pub fn validate(
        &self,
        bootstrap: &Bootstrap,
        now_ns: u64,
        now_seconds: i64,
    ) -> Result<(), Error> {
        if self.correlation != *bootstrap.correlation()
            || self.bootstrap_digest != bootstrap.digest()
            || self.supply_nonce == [0; 32]
            || self.layout_profile_digest == [0; 32]
        {
            return Err(Error::Correlation);
        }
        if now_ns == 0
            || self.local_deadline_ns <= now_ns
            || self.local_deadline_ns
                > bootstrap
                    .operation_deadline_ns()
                    .min(bootstrap.generation_deadline_ns())
            || self.minimum_issuer_endtime <= now_seconds
            || self.minimum_issuer_endtime > 253_402_300_799
        {
            return Err(Error::Deadline);
        }
        self.predebited.validate().map_err(|_| Error::Budget)?;
        if self.predebited != bootstrap.budget() {
            return Err(Error::Budget);
        }
        self.transport.validate(self.predebited)?;
        self.legacy_namenode.validate()?;
        if self.source_bytes < 16
            || self.capsule_bytes < 4
            || self.range_requests == 0
            || self.range_requests > 20_000
            || self.ipc_stream_bytes < FINAL_IPC_BYTES as u64
            || GRANT_BYTES
                .checked_add(self.source_bytes as usize)
                .and_then(|v| v.checked_add(self.capsule_bytes as usize))
                .is_none_or(|v| v > MAX_PRIVATE_BYTES)
        {
            return Err(Error::Capacity);
        }
        Ok(())
    }
    pub fn frozen_source(&self, length: u64, bootstrap: &Bootstrap) -> FrozenSource {
        FrozenSource {
            correlation: self.correlation,
            length,
            // The Worker matches this identity to its original Open. The
            // generation field carries the earlier effective Reader limit.
            operation_deadline_ns: bootstrap.operation_deadline_ns(),
            generation_deadline_ns: bootstrap
                .generation_deadline_ns()
                .min(self.local_deadline_ns),
            remaining_range_requests: self.range_requests,
            remaining_ipc_stream_bytes: self.ipc_stream_bytes,
        }
    }
    pub fn encode(
        &self,
        output: &mut [u8; GRANT_BYTES],
        bootstrap: &Bootstrap,
        now_ns: u64,
        now_seconds: i64,
    ) -> Result<(), Error> {
        self.validate(bootstrap, now_ns, now_seconds)?;
        let mut w = Writer::new(output);
        w.u32((GRANT_BYTES - 4) as u32)?;
        w.bytes(MAGIC)?;
        w.u16(1)?;
        w.u16(0)?;
        w.bytes(crate::BUILD_ID.as_bytes())?;
        for member in super::reader_range::correlation_members(&self.correlation) {
            w.bytes(member)?;
        }
        w.u64(self.correlation.connection_revision)?;
        w.bytes(&self.bootstrap_digest)?;
        w.bytes(&self.supply_nonce)?;
        w.u64(self.local_deadline_ns)?;
        w.u64(self.minimum_issuer_endtime as u64)?;
        for v in [
            self.predebited.live_bytes,
            self.predebited.kerberos_bytes,
            self.predebited.decoded_dn_bytes,
            self.predebited.socket_stream_bytes,
            self.predebited.final_control_stream_bytes,
            self.predebited.ipc_live_bytes,
        ] {
            w.u64(v)?;
        }
        w.u32(self.predebited.logical_calls_and_segments)?;
        w.u32(self.predebited.physical_attempts)?;
        w.bytes(&[
            self.predebited.namenode_channels,
            self.predebited.datanode_attempts,
            self.predebited.queued_operations,
            self.predebited.owned_tasks,
            self.predebited.final_control_calls,
            self.predebited.final_control_attempts,
            self.predebited.operation as u8,
            0,
        ])?;
        w.rpc(self.transport.namenode)?;
        w.u32(self.transport.datanode.segments)?;
        w.u32(self.transport.datanode.attempts)?;
        w.u64(self.transport.datanode.decoded_bytes)?;
        w.u64(self.transport.datanode.stream_bytes)?;
        w.rpc(self.transport.final_control)?;
        w.u32(self.source_bytes)?;
        w.u32(self.capsule_bytes)?;
        w.u32(self.range_requests)?;
        w.u64(self.ipc_stream_bytes)?;
        w.legacy(self.legacy_namenode.payload)?;
        w.legacy(self.legacy_namenode.final_control)?;
        w.bytes(&self.layout_profile_digest)?;
        if w.position != GRANT_BYTES {
            return Err(Error::Frame);
        }
        Ok(())
    }
    pub fn decode(
        input: &[u8; GRANT_BYTES],
        bootstrap: &Bootstrap,
        now_ns: u64,
        now_seconds: i64,
    ) -> Result<Self, Error> {
        let mut r = Reader::new(input);
        if r.u32()? as usize != GRANT_BYTES - 4
            || r.take(8)? != MAGIC
            || r.u16()? != 1
            || r.u16()? != 0
            || r.take(16)? != crate::BUILD_ID.as_bytes()
        {
            return Err(Error::Frame);
        }
        // Compare all original members before constructing a descriptive grant.
        for expected in super::reader_range::correlation_members(bootstrap.correlation()) {
            if r.take(32)? != expected {
                return Err(Error::Correlation);
            }
        }
        if r.u64()? != bootstrap.correlation().connection_revision {
            return Err(Error::Correlation);
        }
        let bootstrap_digest = r.array()?;
        let supply_nonce = r.array()?;
        let local_deadline_ns = r.u64()?;
        let minimum_issuer_endtime = i64::try_from(r.u64()?).map_err(|_| Error::Deadline)?;
        let mut predebited = bootstrap.budget();
        predebited.live_bytes = r.u64()?;
        predebited.kerberos_bytes = r.u64()?;
        predebited.decoded_dn_bytes = r.u64()?;
        predebited.socket_stream_bytes = r.u64()?;
        predebited.final_control_stream_bytes = r.u64()?;
        predebited.ipc_live_bytes = r.u64()?;
        predebited.logical_calls_and_segments = r.u32()?;
        predebited.physical_attempts = r.u32()?;
        let counts = r.take(8)?;
        if counts
            != [
                predebited.namenode_channels,
                predebited.datanode_attempts,
                predebited.queued_operations,
                predebited.owned_tasks,
                predebited.final_control_calls,
                predebited.final_control_attempts,
                predebited.operation as u8,
                0,
            ]
        {
            return Err(Error::Budget);
        }
        let namenode = r.rpc()?;
        let datanode = DnShare {
            segments: r.u32()?,
            attempts: r.u32()?,
            decoded_bytes: r.u64()?,
            stream_bytes: r.u64()?,
        };
        let final_control = r.rpc()?;
        let result = Self {
            correlation: *bootstrap.correlation(),
            bootstrap_digest,
            supply_nonce,
            local_deadline_ns,
            minimum_issuer_endtime,
            predebited,
            transport: TransportShares {
                namenode,
                datanode,
                final_control,
            },
            source_bytes: r.u32()?,
            capsule_bytes: r.u32()?,
            range_requests: r.u32()?,
            ipc_stream_bytes: r.u64()?,
            legacy_namenode: LegacyNnShares {
                payload: r.legacy()?,
                final_control: r.legacy()?,
            },
            layout_profile_digest: r.array()?,
        };
        if !r.finished() {
            return Err(Error::Frame);
        }
        result.validate(bootstrap, now_ns, now_seconds)?;
        Ok(result)
    }
}

#[derive(Clone, Copy)]
pub struct Mapping<'a> {
    pub advertised_host: &'a str,
    pub advertised_port: u16,
    pub service: &'a str,
    pub service_name_type: u8,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Block<'a> {
    pub pool: &'a str,
    pub id: u64,
    pub generation: u64,
    pub offset: u64,
    pub length: u64,
}
pub struct SourceSpec<'a> {
    pub realm: &'a str,
    pub client: &'a str,
    pub namenode_service: &'a str,
    pub namenode_name_type: u8,
    pub root: &'a str,
    pub path: &'a str,
    pub mappings: &'a [Mapping<'a>],
    pub file_id: u64,
    pub length: u64,
    pub modified: u64,
    pub blocks: &'a [Block<'a>],
}
impl SourceSpec<'_> {
    /// Exact encoded extent for original Host admission before allocating a
    /// source frame. This performs no allocation or semantic/source admission;
    /// `encode` still validates the complete result against its Bootstrap.
    pub fn encoded_len(&self) -> Result<usize, Error> {
        if self.mappings.len() > 64 || self.blocks.len() > MAX_BLOCKS {
            return Err(Error::Capacity);
        }
        let text = |value: &str| {
            u16::try_from(value.len()).map_err(|_| Error::Capacity)?;
            value.len().checked_add(2).ok_or(Error::Capacity)
        };
        let add = |total: usize, bytes: usize| {
            total
                .checked_add(bytes)
                .filter(|n| *n <= MAX_PRIVATE_BYTES)
                .ok_or(Error::Capacity)
        };
        let mut total = SOURCE_MAGIC.len();
        for value in [
            self.realm,
            self.client,
            self.namenode_service,
            self.root,
            self.path,
        ] {
            total = add(total, text(value)?)?;
        }
        total = add(total, 1 + 2)?;
        for mapping in self.mappings {
            total = add(total, text(mapping.advertised_host)?)?;
            total = add(total, 2)?;
            total = add(total, text(mapping.service)?)?;
            total = add(total, 1)?;
        }
        total = add(total, 3 * 8 + 2)?;
        for block in self.blocks {
            total = add(total, text(block.pool)?)?;
            total = add(total, 4 * 8)?;
        }
        Ok(total)
    }

    pub fn encode<'a>(
        &self,
        output: &'a mut [u8],
        bootstrap: &Bootstrap,
    ) -> Result<&'a [u8], Error> {
        let exact_length = self.encoded_len()?;
        if output.len() < exact_length {
            return Err(Error::Capacity);
        }
        let mut w = Writer::new(output);
        w.bytes(SOURCE_MAGIC)?;
        for value in [
            self.realm,
            self.client,
            self.namenode_service,
            self.root,
            self.path,
        ] {
            w.text(value)?;
        }
        w.bytes(&[self.namenode_name_type])?;
        w.u16(u16::try_from(self.mappings.len()).map_err(|_| Error::Capacity)?)?;
        for mapping in self.mappings {
            w.text(mapping.advertised_host)?;
            w.u16(mapping.advertised_port)?;
            w.text(mapping.service)?;
            w.bytes(&[mapping.service_name_type])?;
        }
        w.u64(self.file_id)?;
        w.u64(self.length)?;
        w.u64(self.modified)?;
        w.u16(u16::try_from(self.blocks.len()).map_err(|_| Error::Capacity)?)?;
        for block in self.blocks {
            w.text(block.pool)?;
            for value in [block.id, block.generation, block.offset, block.length] {
                w.u64(value)?;
            }
        }
        let length = w.position;
        if length != exact_length {
            return Err(Error::Frame);
        }
        Source::decode(&output[..length], bootstrap)?;
        Ok(&output[..length])
    }
}

/// Borrowed complete source. The containing paid frame stays live until every
/// user of these immutable views has finished. No fingerprint replaces equality.
pub struct Source<'a> {
    pub realm: &'a str,
    pub client: &'a str,
    pub namenode_service: &'a str,
    pub namenode_name_type: u8,
    pub root: &'a str,
    pub path: &'a str,
    mappings: [Mapping<'a>; 64],
    count: usize,
    pub file_id: u64,
    pub length: u64,
    pub modified: u64,
    block_bytes: &'a [u8],
    block_count: usize,
}
impl<'a> Source<'a> {
    pub fn decode(bytes: &'a [u8], bootstrap: &Bootstrap) -> Result<Self, Error> {
        if bytes.len() > MAX_PRIVATE_BYTES {
            return Err(Error::Capacity);
        }
        let mut r = Reader::new(bytes);
        if r.take(8)? != SOURCE_MAGIC {
            return Err(Error::Frame);
        }
        let realm = r.text(255)?;
        let client = r.text(1024)?;
        let namenode_service = r.text(1024)?;
        let root = r.text(4096)?;
        let path = r.text(4096)?;
        let namenode_name_type = r.array::<1>()?[0];
        if !(1..=3).contains(&namenode_name_type) {
            return Err(Error::Source);
        }
        let count = usize::from(r.u16()?);
        if count > 64 || count + 1 != bootstrap.endpoints().len() {
            return Err(Error::Source);
        }
        let mut mappings = [Mapping {
            advertised_host: "",
            advertised_port: 0,
            service: "",
            service_name_type: 0,
        }; 64];
        let nn = bootstrap.endpoints().next().ok_or(Error::Source)?;
        if service_binding_fingerprint(EndpointRole::NameNode, nn.address, namenode_service)
            .map_err(|_| Error::Source)?
            != nn.service_binding
        {
            return Err(Error::Source);
        }
        for (slot, endpoint) in mappings[..count]
            .iter_mut()
            .zip(bootstrap.endpoints().skip(1))
        {
            *slot = Mapping {
                advertised_host: r.text(255)?,
                advertised_port: r.u16()?,
                service: r.text(1024)?,
                service_name_type: r.array::<1>()?[0],
            };
            if slot.advertised_port == 0
                || !(1..=3).contains(&slot.service_name_type)
                || service_binding_fingerprint(
                    EndpointRole::DataNode,
                    endpoint.address,
                    slot.service,
                )
                .map_err(|_| Error::Source)?
                    != endpoint.service_binding
            {
                return Err(Error::Source);
            }
        }
        let witness_start = r.position;
        let file_id = r.u64()?;
        let length = r.u64()?;
        let modified = r.u64()?;
        let block_count = usize::from(r.u16()?);
        if file_id == 0
            || length > i64::MAX as u64
            || modified > i64::MAX as u64
            || block_count > MAX_BLOCKS
            || (length == 0) != (block_count == 0)
        {
            return Err(Error::Source);
        }
        let block_start = r.position;
        let mut offset = 0u64;
        for _ in 0..block_count {
            let block = r.block()?;
            if block.id == 0 || block.generation == 0 || block.offset != offset || block.length == 0
            {
                return Err(Error::Source);
            }
            offset = offset
                .checked_add(block.length)
                .filter(|v| *v <= length)
                .ok_or(Error::Source)?;
        }
        if offset != length || !r.finished() {
            return Err(Error::Source);
        }
        if encoded_content_fingerprint(&bytes[witness_start..])
            != bootstrap.correlation().witness_fingerprint
        {
            return Err(Error::Source);
        }
        Ok(Self {
            realm,
            client,
            namenode_service,
            namenode_name_type,
            root,
            path,
            mappings,
            count,
            file_id,
            length,
            modified,
            block_bytes: &bytes[block_start..],
            block_count,
        })
    }
    pub fn mappings(&self) -> &[Mapping<'a>] {
        &self.mappings[..self.count]
    }
    pub fn block_count(&self) -> usize {
        self.block_count
    }
    pub fn blocks(&self) -> impl Iterator<Item = Block<'a>> {
        let mut reader = Reader::new(self.block_bytes);
        (0..self.block_count)
            .map(move |_| reader.block().expect("admitted immutable complete blocks"))
    }
}

/// Shared canonical byte fingerprint; callers must independently validate the
/// complete content shape and retain all values, never substitute this digest.
pub(crate) fn encoded_content_fingerprint(bytes: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"prisena-hdfs-reader-content-v1\0");
    hash.update(bytes);
    hash.finalize().into()
}

/// Canonical complete-content fingerprint used in startup correlation. The
/// original full witness must still accompany the grant and be compared.
pub fn content_fingerprint(
    file_id: u64,
    length: u64,
    modified: u64,
    blocks: &[Block<'_>],
) -> Result<[u8; 32], Error> {
    content_fingerprint_iter(file_id, length, modified, blocks.iter().copied())
}

/// The same canonical fingerprint over a borrowed exact-size iterator, avoiding
/// a Host copy of descriptors solely to serialize an already-held witness.
pub fn content_fingerprint_iter<'a>(
    file_id: u64,
    length: u64,
    modified: u64,
    blocks: impl ExactSizeIterator<Item = Block<'a>>,
) -> Result<[u8; 32], Error> {
    let count = blocks.len();
    let mut hash = Sha256::new();
    hash.update(b"prisena-hdfs-reader-content-v1\0");
    for value in [file_id, length, modified] {
        hash.update(value.to_be_bytes());
    }
    hash.update(
        u16::try_from(count)
            .map_err(|_| Error::Capacity)?
            .to_be_bytes(),
    );
    let mut actual = 0;
    for block in blocks.take(count.saturating_add(1)) {
        actual += 1;
        hash.update(
            u16::try_from(block.pool.len())
                .map_err(|_| Error::Capacity)?
                .to_be_bytes(),
        );
        hash.update(block.pool.as_bytes());
        for value in [block.id, block.generation, block.offset, block.length] {
            hash.update(value.to_be_bytes());
        }
    }
    if actual != count {
        return Err(Error::Source);
    }
    Ok(hash.finalize().into())
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}
impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }
    fn take(&mut self, len: usize) -> Result<&'a [u8], Error> {
        let end = self.position.checked_add(len).ok_or(Error::Frame)?;
        let bytes = self.bytes.get(self.position..end).ok_or(Error::Frame)?;
        self.position = end;
        Ok(bytes)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        self.take(N)?.try_into().map_err(|_| Error::Frame)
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
    fn text(&mut self, cap: usize) -> Result<&'a str, Error> {
        let len = usize::from(self.u16()?);
        if len == 0 || len > cap {
            return Err(Error::Source);
        }
        let s = std::str::from_utf8(self.take(len)?).map_err(|_| Error::Source)?;
        if s.chars().any(char::is_control) {
            return Err(Error::Source);
        }
        Ok(s)
    }
    fn rpc(&mut self) -> Result<RpcShare, Error> {
        Ok(RpcShare {
            calls: self.u32()?,
            attempts: self.u32()?,
            stream_bytes: self.u64()?,
        })
    }
    fn legacy(&mut self) -> Result<LegacyNnShare, Error> {
        Ok(LegacyNnShare {
            connections: self.u32()?,
            calls: self.u32()?,
            stream_bytes: self.u64()?,
            logical_bytes: self.u64()?,
        })
    }
    fn block(&mut self) -> Result<Block<'a>, Error> {
        Ok(Block {
            pool: self.text(4096)?,
            id: self.u64()?,
            generation: self.u64()?,
            offset: self.u64()?,
            length: self.u64()?,
        })
    }
    fn finished(&self) -> bool {
        self.position == self.bytes.len()
    }
}
struct Writer<'a> {
    bytes: &'a mut [u8],
    position: usize,
}
impl<'a> Writer<'a> {
    fn new(bytes: &'a mut [u8]) -> Self {
        Self { bytes, position: 0 }
    }
    fn bytes(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let end = self
            .position
            .checked_add(bytes.len())
            .ok_or(Error::Capacity)?;
        self.bytes
            .get_mut(self.position..end)
            .ok_or(Error::Capacity)?
            .copy_from_slice(bytes);
        self.position = end;
        Ok(())
    }
    fn u16(&mut self, v: u16) -> Result<(), Error> {
        self.bytes(&v.to_be_bytes())
    }
    fn u32(&mut self, v: u32) -> Result<(), Error> {
        self.bytes(&v.to_be_bytes())
    }
    fn u64(&mut self, v: u64) -> Result<(), Error> {
        self.bytes(&v.to_be_bytes())
    }
    fn text(&mut self, v: &str) -> Result<(), Error> {
        self.u16(u16::try_from(v.len()).map_err(|_| Error::Capacity)?)?;
        self.bytes(v.as_bytes())
    }
    fn rpc(&mut self, v: RpcShare) -> Result<(), Error> {
        self.u32(v.calls)?;
        self.u32(v.attempts)?;
        self.u64(v.stream_bytes)
    }
    fn legacy(&mut self, v: LegacyNnShare) -> Result<(), Error> {
        self.u32(v.connections)?;
        self.u32(v.calls)?;
        self.u64(v.stream_bytes)?;
        self.u64(v.logical_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hdfs_reader::{BootstrapSpec, Endpoint, Operation};
    fn specimen() -> (Bootstrap, Grant) {
        let correlation = Correlation {
            launch_nonce: [1; 32],
            reader_epoch: [2; 32],
            format_worker_epoch: [3; 32],
            format_worker_readiness: [4; 32],
            job: [5; 32],
            connection: [6; 32],
            binding: [7; 32],
            source: [8; 32],
            source_readiness: [9; 32],
            witness_fingerprint: content_fingerprint(42, 0, 7, &[]).unwrap(),
            credential_generation: [11; 32],
            funding_partition: [12; 32],
            connection_revision: 1,
        };
        let budget = Budget {
            operation: Operation::Open,
            live_bytes: 128 * 1024 * 1024,
            kerberos_bytes: 16 * 1024 * 1024,
            decoded_dn_bytes: 4 * 1024 * 1024,
            socket_stream_bytes: 12 * 1024 * 1024,
            final_control_stream_bytes: 4 * 1024 * 1024,
            ipc_live_bytes: 8 * 1024 * 1024,
            logical_calls_and_segments: 3,
            physical_attempts: 9,
            namenode_channels: 1,
            datanode_attempts: 2,
            queued_operations: 8,
            owned_tasks: 16,
            final_control_calls: 1,
            final_control_attempts: 3,
        };
        let address = ([127, 0, 0, 1], 8020).into();
        let endpoint = Endpoint {
            role: EndpointRole::NameNode,
            ordinal: 0,
            address,
            service_binding: service_binding_fingerprint(
                EndpointRole::NameNode,
                address,
                "nn/fixture.test@PRISENA.TEST",
            )
            .unwrap(),
        };
        let mut bytes = [0; 4096];
        let spec = BootstrapSpec {
            correlation,
            operation_deadline_ns: 60_000_000_001,
            generation_deadline_ns: 90_000_000_000,
            budget,
            endpoints: &[endpoint],
        };
        let bootstrap = Bootstrap::decode(spec.encode(&mut bytes).unwrap(), 1).unwrap();
        let grant = Grant {
            correlation,
            bootstrap_digest: bootstrap.digest(),
            supply_nonce: [13; 32],
            local_deadline_ns: 60_000_000_001,
            minimum_issuer_endtime: 200,
            predebited: budget,
            transport: TransportShares {
                namenode: RpcShare {
                    calls: 1,
                    attempts: 3,
                    stream_bytes: 4 * 1024 * 1024,
                },
                datanode: DnShare {
                    segments: 1,
                    attempts: 3,
                    decoded_bytes: 4 * 1024 * 1024,
                    stream_bytes: 4 * 1024 * 1024,
                },
                final_control: RpcShare {
                    calls: 1,
                    attempts: 3,
                    stream_bytes: 4 * 1024 * 1024,
                },
            },
            source_bytes: 200,
            capsule_bytes: 2000,
            range_requests: 8,
            ipc_stream_bytes: 32 * 1024 * 1024,
            legacy_namenode: LegacyNnShares {
                payload: LegacyNnShare {
                    connections: 3,
                    calls: 3,
                    stream_bytes: 4 * 1024 * 1024,
                    logical_bytes: 24 * 1024 * 1024,
                },
                final_control: LegacyNnShare {
                    connections: 3,
                    calls: 3,
                    stream_bytes: 4 * 1024 * 1024,
                    logical_bytes: 24 * 1024 * 1024,
                },
            },
            layout_profile_digest: [14; 32],
        };
        (bootstrap, grant)
    }
    #[test]
    fn hd12_private_grant_round_trips_exact_original_predebit() {
        let (bootstrap, grant) = specimen();
        let mut bytes = [0; GRANT_BYTES];
        grant.encode(&mut bytes, &bootstrap, 1, 100).unwrap();
        assert_eq!(Grant::decode(&bytes, &bootstrap, 1, 100), Ok(grant));
        for offset in [
            32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 420, 452,
        ] {
            let mut changed = bytes;
            changed[offset] ^= 1;
            assert!(
                Grant::decode(&changed, &bootstrap, 1, 100).is_err(),
                "offset {offset}"
            );
        }
    }
    #[test]
    fn hd12_private_grant_rejects_budget_reset_and_joint_frame_overflow() {
        let (bootstrap, mut grant) = specimen();
        grant.predebited.live_bytes -= 1;
        assert_eq!(grant.validate(&bootstrap, 1, 100), Err(Error::Budget));
        grant.predebited = bootstrap.budget();
        grant.transport.namenode.stream_bytes += 1;
        assert_eq!(grant.validate(&bootstrap, 1, 100), Err(Error::Budget));
        grant.transport.namenode.stream_bytes -= 1;
        grant.source_bytes = MAX_PRIVATE_BYTES as u32;
        assert_eq!(grant.validate(&bootstrap, 1, 100), Err(Error::Capacity));
        grant.source_bytes = 200;
        grant.local_deadline_ns += 1;
        assert_eq!(grant.validate(&bootstrap, 1, 100), Err(Error::Deadline));
    }
    #[test]
    fn hd12_complete_source_refuses_changed_or_trailing_content() {
        let (bootstrap, _) = specimen();
        let spec = SourceSpec {
            realm: "PRISENA.TEST",
            client: "alice@PRISENA.TEST",
            namenode_service: "nn/fixture.test@PRISENA.TEST",
            namenode_name_type: 1,
            root: "/data",
            path: "/data/file.parquet",
            mappings: &[],
            file_id: 42,
            length: 0,
            modified: 7,
            blocks: &[],
        };
        let mut bytes = [0; 4096];
        let quoted = spec.encoded_len().unwrap();
        assert_eq!(
            spec.encode(&mut bytes[..quoted - 1], &bootstrap),
            Err(Error::Capacity)
        );
        let len = spec.encode(&mut bytes, &bootstrap).unwrap().len();
        assert_eq!(len, quoted);
        let source = Source::decode(&bytes[..len], &bootstrap).unwrap();
        assert_eq!(source.block_count(), 0);
        assert!(Source::decode(&bytes[..len + 1], &bootstrap).is_err());
        bytes[len - 3] ^= 1;
        assert!(Source::decode(&bytes[..len], &bootstrap).is_err());
    }
}

/// Host-only terminal observation. It is not a final receipt, source authority,
/// process-reap proof or permission to refund an original assignment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum ReaderOutcome {
    Done = 1,
    Failed = 2,
    Closed = 3,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ReaderCounters {
    pub legacy_nn_connections_assigned: u64,
    pub legacy_nn_calls_assigned: u64,
    pub legacy_nn_stream_assigned: u64,
    pub legacy_nn_logical_assigned: u64,
    pub legacy_nn_logical_admitted: u64,
    pub nn_calls_admitted: u64,
    pub nn_logical_delivered: u64,
    pub nn_stream_sent: u64,
    pub nn_stream_received: u64,
    pub matching_nn_calls_assigned: u64,
    pub matching_nn_attempts_assigned: u64,
    pub matching_nn_stream_assigned: u64,
    pub matching_dn_segments_assigned: u64,
    pub matching_dn_attempts_assigned: u64,
    pub matching_dn_decoded_assigned: u64,
    pub matching_dn_stream_assigned: u64,
    pub dn_attempts_admitted: u64,
    pub dn_decoded_admitted: u64,
    pub dn_validated: u64,
    pub dn_quarantine: u64,
    pub dn_stream_sent: u64,
    pub dn_stream_received: u64,
    pub ipc_admitted: u64,
    pub ipc_sent_before_report: u64,
    pub ipc_received: u64,
}
impl ReaderCounters {
    fn values(self) -> [u64; 25] {
        [
            self.legacy_nn_connections_assigned,
            self.legacy_nn_calls_assigned,
            self.legacy_nn_stream_assigned,
            self.legacy_nn_logical_assigned,
            self.legacy_nn_logical_admitted,
            self.nn_calls_admitted,
            self.nn_logical_delivered,
            self.nn_stream_sent,
            self.nn_stream_received,
            self.matching_nn_calls_assigned,
            self.matching_nn_attempts_assigned,
            self.matching_nn_stream_assigned,
            self.matching_dn_segments_assigned,
            self.matching_dn_attempts_assigned,
            self.matching_dn_decoded_assigned,
            self.matching_dn_stream_assigned,
            self.dn_attempts_admitted,
            self.dn_decoded_admitted,
            self.dn_validated,
            self.dn_quarantine,
            self.dn_stream_sent,
            self.dn_stream_received,
            self.ipc_admitted,
            self.ipc_sent_before_report,
            self.ipc_received,
        ]
    }
    fn validate(self, grant: Grant) -> Result<(), Error> {
        grant.predebited.validate().map_err(|_| Error::Budget)?;
        grant.transport.validate(grant.predebited)?;
        grant.legacy_namenode.validate()?;
        let legacy = grant.legacy_namenode;
        let matching = grant.transport;
        let nn_stream = self
            .nn_stream_sent
            .checked_add(self.nn_stream_received)
            .ok_or(Error::Budget)?;
        let dn_stream = self
            .dn_stream_sent
            .checked_add(self.dn_stream_received)
            .ok_or(Error::Budget)?;
        if self.legacy_nn_connections_assigned
            > u64::from(legacy.payload.connections) + u64::from(legacy.final_control.connections)
            || self.legacy_nn_calls_assigned
                > u64::from(legacy.payload.calls) + u64::from(legacy.final_control.calls)
            || self.legacy_nn_stream_assigned
                > legacy
                    .payload
                    .stream_bytes
                    .checked_add(legacy.final_control.stream_bytes)
                    .ok_or(Error::Budget)?
            || self.legacy_nn_logical_assigned
                > legacy
                    .payload
                    .logical_bytes
                    .checked_add(legacy.final_control.logical_bytes)
                    .ok_or(Error::Budget)?
            || self.legacy_nn_logical_admitted > self.legacy_nn_logical_assigned
            || self.nn_logical_delivered > self.legacy_nn_logical_admitted
            || self.nn_calls_admitted > self.legacy_nn_calls_assigned
            || self.matching_nn_calls_assigned
                > u64::from(matching.namenode.calls) + u64::from(matching.final_control.calls)
            || self.matching_nn_attempts_assigned
                > u64::from(matching.namenode.attempts) + u64::from(matching.final_control.attempts)
            || self.matching_nn_stream_assigned
                > matching
                    .namenode
                    .stream_bytes
                    .checked_add(matching.final_control.stream_bytes)
                    .ok_or(Error::Budget)?
            || nn_stream > self.legacy_nn_stream_assigned
            || nn_stream > self.matching_nn_stream_assigned
            || self.matching_dn_segments_assigned > u64::from(matching.datanode.segments)
            || self.matching_dn_attempts_assigned > u64::from(matching.datanode.attempts)
            || self.matching_dn_decoded_assigned > matching.datanode.decoded_bytes
            || self.matching_dn_stream_assigned > matching.datanode.stream_bytes
            || self.dn_attempts_admitted > self.matching_dn_attempts_assigned
            || self.dn_decoded_admitted > self.matching_dn_decoded_assigned
            || self.dn_validated > self.dn_decoded_admitted
            || self.dn_quarantine > self.dn_validated
            || dn_stream > self.matching_dn_stream_assigned
            || nn_stream
                .checked_add(dn_stream)
                .is_none_or(|n| n > grant.predebited.socket_stream_bytes)
            || self.ipc_admitted > grant.ipc_stream_bytes
            || self
                .ipc_sent_before_report
                .checked_add(self.ipc_received)
                .and_then(|n| n.checked_add(READER_REPORT_BYTES as u64))
                .is_none_or(|n| n > self.ipc_admitted)
        {
            return Err(Error::Budget);
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReaderReport {
    pub outcome: ReaderOutcome,
    pub failure: Option<super::reader_range::Failure>,
    pub counters: ReaderCounters,
}
impl ReaderReport {
    fn validate(self, grant: Grant) -> Result<(), Error> {
        if (self.outcome == ReaderOutcome::Failed) != self.failure.is_some() {
            return Err(Error::Source);
        }
        self.counters.validate(grant)
    }
    /// Source/credential/work owners must already be retired. The Host still
    /// independently requires current original authority and actual exit/reap.
    pub fn encode(self, output: &mut [u8; READER_REPORT_BYTES], grant: Grant) -> Result<(), Error> {
        self.validate(grant)?;
        let mut w = Writer::new(output);
        w.u32((READER_REPORT_BYTES - 4) as u32)?;
        w.bytes(b"PRHDFSD1")?;
        w.u16(1)?;
        w.u16(0)?;
        w.bytes(crate::BUILD_ID.as_bytes())?;
        for member in super::reader_range::correlation_members(&grant.correlation) {
            w.bytes(member)?;
        }
        w.u64(grant.correlation.connection_revision)?;
        w.bytes(&grant.bootstrap_digest)?;
        w.bytes(&grant.supply_nonce)?;
        w.bytes(&[self.outcome as u8])?;
        w.u16(self.failure.map_or(0, |f| f as u16))?;
        w.bytes(&[0; 5])?;
        w.u64(grant.local_deadline_ns)?;
        for value in self.counters.values() {
            w.u64(value)?;
        }
        if w.position != READER_REPORT_BYTES {
            return Err(Error::Frame);
        }
        Ok(())
    }
    pub fn decode(
        input: &[u8; READER_REPORT_BYTES],
        grant: Grant,
        now_ns: u64,
    ) -> Result<Self, Error> {
        let mut r = Reader::new(input);
        if r.u32()? as usize != READER_REPORT_BYTES - 4
            || r.take(8)? != b"PRHDFSD1"
            || r.u16()? != 1
            || r.u16()? != 0
            || r.take(16)? != crate::BUILD_ID.as_bytes()
        {
            return Err(Error::Frame);
        }
        for member in super::reader_range::correlation_members(&grant.correlation) {
            if r.take(32)? != member {
                return Err(Error::Correlation);
            }
        }
        if r.u64()? != grant.correlation.connection_revision
            || r.take(32)? != grant.bootstrap_digest
            || r.take(32)? != grant.supply_nonce
        {
            return Err(Error::Correlation);
        }
        let outcome = match r.array::<1>()?[0] {
            1 => ReaderOutcome::Done,
            2 => ReaderOutcome::Failed,
            3 => ReaderOutcome::Closed,
            _ => return Err(Error::Frame),
        };
        let failure = super::reader_range::Failure::decode(r.u16()?).map_err(|_| Error::Frame)?;
        if r.take(5)? != [0; 5] {
            return Err(Error::Frame);
        }
        if r.u64()? != grant.local_deadline_ns || now_ns == 0 || now_ns >= grant.local_deadline_ns {
            return Err(Error::Deadline);
        }
        let counters = ReaderCounters {
            legacy_nn_connections_assigned: r.u64()?,
            legacy_nn_calls_assigned: r.u64()?,
            legacy_nn_stream_assigned: r.u64()?,
            legacy_nn_logical_assigned: r.u64()?,
            legacy_nn_logical_admitted: r.u64()?,
            nn_calls_admitted: r.u64()?,
            nn_logical_delivered: r.u64()?,
            nn_stream_sent: r.u64()?,
            nn_stream_received: r.u64()?,
            matching_nn_calls_assigned: r.u64()?,
            matching_nn_attempts_assigned: r.u64()?,
            matching_nn_stream_assigned: r.u64()?,
            matching_dn_segments_assigned: r.u64()?,
            matching_dn_attempts_assigned: r.u64()?,
            matching_dn_decoded_assigned: r.u64()?,
            matching_dn_stream_assigned: r.u64()?,
            dn_attempts_admitted: r.u64()?,
            dn_decoded_admitted: r.u64()?,
            dn_validated: r.u64()?,
            dn_quarantine: r.u64()?,
            dn_stream_sent: r.u64()?,
            dn_stream_received: r.u64()?,
            ipc_admitted: r.u64()?,
            ipc_sent_before_report: r.u64()?,
            ipc_received: r.u64()?,
        };
        if !r.finished() {
            return Err(Error::Frame);
        }
        let result = Self {
            outcome,
            failure,
            counters,
        };
        result.validate(grant)?;
        Ok(result)
    }
}

/// Descriptive measured Layout, never allocator or funding authority.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MeasuredLayout {
    pub bytes: u64,
    pub alignment: u64,
}
impl MeasuredLayout {
    pub fn measured(layout: std::alloc::Layout) -> Result<Self, Error> {
        Ok(Self {
            bytes: u64::try_from(layout.size()).map_err(|_| Error::Capacity)?,
            alignment: u64::try_from(layout.align()).map_err(|_| Error::Capacity)?,
        })
    }
    pub fn layout(self) -> Result<std::alloc::Layout, Error> {
        if self.bytes == 0 {
            return Err(Error::Capacity);
        }
        std::alloc::Layout::from_size_align(
            usize::try_from(self.bytes).map_err(|_| Error::Capacity)?,
            usize::try_from(self.alignment).map_err(|_| Error::Capacity)?,
        )
        .map_err(|_| Error::Capacity)
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReaderLayouts {
    pub payment: MeasuredLayout,
    pub nn_funding: MeasuredLayout,
    pub located_reply: MeasuredLayout,
    pub partition: MeasuredLayout,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinalReservation {
    pub bytes: u64,
    pub kerberos_bytes: u64,
}
impl ReaderLayouts {
    /// Host and Reader use the SAME selected NN quote API and observation bound.
    /// NN inputs must come from that API using `located_reply.layout()`, not
    /// caller-controlled budget values. This arithmetic grants no extra balance.
    pub fn final_reservation(
        self,
        nn_bytes: usize,
        nn_kerberos_bytes: usize,
        nn_payments: usize,
        observation_bytes: usize,
    ) -> Result<FinalReservation, Error> {
        for value in [
            self.payment,
            self.nn_funding,
            self.located_reply,
            self.partition,
        ] {
            value.layout()?;
        }
        let payment = usize::try_from(self.payment.bytes).map_err(|_| Error::Capacity)?;
        let funding = usize::try_from(self.nn_funding.bytes).map_err(|_| Error::Capacity)?;
        let bytes = nn_bytes
            .checked_add(observation_bytes)
            .and_then(|n| n.checked_add(nn_payments.checked_add(10)?.checked_mul(payment)?))
            .and_then(|n| n.checked_add(funding))
            .and_then(|n| n.checked_add(payment))
            .ok_or(Error::Capacity)?;
        let kerberos = nn_kerberos_bytes
            .checked_add(funding)
            .ok_or(Error::Capacity)?;
        Ok(FinalReservation {
            bytes: u64::try_from(bytes).map_err(|_| Error::Capacity)?,
            kerberos_bytes: u64::try_from(kerberos).map_err(|_| Error::Capacity)?,
        })
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReaderLayoutProfile {
    pub layouts: ReaderLayouts,
    pub final_reservation: FinalReservation,
}
impl ReaderLayoutProfile {
    fn validate(self, bootstrap: &Bootstrap) -> Result<(), Error> {
        for value in [
            self.layouts.payment,
            self.layouts.nn_funding,
            self.layouts.located_reply,
            self.layouts.partition,
        ] {
            value.layout()?;
        }
        if self.final_reservation.bytes == 0
            || self.final_reservation.kerberos_bytes == 0
            || self.final_reservation.bytes > bootstrap.budget().live_bytes
            || self.final_reservation.kerberos_bytes > bootstrap.budget().kerberos_bytes
            || self.final_reservation.kerberos_bytes > self.final_reservation.bytes
        {
            return Err(Error::Budget);
        }
        Ok(())
    }
    pub fn encode(
        self,
        output: &mut [u8; LAYOUT_PROFILE_BYTES],
        bootstrap: &Bootstrap,
        start_nonce: [u8; 32],
    ) -> Result<(), Error> {
        self.validate(bootstrap)?;
        if start_nonce == [0; 32] {
            return Err(Error::Correlation);
        }
        let mut w = Writer::new(output);
        w.u32((LAYOUT_PROFILE_BYTES - 4) as u32)?;
        w.bytes(b"PRHDFSL1")?;
        w.u16(1)?;
        w.u16(0)?;
        w.bytes(crate::BUILD_ID.as_bytes())?;
        for member in super::reader_range::correlation_members(bootstrap.correlation()) {
            w.bytes(member)?;
        }
        w.u64(bootstrap.correlation().connection_revision)?;
        w.bytes(&bootstrap.digest())?;
        w.bytes(&start_nonce)?;
        for layout in [
            self.layouts.payment,
            self.layouts.nn_funding,
            self.layouts.located_reply,
            self.layouts.partition,
        ] {
            w.u64(layout.bytes)?;
            w.u64(layout.alignment)?;
        }
        w.u64(self.final_reservation.bytes)?;
        w.u64(self.final_reservation.kerberos_bytes)?;
        if w.position != LAYOUT_PROFILE_BYTES {
            return Err(Error::Frame);
        }
        Ok(())
    }
    /// Decode only on the original authenticated Reader control FD. The Host
    /// must independently recompute/compare the final reservation using the
    /// selected NN/observation source, then fit it inside its original predebit.
    pub fn decode(
        input: &[u8; LAYOUT_PROFILE_BYTES],
        bootstrap: &Bootstrap,
        start_nonce: [u8; 32],
        now_ns: u64,
    ) -> Result<Self, Error> {
        if now_ns == 0
            || now_ns
                >= bootstrap
                    .operation_deadline_ns()
                    .min(bootstrap.generation_deadline_ns())
        {
            return Err(Error::Deadline);
        }
        let mut r = Reader::new(input);
        if r.u32()? as usize != LAYOUT_PROFILE_BYTES - 4
            || r.take(8)? != b"PRHDFSL1"
            || r.u16()? != 1
            || r.u16()? != 0
            || r.take(16)? != crate::BUILD_ID.as_bytes()
        {
            return Err(Error::Frame);
        }
        for member in super::reader_range::correlation_members(bootstrap.correlation()) {
            if r.take(32)? != member {
                return Err(Error::Correlation);
            }
        }
        if r.u64()? != bootstrap.correlation().connection_revision
            || r.take(32)? != bootstrap.digest()
            || r.take(32)? != start_nonce
            || start_nonce == [0; 32]
        {
            return Err(Error::Correlation);
        }
        let mut layout = || -> Result<MeasuredLayout, Error> {
            Ok(MeasuredLayout {
                bytes: r.u64()?,
                alignment: r.u64()?,
            })
        };
        let layouts = ReaderLayouts {
            payment: layout()?,
            nn_funding: layout()?,
            located_reply: layout()?,
            partition: layout()?,
        };
        let result = Self {
            layouts,
            final_reservation: FinalReservation {
                bytes: r.u64()?,
                kerberos_bytes: r.u64()?,
            },
        };
        if !r.finished() {
            return Err(Error::Frame);
        }
        result.validate(bootstrap)?;
        Ok(result)
    }
    pub fn digest(frame: &[u8; LAYOUT_PROFILE_BYTES]) -> [u8; 32] {
        Sha256::digest(frame).into()
    }
    pub fn verify_recomputed(self, recomputed: FinalReservation) -> Result<(), Error> {
        if recomputed == self.final_reservation {
            Ok(())
        } else {
            Err(Error::Budget)
        }
    }
}
