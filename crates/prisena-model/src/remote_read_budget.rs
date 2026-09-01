use serde::{Deserialize, Serialize};

const KIBIBYTE: u64 = 1024;
const MEBIBYTE: u64 = 1024 * KIBIBYTE;
const GIBIBYTE: u64 = 1024 * MEBIBYTE;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteReadBudgetPolicy {
    pub schema_version: u32,
    pub policy_version: u32,
    pub connect_timeout_millis: u64,
    pub control_attempt_timeout_millis: u64,
    pub range_attempt_timeout_millis: u64,
    pub retry_window_millis: u64,
    pub attempts_per_request: u64,
    pub maximum_range_bytes: u64,
    pub sanitized_error_body_bytes: u64,
    pub operations: RemoteOperationBudgetSet,
    pub transport: RemoteTransportBudget,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteOperationBudgetSet {
    pub parquet_open: RemoteOperationBudget,
    pub paimon_open: RemoteOperationBudget,
    #[serde(default = "default_iceberg_open_budget")]
    pub iceberg_open: RemoteOperationBudget,
    #[serde(default = "default_delta_open_budget")]
    pub delta_open: RemoteOperationBudget,
    #[serde(default = "default_hudi_open_budget")]
    pub hudi_open: RemoteOperationBudget,
    pub live_read: RemoteOperationBudget,
    pub query: RemoteOperationBudget,
    pub physical_detail: RemoteOperationBudget,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteOperationBudget {
    pub deadline_millis: u64,
    pub logical_requests: u64,
    pub http_attempts: u64,
    pub source_bytes: u64,
    pub wire_body_bytes: u64,
    pub unique_objects: u64,
    pub list_pages: Option<u64>,
    pub list_items: Option<u64>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteTransportBudget {
    pub client_active_attempts: u32,
    pub client_pending_attempts: u32,
    pub process_active_attempts: u32,
    pub process_pending_attempts: u32,
    pub client_buffer_bytes: u64,
    pub process_buffer_bytes: u64,
    pub cache_block_bytes: u64,
    pub process_cache_bytes: u64,
    pub process_cache_entries: u64,
    pub revision_cache_bytes: u64,
    pub revision_cache_entries: u64,
}

impl Default for RemoteReadBudgetPolicy {
    fn default() -> Self {
        Self {
            schema_version: 2,
            policy_version: 2,
            connect_timeout_millis: 5_000,
            control_attempt_timeout_millis: 15_000,
            range_attempt_timeout_millis: 30_000,
            retry_window_millis: 15_000,
            attempts_per_request: 3,
            maximum_range_bytes: 8 * MEBIBYTE,
            sanitized_error_body_bytes: 64 * KIBIBYTE,
            operations: RemoteOperationBudgetSet {
                parquet_open: operation(
                    60_000,
                    8_192,
                    12_288,
                    512 * MEBIBYTE,
                    768 * MEBIBYTE,
                    2_048,
                    true,
                ),
                paimon_open: operation(
                    300_000,
                    20_000,
                    30_000,
                    2 * GIBIBYTE,
                    3 * GIBIBYTE,
                    2_048,
                    true,
                ),
                iceberg_open: default_iceberg_open_budget(),
                delta_open: default_delta_open_budget(),
                hudi_open: default_hudi_open_budget(),
                live_read: operation(
                    60_000,
                    2_048,
                    3_072,
                    256 * MEBIBYTE,
                    384 * MEBIBYTE,
                    2_048,
                    false,
                ),
                query: operation(
                    300_000,
                    20_000,
                    30_000,
                    2 * GIBIBYTE,
                    3 * GIBIBYTE,
                    2_048,
                    false,
                ),
                physical_detail: operation(5_000, 64, 96, 4 * MEBIBYTE, 8 * MEBIBYTE, 1, false),
            },
            transport: RemoteTransportBudget {
                client_active_attempts: 8,
                client_pending_attempts: 16,
                process_active_attempts: 32,
                process_pending_attempts: 64,
                client_buffer_bytes: 64 * MEBIBYTE,
                process_buffer_bytes: 128 * MEBIBYTE,
                cache_block_bytes: MEBIBYTE,
                process_cache_bytes: 128 * MEBIBYTE,
                process_cache_entries: 4_096,
                revision_cache_bytes: 32 * MEBIBYTE,
                revision_cache_entries: 1_024,
            },
        }
    }
}

impl RemoteReadBudgetPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 2 || self.policy_version != 2 {
            return Err("Unsupported Remote Read budget version".to_string());
        }
        let positive = [
            self.connect_timeout_millis,
            self.control_attempt_timeout_millis,
            self.range_attempt_timeout_millis,
            self.retry_window_millis,
            self.attempts_per_request,
            self.maximum_range_bytes,
            self.sanitized_error_body_bytes,
            u64::from(self.transport.client_active_attempts),
            u64::from(self.transport.client_pending_attempts),
            u64::from(self.transport.process_active_attempts),
            u64::from(self.transport.process_pending_attempts),
            self.transport.client_buffer_bytes,
            self.transport.process_buffer_bytes,
            self.transport.cache_block_bytes,
            self.transport.process_cache_bytes,
            self.transport.process_cache_entries,
            self.transport.revision_cache_bytes,
            self.transport.revision_cache_entries,
        ];
        if positive.contains(&0) {
            return Err("Remote Read budget values must be greater than zero".to_string());
        }
        if u8::try_from(self.attempts_per_request).is_err() {
            return Err("Remote attemptsPerRequest must fit the runtime retry counter".to_string());
        }
        for (name, value) in [
            ("maximumRangeBytes", self.maximum_range_bytes),
            ("sanitizedErrorBodyBytes", self.sanitized_error_body_bytes),
            ("clientBufferBytes", self.transport.client_buffer_bytes),
            ("processBufferBytes", self.transport.process_buffer_bytes),
            ("cacheBlockBytes", self.transport.cache_block_bytes),
        ] {
            if u32::try_from(value).is_err() {
                return Err(format!(
                    "Remote {name} must fit the runtime semaphore permit width"
                ));
            }
        }
        for operation in [
            &self.operations.parquet_open,
            &self.operations.paimon_open,
            &self.operations.iceberg_open,
            &self.operations.delta_open,
            &self.operations.hudi_open,
            &self.operations.live_read,
            &self.operations.query,
            &self.operations.physical_detail,
        ] {
            validate_operation(operation)?;
            if self.sanitized_error_body_bytes > operation.wire_body_bytes {
                return Err(
                    "Remote sanitized error body cannot exceed an operation wire budget"
                        .to_string(),
                );
            }
        }
        let transport = &self.transport;
        if transport.client_pending_attempts < transport.client_active_attempts
            || transport.process_active_attempts < transport.client_active_attempts
            || transport.process_pending_attempts < transport.process_active_attempts
            || transport.client_buffer_bytes < self.maximum_range_bytes
            || transport.client_buffer_bytes < self.sanitized_error_body_bytes
            || transport.process_buffer_bytes < transport.client_buffer_bytes
            || transport.cache_block_bytes > self.maximum_range_bytes
            || transport.process_cache_bytes < transport.cache_block_bytes
            || transport.revision_cache_bytes < transport.cache_block_bytes
        {
            return Err("Remote transport admission limits are contradictory".to_string());
        }
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)]
fn operation(
    deadline_millis: u64,
    logical_requests: u64,
    http_attempts: u64,
    source_bytes: u64,
    wire_body_bytes: u64,
    unique_objects: u64,
    list_capable: bool,
) -> RemoteOperationBudget {
    RemoteOperationBudget {
        deadline_millis,
        logical_requests,
        http_attempts,
        source_bytes,
        wire_body_bytes,
        unique_objects,
        list_pages: list_capable.then_some(64),
        list_items: list_capable.then_some(32_768),
    }
}

fn default_hudi_open_budget() -> RemoteOperationBudget {
    operation(
        300_000,
        20_000,
        30_000,
        2 * GIBIBYTE,
        3 * GIBIBYTE,
        2_048,
        true,
    )
}

fn default_delta_open_budget() -> RemoteOperationBudget {
    operation(
        300_000,
        20_000,
        30_000,
        2 * GIBIBYTE,
        3 * GIBIBYTE,
        2_048,
        true,
    )
}

fn default_iceberg_open_budget() -> RemoteOperationBudget {
    operation(
        300_000,
        20_000,
        30_000,
        2 * GIBIBYTE,
        3 * GIBIBYTE,
        2_048,
        true,
    )
}

fn validate_operation(operation: &RemoteOperationBudget) -> Result<(), String> {
    let positive = [
        operation.deadline_millis,
        operation.logical_requests,
        operation.http_attempts,
        operation.source_bytes,
        operation.wire_body_bytes,
        operation.unique_objects,
    ];
    if positive.contains(&0) {
        return Err("Remote operation limits must be greater than zero".to_string());
    }
    if operation.http_attempts < operation.logical_requests
        || operation.source_bytes > operation.wire_body_bytes
        || operation.list_pages.is_some() != operation.list_items.is_some()
        || operation.list_pages == Some(0)
        || operation.list_items == Some(0)
    {
        return Err("Remote operation limits are contradictory".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepted_remote_read_v2_defaults_are_valid() {
        let policy = RemoteReadBudgetPolicy::default();
        policy.validate().expect("accepted defaults");
        assert_eq!(policy.schema_version, 2);
        assert_eq!(policy.policy_version, 2);
        assert_eq!(policy.attempts_per_request, 3);
        assert_eq!(policy.operations.paimon_open.logical_requests, 20_000);
        assert_eq!(policy.operations.paimon_open.unique_objects, 2_048);
        assert_eq!(policy.operations.iceberg_open.unique_objects, 2_048);
        assert_eq!(policy.operations.delta_open.unique_objects, 2_048);
        assert_eq!(policy.operations.hudi_open.unique_objects, 2_048);
        assert_eq!(policy.operations.physical_detail.logical_requests, 64);
        assert_eq!(policy.transport.process_cache_entries, 4_096);
    }

    #[test]
    fn hudi_open_has_an_additive_backward_compatible_policy_field() {
        let policy = RemoteReadBudgetPolicy::default();
        let mut wire = serde_json::to_value(&policy).unwrap();
        wire["operations"]
            .as_object_mut()
            .unwrap()
            .remove("hudiOpen");
        let decoded: RemoteReadBudgetPolicy = serde_json::from_value(wire).unwrap();
        assert_eq!(decoded.operations.hudi_open, policy.operations.hudi_open);
        decoded.validate().unwrap();
    }

    #[test]
    fn iceberg_open_has_an_additive_backward_compatible_policy_field() {
        let policy = RemoteReadBudgetPolicy::default();
        let mut wire = serde_json::to_value(&policy).unwrap();
        wire["operations"]
            .as_object_mut()
            .unwrap()
            .remove("icebergOpen");
        let decoded: RemoteReadBudgetPolicy = serde_json::from_value(wire).unwrap();
        assert_eq!(
            decoded.operations.iceberg_open,
            policy.operations.iceberg_open
        );
        decoded.validate().unwrap();
    }

    #[test]
    fn delta_open_has_an_additive_backward_compatible_policy_field() {
        let policy = RemoteReadBudgetPolicy::default();
        let mut wire = serde_json::to_value(&policy).unwrap();
        wire["operations"]
            .as_object_mut()
            .unwrap()
            .remove("deltaOpen");
        let decoded: RemoteReadBudgetPolicy = serde_json::from_value(wire).unwrap();
        assert_eq!(decoded.operations.delta_open, policy.operations.delta_open);
        decoded.validate().unwrap();
    }

    #[test]
    fn remote_read_validation_rejects_an_error_body_larger_than_an_operation_wire_budget() {
        let mut policy = RemoteReadBudgetPolicy::default();
        policy.sanitized_error_body_bytes = policy.operations.physical_detail.wire_body_bytes + 1;
        assert!(policy.validate().is_err());
    }

    #[test]
    fn remote_read_validation_rejects_runtime_inexpressible_transport_values() {
        let attempts = RemoteReadBudgetPolicy {
            attempts_per_request: u64::from(u8::MAX) + 1,
            ..RemoteReadBudgetPolicy::default()
        };
        assert!(attempts.validate().is_err());

        let defaults = RemoteReadBudgetPolicy::default();
        let error_lane = RemoteReadBudgetPolicy {
            transport: RemoteTransportBudget {
                client_buffer_bytes: defaults.sanitized_error_body_bytes - 1,
                ..defaults.transport.clone()
            },
            ..defaults.clone()
        };
        assert!(error_lane.validate().is_err());

        let cache_block = RemoteReadBudgetPolicy {
            transport: RemoteTransportBudget {
                cache_block_bytes: defaults.maximum_range_bytes + 1,
                ..defaults.transport.clone()
            },
            ..defaults.clone()
        };
        assert!(cache_block.validate().is_err());

        let semaphore = RemoteReadBudgetPolicy {
            transport: RemoteTransportBudget {
                process_buffer_bytes: u64::from(u32::MAX) + 1,
                ..defaults.transport.clone()
            },
            ..defaults
        };
        assert!(semaphore.validate().is_err());
    }
}
