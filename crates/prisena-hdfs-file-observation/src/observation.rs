use crate::storage::Extent;
use crate::wire::{self, BlockAccessView, BlockShapeSlot, ClosedFileShape, LocatedFileShape};
use crate::{
    Control, Failure, Funding, LogicalLength, ObservationRequest, ResourceKind, Result, Spending,
    Storage,
};
use core::mem::size_of;
use prisena_hdfs_contract::{DataNodeMapping, HdfsConnectionConfigV1, HostKind};
use std::net::IpAddr;
use zeroize::Zeroize;

#[derive(Clone, Copy)]
struct Span {
    start: u32,
    length: u32,
}
impl Span {
    const EMPTY: Self = Self {
        start: 0,
        length: 0,
    };
    fn bytes(self, arena: &[u8]) -> &[u8] {
        // Private spans are created only after all complete extents were checked.
        &arena[self.start as usize..self.start as usize + self.length as usize]
    }
    fn text(self, arena: &[u8]) -> &str {
        std::str::from_utf8(self.bytes(arena)).expect("admitted immutable UTF-8 span")
    }
}
#[derive(Clone, Copy)]
struct ContentSlot {
    pool: Span,
    id: u64,
    stamp: u64,
    offset: u64,
    length: u64,
}
impl ContentSlot {
    const EMPTY: Self = Self {
        pool: Span::EMPTY,
        id: 0,
        stamp: 0,
        offset: 0,
        length: 0,
    };
}
#[derive(Clone, Copy)]
struct AccessSlot {
    identifier: Span,
    password: Span,
    service: Span,
    replica_start: u32,
    replica_count: u8,
}
impl AccessSlot {
    const EMPTY: Self = Self {
        identifier: Span::EMPTY,
        password: Span::EMPTY,
        service: Span::EMPTY,
        replica_start: 0,
        replica_count: 0,
    };
}
#[derive(Clone, Copy)]
struct ReplicaSlot {
    ip: Span,
    host: Span,
    uuid: Span,
    storage_id: Option<Span>,
    port: u16,
    storage_type: Option<u8>,
    cached: bool,
    mapping: u8,
}
impl ReplicaSlot {
    const EMPTY: Self = Self {
        ip: Span::EMPTY,
        host: Span::EMPTY,
        uuid: Span::EMPTY,
        storage_id: None,
        port: 0,
        storage_type: None,
        cached: false,
        mapping: 0,
    };
}

/// Complete selected non-secret content. No tokens, locations, storage identity,
/// owner, atime or replication participate in the content equality relation.
/// This type is not a native authorized source, snapshot or content digest.
/// It owns independent paid storage and does not borrow the response or scratch.
pub struct ContentWitness<F: Funding> {
    blocks: F::Buffer<ContentSlot>,
    pools: F::Buffer<u8>,
    file_id: u64,
    length: u64,
    modified: u64,
    // Drop payment only after every owned storage field has actually retired.
    _owner: F::Permit,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BlockContent<'a> {
    pub pool_id: &'a str,
    pub block_id: u64,
    pub generation_stamp: u64,
    pub offset: u64,
    pub length: u64,
}
impl<F: Funding> ContentWitness<F> {
    pub fn file_id(&self) -> u64 {
        self.file_id
    }
    pub fn length(&self) -> u64 {
        self.length
    }
    pub fn modification_time(&self) -> u64 {
        self.modified
    }
    pub fn block_count(&self) -> usize {
        self.blocks.values().len()
    }
    pub fn block(&self, ordinal: usize) -> Option<BlockContent<'_>> {
        let slot = self.blocks.values().get(ordinal)?;
        Some(BlockContent {
            pool_id: slot.pool.text(self.pools.values()),
            block_id: slot.id,
            generation_stamp: slot.stamp,
            offset: slot.offset,
            length: slot.length,
        })
    }
    /// Pure equality of the complete immutable content vector. It never changes
    /// the baseline and deliberately cannot compare source/path/Job authority.
    pub fn same_content<G: Funding>(&self, fresh: &ContentWitness<G>) -> bool {
        self.file_id == fresh.file_id
            && self.length == fresh.length
            && self.modified == fresh.modified
            && self.block_count() == fresh.block_count()
            && (0..self.block_count()).all(|i| self.block(i) == fresh.block(i))
    }
}

struct PrivateBytes<B: Storage<u8>>(B);
impl<B: Storage<u8>> Drop for PrivateBytes<B> {
    fn drop(&mut self) {
        // The native buffer's original payment remains held during zeroization
        // and actual free. This is no promise to erase external/raw/kernel copies.
        self.0.values_mut().zeroize();
    }
}

/// Fresh private access metadata for precisely this response/configuration.
/// It is not serializable/Debug/Clone and cannot replace retained content.
/// Configuration ownership/payment and source/Job/Generation association remain
/// external. The borrowed immutable config prevents a detached ordinal lookup.
pub struct PrivateAccess<'config, F: Funding> {
    blocks: F::Buffer<AccessSlot>,
    replicas: F::Buffer<ReplicaSlot>,
    bytes: PrivateBytes<F::Buffer<u8>>,
    config: &'config HdfsConnectionConfigV1,
    mappings: u64,
    _owner: F::Permit,
}
impl<F: Funding> PrivateAccess<'_, F> {
    pub fn block_count(&self) -> usize {
        self.blocks.values().len()
    }
    pub fn block(&self, ordinal: usize) -> Option<BlockAccess<'_>> {
        let slot = self.blocks.values().get(ordinal)?;
        let start = slot.replica_start as usize;
        let end = start + slot.replica_count as usize;
        Some(BlockAccess {
            slot,
            replicas: &self.replicas.values()[start..end],
            bytes: self.bytes.0.values(),
            config: self.config,
        })
    }
    /// Only the actually retained main-vector mapping set; no DNS or numeric
    /// connect authority is derived. The redundant tail is checked separately.
    pub fn configured_mappings(&self) -> impl Iterator<Item = (usize, &DataNodeMapping)> {
        self.config
            .datanode_mappings()
            .iter()
            .enumerate()
            .filter(|(i, _)| self.mappings & (1u64 << i) != 0)
    }
}
pub struct BlockAccess<'a> {
    slot: &'a AccessSlot,
    replicas: &'a [ReplicaSlot],
    bytes: &'a [u8],
    config: &'a HdfsConnectionConfigV1,
}
impl BlockAccess<'_> {
    pub fn token(&self) -> Token<'_> {
        Token {
            slot: self.slot,
            bytes: self.bytes,
        }
    }
    pub fn replica_count(&self) -> usize {
        self.replicas.len()
    }
    pub fn replica(&self, ordinal: usize) -> Option<Replica<'_>> {
        let slot = self.replicas.get(ordinal)?;
        Some(Replica {
            slot,
            bytes: self.bytes,
            config: self.config,
        })
    }
}
pub struct Token<'a> {
    slot: &'a AccessSlot,
    bytes: &'a [u8],
}
impl Token<'_> {
    pub fn identifier(&self) -> &[u8] {
        self.slot.identifier.bytes(self.bytes)
    }
    pub fn password(&self) -> &[u8] {
        self.slot.password.bytes(self.bytes)
    }
    pub fn kind(&self) -> &'static str {
        "HDFS_BLOCK_TOKEN"
    }
    pub fn service(&self) -> &str {
        self.slot.service.text(self.bytes)
    }
}
pub struct Replica<'a> {
    slot: &'a ReplicaSlot,
    bytes: &'a [u8],
    config: &'a HdfsConnectionConfigV1,
}
impl Replica<'_> {
    pub fn advertised_ip(&self) -> &str {
        self.slot.ip.text(self.bytes)
    }
    pub fn advertised_host(&self) -> &str {
        self.slot.host.text(self.bytes)
    }
    pub fn uuid(&self) -> &str {
        self.slot.uuid.text(self.bytes)
    }
    pub fn advertised_transfer_port(&self) -> u16 {
        self.slot.port
    }
    pub fn storage_id(&self) -> Option<&str> {
        self.slot.storage_id.map(|s| s.text(self.bytes))
    }
    pub fn storage_type(&self) -> Option<u8> {
        self.slot.storage_type
    }
    pub fn cached(&self) -> bool {
        self.slot.cached
    }
    pub fn configured_mapping(&self) -> &DataNodeMapping {
        &self.config.datanode_mappings()[self.slot.mapping as usize]
    }
    pub fn configured_mapping_ordinal(&self) -> usize {
        self.slot.mapping as usize
    }
}

pub enum LocatedObservation<'config, F: Funding> {
    /// A successful, correlated RPC's absent fs. Only the still-live original
    /// source owner may classify it as source loss rather than initial absence.
    Absent,
    Closed(ClosedObservation<'config, F>),
}
pub struct ClosedObservation<'config, F: Funding> {
    content: ContentWitness<F>,
    access: PrivateAccess<'config, F>,
}
impl<'config, F: Funding> ClosedObservation<'config, F> {
    pub fn content(&self) -> &ContentWitness<F> {
        &self.content
    }
    pub fn private_access(&self) -> &PrivateAccess<'config, F> {
        &self.access
    }
    /// Retained original content remains valid after private access is dropped.
    pub fn into_parts(self) -> (ContentWitness<F>, PrivateAccess<'config, F>) {
        (self.content, self.access)
    }
}

struct Scratch<F: Funding> {
    blocks: F::Buffer<BlockShapeSlot>,
    order: F::Buffer<u16>,
    _owner: F::Permit,
}
struct CopyPlan {
    blocks: usize,
    replicas: usize,
    pools: usize,
    private_bytes: usize,
    mappings: u64,
}

/// Observe exactly one complete, success-status getLocatedFileInfo response.
/// `length` must have been checked before transport allocation/reassembly; the
/// original immutable logical wire and GSS/raw buffers retain their own payment.
/// No second metadata RPC, decoder allocation, token refresh or network occurs.
pub fn observe<'config, F: Funding, C: Control>(
    request: &ObservationRequest<'_>,
    length: LogicalLength,
    logical: &[u8],
    config: &'config HdfsConnectionConfigV1,
    funding: &F,
    control: &C,
) -> Result<LocatedObservation<'config, F>> {
    control.checkpoint()?;
    funding.record(Spending::ObservationAdmitted {
        logical_bytes: logical.len(),
    });
    let checked = wire::preflight_get_located_file_info(length, logical, request.call_id())
        .map_err(wire_failure)?;
    wire::selected_correlation(&checked, request.client_id()).map_err(wire_failure)?;
    let stats = checked.stats();
    funding.record(Spending::WirePreflightCompleted {
        fields: stats.fields,
        wire_blocks: stats.blocks,
    });
    control.checkpoint()?;
    if checked.file_status_wire().is_none() {
        return Ok(LocatedObservation::Absent);
    }
    let requirements = wire::closed_shape_scratch(&checked).map_err(shape_failure)?;
    let mut extent = Extent::new();
    let scratch_owner = extent.owner(funding, ResourceKind::Scratch, size_of::<Scratch<F>>())?;
    let mut scratch = Scratch::<F> {
        blocks: extent.allocate(
            funding,
            ResourceKind::Scratch,
            requirements.block_slots,
            BlockShapeSlot::EMPTY,
        )?,
        order: extent.allocate(
            funding,
            ResourceKind::Scratch,
            requirements.duplicate_order_slots,
            0u16,
        )?,
        _owner: scratch_owner,
    };
    let shape = wire::observe_closed_file(
        checked,
        scratch.blocks.values_mut(),
        scratch.order.values_mut(),
    )
    .map_err(shape_failure)?;
    let LocatedFileShape::Closed(shape) = shape else {
        return Err(Failure::Shape);
    };
    control.checkpoint()?;
    let plan = plan_copy(&shape, config, funding, control)?;
    // Check all requested owning layouts together before asking for any of them.
    let requested = plan
        .blocks
        .checked_mul(size_of::<ContentSlot>() + size_of::<AccessSlot>())
        .and_then(|n| n.checked_add(plan.replicas.checked_mul(size_of::<ReplicaSlot>())?))
        .and_then(|n| n.checked_add(plan.pools))
        .and_then(|n| n.checked_add(plan.private_bytes))
        .and_then(|n| n.checked_add(size_of::<ContentWitness<F>>()))
        .and_then(|n| n.checked_add(size_of::<PrivateAccess<'_, F>>()))
        .ok_or(Failure::Limit)?;
    let _ = extent.claim::<u8>(ResourceKind::Content, requested, false)?;
    let content_owner = extent.owner(
        funding,
        ResourceKind::Content,
        size_of::<ContentWitness<F>>(),
    )?;
    let mut content = ContentWitness::<F> {
        blocks: extent.allocate(
            funding,
            ResourceKind::Content,
            plan.blocks,
            ContentSlot::EMPTY,
        )?,
        pools: extent.allocate(funding, ResourceKind::Content, plan.pools, 0u8)?,
        file_id: shape.content().file_id(),
        length: shape.content().length(),
        modified: shape.content().modification_time(),
        _owner: content_owner,
    };
    let access_owner = extent.owner(
        funding,
        ResourceKind::PrivateAccess,
        size_of::<PrivateAccess<'_, F>>(),
    )?;
    let access_blocks = extent.allocate(
        funding,
        ResourceKind::PrivateAccess,
        plan.blocks,
        AccessSlot::EMPTY,
    )?;
    let replicas = extent.allocate(
        funding,
        ResourceKind::PrivateAccess,
        plan.replicas,
        ReplicaSlot::EMPTY,
    )?;
    let private_claim =
        extent.claim::<u8>(ResourceKind::PrivateAccess, plan.private_bytes, true)?;
    // Establish cleanup before checking the returned storage contract.
    let private_bytes = PrivateBytes(funding.allocate(private_claim, 0u8)?);
    extent.admit(&private_bytes.0, private_claim)?;
    let mut access = PrivateAccess::<F> {
        blocks: access_blocks,
        replicas,
        bytes: private_bytes,
        config,
        mappings: plan.mappings,
        _owner: access_owner,
    };
    copy_admitted(&shape, &plan, &mut content, &mut access, control)?;
    control.checkpoint()?;
    funding.record(Spending::ObservationCopied {
        blocks: plan.blocks,
        private_bytes: plan.private_bytes,
    });
    Ok(LocatedObservation::Closed(ClosedObservation {
        content,
        access,
    }))
}

pub(crate) fn wire_failure(error: wire::WireError) -> Failure {
    if error.kind == wire::WireErrorKind::Unsupported {
        Failure::Unsupported
    } else {
        Failure::Wire
    }
}
pub(crate) fn shape_failure(error: wire::ShapeError) -> Failure {
    if error.kind == wire::ShapeErrorKind::Unsupported {
        Failure::Unsupported
    } else {
        Failure::Shape
    }
}
fn plus(total: &mut usize, n: usize) -> Result<()> {
    *total = total
        .checked_add(n)
        .filter(|n| *n <= crate::MAX_DECODED_BYTES)
        .ok_or(Failure::Limit)?;
    Ok(())
}

fn plan_copy<F: Funding, C: Control>(
    shape: &ClosedFileShape<'_, '_>,
    config: &HdfsConnectionConfigV1,
    funding: &F,
    control: &C,
) -> Result<CopyPlan> {
    let content = shape.content();
    let mut plan = CopyPlan {
        blocks: content.block_count(),
        replicas: 0,
        pools: 0,
        private_bytes: 0,
        mappings: 0,
    };
    let mut pool = None;
    for index in 0..content.block_count() {
        control.checkpoint()?;
        funding.record(Spending::ContentBlockInspected);
        let block = content.block(index).ok_or(Failure::Shape)?;
        if pool.is_some_and(|first| first != block.pool_id) {
            return Err(Failure::Unsupported);
        }
        pool = Some(block.pool_id);
        plus(&mut plan.pools, block.pool_id.len())?;
        let access = shape.access(index).ok_or(Failure::Shape)?;
        plan.mappings |= validate_mappings(&access, config)?;
        plus(&mut plan.replicas, access.replica_count())?;
        let token = access.token();
        for n in [
            token.identifier().len(),
            token.password().len(),
            token.service().len(),
        ] {
            plus(&mut plan.private_bytes, n)?;
        }
        for replica_index in 0..access.replica_count() {
            let replica = access.replica(replica_index).ok_or(Failure::Shape)?;
            for n in [
                replica.ip.len(),
                replica.host.len(),
                replica.uuid.len(),
                replica.storage_id.map_or(0, str::len),
            ] {
                plus(&mut plan.private_bytes, n)?;
            }
        }
    }
    if let Some(tail) = shape.redundant_tail_access() {
        control.checkpoint()?;
        funding.record(Spending::RedundantTailInspected);
        let _ = validate_mappings(&tail, config)?;
    }
    if plan.replicas > 32768 {
        return Err(Failure::Limit);
    }
    control.checkpoint()?;
    Ok(plan)
}

pub(crate) fn mapped_replica(
    replica: &wire::ReplicaView<'_>,
    config: &HdfsConnectionConfigV1,
) -> Result<u8> {
    let ip = replica.ip.parse::<IpAddr>().map_err(|_| Failure::Mapping)?;
    let mut found = None;
    for (index, mapping) in config.datanode_mappings().iter().enumerate() {
        let endpoint = mapping.advertised_endpoint();
        let same_host = match endpoint.host_kind() {
            HostKind::Dns => endpoint.host().eq_ignore_ascii_case(replica.host),
            HostKind::Ipv4 | HostKind::Ipv6 => endpoint.ip_addr() == Some(ip),
        };
        if same_host && endpoint.port() == replica.transfer_port {
            if found.is_some() {
                return Err(Failure::AmbiguousMapping);
            }
            found = Some(u8::try_from(index).map_err(|_| Failure::Limit)?);
        }
    }
    found.ok_or(Failure::Mapping)
}
pub(crate) fn validate_mappings(
    access: &BlockAccessView<'_>,
    config: &HdfsConnectionConfigV1,
) -> Result<u64> {
    let mut set = 0u64;
    for index in 0..access.replica_count() {
        let replica = access.replica(index).ok_or(Failure::Shape)?;
        let mapping = mapped_replica(&replica, config)?;
        let bit = 1u64 << mapping;
        if set & bit != 0 {
            return Err(Failure::DuplicateMapping);
        }
        set |= bit;
    }
    Ok(set)
}

fn append(arena: &mut [u8], position: &mut usize, bytes: &[u8]) -> Span {
    // The immutable admitted plan checked the complete summed extent and all
    // slots before allocating/copying. The source cannot change during this pass.
    let start = *position;
    let end = start + bytes.len();
    arena[start..end].copy_from_slice(bytes);
    *position = end;
    Span {
        start: start as u32,
        length: bytes.len() as u32,
    }
}
fn copy_admitted<F: Funding, C: Control>(
    shape: &ClosedFileShape<'_, '_>,
    plan: &CopyPlan,
    content: &mut ContentWitness<F>,
    access: &mut PrivateAccess<'_, F>,
    control: &C,
) -> Result<()> {
    let original = shape.content();
    let (mut pool_pos, mut private_pos, mut replica_pos) = (0, 0, 0);
    for index in 0..plan.blocks {
        control.checkpoint()?;
        let block = original.block(index).ok_or(Failure::Shape)?;
        let pool = append(
            content.pools.values_mut(),
            &mut pool_pos,
            block.pool_id.as_bytes(),
        );
        content.blocks.values_mut()[index] = ContentSlot {
            pool,
            id: block.block_id,
            stamp: block.generation_stamp,
            offset: block.offset,
            length: block.length,
        };
        let original_access = shape.access(index).ok_or(Failure::Shape)?;
        let token = original_access.token();
        let bytes = access.bytes.0.values_mut();
        let identifier = append(bytes, &mut private_pos, token.identifier());
        let password = append(bytes, &mut private_pos, token.password());
        let service = append(bytes, &mut private_pos, token.service().as_bytes());
        access.blocks.values_mut()[index] = AccessSlot {
            identifier,
            password,
            service,
            replica_start: replica_pos as u32,
            replica_count: original_access.replica_count() as u8,
        };
        for r in 0..original_access.replica_count() {
            let replica = original_access.replica(r).ok_or(Failure::Shape)?;
            let mapping = mapped_replica(&replica, access.config)?;
            let bytes = access.bytes.0.values_mut();
            let ip = append(bytes, &mut private_pos, replica.ip.as_bytes());
            let host = append(bytes, &mut private_pos, replica.host.as_bytes());
            let uuid = append(bytes, &mut private_pos, replica.uuid.as_bytes());
            let storage_id = replica
                .storage_id
                .map(|s| append(bytes, &mut private_pos, s.as_bytes()));
            access.replicas.values_mut()[replica_pos] = ReplicaSlot {
                ip,
                host,
                uuid,
                storage_id,
                port: replica.transfer_port,
                storage_type: replica.storage_type,
                cached: replica.cached,
                mapping,
            };
            replica_pos += 1;
        }
    }
    if (pool_pos, private_pos, replica_pos) != (plan.pools, plan.private_bytes, plan.replicas) {
        return Err(Failure::Shape);
    }
    Ok(())
}
