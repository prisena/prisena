//! Versioned, shell-adjustable defaults for future Open attempts.
//!
//! Values live here rather than in capture loops. A caller may replace the
//! policy when it constructs a Workbench; each Open attempt clones one policy
//! and therefore cannot change underneath an in-progress or published Session.
//!
//! The policy is the cross-format envelope only. What one format's Open may
//! capture is that plugin's own cap, beside the code that captures it
//! (`prisena_parquet::ParquetOpenBudget`, `prisena_csv::CsvOpenBudget`).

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

        if self.common.session_retained_bytes > self.common.attempt_accounted_high_water_bytes {
            return Err(
                "Session retained bytes cannot exceed attempt accounted high-water bytes"
                    .to_string(),
            );
        }
        if self.common.session_retained_bytes > self.process.retained_bytes {
            return Err("Session retained bytes cannot exceed process retained bytes".to_string());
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
        let wire = serde_json::to_value(&policy).expect("serialize the accepted defaults");
        let decoded: OpenBudgetPolicy =
            serde_json::from_value(wire).expect("the accepted defaults round-trip");
        assert_eq!(decoded, policy);
    }

    #[test]
    fn rejects_cross_limit_contradictions_without_clamping() {
        let mut policy = OpenBudgetPolicy::default();
        policy.common.session_retained_bytes = policy.process.retained_bytes + 1;
        assert!(policy.validate().is_err());

        let mut policy = OpenBudgetPolicy::default();
        policy.common.max_open_subjects = 33;
        assert!(policy.validate().is_err());
    }

    /// Schema version 2 is unchanged by the retirement of the development
    /// formats and by the move of the Parquet and CSV caps into their own
    /// crates, so a version-2 document that still carries format sections
    /// decodes, ignores them and validates on the sections that remain.
    #[test]
    fn a_version_two_document_with_format_sections_still_decodes() {
        let policy = OpenBudgetPolicy::default();
        let mut wire = serde_json::to_value(&policy).expect("serialize the accepted defaults");
        let document = wire.as_object_mut().expect("a policy is a JSON object");
        for format in [
            "parquet", "csv", "orc", "avro", "paimon", "iceberg", "delta", "hudi",
        ] {
            document.insert(
                format.to_string(),
                serde_json::json!({ "subjectRetainedBytes": 0 }),
            );
        }
        let decoded: OpenBudgetPolicy =
            serde_json::from_value(wire).expect("format sections are ignored");
        assert_eq!(decoded, policy);
        decoded.validate().expect("the remaining sections validate");
    }
}
