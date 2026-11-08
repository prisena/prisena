//! Public borrowed evidence from a captured value with its original loans.
//! No ParquetSubject, metadata/Schema/Field Arc, Bytes or reader is extracted.
use super::{CaptureAllocations, CaptureRetirement, FundedCapture, ParquetCaptureFunding, Result};
use crate::{
    ColumnChunk, ParquetOverview, ParquetPage, ParquetStructureCounts, ParquetSubject, RowGroup,
};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::parquet::arrow::arrow_reader::ArrowReaderMetadata;
use datafusion::parquet::basic::{ConvertedType, LogicalType, Repetition, Type as PhysicalType};
use datafusion::parquet::schema::types::Type;
use std::path::Path;

struct CapturedSubject {
    // This contains the only ArrowReaderMetadata/schema/private ParquetField
    // roots. It drops before the underlying metadata and every original loan.
    arrow: ArrowReaderMetadata,
    // All real metadata/structure/Bytes allocations drop before the external
    // journal in FundedCapture. Raw nested Arcs stay inaccessible to consumers.
    subject: ParquetSubject,
    overview: ParquetOverview,
    column_storage: Vec<crate::LeafColumnStorage>,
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
    /// Named pure Quick Look constructor. It borrows the private Subject only
    /// inside the leaf; the caller supplies its genuine current-callback payer.
    /// No source/reader, raw Subject, metadata/Schema/Field Arc or callback escapes.
    pub fn funded_quick_look<
        F: prisena_plugin_parquet_wire::quick_look::funded::QuickLookProjectionFunding,
    >(
        &self,
        request: &prisena_plugin_parquet_wire::quick_look::QuickLookRequest,
        funding: &F,
    ) -> std::result::Result<
        crate::quick_look::FundedParquetQuickLook<F::Loan>,
        prisena_plugin_parquet_wire::quick_look::funded::QuickLookProjectionFailure<F::Error>,
    > {
        crate::quick_look::funded_projection(&self.capture.value().subject, request, funding)
    }

    /// Pure retained evidence, prepared and paid by the original capture.
    /// Visiting Schema after Open/Source retirement creates no lazy debit.
    pub fn column_storage(&self) -> &[crate::LeafColumnStorage] {
        &self.capture.value().column_storage
    }
    #[cfg(test)]
    pub(super) fn allocation_roots(&self) -> [usize; 4] {
        let value = self.capture.value();
        [
            std::sync::Arc::as_ptr(self.capture.0.as_ref().unwrap()).addr(),
            std::sync::Arc::as_ptr(value.arrow.schema()).addr(),
            std::sync::Arc::as_ptr(&value.arrow.schema().fields()[0]).addr(),
            std::sync::Arc::as_ptr(&value.subject.metadata).addr(),
        ]
    }
    /// A sealed borrowed view. No SchemaRef, FieldRef, DataType, metadata Arc,
    /// raw reader or generic callback can escape this interface.
    pub fn arrow_schema(&self) -> CapturedArrowSchema<'_> {
        CapturedArrowSchema {
            schema: self.capture.value().arrow.schema().as_ref(),
        }
    }
    /// Owning clones share the SAME canonical capture and original loans.
    /// Raw metadata/schema/Field/Weak aliases remain inaccessible.
    pub fn arrow_metadata(&self) -> CapturedArrowMetadata<L> {
        CapturedArrowMetadata {
            capture: self.capture.clone(),
        }
    }
    pub fn retirement(&self) -> ParquetCaptureRetirement<L> {
        ParquetCaptureRetirement(self.capture.retirement())
    }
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
    /// Already captured and originally paid per-column metadata warnings.
    /// This borrowed window performs no source read, lazy fold or old debit.
    pub fn page_warnings(&self, row: usize, column: usize) -> Option<&[String]> {
        self.capture
            .value()
            .subject
            .structure
            .page_inventories
            .get(row)?
            .get(column)
            .map(|inventory| inventory.warnings())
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

/// Original-paid metadata view with no raw Arrow root extraction.
pub struct CapturedArrowMetadata<L> {
    capture: FundedCapture<CapturedSubject, L>,
}
impl<L> Clone for CapturedArrowMetadata<L> {
    fn clone(&self) -> Self {
        Self {
            capture: self.capture.clone(),
        }
    }
}
impl<L> CapturedArrowMetadata<L> {
    pub fn schema(&self) -> CapturedArrowSchema<'_> {
        CapturedArrowSchema {
            schema: self.capture.value().arrow.schema().as_ref(),
        }
    }
    pub fn row_group_count(&self) -> usize {
        self.capture.value().subject.metadata.num_row_groups()
    }
}

/// An inline observer, never another account or allowance. A Runtime keeper
/// must pay its own concrete storage before boxing/queuing this token.
pub struct ParquetCaptureRetirement<L>(CaptureRetirement<CapturedSubject, L>);
impl<L> ParquetCaptureRetirement<L> {
    /// False while any owning capture/metadata view remains. True only after
    /// physical canonical backing and enclosed raw Arrow controls are destroyed.
    pub fn try_retire(&mut self) -> bool {
        self.0.try_retire()
    }
}

#[derive(Clone, Copy)]
pub struct CapturedArrowSchema<'a> {
    schema: &'a Schema,
}
impl<'a> CapturedArrowSchema<'a> {
    pub fn fields(self) -> impl ExactSizeIterator<Item = CapturedArrowField<'a>> + 'a {
        self.schema.fields().iter().map(|field| CapturedArrowField {
            field: field.as_ref(),
        })
    }
}
#[derive(Clone, Copy)]
pub struct CapturedArrowField<'a> {
    field: &'a Field,
}
impl<'a> CapturedArrowField<'a> {
    pub fn name(self) -> &'a str {
        self.field.name()
    }
    pub fn nullable(self) -> bool {
        self.field.is_nullable()
    }
    pub fn family(self) -> prisena_model::DataTypeFamily {
        prisena_model::DataTypeFamily::of_arrow(self.field.data_type())
    }
    /// Borrowed, allocation-free display; formatting into owned output is paid
    /// by that consuming operation. The raw DataType cannot be cloned out.
    pub fn data_type(self) -> CapturedArrowType<'a> {
        CapturedArrowType(self.field.data_type())
    }
    /// Matches the existing Query hints: descend only ordinary Struct fields.
    pub fn struct_fields(self) -> impl ExactSizeIterator<Item = CapturedArrowField<'a>> + 'a {
        let fields = match self.field.data_type() {
            DataType::Struct(fields) => fields.as_ref(),
            _ => &[],
        };
        fields.iter().map(|field| CapturedArrowField {
            field: field.as_ref(),
        })
    }
}
#[derive(Clone, Copy)]
pub struct CapturedArrowType<'a>(&'a DataType);
impl std::fmt::Display for CapturedArrowType<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self.0, formatter)
    }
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
    arrow: ArrowReaderMetadata,
    column_storage: Vec<crate::LeafColumnStorage>,
    journal: CaptureAllocations<'_, C>,
) -> Result<FundedParquetSubject<C::Loan>, C> {
    let capture = journal.seal(CapturedSubject {
        arrow,
        subject,
        overview,
        column_storage,
    })?;
    Ok(FundedParquetSubject { capture })
}

pub(super) fn captured_subject_layout() -> std::alloc::Layout {
    std::alloc::Layout::new::<CapturedSubject>()
}
pub(super) fn captured_subject_arc_layout<L>()
-> std::result::Result<std::alloc::Layout, std::alloc::LayoutError> {
    super::arc_layout::<super::CaptureValue<CapturedSubject, L>>()
}
