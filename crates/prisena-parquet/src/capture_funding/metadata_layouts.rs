//! Non-schema requested allocation terms for the selected59.3 metadata decoder.
//! The actual same-footer counters, schema plan, error workspace and native
//! source/pin/feature admission must all be present before a constructor runs.
use std::alloc::Layout;
use std::sync::atomic::AtomicUsize;

use datafusion::parquet::basic::ColumnOrder;
use datafusion::parquet::file::metadata::{
    ColumnChunkMetaData, KeyValue, ParquetMetaData, RowGroupMetaData, SortingColumn,
};
use datafusion::parquet::geospatial::statistics::GeospatialStatistics;
use prisena_parquet_admission::FooterMetadataStats;

use super::{CaptureFundingError, arc_layout};
type Result<T> = std::result::Result<T, CaptureFundingError<std::convert::Infallible>>;

pub(super) struct MetadataLayouts {
    /// Every element is a named disjoint constructor allocation class. Summing
    /// these sizes is a source upper, not a measured retained heap or RSS.
    pub retained: [Layout; 12],
}
fn array<T>(count: usize) -> Result<Layout> {
    Layout::array::<T>(count).map_err(|_| CaptureFundingError::Layout)
}
fn repeat(item: Layout, count: usize) -> Result<Layout> {
    Layout::from_size_align(
        item.size()
            .checked_mul(count)
            .ok_or(CaptureFundingError::Layout)?,
        item.align(),
    )
    .map_err(|_| CaptureFundingError::Layout)
}

pub(super) fn metadata_layouts(stats: &FooterMetadataStats) -> Result<MetadataLayouts> {
    // bytes1.12.1 Shared is buf:*mutu8,cap:usize,ref_cnt:AtomicUsize. A Vec may
    // need Shared immediately, or its first later clone can promote it. Cover
    // that control through the same actual raw aliases, never only T::drop.
    if std::mem::size_of::<usize>() != 8 || std::mem::align_of::<AtomicUsize>() != 8 {
        return Err(CaptureFundingError::Layout);
    }
    let bytes_shared = Layout::new::<(*mut u8, usize, AtomicUsize)>();
    Ok(MetadataLayouts {
        retained: [
            arc_layout::<ParquetMetaData>().map_err(|_| CaptureFundingError::Layout)?,
            array::<RowGroupMetaData>(stats.row_groups)?,
            array::<ColumnChunkMetaData>(stats.column_capacity_slots)?,
            array::<SortingColumn>(stats.sorting_slots)?,
            array::<KeyValue>(stats.key_value_slots)?,
            array::<u8>(
                stats
                    .key_value_text_bytes
                    .checked_add(stats.created_by_bytes)
                    .ok_or(CaptureFundingError::Layout)?,
            )?,
            array::<ColumnOrder>(stats.column_order_slots)?,
            array::<i64>(stats.histogram_slots)?,
            repeat(
                Layout::new::<GeospatialStatistics>(),
                stats.geospatial_boxes,
            )?,
            array::<i32>(stats.geospatial_type_slots)?,
            array::<u8>(stats.statistics_buffer_capacity_bytes)?,
            repeat(bytes_shared, stats.statistics_buffer_slots)?,
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actual_public_types_and_separate_byte_controls_form_named_source_terms() {
        let stats = FooterMetadataStats {
            row_groups: 2,
            column_capacity_slots: 6,
            sorting_slots: 2,
            key_value_slots: 1,
            key_value_text_bytes: 5,
            created_by_bytes: 7,
            column_order_slots: 3,
            histogram_slots: 4,
            geospatial_boxes: 1,
            geospatial_type_slots: 2,
            statistics_buffer_slots: 3,
            statistics_buffer_capacity_bytes: 25,
        };
        let plan = metadata_layouts(&stats).unwrap();
        assert_eq!(
            plan.retained[1],
            Layout::array::<RowGroupMetaData>(2).unwrap()
        );
        assert_eq!(
            plan.retained[2],
            Layout::array::<ColumnChunkMetaData>(6).unwrap()
        );
        assert_eq!(plan.retained[5].size(), 12);
        assert_eq!(plan.retained[8], Layout::new::<GeospatialStatistics>());
        assert_eq!(plan.retained[10].size(), 25);
        assert_eq!(
            plan.retained[11].size(),
            3 * 3 * std::mem::size_of::<usize>()
        );
    }
    #[test]
    fn unaddressable_metadata_requests_refuse_before_any_constructor() {
        let stats = FooterMetadataStats {
            column_capacity_slots: usize::MAX,
            ..FooterMetadataStats::default()
        };
        assert!(metadata_layouts(&stats).is_err());
    }
}
