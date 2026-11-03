//! Requested-allocation source terms for Parquet59.3's schema constructor only.
//!
//! The complete metadata profile must independently cover Row/Column, text,
//! statistics, errors and all other constructor paths. This plan grants no
//! materializer or source authority; only fresh same-footer preflight may feed
//! the eventual native constructor. Public FooterSchemaStats are not a token.
use datafusion::parquet::basic::{ConvertedType, LogicalType, Repetition, Type as PhysicalType};
use datafusion::parquet::schema::types::{ColumnDescriptor, SchemaDescriptor, Type};
use prisena_parquet_admission::FooterSchemaStats;
use std::alloc::Layout;
use std::sync::Arc;

use super::{CaptureFundingError, arc_layout};

type Result<T> = std::result::Result<T, CaptureFundingError<std::convert::Infallible>>;

/// Named Layout sums; these are upper requests, not serialized size or RSS.
/// Multiple disjoint allocations of one named kind share their summed size.
pub(super) struct SchemaLayouts {
    pub working: [Layout; 4],
    pub retained: [Layout; 9],
}
fn layout(bytes: usize, align: usize) -> Result<Layout> {
    Layout::from_size_align(bytes, align).map_err(|_| CaptureFundingError::Layout)
}
fn array<T>(count: usize) -> Result<Layout> {
    Layout::array::<T>(count).map_err(|_| CaptureFundingError::Layout)
}
fn repeat(item: Layout, count: usize) -> Result<Layout> {
    layout(
        item.size()
            .checked_mul(count)
            .ok_or(CaptureFundingError::Layout)?,
        item.align(),
    )
}

/// Source upper of the ten private SchemaElement fields in59.3's
/// metadata/thrift/mod.rs66–101. Names borrow footer bytes. Each field's
/// complete size plus its maximum alignment padding bounds any selected Rust
/// reordering; no reflected private ABI or approximate HeapSize is claimed.
fn schema_element_upper() -> Result<Layout> {
    let fields = [
        Layout::new::<Option<PhysicalType>>(),
        Layout::new::<Option<i32>>(),
        Layout::new::<Option<Repetition>>(),
        Layout::new::<&str>(),
        Layout::new::<Option<i32>>(),
        Layout::new::<Option<ConvertedType>>(),
        Layout::new::<Option<i32>>(),
        Layout::new::<Option<i32>>(),
        Layout::new::<Option<i32>>(),
        Layout::new::<Option<LogicalType>>(),
    ];
    let align = fields
        .iter()
        .map(Layout::align)
        .max()
        .ok_or(CaptureFundingError::Layout)?;
    let bytes = fields
        .iter()
        .try_fold(0usize, |sum, field| {
            sum.checked_add(field.size())?
                .checked_add(field.align() - 1)
        })
        .ok_or(CaptureFundingError::Layout)?;
    Ok(layout(bytes, align)?.pad_to_align())
}

pub(super) fn schema_layouts(schema: &FooterSchemaStats) -> Result<SchemaLayouts> {
    if std::mem::size_of::<usize>() != 8
        || schema.nodes == 0
        || schema.groups == 0
        || schema.leaves.checked_add(schema.groups) != Some(schema.nodes)
        || schema.child_slots.checked_add(1) != Some(schema.nodes)
        || schema.max_depth > prisena_parquet_admission::MAX_METADATA_SCHEMA_DEPTH
        || schema.leaf_path_components < schema.leaves
        || schema.leaf_path_capacity_slots < schema.leaf_path_components
    {
        return Err(CaptureFundingError::Layout);
    }
    // schema_from_array has a single temporary root-pointer slot after a
    // coherent one-root proof. SchemaDescriptor starts path capacity16 and can
    // grow once to32 in this admitted depth cohort; retain the old/new overlap.
    let path_scratch = if schema.max_depth > 16 {
        16usize + 32
    } else {
        16
    };
    // PrimitiveTypeBuilder's original LogicalType, final BasicTypeInfo clone,
    // and converted-type check clone may overlap. One text copy is retained;
    // the other two are construction scratch. Group builders require no more.
    let logical_scratch = schema
        .logical_text_bytes
        .checked_mul(2)
        .ok_or(CaptureFundingError::Layout)?;
    Ok(SchemaLayouts {
        working: [
            repeat(schema_element_upper()?, schema.nodes)?,
            array::<Arc<Type>>(1)?,
            array::<&str>(path_scratch)?,
            array::<u8>(logical_scratch)?,
        ],
        retained: [
            repeat(
                arc_layout::<Type>().map_err(|_| CaptureFundingError::Layout)?,
                schema.nodes,
            )?,
            array::<Arc<Type>>(schema.child_slots)?,
            array::<u8>(schema.name_bytes)?,
            arc_layout::<SchemaDescriptor>().map_err(|_| CaptureFundingError::Layout)?,
            array::<Arc<ColumnDescriptor>>(schema.leaves)?,
            array::<usize>(schema.leaves)?,
            repeat(
                arc_layout::<ColumnDescriptor>().map_err(|_| CaptureFundingError::Layout)?,
                schema.leaves,
            )?,
            array::<String>(schema.leaf_path_capacity_slots)?,
            array::<u8>(
                schema
                    .leaf_path_name_bytes
                    .checked_add(schema.logical_text_bytes)
                    .ok_or(CaptureFundingError::Layout)?,
            )?,
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn schema_source_terms_price_names_paths_and_controls_independently() {
        let schema = FooterSchemaStats {
            nodes: 3,
            groups: 1,
            leaves: 2,
            child_slots: 2,
            name_bytes: 7,
            max_depth: 1,
            leaf_path_components: 2,
            leaf_path_capacity_slots: 8,
            leaf_path_name_bytes: 6,
            logical_text_bytes: 5,
        };
        let plan = schema_layouts(&schema).unwrap();
        assert_eq!(
            plan.working[0].size(),
            schema_element_upper().unwrap().size() * 3
        );
        assert_eq!(plan.working[2], array::<&str>(16).unwrap());
        assert_eq!(plan.working[3].size(), 10);
        assert_eq!(plan.retained[1], array::<Arc<Type>>(2).unwrap());
        assert_eq!(plan.retained[2].size(), 7);
        assert_eq!(plan.retained[7], array::<String>(8).unwrap());
        assert_eq!(plan.retained[8].size(), 11);
    }
    #[test]
    fn deeper_path_scratch_includes_actual_old_and_new_backing_overlap() {
        let schema = FooterSchemaStats {
            nodes: 18,
            groups: 17,
            leaves: 1,
            child_slots: 17,
            max_depth: 17,
            leaf_path_components: 17,
            leaf_path_capacity_slots: 17,
            ..FooterSchemaStats::default()
        };
        assert_eq!(
            schema_layouts(&schema).unwrap().working[2],
            array::<&str>(48).unwrap()
        );
    }
    #[test]
    fn malformed_or_unaddressable_counts_do_not_mint_a_schema_plan() {
        assert!(schema_layouts(&FooterSchemaStats::default()).is_err());
        let schema = FooterSchemaStats {
            nodes: 2,
            groups: 1,
            leaves: 1,
            child_slots: 1,
            max_depth: 33,
            leaf_path_components: 33,
            leaf_path_capacity_slots: 33,
            ..FooterSchemaStats::default()
        };
        assert!(schema_layouts(&schema).is_err());
    }
}
