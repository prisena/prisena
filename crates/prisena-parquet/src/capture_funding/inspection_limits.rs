//! Narrows the separate inspection walker to the existing actual Open policy.
//! It neither raises that policy nor widens the neutral/table/physical profile.
use super::CaptureFundingError;
use crate::ParquetOpenBudget;
use prisena_parquet_admission::{FooterLimits, inspection_footer_ceiling};

type Error = CaptureFundingError<std::convert::Infallible>;
pub(super) fn inspection_limits(
    policy: &ParquetOpenBudget,
) -> std::result::Result<FooterLimits, Error> {
    let shipped = ParquetOpenBudget::default();
    if policy.subject_retained_bytes > shipped.subject_retained_bytes
        || policy.footer_bytes > shipped.footer_bytes
        || policy.schema_fields > shipped.schema_fields
        || policy.row_groups > shipped.row_groups
        || policy.column_chunks > shipped.column_chunks
        || policy.pages > shipped.pages
        || policy.page_header_bytes > shipped.page_header_bytes
        || policy.offset_index_bytes_per_subject > shipped.offset_index_bytes_per_subject
        || policy.offset_index_bytes_per_session > shipped.offset_index_bytes_per_session
    {
        return Err(CaptureFundingError::Invalid("widened-open-policy"));
    }
    let body = usize::try_from(policy.footer_bytes.saturating_sub(8))
        .map_err(|_| CaptureFundingError::Layout)?;
    let fields = usize::try_from(policy.schema_fields).map_err(|_| CaptureFundingError::Layout)?;
    let mut limits = inspection_footer_ceiling();
    limits.max_input_bytes = body;
    limits.max_fields = body;
    limits.max_container_items = body;
    limits.max_total_container_items = body;
    limits.max_binary_bytes = body;
    limits.max_total_binary_bytes = body;
    limits.max_work_steps = body.saturating_mul(256);
    limits.max_schema_elements = fields.checked_add(1).ok_or(CaptureFundingError::Layout)?;
    limits.max_row_groups =
        usize::try_from(policy.row_groups).map_err(|_| CaptureFundingError::Layout)?;
    limits.max_columns_per_row_group = fields;
    limits.max_column_chunks =
        usize::try_from(policy.column_chunks).map_err(|_| CaptureFundingError::Layout)?;
    Ok(limits)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inspection_limits_preserve192m_policy_and_do_not_inherit_table_row_declaration_caps() {
        let policy = ParquetOpenBudget::default();
        let limits = inspection_limits(&policy).unwrap();
        assert_eq!(policy.subject_retained_bytes, 192 * 1024 * 1024);
        assert_eq!(limits.max_input_bytes, 64 * 1024 * 1024 - 8);
        assert_eq!(
            limits.max_schema_elements,
            policy.schema_fields as usize + 1
        );
        assert_eq!(limits.max_row_groups, policy.row_groups as usize);
        assert_eq!(limits.max_rows, i64::MAX as u64);
        assert_eq!(
            prisena_parquet_admission::FooterLimits::default().max_input_bytes,
            256 * 1024
        );
        assert_eq!(
            prisena_parquet_admission::FooterLimits::default().max_rows,
            16_384
        );
    }
    #[test]
    fn narrowed_and_zero_policy_counts_remain_meaningful_and_cannot_be_widened() {
        let mut policy = ParquetOpenBudget {
            footer_bytes: 0,
            schema_fields: 0,
            row_groups: 0,
            column_chunks: 0,
            ..ParquetOpenBudget::default()
        };
        let limits = inspection_limits(&policy).unwrap();
        assert_eq!(
            (
                limits.max_input_bytes,
                limits.max_schema_elements,
                limits.max_row_groups
            ),
            (0, 1, 0)
        );
        policy.subject_retained_bytes = 192 * 1024 * 1024 + 1;
        assert!(matches!(
            inspection_limits(&policy),
            Err(CaptureFundingError::Invalid("widened-open-policy"))
        ));
    }
}
