//! Bounded operation failures, distinct from transport and source authority.
use crate::grpc::{CONTROL_ENCODED_MESSAGE_BYTES, wire};
use prost::Message;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_OPERATION_DIAGNOSTIC_BYTES: usize = 2 * 1024;
pub const MAX_OPERATION_FAILURE_VALUE_BYTES: usize = 96;
pub const MAX_FAILURE_ORIGIN_BYTES: usize = 160;
pub const MAX_DEVELOPER_DETAIL_BYTES: usize = 2 * 1024;
pub const OPERATION_FAILURE_STATUS: &str = "prisena-operation-failure-v1";
const MAX_STATUS_FAILURE_BYTES: usize =
    MAX_OPERATION_DIAGNOSTIC_BYTES + MAX_DEVELOPER_DETAIL_BYTES + 512;
const DETAIL_PATTERN: &str = r"^[^\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]+$";
const FAILURE_VALUE_PATTERN: &str = r"^[\u0020-\u007e]+$";
pub const FAILURE_ORIGIN_PATTERN: &str = r"^(crates/|plugins/formats/)([A-Za-z0-9][A-Za-z0-9._+-]*/)*[A-Za-z0-9][A-Za-z0-9._+-]*\.rs:[1-9][0-9]*:[1-9][0-9]*$";

pub fn valid_failure_origin(origin: &str) -> bool {
    fn positive_decimal(value: &str) -> bool {
        !value.starts_with('0')
            && value.bytes().all(|byte| byte.is_ascii_digit())
            && value.parse::<u32>().is_ok()
    }
    if origin.len() > MAX_FAILURE_ORIGIN_BYTES {
        return false;
    }
    let Some((file_and_line, column)) = origin.rsplit_once(':') else {
        return false;
    };
    let Some((file, line)) = file_and_line.rsplit_once(':') else {
        return false;
    };
    (file.starts_with("crates/") || file.starts_with("plugins/formats/"))
        && file.ends_with(".rs")
        && file.split('/').all(|part| {
            part.as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphanumeric)
                && part.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'+' | b'-')
                })
                && !part.contains("..")
        })
        && positive_decimal(line)
        && positive_decimal(column)
}

#[derive(Clone, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DeveloperDetailV1 {
    #[schemars(
        regex = "DETAIL_PATTERN",
        length(min = 1, max = "MAX_DEVELOPER_DETAIL_BYTES")
    )]
    pub message: String,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unclassified: bool,
}

impl std::fmt::Debug for DeveloperDetailV1 {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("DeveloperDetailV1([REDACTED])")
    }
}

impl std::fmt::Debug for wire::DeveloperDetail {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("DeveloperDetail([REDACTED])")
    }
}

impl DeveloperDetailV1 {
    pub fn is_valid(&self) -> bool {
        valid_developer_detail(&self.message, self.unclassified)
    }

    fn from_wire(value: &wire::DeveloperDetail) -> Result<Self, &'static str> {
        if !valid_developer_detail(&value.message, value.unclassified) {
            return Err("invalidDeveloperDetail");
        }
        Ok(Self {
            message: value.message.clone(),
            truncated: value.truncated,
            unclassified: value.unclassified,
        })
    }
}

fn valid_developer_detail(message: &str, unclassified: bool) -> bool {
    !message.is_empty()
        && message.len() <= MAX_DEVELOPER_DETAIL_BYTES
        && message
            .chars()
            .all(|ch| !ch.is_control() || (!unclassified && matches!(ch, '\n' | '\r' | '\t')))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum OperationFailureStage {
    Planning,
    Execution,
    Projection,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum QueryPlanningCategory {
    UnknownTable,
    ReadOnlyRequired,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationDiagnosticV1 {
    pub stage: OperationFailureStage,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "QueryPlanningCategory::json_schema")]
    pub planning_category: Option<QueryPlanningCategory>,
    #[schemars(
        regex = "DETAIL_PATTERN",
        length(min = 1, max = "MAX_OPERATION_DIAGNOSTIC_BYTES")
    )]
    pub message: String,
    pub truncated: bool,
}

impl OperationDiagnosticV1 {
    /// Callers must classify the source as public before construction. A byte
    /// bound is not a sanitizer for arbitrary engine, IO or credential errors.
    pub fn public_message(stage: OperationFailureStage, message: &str) -> Option<Self> {
        if message.is_empty()
            || message
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return None;
        }
        let mut end = message.len().min(MAX_OPERATION_DIAGNOSTIC_BYTES);
        while !message.is_char_boundary(end) {
            end -= 1;
        }
        Some(Self {
            stage,
            planning_category: None,
            message: message[..end].to_owned(),
            truncated: end < message.len(),
        })
    }

    pub fn public_planning_message(category: QueryPlanningCategory, message: &str) -> Option<Self> {
        let mut diagnostic = Self::public_message(OperationFailureStage::Planning, message)?;
        diagnostic.planning_category = Some(category);
        Some(diagnostic)
    }

    pub fn is_valid(&self) -> bool {
        !self.message.is_empty()
            && self.message.len() <= MAX_OPERATION_DIAGNOSTIC_BYTES
            && (self.planning_category.is_none() || self.stage == OperationFailureStage::Planning)
            && !self
                .message
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    }
    fn to_wire(&self) -> wire::OperationDiagnostic {
        wire::OperationDiagnostic {
            stage: match self.stage {
                OperationFailureStage::Planning => 1,
                OperationFailureStage::Execution => 2,
                OperationFailureStage::Projection => 3,
            },
            message: self.message.clone(),
            truncated: self.truncated,
            planning_category: match self.planning_category {
                None => 0,
                Some(QueryPlanningCategory::UnknownTable) => 1,
                Some(QueryPlanningCategory::ReadOnlyRequired) => 2,
            },
        }
    }
    fn from_wire(value: &wire::OperationDiagnostic) -> Result<Self, &'static str> {
        let stage = match value.stage {
            1 => OperationFailureStage::Planning,
            2 => OperationFailureStage::Execution,
            3 => OperationFailureStage::Projection,
            _ => return Err("invalidDiagnosticStage"),
        };
        let result = Self {
            stage,
            planning_category: match value.planning_category {
                0 => None,
                1 => Some(QueryPlanningCategory::UnknownTable),
                2 => Some(QueryPlanningCategory::ReadOnlyRequired),
                _ => return Err("invalidPlanningDiagnosticCategory"),
            },
            message: value.message.clone(),
            truncated: value.truncated,
        };
        if result.is_valid() {
            Ok(result)
        } else {
            Err("invalidDiagnosticMessage")
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationFailureV1 {
    #[schemars(
        regex = "FAILURE_VALUE_PATTERN",
        length(min = 1, max = "MAX_OPERATION_FAILURE_VALUE_BYTES")
    )]
    pub code: String,
    #[schemars(
        regex = "FAILURE_VALUE_PATTERN",
        length(min = 1, max = "MAX_OPERATION_FAILURE_VALUE_BYTES")
    )]
    pub subject: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostic: Option<OperationDiagnosticV1>,
    #[serde(default)]
    pub detail_omitted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(
        regex = "FAILURE_ORIGIN_PATTERN",
        length(min = 1, max = "MAX_FAILURE_ORIGIN_BYTES")
    )]
    pub origin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub developer_detail: Option<DeveloperDetailV1>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub developer_detail_omitted: bool,
}

impl OperationFailureV1 {
    pub fn to_wire(&self) -> wire::JobFailure {
        wire::JobFailure {
            code: Some(self.code.clone()),
            subject: Some(self.subject.clone()),
            diagnostic: self.diagnostic.as_ref().map(OperationDiagnosticV1::to_wire),
            detail_omitted: self.detail_omitted,
            origin: self.origin.clone(),
            developer_detail: self
                .developer_detail
                .as_ref()
                .map(|detail| wire::DeveloperDetail {
                    message: detail.message.clone(),
                    truncated: detail.truncated,
                    unclassified: detail.unclassified,
                }),
            developer_detail_omitted: self.developer_detail_omitted,
        }
    }
    pub fn from_wire(value: &wire::JobFailure) -> Result<Self, &'static str> {
        let valid = |v: &str| {
            !v.is_empty()
                && v.len() <= MAX_OPERATION_FAILURE_VALUE_BYTES
                && v.bytes().all(|c| (0x20..=0x7e).contains(&c))
        };
        let code = value.code.as_deref().unwrap_or("unspecified");
        let subject = value.subject.as_deref().unwrap_or("operation");
        if !valid(code)
            || !valid(subject)
            || (value.detail_omitted && value.diagnostic.is_some())
            || (value.developer_detail_omitted && value.developer_detail.is_some())
            || value
                .origin
                .as_deref()
                .is_some_and(|origin| !valid_failure_origin(origin))
        {
            return Err("invalidOperationFailure");
        }
        Ok(Self {
            code: code.into(),
            subject: subject.into(),
            diagnostic: value
                .diagnostic
                .as_ref()
                .map(OperationDiagnosticV1::from_wire)
                .transpose()?,
            detail_omitted: value.detail_omitted,
            origin: value.origin.clone(),
            developer_detail: value
                .developer_detail
                .as_ref()
                .map(DeveloperDetailV1::from_wire)
                .transpose()?,
            developer_detail_omitted: value.developer_detail_omitted,
        })
    }
    pub fn clear_developer_detail(&mut self) {
        self.developer_detail = None;
        self.developer_detail_omitted = false;
    }
    pub fn into_status(self) -> tonic::Status {
        tonic::Status::with_details(
            tonic::Code::FailedPrecondition,
            OPERATION_FAILURE_STATUS,
            self.to_wire().encode_to_vec().into(),
        )
    }
    /// Only the marked domain envelope is interpreted. Arbitrary status text
    /// and unmarked details remain transport errors, never user evidence.
    pub fn from_status(status: &tonic::Status) -> Option<Result<Self, &'static str>> {
        if status.code() != tonic::Code::FailedPrecondition
            || status.message() != OPERATION_FAILURE_STATUS
        {
            return None;
        }
        Some(if status.details().len() > MAX_STATUS_FAILURE_BYTES {
            Err("operationFailureTooLarge")
        } else {
            wire::JobFailure::decode(status.details())
                .map_err(|_| "invalidOperationFailureEncoding")
                .and_then(|v| {
                    if v.code.is_none() || v.subject.is_none() {
                        Err("missingOperationFailureIdentity")
                    } else {
                        Self::from_wire(&v)
                    }
                })
        })
    }
}

/// One Job channel snapshot event within the control message bound: its
/// failure detail is omitted, explicitly, only when the event would exceed
/// the bound with it.
pub fn bound_job_snapshot_event(
    mut snapshot: wire::JobSnapshot,
) -> Result<wire::JobEvent, tonic::Status> {
    let event = |snapshot| wire::JobEvent {
        event: Some(wire::job_event::Event::Snapshot(Box::new(snapshot))),
    };
    if event(snapshot.clone()).encoded_len() > CONTROL_ENCODED_MESSAGE_BYTES
        && let Some(failure) = &mut snapshot.failure
        && failure.developer_detail.take().is_some()
    {
        failure.developer_detail_omitted = true;
    }
    if event(snapshot.clone()).encoded_len() > CONTROL_ENCODED_MESSAGE_BYTES
        && let Some(failure) = &mut snapshot.failure
        && failure.diagnostic.take().is_some()
    {
        failure.detail_omitted = true;
    }
    let event = event(snapshot);
    if event.encoded_len() <= CONTROL_ENCODED_MESSAGE_BYTES {
        Ok(event)
    } else {
        Err(tonic::Status::resource_exhausted(
            "Job snapshot exceeds its encoded bound",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn failure() -> wire::JobFailure {
        OperationFailureV1 {
            code: "queryPlanningFailed".into(),
            subject: "sql".into(),
            diagnostic: OperationDiagnosticV1::public_message(
                OperationFailureStage::Planning,
                &"x".repeat(MAX_OPERATION_DIAGNOSTIC_BYTES),
            ),
            detail_omitted: false,
            ..Default::default()
        }
        .to_wire()
    }
    #[test]
    fn public_detail_is_utf8_bounded_without_accepting_controls() {
        let detail = OperationDiagnosticV1::public_message(
            OperationFailureStage::Planning,
            &"界".repeat(1000),
        )
        .unwrap();
        assert_eq!(detail.message.len(), 2046);
        assert!(detail.truncated);
        assert!(
            OperationDiagnosticV1::public_message(OperationFailureStage::Planning, "a\0b")
                .is_none()
        );
    }

    #[test]
    fn planning_categories_round_trip_only_at_the_planning_stage() {
        for category in [
            QueryPlanningCategory::UnknownTable,
            QueryPlanningCategory::ReadOnlyRequired,
        ] {
            let detail =
                OperationDiagnosticV1::public_planning_message(category, "reason").unwrap();
            let mut wire = detail.to_wire();
            assert_eq!(OperationDiagnosticV1::from_wire(&wire), Ok(detail));
            wire.stage = 2;
            assert!(OperationDiagnosticV1::from_wire(&wire).is_err());
            wire.stage = 1;
            wire.planning_category = 99;
            assert!(OperationDiagnosticV1::from_wire(&wire).is_err());
        }
        assert_eq!(failure().diagnostic.unwrap().planning_category, 0);
    }

    #[test]
    fn unclassified_detail_requires_escaped_controls() {
        let mut detail = wire::DeveloperDetail {
            message: "cause\nline".into(),
            truncated: false,
            unclassified: true,
        };
        assert!(DeveloperDetailV1::from_wire(&detail).is_err());
        detail.unclassified = false;
        assert!(DeveloperDetailV1::from_wire(&detail).is_ok());
        detail.unclassified = true;
        detail.message = "cause\\nline".into();
        let decoded = DeveloperDetailV1::from_wire(&detail).unwrap();
        assert!(decoded.unclassified);
        assert_eq!(decoded.message, "cause\\nline");
    }

    #[test]
    fn development_omission_preserves_the_public_diagnostic() {
        let mut failure = failure();
        failure.origin = Some("crates/native/src/lib.rs:4:7".into());
        failure.developer_detail = Some(wire::DeveloperDetail {
            message: "y".repeat(MAX_DEVELOPER_DETAIL_BYTES),
            truncated: false,
            unclassified: true,
        });
        let snapshot = wire::JobSnapshot {
            failure: Some(failure),
            result: Some(wire::ResultReference {
                query_run_envelope_json: Some(vec![b'x'; CONTROL_ENCODED_MESSAGE_BYTES - 2600]),
                ..Default::default()
            }),
            ..Default::default()
        };
        let event = bound_job_snapshot_event(snapshot).unwrap();
        assert!(event.encoded_len() <= CONTROL_ENCODED_MESSAGE_BYTES);
        let Some(wire::job_event::Event::Snapshot(snapshot)) = event.event else {
            panic!("expected a snapshot");
        };
        let decoded = OperationFailureV1::from_wire(&snapshot.failure.unwrap()).unwrap();
        assert!(decoded.developer_detail_omitted);
        assert!(decoded.developer_detail.is_none());
        assert!(decoded.diagnostic.is_some());
        assert!(!decoded.detail_omitted);
        assert_eq!(
            decoded.origin.as_deref(),
            Some("crates/native/src/lib.rs:4:7")
        );
    }
    #[test]
    fn a_job_snapshot_event_omits_detail_only_when_it_would_exceed_the_bound() {
        let snapshot = |envelope_bytes: usize| wire::JobSnapshot {
            job: Some(wire::JobReference {
                job_id: Some("job-1".into()),
            }),
            failure: Some(failure()),
            result: Some(wire::ResultReference {
                query_run_envelope_json: Some(vec![b'x'; envelope_bytes]),
                ..Default::default()
            }),
            ..Default::default()
        };
        let detail = |event: wire::JobEvent| match event.event {
            Some(wire::job_event::Event::Snapshot(snapshot)) => snapshot.failure.unwrap(),
            other => panic!("a snapshot event, not {other:?}"),
        };
        let small = detail(bound_job_snapshot_event(snapshot(1024)).unwrap());
        assert!(small.diagnostic.is_some() && !small.detail_omitted);
        let event =
            bound_job_snapshot_event(snapshot(CONTROL_ENCODED_MESSAGE_BYTES - 1024)).unwrap();
        assert!(event.encoded_len() <= CONTROL_ENCODED_MESSAGE_BYTES);
        let large = detail(event);
        assert!(large.diagnostic.is_none() && large.detail_omitted);
        assert_eq!(large.code.as_deref(), Some("queryPlanningFailed"));
        assert_eq!(
            bound_job_snapshot_event(snapshot(CONTROL_ENCODED_MESSAGE_BYTES))
                .unwrap_err()
                .code(),
            tonic::Code::ResourceExhausted
        );
    }
    #[test]
    fn a_maximal_ordinary_snapshot_keeps_its_failure_detail() {
        let mut f = failure();
        f.code = Some("c".repeat(96));
        f.subject = Some("s".repeat(96));
        let snapshot = wire::JobSnapshot {
            job: Some(wire::JobReference {
                job_id: Some("j".repeat(128)),
            }),
            failure: Some(f),
            job_policy_revision: Some("r".repeat(96)),
            admission_policy_revision: Some("r".repeat(96)),
            progress: Some(wire::JobProgress {
                phase: Some("p".repeat(64)),
                completed: Some(u64::MAX.to_string()),
                total: Some(u64::MAX.to_string()),
                current_table: Some("t".repeat(96)),
                current_format: Some("f".repeat(96)),
                acknowledged_rows: Some(u64::MAX),
                completed_outputs: Some(u32::MAX),
                total_outputs: Some(u32::MAX),
            }),
            worker_timing: Some(wire::WorkerJobTiming {
                execution_micros: Some(u64::MAX),
                finalization_micros: Some(u64::MAX),
                private_result_bytes: None,
                open_source_micros: Some(u64::MAX),
                open_read_micros: Some(u64::MAX),
                open_decode_micros: Some(u64::MAX),
                open_capture_micros: Some(u64::MAX),
                open_document_micros: Some(u64::MAX),
                query_queue_wait_micros: Some(u64::MAX),
                query_plan_micros: Some(u64::MAX),
                query_execute_micros: Some(u64::MAX),
                query_encode_micros: Some(u64::MAX),
                query_metrics_micros: Some(u64::MAX),
            }),
            ..Default::default()
        };
        let Some(wire::job_event::Event::Snapshot(bounded)) =
            bound_job_snapshot_event(snapshot).unwrap().event
        else {
            panic!("a snapshot event");
        };
        assert!(!bounded.failure.unwrap().detail_omitted);
    }
    #[test]
    fn marked_projection_failures_round_trip_and_unmarked_details_do_not() {
        let original = OperationFailureV1::from_wire(&failure()).unwrap();
        assert_eq!(
            OperationFailureV1::from_status(&original.clone().into_status()),
            Some(Ok(original))
        );
        assert!(
            OperationFailureV1::from_status(&tonic::Status::failed_precondition(
                "secret transport data"
            ))
            .is_none()
        );
        assert!(
            OperationFailureV1::from_status(&tonic::Status::failed_precondition(
                OPERATION_FAILURE_STATUS
            ))
            .unwrap()
            .is_err()
        );
        assert!(
            OperationFailureV1::from_status(&tonic::Status::with_details(
                tonic::Code::FailedPrecondition,
                OPERATION_FAILURE_STATUS,
                vec![0xff].into()
            ))
            .unwrap()
            .is_err()
        );
    }
}
