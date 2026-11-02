//! Semantic closed-file shape only; caller-owned input and scratch remain unpaid here.
use super::{Reader, WireCheckedResponse, WireError, WireStats};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeErrorKind {
    Capacity,
    Presence,
    Unsupported,
    Identity,
    Coverage,
    Access,
    Wire,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapeError {
    pub kind: ShapeErrorKind,
    pub message: &'static str,
    pub field: u32,
    /// Byte offset relative to the file-status message, not a socket counter.
    pub offset: usize,
    /// Main-vector ordinal when known; separate-tail errors use the byte offset.
    pub block: Option<usize>,
}
impl core::fmt::Display for ShapeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "HDFS shape {:?}: {} field {} at status byte {} block {:?}",
            self.kind, self.message, self.field, self.offset, self.block
        )
    }
}
impl core::error::Error for ShapeError {}
fn err(kind: ShapeErrorKind, message: &'static str, field: u32, offset: usize) -> ShapeError {
    ShapeError {
        kind,
        message,
        field,
        offset,
        block: None,
    }
}
impl From<WireError> for ShapeError {
    fn from(value: WireError) -> Self {
        err(
            ShapeErrorKind::Wire,
            value.message,
            value.field,
            value.offset,
        )
    }
}
#[derive(Clone, Copy)]
struct Span {
    start: u32,
    len: u32,
}
impl Span {
    const EMPTY: Self = Self { start: 0, len: 0 };
}
impl Span {
    fn bytes(self, wire: &[u8]) -> Result<&[u8], ShapeError> {
        wire.get(self.start as usize..self.start as usize + self.len as usize)
            .ok_or_else(|| {
                err(
                    ShapeErrorKind::Wire,
                    "internal span",
                    0,
                    self.start as usize,
                )
            })
    }
}
#[derive(Clone, Copy)]
enum Value {
    Number(u64),
    Bytes(Span),
    Fixed,
}
struct Field {
    number: u32,
    offset: usize,
    value: Value,
}
impl Field {
    fn number(&self) -> Result<u64, ShapeError> {
        match self.value {
            Value::Number(n) => Ok(n),
            _ => Err(err(
                ShapeErrorKind::Wire,
                "scalar shape",
                self.number,
                self.offset,
            )),
        }
    }
    fn span(&self) -> Result<Span, ShapeError> {
        match self.value {
            Value::Bytes(s) => Ok(s),
            _ => Err(err(
                ShapeErrorKind::Wire,
                "bytes shape",
                self.number,
                self.offset,
            )),
        }
    }
}
struct Fields<'a> {
    reader: Reader<'a>,
    stats: WireStats,
}
impl<'a> Fields<'a> {
    fn new(wire: &'a [u8], span: Span) -> Result<Self, ShapeError> {
        Ok(Self {
            reader: Reader::new(span.bytes(wire)?, span.start as usize),
            stats: WireStats::default(),
        })
    }
    fn next(&mut self) -> Result<Option<Field>, ShapeError> {
        if self.reader.done() {
            return Ok(None);
        }
        let (number, kind, offset) = self.reader.tag(&mut self.stats)?;
        let value = match kind {
            0 => Value::Number(self.reader.varint()?),
            2 => {
                let (b, start) = self.reader.delimited()?;
                Value::Bytes(Span {
                    start: start as u32,
                    len: b.len() as u32,
                })
            }
            1 => {
                self.reader.take(8)?;
                Value::Fixed
            }
            5 => {
                self.reader.take(4)?;
                Value::Fixed
            }
            _ => {
                return Err(err(
                    ShapeErrorKind::Wire,
                    "unsupported wire kind",
                    number,
                    offset,
                ));
            }
        };
        Ok(Some(Field {
            number,
            offset,
            value,
        }))
    }
}
fn required<T>(value: Option<T>, field: u32) -> Result<T, ShapeError> {
    value.ok_or_else(|| err(ShapeErrorKind::Presence, "raw field presence", field, 0))
}
#[derive(Clone, Copy)]
struct ReplicaSlot {
    ip: Span,
    host: Span,
    uuid: Span,
    port: u16,
    storage_type: u8,
    storage_id: Span,
    cached: bool,
}
impl ReplicaSlot {
    const EMPTY: Self = Self {
        ip: Span::EMPTY,
        host: Span::EMPTY,
        uuid: Span::EMPTY,
        port: 0,
        storage_type: 0,
        storage_id: Span::EMPTY,
        cached: false,
    };
}
#[derive(Clone, Copy)]
pub struct BlockShapeSlot {
    pool: Span,
    block_id: u64,
    gs: u64,
    offset: u64,
    length: u64,
    identifier: Span,
    password: Span,
    service: Span,
    replicas: [ReplicaSlot; 8],
    replica_count: usize,
}
impl BlockShapeSlot {
    pub const EMPTY: Self = Self {
        pool: Span::EMPTY,
        block_id: 0,
        gs: 0,
        offset: 0,
        length: 0,
        identifier: Span::EMPTY,
        password: Span::EMPTY,
        service: Span::EMPTY,
        replicas: [ReplicaSlot::EMPTY; 8],
        replica_count: 0,
    };
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapeScratchRequirements {
    pub block_slots: usize,
    pub duplicate_order_slots: usize,
    pub scratch_bytes: usize,
    pub block_slot_alignment: usize,
    pub duplicate_order_alignment: usize,
}
pub fn closed_shape_scratch(
    checked: &WireCheckedResponse<'_>,
) -> Result<ShapeScratchRequirements, ShapeError> {
    let count = checked.stats().blocks;
    let bytes = core::mem::size_of::<BlockShapeSlot>()
        .checked_add(core::mem::size_of::<u16>())
        .and_then(|n| n.checked_mul(count))
        .ok_or_else(|| err(ShapeErrorKind::Capacity, "scratch arithmetic", 0, 0))?;
    Ok(ShapeScratchRequirements {
        block_slots: count,
        duplicate_order_slots: count,
        scratch_bytes: bytes,
        block_slot_alignment: core::mem::align_of::<BlockShapeSlot>(),
        duplicate_order_alignment: core::mem::align_of::<u16>(),
    })
}
pub enum LocatedFileShape<'wire, 'scratch> {
    Absent,
    Closed(ClosedFileShape<'wire, 'scratch>),
}
pub struct ClosedFileShape<'wire, 'scratch> {
    wire: &'wire [u8],
    slots: &'scratch [BlockShapeSlot],
    tail: Option<&'scratch BlockShapeSlot>,
    file_id: u64,
    length: u64,
    mtime: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockContentView<'a> {
    pub pool_id: &'a str,
    pub block_id: u64,
    pub generation_stamp: u64,
    pub offset: u64,
    pub length: u64,
}
pub struct FileContentView<'a> {
    wire: &'a [u8],
    file_id: u64,
    length: u64,
    mtime: u64,
    slots: &'a [BlockShapeSlot],
}
impl FileContentView<'_> {
    pub fn file_id(&self) -> u64 {
        self.file_id
    }
    pub fn length(&self) -> u64 {
        self.length
    }
    pub fn modification_time(&self) -> u64 {
        self.mtime
    }
    pub fn block_count(&self) -> usize {
        self.slots.len()
    }
    pub fn block(&self, ordinal: usize) -> Option<BlockContentView<'_>> {
        let b = self.slots.get(ordinal)?;
        Some(BlockContentView {
            pool_id: core::str::from_utf8(b.pool.bytes(self.wire).ok()?).ok()?,
            block_id: b.block_id,
            generation_stamp: b.gs,
            offset: b.offset,
            length: b.length,
        })
    }
}
impl ClosedFileShape<'_, '_> {
    /// The redundant wire tail is separately bounded/validated, never content.
    pub fn redundant_tail_access(&self) -> Option<BlockAccessView<'_>> {
        let slot = self.tail?;
        Some(BlockAccessView {
            wire: self.wire,
            slot,
            identifier: slot.identifier.bytes(self.wire).ok()?,
            password: slot.password.bytes(self.wire).ok()?,
            service: core::str::from_utf8(slot.service.bytes(self.wire).ok()?).ok()?,
        })
    }
    pub fn access(&self, ordinal: usize) -> Option<BlockAccessView<'_>> {
        let slot = self.slots.get(ordinal)?;
        Some(BlockAccessView {
            wire: self.wire,
            slot,
            identifier: slot.identifier.bytes(self.wire).ok()?,
            password: slot.password.bytes(self.wire).ok()?,
            service: core::str::from_utf8(slot.service.bytes(self.wire).ok()?).ok()?,
        })
    }
    pub fn same_file_content(&self, other: &ClosedFileShape<'_, '_>) -> bool {
        (self.file_id, self.length, self.mtime, self.slots.len())
            == (other.file_id, other.length, other.mtime, other.slots.len())
            && self
                .slots
                .iter()
                .zip(other.slots)
                .all(|(a, b)| same_block(a, b, self.wire, other.wire) == Ok(true))
    }
    pub fn content(&self) -> FileContentView<'_> {
        FileContentView {
            wire: self.wire,
            file_id: self.file_id,
            length: self.length,
            mtime: self.mtime,
            slots: self.slots,
        }
    }
}
/// Check one immutable response's exact-cohort closed-file shape. No authority or payment.
/// The shape cannot outlive its wire, even with caller-owned long-lived scratch:
/// ```compile_fail
/// use prisena_hdfs_source_kernel::*;
/// fn escape_wire<'s>(slots: &'s mut [BlockShapeSlot], order: &'s mut [u16])
///     -> LocatedFileShape<'static, 's> {
///     let wire = [4,8,7,16,0,0];
///     let checked = preflight_get_located_file_info(NnLogicalLength::check(6).unwrap(), &wire, 7).unwrap();
///     observe_closed_file(checked, slots, order).unwrap()
/// }
/// ```
/// Nor can it escape its scratch, even if the checked wire lives longer:
/// ```compile_fail
/// use prisena_hdfs_source_kernel::*;
/// fn escape_scratch<'w>(checked: WireCheckedResponse<'w>) -> LocatedFileShape<'w, 'static> {
///     let mut slots = [BlockShapeSlot::EMPTY; 3];
///     let mut order = [0; 3];
///     observe_closed_file(checked, &mut slots, &mut order).unwrap()
/// }
/// ```
/// Token-bearing values intentionally do not implement Debug:
/// ```compile_fail
/// use prisena_hdfs_source_kernel::*;
/// fn dump(shape: ClosedFileShape<'_, '_>) { std::println!("{:?}", shape); }
/// ```
pub fn observe_closed_file<'wire, 'scratch>(
    checked: WireCheckedResponse<'wire>,
    block_slots: &'scratch mut [BlockShapeSlot],
    duplicate_order: &'scratch mut [u16],
) -> Result<LocatedFileShape<'wire, 'scratch>, ShapeError> {
    observe_closed_file_with_tokens(checked, block_slots, duplicate_order, true)
}

/// The Host has the same content/location/presence checks as a Reader. Its
/// required TokenProto must be explicitly empty, never a retained read token.
pub(crate) fn observe_host_closed_file<'wire, 'scratch>(
    checked: WireCheckedResponse<'wire>,
    block_slots: &'scratch mut [BlockShapeSlot],
    duplicate_order: &'scratch mut [u16],
) -> Result<LocatedFileShape<'wire, 'scratch>, ShapeError> {
    observe_closed_file_with_tokens(checked, block_slots, duplicate_order, false)
}

fn observe_closed_file_with_tokens<'wire, 'scratch>(
    checked: WireCheckedResponse<'wire>,
    block_slots: &'scratch mut [BlockShapeSlot],
    duplicate_order: &'scratch mut [u16],
    need_block_token: bool,
) -> Result<LocatedFileShape<'wire, 'scratch>, ShapeError> {
    let Some(wire) = checked.file_status_wire() else {
        return Ok(LocatedFileShape::Absent);
    };
    let req = closed_shape_scratch(&checked)?;
    if block_slots.len() < req.block_slots || duplicate_order.len() < req.duplicate_order_slots {
        return Err(err(ShapeErrorKind::Capacity, "caller scratch", 0, 0));
    }
    let mut fields = Fields::new(
        wire,
        Span {
            start: 0,
            len: wire.len() as u32,
        },
    )?;
    let (
        mut file_id,
        mut length,
        mut mtime,
        mut replication,
        mut blocksize,
        mut flags,
        mut locations,
    ) = (None, None, None, None, None, None, None);
    while let Some(f) = fields.next()? {
        match f.number {
            1 if f.number()? != 2 => {
                return Err(err(
                    ShapeErrorKind::Unsupported,
                    "regular file required",
                    1,
                    f.offset,
                ));
            }
            3 => length = Some(f.number()?),
            7 => mtime = Some(f.number()?),
            9 => {
                return Err(err(
                    ShapeErrorKind::Unsupported,
                    "symlink field",
                    9,
                    f.offset,
                ));
            }
            10 => replication = Some(f.number()?),
            11 => blocksize = Some(f.number()?),
            12 => locations = Some(f.span()?),
            13 => file_id = Some(f.number()?),
            18 => flags = Some(f.number()?),
            _ => {}
        }
    }
    let (file_id, length, mtime) = (
        required(file_id, 13)?,
        required(length, 3)?,
        required(mtime, 7)?,
    );
    if file_id == 0 {
        return Err(err(ShapeErrorKind::Identity, "nonzero File ID", 13, 0));
    }
    if !(1..=32767).contains(&required(replication, 10)?) || required(blocksize, 11)? == 0 {
        return Err(err(
            ShapeErrorKind::Unsupported,
            "replication or blocksize",
            10,
            0,
        ));
    }
    if required(flags, 18)? & !1 != 0 {
        return Err(err(ShapeErrorKind::Unsupported, "file flags", 18, 0));
    }
    let mut loc = Fields::new(wire, required(locations, 12)?)?;
    let (mut file_length, mut uc, mut complete, mut tail) = (None, None, None, None);
    let mut count = 0;
    while let Some(f) = loc.next()? {
        match f.number {
            1 => file_length = Some(f.number()?),
            2 => {
                let b = parse_block(wire, f.span()?, need_block_token).map_err(|mut e| {
                    e.block = Some(count);
                    e
                })?;
                let slot = block_slots
                    .get_mut(count)
                    .ok_or_else(|| err(ShapeErrorKind::Capacity, "block scratch", 2, f.offset))?;
                *slot = b;
                count += 1;
            }
            4 => tail = Some(parse_block(wire, f.span()?, need_block_token)?),
            3 => uc = Some(f.number()?),
            5 => complete = Some(f.number()?),
            _ => {}
        }
    }
    if required(uc, 3)? != 0 {
        return Err(err(ShapeErrorKind::Unsupported, "under construction", 3, 0));
    }
    if required(file_length, 1)? != length {
        return Err(err(ShapeErrorKind::Coverage, "visible lengths", 1, 0));
    }
    let complete = required(complete, 5)?;
    if length == 0 {
        if count != 0 || tail.is_some() {
            return Err(err(ShapeErrorKind::Coverage, "empty vector and tail", 2, 0));
        }
    } else {
        if count == 0 || complete != 1 {
            return Err(err(
                ShapeErrorKind::Coverage,
                "complete nonempty vector",
                5,
                0,
            ));
        }
        let mut end = 0;
        for (ordinal, b) in block_slots[..count].iter().enumerate() {
            if b.offset != end {
                let mut e = err(ShapeErrorKind::Coverage, "contiguous offset", 2, 0);
                e.block = Some(ordinal);
                return Err(e);
            }
            end = end
                .checked_add(b.length)
                .filter(|n| *n <= i64::MAX as u64)
                .ok_or_else(|| err(ShapeErrorKind::Coverage, "coverage arithmetic", 4, 0))?;
        }
        if end != length {
            return Err(err(
                ShapeErrorKind::Coverage,
                "complete file coverage",
                1,
                0,
            ));
        }
        let tail = required(tail, 4)?;
        if !same_block(&block_slots[count - 1], &tail, wire, wire)? {
            return Err(err(ShapeErrorKind::Coverage, "tail content", 4, 0));
        }
        reject_duplicates(&block_slots[..count], &mut duplicate_order[..count], wire)?;
    }
    // Preflight included the separate tail in the required scratch count.
    // Reuse that already paid slot; never allocate a boxed tail or append it to
    // the content vector. This also keeps the borrowed wrapper small.
    if let Some(tail) = tail {
        let slot = block_slots
            .get_mut(count)
            .ok_or_else(|| err(ShapeErrorKind::Capacity, "tail scratch", 4, 0))?;
        *slot = tail;
    }
    let (slots, remaining) = block_slots.split_at(count);
    Ok(LocatedFileShape::Closed(ClosedFileShape {
        wire,
        slots,
        tail: tail.map(|_| &remaining[0]),
        file_id,
        length,
        mtime,
    }))
}

fn parse_block(
    wire: &[u8],
    span: Span,
    need_block_token: bool,
) -> Result<BlockShapeSlot, ShapeError> {
    let mut b = BlockShapeSlot::EMPTY;
    let mut fields = Fields::new(wire, span)?;
    let (mut extended, mut offset, mut corrupt, mut token) = (None, None, None, None);
    let (mut cache_count, mut type_count, mut id_count) = (0, 0, 0);
    while let Some(f) = fields.next()? {
        match f.number {
            1 => extended = Some(f.span()?),
            2 => offset = Some(f.number()?),
            3 => {
                let n = b.replica_count;
                if n == 8 {
                    return Err(err(ShapeErrorKind::Access, "replica count", 3, f.offset));
                }
                let node = parse_node(wire, f.span()?)?;
                b.replicas[n] = ReplicaSlot {
                    ip: node.ip,
                    host: node.host,
                    uuid: node.uuid,
                    port: node.port,
                    ..b.replicas[n]
                };
                b.replica_count += 1;
            }
            4 => corrupt = Some(f.number()?),
            5 => token = Some(f.span()?),
            6 | 7 => {
                let mut values = [0u64; 8];
                let n = scalar_values(wire, &f, &mut values)?;
                for value in &values[..n] {
                    let index = if f.number == 6 {
                        &mut cache_count
                    } else {
                        &mut type_count
                    };
                    if *index == 8 {
                        return Err(err(
                            ShapeErrorKind::Access,
                            "parallel count",
                            f.number,
                            f.offset,
                        ));
                    }
                    if f.number == 6 {
                        b.replicas[*index].cached = *value != 0;
                    } else {
                        if *value == 5 {
                            return Err(err(
                                ShapeErrorKind::Unsupported,
                                "PROVIDED storage",
                                7,
                                f.offset,
                            ));
                        }
                        b.replicas[*index].storage_type = *value as u8;
                    }
                    *index += 1;
                }
            }
            8 => {
                if id_count == 8 {
                    return Err(err(ShapeErrorKind::Access, "storage ID count", 8, f.offset));
                }
                let id = f.span()?;
                if id.len == 0 {
                    return Err(err(ShapeErrorKind::Access, "empty storage ID", 8, f.offset));
                }
                b.replicas[id_count].storage_id = id;
                id_count += 1;
            }
            _ => {}
        }
    }
    b.offset = required(offset, 2)?;
    if required(corrupt, 4)? != 0 || b.replica_count == 0 {
        return Err(err(
            ShapeErrorKind::Access,
            "unreadable block",
            3,
            span.start as usize,
        ));
    }
    if cache_count != b.replica_count
        || (type_count != 0 && type_count != b.replica_count)
        || (id_count != 0 && id_count != b.replica_count)
    {
        return Err(err(
            ShapeErrorKind::Access,
            "parallel array cardinality",
            6,
            span.start as usize,
        ));
    }
    let mut eb = Fields::new(wire, required(extended, 1)?)?;
    let (mut pool, mut id, mut gs, mut length) = (None, None, None, None);
    while let Some(f) = eb.next()? {
        match f.number {
            1 => pool = Some(f.span()?),
            2 => id = Some(f.number()?),
            3 => gs = Some(f.number()?),
            4 => length = Some(f.number()?),
            _ => {}
        }
    }
    b.pool = required(pool, 1)?;
    b.block_id = required(id, 2)?;
    b.gs = required(gs, 3)?;
    b.length = required(length, 4)?;
    if b.pool.len == 0 || b.block_id == 0 || b.gs == 0 {
        return Err(err(
            ShapeErrorKind::Identity,
            "block identity",
            1,
            span.start as usize,
        ));
    }
    if b.length == 0 {
        return Err(err(
            ShapeErrorKind::Coverage,
            "positive block length",
            4,
            span.start as usize,
        ));
    }
    let mut tf = Fields::new(wire, required(token, 5)?)?;
    let (mut identifier, mut password, mut kind, mut service) = (None, None, None, None);
    while let Some(f) = tf.next()? {
        match f.number {
            1 => identifier = Some(f.span()?),
            2 => password = Some(f.span()?),
            3 => kind = Some(f.span()?),
            4 => service = Some(f.span()?),
            _ => {}
        }
    }
    b.identifier = required(identifier, 1)?;
    b.password = required(password, 2)?;
    b.service = required(service, 4)?;
    let kind = required(kind, 3)?.bytes(wire)?;
    let valid_token = if need_block_token {
        b.identifier.len != 0 && b.password.len == 32 && kind == b"HDFS_BLOCK_TOKEN"
    } else {
        b.identifier.len == 0 && b.password.len == 0 && kind.is_empty() && b.service.len == 0
    };
    if !valid_token {
        return Err(err(
            ShapeErrorKind::Access,
            "block token shape",
            5,
            span.start as usize,
        ));
    }
    for i in 0..b.replica_count {
        for j in 0..i {
            if b.replicas[i].uuid.bytes(wire)? == b.replicas[j].uuid.bytes(wire)? {
                return Err(err(
                    ShapeErrorKind::Access,
                    "duplicate replica UUID",
                    3,
                    span.start as usize,
                ));
            }
        }
    }
    Ok(b)
}
fn scalar_values(wire: &[u8], field: &Field, values: &mut [u64; 8]) -> Result<usize, ShapeError> {
    if let Value::Number(n) = field.value {
        values[0] = n;
        return Ok(1);
    }
    let span = field.span()?;
    let mut reader = Reader::new(span.bytes(wire)?, span.start as usize);
    let mut count = 0;
    while !reader.done() {
        if count == 8 {
            return Err(err(
                ShapeErrorKind::Access,
                "packed values",
                field.number,
                field.offset,
            ));
        }
        values[count] = reader.varint()?;
        count += 1;
    }
    Ok(count)
}
fn parse_node(wire: &[u8], span: Span) -> Result<ReplicaSlot, ShapeError> {
    let mut fields = Fields::new(wire, span)?;
    let mut id = None;
    while let Some(f) = fields.next()? {
        if f.number == 1 {
            id = Some(f.span()?);
        }
    }
    let mut fields = Fields::new(wire, required(id, 1)?)?;
    let (mut ip, mut host, mut uuid, mut port) = (None, None, None, None);
    while let Some(f) = fields.next()? {
        match f.number {
            1 => ip = Some(f.span()?),
            2 => host = Some(f.span()?),
            3 => uuid = Some(f.span()?),
            4 => port = Some(f.number()?),
            _ => {}
        }
    }
    let (ip, host, uuid, port) = (
        required(ip, 1)?,
        required(host, 2)?,
        required(uuid, 3)?,
        required(port, 4)?,
    );
    if ip.len == 0 || host.len == 0 || uuid.len == 0 || port == 0 {
        return Err(err(
            ShapeErrorKind::Access,
            "replica identity or port",
            4,
            span.start as usize,
        ));
    }
    Ok(ReplicaSlot {
        ip,
        host,
        uuid,
        port: port as u16,
        ..ReplicaSlot::EMPTY
    })
}
fn same_block(
    a: &BlockShapeSlot,
    b: &BlockShapeSlot,
    aw: &[u8],
    bw: &[u8],
) -> Result<bool, ShapeError> {
    Ok(
        (a.block_id, a.gs, a.offset, a.length) == (b.block_id, b.gs, b.offset, b.length)
            && a.pool.bytes(aw)? == b.pool.bytes(bw)?,
    )
}
fn reject_duplicates(
    slots: &[BlockShapeSlot],
    order: &mut [u16],
    wire: &[u8],
) -> Result<(), ShapeError> {
    for (i, n) in order.iter_mut().enumerate() {
        *n = i as u16;
    }
    fn compare(
        a: u16,
        b: u16,
        slots: &[BlockShapeSlot],
        wire: &[u8],
    ) -> Result<core::cmp::Ordering, ShapeError> {
        let (a, b) = (&slots[a as usize], &slots[b as usize]);
        Ok(a.pool
            .bytes(wire)?
            .cmp(b.pool.bytes(wire)?)
            .then(a.block_id.cmp(&b.block_id)))
    }
    fn sift(
        order: &mut [u16],
        mut root: usize,
        end: usize,
        slots: &[BlockShapeSlot],
        wire: &[u8],
    ) -> Result<(), ShapeError> {
        loop {
            let left = root * 2 + 1;
            if left >= end {
                return Ok(());
            }
            let mut larger = left;
            if left + 1 < end && compare(order[left], order[left + 1], slots, wire)?.is_lt() {
                larger = left + 1;
            }
            if !compare(order[root], order[larger], slots, wire)?.is_lt() {
                return Ok(());
            }
            order.swap(root, larger);
            root = larger;
        }
    }
    for root in (0..order.len() / 2).rev() {
        sift(order, root, order.len(), slots, wire)?;
    }
    for end in (1..order.len()).rev() {
        order.swap(0, end);
        sift(order, 0, end, slots, wire)?;
    }
    for pair in order.windows(2) {
        if compare(pair[0], pair[1], slots, wire)?.is_eq() {
            let mut e = err(
                ShapeErrorKind::Identity,
                "duplicate pool and block ID",
                2,
                0,
            );
            e.block = Some(pair[1] as usize);
            return Err(e);
        }
    }
    Ok(())
}

pub struct BlockTokenView<'a> {
    identifier: &'a [u8],
    password: &'a [u8],
    service: &'a str,
}
impl BlockTokenView<'_> {
    pub fn identifier(&self) -> &[u8] {
        self.identifier
    }
    pub fn password(&self) -> &[u8] {
        self.password
    }
    pub fn kind(&self) -> &'static str {
        "HDFS_BLOCK_TOKEN"
    }
    pub fn service(&self) -> &str {
        self.service
    }
}
pub struct BlockAccessView<'a> {
    wire: &'a [u8],
    slot: &'a BlockShapeSlot,
    identifier: &'a [u8],
    password: &'a [u8],
    service: &'a str,
}
impl BlockAccessView<'_> {
    pub fn token(&self) -> BlockTokenView<'_> {
        BlockTokenView {
            identifier: self.identifier,
            password: self.password,
            service: self.service,
        }
    }
    pub fn replica_count(&self) -> usize {
        self.slot.replica_count
    }
    pub fn replica(&self, ordinal: usize) -> Option<ReplicaView<'_>> {
        let r = self
            .slot
            .replicas
            .get(ordinal)
            .filter(|_| ordinal < self.slot.replica_count)?;
        Some(ReplicaView {
            ip: core::str::from_utf8(r.ip.bytes(self.wire).ok()?).ok()?,
            host: core::str::from_utf8(r.host.bytes(self.wire).ok()?).ok()?,
            uuid: core::str::from_utf8(r.uuid.bytes(self.wire).ok()?).ok()?,
            transfer_port: r.port,
            cached: r.cached,
            storage_type: if r.storage_type == 0 {
                None
            } else {
                Some(r.storage_type)
            },
            storage_id: if r.storage_id.len == 0 {
                None
            } else {
                Some(core::str::from_utf8(r.storage_id.bytes(self.wire).ok()?).ok()?)
            },
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReplicaView<'a> {
    pub ip: &'a str,
    pub host: &'a str,
    pub uuid: &'a str,
    pub transfer_port: u16,
    pub cached: bool,
    pub storage_type: Option<u8>,
    pub storage_id: Option<&'a str>,
}
