//! Bounded operation failures, distinct from transport and source authority.
use crate::grpc::{CONTROL_ENCODED_MESSAGE_BYTES, wire};
use prost::Message;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const MAX_OPERATION_DIAGNOSTIC_BYTES: usize = 2 * 1024;
pub const MAX_OPERATION_FAILURE_VALUE_BYTES: usize = 96;
/// Small normal Host polling batches leave room for maximum-size failure detail.
pub const HOST_DIAGNOSTIC_POLL_BATCH: usize = 8;
pub const OPERATION_FAILURE_STATUS: &str = "prisena-operation-failure-v1";
const MAX_STATUS_FAILURE_BYTES: usize = MAX_OPERATION_DIAGNOSTIC_BYTES + 512;
const DETAIL_PATTERN: &str = r"^[^\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]+$";
const FAILURE_VALUE_PATTERN: &str = r"^[\u0020-\u007e]+$";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum OperationFailureStage {
    Planning,
    Execution,
    Projection,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OperationDiagnosticV1 {
    pub stage: OperationFailureStage,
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
            message: message[..end].to_owned(),
            truncated: end < message.len(),
        })
    }
    pub fn is_valid(&self) -> bool {
        !self.message.is_empty()
            && self.message.len() <= MAX_OPERATION_DIAGNOSTIC_BYTES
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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize, JsonSchema)]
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
}

impl OperationFailureV1 {
    pub fn to_wire(&self) -> wire::JobFailure {
        wire::JobFailure {
            code: Some(self.code.clone()),
            subject: Some(self.subject.clone()),
            diagnostic: self.diagnostic.as_ref().map(OperationDiagnosticV1::to_wire),
            detail_omitted: self.detail_omitted,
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
        if !valid(code) || !valid(subject) || (value.detail_omitted && value.diagnostic.is_some()) {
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
        })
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

/// Keep every original snapshot/code/subject. Prefer earlier requested detail
/// deterministically; an omitted detail is explicit. This bounds the whole
/// control reply, not merely each diagnostic string. Oversized base evidence
/// is refused rather than partially reporting Jobs as missing.
pub fn bound_poll_diagnostics(
    mut reply: wire::PollJobsReply,
) -> Result<wire::PollJobsReply, tonic::Status> {
    for index in (0..reply.jobs.len()).rev() {
        if reply.encoded_len() <= CONTROL_ENCODED_MESSAGE_BYTES {
            return Ok(reply);
        }
        if let Some(failure) = &mut reply.jobs[index].failure
            && failure.diagnostic.take().is_some()
        {
            failure.detail_omitted = true;
        }
    }
    if reply.encoded_len() <= CONTROL_ENCODED_MESSAGE_BYTES {
        Ok(reply)
    } else {
        Err(tonic::Status::resource_exhausted(
            "poll response exceeds its encoded bound",
        ))
    }
}

/// One Job channel snapshot event within the control message bound: its
/// failure detail is omitted, explicitly, only when the event would exceed
/// the bound with it.
pub fn bound_job_snapshot_event(
    mut snapshot: wire::SubmissionSnapshot,
) -> Result<wire::JobEvent, tonic::Status> {
    let event = |snapshot| wire::JobEvent {
        event: Some(wire::job_event::Event::Snapshot(Box::new(snapshot))),
    };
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
    fn a_job_snapshot_event_omits_detail_only_when_it_would_exceed_the_bound() {
        let snapshot = |envelope_bytes: usize| wire::SubmissionSnapshot {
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
    fn maximum_poll_batch_omits_details_without_losing_failures() {
        let reply = wire::PollJobsReply {
            jobs: (0..256)
                .map(|index| wire::SubmissionSnapshot {
                    job: Some(wire::JobReference {
                        job_id: Some(format!("job-{index}")),
                    }),
                    failure: Some(failure()),
                    ..Default::default()
                })
                .collect(),
        };
        let bounded = bound_poll_diagnostics(reply).unwrap();
        assert!(bounded.encoded_len() <= CONTROL_ENCODED_MESSAGE_BYTES);
        assert_eq!(bounded.jobs.len(), 256);
        assert!(
            bounded
                .jobs
                .iter()
                .any(|v| v.failure.as_ref().unwrap().detail_omitted)
        );
        for value in bounded.jobs {
            let error = value.failure.unwrap();
            assert_eq!(error.code.as_deref(), Some("queryPlanningFailed"));
            assert_eq!(error.subject.as_deref(), Some("sql"));
            assert_eq!(error.detail_omitted, error.diagnostic.is_none());
        }
    }
    #[test]
    fn ordinary_host_batch_holds_maximum_failure_values_and_diagnostics() {
        let mut f = failure();
        f.code = Some("c".repeat(96));
        f.subject = Some("s".repeat(96));
        let reply = wire::PollJobsReply {
            jobs: (0..HOST_DIAGNOSTIC_POLL_BATCH)
                .map(|_| wire::SubmissionSnapshot {
                    submission: Some(wire::SubmissionReference {
                        sequence: u64::MAX,
                        envelope_sha256: vec![0; 32],
                    }),
                    job: Some(wire::JobReference {
                        job_id: Some("j".repeat(128)),
                    }),
                    failure: Some(f.clone()),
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
                    }),
                    ..Default::default()
                })
                .collect(),
        };
        assert!(reply.encoded_len() < CONTROL_ENCODED_MESSAGE_BYTES);
        assert!(
            bound_poll_diagnostics(reply)
                .unwrap()
                .jobs
                .iter()
                .all(|v| !v.failure.as_ref().unwrap().detail_omitted)
        );
    }
    #[test]
    fn an_oversized_base_reply_is_refused() {
        let reply = wire::PollJobsReply {
            jobs: vec![wire::SubmissionSnapshot {
                job_policy_revision: Some("x".repeat(CONTROL_ENCODED_MESSAGE_BYTES)),
                ..Default::default()
            }],
        };
        assert_eq!(
            bound_poll_diagnostics(reply).unwrap_err().code(),
            tonic::Code::ResourceExhausted
        );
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
