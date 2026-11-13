//! The selected bounded-hint Arrow59.3 constructor, on the SAME captured metadata.
//!
//! This is not the physical helper's scalar reader or a second footer loader.
//! Every constructor request below is covered before try_new; no raw Arrow
//! schema/field/metadata alias is exported from the enclosing captured owner.
use super::{CaptureAllocations, CaptureFundingError, ParquetCaptureFunding, Result, arc_layout};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::parquet::arrow::arrow_reader::{ArrowReaderMetadata, ArrowReaderOptions};
use datafusion::parquet::basic::LogicalType;
use datafusion::parquet::file::metadata::ParquetMetaData;
use datafusion::parquet::schema::types::Type;
use std::alloc::Layout;
use std::sync::Arc;

const ERROR_SOURCE_BYTES: usize = 179_989;
pub(super) fn fixed_error_source_bytes() -> usize {
    ERROR_SOURCE_BYTES
}

// Public type plus BOTH largest private ParquetField enum payloads and a tag.
// This is a source upper, not private ABI reflection or an observed heap size.
type PrivateFieldUpper = (
    i16,
    i16,
    bool,
    DataType,
    usize,
    usize,
    Arc<Type>,
    Vec<usize>,
);

#[derive(Default)]
struct Counts {
    nodes: usize,
    names: usize,
}
fn count<C: ParquetCaptureFunding>(node: &Type, depth: usize, funding: &C) -> Result<Counts, C> {
    funding.check_live().map_err(CaptureFundingError::Owner)?;
    if depth > prisena_parquet_admission::MAX_METADATA_SCHEMA_DEPTH {
        return Err(CaptureFundingError::Invalid("arrow-schema-depth"));
    }
    // Extension constructors have different metadata serializers. They are
    // outside this explicit HDFS profile even if another feature enables them.
    if matches!(
        node.get_basic_info().logical_type_ref(),
        Some(
            LogicalType::Variant(_)
                | LogicalType::Geometry(_)
                | LogicalType::Geography(_)
                | LogicalType::Json
                | LogicalType::Uuid
        )
    ) {
        return Err(CaptureFundingError::Invalid("arrow-extension-profile"));
    }
    let mut counts = Counts {
        nodes: 1,
        names: node.name().len(),
    };
    if let Type::GroupType { fields, .. } = node {
        for child in fields {
            let child = count(child, depth + 1, funding)?;
            counts.nodes = counts
                .nodes
                .checked_add(child.nodes)
                .ok_or(CaptureFundingError::Layout)?;
            counts.names = counts
                .names
                .checked_add(child.names)
                .ok_or(CaptureFundingError::Layout)?;
        }
    }
    Ok(counts)
}
fn array<T, C: ParquetCaptureFunding>(count: usize) -> Result<Layout, C> {
    Layout::array::<T>(count).map_err(|_| CaptureFundingError::Layout)
}
fn repeat<C: ParquetCaptureFunding>(layout: Layout, count: usize) -> Result<Layout, C> {
    Layout::from_size_align(
        layout
            .size()
            .checked_mul(count)
            .ok_or(CaptureFundingError::Layout)?,
        layout.align(),
    )
    .map_err(|_| CaptureFundingError::Layout)
}

/// Named constructor census for the no-hint/no-virtual/no-extension path.
/// complex::visit_struct has two with_capacity vectors; normalization produces
/// at most two logical nodes per raw node. Four slots retain those vectors,
/// normalized Field Arcs and Vec->Fields Arc-slice overlaps simultaneously.
/// Counts include the physical wrappers that normalization omits.
fn layouts<C: ParquetCaptureFunding>(counts: &Counts) -> Result<[Layout; 8], C> {
    if std::mem::size_of::<usize>() != 8 || std::mem::size_of::<DataType>() > 64 {
        return Err(CaptureFundingError::Layout);
    }
    let slots = counts
        .nodes
        .checked_mul(4)
        .ok_or(CaptureFundingError::Layout)?;
    let names = counts
        .names
        .checked_mul(8)
        .and_then(|n| n.checked_add(counts.nodes.checked_mul(64)?))
        .ok_or(CaptureFundingError::Layout)?;
    // HashMap::with_capacity(1): four String-pair buckets plus one16-byte
    // control group and alignment. No source KVs/Arrow hint enter these maps.
    let map = array::<(String, String), C>(4)?
        .size()
        .checked_add(16 + std::mem::align_of::<(String, String)>() - 1)
        .ok_or(CaptureFundingError::Layout)?;
    Ok([
        array::<PrivateFieldUpper, C>(slots)?,
        repeat::<C>(
            arc_layout::<Field>().map_err(|_| CaptureFundingError::Layout)?,
            slots,
        )?,
        array::<Arc<Field>, C>(slots.checked_mul(2).ok_or(CaptureFundingError::Layout)?)?,
        repeat::<C>(
            Layout::from_size_align(map, std::mem::align_of::<(String, String)>())
                .map_err(|_| CaptureFundingError::Layout)?,
            slots,
        )?,
        array::<u8, C>(names)?,
        // Every Fields allocation includes Arc's two counters independently
        // of its FieldRef body. UTC timestamp Arc<str> has its own control.
        repeat::<C>(
            arc_layout::<[usize; 0]>().map_err(|_| CaptureFundingError::Layout)?,
            slots,
        )?,
        repeat::<C>(
            arc_layout::<[u8; 3]>().map_err(|_| CaptureFundingError::Layout)?,
            counts.nodes,
        )?,
        arc_layout::<Schema>()
            .and_then(|schema| {
                schema
                    .extend(arc_layout::<PrivateFieldUpper>()?)
                    .map(|(layout, _)| layout.pad_to_align())
            })
            .map_err(|_| CaptureFundingError::Layout)?,
    ])
}

pub(super) fn construct<C: ParquetCaptureFunding>(
    metadata: Arc<ParquetMetaData>,
    funding: &C,
    journal: &mut CaptureAllocations<'_, C>,
) -> Result<ArrowReaderMetadata, C> {
    let counts = count(
        metadata.file_metadata().schema_descr().root_schema(),
        0,
        funding,
    )?;
    // Exact selected schema/{mod,complex,primitive}.rs source bytes total
    //179989. No virtual/extension branch runs. Each dynamic error has at
    // most three scalar/name arguments; include UTF8 debug expansion and
    // formatter old/new capacity overlap before entering any constructor.
    let error_bytes = counts
        .names
        .checked_mul(6)
        .and_then(|n| n.checked_add(ERROR_SOURCE_BYTES + 20))
        .and_then(|n| n.checked_mul(3))
        .and_then(|n| n.checked_add(ERROR_SOURCE_BYTES))
        .and_then(|n| n.checked_mul(3))
        .ok_or(CaptureFundingError::Layout)?;
    let _errors = funding
        .reserve_working(array::<u8, C>(error_bytes)?)
        .map_err(CaptureFundingError::Owner)?;
    // Pay the verifier's bounded error/trace workspace before its first
    // borrowed pass. Expanded hint fields/maps/names are then counted before
    // the allocating selected constructor sees the SAME immutable metadata.
    let verifier_errors = funding
        .reserve_working(super::arrow_hint::HintCounts::default().error_workspace::<C>()?)
        .map_err(CaptureFundingError::Owner)?;
    let hints = super::arrow_hint::preflight(&metadata, funding, journal)?;
    drop(verifier_errors);
    let _hint_errors = funding
        .reserve_working(hints.error_workspace::<C>()?)
        .map_err(CaptureFundingError::Owner)?;
    super::arrow_hint::reserve(&hints, journal)?;
    for layout in layouts::<C>(&counts)? {
        journal.retained(layout)?;
    }
    funding.check_live().map_err(CaptureFundingError::Owner)?;
    #[cfg(test)]
    CONSTRUCTORS.with(|n| n.set(n.get() + 1));
    // try_new does not read/parse a footer, load PageIndex or create a reader.
    // Embedded hints follow the bounded SAME-input admission above. No
    // supplied SchemaRef, virtual column or unchecked hint fallback is used.
    let result = ArrowReaderMetadata::try_new(metadata, ArrowReaderOptions::new());
    let result = result.map_err(|_| CaptureFundingError::Invalid("arrow-metadata-constructor"))?;
    funding.check_live().map_err(CaptureFundingError::Owner)?;
    Ok(result)
}

#[cfg(test)]
thread_local! { pub(super) static CONSTRUCTORS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
