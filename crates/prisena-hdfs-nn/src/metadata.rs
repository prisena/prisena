//! Bounded metadata from stock ClientProtocol replies.
use prisena_hdfs_contract::{HdfsAuthenticationV2, HdfsConnectionConfigV2};
use prisena_hdfs_file_observation::{
    BlockShapeSlot, LocatedFileShape, ShapeError, ShapeErrorKind, WireError, WireErrorKind,
    closed_shape_scratch, observe_closed_file, preflight_located_file_body,
};
use std::{cmp::Ordering, net::IpAddr, sync::Arc};

use crate::{
    Failure, LimitReason, Operation, OperationScope, Result, UnsupportedSource,
    proto::{self, Budget, Message},
};

#[cfg(feature = "kerberos")]
mod data_encryption_key;
#[cfg(feature = "kerberos")]
pub(crate) use data_encryption_key::decode_data_encryption_key;
#[cfg(feature = "kerberos")]
pub use data_encryption_key::{DataEncryptionKey, DataEncryptionKeyView};

pub(crate) const MAX_DIRECTORY_ENTRIES: usize = 10_000;
const MAX_ENTRY_NAME: usize = 255;
const MAX_TEXT: usize = 4_096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EntryKind {
    Directory,
    File,
    Unsupported(UnsupportedSource),
    UnavailablePath,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Entry {
    pub name: String,
    pub kind: EntryKind,
    pub length: u64,
    pub modified_ms: u64,
    pub permission: u16,
    pub file_id: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirectoryListing {
    pub entries: Vec<Entry>,
    pub remaining_entries: u32,
}

impl DirectoryListing {
    pub fn next_after(&self) -> Option<&str> {
        if self.remaining_entries == 0 {
            return None;
        }
        self.entries.last().map(|entry| entry.name.as_str())
    }
}

/// The available NameNode server policy for the initial plaintext path.
pub struct ServerDefaults {
    origin: ObservationOrigin,
    encrypt_data_transfer: bool,
}

impl ServerDefaults {
    pub fn encrypt_data_transfer(&self) -> bool {
        self.encrypt_data_transfer
    }

    #[cfg(feature = "kerberos")]
    pub(crate) fn admit_encryption_key(
        &self,
        connection: &Arc<HdfsConnectionConfigV2>,
        operation: &Operation,
    ) -> Result<()> {
        if !self.origin.matches(connection, operation) {
            return Err(Failure::InvalidRequest);
        }
        if !self.encrypt_data_transfer {
            return Err(Failure::UnsupportedDataProtection);
        }
        Ok(())
    }
}

pub struct LocatedFile {
    origin: ObservationOrigin,
    entry: Entry,
    blocks: Vec<LocatedBlock>,
}

impl LocatedFile {
    pub fn entry(&self) -> &Entry {
        &self.entry
    }
    pub fn blocks(&self) -> &[LocatedBlock] {
        &self.blocks
    }

    /// Derive the admitted Connection for plaintext data transfer from the
    /// same NameNode client and operation that supplied both observations.
    pub fn plaintext_configuration(
        &self,
        defaults: &ServerDefaults,
        operation: &Operation,
    ) -> Result<&HdfsConnectionConfigV2> {
        let configuration = self.bound_configuration(defaults, operation)?;
        if !matches!(
            configuration.authentication(),
            HdfsAuthenticationV2::Simple { .. }
        ) {
            return Err(Failure::UnsupportedConfiguration);
        }
        if defaults.encrypt_data_transfer {
            return Err(Failure::UnsupportedDataProtection);
        }
        Ok(configuration)
    }

    /// Bind a stock block-token read to observations from the same Kerberos
    /// NameNode client and operation.
    #[cfg(feature = "kerberos")]
    pub fn block_token_configuration(
        &self,
        defaults: &ServerDefaults,
        operation: &Operation,
    ) -> Result<&HdfsConnectionConfigV2> {
        let configuration = self.bound_configuration(defaults, operation)?;
        if !matches!(
            configuration.authentication(),
            HdfsAuthenticationV2::Kerberos { .. }
        ) {
            return Err(Failure::UnsupportedConfiguration);
        }
        if defaults.encrypt_data_transfer {
            return Err(Failure::UnsupportedDataProtection);
        }
        Ok(configuration)
    }

    /// Bind transfer policy to the NameNode client that observed this file.
    pub fn bound_configuration(
        &self,
        defaults: &ServerDefaults,
        operation: &Operation,
    ) -> Result<&HdfsConnectionConfigV2> {
        if !self.origin.matches(&defaults.origin.connection, operation)
            || !defaults.origin.operation.same_operation(operation.scope())
        {
            return Err(Failure::InvalidRequest);
        }
        Ok(&self.origin.connection)
    }
}

pub(crate) struct ObservationOrigin {
    connection: Arc<HdfsConnectionConfigV2>,
    operation: OperationScope,
}

impl ObservationOrigin {
    pub(crate) fn new(connection: &Arc<HdfsConnectionConfigV2>, operation: &Operation) -> Self {
        Self {
            connection: Arc::clone(connection),
            operation: operation.scope().clone(),
        }
    }

    fn matches(&self, connection: &Arc<HdfsConnectionConfigV2>, operation: &Operation) -> bool {
        Arc::ptr_eq(&self.connection, connection)
            && self.operation.same_operation(operation.scope())
    }
}

/// The identity and ordering of one complete block. Token bytes are not
/// included in diagnostics or in any file identity.
pub struct LocatedBlock {
    pub pool: String,
    pub id: u64,
    pub generation: u64,
    pub offset: u64,
    pub length: u64,
    replicas: Vec<DataNodeAddress>,
    token: BlockToken,
}

impl LocatedBlock {
    pub fn replicas(&self) -> &[DataNodeAddress] {
        &self.replicas
    }
    pub fn token(&self) -> &BlockToken {
        &self.token
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DataNodeAddress {
    pub ip: IpAddr,
    pub hostname: String,
    pub port: u16,
}

pub struct BlockToken {
    pub identifier: Vec<u8>,
    pub password: Vec<u8>,
    pub kind: String,
    pub service: String,
}

#[cfg(feature = "kerberos")]
impl Drop for BlockToken {
    fn drop(&mut self) {
        use zeroize::Zeroize as _;
        self.identifier.zeroize();
        self.password.zeroize();
    }
}

struct ParsedStatus<'a> {
    entry: Entry,
    locations: Option<&'a [u8]>,
}

pub(crate) fn valid_entry_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_ENTRY_NAME
        && !name.contains('/')
        && !matches!(name, "." | "..")
        && !name.chars().any(char::is_control)
}

fn parse_status<'a>(raw: &'a [u8], budget: &mut Budget, direct: bool) -> Result<ParsedStatus<'a>> {
    let status = Message(raw);
    status.verify(
        &[
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19,
        ],
        &[],
        true,
        budget,
    )?;
    let kind = status.need_uint(1)?;
    if !(1..=3).contains(&kind) {
        return Err(Failure::Protocol);
    }
    let name = proto::text(status.need_bytes(2)?, MAX_ENTRY_NAME, budget)?;
    if direct {
        if !name.is_empty() {
            return Err(Failure::Protocol);
        }
    } else if !valid_entry_name(name) {
        return Err(Failure::Protocol);
    }
    let length = status.need_uint(3)?;
    let modified_ms = status.need_uint(7)?;
    let accessed_ms = status.need_uint(8)?;
    let permission = Message(status.need_bytes(4)?);
    permission.verify(&[1], &[], true, budget)?;
    let permission = u16::try_from(permission.need_uint(1)?).map_err(|_| Failure::Protocol)?;
    proto::text(status.need_bytes(5)?, MAX_TEXT, budget)?;
    proto::text(status.need_bytes(6)?, MAX_TEXT, budget)?;
    let symlink = status.bytes(9)?;
    if (kind == 3) != symlink.is_some() {
        return Err(Failure::Protocol);
    }
    let locations = status.bytes(12)?;
    let file_id = status.uint(13)?.filter(|value| *value != 0);
    let flags = status.uint(18)?.unwrap_or_default();
    let encryption = status.bytes(15)?;
    let erasure = status.bytes(17)?;
    for bounded in [symlink, encryption, erasure].into_iter().flatten() {
        budget.leaf(bounded, MAX_TEXT)?;
    }
    let namespace = status
        .bytes(19)?
        .map(|bytes| proto::text(bytes, MAX_TEXT, budget))
        .transpose()?;
    if length > i64::MAX as u64
        || modified_ms > i64::MAX as u64
        || accessed_ms > i64::MAX as u64
        || file_id.is_some_and(|value| value > i64::MAX as u64)
        || status
            .uint(10)?
            .is_some_and(|value| value > u16::MAX as u64)
        || status
            .uint(11)?
            .is_some_and(|value| value > i64::MAX as u64)
        || status
            .uint(14)?
            .is_some_and(|value| value > i32::MAX as u64 && value != u64::MAX)
        || status
            .uint(16)?
            .is_some_and(|value| value > u32::MAX as u64)
        || flags & !15 != 0
    {
        return Err(Failure::Protocol);
    }
    let entry_kind = if matches!(name, ".snapshot" | ".reserved")
        || namespace.is_some_and(|value| !value.is_empty())
    {
        EntryKind::UnavailablePath
    } else if kind == 3 {
        EntryKind::Unsupported(UnsupportedSource::Symlink)
    } else if kind == 1 {
        EntryKind::Directory
    } else if flags & 2 != 0 || encryption.is_some() {
        EntryKind::Unsupported(UnsupportedSource::EncryptionZone)
    } else if flags & 4 != 0 || erasure.is_some() {
        EntryKind::Unsupported(UnsupportedSource::ErasureCoded)
    } else {
        EntryKind::File
    };
    Ok(ParsedStatus {
        entry: Entry {
            name: name.to_owned(),
            kind: entry_kind,
            length,
            modified_ms,
            permission,
            file_id,
        },
        locations,
    })
}

fn hdfs_name_order(left: &str, right: &str) -> Ordering {
    left.bytes()
        .map(u8::cast_signed)
        .cmp(right.bytes().map(u8::cast_signed))
}

pub(crate) fn directory_listing(
    raw: &[u8],
    after: &str,
    maximum_entries: usize,
) -> Result<DirectoryListing> {
    let mut budget = Budget::default();
    let response = Message(raw);
    response.verify(&[1], &[], false, &mut budget)?;
    let listing = Message(response.bytes(1)?.ok_or(Failure::NotFound)?);
    listing.verify(&[1, 2], &[1], true, &mut budget)?;
    let remaining_entries = u32::try_from(listing.need_uint(2)?).map_err(|_| Failure::Protocol)?;
    let entry_count = repeated_bytes(listing, 1).try_fold(0, |count, entry| {
        entry?;
        if count >= maximum_entries.min(MAX_DIRECTORY_ENTRIES) {
            return Err(Failure::Limit(LimitReason::DirectoryEntries));
        }
        Ok(count + 1)
    })?;
    if entry_count == 1 && remaining_entries == 0 {
        let raw_entry = repeated_bytes(listing, 1)
            .next()
            .ok_or(Failure::Protocol)??;
        let status = Message(raw_entry);
        if status.bytes(2)?.is_some_and(<[u8]>::is_empty) {
            let file = parse_status(raw_entry, &mut budget, true)?;
            return Err(if status.need_uint(1)? == 2 && file.locations.is_none() {
                Failure::NotDirectory
            } else {
                Failure::Protocol
            });
        }
    }
    let mut entries: Vec<Entry> = Vec::new();
    entries
        .try_reserve_exact(entry_count)
        .map_err(|_| Failure::Allocation)?;
    for raw_entry in repeated_bytes(listing, 1) {
        let parsed = parse_status(raw_entry?, &mut budget, false)?;
        let previous = entries.last().map_or(after, |entry| &entry.name);
        if parsed.locations.is_some()
            || (!previous.is_empty()
                && hdfs_name_order(previous, &parsed.entry.name) != Ordering::Less)
        {
            return Err(Failure::Protocol);
        }
        entries.push(parsed.entry);
    }
    if remaining_entries > 0 && entries.is_empty() {
        return Err(Failure::Protocol);
    }
    Ok(DirectoryListing {
        entries,
        remaining_entries,
    })
}

fn direct_status<'a>(raw: &'a [u8], budget: &mut Budget) -> Result<ParsedStatus<'a>> {
    let response = Message(raw);
    response.verify(&[1], &[], false, budget)?;
    let parsed = parse_status(response.bytes(1)?.ok_or(Failure::NotFound)?, budget, true)?;
    match parsed.entry.kind {
        EntryKind::Unsupported(family) => Err(Failure::UnsupportedSource(family)),
        EntryKind::UnavailablePath => Err(Failure::InvalidRequest),
        _ => Ok(parsed),
    }
}

pub(crate) fn file_info(raw: &[u8]) -> Result<Entry> {
    let status = direct_status(raw, &mut Budget::default())?;
    if status.locations.is_some() {
        return Err(Failure::Protocol);
    }
    Ok(status.entry)
}

pub(crate) fn server_defaults(raw: &[u8], origin: ObservationOrigin) -> Result<ServerDefaults> {
    let mut budget = Budget::default();
    let response = Message(raw);
    response.verify(&[1], &[], false, &mut budget)?;
    let defaults = Message(response.need_bytes(1)?);
    defaults.verify(&[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11], &[], true, &mut budget)?;
    let block_size = defaults.need_uint(1)?;
    if block_size == 0 || block_size > i64::MAX as u64 {
        return Err(Failure::Protocol);
    }
    for (tag, maximum) in [
        (2, u32::MAX),
        (3, u32::MAX),
        (4, u16::MAX as u32),
        (5, u32::MAX),
    ] {
        if !(1..=u64::from(maximum)).contains(&defaults.need_uint(tag)?) {
            return Err(Failure::Protocol);
        }
    }
    Ok(ServerDefaults {
        origin,
        encrypt_data_transfer: boolean(defaults.uint(6)?.unwrap_or_default())?,
    })
}

pub(crate) fn located_file(
    raw: &[u8],
    origin: ObservationOrigin,
    need_block_token: bool,
) -> Result<LocatedFile> {
    let mut budget = Budget::default();
    let status = direct_status(raw, &mut budget)?;
    if status.entry.kind != EntryKind::File {
        return Err(Failure::NotFile);
    }
    let located = Message(status.locations.ok_or(Failure::Protocol)?);
    located.verify(&[1, 2, 3, 4, 5, 6, 7], &[2], true, &mut budget)?;
    if located.bytes(6)?.is_some() {
        return Err(Failure::UnsupportedSource(
            UnsupportedSource::EncryptionZone,
        ));
    }
    if located.bytes(7)?.is_some() {
        return Err(Failure::UnsupportedSource(UnsupportedSource::ErasureCoded));
    }
    let length = located.need_uint(1)?;
    let under_construction = boolean(located.need_uint(3)?)?;
    let last_complete = boolean(located.need_uint(5)?)?;
    if under_construction || (status.entry.length != 0 && !last_complete) {
        return Err(Failure::UnsupportedSource(
            UnsupportedSource::UnderConstruction,
        ));
    }
    if length != status.entry.length || status.entry.file_id.is_none() {
        return Err(Failure::Protocol);
    }
    let checked = preflight_located_file_body(raw).map_err(wire_failure)?;
    let requirements = closed_shape_scratch(&checked).map_err(shape_failure)?;
    let mut slots = Vec::new();
    slots
        .try_reserve_exact(requirements.block_slots)
        .map_err(|_| Failure::Allocation)?;
    slots.resize(requirements.block_slots, BlockShapeSlot::EMPTY);
    let mut order = Vec::new();
    order
        .try_reserve_exact(requirements.duplicate_order_slots)
        .map_err(|_| Failure::Allocation)?;
    order.resize(requirements.duplicate_order_slots, 0);
    let LocatedFileShape::Closed(decoded) =
        observe_closed_file(checked, &mut slots, &mut order, need_block_token)
            .map_err(shape_failure)?
    else {
        return Err(Failure::NotFound);
    };
    let content = decoded.content();
    let mut blocks = Vec::new();
    blocks
        .try_reserve_exact(content.block_count())
        .map_err(|_| Failure::Allocation)?;
    for ordinal in 0..content.block_count() {
        let block = content.block(ordinal).ok_or(Failure::Protocol)?;
        let access = decoded.access(ordinal).ok_or(Failure::Protocol)?;
        let token = access.token();
        let mut replicas = Vec::new();
        replicas
            .try_reserve_exact(access.replica_count())
            .map_err(|_| Failure::Allocation)?;
        for replica in 0..access.replica_count() {
            let replica = access.replica(replica).ok_or(Failure::Protocol)?;
            replicas.push(DataNodeAddress {
                ip: replica.ip.parse().map_err(|_| Failure::Protocol)?,
                hostname: replica.host.to_owned(),
                port: replica.transfer_port,
            });
        }
        blocks.push(LocatedBlock {
            pool: block.pool_id.to_owned(),
            id: block.block_id,
            generation: block.generation_stamp,
            offset: block.offset,
            length: block.length,
            replicas,
            token: BlockToken {
                identifier: token.identifier().to_vec(),
                password: token.password().to_vec(),
                kind: token.kind().to_owned(),
                service: token.service().to_owned(),
            },
        });
    }
    Ok(LocatedFile {
        origin,
        entry: status.entry,
        blocks,
    })
}

fn wire_failure(error: WireError) -> Failure {
    match error.kind {
        WireErrorKind::Limit | WireErrorKind::Length => Failure::Limit(LimitReason::ProtocolInput),
        WireErrorKind::EncryptionZone => {
            Failure::UnsupportedSource(UnsupportedSource::EncryptionZone)
        }
        WireErrorKind::ErasureCoded => Failure::UnsupportedSource(UnsupportedSource::ErasureCoded),
        _ => Failure::Protocol,
    }
}

fn shape_failure(error: ShapeError) -> Failure {
    match error.kind {
        ShapeErrorKind::Capacity => Failure::Limit(LimitReason::ProtocolInput),
        ShapeErrorKind::UnavailableReplica => Failure::Connect,
        _ => Failure::Protocol,
    }
}

fn repeated_bytes(message: Message<'_>, tag: u32) -> impl Iterator<Item = Result<&[u8]>> {
    message.iter().filter_map(move |field| match field {
        Ok(field) if field.tag == tag => Some(match field.value {
            proto::Value::Bytes(bytes) => Ok(bytes),
            _ => Err(Failure::Protocol),
        }),
        Ok(_) => None,
        Err(error) => Some(Err(error)),
    })
}

fn boolean(value: u64) -> Result<bool> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(Failure::Protocol),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cancellation, OperationLimits};
    use prisena_hdfs_contract::{
        DataNodeAddressModeV2, EndpointInput, HdfsAuthenticationInputV2, MinimumProtectionV2,
        NameNodeInputV2,
    };
    use std::time::{Duration, Instant};

    #[test]
    fn kerberos_observations_do_not_admit_plaintext_data_node_reads() {
        let endpoint = EndpointInput {
            host: "127.0.0.1",
            port: 8020,
        };
        let configuration = Arc::new(
            HdfsConnectionConfigV2::new(
                HdfsAuthenticationInputV2::Kerberos {
                    realm: "EXAMPLE.TEST",
                    client_principal: "reader@EXAMPLE.TEST",
                    kdc_endpoints: &[endpoint],
                },
                &[NameNodeInputV2 {
                    endpoint,
                    service_principal: Some("nn/localhost@EXAMPLE.TEST"),
                }],
                MinimumProtectionV2::FollowCluster,
                DataNodeAddressModeV2::Ip,
                None,
                &[],
            )
            .unwrap(),
        );
        let operation = Operation::new(
            OperationLimits {
                deadline: Instant::now() + Duration::from_secs(1),
                logical_requests: 1,
                physical_attempts: 1,
                source_bytes: 0,
                wire_bytes: 0,
            },
            Cancellation::default(),
        );
        let file = LocatedFile {
            origin: ObservationOrigin::new(&configuration, &operation),
            entry: Entry {
                name: "file".into(),
                kind: EntryKind::File,
                length: 0,
                modified_ms: 0,
                permission: 0o600,
                file_id: Some(1),
            },
            blocks: Vec::new(),
        };
        let defaults = ServerDefaults {
            origin: ObservationOrigin::new(&configuration, &operation),
            encrypt_data_transfer: false,
        };
        assert_eq!(
            file.plaintext_configuration(&defaults, &operation).err(),
            Some(Failure::UnsupportedConfiguration)
        );
    }
}
