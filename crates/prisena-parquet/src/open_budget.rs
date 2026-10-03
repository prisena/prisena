//! What one Parquet Open may capture and retain: the footer, the schema, the
//! Row Groups, Column Chunks and Pages, the Page headers and Offset Indexes.
//!
//! These caps are the Parquet plugin's own. The shared Open budget
//! (`prisena_model::OpenBudgetPolicy`) and the Host's Opening & Resources
//! settings govern only the cross-format envelope; the plugin's adapter
//! narrows a subject's retained bytes to the Session's when it resolves an
//! Open, and a private Open request may narrow any cap but never widen one.

use serde::{Deserialize, Serialize};

const MEBIBYTE: u64 = 1024 * 1024;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParquetOpenBudget {
    pub subject_retained_bytes: u64,
    pub footer_bytes: u64,
    pub schema_fields: u64,
    pub row_groups: u64,
    pub column_chunks: u64,
    pub pages: u64,
    pub page_header_bytes: u64,
    pub offset_index_bytes_per_subject: u64,
    pub offset_index_bytes_per_session: u64,
}

impl Default for ParquetOpenBudget {
    /// The shipped caps, which are also the widest a request may ask for.
    fn default() -> Self {
        Self {
            subject_retained_bytes: 192 * MEBIBYTE,
            footer_bytes: 64 * MEBIBYTE,
            schema_fields: 8_192,
            row_groups: 16_384,
            column_chunks: 262_144,
            pages: 500_000,
            page_header_bytes: 64 * 1024,
            offset_index_bytes_per_subject: 16 * MEBIBYTE,
            offset_index_bytes_per_session: 64 * MEBIBYTE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_model::OpenBudgetPolicy;

    #[test]
    fn the_shipped_caps_are_positive_and_fit_the_open_envelope() {
        let budget = ParquetOpenBudget::default();
        for cap in [
            budget.subject_retained_bytes,
            budget.footer_bytes,
            budget.schema_fields,
            budget.row_groups,
            budget.column_chunks,
            budget.pages,
            budget.page_header_bytes,
            budget.offset_index_bytes_per_subject,
            budget.offset_index_bytes_per_session,
        ] {
            assert!(cap > 0);
        }
        assert_eq!(budget.pages, 500_000);
        assert!(budget.footer_bytes <= budget.subject_retained_bytes);
        assert!(budget.offset_index_bytes_per_subject <= budget.offset_index_bytes_per_session);
        assert!(
            budget.subject_retained_bytes
                <= OpenBudgetPolicy::default().common.session_retained_bytes
        );
    }

    /// A private Open request names the caps it narrows in camelCase.
    #[test]
    fn the_caps_round_trip_under_their_request_names() {
        let budget = ParquetOpenBudget::default();
        let wire = serde_json::to_value(&budget).expect("the caps serialize");
        assert_eq!(wire["offsetIndexBytesPerSession"], 64 * MEBIBYTE);
        let decoded: ParquetOpenBudget = serde_json::from_value(wire).expect("the caps round-trip");
        assert_eq!(decoded, budget);
    }
}
