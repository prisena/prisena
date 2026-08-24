use serde::{Deserialize, Serialize};

const KIBIBYTE: u64 = 1024;
const MEBIBYTE: u64 = 1024 * KIBIBYTE;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunEvidenceBudgetPolicy {
    pub schema_version: u32,
    pub policy_version: String,
    pub account: QueryScanAccountBudget,
    pub process: ProcessRunEvidenceBudget,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryScanAccountBudget {
    pub retained_bytes: u64,
    pub required_core_bytes: u64,
    pub scan_instances: u64,
    pub pushed_expression_nodes: u64,
    pub pushed_expression_bytes: u64,
    pub typed_literal_bytes: u64,
    pub optional_decision_items: u64,
    pub manifest_decisions: u64,
    pub entry_decisions: u64,
    pub partition_bucket_decisions: u64,
    pub split_decisions: u64,
    pub planned_file_links: u64,
    pub observed_read_records: u64,
    pub runtime_pruning_index_records: u64,
    pub plan_projection_links: u64,
    pub warnings: u64,
    pub warning_text_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessRunEvidenceBudget {
    pub retained_bytes: u64,
    pub accounts: u64,
}

impl Default for RunEvidenceBudgetPolicy {
    fn default() -> Self {
        Self {
            schema_version: 1,
            policy_version: "run-evidence-v1".to_string(),
            account: QueryScanAccountBudget {
                retained_bytes: 16 * MEBIBYTE,
                required_core_bytes: MEBIBYTE,
                scan_instances: 16,
                pushed_expression_nodes: 4_096,
                pushed_expression_bytes: MEBIBYTE,
                typed_literal_bytes: 256 * KIBIBYTE,
                optional_decision_items: 50_000,
                manifest_decisions: 8_192,
                entry_decisions: 20_000,
                partition_bucket_decisions: 20_000,
                split_decisions: 20_000,
                planned_file_links: 20_000,
                observed_read_records: 20_000,
                runtime_pruning_index_records: 20_000,
                plan_projection_links: 4_096,
                warnings: 64,
                warning_text_bytes: 64 * KIBIBYTE,
            },
            process: ProcessRunEvidenceBudget {
                retained_bytes: 256 * MEBIBYTE,
                accounts: 256,
            },
        }
    }
}

impl RunEvidenceBudgetPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1 {
            return Err(format!(
                "Unsupported Run Evidence budget schema version `{}`",
                self.schema_version
            ));
        }
        if self.policy_version.trim().is_empty() {
            return Err("Run Evidence budget policyVersion must not be empty".to_string());
        }
        let account = &self.account;
        let positive = [
            account.retained_bytes,
            account.required_core_bytes,
            account.scan_instances,
            account.pushed_expression_nodes,
            account.pushed_expression_bytes,
            account.typed_literal_bytes,
            account.optional_decision_items,
            account.manifest_decisions,
            account.entry_decisions,
            account.partition_bucket_decisions,
            account.split_decisions,
            account.planned_file_links,
            account.observed_read_records,
            account.runtime_pruning_index_records,
            account.plan_projection_links,
            account.warnings,
            account.warning_text_bytes,
            self.process.retained_bytes,
            self.process.accounts,
        ];
        if positive.contains(&0) {
            return Err("Run Evidence budget values must be greater than zero".to_string());
        }
        if account.required_core_bytes > account.retained_bytes
            || account.retained_bytes > self.process.retained_bytes
        {
            return Err(
                "Run Evidence required core, Account, and process bytes must be ordered"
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
    fn accepted_run_evidence_v1_defaults_are_valid() {
        let policy = RunEvidenceBudgetPolicy::default();
        policy.validate().expect("accepted defaults");
        assert_eq!(policy.schema_version, 1);
        assert_eq!(policy.policy_version, "run-evidence-v1");
        assert_eq!(policy.account.retained_bytes, 16 * 1024 * 1024);
        assert_eq!(policy.account.scan_instances, 16);
        assert_eq!(policy.account.optional_decision_items, 50_000);
        assert_eq!(policy.process.accounts, 256);
    }

    #[test]
    fn run_evidence_validation_rejects_invalid_versions_and_byte_ordering() {
        let policy = RunEvidenceBudgetPolicy {
            schema_version: 2,
            ..RunEvidenceBudgetPolicy::default()
        };
        assert!(policy.validate().is_err());

        let default = RunEvidenceBudgetPolicy::default();
        let policy = RunEvidenceBudgetPolicy {
            account: QueryScanAccountBudget {
                required_core_bytes: default.account.retained_bytes + 1,
                ..default.account.clone()
            },
            ..default
        };
        assert!(policy.validate().is_err());

        let default = RunEvidenceBudgetPolicy::default();
        let policy = RunEvidenceBudgetPolicy {
            account: QueryScanAccountBudget {
                retained_bytes: default.process.retained_bytes + 1,
                ..default.account.clone()
            },
            ..default
        };
        assert!(policy.validate().is_err());

        let default = RunEvidenceBudgetPolicy::default();
        let policy = RunEvidenceBudgetPolicy {
            account: QueryScanAccountBudget {
                scan_instances: 0,
                ..default.account.clone()
            },
            ..default
        };
        assert!(policy.validate().is_err());
    }
}
