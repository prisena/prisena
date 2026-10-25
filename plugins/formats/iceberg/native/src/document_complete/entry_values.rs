//! Retained Manifest values only. No source read, Query provider or decoder.
use super::*;
use iceberg::spec::{DataFile, Datum, PrimitiveLiteral};

pub const VALUE_WINDOW: usize = 8 * 1024;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EntryCollection {
    ColumnSizes,
    ValueCounts,
    NullCounts,
    NanCounts,
    LowerBounds,
    UpperBounds,
    SplitOffsets,
    EqualityIds,
}
impl EntryCollection {
    pub(super) const ALL: [Self; 8] = [
        Self::ColumnSizes,
        Self::ValueCounts,
        Self::NullCounts,
        Self::NanCounts,
        Self::LowerBounds,
        Self::UpperBounds,
        Self::SplitOffsets,
        Self::EqualityIds,
    ];
    pub(super) fn title(self) -> &'static str {
        match self {
            Self::ColumnSizes => "Retained column sizes",
            Self::ValueCounts => "Retained value counts",
            Self::NullCounts => "Retained null counts",
            Self::NanCounts => "Retained NaN counts",
            Self::LowerBounds => "Retained lower bounds",
            Self::UpperBounds => "Retained upper bounds",
            Self::SplitOffsets => "Retained split offsets",
            Self::EqualityIds => "Retained equality field IDs",
        }
    }
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::ColumnSizes => "column-sizes",
            Self::ValueCounts => "value-counts",
            Self::NullCounts => "null-counts",
            Self::NanCounts => "nan-counts",
            Self::LowerBounds => "lower-bounds",
            Self::UpperBounds => "upper-bounds",
            Self::SplitOffsets => "split-offsets",
            Self::EqualityIds => "equality-ids",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EntryValueKind {
    Path,
    KeyMetadata,
    LowerBound,
    UpperBound,
}
impl EntryValueKind {
    pub(super) fn id(self) -> &'static str {
        match self {
            Self::Path => "path",
            Self::KeyMetadata => "key-metadata",
            Self::LowerBound => "lower",
            Self::UpperBound => "upper",
        }
    }
}
fn file(e: &impl Evidence, occurrence: u32, entry: u32) -> Result<&DataFile, Refusal> {
    let o = e
        .occurrence(occurrence as usize)
        .ok_or(Refusal::UnknownOccurrence)?;
    o.manifest
        .entries()
        .get(entry as usize)
        .map(|v| v.data_file())
        .ok_or(Refusal::InvalidWindow)
}
pub(super) fn available(
    e: &impl Evidence,
    occurrence: u32,
    entry: u32,
    collection: EntryCollection,
) -> bool {
    let Ok(file) = file(e, occurrence, entry) else {
        return false;
    };
    match collection {
        EntryCollection::SplitOffsets => file.split_offsets().is_some(),
        // This getter is invoked only in the prepaid model/view. The quote
        // handles this case without entering available or visit.
        EntryCollection::EqualityIds => file.equality_ids().is_some(),
        _ => true,
    }
}
pub(super) fn equality_copy_bound(e: &impl Evidence, r: Request) -> Result<usize, Refusal> {
    let Section::EntryCollection {
        occurrence, entry, ..
    } = r.complete_section
    else {
        return Err(Refusal::InvalidWindow);
    };
    let o = e
        .occurrence(occurrence as usize)
        .ok_or(Refusal::UnknownOccurrence)?;
    file(e, occurrence, entry)?;
    // Actual immutable captured allocation inventory includes equality_ids'
    // Vec capacity. A clone has len <= that capacity. This upper is separate
    // temporary projection storage, not a second retained capture charge.
    iceberg::spec::checked_records::retained_storage::manifest(o.manifest)
        .map_err(|_| Refusal::InconsistentCapture)
}
pub(super) fn visit(
    e: &impl Evidence,
    occurrence: u32,
    entry: u32,
    collection: EntryCollection,
    emit: &mut impl FnMut(&[Cell<'_>]),
) -> Result<(), Refusal> {
    let file = file(e, occurrence, entry)?;
    let map = match collection {
        EntryCollection::ColumnSizes => Some(file.column_sizes()),
        EntryCollection::ValueCounts => Some(file.value_counts()),
        EntryCollection::NullCounts => Some(file.null_value_counts()),
        EntryCollection::NanCounts => Some(file.nan_value_counts()),
        _ => None,
    };
    if let Some(map) = map {
        // Map order is the immutable retained object's order throughout this
        // Session. No sorted/cloned full inventory is created for one page.
        for (&id, &value) in map {
            emit(&[Cell::Signed(id.into()), Cell::Unsigned(value)]);
        }
    } else {
        match collection {
            EntryCollection::LowerBounds | EntryCollection::UpperBounds => {
                let (map, kind) = if collection == EntryCollection::LowerBounds {
                    (file.lower_bounds(), EntryValueKind::LowerBound)
                } else {
                    (file.upper_bounds(), EntryValueKind::UpperBound)
                };
                for &field_id in map.keys() {
                    emit(&[
                        Cell::Signed(field_id.into()),
                        Cell::Link(
                            "Complete typed bound",
                            Section::EntryValue {
                                occurrence,
                                entry,
                                kind,
                                field_id,
                            },
                        ),
                    ]);
                }
            }
            EntryCollection::SplitOffsets => {
                if let Some(values) = file.split_offsets() {
                    for (index, &value) in values.iter().enumerate() {
                        emit(&[Cell::Unsigned(index as u64), Cell::Signed(value)]);
                    }
                }
            }
            EntryCollection::EqualityIds => {
                if let Some(values) = file.equality_ids() {
                    for (index, value) in values.into_iter().enumerate() {
                        emit(&[Cell::Unsigned(index as u64), Cell::Signed(value.into())]);
                    }
                }
            }
            _ => unreachable!(),
        }
    }
    Ok(())
}
/// Normalized value representation. Borrow Strings/binary directly; numeric
/// bits fit this stack payload and never round through JSON or f64 conversion.
pub(super) enum Payload<'a> {
    Borrowed(&'a [u8]),
    Scalar { bytes: [u8; 16], len: usize },
}
impl Payload<'_> {
    pub(super) fn bytes(&self) -> &[u8] {
        match self {
            Self::Borrowed(v) => v,
            Self::Scalar { bytes, len } => &bytes[..*len],
        }
    }
}
fn numeric(bytes: &[u8]) -> Payload<'static> {
    let mut value = [0; 16];
    value[..bytes.len()].copy_from_slice(bytes);
    Payload::Scalar {
        bytes: value,
        len: bytes.len(),
    }
}
pub(super) fn literal(datum: &Datum) -> Result<Payload<'_>, Refusal> {
    Ok(match datum.literal() {
        PrimitiveLiteral::Boolean(v) => numeric(&[u8::from(*v)]),
        PrimitiveLiteral::Int(v) => numeric(&v.to_le_bytes()),
        PrimitiveLiteral::Long(v) => numeric(&v.to_le_bytes()),
        PrimitiveLiteral::Float(v) => numeric(&v.0.to_bits().to_le_bytes()),
        PrimitiveLiteral::Double(v) => numeric(&v.0.to_bits().to_le_bytes()),
        PrimitiveLiteral::Int128(v) => numeric(&v.to_le_bytes()),
        PrimitiveLiteral::UInt128(v) => numeric(&v.to_le_bytes()),
        PrimitiveLiteral::String(v) => Payload::Borrowed(v.as_bytes()),
        PrimitiveLiteral::Binary(v) => Payload::Borrowed(v),
        PrimitiveLiteral::AboveMax | PrimitiveLiteral::BelowMin => {
            return Err(Refusal::InconsistentCapture);
        }
    })
}
fn payload(
    e: &impl Evidence,
    r: Request,
) -> Result<(Payload<'_>, Option<&Datum>, &'static str), Refusal> {
    let Section::EntryValue {
        occurrence,
        entry,
        kind,
        field_id,
    } = r.complete_section
    else {
        return Err(Refusal::InvalidWindow);
    };
    let f = file(e, occurrence, entry)?;
    match kind {
        EntryValueKind::Path if field_id == 0 => Ok((
            Payload::Borrowed(f.file_path().as_bytes()),
            None,
            "UTF-8 bytes of the retained decoded path",
        )),
        EntryValueKind::KeyMetadata if field_id == 0 => Ok((
            Payload::Borrowed(f.key_metadata().ok_or(Refusal::InvalidWindow)?),
            None,
            "Retained opaque key metadata bytes",
        )),
        EntryValueKind::LowerBound | EntryValueKind::UpperBound => {
            let map = if kind == EntryValueKind::LowerBound {
                f.lower_bounds()
            } else {
                f.upper_bounds()
            };
            let datum = map.get(&field_id).ok_or(Refusal::InvalidWindow)?;
            Ok((
                literal(datum)?,
                Some(datum),
                "Retained normalized bound: UTF-8 or binary bytes; numeric literal bits in little-endian order",
            ))
        }
        _ => Err(Refusal::InvalidWindow),
    }
}
fn window(payload: &Payload<'_>, offset: u32) -> Result<(usize, usize), Refusal> {
    let start = offset as usize;
    let length = payload.bytes().len();
    if start > length || (start == length && start != 0) || !start.is_multiple_of(VALUE_WINDOW) {
        return Err(Refusal::InvalidWindow);
    }
    Ok((start, (start + VALUE_WINDOW).min(length)))
}
pub(super) fn value_budget(e: &impl Evidence, r: Request) -> Result<Budget, Refusal> {
    let (payload, _, _) = payload(e, r)?;
    let (start, end) = window(&payload, r.offset)?;
    let mut b = Budget::default();
    b.shell()?;
    b.storage::<DocumentPageResultV1>(1)?;
    b.storage::<KeyValueRow>(7)?;
    for _ in 0..16 {
        b.text(128)?;
    }
    b.text(CAVEAT.len())?;
    b.text(coverage(e, r.complete_section).len())?;
    b.text(times(end - start, 2)?)?;
    b.storage::<Value>(2)?;
    b.descriptor()?;
    b.descriptor()?;
    Ok(b)
}
pub(super) fn value_page(e: &impl Evidence, r: Request) -> Result<Page, Refusal> {
    let (payload, datum, representation) = payload(e, r)?;
    let bytes = payload.bytes();
    let (start, end) = window(&payload, r.offset)?;
    let mut text = String::with_capacity(2 * (end - start));
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &byte in &bytes[start..end] {
        text.push(HEX[(byte >> 4) as usize] as char);
        text.push(HEX[(byte & 15) as usize] as char);
    }
    let facts = vec![
        KeyValueRow::new("Representation", Value::text(representation)),
        KeyValueRow::new(
            "Logical type",
            datum.map_or_else(
                || Value::absent("Not a typed bound"),
                |v| Value::text(v.data_type().to_string()),
            ),
        ),
        KeyValueRow::new("Retained value bytes", Value::text(bytes.len().to_string())),
        KeyValueRow::new("Window start byte", Value::text(start.to_string())),
        KeyValueRow::new("Window end byte", Value::text(end.to_string())),
        KeyValueRow::new(
            "Evidence",
            Value::text(
                "Continuous hexadecimal of this retained value; not the original OCF member encoding",
            ),
        ),
        KeyValueRow::new("Limits", Value::text(CAVEAT)),
    ];
    let mut actions = Vec::with_capacity(2);
    for offset in [
        (start > 0).then(|| start.saturating_sub(VALUE_WINDOW)),
        (end < bytes.len()).then_some(end),
    ]
    .into_iter()
    .flatten()
    {
        let mut target = descriptor(r.complete_section);
        target.load = operation(request(r.complete_section, offset));
        actions.push(Value::icon_link(
            if offset < start {
                "Previous value bytes"
            } else {
                "Next value bytes"
            },
            LinkTarget::DeferredPage {
                page: Box::new(target),
            },
            "dataFile",
        ));
    }
    Ok(Page {
        id: id(r.complete_section),
        title: title(r.complete_section).into(),
        kind: Some("Retained normalized value".into()),
        icon: Some("dataFile".into()),
        breadcrumbs: vec![Breadcrumb::with_icon(title(r.complete_section), "dataFile")],
        tags: Vec::new(),
        actions,
        blocks: vec![
            Block::KeyValues {
                title: Some("Retained value window".into()),
                rows: facts,
                layout: None,
                tool: None,
                icon: Some("dataFile".into()),
                tone: None,
                provenance: Some(BlockProvenance::DecoderNative),
            },
            Block::Code {
                title: Some("Continuous hexadecimal".into()),
                language: "text".into(),
                text,
                tool: None,
                icon: Some("dataFile".into()),
                tone: None,
                provenance: Some(BlockProvenance::DecoderNative),
            },
        ],
        load: None,
        detail: None,
    })
}
