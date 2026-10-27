//! Metadata-only authoritative schema and its caller-paid planning quote.
use super::*;
use crate::{PrimitiveType, TimestampUnit};
use arrow_schema::{DataType, Field, Fields, Schema as ArrowSchema, SchemaRef, TimeUnit};
use std::alloc::Layout;

pub(super) fn data_type(kind: PrimitiveType) -> DataType {
    use PrimitiveType::*;
    match kind {
        Null => DataType::Null,
        Boolean => DataType::Boolean,
        Int8 => DataType::Int8,
        Int16 => DataType::Int16,
        Int32 => DataType::Int32,
        Int64 => DataType::Int64,
        UInt8 => DataType::UInt8,
        UInt16 => DataType::UInt16,
        UInt32 => DataType::UInt32,
        UInt64 => DataType::UInt64,
        Float32 => DataType::Float32,
        Float64 => DataType::Float64,
        Utf8 => DataType::Utf8,
        Binary => DataType::Binary,
        Date32 => DataType::Date32,
        Timestamp { unit, utc } => DataType::Timestamp(
            match unit {
                TimestampUnit::Second => TimeUnit::Second,
                TimestampUnit::Millisecond => TimeUnit::Millisecond,
                TimestampUnit::Microsecond => TimeUnit::Microsecond,
                TimestampUnit::Nanosecond => TimeUnit::Nanosecond,
            },
            utc.then(|| Arc::<str>::from("UTC")),
        ),
    }
}

fn arc_bytes<T>() -> Result<usize> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| Error::new(ErrorCode::CapacityExceeded, "schema-layout"))
}

impl TableView<'_> {
    /// Full native-ordinal schema only. The complete base table must be
    /// supported and contain no generated columns, even for a later projection.
    pub fn scan_schema(&self) -> Result<SchemaRef> {
        self.scan_schema_bytes()?;
        let fields: Vec<_> = self
            .table
            .columns
            .as_slice()
            .iter()
            .map(|column| {
                let TypeSupport::Primitive(kind) = column.support else {
                    unreachable!()
                };
                Arc::new(Field::new(
                    metadata_text(&column.name),
                    data_type(kind),
                    true,
                ))
            })
            .collect();
        Ok(Arc::new(ArrowSchema::new(Fields::from(fields))))
    }

    /// Pure planning quote before constructing the schema. The caller must
    /// prepay this and retain its original P through schema/field aliases. This
    /// method grants no allocation credit or source-read authority.
    pub fn scan_schema_bytes(&self) -> Result<usize> {
        if self.table.kind != ObjectKind::BaseTable
            || self
                .table
                .columns
                .as_slice()
                .iter()
                .any(|c| c.generated || matches!(c.support, TypeSupport::Unsupported { .. }))
        {
            return Err(Error::new(
                ErrorCode::UnsupportedRows,
                "whole-table-row-policy",
            ));
        }
        let count = self.table.columns.as_slice().len();
        // Vec<FieldRef> plus Arc<[FieldRef]> overlap during conversion. The
        // prefix and payloads use the pinned Rust1.98 macOS64 Arc source.
        let mut bytes = arc_bytes::<ArrowSchema>()?
            .checked_add(2 * count * std::mem::size_of::<Arc<Field>>())
            .and_then(|n| n.checked_add(2 * std::mem::size_of::<usize>()))
            .ok_or_else(|| Error::new(ErrorCode::CapacityExceeded, "schema-layout"))?;
        for column in self.table.columns.as_slice() {
            bytes = bytes
                .checked_add(arc_bytes::<Field>()?)
                .and_then(|n| n.checked_add(column.name.as_slice().len()))
                // Conservative bounded timezone Arc/string alignment, even
                // when this primitive has no timezone allocation.
                .and_then(|n| n.checked_add(4 * std::mem::size_of::<usize>()))
                .ok_or_else(|| Error::new(ErrorCode::CapacityExceeded, "schema-layout"))?;
        }
        Ok(bytes)
    }
}
