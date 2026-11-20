use std::io::{self, Write};
use std::time::{Duration, Instant};

use prisena_core::{
    HostSessionAttachment, SelectedHostError, Workbench, WorkerPresentationBinding,
    host_api::{WorkerLogKindV1, WorkerLogRowV1},
};
use prisena_format_plugin_contract::{OperationFailureV1, StartupAdmissionDiagnostic};
use prisena_format_plugin_host::{
    FormatCapabilitySupervisor, WorkerExit, WorkerFailureScope, WorkerLogEvent, WorkerLogRecord,
};
use prisena_plugin_harness::HarnessError;
use serde::Serialize;
use serde_json::Value;

use super::{
    control::Stop,
    payload::{OUTPUT_BYTES, text_prefix},
    timing::StepTiming,
};

const SCHEMA: &str = "prisena-plugin-cli-v1";
const LOG_ROWS: usize = 32;

#[derive(Debug)]
pub enum CliError {
    Stopped(Stop),
    Harness(HarnessError),
    Local {
        code: String,
        subject: String,
        message: Option<String>,
    },
}

impl From<HarnessError> for CliError {
    fn from(error: HarnessError) -> Self {
        Self::Harness(error)
    }
}

impl CliError {
    pub fn code(code: &str, subject: &str) -> Self {
        Self::Local {
            code: code.into(),
            subject: subject.into(),
            message: None,
        }
    }

    pub fn message(code: &str, subject: &str, message: impl AsRef<str>) -> Self {
        Self::Local {
            code: code.into(),
            subject: subject.into(),
            message: Some(text_prefix(message.as_ref(), 512).into()),
        }
    }

    pub fn usage(message: impl AsRef<str>) -> Self {
        Self::message("invalidArguments", "command", message)
    }

    pub fn from_startup(diagnostic: &StartupAdmissionDiagnostic) -> Self {
        Self::code(&wire_name(diagnostic.code), &diagnostic.subject)
    }

    fn details(self) -> (OperationFailureV1, Option<String>, u8) {
        let (code, subject, message, status) = match self {
            Self::Stopped(Stop::Interrupted) => ("interrupted".into(), "session".into(), None, 130),
            Self::Stopped(Stop::TimedOut) => {
                ("deadlineExceeded".into(), "session".into(), None, 124)
            }
            Self::Local {
                code,
                subject,
                message,
            } => {
                let status = if code == "invalidArguments" { 2 } else { 1 };
                (code, subject, message, status)
            }
            Self::Harness(HarnessError::Host(SelectedHostError {
                code,
                subject,
                operation_failure,
            })) => {
                if let Some(failure) = operation_failure {
                    return (*failure, None, 1);
                }
                (wire_name(code), subject, None, 1)
            }
            Self::Harness(HarnessError::Terminal { snapshot, .. }) => {
                if let Some(failure) = snapshot.failure
                    && let Ok(failure) = OperationFailureV1::from_wire(&failure)
                {
                    return (failure, None, 1);
                }
                let code = if snapshot.state
                    == prisena_format_plugin_contract::grpc_wire::JobState::Canceled as i32
                {
                    "canceled"
                } else {
                    "workerJobFailed"
                };
                (code.into(), "job".into(), None, 1)
            }
            Self::Harness(HarnessError::Setup { stage, message }) => (
                "workerUnavailable".into(),
                "startup".into(),
                Some(text_prefix(&format!("{stage}: {message}"), 512).into()),
                1,
            ),
            Self::Harness(HarnessError::InvalidReply(subject)) => {
                ("invalidReply".into(), subject.into(), None, 1)
            }
            Self::Harness(HarnessError::Decode(error)) => (
                "decodeFailed".into(),
                "result".into(),
                Some(text_prefix(&error.to_string(), 512).into()),
                1,
            ),
            Self::Harness(HarnessError::Timeout { .. }) => {
                ("deadlineExceeded".into(), "job".into(), None, 124)
            }
        };
        (
            OperationFailureV1 {
                code,
                subject,
                ..Default::default()
            },
            message,
            status,
        )
    }
}

#[derive(Default)]
pub struct Report {
    pub worker: Option<WorkerPresentationBinding>,
    pub session: Option<HostSessionAttachment>,
    pub steps: Vec<Step>,
    pub development_log: Option<Log>,
    pub failure: Option<Failure>,
    pub exit_code: u8,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub kind: &'static str,
    pub function_id: String,
    pub operation_key: String,
    pub job_id: Option<String>,
    pub result: Value,
    #[serde(flatten)]
    pub timing: StepTiming,
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scope {
    pub stage: &'static str,
    pub operation_key: Option<String>,
    pub job_id: Option<String>,
    #[serde(skip)]
    pub after_sequence: u64,
    #[serde(flatten)]
    pub timing: StepTiming,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Failure {
    #[serde(flatten)]
    pub scope: Scope,
    #[serde(flatten)]
    pub details: OperationFailureV1,
    pub message: Option<String>,
    pub worker_log: Option<Log>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Log {
    pub entry_reference: String,
    pub epoch_reference: Option<String>,
    pub attempt: String,
    pub lost_records: String,
    pub coverage_gap: bool,
    pub transport_unavailable: bool,
    pub truncated: bool,
    pub records: Vec<WorkerLogRowV1>,
}

impl Report {
    pub fn fail(&mut self, mut scope: Scope, error: CliError) {
        scope.timing.finish();
        let (details, message, status) = error.details();
        self.exit_code = status;
        self.failure = Some(Failure {
            scope,
            details,
            message,
            worker_log: None,
        });
    }

    pub fn write(&self, json_output: bool, timeline: bool) -> io::Result<()> {
        if json_output {
            #[derive(Serialize)]
            #[serde(rename_all = "camelCase")]
            struct Output<'a> {
                schema_version: &'static str,
                outcome: &'static str,
                worker: &'a Option<WorkerPresentationBinding>,
                session: &'a Option<HostSessionAttachment>,
                steps: &'a [Step],
                #[serde(skip_serializing_if = "Option::is_none")]
                development_log: &'a Option<Log>,
                failure: &'a Option<Failure>,
            }
            let output = Output {
                schema_version: SCHEMA,
                outcome: if self.failure.is_some() {
                    "failed"
                } else {
                    "succeeded"
                },
                worker: &self.worker,
                session: &self.session,
                steps: &self.steps,
                development_log: &self.development_log,
                failure: &self.failure,
            };
            let mut bytes = Vec::new();
            serde_json::to_writer(&mut Limited(&mut bytes), &output)?;
            let mut stdout = io::stdout().lock();
            stdout.write_all(&bytes)?;
            stdout.write_all(b"\n")
        } else {
            let mut stdout = io::stdout().lock();
            if timeline {
                self.write_timeline(&mut stdout)?;
            } else {
                self.write_step_summary(&mut stdout)?;
            }
            if let Some(log) = &self.development_log {
                write_log(&mut io::stderr().lock(), log)?;
            }
            if let Some(failure) = &self.failure {
                let mut stderr = io::stderr().lock();
                writeln!(
                    stderr,
                    "{} ({}) during {}",
                    failure.details.code, failure.details.subject, failure.scope.stage
                )?;
                if let Some(job) = &failure.scope.job_id {
                    writeln!(stderr, "Job {job}")?;
                }
                if let Some(origin) = &failure.details.origin {
                    writeln!(stderr, "Origin {origin}")?;
                }
                if let Some(message) = &failure.message {
                    writeln!(stderr, "{message:?}")?;
                }
                if let Some(diagnostic) = &failure.details.diagnostic {
                    writeln!(stderr, "Diagnostic {:?}", diagnostic.message)?;
                }
                if let Some(detail) = &failure.details.developer_detail {
                    let label = if detail.unclassified {
                        "Unclassified Developer Detail"
                    } else {
                        "Developer Detail"
                    };
                    writeln!(stderr, "{label} {:?}", detail.message)?;
                }
                if let Some(log) = &failure.worker_log {
                    write_log(&mut stderr, log)?;
                }
            }
            Ok(())
        }
    }

    fn write_step_summary(&self, stdout: &mut impl Write) -> io::Result<()> {
        if let Some(worker) = &self.worker {
            writeln!(
                stdout,
                "{} on {}",
                worker.worker_group_id, worker.epoch_reference
            )?;
        }
        for step in &self.steps {
            write!(stdout, "{}", step.function_id)?;
            if let Some(job) = &step.job_id {
                write!(stdout, " [{job}]")?;
            }
            if let Some(rows) = step.result["retainedRows"].as_u64() {
                writeln!(stdout, " retained {rows} rows")?;
                if let Some(sample) = step.result["sample"]["rows"].as_array() {
                    for row in sample {
                        writeln!(stdout, "{row}")?;
                    }
                }
            } else if step.kind == "open" {
                writeln!(stdout, " opened {}", step.result["sourceName"])?;
            } else {
                writeln!(stdout, " returned {}", step.result["summary"])?;
            }
        }
        Ok(())
    }

    fn write_timeline(&self, stdout: &mut impl Write) -> io::Result<()> {
        for step in &self.steps {
            step.timing.write_timeline(stdout, step.kind, false)?;
        }
        if let Some(failure) = &self.failure {
            failure
                .scope
                .timing
                .write_timeline(stdout, failure.scope.stage, true)?;
        }
        Ok(())
    }
}

fn write_log(stderr: &mut impl Write, log: &Log) -> io::Result<()> {
    if log.coverage_gap || log.transport_unavailable || log.truncated {
        writeln!(
            stderr,
            "Worker log coverage is incomplete ({} known lost)",
            log.lost_records
        )?;
    }
    for row in &log.records {
        let label = match row.kind {
            WorkerLogKindV1::DevelopmentNote => "Worker log Development Note",
            WorkerLogKindV1::Panic if row.developer_detail.is_some() => {
                "Worker log Unclassified Developer Detail"
            }
            _ => "Worker log",
        };
        writeln!(stderr, "{label} {}", serde_json::to_string(row)?)?;
    }
    Ok(())
}

struct Limited<'a>(&'a mut Vec<u8>);

impl Write for Limited<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > OUTPUT_BYTES.saturating_sub(self.0.len()) {
            return Err(io::Error::other("CLI output exceeded its byte bound"));
        }
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn log_sequence(
    supervisor: &FormatCapabilitySupervisor,
    worker: &WorkerPresentationBinding,
) -> u64 {
    supervisor
        .select_worker_log(&worker.entry_reference, None, Some(&worker.epoch_reference))
        .ok()
        .flatten()
        .and_then(|log| log.snapshot.records.last().map(|row| row.sequence))
        .unwrap_or(0)
}

pub fn development_log(
    supervisor: &FormatCapabilitySupervisor,
    worker: &WorkerPresentationBinding,
    owner: &Workbench,
    failure_log: Option<&Log>,
) -> Option<Log> {
    let snapshot = supervisor
        .select_worker_log(&worker.entry_reference, None, Some(&worker.epoch_reference))
        .ok()??
        .snapshot;
    let mut records = snapshot
        .records
        .iter()
        .rev()
        .filter(|row| matches!(row.event, WorkerLogEvent::DevelopmentNote(_)))
        .filter(|row| {
            failure_log.is_none_or(|failure| {
                failure
                    .records
                    .iter()
                    .all(|delivered| delivered.sequence.parse::<u64>().ok() != Some(row.sequence))
            })
        })
        .filter_map(|row| {
            visible_row(
                row,
                &worker.entry_reference,
                snapshot.epoch_reference.as_deref(),
                Some(owner),
                None,
            )
        })
        .take(LOG_ROWS + 1)
        .collect::<Vec<_>>();
    let coverage_gap = snapshot.coverage_gap || snapshot.lost_records != 0;
    if records.is_empty() && !coverage_gap && !snapshot.transport_unavailable {
        return None;
    }
    let truncated = records.len() > LOG_ROWS;
    records.truncate(LOG_ROWS);
    records.reverse();
    Some(Log {
        entry_reference: worker.entry_reference.clone(),
        epoch_reference: snapshot.epoch_reference,
        attempt: snapshot.attempt.to_string(),
        lost_records: snapshot.lost_records.to_string(),
        coverage_gap,
        transport_unavailable: snapshot.transport_unavailable,
        truncated,
        records,
    })
}

pub fn attach_log(
    failure: &mut Failure,
    supervisor: &FormatCapabilitySupervisor,
    entry: &str,
    epoch: Option<&str>,
    workbench: Option<&Workbench>,
    worker_lost: bool,
) {
    let deadline = Instant::now() + Duration::from_millis(500);
    while let Ok(Some(log)) = supervisor.select_worker_log(entry, None, epoch) {
        let snapshot = log.snapshot;
        let mut records = snapshot
            .records
            .iter()
            .rev()
            .filter_map(|row| {
                visible_row(
                    row,
                    entry,
                    snapshot.epoch_reference.as_deref(),
                    workbench,
                    Some(&failure.scope),
                )
            })
            .take(LOG_ROWS + 1)
            .collect::<Vec<_>>();
        let truncated = records.len() > LOG_ROWS;
        records.truncate(LOG_ROWS);
        records.reverse();
        let wait = if worker_lost {
            !records
                .iter()
                .any(|row| matches!(row.kind, WorkerLogKindV1::Exited))
        } else if failure.details.code == "adapterPanic" {
            !records.iter().any(|row| {
                matches!(row.kind, WorkerLogKindV1::Panic) && row.job_id == failure.scope.job_id
            })
        } else {
            failure.details.origin.is_some()
                && !records.iter().any(|row| {
                    row.code.as_deref() == Some(failure.details.code.as_str())
                        && row.origin == failure.details.origin
                })
        };
        failure.worker_log = Some(Log {
            entry_reference: entry.into(),
            epoch_reference: snapshot.epoch_reference,
            attempt: snapshot.attempt.to_string(),
            lost_records: snapshot.lost_records.to_string(),
            coverage_gap: snapshot.coverage_gap || snapshot.lost_records != 0,
            transport_unavailable: snapshot.transport_unavailable,
            truncated,
            records,
        });
        if !wait || Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn visible_row(
    row: &WorkerLogRecord,
    entry: &str,
    epoch: Option<&str>,
    owner: Option<&Workbench>,
    scope: Option<&Scope>,
) -> Option<WorkerLogRowV1> {
    use WorkerLogKindV1 as Kind;
    let owned_job = |private_job: &str| {
        let job = owner?.owned_worker_log_job(entry, epoch?, private_job)?;
        scope
            .is_none_or(|scope| scope.job_id.as_deref() == Some(job.job_id.as_str()))
            .then_some(job.job_id)
    };
    let owned_projection = |session: &str, operation: &str| {
        scope.is_none_or(|scope| {
            scope.stage == "projection"
                && scope.operation_key.as_deref() == Some(operation)
                && row.sequence > scope.after_sequence
        }) && owner
            .zip(epoch)
            .is_some_and(|(owner, epoch)| owner.owns_worker_log_session(entry, epoch, session))
    };
    let mut visible = WorkerLogRowV1 {
        sequence: row.sequence.to_string(),
        kind: Kind::Failure,
        job_id: None,
        operation: None,
        code: None,
        subject: None,
        origin: None,
        developer_detail: None,
        host_kill_requested: None,
    };
    visible.kind = match &row.event {
        WorkerLogEvent::Confined => Kind::Confined,
        WorkerLogEvent::Started => Kind::Started,
        WorkerLogEvent::StartFailed(code) => {
            visible.code = Some(wire_name(code));
            Kind::StartFailed
        }
        WorkerLogEvent::ConnectionLost => Kind::ConnectionLost,
        WorkerLogEvent::Exited {
            exit,
            host_kill_requested,
        } => {
            visible.subject = Some(match exit {
                WorkerExit::Status(status) => format!("status-{status}"),
                WorkerExit::Signal(signal) => format!("signal-{signal}"),
            });
            visible.host_kill_requested = Some(*host_kill_requested);
            Kind::Exited
        }
        WorkerLogEvent::Failure(observation) => {
            match &observation.scope {
                WorkerFailureScope::Job(private_job) => {
                    visible.job_id = Some(owned_job(private_job)?);
                }
                WorkerFailureScope::Projection(session) => {
                    if !owned_projection(session, &observation.operation) {
                        return None;
                    }
                }
                WorkerFailureScope::Worker => {}
            }
            visible.operation =
                (!observation.operation.is_empty()).then(|| observation.operation.clone());
            visible.code = Some(observation.code.clone());
            visible.subject = Some(observation.subject.clone());
            visible.origin = observation.origin.clone();
            if observation.panic {
                visible.developer_detail = observation.developer_detail.clone();
                Kind::Panic
            } else {
                Kind::Failure
            }
        }
        WorkerLogEvent::DevelopmentNote(note) => {
            match &note.scope {
                WorkerFailureScope::Job(private_job) => {
                    visible.job_id = Some(owned_job(private_job)?);
                }
                WorkerFailureScope::Projection(session)
                    if owned_projection(session, &note.operation) => {}
                _ => return None,
            }
            visible.operation = Some(note.operation.clone());
            visible.developer_detail = Some(note.detail.clone());
            Kind::DevelopmentNote
        }
    };
    Some(visible)
}

fn wire_name(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(value)) => value,
        _ => "unspecified".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_limit_rejects_overflow_before_appending_bytes() {
        let mut bytes = vec![0; OUTPUT_BYTES - 2];
        let mut limited = Limited(&mut bytes);
        assert!(limited.write_all(b"abc").is_err());
        assert_eq!(bytes.len(), OUTPUT_BYTES - 2);
    }

    #[test]
    fn keeps_validated_host_failure_codes_and_exit_reasons() {
        let mut report = Report::default();
        report.fail(
            Scope::default(),
            HarnessError::Host(SelectedHostError {
                code: prisena_core::SelectedHostErrorCode::WorkerEpochFailed,
                subject: "worker".into(),
                operation_failure: None,
            })
            .into(),
        );
        assert_eq!(
            report.failure.as_ref().unwrap().details.code,
            "workerEpochFailed"
        );
        report.fail(Scope::default(), CliError::Stopped(Stop::Interrupted));
        assert_eq!(report.exit_code, 130);
    }
}
