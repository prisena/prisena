//! Allocation-free counts for the selected unencrypted/default-options metadata
//! constructor. These are source terms, not a complete price or admission token.
use super::{FooterSchemaStats, NodeKind};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FooterMetadataStats {
    pub row_groups: usize,
    pub column_capacity_slots: usize,
    pub sorting_slots: usize,
    pub key_value_slots: usize,
    pub key_value_text_bytes: usize,
    pub created_by_bytes: usize,
    pub column_order_slots: usize,
    pub histogram_slots: usize,
    pub geospatial_boxes: usize,
    pub geospatial_type_slots: usize,
    /// Conservative per binary Statistics occurrence; numeric conversions need
    /// no buffers, and modern fields can supersede legacy fields. Pricing all
    /// occurrences avoids inferring a cheaper physical/field-selection path.
    pub statistics_buffer_slots: usize,
    /// Nonempty BYTE_ARRAY construction uses new-Vec+extend, min capacity8.
    pub statistics_buffer_capacity_bytes: usize,
}
pub(super) struct MetadataTracker {
    stats: FooterMetadataStats,
    file_kv_remaining: usize,
    in_file_kv: bool,
    failed: bool,
}
impl MetadataTracker {
    pub fn new() -> Self {
        Self {
            stats: FooterMetadataStats::default(),
            file_kv_remaining: 0,
            in_file_kv: false,
            failed: false,
        }
    }
    pub fn admitted_field(kind: NodeKind, id: i16, known: bool) -> bool {
        known
            && !matches!(
                (kind, id),
                (NodeKind::File, 8 | 9) | (NodeKind::ColumnChunk, 1 | 8 | 9)
            )
    }
    pub fn begin(&mut self, kind: NodeKind) {
        if matches!(kind, NodeKind::KeyValue) {
            self.in_file_kv = self.file_kv_remaining > 0;
        }
        if matches!(kind, NodeKind::GeoStatistics) {
            self.stats.geospatial_boxes = match self.stats.geospatial_boxes.checked_add(1) {
                Some(value) => value,
                None => {
                    self.failed = true;
                    0
                }
            };
        }
    }
    pub fn end(&mut self, kind: NodeKind) {
        if matches!(kind, NodeKind::KeyValue) && self.in_file_kv {
            self.file_kv_remaining -= 1;
            self.in_file_kv = false;
        }
    }
    fn add(value: &mut usize, extra: usize) -> bool {
        if let Some(total) = value.checked_add(extra) {
            *value = total;
            true
        } else {
            false
        }
    }
    pub fn list(
        &mut self,
        kind: NodeKind,
        id: i16,
        count: usize,
        schema: Option<FooterSchemaStats>,
    ) -> bool {
        let valid = match (kind, id) {
            (NodeKind::File, 4) => {
                let Some(schema) = schema else {
                    return count == 0;
                };
                let Some(columns) = count.checked_mul(schema.leaves) else {
                    return false;
                };
                Self::add(&mut self.stats.row_groups, count)
                    && Self::add(&mut self.stats.column_capacity_slots, columns)
            }
            (NodeKind::File, 5) => {
                self.file_kv_remaining = count;
                Self::add(&mut self.stats.key_value_slots, count)
            }
            (NodeKind::File, 7) => Self::add(&mut self.stats.column_order_slots, count),
            (NodeKind::RowGroup, 1) => schema.is_some_and(|schema| schema.leaves == count),
            (NodeKind::RowGroup, 4) => Self::add(&mut self.stats.sorting_slots, count),
            (NodeKind::SizeStatistics, 2 | 3) => Self::add(&mut self.stats.histogram_slots, count),
            (NodeKind::GeoStatistics, 2) => Self::add(&mut self.stats.geospatial_type_slots, count),
            _ => true,
        };
        self.failed |= !valid;
        valid
    }
    pub fn binary(&mut self, kind: NodeKind, id: i16, length: usize) -> bool {
        let valid = match (kind, id) {
            (NodeKind::KeyValue, 1 | 2) if self.in_file_kv => {
                Self::add(&mut self.stats.key_value_text_bytes, length)
            }
            (NodeKind::File, 6) => Self::add(&mut self.stats.created_by_bytes, length),
            (NodeKind::Statistics, 1 | 2 | 5 | 6) if length > 0 => {
                Self::add(&mut self.stats.statistics_buffer_slots, 1)
                    && Self::add(
                        &mut self.stats.statistics_buffer_capacity_bytes,
                        length.max(8),
                    )
            }
            _ => true,
        };
        self.failed |= !valid;
        valid
    }
    pub fn finish(self) -> Option<FooterMetadataStats> {
        (!self.failed && self.file_kv_remaining == 0).then_some(self.stats)
    }
}

#[cfg(test)]
#[path = "footer_metadata/tests.rs"]
mod tests;
