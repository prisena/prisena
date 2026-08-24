use serde::{Deserialize, Serialize};

const KIBIBYTE: u64 = 1024;
const MEBIBYTE: u64 = 1024 * KIBIBYTE;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhysicalDetailBudgetPolicy {
    pub schema_version: u32,
    pub policy_version: String,
    pub request: PhysicalDetailRequestBudget,
    pub process: PhysicalDetailProcessBudget,
    pub remote: PhysicalDetailRemoteBudget,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhysicalDetailRequestBudget {
    pub default_items: u64,
    pub maximum_items: u64,
    pub decoded_item_bytes: u64,
    pub serialized_response_bytes: u64,
    pub stored_sample_bytes: u64,
    pub source_bytes: u64,
    pub working_high_water_bytes: u64,
    pub deadline_millis: u64,
    pub artifact_subjects: u64,
    pub blocking_tasks: u32,
    pub open_subjects: u32,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhysicalDetailProcessBudget {
    pub operations_per_window: u32,
    pub operations: u32,
    pub working_bytes: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhysicalDetailRemoteBudget {
    pub logical_requests: u64,
    pub http_attempts: u64,
    pub source_bytes: u64,
    pub wire_body_bytes: u64,
    pub unique_objects: u64,
    pub deadline_millis: u64,
}

impl Default for PhysicalDetailBudgetPolicy {
    fn default() -> Self {
        Self {
            schema_version: 1,
            policy_version: "physical-detail-v1".to_string(),
            request: PhysicalDetailRequestBudget {
                default_items: 100,
                maximum_items: 500,
                decoded_item_bytes: 256 * KIBIBYTE,
                serialized_response_bytes: 512 * KIBIBYTE,
                stored_sample_bytes: 64 * KIBIBYTE,
                source_bytes: 4 * MEBIBYTE,
                working_high_water_bytes: 8 * MEBIBYTE,
                deadline_millis: 5_000,
                artifact_subjects: 1,
                blocking_tasks: 1,
                open_subjects: 1,
            },
            process: PhysicalDetailProcessBudget {
                operations_per_window: 2,
                operations: 8,
                working_bytes: 64 * MEBIBYTE,
            },
            remote: PhysicalDetailRemoteBudget {
                logical_requests: 64,
                http_attempts: 96,
                source_bytes: 4 * MEBIBYTE,
                wire_body_bytes: 8 * MEBIBYTE,
                unique_objects: 1,
                deadline_millis: 5_000,
            },
        }
    }
}

impl PhysicalDetailBudgetPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1 {
            return Err(format!(
                "Unsupported Physical Detail budget schema version `{}`",
                self.schema_version
            ));
        }
        if self.policy_version.trim().is_empty() {
            return Err("Physical Detail budget policyVersion must not be empty".to_string());
        }
        let request = &self.request;
        let positive = [
            request.default_items,
            request.maximum_items,
            request.decoded_item_bytes,
            request.serialized_response_bytes,
            request.stored_sample_bytes,
            request.source_bytes,
            request.working_high_water_bytes,
            request.deadline_millis,
            request.artifact_subjects,
            u64::from(request.blocking_tasks),
            u64::from(request.open_subjects),
            u64::from(self.process.operations_per_window),
            u64::from(self.process.operations),
            self.process.working_bytes,
            self.remote.logical_requests,
            self.remote.http_attempts,
            self.remote.source_bytes,
            self.remote.wire_body_bytes,
            self.remote.unique_objects,
            self.remote.deadline_millis,
        ];
        if positive.contains(&0) {
            return Err("Physical Detail budget values must be greater than zero".to_string());
        }
        if request.default_items > request.maximum_items || request.maximum_items > 500 {
            return Err(
                "Physical Detail item limits must satisfy default <= maximum <= 500".to_string(),
            );
        }
        let encoded_sample_bytes = request
            .stored_sample_bytes
            .checked_add(2)
            .and_then(|value| value.checked_div(3))
            .and_then(|value| value.checked_mul(4))
            .ok_or_else(|| "Physical Detail stored-sample accounting overflowed".to_string())?;
        if request.decoded_item_bytes > request.serialized_response_bytes
            || encoded_sample_bytes > request.serialized_response_bytes
        {
            return Err(
                "Physical Detail serialized response cannot contain the stored sample".to_string(),
            );
        }
        if request.source_bytes > request.working_high_water_bytes {
            return Err(
                "Physical Detail source bytes cannot exceed working high-water bytes".to_string(),
            );
        }
        let required_process_working = request
            .working_high_water_bytes
            .checked_mul(u64::from(self.process.operations))
            .ok_or_else(|| {
                "Physical Detail process working-byte relationship overflowed".to_string()
            })?;
        if self.process.working_bytes < required_process_working
            || self.process.operations_per_window > self.process.operations
        {
            return Err(
                "Physical Detail process admission cannot cover its operation limits".to_string(),
            );
        }
        if self.remote.http_attempts < self.remote.logical_requests
            || self.remote.source_bytes > self.remote.wire_body_bytes
            || self.remote.source_bytes > request.source_bytes
            || self.remote.wire_body_bytes > request.working_high_water_bytes
            || self.remote.unique_objects > request.artifact_subjects
            || self.remote.deadline_millis > request.deadline_millis
        {
            return Err(
                "Remote Physical Detail limits exceed their request or transport envelope"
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
    fn accepted_physical_detail_v1_defaults_are_valid() {
        let policy = PhysicalDetailBudgetPolicy::default();
        policy.validate().expect("accepted defaults");
        assert_eq!(policy.schema_version, 1);
        assert_eq!(policy.policy_version, "physical-detail-v1");
        assert_eq!(policy.request.default_items, 100);
        assert_eq!(policy.request.maximum_items, 500);
        assert_eq!(policy.request.stored_sample_bytes, 64 * 1024);
        assert_eq!(policy.process.operations, 8);
        assert_eq!(policy.remote.logical_requests, 64);
    }

    #[test]
    fn physical_detail_validation_rejects_a_decoded_page_larger_than_its_response() {
        let mut policy = PhysicalDetailBudgetPolicy::default();
        policy.request.decoded_item_bytes = policy.request.serialized_response_bytes + 1;
        assert!(policy.validate().is_err());
    }

    #[test]
    fn physical_detail_remote_cannot_enlarge_the_request_subject_or_byte_envelope() {
        let mut source = PhysicalDetailBudgetPolicy::default();
        source.remote.source_bytes = source.request.source_bytes + 1;
        assert!(source.validate().is_err());

        let mut subjects = PhysicalDetailBudgetPolicy::default();
        subjects.remote.unique_objects = subjects.request.artifact_subjects + 1;
        assert!(subjects.validate().is_err());

        let mut working = PhysicalDetailBudgetPolicy::default();
        working.remote.wire_body_bytes = working.request.working_high_water_bytes + 1;
        assert!(working.validate().is_err());
    }
}
