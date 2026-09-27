//! Versioned, shell-adjustable defaults for future Open attempts.
//!
//! Values live here rather than in capture loops. A caller may replace the
//! policy when it constructs a Workbench; each Open attempt clones one policy
//! and therefore cannot change underneath an in-progress or published Session.

use serde::{Deserialize, Serialize};

const MEBIBYTE: u64 = 1024 * 1024;
const GIBIBYTE: u64 = 1024 * MEBIBYTE;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenBudgetPolicy {
    pub schema_version: u32,
    pub policy_version: String,
    pub common: CommonOpenBudget,
    pub process: ProcessOpenBudget,
    pub parquet: ParquetOpenBudget,
    pub csv: CsvOpenBudget,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommonOpenBudget {
    pub session_retained_bytes: u64,
    pub attempt_accounted_high_water_bytes: u64,
    pub metadata_source_read_bytes: u64,
    pub witnessed_subjects: u64,
    pub provider_paths: u64,
    pub opaque_handles: u64,
    pub deadline_millis: u64,
    pub max_blocking_tasks: u32,
    pub max_open_subjects: u32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessOpenBudget {
    pub retained_bytes: u64,
    pub sessions: u32,
}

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

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvOpenBudget {
    pub subject_retained_bytes: u64,
    pub source_bytes: u64,
    pub header_fields: u64,
    pub records: u64,
    pub field_bytes: u64,
}

impl Default for OpenBudgetPolicy {
    fn default() -> Self {
        Self {
            schema_version: 2,
            policy_version: "open-budget-v2".to_string(),
            common: CommonOpenBudget {
                session_retained_bytes: 256 * MEBIBYTE,
                attempt_accounted_high_water_bytes: 512 * MEBIBYTE,
                metadata_source_read_bytes: 512 * MEBIBYTE,
                witnessed_subjects: 32_768,
                provider_paths: 32_768,
                opaque_handles: 20_001,
                deadline_millis: 60_000,
                max_blocking_tasks: 4,
                max_open_subjects: 4,
            },
            process: ProcessOpenBudget {
                retained_bytes: GIBIBYTE,
                sessions: 32,
            },
            parquet: ParquetOpenBudget {
                subject_retained_bytes: 192 * MEBIBYTE,
                footer_bytes: 64 * MEBIBYTE,
                schema_fields: 8_192,
                row_groups: 16_384,
                column_chunks: 262_144,
                pages: 500_000,
                page_header_bytes: 64 * 1024,
                offset_index_bytes_per_subject: 16 * MEBIBYTE,
                offset_index_bytes_per_session: 64 * MEBIBYTE,
            },
            csv: CsvOpenBudget {
                subject_retained_bytes: 64 * MEBIBYTE,
                source_bytes: 24 * MEBIBYTE,
                header_fields: 8_192,
                records: 1_000_000,
                field_bytes: MEBIBYTE,
            },
        }
    }
}

impl OpenBudgetPolicy {
    /// Validates a policy supplied by a future settings panel or another shell.
    /// The runtime never silently clamps an invalid value.
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 2 {
            return Err(format!(
                "Unsupported Open budget schema version `{}`",
                self.schema_version
            ));
        }
        if self.policy_version.trim().is_empty() {
            return Err("Open budget policyVersion must not be empty".to_string());
        }

        let positive = [
            (
                "common.sessionRetainedBytes",
                self.common.session_retained_bytes,
            ),
            (
                "common.attemptAccountedHighWaterBytes",
                self.common.attempt_accounted_high_water_bytes,
            ),
            (
                "common.metadataSourceReadBytes",
                self.common.metadata_source_read_bytes,
            ),
            ("common.witnessedSubjects", self.common.witnessed_subjects),
            ("common.providerPaths", self.common.provider_paths),
            ("common.opaqueHandles", self.common.opaque_handles),
            ("common.deadlineMillis", self.common.deadline_millis),
            ("process.retainedBytes", self.process.retained_bytes),
            ("process.sessions", u64::from(self.process.sessions)),
            (
                "parquet.subjectRetainedBytes",
                self.parquet.subject_retained_bytes,
            ),
            ("parquet.footerBytes", self.parquet.footer_bytes),
            ("parquet.schemaFields", self.parquet.schema_fields),
            ("parquet.rowGroups", self.parquet.row_groups),
            ("parquet.columnChunks", self.parquet.column_chunks),
            ("parquet.pages", self.parquet.pages),
            ("parquet.pageHeaderBytes", self.parquet.page_header_bytes),
            (
                "parquet.offsetIndexBytesPerSubject",
                self.parquet.offset_index_bytes_per_subject,
            ),
            (
                "parquet.offsetIndexBytesPerSession",
                self.parquet.offset_index_bytes_per_session,
            ),
            ("csv.subjectRetainedBytes", self.csv.subject_retained_bytes),
            ("csv.sourceBytes", self.csv.source_bytes),
            ("csv.headerFields", self.csv.header_fields),
            ("csv.records", self.csv.records),
            ("csv.fieldBytes", self.csv.field_bytes),
        ];
        if let Some((field, _)) = positive.into_iter().find(|(_, value)| *value == 0) {
            return Err(format!("Open budget `{field}` must be greater than zero"));
        }
        for (field, value) in [
            ("common.maxBlockingTasks", self.common.max_blocking_tasks),
            ("common.maxOpenSubjects", self.common.max_open_subjects),
        ] {
            if !(1..=32).contains(&value) {
                return Err(format!("Open budget `{field}` must be between 1 and 32"));
            }
        }

        if self.parquet.subject_retained_bytes > self.common.session_retained_bytes {
            return Err(
                "Parquet subject retained bytes cannot exceed Session retained bytes".to_string(),
            );
        }
        if self.csv.subject_retained_bytes > self.common.session_retained_bytes
            || self.csv.source_bytes > self.common.metadata_source_read_bytes
        {
            return Err("CSV limits exceed the common Open envelope".to_string());
        }
        if self.common.session_retained_bytes > self.common.attempt_accounted_high_water_bytes {
            return Err(
                "Session retained bytes cannot exceed attempt accounted high-water bytes"
                    .to_string(),
            );
        }
        if self.common.session_retained_bytes > self.process.retained_bytes {
            return Err("Session retained bytes cannot exceed process retained bytes".to_string());
        }
        if self.parquet.footer_bytes > self.parquet.subject_retained_bytes {
            return Err("Parquet footer bytes cannot exceed subject retained bytes".to_string());
        }
        if self.parquet.offset_index_bytes_per_subject > self.parquet.offset_index_bytes_per_session
        {
            return Err(
                "Per-subject Offset Index bytes cannot exceed per-Session Offset Index bytes"
                    .to_string(),
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepted_defaults_are_valid_and_serializable() {
        let policy = OpenBudgetPolicy::default();
        policy.validate().expect("accepted defaults");
        assert_eq!(policy.schema_version, 2);
        assert_eq!(policy.policy_version, "open-budget-v2");
        assert_eq!(policy.common.session_retained_bytes, 256 * MEBIBYTE);
        assert_eq!(policy.parquet.pages, 500_000);
        assert_eq!(policy.csv.source_bytes, 24 * MEBIBYTE);
        let wire = serde_json::to_value(&policy).expect("serialize the accepted defaults");
        let decoded: OpenBudgetPolicy =
            serde_json::from_value(wire).expect("the accepted defaults round-trip");
        assert_eq!(decoded, policy);
    }

    #[test]
    fn rejects_cross_limit_contradictions_without_clamping() {
        let mut policy = OpenBudgetPolicy::default();
        policy.parquet.subject_retained_bytes = policy.common.session_retained_bytes + 1;
        assert!(policy.validate().is_err());

        let mut policy = OpenBudgetPolicy::default();
        policy.common.max_open_subjects = 33;
        assert!(policy.validate().is_err());
    }

    /// Schema version 2 is unchanged by the retirement of the development
    /// formats, so a version-2 document that still carries their sections
    /// decodes, ignores them and validates on the sections that remain.
    #[test]
    fn a_version_two_document_with_retired_format_sections_still_decodes() {
        let policy = OpenBudgetPolicy::default();
        let mut wire = serde_json::to_value(&policy).expect("serialize the accepted defaults");
        let document = wire.as_object_mut().expect("a policy is a JSON object");
        for retired in ["orc", "avro", "paimon", "iceberg", "delta", "hudi"] {
            document.insert(
                retired.to_string(),
                serde_json::json!({ "subjectRetainedBytes": 0 }),
            );
        }
        let decoded: OpenBudgetPolicy =
            serde_json::from_value(wire).expect("retired sections are ignored");
        assert_eq!(decoded, policy);
        decoded.validate().expect("the remaining sections validate");
    }
}
