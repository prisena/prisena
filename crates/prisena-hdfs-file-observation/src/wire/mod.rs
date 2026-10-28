//! Bounded wire preflight, not HDFS source admission.
//!
//! The library has no allocator, I/O, unsafe code or runtime dependencies. Its
//! caller must separately pay for and bound the already-assembled input buffer.

pub const MAX_NN_LOGICAL_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WireErrorKind {
    Length,
    Malformed,
    Limit,
    Required,
    Duplicate,
    Type,
    Number,
    Correlation,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WireError {
    pub kind: WireErrorKind,
    pub message: &'static str,
    pub field: u32,
    pub offset: usize,
}

impl core::fmt::Display for WireError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "HDFS wire {:?}: {} field {} at byte {}",
            self.kind, self.message, self.field, self.offset
        )
    }
}
impl core::error::Error for WireError {}

#[derive(Clone, Copy, Debug)]
pub struct NnLogicalLength(usize);
impl NnLogicalLength {
    /// Check the advertised u32 payload length before allocating/reassembling it.
    /// The four-byte network length prefix is excluded; header and body are included.
    pub fn check(advertised: u32) -> Result<Self, WireError> {
        let n = advertised as usize;
        if n > MAX_NN_LOGICAL_BYTES {
            return Err(WireError {
                kind: WireErrorKind::Length,
                message: "logical response",
                field: 0,
                offset: 0,
            });
        }
        Ok(Self(n))
    }
    pub fn bytes(self) -> usize {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WireStats {
    pub fields: usize,
    pub repeated_elements: usize,
    pub leaf_bytes: usize,
    pub max_depth: usize,
    pub blocks: usize,
    pub locations: usize,
    pub token_bytes: usize,
}

/// The input passed only this module's finite wire/count checks. No source authority.
/// Wire bytes may contain block passwords. Deliberately has no Debug implementation.
pub struct WireCheckedResponse<'a> {
    header: &'a [u8],
    body: &'a [u8],
    status: Option<&'a [u8]>,
    stats: WireStats,
}
impl<'a> WireCheckedResponse<'a> {
    pub fn header_wire(&self) -> &'a [u8] {
        self.header
    }
    pub fn body_wire(&self) -> &'a [u8] {
        self.body
    }
    pub fn file_status_wire(&self) -> Option<&'a [u8]> {
        self.status
    }
    pub fn stats(&self) -> WireStats {
        self.stats
    }
}

/// Check one logical response from the explicit GetLocatedFileInfo RPC.
///
/// Input excludes the network u32 length prefix and contains one delimited RPC
/// response header followed by one delimited application response. The caller
/// must check the advertised length *before* allocating/reassembling that input.
/// This function performs no allocation and grants no file/source authority.
///
/// The resulting token cannot outlive its immutable input, including secrets:
/// ```compile_fail
/// use prisena_hdfs_source_kernel::{NnLogicalLength, WireCheckedResponse,
///     preflight_get_located_file_info};
/// fn invalid() -> WireCheckedResponse<'static> {
///     let bytes = [4, 8, 7, 16, 0, 0];
///     preflight_get_located_file_info(NnLogicalLength::check(6).unwrap(), &bytes, 7).unwrap()
/// }
/// ```
pub fn preflight_get_located_file_info<'a>(
    length: NnLogicalLength,
    logical: &'a [u8],
    expected_call_id: u32,
) -> Result<WireCheckedResponse<'a>, WireError> {
    if logical.len() != length.0 {
        return Err(error(
            WireErrorKind::Length,
            "logical response length mismatch",
            0,
            0,
        ));
    }
    let mut frame = Reader::new(logical, 0);
    let (header, header_base) = frame.delimited()?;
    let mut stats = WireStats {
        max_depth: 1,
        ..WireStats::default()
    };
    visit_header(
        Reader::new(header, header_base),
        expected_call_id,
        &mut stats,
    )?;
    let (body, body_base) = frame.delimited()?;
    if !frame.done() {
        return Err(error(
            WireErrorKind::Malformed,
            "trailing logical response",
            0,
            frame.offset(),
        ));
    }
    let mut response = Reader::new(body, body_base);
    let mut seen = 0;
    let mut status = None;
    while !response.done() {
        let (field, wire, offset) = response.tag(&mut stats)?;
        if field == 1 {
            singular(&mut seen, field, offset)?;
            expect_wire(wire, 2, field, offset)?;
            let (bytes, base) = response.delimited()?;
            visit_message(Reader::new(bytes, base), Schema::FileStatus, 2, &mut stats)?;
            status = Some(bytes);
        } else {
            skip_unknown(&mut response, field, wire, offset, &mut stats)?;
        }
    }
    Ok(WireCheckedResponse {
        header,
        body,
        status,
        stats,
    })
}

fn error(kind: WireErrorKind, message: &'static str, field: u32, offset: usize) -> WireError {
    WireError {
        kind,
        message,
        field,
        offset,
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    base: usize,
}
impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8], base: usize) -> Self {
        Self {
            bytes,
            pos: 0,
            base,
        }
    }
    fn done(&self) -> bool {
        self.pos == self.bytes.len()
    }
    fn offset(&self) -> usize {
        self.base + self.pos
    }
    fn varint(&mut self) -> Result<u64, WireError> {
        let offset = self.offset();
        let mut value = 0u64;
        for shift in (0..70).step_by(7) {
            let byte = *self
                .bytes
                .get(self.pos)
                .ok_or_else(|| error(WireErrorKind::Malformed, "truncated varint", 0, offset))?;
            self.pos += 1;
            if shift == 63 && byte > 1 {
                return Err(error(
                    WireErrorKind::Malformed,
                    "overflowing varint",
                    0,
                    offset,
                ));
            }
            value |= u64::from(byte & 127) << shift;
            if byte < 128 {
                return Ok(value);
            }
        }
        Err(error(
            WireErrorKind::Malformed,
            "overflowing varint",
            0,
            offset,
        ))
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], WireError> {
        let offset = self.offset();
        let end = self
            .pos
            .checked_add(n)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| error(WireErrorKind::Malformed, "truncated field", 0, offset))?;
        let bytes = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(bytes)
    }
    fn delimited(&mut self) -> Result<(&'a [u8], usize), WireError> {
        let length = self.varint()?;
        let n = usize::try_from(length)
            .map_err(|_| error(WireErrorKind::Length, "length conversion", 0, self.offset()))?;
        let base = self.offset();
        Ok((self.take(n)?, base))
    }
    fn tag(&mut self, stats: &mut WireStats) -> Result<(u32, u8, usize), WireError> {
        let offset = self.offset();
        stats.fields += 1;
        if stats.fields > 262_144 {
            return Err(error(WireErrorKind::Limit, "field work", 0, offset));
        }
        let tag = self.varint()?;
        let field = u32::try_from(tag >> 3)
            .ok()
            .filter(|n| *n > 0 && *n <= 0x1fff_ffff)
            .ok_or_else(|| error(WireErrorKind::Malformed, "invalid field number", 0, offset))?;
        Ok((field, (tag & 7) as u8, offset))
    }
}

fn expect_wire(wire: u8, expected: u8, field: u32, offset: usize) -> Result<(), WireError> {
    if wire != expected {
        return Err(error(WireErrorKind::Type, "wire type", field, offset));
    }
    Ok(())
}
fn repeated(stats: &mut WireStats, field: u32, offset: usize) -> Result<(), WireError> {
    stats.repeated_elements += 1;
    if stats.repeated_elements > 65_536 {
        return Err(error(
            WireErrorKind::Limit,
            "repeated elements",
            field,
            offset,
        ));
    }
    Ok(())
}
fn leaf(stats: &mut WireStats, n: usize, field: u32, offset: usize) -> Result<(), WireError> {
    stats.leaf_bytes += n;
    if stats.leaf_bytes > MAX_NN_LOGICAL_BYTES {
        return Err(error(
            WireErrorKind::Limit,
            "aggregate leaf bytes",
            field,
            offset,
        ));
    }
    Ok(())
}
fn skip_unknown(
    reader: &mut Reader<'_>,
    field: u32,
    wire: u8,
    offset: usize,
    stats: &mut WireStats,
) -> Result<(), WireError> {
    // Conservatively charge each unknown occurrence as an element as well as a field.
    repeated(stats, field, offset)?;
    match wire {
        0 => {
            reader.varint()?;
        }
        1 => {
            reader.take(8)?;
        }
        2 => {
            let (bytes, _) = reader.delimited()?;
            leaf(stats, bytes.len(), field, offset)?;
        }
        5 => {
            reader.take(4)?;
        }
        _ => {
            return Err(error(
                WireErrorKind::Unsupported,
                "groups or invalid wire type",
                field,
                offset,
            ));
        }
    }
    Ok(())
}
fn singular(seen: &mut u64, field: u32, offset: usize) -> Result<(), WireError> {
    let bit = 1u64 << field;
    if *seen & bit != 0 {
        return Err(error(
            WireErrorKind::Duplicate,
            "singular field",
            field,
            offset,
        ));
    }
    *seen |= bit;
    Ok(())
}
fn require(
    seen: u64,
    fields: &[u32],
    message: &'static str,
    offset: usize,
) -> Result<(), WireError> {
    for field in fields {
        if seen & (1u64 << field) == 0 {
            return Err(error(WireErrorKind::Required, message, *field, offset));
        }
    }
    Ok(())
}
fn visit_header(
    mut reader: Reader<'_>,
    expected: u32,
    stats: &mut WireStats,
) -> Result<(), WireError> {
    let mut seen = 0;
    while !reader.done() {
        let (field, wire, offset) = reader.tag(stats)?;
        if !(1..=10).contains(&field) {
            skip_unknown(&mut reader, field, wire, offset, stats)?;
            continue;
        }
        singular(&mut seen, field, offset)?;
        match field {
            4 | 5 | 7 | 10 => {
                if field == 4 || field == 5 {
                    return Err(error(
                        WireErrorKind::Correlation,
                        "RPC success with error metadata",
                        field,
                        offset,
                    ));
                }
                expect_wire(wire, 2, field, offset)?;
                let (bytes, _) = reader.delimited()?;
                leaf(stats, bytes.len(), field, offset)?;
                if bytes.len() > 4096 {
                    return Err(error(
                        WireErrorKind::Limit,
                        "RPC metadata bytes",
                        field,
                        offset,
                    ));
                }
                if field == 10 {
                    return Err(error(
                        WireErrorKind::Unsupported,
                        "router state",
                        field,
                        offset,
                    ));
                }
            }
            _ => {
                expect_wire(wire, 0, field, offset)?;
                let value = reader.varint()?;
                if field != 9 && value > u64::from(u32::MAX) {
                    return Err(error(
                        WireErrorKind::Number,
                        "RPC scalar conversion",
                        field,
                        offset,
                    ));
                }
                if field == 1 && value != u64::from(expected) {
                    return Err(error(
                        WireErrorKind::Correlation,
                        "RPC call ID",
                        field,
                        offset,
                    ));
                }
                if field == 2 && value != 0 {
                    return Err(error(
                        WireErrorKind::Unsupported,
                        "RPC unsuccessful status",
                        field,
                        offset,
                    ));
                }
                if field == 6 {
                    return Err(error(
                        WireErrorKind::Unsupported,
                        "RPC success with error detail",
                        field,
                        offset,
                    ));
                }
            }
        }
    }
    require(seen, &[1, 2], "RPC header", reader.offset())
}

#[derive(Clone, Copy)]
enum Schema {
    FileStatus,
    Permission,
    LocatedBlocks,
    Block,
    ExtendedBlock,
    NodeInfo,
    NodeId,
    Token,
}
#[derive(Clone, Copy)]
enum Scalar {
    U32,
    U16,
    U64,
    SignedLength,
    Bool,
    FileType,
    Children,
    AdminState,
    StorageType,
}
#[derive(Clone, Copy)]
enum Kind {
    Scalar(Scalar),
    Bytes { max: usize, utf8: bool },
    Message(Schema),
    Packed(Scalar),
    Unsupported,
}
#[derive(Clone, Copy)]
struct Spec {
    kind: Kind,
    repeated: bool,
}
fn one(kind: Kind) -> Spec {
    Spec {
        kind,
        repeated: false,
    }
}
fn many(kind: Kind) -> Spec {
    Spec {
        kind,
        repeated: true,
    }
}
fn spec(schema: Schema, field: u32) -> Option<Spec> {
    use Kind::{Bytes, Message, Packed, Scalar as S, Unsupported};
    use Scalar::{AdminState, Bool, Children, FileType, SignedLength, StorageType, U16, U32, U64};
    Some(match schema {
        Schema::FileStatus => one(match field {
            1 => S(FileType),
            2 | 9 => Bytes {
                max: 4096,
                utf8: false,
            },
            3 | 7 | 8 | 11 | 13 => S(SignedLength),
            4 => Message(Schema::Permission),
            5 | 6 | 19 => Bytes {
                max: 4096,
                utf8: true,
            },
            10 => S(U16),
            16 | 18 => S(U32),
            12 => Message(Schema::LocatedBlocks),
            14 => S(Children),
            15 | 17 => Unsupported,
            _ => return None,
        }),
        Schema::Permission => one(match field {
            1 => S(U16),
            _ => return None,
        }),
        Schema::LocatedBlocks => match field {
            1 => one(S(SignedLength)),
            2 => many(Message(Schema::Block)),
            3 | 5 => one(S(Bool)),
            4 => one(Message(Schema::Block)),
            6 | 7 => one(Unsupported),
            _ => return None,
        },
        Schema::Block => match field {
            1 => one(Message(Schema::ExtendedBlock)),
            2 => one(S(SignedLength)),
            3 => many(Message(Schema::NodeInfo)),
            4 => one(S(Bool)),
            5 => one(Message(Schema::Token)),
            6 => many(Packed(Bool)),
            7 => many(Packed(StorageType)),
            8 => many(Bytes {
                max: 4096,
                utf8: true,
            }),
            9 | 10 => one(Unsupported),
            _ => return None,
        },
        Schema::ExtendedBlock => one(match field {
            1 => Bytes {
                max: 4096,
                utf8: true,
            },
            2 | 3 => S(U64),
            4 => S(SignedLength),
            _ => return None,
        }),
        Schema::NodeInfo => one(match field {
            1 => Message(Schema::NodeId),
            2..=6 | 9 | 11..=13 | 15 | 16 => S(U64),
            7 | 17 => S(U32),
            8 | 14 | 18 => Bytes {
                max: 4096,
                utf8: true,
            },
            10 => S(AdminState),
            _ => return None,
        }),
        Schema::NodeId => one(match field {
            1 | 2 => Bytes {
                max: 255,
                utf8: true,
            },
            3 => Bytes {
                max: 4096,
                utf8: true,
            },
            4..=7 => S(U16),
            _ => return None,
        }),
        Schema::Token => one(match field {
            1 => Bytes {
                max: 4096,
                utf8: false,
            },
            2 => Bytes {
                max: 1024,
                utf8: false,
            },
            3 | 4 => Bytes {
                max: 1024,
                utf8: true,
            },
            _ => return None,
        }),
    })
}
fn required(schema: Schema) -> &'static [u32] {
    match schema {
        Schema::FileStatus => &[1, 2, 3, 4, 5, 6, 7, 8, 12, 13],
        Schema::Permission => &[1],
        Schema::LocatedBlocks => &[1, 3, 5],
        Schema::Block => &[1, 2, 4, 5],
        Schema::ExtendedBlock => &[1, 2, 3, 4],
        Schema::NodeInfo => &[1],
        Schema::NodeId => &[1, 2, 3, 4, 5, 6],
        Schema::Token => &[1, 2, 3, 4],
    }
}
fn scalar(value: u64, kind: Scalar, field: u32, offset: usize) -> Result<(), WireError> {
    let valid = match kind {
        Scalar::U32 => value <= u64::from(u32::MAX),
        Scalar::U16 => value <= u64::from(u16::MAX),
        Scalar::U64 => true,
        Scalar::SignedLength => value <= i64::MAX as u64,
        Scalar::Bool => value <= 1,
        Scalar::FileType => (1..=3).contains(&value),
        Scalar::AdminState => value <= 4,
        Scalar::StorageType => (1..=6).contains(&value),
        Scalar::Children => value <= i32::MAX as u64 || value >= u64::MAX - i32::MAX as u64,
    };
    if !valid {
        return Err(error(
            WireErrorKind::Number,
            "native scalar conversion",
            field,
            offset,
        ));
    }
    Ok(())
}
fn visit_message(
    mut reader: Reader<'_>,
    schema: Schema,
    depth: usize,
    stats: &mut WireStats,
) -> Result<(), WireError> {
    if depth > 16 {
        return Err(error(
            WireErrorKind::Limit,
            "message depth",
            0,
            reader.offset(),
        ));
    }
    stats.max_depth = stats.max_depth.max(depth);
    let mut seen = 0;
    let mut counts = [0u32; 20];
    while !reader.done() {
        let (field, wire, offset) = reader.tag(stats)?;
        let Some(spec) = spec(schema, field) else {
            skip_unknown(&mut reader, field, wire, offset, stats)?;
            continue;
        };
        if spec.repeated {
            // Packed scalar elements are charged after decoding each element.
            if !matches!(spec.kind, Kind::Packed(_)) {
                repeated(stats, field, offset)?;
                counts[field as usize] += 1;
                if matches!(schema, Schema::Block) && counts[field as usize] > 8 {
                    return Err(error(
                        WireErrorKind::Limit,
                        "per-block array elements",
                        field,
                        offset,
                    ));
                }
            }
        } else {
            singular(&mut seen, field, offset)?;
        }
        match spec.kind {
            Kind::Unsupported => {
                return Err(error(
                    WireErrorKind::Unsupported,
                    "unsupported located-file field",
                    field,
                    offset,
                ));
            }
            Kind::Scalar(kind) => {
                expect_wire(wire, 0, field, offset)?;
                scalar(reader.varint()?, kind, field, offset)?;
            }
            Kind::Bytes { max, utf8 } => {
                expect_wire(wire, 2, field, offset)?;
                let (bytes, _) = reader.delimited()?;
                if bytes.len() > max {
                    return Err(error(WireErrorKind::Limit, "metadata bytes", field, offset));
                }
                leaf(stats, bytes.len(), field, offset)?;
                if matches!(schema, Schema::Token) {
                    stats.token_bytes += bytes.len();
                    if stats.token_bytes > 4 * 1024 * 1024 {
                        return Err(error(
                            WireErrorKind::Limit,
                            "aggregate token bytes",
                            field,
                            offset,
                        ));
                    }
                }
                if utf8 && core::str::from_utf8(bytes).is_err() {
                    return Err(error(
                        WireErrorKind::Malformed,
                        "metadata UTF-8",
                        field,
                        offset,
                    ));
                }
            }
            Kind::Message(child) => {
                expect_wire(wire, 2, field, offset)?;
                if matches!(child, Schema::Block) {
                    stats.blocks += 1;
                    if stats.blocks > 4096 {
                        return Err(error(
                            WireErrorKind::Limit,
                            "block occurrences",
                            field,
                            offset,
                        ));
                    }
                }
                if matches!(child, Schema::NodeInfo) {
                    stats.locations += 1;
                    if stats.locations > 32768 {
                        return Err(error(
                            WireErrorKind::Limit,
                            "location occurrences",
                            field,
                            offset,
                        ));
                    }
                }
                let (bytes, base) = reader.delimited()?;
                visit_message(Reader::new(bytes, base), child, depth + 1, stats)?;
            }
            Kind::Packed(kind) => {
                let mut elements = 0;
                if wire == 2 {
                    let (bytes, base) = reader.delimited()?;
                    let mut packed = Reader::new(bytes, base);
                    while !packed.done() {
                        scalar(packed.varint()?, kind, field, packed.offset())?;
                        repeated(stats, field, offset)?;
                        elements += 1;
                        if elements > 8 {
                            return Err(error(
                                WireErrorKind::Limit,
                                "per-block packed elements",
                                field,
                                offset,
                            ));
                        }
                    }
                } else {
                    expect_wire(wire, 0, field, offset)?;
                    scalar(reader.varint()?, kind, field, offset)?;
                    repeated(stats, field, offset)?;
                    elements = 1;
                }
                // Count values, not encoded packed chunks, including mixed encodings.
                counts[field as usize] += elements;
                if counts[field as usize] > 8 {
                    return Err(error(
                        WireErrorKind::Limit,
                        "per-block array elements",
                        field,
                        offset,
                    ));
                }
            }
        }
    }
    require(
        seen,
        required(schema),
        "located-file message",
        reader.offset(),
    )
}

mod shape;
pub use shape::*;

/// Additional exact request correlation and selected direct-status shape. This
/// follows complete original preflight and allocates nothing. Missing optional
/// response clientId remains absent; an actual value must echo the current UUID.
pub(super) fn selected_correlation(
    checked: &WireCheckedResponse<'_>,
    client_id: &[u8; 16],
) -> Result<(), WireError> {
    let mut header = Reader::new(checked.header_wire(), 0);
    let mut stats = WireStats::default();
    while !header.done() {
        let (field, wire, offset) = header.tag(&mut stats)?;
        match field {
            7 => {
                let (actual, _) = header.delimited()?;
                if actual != client_id {
                    return Err(error(
                        WireErrorKind::Correlation,
                        "RPC client ID",
                        7,
                        offset,
                    ));
                }
            }
            8 | 9 => {
                let value = header.varint()?;
                if (field == 8 && value != 0) || (field == 9 && value > i64::MAX as u64) {
                    return Err(error(
                        WireErrorKind::Correlation,
                        "RPC retry/state",
                        field,
                        offset,
                    ));
                }
            }
            _ => skip_unknown(&mut header, field, wire, offset, &mut stats)?,
        }
    }
    if let Some(status) = checked.file_status_wire() {
        let mut fields = Reader::new(status, 0);
        let mut stats = WireStats::default();
        while !fields.done() {
            let (field, wire, offset) = fields.tag(&mut stats)?;
            if field == 2 {
                let (local_path, _) = fields.delimited()?;
                if !local_path.is_empty() {
                    return Err(error(
                        WireErrorKind::Correlation,
                        "direct status local path",
                        2,
                        offset,
                    ));
                }
            } else if field == 19 {
                return Err(error(
                    WireErrorKind::Unsupported,
                    "alternate namespace",
                    19,
                    offset,
                ));
            } else {
                skip_unknown(&mut fields, field, wire, offset, &mut stats)?;
            }
        }
    }
    Ok(())
}
