//! Same-input Arrow59.3 hint admission before its allocating IPC converter.
//! The profile preserves ordinary supported embedded-hint interpretation;
//! unsupported extension/union/run-end branches refuse before their converter.
use super::{CaptureAllocations, CaptureFundingError, ParquetCaptureFunding, Result, arc_layout};
use datafusion::arrow::{
    datatypes::{DataType, Field},
    ipc,
};
use datafusion::parquet::file::metadata::ParquetMetaData;
use std::alloc::Layout;
use std::sync::Arc;

const MAX_FIELDS: usize = 8192;
const MAX_DEPTH: usize = 32;
// Complete selected formatting/conversion/verifier source bytes, independently
// source-inventoried (not an allocation observation): Parquet schema modules
//179989 + ArrowIPC convert51962 + ArrowSchema datatype52082/field55569 +
// Flatbuffers verifier21865. Every static emitted literal is a substring.
const ERROR_SOURCE_BYTES: usize = 361_467;
#[derive(Default)]
pub(super) struct HintCounts {
    nodes: usize,
    names: usize,
    pairs: usize,
    text: usize,
    zones: usize,
    zone_bytes: usize,
    dictionaries: usize,
}
impl HintCounts {
    pub(super) fn error_workspace<C: ParquetCaptureFunding>(&self) -> Result<Layout, C> {
        // At most three formatted dynamic arguments in these selected error
        // branches, UTF8 Debug expansion6x, scalar signed64 text20. Retain old
        // and new formatter capacities (3x output bound) before constructor.
        let bytes = self
            .names
            .checked_add(self.text)
            .and_then(|n| n.checked_add(self.zone_bytes))
            .and_then(|n| n.checked_mul(6))
            .and_then(|n| n.checked_add(ERROR_SOURCE_BYTES + 20))
            .and_then(|n| n.checked_mul(3))
            .and_then(|n| n.checked_add(ERROR_SOURCE_BYTES))
            .and_then(|n| n.checked_mul(3))
            .ok_or(CaptureFundingError::Layout)?;
        Layout::array::<u8>(bytes).map_err(|_| CaptureFundingError::Layout)
    }
}
fn invalid<E>() -> CaptureFundingError<E> {
    CaptureFundingError::Invalid("arrow-hint-profile")
}
fn add<C: ParquetCaptureFunding>(total: &mut usize, value: usize) -> Result<(), C> {
    *total = total
        .checked_add(value)
        .ok_or(CaptureFundingError::Layout)?;
    Ok(())
}
fn unit(unit: ipc::TimeUnit) -> bool {
    matches!(
        unit,
        ipc::TimeUnit::SECOND
            | ipc::TimeUnit::MILLISECOND
            | ipc::TimeUnit::MICROSECOND
            | ipc::TimeUnit::NANOSECOND
    )
}
fn integer(value: ipc::Int<'_>) -> bool {
    matches!(value.bitWidth(), 8 | 16 | 32 | 64)
}
fn metadata_entry<C: ParquetCaptureFunding>(
    key: &str,
    value: &str,
    count: &mut HintCounts,
) -> Result<(), C> {
    // Extension decoders/normalizers are not in the named first Hint profile.
    if key.starts_with("ARROW:extension:") {
        return Err(invalid());
    }
    add::<C>(&mut count.pairs, 1)?;
    add::<C>(&mut count.text, key.len())?;
    add::<C>(&mut count.text, value.len())
}
fn field<C: ParquetCaptureFunding>(
    input: ipc::Field<'_>,
    depth: usize,
    count: &mut HintCounts,
    funding: &C,
) -> Result<(), C> {
    funding.check_live().map_err(CaptureFundingError::Owner)?;
    add::<C>(&mut count.nodes, 1)?;
    if depth > MAX_DEPTH || count.nodes > MAX_FIELDS {
        return Err(invalid());
    }
    add::<C>(&mut count.names, input.name().unwrap_or_default().len())?;
    if let Some(dictionary) = input.dictionary() {
        if !dictionary.indexType().is_some_and(integer) {
            return Err(invalid());
        }
        add::<C>(&mut count.dictionaries, 1)?;
    }
    if let Some(items) = input.custom_metadata() {
        for item in items {
            if let (Some(key), Some(value)) = (item.key(), item.value()) {
                metadata_entry::<C>(key, value, count)?;
            }
        }
    }
    let children = input.children();
    let child_count = children.map_or(0, |children| children.len());
    let mut nested = false;
    match input.type_type() {
        ipc::Type::Null
        | ipc::Type::Bool
        | ipc::Type::Binary
        | ipc::Type::LargeBinary
        | ipc::Type::BinaryView
        | ipc::Type::Utf8
        | ipc::Type::LargeUtf8
        | ipc::Type::Utf8View => {}
        ipc::Type::Int if input.type_as_int().is_some_and(integer) => {}
        ipc::Type::FloatingPoint
            if input.type_as_floating_point().is_some_and(|v| {
                matches!(
                    v.precision(),
                    ipc::Precision::HALF | ipc::Precision::SINGLE | ipc::Precision::DOUBLE
                )
            }) => {}
        ipc::Type::FixedSizeBinary
            if input
                .type_as_fixed_size_binary()
                .is_some_and(|v| v.byteWidth() >= 0) => {}
        ipc::Type::Date
            if input.type_as_date().is_some_and(|v| {
                matches!(v.unit(), ipc::DateUnit::DAY | ipc::DateUnit::MILLISECOND)
            }) => {}
        ipc::Type::Time
            if input.type_as_time().is_some_and(|v| {
                matches!(
                    (v.bitWidth(), v.unit()),
                    (32, ipc::TimeUnit::SECOND | ipc::TimeUnit::MILLISECOND)
                        | (64, ipc::TimeUnit::MICROSECOND | ipc::TimeUnit::NANOSECOND)
                )
            }) => {}
        ipc::Type::Timestamp => {
            let stamp = input.type_as_timestamp().ok_or_else(invalid)?;
            if !unit(stamp.unit()) {
                return Err(invalid());
            }
            if let Some(zone) = stamp.timezone() {
                add::<C>(&mut count.zones, 1)?;
                add::<C>(&mut count.zone_bytes, zone.len())?;
            }
        }
        ipc::Type::Duration if input.type_as_duration().is_some_and(|v| unit(v.unit())) => {}
        ipc::Type::Interval
            if input.type_as_interval().is_some_and(|v| {
                matches!(
                    v.unit(),
                    ipc::IntervalUnit::YEAR_MONTH
                        | ipc::IntervalUnit::DAY_TIME
                        | ipc::IntervalUnit::MONTH_DAY_NANO
                )
            }) => {}
        ipc::Type::Decimal => {
            let decimal = input.type_as_decimal().ok_or_else(invalid)?;
            let precision = match decimal.bitWidth() {
                32 => 9,
                64 => 18,
                128 => 38,
                256 => 76,
                _ => return Err(invalid()),
            };
            if !(1..=precision).contains(&decimal.precision())
                || i8::try_from(decimal.scale()).is_err()
            {
                return Err(invalid());
            }
        }
        ipc::Type::List | ipc::Type::LargeList | ipc::Type::ListView | ipc::Type::LargeListView => {
            if child_count != 1 {
                return Err(invalid());
            }
            nested = true;
        }
        ipc::Type::FixedSizeList => {
            if child_count != 1
                || !input
                    .type_as_fixed_size_list()
                    .is_some_and(|v| v.listSize() >= 0)
            {
                return Err(invalid());
            }
            nested = true;
        }
        ipc::Type::Struct_ => {
            nested = true;
        }
        ipc::Type::Map => {
            if input.type_as_map().is_none() || child_count != 1 {
                return Err(invalid());
            }
            let entry = children.unwrap().get(0);
            if entry.type_type() != ipc::Type::Struct_
                || entry
                    .children()
                    .is_none_or(|v| v.len() != 2 || v.get(0).nullable())
            {
                return Err(invalid());
            }
            nested = true;
        }
        // Includes unknown union tags and IPC union/run-end decoder branches
        // with additional infallible invariants, which this profile excludes.
        _ => return Err(invalid()),
    }
    if nested {
        if let Some(children) = children {
            for child in children {
                field::<C>(child, depth + 1, count, funding)?;
            }
        }
    } else if child_count != 0 {
        return Err(invalid());
    }
    Ok(())
}

fn digit(value: u8) -> Option<u8> {
    match value {
        b'A'..=b'Z' => Some(value - b'A'),
        b'a'..=b'z' => Some(value - b'a' + 26),
        b'0'..=b'9' => Some(value - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}
/// Canonical Standard alphabet/padding only: a subset of the SAME selected
/// base64 engine. Checked trailing zero bits prevent distinct decoded inputs.
fn decode<C: ParquetCaptureFunding>(
    input: &[u8],
    output: &mut Vec<u8>,
    funding: &C,
) -> Result<(), C> {
    let (chunks, remainder) = input.as_chunks::<4>();
    if input.is_empty() || !remainder.is_empty() {
        return Err(invalid());
    }
    for (index, chunk) in chunks.iter().enumerate() {
        if index.is_multiple_of(1024) {
            funding.check_live().map_err(CaptureFundingError::Owner)?;
        }
        let a = digit(chunk[0]).ok_or_else(invalid)?;
        let b = digit(chunk[1]).ok_or_else(invalid)?;
        let last = (index + 1) * 4 == input.len();
        output.push((a << 2) | (b >> 4));
        if chunk[2] == b'=' {
            if !last || chunk[3] != b'=' || b & 15 != 0 {
                return Err(invalid());
            }
        } else {
            let c = digit(chunk[2]).ok_or_else(invalid)?;
            output.push((b << 4) | (c >> 2));
            if chunk[3] == b'=' {
                if !last || c & 3 != 0 {
                    return Err(invalid());
                }
            } else {
                output.push((c << 6) | digit(chunk[3]).ok_or_else(invalid)?);
            }
        }
    }
    Ok(())
}
struct WorkingBuffer<L> {
    bytes: Vec<u8>,
    _loan: L,
}

pub(super) fn preflight<C: ParquetCaptureFunding>(
    metadata: &ParquetMetaData,
    funding: &C,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<HintCounts, C> {
    let mut count = HintCounts::default();
    let mut hint = None;
    let mut parquet_pairs = 0usize;
    let mut parquet_text = 0usize;
    if let Some(entries) = metadata.file_metadata().key_value_metadata() {
        for entry in entries {
            if let Some(value) = &entry.value {
                add::<C>(&mut parquet_pairs, 1)?;
                add::<C>(&mut parquet_text, entry.key.len())?;
                add::<C>(&mut parquet_text, value.len())?;
                if entry.key == "ARROW:schema" && hint.replace(value.as_str()).is_some() {
                    return Err(invalid());
                }
            }
        }
    }
    if let Some(hint) = hint {
        // STANDARD.decode allocates decoded_len_estimate: 3 per quartet. This
        // temporary admission pass pays its OWN buffer first and drops it
        // before try_new repeats the actual same immutable-input decode.
        let bytes = hint
            .len()
            .checked_div(4)
            .and_then(|n| n.checked_mul(3))
            .ok_or(CaptureFundingError::Layout)?;
        let layout = Layout::array::<u8>(bytes).map_err(|_| CaptureFundingError::Layout)?;
        let loan = funding
            .reserve_working(layout)
            .map_err(CaptureFundingError::Owner)?;
        let mut decoded = Vec::new();
        decoded
            .try_reserve_exact(bytes)
            .map_err(|_| CaptureFundingError::Allocation)?;
        let mut input = WorkingBuffer {
            bytes: decoded,
            _loan: loan,
        };
        decode::<C>(hint.as_bytes(), &mut input.bytes, funding)?;
        let bytes = if input.bytes.len() > 8 && input.bytes[..4] == [255; 4] {
            &input.bytes[8..]
        } else {
            &input.bytes
        };
        // Flatbuffer verification error paths need a separately prepaid
        // source-derived error/trace workspace before this call (caller).
        let message = ipc::root_as_message(bytes).map_err(|_| invalid())?;
        let schema = message.header_as_schema().ok_or_else(invalid)?;
        if schema.endianness() != ipc::Endianness::Little {
            return Err(invalid());
        }
        let fields = schema.fields().ok_or_else(invalid)?;
        for item in fields {
            field::<C>(item, 0, &mut count, funding)?;
        }
        if let Some(items) = schema.custom_metadata() {
            for item in items {
                if let (Some(key), Some(value)) = (item.key(), item.value()) {
                    metadata_entry::<C>(key, value, &mut count)?;
                }
            }
        }
        // The admission decode and its loan both physically retire here.
        drop(input);
        // Actual constructor's second decode is temporary. Keeping its exact
        // extent in the journal is conservative through final value retirement.
        journal.retained(layout)?;
    }
    // parse_key_value_metadata and hint-schema metadata merge coexist with
    // decoded field metadata, including old/new HashMap growth and Strings.
    add::<C>(&mut count.pairs, parquet_pairs)?;
    add::<C>(&mut count.text, parquet_text)?;
    Ok(count)
}

/// Complete selected hint conversion/merge allocations, counted on expanded
/// borrowed nodes, never encoded/footer bytes as a constructor memory quote.
pub(super) fn reserve<C: ParquetCaptureFunding>(
    count: &HintCounts,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<(), C> {
    let slots = count
        .nodes
        .checked_mul(4)
        .ok_or(CaptureFundingError::Layout)?;
    // Vec<Field> 0->4 geometric growth plus old/new overlap, Arc<Field>,
    // temporary Vec<FieldRef> and resulting Fields Arc slice/control. Four
    // copies additionally retain original hint+final converted field overlap.
    for layout in [
        Layout::array::<Field>(slots),
        Layout::array::<Arc<Field>>(slots.checked_mul(2).ok_or(CaptureFundingError::Layout)?),
        Layout::array::<DataType>(
            count
                .dictionaries
                .checked_mul(8)
                .ok_or(CaptureFundingError::Layout)?,
        ),
        Layout::array::<u8>(
            count
                .names
                .checked_add(count.text)
                .and_then(|n| n.checked_mul(4))
                .ok_or(CaptureFundingError::Layout)?,
        ),
    ] {
        journal.retained(layout.map_err(|_| CaptureFundingError::Layout)?)?;
    }
    for layout in [arc_layout::<Field>(), arc_layout::<[usize; 0]>()] {
        let layout = layout.map_err(|_| CaptureFundingError::Layout)?;
        journal.retained(
            Layout::from_size_align(
                layout
                    .size()
                    .checked_mul(slots.checked_add(4).ok_or(CaptureFundingError::Layout)?)
                    .ok_or(CaptureFundingError::Layout)?,
                layout.align(),
            )
            .map_err(|_| CaptureFundingError::Layout)?,
        )?;
    }
    // Hashbrown 7/8 load, minimum4 buckets. Four independently cloned copies
    // of all maps and 2x their geometric old/new backing upper. Combining map
    // counts is safe because each nonempty map's minimum4 is paid per pair.
    let buckets = count
        .pairs
        .checked_mul(8)
        .ok_or(CaptureFundingError::Layout)?;
    let map_bytes = std::mem::size_of::<(String, String)>()
        .checked_mul(buckets)
        .and_then(|n| {
            n.checked_add(
                count
                    .pairs
                    .checked_mul(2 * (16 + std::mem::align_of::<(String, String)>() - 1))?,
            )
        })
        .and_then(|n| n.checked_mul(4))
        .ok_or(CaptureFundingError::Layout)?;
    journal.retained(Layout::array::<u8>(map_bytes).map_err(|_| CaptureFundingError::Layout)?)?;
    let zone_bytes = count
        .zone_bytes
        .checked_add(
            count
                .zones
                .checked_mul(2 * std::mem::size_of::<usize>() + 7)
                .ok_or(CaptureFundingError::Layout)?,
        )
        .and_then(|n| n.checked_mul(4))
        .ok_or(CaptureFundingError::Layout)?;
    journal.retained(Layout::array::<u8>(zone_bytes).map_err(|_| CaptureFundingError::Layout)?)?;
    Ok(())
}

pub(super) fn fixed_source_bounds() -> [usize; 3] {
    [MAX_FIELDS, MAX_DEPTH, ERROR_SOURCE_BYTES]
}
