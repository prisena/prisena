//! Bounded metadata from stock ClientProtocol replies.
use prisena_hdfs_contract::HdfsConnectionConfigV2;
use std::{cmp::Ordering, collections::HashSet, net::IpAddr, sync::Arc};

use crate::{
    Failure, LimitReason, Operation, Result, UnsupportedSource,
    proto::{self, Budget, Message},
};

const MAX_DIRECTORY_ENTRIES: usize = 10_000;
const MAX_BLOCKS: usize = 4_096;
const MAX_REPLICAS: usize = 8;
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
        if !Arc::ptr_eq(&self.origin.connection, &defaults.origin.connection)
            || !Arc::ptr_eq(&self.origin.operation, &defaults.origin.operation)
            || !Arc::ptr_eq(&self.origin.operation, operation.identity())
        {
            return Err(Failure::InvalidRequest);
        }
        if defaults.encrypt_data_transfer {
            return Err(Failure::UnsupportedDataProtection);
        }
        Ok(&self.origin.connection)
    }
}

pub(crate) struct ObservationOrigin {
    connection: Arc<HdfsConnectionConfigV2>,
    operation: Arc<()>,
}

impl ObservationOrigin {
    pub(crate) fn new(connection: &Arc<HdfsConnectionConfigV2>, operation: &Operation) -> Self {
        Self {
            connection: Arc::clone(connection),
            operation: Arc::clone(operation.identity()),
        }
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
        return Err(if name.is_empty() && kind == 2 {
            Failure::InvalidRequest
        } else {
            Failure::Protocol
        });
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
    } else if flags & 2 != 0 || encryption.is_some() {
        EntryKind::Unsupported(UnsupportedSource::EncryptionZone)
    } else if kind == 1 {
        EntryKind::Directory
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

pub(crate) fn directory_listing(raw: &[u8], after: &str) -> Result<DirectoryListing> {
    let mut budget = Budget::default();
    let response = Message(raw);
    response.verify(&[1], &[], false, &mut budget)?;
    let listing = Message(response.bytes(1)?.ok_or(Failure::NotFound)?);
    listing.verify(&[1, 2], &[1], true, &mut budget)?;
    let remaining_entries = u32::try_from(listing.need_uint(2)?).map_err(|_| Failure::Protocol)?;
    let mut entries: Vec<Entry> = Vec::new();
    for raw_entry in repeated_bytes(listing, 1) {
        if entries.len() >= MAX_DIRECTORY_ENTRIES {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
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
        return Err(Failure::InvalidRequest);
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
    let mut blocks: Vec<LocatedBlock> = Vec::new();
    let mut end = 0_u64;
    for raw_block in repeated_bytes(located, 2) {
        if blocks.len() >= MAX_BLOCKS {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
        let block = parse_block(raw_block?, &mut budget, need_block_token)?;
        if block.offset != end {
            return Err(Failure::Protocol);
        }
        end = end
            .checked_add(block.length)
            .filter(|end| *end <= length)
            .ok_or(Failure::Protocol)?;
        blocks.push(block);
    }
    if end != length {
        return Err(Failure::Protocol);
    }
    let mut identities = HashSet::with_capacity(blocks.len());
    if blocks
        .iter()
        .any(|block| !identities.insert((block.pool.as_str(), block.id)))
    {
        return Err(Failure::Protocol);
    }
    if let Some(raw_last) = located.bytes(4)? {
        if blocks.len() == MAX_BLOCKS {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
        let last = parse_block(raw_last, &mut budget, need_block_token)?;
        if blocks.last().is_none_or(|tail| {
            tail.pool != last.pool
                || tail.id != last.id
                || tail.generation != last.generation
                || tail.length != last.length
                || tail.offset != last.offset
        }) {
            return Err(Failure::Protocol);
        }
    }
    Ok(LocatedFile {
        origin,
        entry: status.entry,
        blocks,
    })
}

fn parse_block(raw: &[u8], budget: &mut Budget, need_block_token: bool) -> Result<LocatedBlock> {
    let block = Message(raw);
    block.verify(
        &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
        &[3, 6, 7, 8, 10],
        true,
        budget,
    )?;
    if block.bytes(9)?.is_some()
        || block
            .iter()
            .any(|field| field.is_ok_and(|field| field.tag == 10))
    {
        return Err(Failure::UnsupportedSource(UnsupportedSource::ErasureCoded));
    }
    let extended = Message(block.need_bytes(1)?);
    extended.verify(&[1, 2, 3, 4], &[], false, budget)?;
    let pool = proto::text(extended.need_bytes(1)?, 255, budget)?;
    let id = extended.need_uint(2)?;
    let generation = extended.need_uint(3)?;
    let length = extended.need_uint(4)?;
    let offset = block.need_uint(2)?;
    if pool.is_empty()
        || id == 0
        || !(1..=i64::MAX as u64).contains(&generation)
        || !(1..=i64::MAX as u64).contains(&length)
        || offset > i64::MAX as u64
    {
        return Err(Failure::Protocol);
    }
    let corrupt = boolean(block.need_uint(4)?)?;
    let mut replicas = Vec::new();
    for location in repeated_bytes(block, 3) {
        if replicas.len() >= MAX_REPLICAS {
            return Err(Failure::Limit(LimitReason::ProtocolInput));
        }
        replicas.push(datanode(location?, budget)?);
    }
    if corrupt || replicas.is_empty() {
        return Err(Failure::Connect);
    }

    let token = Message(block.need_bytes(5)?);
    token.verify(&[1, 2, 3, 4], &[], false, budget)?;
    let identifier = token.need_bytes(1)?;
    let password = token.need_bytes(2)?;
    budget.leaf(identifier, MAX_TEXT)?;
    budget.leaf(password, MAX_TEXT)?;
    let kind = proto::text(token.need_bytes(3)?, MAX_TEXT, budget)?;
    let service = proto::text(token.need_bytes(4)?, MAX_TEXT, budget)?;
    if !need_block_token
        && (!identifier.is_empty()
            || !password.is_empty()
            || !kind.is_empty()
            || !service.is_empty())
    {
        return Err(Failure::Protocol);
    }

    Ok(LocatedBlock {
        pool: pool.to_owned(),
        id,
        generation,
        offset,
        length,
        replicas,
        token: BlockToken {
            identifier: identifier.to_vec(),
            password: password.to_vec(),
            kind: kind.to_owned(),
            service: service.to_owned(),
        },
    })
}

fn datanode(raw: &[u8], budget: &mut Budget) -> Result<DataNodeAddress> {
    let info = Message(raw);
    info.verify(&[1], &[], true, budget)?;
    let node = Message(info.need_bytes(1)?);
    node.verify(&[1, 2, 3, 4, 5, 6, 7], &[], true, budget)?;
    let ip = proto::text(node.need_bytes(1)?, 255, budget)?
        .parse()
        .map_err(|_| Failure::Protocol)?;
    let hostname = proto::text(node.need_bytes(2)?, 255, budget)?;
    proto::text(node.need_bytes(3)?, 255, budget)?;
    let port = u16::try_from(node.need_uint(4)?)
        .ok()
        .filter(|value| *value != 0)
        .ok_or(Failure::Protocol)?;
    for tag in [5, 6] {
        u16::try_from(node.need_uint(tag)?).map_err(|_| Failure::Protocol)?;
    }
    if let Some(secure_port) = node.uint(7)? {
        u16::try_from(secure_port).map_err(|_| Failure::Protocol)?;
    }
    Ok(DataNodeAddress {
        ip,
        hostname: hostname.to_owned(),
        port,
    })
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
