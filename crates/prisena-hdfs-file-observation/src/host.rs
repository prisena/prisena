//! ADR-0248: allocation-free Host metadata admission into caller-paid slices.
//! This does not implement or weaken the Reader's complete Storage contract.
use crate::observation::{mapped_replica, shape_failure, validate_mappings, wire_failure};
use crate::{
    BlockContent, ContentWitness, Control, Failure, Funding, HostObservationRequest,
    HostScratchSlot, LogicalLength, MAX_DECODED_BYTES, Result, wire,
};
use prisena_hdfs_contract::{DataNodeMapping, HdfsConnectionConfigV1};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostRequirements {
    pub block_slots: usize,
    pub duplicate_order_slots: usize,
    /// Exact requested Layout bytes of scratch only. Retained output and all
    /// inline/control storage remain independent caller payments and share the
    /// unchanged 16 MiB decoded-owner ceiling with this scratch.
    pub scratch_layout_bytes: usize,
}

fn checked<'a>(
    request: &HostObservationRequest<'_>,
    length: LogicalLength,
    logical: &'a [u8],
) -> Result<wire::WireCheckedResponse<'a>> {
    let checked = wire::preflight_get_located_file_info(length, logical, request.call_id())
        .map_err(wire_failure)?;
    wire::selected_correlation(&checked, request.0.client_id()).map_err(wire_failure)?;
    Ok(checked)
}

pub fn host_requirements(
    request: &HostObservationRequest<'_>,
    length: LogicalLength,
    logical: &[u8],
    control: &impl Control,
) -> Result<HostRequirements> {
    control.checkpoint()?;
    let checked = checked(request, length, logical)?;
    let needed = wire::closed_shape_scratch(&checked).map_err(shape_failure)?;
    let bytes = needed
        .block_slots
        .checked_mul(core::mem::size_of::<HostScratchSlot>())
        .and_then(|n| {
            n.checked_add(
                needed
                    .duplicate_order_slots
                    .checked_mul(core::mem::size_of::<u16>())?,
            )
        })
        .filter(|n| *n <= MAX_DECODED_BYTES)
        .ok_or(Failure::Limit)?;
    control.checkpoint()?;
    Ok(HostRequirements {
        block_slots: needed.block_slots,
        duplicate_order_slots: needed.duplicate_order_slots,
        scratch_layout_bytes: bytes,
    })
}

pub enum HostLocatedObservation<'wire, 'scratch, 'config> {
    Absent,
    Closed(HostClosedObservation<'wire, 'scratch, 'config>),
}
pub struct HostClosedObservation<'wire, 'scratch, 'config> {
    shape: wire::ClosedFileShape<'wire, 'scratch>,
    config: &'config HdfsConnectionConfigV1,
    mappings: u64,
}
impl HostClosedObservation<'_, '_, '_> {
    pub fn content(&self) -> HostContent<'_> {
        HostContent(self.shape.content())
    }
    pub fn block_locations(&self, ordinal: usize) -> Option<HostBlockLocations<'_>> {
        Some(HostBlockLocations {
            access: self.shape.access(ordinal)?,
            config: self.config,
        })
    }
    /// Includes the redundant tail's configured locations, even when that tail
    /// lists different replicas from the corresponding main-vector block.
    pub fn configured_mappings(&self) -> impl Iterator<Item = (usize, &DataNodeMapping)> {
        self.config
            .datanode_mappings()
            .iter()
            .enumerate()
            .filter(|(ordinal, _)| self.mappings & (1u64 << ordinal) != 0)
    }
}
pub struct HostContent<'a>(wire::FileContentView<'a>);
impl HostContent<'_> {
    pub fn file_id(&self) -> u64 {
        self.0.file_id()
    }
    pub fn length(&self) -> u64 {
        self.0.length()
    }
    pub fn modification_time(&self) -> u64 {
        self.0.modification_time()
    }
    pub fn block_count(&self) -> usize {
        self.0.block_count()
    }
    pub fn block(&self, ordinal: usize) -> Option<BlockContent<'_>> {
        let block = self.0.block(ordinal)?;
        Some(BlockContent {
            pool_id: block.pool_id,
            block_id: block.block_id,
            generation_stamp: block.generation_stamp,
            offset: block.offset,
            length: block.length,
        })
    }
    pub fn same_content<F: Funding>(&self, reader: &ContentWitness<F>) -> bool {
        self.file_id() == reader.file_id()
            && self.length() == reader.length()
            && self.modification_time() == reader.modification_time()
            && self.block_count() == reader.block_count()
            && (0..self.block_count()).all(|i| self.block(i) == reader.block(i))
    }
}
pub struct HostBlockLocations<'a> {
    access: wire::BlockAccessView<'a>,
    config: &'a HdfsConnectionConfigV1,
}
impl HostBlockLocations<'_> {
    pub fn replica_count(&self) -> usize {
        self.access.replica_count()
    }
    pub fn replica(&self, ordinal: usize) -> Option<HostReplica<'_>> {
        let replica = self.access.replica(ordinal)?;
        let mapping = mapped_replica(&replica, self.config).ok()?;
        Some(HostReplica {
            replica,
            mapping,
            config: self.config,
        })
    }
}
pub struct HostReplica<'a> {
    replica: wire::ReplicaView<'a>,
    mapping: u8,
    config: &'a HdfsConnectionConfigV1,
}
impl HostReplica<'_> {
    pub fn advertised_ip(&self) -> &str {
        self.replica.ip
    }
    pub fn advertised_host(&self) -> &str {
        self.replica.host
    }
    pub fn uuid(&self) -> &str {
        self.replica.uuid
    }
    pub fn advertised_transfer_port(&self) -> u16 {
        self.replica.transfer_port
    }
    pub fn configured_mapping_ordinal(&self) -> usize {
        usize::from(self.mapping)
    }
    pub fn configured_mapping(&self) -> &DataNodeMapping {
        &self.config.datanode_mappings()[usize::from(self.mapping)]
    }
}

/// Validate one complete token-free Host response using only caller-owned
/// scratch. All required content and location fields, redundant tail, complete
/// vector and immutable mapping checks are retained. Reader token admission is
/// unchanged. No allocation, socket, file access, or token getter exists here.
pub fn observe_host<'wire, 'scratch, 'config>(
    request: &HostObservationRequest<'_>,
    length: LogicalLength,
    logical: &'wire [u8],
    config: &'config HdfsConnectionConfigV1,
    block_slots: &'scratch mut [HostScratchSlot],
    duplicate_order: &'scratch mut [u16],
    control: &impl Control,
) -> Result<HostLocatedObservation<'wire, 'scratch, 'config>> {
    control.checkpoint()?;
    let checked = checked(request, length, logical)?;
    control.checkpoint()?;
    let needed = wire::closed_shape_scratch(&checked).map_err(shape_failure)?;
    let bytes = block_slots
        .len()
        .checked_mul(core::mem::size_of::<HostScratchSlot>())
        .and_then(|n| {
            n.checked_add(
                duplicate_order
                    .len()
                    .checked_mul(core::mem::size_of::<u16>())?,
            )
        })
        .filter(|n| *n <= MAX_DECODED_BYTES)
        .ok_or(Failure::Limit)?;
    if bytes == 0 && needed.block_slots != 0 {
        return Err(Failure::Limit);
    }
    let shape = wire::observe_host_closed_file(checked, block_slots, duplicate_order)
        .map_err(shape_failure)?;
    control.checkpoint()?;
    let wire::LocatedFileShape::Closed(shape) = shape else {
        return Ok(HostLocatedObservation::Absent);
    };
    let mut mappings = 0;
    let mut first_pool = None;
    let content = shape.content();
    for ordinal in 0..content.block_count() {
        control.checkpoint()?;
        let block = content.block(ordinal).ok_or(Failure::Shape)?;
        if first_pool.is_some_and(|pool| pool != block.pool_id) {
            return Err(Failure::Unsupported);
        }
        first_pool = Some(block.pool_id);
        mappings |= validate_mappings(&shape.access(ordinal).ok_or(Failure::Shape)?, config)?;
    }
    if let Some(tail) = shape.redundant_tail_access() {
        control.checkpoint()?;
        mappings |= validate_mappings(&tail, config)?;
    }
    control.checkpoint()?;
    Ok(HostLocatedObservation::Closed(HostClosedObservation {
        shape,
        config,
        mappings,
    }))
}
