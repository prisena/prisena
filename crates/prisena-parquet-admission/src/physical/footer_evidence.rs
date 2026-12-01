//! Allocation-free declarations borrowed from one already checked footer.
//!
//! No source callback, reader, owner clone or statistics materializer is exposed.
//! All views borrow the preparation, so its original metadata/source permits
//! remain live. Copying any borrowed evidence is the caller's separate bill.

use parquet::basic::{CompressionCodec, ConvertedType, Encoding, LogicalType, Repetition, Type};
use parquet::file::metadata::{ColumnChunkMetaData, ParquetMetaData, RowGroupMetaData};
use parquet::schema::types::Type as SchemaType;
use std::ops::Range;

/// Coverage of encoding, column and size statistics in this checked metadata.
/// This never describes whether the original file contains those statistics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FooterStatisticsCoverage {
    /// The checked constructor deliberately skipped all three statistics kinds.
    NotCaptured,
}

/// Footer declarations only; counts are not decoded or table-logical rows.
/// Every index is local to this borrowed preparation, not a member identity.
#[derive(Clone, Copy)]
pub struct FooterEvidence<'a> {
    metadata: &'a ParquetMetaData,
    source_length: u64,
    footer_start: u64,
}

impl<'a> FooterEvidence<'a> {
    // Only the range preparation supplies this already validated geometry.
    pub(super) fn new(
        metadata: &'a ParquetMetaData,
        source_length: u64,
        footer_start: u64,
    ) -> Self {
        Self {
            metadata,
            source_length,
            footer_start,
        }
    }

    /// The exact immutable length used by the original range preparation.
    pub fn source_length(&self) -> u64 {
        self.source_length
    }

    /// Absolute footer body, excluding the length/magic trailer. This is
    /// provenance geometry, not permission to read an arbitrary source range.
    pub fn footer_body_range(&self) -> Range<u64> {
        self.footer_start..self.source_length - 8
    }

    /// File-format version recorded in the checked footer.
    pub fn version(&self) -> i32 {
        self.metadata.file_metadata().version()
    }

    /// The file's physical row declaration, before any table interpretation.
    pub fn declared_rows(&self) -> i64 {
        self.metadata.file_metadata().num_rows()
    }

    /// Borrow the optional writer description without copying or formatting.
    pub fn created_by(&self) -> Option<&'a str> {
        self.metadata.file_metadata().created_by()
    }

    /// Number of actual Row Group records retained from this footer.
    pub fn row_group_count(&self) -> usize {
        self.metadata.num_row_groups()
    }

    /// Borrow the checked physical schema root, including an empty file's root.
    pub fn schema(&self) -> FooterSchemaNode<'a> {
        FooterSchemaNode {
            node: self.metadata.file_metadata().schema_descr().root_schema(),
        }
    }

    /// Borrow a local Row Group; an out-of-range index returns no evidence.
    pub fn row_group(&self, index: usize) -> Option<FooterRowGroup<'a>> {
        self.metadata
            .row_groups()
            .get(index)
            .map(|group| FooterRowGroup { group })
    }
}

/// A checked physical schema node, without a cloneable schema/Field Arc.
/// Annotations are the published schema's representation: Parquet may derive
/// a legacy converted annotation from a logical annotation during construction.
/// This view does not reconstruct absent raw Thrift-field presence or ordering.
#[derive(Clone, Copy)]
pub struct FooterSchemaNode<'a> {
    node: &'a SchemaType,
}

impl<'a> FooterSchemaNode<'a> {
    /// Borrow the physical source name, independently of a table logical name.
    pub fn name(&self) -> &'a str {
        self.node.name()
    }

    /// Primitive physical type; groups have no primitive type.
    pub fn physical_type(&self) -> Option<Type> {
        match self.node {
            SchemaType::PrimitiveType { physical_type, .. } => Some(*physical_type),
            SchemaType::GroupType { .. } => None,
        }
    }

    /// Optional repetition; the message root retains its absent repetition.
    pub fn repetition(&self) -> Option<Repetition> {
        let info = self.node.get_basic_info();
        info.has_repetition().then(|| info.repetition())
    }

    /// Preserve a field's optional ID without inventing a positional ID.
    pub fn field_id(&self) -> Option<i32> {
        let info = self.node.get_basic_info();
        info.has_id().then(|| info.id())
    }

    /// The published schema's legacy annotation, including its NONE sentinel.
    pub fn converted_type(&self) -> ConvertedType {
        self.node.get_basic_info().converted_type()
    }

    /// Borrow the published logical annotation; never call its cloning getter.
    pub fn logical_type(&self) -> Option<&'a LogicalType> {
        self.node.get_basic_info().logical_type_ref()
    }

    /// Number of direct children; a primitive has none.
    pub fn child_count(&self) -> usize {
        match self.node {
            SchemaType::GroupType { fields, .. } => fields.len(),
            SchemaType::PrimitiveType { .. } => 0,
        }
    }

    /// Borrow a direct child. Primitive/out-of-range access returns no node.
    pub fn child(&self, index: usize) -> Option<Self> {
        match self.node {
            SchemaType::GroupType { fields, .. } => fields.get(index).map(|node| Self { node }),
            SchemaType::PrimitiveType { .. } => None,
        }
    }
}

/// One real Row Group's footer declarations, preserving its optional ordinal.
#[derive(Clone, Copy)]
pub struct FooterRowGroup<'a> {
    group: &'a RowGroupMetaData,
}

impl<'a> FooterRowGroup<'a> {
    /// Physical rows declared by this Row Group, not rows observed at EOF.
    pub fn declared_rows(&self) -> i64 {
        self.group.num_rows()
    }

    /// The Row Group's declared total uncompressed bytes.
    pub fn declared_uncompressed_bytes(&self) -> i64 {
        self.group.total_byte_size()
    }

    /// Sum of the local chunks' declared compressed sizes, computed without
    /// allocation. This is not an observed read count or a separate raw field.
    pub fn sum_declared_compressed_bytes(&self) -> i64 {
        self.group.compressed_size()
    }

    /// Preserve the optional source ordinal, without substituting this index.
    /// Parquet 60 states it as an `i32`, which admits more than 32,767 groups.
    pub fn ordinal(&self) -> Option<i32> {
        self.group.ordinal()
    }

    /// Preserve the source's optional Row Group offset.
    pub fn declared_file_offset(&self) -> Option<i64> {
        self.group.file_offset()
    }

    /// Number of local Column Chunk records.
    pub fn column_count(&self) -> usize {
        self.group.num_columns()
    }

    /// Borrow a local Column Chunk; an out-of-range index returns no evidence.
    pub fn column(&self, index: usize) -> Option<FooterColumn<'a>> {
        self.group
            .columns()
            .get(index)
            .map(|column| FooterColumn { column })
    }
}

/// One checked Column Chunk's declarations. Offsets retain their declared
/// meaning; they are not observed Page boundaries or a read capability.
#[derive(Clone, Copy)]
pub struct FooterColumn<'a> {
    column: &'a ColumnChunkMetaData,
}

impl<'a> FooterColumn<'a> {
    /// Borrow existing physical path components; no joined String is created.
    pub fn path(&self) -> &'a [String] {
        self.column.column_path().parts()
    }

    /// Primitive physical type from this chunk's checked descriptor.
    pub fn physical_type(&self) -> Type {
        self.column.column_type()
    }

    /// The chunk's declared codec; no codec constructor is invoked.
    pub fn codec(&self) -> CompressionCodec {
        self.column.compression_codec()
    }

    /// The published metadata's declared encoding set. Its fixed bitmask
    /// iterator preserves neither raw list order nor duplicate encodings.
    pub fn encodings(&self) -> impl Iterator<Item = Encoding> + '_ {
        self.column.encodings()
    }

    /// Number of declared values, including physical null/level interpretation.
    pub fn declared_values(&self) -> i64 {
        self.column.num_values()
    }

    /// Declared compressed size, not actual delivered bytes.
    pub fn declared_compressed_bytes(&self) -> i64 {
        self.column.compressed_size()
    }

    /// Declared uncompressed size, not measured decoded allocation.
    pub fn declared_uncompressed_bytes(&self) -> i64 {
        self.column.uncompressed_size()
    }

    /// Declared Data Page offset, without claiming an observed Page header.
    pub fn declared_data_page_offset(&self) -> i64 {
        self.column.data_page_offset()
    }

    /// Preserve the optional declared dictionary offset, including its absence.
    pub fn declared_dictionary_page_offset(&self) -> Option<i64> {
        self.column.dictionary_page_offset()
    }

    /// The deprecated ColumnMetaData offset. Its inconsistent historical
    /// interpretation is not promoted to a validated Page or metadata extent.
    pub fn declared_metadata_offset(&self) -> i64 {
        self.column.file_offset()
    }

    /// Statistics were skipped, even when the original source has statistics.
    pub fn statistics_coverage(&self) -> FooterStatisticsCoverage {
        FooterStatisticsCoverage::NotCaptured
    }
}
