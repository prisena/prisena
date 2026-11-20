//! What one CSV Open may read and retain: the source bytes, the Header, the
//! records and one field.
//!
//! These caps are the CSV plugin's own. The shared Open budget
//! (`prisena_model::OpenBudgetPolicy`) and the Host's Opening & Resources
//! settings govern only the cross-format envelope; the plugin's adapter
//! narrows a subject's retained bytes to the Session's when it resolves an
//! Open, and a private Open request may narrow any cap but never widen one.

use serde::{Deserialize, Serialize};

const MEBIBYTE: u64 = 1024 * 1024;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvOpenBudget {
    pub subject_retained_bytes: u64,
    pub source_bytes: u64,
    pub header_fields: u64,
    pub records: u64,
    pub field_bytes: u64,
}

impl Default for CsvOpenBudget {
    /// The shipped caps, which are also the widest a request may ask for.
    fn default() -> Self {
        Self {
            subject_retained_bytes: 64 * MEBIBYTE,
            source_bytes: 24 * MEBIBYTE,
            header_fields: 8_192,
            records: 1_000_000,
            field_bytes: MEBIBYTE,
        }
    }
}

impl CsvOpenBudget {
    /// A request may narrow each shipped cap while keeping it positive.
    pub fn is_supported(&self) -> bool {
        let maximum = Self::default();
        [
            (self.subject_retained_bytes, maximum.subject_retained_bytes),
            (self.source_bytes, maximum.source_bytes),
            (self.header_fields, maximum.header_fields),
            (self.records, maximum.records),
            (self.field_bytes, maximum.field_bytes),
        ]
        .into_iter()
        .all(|(value, cap)| value > 0 && value <= cap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_model::OpenBudgetPolicy;

    #[test]
    fn the_shipped_caps_are_positive_and_fit_the_open_envelope() {
        let budget = CsvOpenBudget::default();
        for cap in [
            budget.subject_retained_bytes,
            budget.source_bytes,
            budget.header_fields,
            budget.records,
            budget.field_bytes,
        ] {
            assert!(cap > 0);
        }
        assert_eq!(budget.source_bytes, 24 * MEBIBYTE);
        let envelope = OpenBudgetPolicy::default().common;
        assert!(budget.subject_retained_bytes <= envelope.session_retained_bytes);
        assert!(budget.source_bytes <= envelope.metadata_source_read_bytes);
        assert!(budget.is_supported());
        for records in [0, budget.records + 1] {
            let request = CsvOpenBudget {
                records,
                ..budget.clone()
            };
            assert!(!request.is_supported());
        }
    }
}
