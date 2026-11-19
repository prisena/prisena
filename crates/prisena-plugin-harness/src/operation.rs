use std::path::Path;
use std::time::{Duration, Instant};

use prisena_core::{
    FormatJobTarget, FormatResultReceipt, LocalSourceSelection, PrivateFormatPayload,
    SelectedGenerationDestination, SessionReferenceKind, Workbench,
};
use prisena_format_plugin_contract::grpc_wire::{AckDisposition, JobSnapshot, JobState};
use prisena_format_plugin_contract::{
    QueryEvidenceSegmentV1, QueryRunEnvelopeV1, WorkerJobSettingsV1, WorkerOpenReadPolicyV1,
};
use prisena_format_plugin_host::{FrozenHostJobPolicy, HostJobResult};

use crate::{HarnessError, HostedWorker};

#[derive(Debug)]
pub struct ClaimedResult<T> {
    pub payload: T,
    pub receipt: FormatResultReceipt,
}

#[derive(Debug)]
pub struct ClaimedQuery<T = Vec<u8>> {
    pub frame: T,
    pub worker_job_id: String,
    pub envelope: QueryRunEnvelopeV1,
    pub segment: Vec<u8>,
}

impl<T> ClaimedQuery<T> {
    pub fn records(&self) -> Vec<serde_json::Value> {
        segment_records(&self.segment)
    }

    pub fn plan_phases(&self) -> Vec<serde_json::Value> {
        self.records()
            .into_iter()
            .filter(|record| record["record"] == "planPhase")
            .map(|record| record["artifact"].clone())
            .collect()
    }
}

pub fn segment_records(bytes: &[u8]) -> Vec<serde_json::Value> {
    bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).expect("validated Run Evidence records"))
        .collect()
}

impl HostedWorker {
    pub fn policy() -> FrozenHostJobPolicy {
        FrozenHostJobPolicy::new(
            0,
            WorkerJobSettingsV1::default(),
            WorkerOpenReadPolicyV1::default(),
        )
        .expect("default managed Host policy")
    }

    pub fn open_file<T>(
        &self,
        operation: &str,
        request_id: &str,
        path: &Path,
        payload: &[u8],
        decode: impl FnOnce(Vec<u8>) -> Result<T, HarnessError>,
    ) -> Result<(String, T), HarnessError> {
        open(
            &self.workbench,
            operation,
            request_id,
            LocalSourceSelection::StandaloneFile(path),
            payload,
            decode,
        )
    }

    pub fn open_table_root<T>(
        &self,
        operation: &str,
        request_id: &str,
        path: &Path,
        payload: &[u8],
        decode: impl FnOnce(Vec<u8>) -> Result<T, HarnessError>,
    ) -> Result<(String, T), HarnessError> {
        open(
            &self.workbench,
            operation,
            request_id,
            LocalSourceSelection::TableRoot(path),
            payload,
            decode,
        )
    }

    pub fn project_json(
        &self,
        operation: &str,
        session: &str,
        payload: &[u8],
    ) -> Result<serde_json::Value, HarnessError> {
        let reply = self.workbench.project_retained(
            operation,
            session,
            PrivateFormatPayload::new(payload.to_vec())?,
        )?;
        Ok(serde_json::from_slice(reply.as_bytes())?)
    }

    /// Use a Session's declared LiveRead route for Preview or Document rows.
    pub fn live_read<T>(
        &self,
        operation: &str,
        session: &str,
        payload: &[u8],
        decode: impl FnOnce(Vec<u8>) -> Result<T, HarnessError>,
    ) -> Result<T, HarnessError> {
        let job = self.submit_live_read(operation, session, payload)?;
        let result = self.claim(&job, |result| decode(result.private_result))?;
        Ok(result.payload)
    }

    pub fn submit_live_read(
        &self,
        operation: &str,
        session: &str,
        payload: &[u8],
    ) -> Result<String, HarnessError> {
        Ok(self.workbench.submit_job(
            operation,
            &FormatJobTarget::Session {
                session_handle: session.into(),
            },
            PrivateFormatPayload::new(payload.to_vec())?,
            Self::policy(),
        )?)
    }

    pub fn submit_query(
        &self,
        function: &str,
        session: &str,
        sql: &str,
        runtime_metrics: &str,
    ) -> Result<String, HarnessError> {
        Ok(self.workbench.submit_session_query(
            function,
            session,
            query_payload(sql, runtime_metrics)?,
            Self::policy(),
        )?)
    }

    pub fn claim_query<T>(
        &self,
        job_id: &str,
        decode: impl FnOnce(Vec<u8>) -> Result<T, HarnessError>,
    ) -> Result<ClaimedQuery<T>, HarnessError> {
        let result = self.claim(job_id, |result| {
            let worker_job_id = result
                .reference
                .job
                .and_then(|job| job.job_id)
                .ok_or(HarnessError::InvalidReply("Worker Job identity"))?;
            let envelope = result
                .query_run
                .ok_or(HarnessError::InvalidReply("Run envelope"))?;
            let frame = decode(result.private_result)?;
            let segment = read_evidence(&self.workbench, job_id, &envelope.evidence_segment)?;
            Ok(ClaimedQuery {
                frame,
                worker_job_id,
                envelope,
                segment,
            })
        })?;
        Ok(result.payload)
    }

    pub fn generate<T>(
        &self,
        operation: &str,
        generation_id: &str,
        destination: &SelectedGenerationDestination,
        child_name: &str,
        payload: &[u8],
        decode: impl FnOnce(HostJobResult) -> Result<T, HarnessError>,
    ) -> Result<ClaimedResult<T>, HarnessError> {
        let sequence = self.workbench.prepare_generation(
            operation,
            generation_id,
            destination,
            child_name,
            PrivateFormatPayload::new(payload.to_vec())?,
            Self::policy(),
        )?;
        let job = self.workbench.submit_prepared(sequence)?;
        self.claim(&job, decode)
    }

    pub fn claim<T>(
        &self,
        job_id: &str,
        decode: impl FnOnce(HostJobResult) -> Result<T, HarnessError>,
    ) -> Result<ClaimedResult<T>, HarnessError> {
        claim(&self.workbench, job_id, decode)
    }

    /// Settle a Job after the caller has observed its terminal state. The
    /// check reads the cached Host snapshot without another Worker call.
    pub fn claim_terminal<T>(
        &self,
        job_id: &str,
        decode: impl FnOnce(HostJobResult) -> Result<T, HarnessError>,
    ) -> Result<ClaimedResult<T>, HarnessError> {
        let snapshot = self
            .workbench
            .poll_job(job_id)?
            .ok_or(HarnessError::InvalidReply("Job observation"))?;
        settle(&self.workbench, job_id, snapshot, decode)
    }

    pub fn release_file(&self, session: &str) -> Result<bool, HarnessError> {
        Ok(self
            .workbench
            .release_session_reference(session, SessionReferenceKind::File)?)
    }
}

pub fn query_payload(
    sql: &str,
    runtime_metrics: &str,
) -> Result<PrivateFormatPayload, HarnessError> {
    let bytes = serde_json::to_vec(&serde_json::json!({
        "sql": sql,
        "captureProfile": { "runtimeMetrics": runtime_metrics },
    }))?;
    Ok(PrivateFormatPayload::new(bytes)?)
}

pub fn open<T>(
    workbench: &Workbench,
    operation: &str,
    request_id: &str,
    source: LocalSourceSelection<'_>,
    payload: &[u8],
    decode: impl FnOnce(Vec<u8>) -> Result<T, HarnessError>,
) -> Result<(String, T), HarnessError> {
    let job = submit_open(workbench, operation, request_id, source, payload)?;
    let result = claim(workbench, &job, |result| decode(result.private_result))?;
    let session = result
        .receipt
        .attachment
        .ok_or(HarnessError::InvalidReply("Open Session attachment"))?;
    Ok((session.session_handle, result.payload))
}

pub fn submit_open(
    workbench: &Workbench,
    operation: &str,
    request_id: &str,
    source: LocalSourceSelection<'_>,
    payload: &[u8],
) -> Result<String, HarnessError> {
    let payload = PrivateFormatPayload::new(payload.to_vec())?;
    workbench.accept_local_source(operation, request_id, source)?;
    Ok(workbench.submit_job(
        operation,
        &FormatJobTarget::Opening {
            open_request_id: request_id.into(),
        },
        payload,
        HostedWorker::policy(),
    )?)
}

fn claim<T>(
    workbench: &Workbench,
    job_id: &str,
    decode: impl FnOnce(HostJobResult) -> Result<T, HarnessError>,
) -> Result<ClaimedResult<T>, HarnessError> {
    let snapshot = wait_for(workbench, job_id, is_terminal)?;
    settle(workbench, job_id, snapshot, decode)
}

pub fn is_terminal(snapshot: &JobSnapshot) -> bool {
    matches!(
        state(snapshot),
        JobState::Succeeded | JobState::Failed | JobState::Canceled,
    )
}

fn settle<T>(
    workbench: &Workbench,
    job_id: &str,
    snapshot: JobSnapshot,
    decode: impl FnOnce(HostJobResult) -> Result<T, HarnessError>,
) -> Result<ClaimedResult<T>, HarnessError> {
    match state(&snapshot) {
        JobState::Succeeded => {}
        JobState::Failed | JobState::Canceled => {
            return Err(HarnessError::Terminal {
                job_id: job_id.into(),
                snapshot: Box::new(snapshot),
            });
        }
        _ => return Err(HarnessError::InvalidReply("terminal Job observation")),
    }
    let result = workbench
        .fetch_result(job_id)?
        .ok_or(HarnessError::InvalidReply("retained Job result"))?;
    let reference = result.reference.clone();
    let payload = match decode(result) {
        Ok(payload) => payload,
        Err(error) => {
            let _ = workbench.discard_result(job_id, reference);
            return Err(error);
        }
    };
    let receipt = workbench.accept_decoded_result(job_id, reference)?;
    if !matches!(
        receipt.disposition,
        AckDisposition::Claimed | AckDisposition::AlreadyApplied
    ) {
        return Err(HarnessError::InvalidReply("result acknowledgement"));
    }
    Ok(ClaimedResult { payload, receipt })
}

/// Retrieve the segment once, in ordinal order, before the caller acknowledges.
pub fn read_evidence(
    workbench: &Workbench,
    job_id: &str,
    segment: &QueryEvidenceSegmentV1,
) -> Result<Vec<u8>, HarnessError> {
    let mut bytes = Vec::new();
    consume_evidence(workbench, job_id, segment, |chunk| {
        bytes.extend(chunk);
        Ok(())
    })?;
    Ok(bytes)
}

/// Check and deliver each retained Evidence chunk exactly once.
pub fn consume_evidence(
    workbench: &Workbench,
    job_id: &str,
    segment: &QueryEvidenceSegmentV1,
    mut consume: impl FnMut(Vec<u8>) -> Result<(), HarnessError>,
) -> Result<(), HarnessError> {
    let mut bytes = 0_u64;
    for ordinal in 0..segment.chunks {
        let chunk = workbench
            .fetch_evidence_chunk(job_id, ordinal)?
            .ok_or(HarnessError::InvalidReply("Run Evidence chunk"))?;
        if chunk.ordinal != ordinal || chunk.final_chunk != (ordinal + 1 == segment.chunks) {
            return Err(HarnessError::InvalidReply("Run Evidence ordinal or end"));
        }
        bytes = bytes
            .checked_add(chunk.bytes.len() as u64)
            .filter(|bytes| *bytes <= segment.bytes)
            .ok_or(HarnessError::InvalidReply("Run Evidence length"))?;
        consume(chunk.bytes)?;
    }
    if bytes != segment.bytes {
        return Err(HarnessError::InvalidReply("Run Evidence length"));
    }
    Ok(())
}

pub fn wait_for(
    workbench: &Workbench,
    job_id: &str,
    reached: impl Fn(&JobSnapshot) -> bool,
) -> Result<JobSnapshot, HarnessError> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let snapshot = workbench
            .poll_job(job_id)?
            .ok_or(HarnessError::InvalidReply("Job observation"))?;
        if reached(&snapshot) {
            return Ok(snapshot);
        }
        if Instant::now() >= deadline {
            return Err(HarnessError::Timeout {
                job_id: job_id.into(),
            });
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn state(snapshot: &JobSnapshot) -> JobState {
    JobState::try_from(snapshot.state).unwrap_or(JobState::Unspecified)
}
