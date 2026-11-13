//! Fixed native admission policy view. No BTreeMap/catalog/serde/String/error
//! constructor runs on this path. These source facts never issue a payer.
use prisena_format_plugin_contract::{
    WorkerJobPolicyV1, WorkerOpenReadPolicyV1,
    grpc_wire::{JobPolicySnapshot, policy_value},
};

/// Source-derived from the ACTUAL managed catalog, independently checked below.
/// A schema change must fail that exact test and regenerate this source value.
pub(super) const SCHEMA_SHA256: &str =
    "c6970578b842178a123c3789e294653847425a7f00f80fcb4e20957ca8a8fd59";
const KEYS: [&str; 15] = [
    "cancelDrainSeconds",
    "credentialWaitSeconds",
    "evidence.windowRows",
    "generateExecutionSeconds",
    "openBudget.openDeadlineSeconds",
    "openBudget.processRetainedMib",
    "openBudget.processSessions",
    "openBudget.sessionRetainedMib",
    "queryExecutionSeconds",
    "resultBatchSummaries",
    "resultCellCharacters",
    "resultPayloadMib",
    "resultRows",
    "runMetricsMib",
    "unclaimedResultSeconds",
];
/// Exact same catalog ranges, including both optional execution durations.
const BOUNDS: [(u64, u64); 15] = [
    (1, 300),
    (1, 300),
    (10, 500),
    (1, 86400),
    (25, 120),
    (192, 4096),
    (1, 64),
    (192, 512),
    (1, 86400),
    (1, 4096),
    (64, 65536),
    (1, 64),
    (1, 100000),
    (16, 512),
    (5, 86400),
];
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Error {
    Identity,
    Missing,
    Unknown,
    Duplicate,
    Type,
    Range,
    Incoherent,
}
pub(super) struct PolicyWork {
    values: [Option<u64>; 15],
    seen: u16,
}
impl PolicyWork {
    pub(super) fn new() -> Self {
        Self {
            values: [None; 15],
            seen: 0,
        }
    }
    pub(super) fn requested_layout() -> std::alloc::Layout {
        std::alloc::Layout::new::<Self>()
    }
    pub(super) fn decode(
        &mut self,
        snapshot: &JobPolicySnapshot,
    ) -> Result<(u64, WorkerJobPolicyV1), Error> {
        self.values.fill(None);
        self.seen = 0;
        if snapshot.policy_schema_sha256.as_deref() != Some(SCHEMA_SHA256) {
            return Err(Error::Identity);
        }
        let revision = canonical_revision(
            snapshot
                .settings_revision
                .as_deref()
                .ok_or(Error::Identity)?,
        )?;
        if snapshot.values.len() != KEYS.len() {
            return Err(Error::Missing);
        }
        for value in &snapshot.values {
            let key = value.key.as_deref().ok_or(Error::Missing)?;
            let index = KEYS
                .iter()
                .position(|expected| *expected == key)
                .ok_or(Error::Unknown)?;
            let bit = 1u16 << index;
            if self.seen & bit != 0 {
                return Err(Error::Duplicate);
            }
            self.seen |= bit;
            self.values[index] = match value.value.as_ref() {
                Some(policy_value::Value::UnsignedInteger(value)) => {
                    let (minimum, maximum) = BOUNDS[index];
                    if !(minimum..=maximum).contains(value) {
                        return Err(Error::Range);
                    }
                    Some(*value)
                }
                Some(policy_value::Value::Unset(true)) if index == 3 || index == 8 => None,
                _ => return Err(Error::Type),
            };
        }
        if self.seen != (1u16 << KEYS.len()) - 1 {
            return Err(Error::Missing);
        }
        let required = |index: usize| self.values[index].ok_or(Error::Type);
        let open_read = WorkerOpenReadPolicyV1 {
            session_retained_mib: required(7)?,
            process_retained_mib: required(5)?,
            process_sessions: required(6)?,
            open_deadline_seconds: required(4)?,
            evidence_window_rows: required(2)?,
        };
        if open_read.session_retained_mib > open_read.process_retained_mib {
            return Err(Error::Incoherent);
        }
        Ok((
            revision,
            WorkerJobPolicyV1 {
                credential_wait_seconds: required(1)?,
                cancel_drain_seconds: required(0)?,
                query_execution_seconds: self.values[8],
                generate_execution_seconds: self.values[3],
                result_rows: required(12)?,
                result_batch_summaries: required(9)?,
                result_cell_characters: required(10)?,
                result_payload_mib: required(11)?,
                unclaimed_result_seconds: required(14)?,
                run_metrics_mib: required(13)?,
                open_read,
            },
        ))
    }
}
pub(super) fn canonical_revision(value: &str) -> Result<u64, Error> {
    let digits = value.strip_prefix("settings-").ok_or(Error::Identity)?;
    if digits.is_empty()
        || (digits.len() > 1 && digits.starts_with('0'))
        || !digits.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(Error::Identity);
    }
    digits.parse().map_err(|_| Error::Identity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_format_plugin_contract::{
        decode_worker_job_policy_v1, encode_worker_job_policy_v1,
        managed_worker_job_policy_catalog_v1, worker_job_policy_schema_sha256_v1,
    };
    fn snapshot() -> JobPolicySnapshot {
        JobPolicySnapshot {
            settings_revision: Some("settings-7".into()),
            policy_schema_sha256: Some(SCHEMA_SHA256.into()),
            values: encode_worker_job_policy_v1(WorkerJobPolicyV1::default()),
        }
    }
    #[test]
    fn native_policy_source_identity_and_every_range_match_actual_managed_catalog() {
        assert_eq!(SCHEMA_SHA256, worker_job_policy_schema_sha256_v1().0);
        let catalog = managed_worker_job_policy_catalog_v1();
        for (index, key) in KEYS.iter().enumerate() {
            let actual = catalog
                .worker_jobs
                .settings
                .iter()
                .chain(&catalog.open_read)
                .find(|v| v.key == *key)
                .unwrap();
            assert_eq!(BOUNDS[index], (actual.minimum, actual.maximum));
        }
        let snapshot = snapshot();
        assert_eq!(
            PolicyWork::new().decode(&snapshot).unwrap(),
            (7, decode_worker_job_policy_v1(&snapshot.values).unwrap())
        );
        for index in 0..KEYS.len() {
            for value in [
                BOUNDS[index].0 - 1,
                BOUNDS[index].0,
                BOUNDS[index].1,
                BOUNDS[index].1 + 1,
            ] {
                let mut changed = snapshot.clone();
                changed
                    .values
                    .iter_mut()
                    .find(|v| v.key.as_deref() == Some(KEYS[index]))
                    .unwrap()
                    .value = Some(policy_value::Value::UnsignedInteger(value));
                assert_eq!(
                    PolicyWork::new().decode(&changed).is_ok(),
                    decode_worker_job_policy_v1(&changed.values).is_ok(),
                    "{} = {}",
                    KEYS[index],
                    value
                );
            }
        }
        for bad in [
            "settings-",
            "settings-01",
            "settings-+1",
            "settings- 1",
            "settings-18446744073709551616",
            "other-1",
        ] {
            assert_eq!(canonical_revision(bad), Err(Error::Identity));
        }
    }
    #[test]
    fn native_policy_rejects_unknown_duplicate_missing_wrong_type_without_owned_errors() {
        let original = snapshot();
        for mutation in 0..5 {
            let mut changed = original.clone();
            match mutation {
                0 => changed.values[0].key = Some("unknown-key".into()),
                1 => changed.values[0] = changed.values[1].clone(),
                2 => {
                    changed.values.pop();
                }
                3 => changed.values[0].value = Some(policy_value::Value::Unset(true)),
                _ => changed.values[0].value = Some(policy_value::Value::Text("wrong".into())),
            }
            assert!(PolicyWork::new().decode(&changed).is_err());
        }
    }
}
