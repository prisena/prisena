//! Public borrowed evidence from a captured value with its original loans.
//! No ParquetSubject, metadata/Schema/Field Arc, Bytes or reader is extracted.
use super::{CaptureAllocations, FundedCapture, ParquetCaptureFunding, Result};
use crate::{
    ColumnChunk, ParquetOverview, ParquetPage, ParquetStructureCounts, ParquetSubject, RowGroup,
};
use datafusion::parquet::basic::{ConvertedType, LogicalType, Repetition, Type as PhysicalType};
use datafusion::parquet::schema::types::Type;
use std::path::Path;

struct CapturedSubject {
    // All real metadata/structure/Bytes allocations drop before the external
    // journal in FundedCapture. Raw nested Arcs stay inaccessible to consumers.
    subject: ParquetSubject,
    overview: ParquetOverview,
}
/// One context-free retained capture. Private strong aliases keep the SAME
/// original loans through last value Drop, after source/Job acknowledgement.
/// It deliberately has no Deref, legacy-subject conversion or raw-Arc getter.
/// Later source/live/Query operations need their own actual original resources.
pub struct FundedParquetSubject<L> {
    capture: FundedCapture<CapturedSubject, L>,
}
impl<L> Clone for FundedParquetSubject<L> {
    fn clone(&self) -> Self {
        Self {
            capture: self.capture.clone(),
        }
    }
}
impl<L> FundedParquetSubject<L> {
    pub fn overview(&self) -> &ParquetOverview {
        &self.capture.value().overview
    }
    pub fn path(&self) -> &Path {
        self.capture.value().subject.path()
    }
    pub fn structure_counts(&self) -> ParquetStructureCounts {
        self.capture.value().subject.structure_counts()
    }
    /// Existing semantic retained measure remains distinct from actual original
    /// requested-allocation ownership. Neither value is a process/RSS bound.
    pub fn semantic_retained_bytes(&self) -> u64 {
        self.capture.value().subject.retained_bytes()
    }
    pub fn requested_bytes(&self) -> usize {
        self.capture.requested_bytes()
    }
    pub fn row_groups(&self) -> &[RowGroup] {
        &self.capture.value().subject.structure.row_groups
    }
    pub fn column_chunks(&self, row: usize) -> Option<&[ColumnChunk]> {
        self.capture
            .value()
            .subject
            .structure
            .column_chunks
            .get(row)
            .map(Vec::as_slice)
    }
    pub fn pages(&self, row: usize, column: usize) -> Option<&[ParquetPage]> {
        self.capture
            .value()
            .subject
            .structure
            .page_inventories
            .get(row)?
            .get(column)
            .map(|inventory| inventory.pages())
    }
    pub fn schema(&self) -> CapturedSchemaNode<'_> {
        CapturedSchemaNode {
            node: self
                .capture
                .value()
                .subject
                .metadata
                .file_metadata()
                .schema(),
        }
    }
    // Borrowed Strings/models may be copied only under the consuming operation's
    // separate current bill. They expose no shared raw metadata/schema storage.
}
/// A schema node view with no cloneable Type/Field/Schema Arc. LogicalType text
/// is borrowed evidence; cloning that value is a new caller-owned allocation.
#[derive(Clone, Copy)]
pub struct CapturedSchemaNode<'a> {
    node: &'a Type,
}
impl<'a> CapturedSchemaNode<'a> {
    pub fn name(self) -> &'a str {
        self.node.name()
    }
    pub fn physical_type(self) -> Option<PhysicalType> {
        match self.node {
            Type::PrimitiveType { physical_type, .. } => Some(*physical_type),
            _ => None,
        }
    }
    pub fn converted_type(self) -> ConvertedType {
        self.node.get_basic_info().converted_type()
    }
    pub fn logical_type(self) -> Option<&'a LogicalType> {
        self.node.get_basic_info().logical_type_ref()
    }
    pub fn repetition(self) -> Option<Repetition> {
        let info = self.node.get_basic_info();
        info.has_repetition().then(|| info.repetition())
    }
    pub fn field_id(self) -> Option<i32> {
        let info = self.node.get_basic_info();
        info.has_id().then(|| info.id())
    }
    pub fn children(self) -> impl ExactSizeIterator<Item = CapturedSchemaNode<'a>> + 'a {
        let fields = match self.node {
            Type::GroupType { fields, .. } => fields.as_slice(),
            _ => &[],
        };
        fields.iter().map(|node| CapturedSchemaNode {
            node: node.as_ref(),
        })
    }
}
/// Crate-private final assembly only, after every metadata/arena/overview
/// allocation has been covered by this same original journal. This is not a
/// public constructor from an arbitrary legacy Subject or an amount/flag.
pub(super) fn finish_capture<C: ParquetCaptureFunding>(
    subject: ParquetSubject,
    overview: ParquetOverview,
    journal: CaptureAllocations<'_, C>,
) -> Result<FundedParquetSubject<C::Loan>, C> {
    let capture = journal.seal(CapturedSubject { subject, overview })?;
    Ok(FundedParquetSubject { capture })
}
