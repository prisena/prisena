//! Allocation-free protobuf preflight before any Prost materialization.
//! Unknown fields are skipped without allocating; groups, malformed lengths,
//! duplicate singular fields and unsupported encryption are rejected.

use crate::{IndexKind, IndexReadBudget, OrcOpenBudget};

struct Limits {
    max_allocation_bytes: u64,
    max_stripes: usize,
    max_types: usize,
    max_streams: usize,
    max_string_bytes: usize,
    max_index_entries: usize,
    max_positions_per_entry: usize,
    max_positions: usize,
    max_bitmap_bytes: usize,
    allocation_error: &'static str,
}

impl Limits {
    fn for_open(budget: &OrcOpenBudget) -> Self {
        Self {
            max_allocation_bytes: budget.max_decoded_bytes,
            max_stripes: budget.max_stripes,
            max_types: budget.max_types,
            max_streams: budget.max_streams,
            max_string_bytes: budget.max_string_bytes,
            max_index_entries: 0,
            max_positions_per_entry: 0,
            max_positions: 0,
            max_bitmap_bytes: 0,
            allocation_error: "ORC protobuf materialization exceeds the decoded-allocation budget",
        }
    }

    fn for_index(budget: &IndexReadBudget) -> Self {
        Self {
            max_allocation_bytes: budget.max_protobuf_bytes,
            max_stripes: 0,
            max_types: budget.max_bucket_values,
            max_streams: 0,
            max_string_bytes: budget.max_string_bytes,
            max_index_entries: budget.max_entries,
            max_positions_per_entry: budget.max_positions_per_entry,
            max_positions: budget.max_positions,
            max_bitmap_bytes: budget.max_bitmap_bytes,
            allocation_error: "ORC index protobuf materialization exceeds the protobuf-allocation budget",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    PostScript,
    RowIndex,
    RowIndexEntry,
    BloomFilterIndex,
    BloomFilter,
    Footer,
    StripeInformation,
    Type,
    StringPair,
    UserMetadata,
    StripeFooter,
    Stream,
    ColumnEncoding,
    Metadata,
    StripeStatistics,
    ColumnStatistics,
    IntegerStatistics,
    DoubleStatistics,
    StringStatistics,
    BucketStatistics,
    DecimalStatistics,
    DateStatistics,
    BinaryStatistics,
    TimestampStatistics,
    CollectionStatistics,
}

#[derive(Clone, Copy)]
enum Shape {
    Varint(u64),
    Int32,
    Fixed64,
    RepeatedFixed64,
    Bitmap,
    Bytes(bool),
    Packed(u64),
    Message(Kind),
    Unsupported,
}

#[derive(Clone, Copy)]
struct Rule {
    shape: Shape,
    repeated: usize,
}

impl Rule {
    fn one(shape: Shape) -> Self {
        Self { shape, repeated: 1 }
    }

    fn many(shape: Shape, repeated: usize) -> Self {
        Self { shape, repeated }
    }
}

fn rule(kind: Kind, field: u32, budget: &Limits) -> Option<Rule> {
    use Kind::*;
    use Shape::*;
    let u64_value = Rule::one(Varint(u64::MAX));
    let u32_value = Rule::one(Varint(u32::MAX.into()));
    let string = Rule::one(Bytes(true));
    Some(match (kind, field) {
        (RowIndex, 1) => Rule::many(Message(RowIndexEntry), budget.max_index_entries),
        (RowIndexEntry, 1) => Rule::many(Packed(u64::MAX), budget.max_positions_per_entry),
        (RowIndexEntry, 2) => Rule::one(Message(ColumnStatistics)),
        (BloomFilterIndex, 1) => Rule::many(Message(BloomFilter), budget.max_index_entries),
        (BloomFilter, 1) => u32_value,
        (BloomFilter, 2) => Rule::many(RepeatedFixed64, budget.max_bitmap_bytes / 8),
        (BloomFilter, 3) => Rule::one(Bitmap),
        (PostScript, 1 | 3 | 5 | 7) => u64_value,
        (PostScript, 2) => Rule::one(Varint(5)),
        (PostScript, 4) => Rule::many(Packed(u32::MAX.into()), 8),
        (PostScript, 6) => u32_value,
        (PostScript, 8000) => string,
        (Footer, 1 | 2 | 6) => u64_value,
        (Footer, 3) => Rule::many(Message(StripeInformation), budget.max_stripes),
        (Footer, 4) => Rule::many(Message(Type), budget.max_types),
        (Footer, 5) => Rule::many(Message(UserMetadata), budget.max_types),
        (Footer, 7) => Rule::many(Message(ColumnStatistics), budget.max_types),
        (Footer, 8 | 9) => u32_value,
        (Footer, 10) => Rule::one(Unsupported),
        (Footer, 11) => Rule::one(Varint(2)),
        (Footer, 12) => string,
        (StripeInformation, 1..=5) => u64_value,
        (StripeInformation, 6 | 7) => Rule::one(Unsupported),
        (Type, 1) => Rule::one(Varint(18)),
        (Type, 2) => Rule::many(Packed(u32::MAX.into()), budget.max_types),
        (Type, 3) => Rule::many(Bytes(true), budget.max_types),
        (Type, 4..=6) => u32_value,
        (Type, 7) => Rule::many(Message(StringPair), budget.max_types),
        (StringPair, 1 | 2) | (UserMetadata, 1) => string,
        (UserMetadata, 2) => Rule::one(Bytes(false)),
        (StripeFooter, 1) => Rule::many(Message(Stream), budget.max_streams),
        (StripeFooter, 2) => Rule::many(Message(ColumnEncoding), budget.max_types),
        (StripeFooter, 3) => string,
        (StripeFooter, 4) => Rule::one(Unsupported),
        (Stream, 1) => Rule::one(Varint(101)),
        (Stream, 2) => u32_value,
        (Stream, 3) => u64_value,
        (ColumnEncoding, 1) => Rule::one(Varint(3)),
        (ColumnEncoding, 2 | 3) => u32_value,
        (Metadata, 1) => Rule::many(Message(StripeStatistics), budget.max_stripes),
        (StripeStatistics, 1) => Rule::many(Message(ColumnStatistics), budget.max_types),
        (ColumnStatistics, 1 | 11) => u64_value,
        (ColumnStatistics, 2) => Rule::one(Message(IntegerStatistics)),
        (ColumnStatistics, 3) => Rule::one(Message(DoubleStatistics)),
        (ColumnStatistics, 4) => Rule::one(Message(StringStatistics)),
        (ColumnStatistics, 5) => Rule::one(Message(BucketStatistics)),
        (ColumnStatistics, 6) => Rule::one(Message(DecimalStatistics)),
        (ColumnStatistics, 7) => Rule::one(Message(DateStatistics)),
        (ColumnStatistics, 8) => Rule::one(Message(BinaryStatistics)),
        (ColumnStatistics, 9) => Rule::one(Message(TimestampStatistics)),
        (ColumnStatistics, 10) => Rule::one(Varint(1)),
        (ColumnStatistics, 12) => Rule::one(Message(CollectionStatistics)),
        (IntegerStatistics, 1..=3)
        | (StringStatistics, 3)
        | (BinaryStatistics, 1)
        | (TimestampStatistics, 1..=4)
        | (CollectionStatistics, 1..=3) => u64_value,
        (TimestampStatistics, 5 | 6) => Rule::one(Int32),
        (DoubleStatistics, 1..=3) => Rule::one(Fixed64),
        (StringStatistics, 1 | 2 | 4 | 5) | (DecimalStatistics, 1..=3) => string,
        (BucketStatistics, 1) => Rule::many(Packed(u64::MAX), budget.max_types),
        (DateStatistics, 1 | 2) => u32_value,
        _ => return None,
    })
}

fn message_size(kind: Kind) -> usize {
    use orc_rust::proto;
    use std::mem::size_of;
    match kind {
        Kind::RowIndex => size_of::<proto::RowIndex>(),
        Kind::RowIndexEntry => size_of::<proto::RowIndexEntry>(),
        Kind::BloomFilterIndex => size_of::<proto::BloomFilterIndex>(),
        Kind::BloomFilter => size_of::<proto::BloomFilter>(),
        Kind::PostScript => size_of::<proto::PostScript>(),
        Kind::Footer => size_of::<proto::Footer>(),
        Kind::StripeInformation => size_of::<proto::StripeInformation>(),
        Kind::Type => size_of::<proto::Type>(),
        Kind::StringPair => size_of::<proto::StringPair>(),
        Kind::UserMetadata => size_of::<proto::UserMetadataItem>(),
        Kind::StripeFooter => size_of::<proto::StripeFooter>(),
        Kind::Stream => size_of::<proto::Stream>(),
        Kind::ColumnEncoding => size_of::<proto::ColumnEncoding>(),
        Kind::Metadata => size_of::<proto::Metadata>(),
        Kind::StripeStatistics => size_of::<proto::StripeStatistics>(),
        Kind::ColumnStatistics => size_of::<proto::ColumnStatistics>(),
        Kind::IntegerStatistics => size_of::<proto::IntegerStatistics>(),
        Kind::DoubleStatistics => size_of::<proto::DoubleStatistics>(),
        Kind::StringStatistics => size_of::<proto::StringStatistics>(),
        Kind::BucketStatistics => size_of::<proto::BucketStatistics>(),
        Kind::DecimalStatistics => size_of::<proto::DecimalStatistics>(),
        Kind::DateStatistics => size_of::<proto::DateStatistics>(),
        Kind::BinaryStatistics => size_of::<proto::BinaryStatistics>(),
        Kind::TimestampStatistics => size_of::<proto::TimestampStatistics>(),
        Kind::CollectionStatistics => size_of::<proto::CollectionStatistics>(),
    }
}

pub(crate) fn validate(
    bytes: &[u8],
    kind: Kind,
    budget: &OrcOpenBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<u64, String> {
    let limits = Limits::for_open(budget);
    let mut state = State {
        budget: &limits,
        checkpoint,
        allocation: 0,
        fields: 0,
        entries: 0,
        positions: 0,
        bitmap_bytes: 0,
    };
    state.message(bytes, kind, 0)?;
    Ok(state.allocation)
}

pub(crate) fn validate_index(
    bytes: &[u8],
    kind: IndexKind,
    budget: &IndexReadBudget,
    checkpoint: &mut dyn FnMut() -> Result<(), String>,
) -> Result<u64, String> {
    let limits = Limits::for_index(budget);
    let mut state = State {
        budget: &limits,
        checkpoint,
        allocation: 0,
        fields: 0,
        entries: 0,
        positions: 0,
        bitmap_bytes: 0,
    };
    state.message(
        bytes,
        match kind {
            IndexKind::RowIndex => Kind::RowIndex,
            IndexKind::BloomFilter | IndexKind::BloomFilterUtf8 => Kind::BloomFilterIndex,
        },
        0,
    )?;
    Ok(state.allocation)
}

struct State<'a> {
    budget: &'a Limits,
    checkpoint: &'a mut dyn FnMut() -> Result<(), String>,
    allocation: u64,
    fields: u64,
    entries: usize,
    positions: usize,
    bitmap_bytes: usize,
}

impl State<'_> {
    fn charge(&mut self, bytes: u64) -> Result<(), String> {
        self.allocation = self
            .allocation
            .checked_add(bytes)
            .ok_or("ORC protobuf allocation estimate overflows")?;
        if self.allocation > self.budget.max_allocation_bytes {
            return Err(self.budget.allocation_error.into());
        }
        Ok(())
    }

    fn bitmap(&mut self, bytes: usize) -> Result<(), String> {
        self.bitmap_bytes = self
            .bitmap_bytes
            .checked_add(bytes)
            .ok_or("ORC Bloom bitmap size overflows")?;
        if self.bitmap_bytes > self.budget.max_bitmap_bytes {
            return Err("ORC Bloom bitmaps exceed the aggregate bitmap-byte budget".into());
        }
        Ok(())
    }

    fn step(&mut self) -> Result<(), String> {
        self.fields += 1;
        if self.fields % 256 == 1 {
            (self.checkpoint)()?;
        }
        // Even zero-sized repeated messages and unknown fields consume parser
        // work; decoded bytes alone must not admit an unbounded field count.
        if self.fields > 2_000_000 {
            return Err("ORC protobuf exceeds its field-work ceiling".into());
        }
        Ok(())
    }

    fn message(&mut self, mut bytes: &[u8], kind: Kind, depth: usize) -> Result<(), String> {
        if depth > 16 {
            return Err("ORC protobuf exceeds its nested-message depth ceiling".into());
        }
        if matches!(kind, Kind::RowIndexEntry | Kind::BloomFilter) {
            self.entries = self
                .entries
                .checked_add(1)
                .ok_or("ORC index entry count overflows")?;
            if self.entries > self.budget.max_index_entries {
                return Err("ORC index exceeds its entry count budget".into());
            }
        }
        // Use the actual pinned public type's inline size: ColumnStatistics
        // embeds large optional statistics structs. A fourfold charge covers
        // both Vec's initial four-element capacity and subsequent doubling.
        self.charge((message_size(kind) * 4) as u64)?;
        let mut occurrences = [0_usize; 16];
        while !bytes.is_empty() {
            self.step()?;
            let (field, wire) = key(&mut bytes)?;
            let Some(rule) = rule(kind, field, self.budget) else {
                skip(&mut bytes, wire)?;
                continue;
            };
            let slot = if field == 8000 { 15 } else { field as usize };
            if slot >= occurrences.len() {
                return Err("ORC protobuf preflight descriptor is inconsistent".into());
            }
            let count = match rule.shape {
                Shape::Unsupported => return Err("Encrypted ORC metadata is not supported".into()),
                Shape::Varint(max) => {
                    if wire != 0 || varint(&mut bytes)? > max {
                        return Err("ORC protobuf scalar has an invalid wire type or value".into());
                    }
                    1
                }
                Shape::Int32 => {
                    if wire != 0 {
                        return Err("ORC protobuf int32 scalar has an invalid wire type".into());
                    }
                    // Protobuf int32 uses a signed, sign-extended varint;
                    // negative values legitimately occupy ten bytes. Prost's
                    // narrowing cast otherwise discards hostile upper bits.
                    let value = varint(&mut bytes)? as i64;
                    if i32::try_from(value).is_err() {
                        return Err("ORC protobuf int32 scalar exceeds its signed width".into());
                    }
                    1
                }
                Shape::Fixed64 => {
                    if wire != 1 {
                        return Err("ORC protobuf fixed64 has an invalid wire type".into());
                    }
                    take(&mut bytes, 8)?;
                    1
                }
                Shape::RepeatedFixed64 => {
                    let count = if wire == 1 {
                        take(&mut bytes, 8)?;
                        1
                    } else if wire == 2 {
                        let packed = length_delimited(&mut bytes)?;
                        if packed.len() % 8 != 0 {
                            return Err(
                                "ORC Bloom packed fixed64 byte length is not a multiple of eight"
                                    .into(),
                            );
                        }
                        packed.len() / 8
                    } else {
                        return Err("ORC Bloom fixed64 has an invalid wire type".into());
                    };
                    if count > rule.repeated {
                        return Err("ORC Bloom bitmap exceeds its byte budget".into());
                    }
                    self.bitmap(
                        count
                            .checked_mul(8)
                            .ok_or("ORC Bloom bitmap size overflows")?,
                    )?;
                    self.charge(count as u64 * 16)?;
                    count
                }
                Shape::Bitmap => {
                    if wire != 2 {
                        return Err("ORC Bloom bitmap has an invalid wire type".into());
                    }
                    let value = length_delimited(&mut bytes)?;
                    self.bitmap(value.len())?;
                    self.charge(value.len() as u64 * 2 + 128)?;
                    1
                }
                Shape::Bytes(text) => {
                    if wire != 2 {
                        return Err("ORC protobuf bytes/string has an invalid wire type".into());
                    }
                    let value = length_delimited(&mut bytes)?;
                    if value.len() > self.budget.max_string_bytes {
                        return Err(
                            "ORC protobuf bytes/string exceeds the string-byte budget".into()
                        );
                    }
                    if text && std::str::from_utf8(value).is_err() {
                        return Err("ORC protobuf string contains invalid UTF-8".into());
                    }
                    // A repeated String's first allocation may hold four
                    // String slots even when it contains one small value.
                    self.charge(value.len() as u64 * 2 + 128)?;
                    1
                }
                Shape::Packed(max) => {
                    let mut count = 0_usize;
                    if wire == 0 {
                        if varint(&mut bytes)? > max {
                            return Err("ORC protobuf repeated scalar is out of range".into());
                        }
                        count = 1;
                    } else if wire == 2 {
                        let mut packed = length_delimited(&mut bytes)?;
                        while !packed.is_empty() {
                            self.step()?;
                            if varint(&mut packed)? > max {
                                return Err("ORC protobuf packed scalar is out of range".into());
                            }
                            count += 1;
                            if count > rule.repeated {
                                return Err(
                                    "ORC protobuf packed scalar exceeds its count budget".into()
                                );
                            }
                        }
                    } else {
                        return Err("ORC protobuf packed scalar has an invalid wire type".into());
                    }
                    if matches!(kind, Kind::RowIndexEntry) && field == 1 {
                        self.positions = self
                            .positions
                            .checked_add(count)
                            .ok_or("ORC index position count overflows")?;
                        if self.positions > self.budget.max_positions {
                            return Err(
                                "ORC index exceeds its aggregate position count budget".into()
                            );
                        }
                    }
                    self.charge(count as u64 * 16)?;
                    count
                }
                Shape::Message(child) => {
                    if wire != 2 {
                        return Err("ORC protobuf message has an invalid wire type".into());
                    }
                    let value = length_delimited(&mut bytes)?;
                    self.message(value, child, depth + 1)?;
                    1
                }
            };
            occurrences[slot] = occurrences[slot]
                .checked_add(count)
                .ok_or("ORC protobuf repeated-field count overflows")?;
            if occurrences[slot] > rule.repeated {
                return Err("ORC protobuf has a duplicate singular field or exceeds a repeated-field count budget".into());
            }
        }
        Ok(())
    }
}

fn key(bytes: &mut &[u8]) -> Result<(u32, u8), String> {
    let value = varint(bytes)?;
    let field = value >> 3;
    let wire = (value & 7) as u8;
    if field == 0 || field > 0x1fff_ffff || !matches!(wire, 0 | 1 | 2 | 5) {
        return Err("ORC protobuf contains an invalid field key or unsupported group".into());
    }
    Ok((field as u32, wire))
}

fn varint(bytes: &mut &[u8]) -> Result<u64, String> {
    let mut value = 0_u64;
    for shift in (0..70).step_by(7) {
        let byte = *bytes.first().ok_or("ORC protobuf has a truncated varint")?;
        *bytes = &bytes[1..];
        if shift == 63 && byte > 1 {
            return Err("ORC protobuf varint overflows u64".into());
        }
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err("ORC protobuf varint exceeds ten bytes".into())
}

fn take<'a>(bytes: &mut &'a [u8], length: usize) -> Result<&'a [u8], String> {
    let value = bytes
        .get(..length)
        .ok_or("ORC protobuf length exceeds its containing message")?;
    *bytes = &bytes[length..];
    Ok(value)
}

fn length_delimited<'a>(bytes: &mut &'a [u8]) -> Result<&'a [u8], String> {
    let length = usize::try_from(varint(bytes)?)
        .map_err(|_| "ORC protobuf length does not fit this platform")?;
    take(bytes, length)
}

fn skip(bytes: &mut &[u8], wire: u8) -> Result<(), String> {
    match wire {
        0 => {
            varint(bytes)?;
        }
        1 => {
            take(bytes, 8)?;
        }
        2 => {
            length_delimited(bytes)?;
        }
        5 => {
            take(bytes, 4)?;
        }
        _ => return Err("ORC protobuf wire type is unsupported".into()),
    }
    Ok(())
}

pub(crate) fn count_metadata_stripes(mut bytes: &[u8]) -> Result<usize, String> {
    let mut count = 0;
    while !bytes.is_empty() {
        let (field, wire) = key(&mut bytes)?;
        if field == 1 {
            if wire != 2 {
                return Err("ORC stripe statistics have an invalid wire type".into());
            }
            count += 1;
        }
        skip(&mut bytes, wire)?;
    }
    Ok(count)
}

#[cfg(test)]
mod descriptor_compatibility {
    use super::*;
    #[test]
    fn unchanged_metadata_roots_still_preflight() {
        let budget = OrcOpenBudget::default();
        let mut checkpoint = || Ok(());
        for kind in [
            Kind::PostScript,
            Kind::Footer,
            Kind::Metadata,
            Kind::StripeFooter,
        ] {
            validate(&[], kind, &budget, &mut checkpoint).unwrap();
        }
        assert_eq!(count_metadata_stripes(&[]).unwrap(), 0);
    }
}
