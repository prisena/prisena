//! Prior-funded display/Schema arena for the separately admitted capture.
use super::arena_summaries::LogicalLabel;
use super::{CaptureAllocations, ParquetCaptureFunding, Result, VectorAllocation};
use crate::{
    ParquetOverview, SchemaField, nonnegative, parquet_logical_family, parquet_physical_family,
};
use datafusion::parquet::basic::{ConvertedType, Repetition, Type as PhysicalType};
use datafusion::parquet::file::metadata::ParquetMetaData;
use datafusion::parquet::schema::types::Type;
use prisena_model::DataTypeFamily;

/// Borrowed provenance is already established by the composing actual source.
/// No String is copied before this capture journal reserves that exact extent.
#[derive(Clone, Copy)]
pub struct CaptureProvenance<'a> {
    pub source_name: &'a str,
    pub source_path: &'a str,
    pub source_revision: &'a str,
    pub modified_at: &'a str,
}
impl CaptureProvenance<'_> {
    pub(super) fn valid(self) -> bool {
        [
            (self.source_name, 1024),
            (self.source_path, 8192),
            (self.source_revision, 1024),
            (self.modified_at, 128),
        ]
        .iter()
        .all(|(v, n)| {
            !v.is_empty()
                && v.len() <= *n
                && v.trim() == *v
                && !v.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}')
        }) && chrono::DateTime::parse_from_rfc3339(self.modified_at).is_ok()
    }
}
#[derive(Clone, Copy)]
pub(super) enum CaptureSession<'a> {
    Generated(u64),
    Native(&'a str),
}
impl CaptureSession<'_> {
    pub(super) fn valid(self) -> bool {
        match self {
            Self::Generated(_) => true,
            Self::Native(id) => {
                !id.is_empty()
                    && id.len() <= 256
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
            }
        }
    }
}
pub(super) fn overview<C: ParquetCaptureFunding>(
    metadata: &ParquetMetaData,
    file_size: u64,
    footer_bytes: u64,
    source: CaptureProvenance<'_>,
    session: CaptureSession<'_>,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<ParquetOverview, C> {
    let file = metadata.file_metadata();
    let mut compressed = 0u64;
    let mut uncompressed = 0u64;
    let mut column_index = false;
    let mut offset_index = false;
    let mut bloom = false;
    let mut codecs = Vec::new();
    let mut codec_allocation = VectorAllocation::default();
    for group in metadata.row_groups() {
        compressed = compressed.saturating_add(nonnegative(group.compressed_size()));
        uncompressed = uncompressed.saturating_add(nonnegative(group.total_byte_size()));
        for column in group.columns() {
            let value = column.compression_codec();
            if !codecs.contains(&value) {
                journal.push(&mut codecs, &mut codec_allocation, value)?;
            }
            column_index |= column.column_index_offset().is_some();
            offset_index |= column.offset_index_offset().is_some();
            bloom |= column.bloom_filter_offset().is_some();
        }
    }
    let mut codec_summary = journal.vec(codecs.len())?;
    for codec in codecs {
        codec_summary.push(journal.formatted(format_args!("{codec:?}"))?);
    }
    codec_summary.sort_unstable();
    let mut warnings = journal.vec(usize::from(!bloom) + usize::from(offset_index))?;
    if !bloom {
        warnings.push(journal.string("No Bloom filter locations are declared in the footer.")?);
    }
    if offset_index {
        warnings.push(journal.string("Offset Index contents were not captured by this original-funded metadata profile; declared locations remain evidence and Page row ranges use bounded page-header evidence where possible.")?);
    }
    let root = file.schema();
    let mut schema = journal.vec(root.get_fields().len())?;
    for field in root.get_fields() {
        schema.push(schema_field(field, field.name(), journal)?);
    }
    let session_id = match session {
        CaptureSession::Generated(number) => {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            journal.formatted(format_args!("session-{nanos:x}-{number:x}"))?
        }
        CaptureSession::Native(id) => journal.string(id)?,
    };
    Ok(ParquetOverview {
        session_id,
        source_name: journal.string(source.source_name)?,
        source_path: journal.string(source.source_path)?,
        source_revision: journal.string(source.source_revision)?,
        file_size,
        parquet_version: journal.formatted(format_args!("{}", file.version()))?,
        created_by: journal.string(file.created_by().unwrap_or("Unknown"))?,
        row_count: nonnegative(file.num_rows()),
        row_group_count: metadata.num_row_groups(),
        leaf_column_count: file.schema_descr().num_columns(),
        compressed_bytes: compressed,
        uncompressed_bytes: uncompressed,
        footer_bytes,
        modified_at: journal.string(source.modified_at)?,
        codec_summary,
        has_column_index: column_index,
        has_offset_index: offset_index,
        has_bloom_filter: bloom,
        schema,
        warnings,
    })
}
fn schema_field<C: ParquetCaptureFunding>(
    field: &Type,
    path: &str,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<SchemaField, C> {
    let info = field.get_basic_info();
    let fields = if field.is_group() {
        field.get_fields()
    } else {
        &[]
    };
    let mut children = journal.vec(fields.len())?;
    for child in fields {
        let path = journal.formatted(format_args!("{path}.{}", child.name()))?;
        children.push(schema_field(child, &path, journal)?);
    }
    let physical = match field {
        Type::PrimitiveType { physical_type, .. } => Some(*physical_type),
        _ => None,
    };
    let logical = if let Some(value) = info.logical_type_ref() {
        journal.formatted(format_args!("{}", LogicalLabel(value)))?
    } else if info.converted_type() != ConvertedType::NONE {
        journal.formatted(format_args!("{:?}", info.converted_type()))?
    } else if field.is_group() {
        journal.string("Struct")?
    } else {
        journal.formatted(format_args!("{:?}", field.get_physical_type()))?
    };
    let physical_label = match field {
        Type::PrimitiveType {
            physical_type: PhysicalType::FIXED_LEN_BYTE_ARRAY,
            type_length,
            ..
        } => journal.formatted(format_args!("FIXED_LEN_BYTE_ARRAY({type_length})"))?,
        Type::PrimitiveType { physical_type, .. } => {
            journal.formatted(format_args!("{physical_type:?}"))?
        }
        Type::GroupType { .. } => journal.string("GROUP")?,
    };
    Ok(SchemaField {
        id: journal.string(path)?,
        name: journal.string(field.name())?,
        logical_type: logical,
        logical_type_family: parquet_logical_family(
            info.logical_type_ref(),
            info.converted_type(),
            physical,
        ),
        physical_type: physical_label,
        physical_type_family: physical.map_or(DataTypeFamily::Nested, parquet_physical_family),
        repetition: journal.formatted(format_args!(
            "{:?}",
            if info.has_repetition() {
                info.repetition()
            } else {
                Repetition::REQUIRED
            }
        ))?,
        field_id: info.has_id().then(|| info.id()),
        children,
    })
}
