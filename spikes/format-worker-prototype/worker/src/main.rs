//! Throwaway native worker. First-party process isolation, no OS sandbox.
mod broker;
mod cancellation;
mod csv_target;
mod open_runner;
mod paimon_target;
mod query_runner;
mod source;
mod table;
mod table_operator;

use std::net::Shutdown;
use std::os::fd::FromRawFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use format_worker_protocol::{
    ExperimentLimits, HostMessage, Mode, Result, VERSION, WorkerMessage, configure, receive,
    receive_fd, receive_idle, revision, send,
};
use prisena_model::OpenBudgetPolicy;
use prisena_parquet::{
    RemoteParquetOverviewProvenance, get_row_groups, inspect_parquet_file_from_file_with_control,
    inspect_parquet_file_from_random_access,
};
use serde_json::{Value, json};
use source::{InputSource, Source};
use table::Target;

struct Opened {
    source: InputSource,
    subject: Target,
    limits: ExperimentLimits,
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let control_fd = args
        .next()
        .ok_or("missing control descriptor")?
        .parse::<i32>()?;
    let ranges_fd = args
        .next()
        .ok_or("missing range descriptor")?
        .parse::<i32>()?;
    if control_fd < 3 || ranges_fd < 3 || control_fd == ranges_fd || args.next().is_some() {
        return Err("invalid inherited descriptors".into());
    }
    let mut control = unsafe { UnixStream::from_raw_fd(control_fd) };
    let ranges = unsafe { UnixStream::from_raw_fd(ranges_fd) };
    configure(&control, ExperimentLimits::SMALL)?;
    configure(&ranges, ExperimentLimits::SMALL)?;
    send(
        &mut control,
        &WorkerMessage::Hello {
            version: VERSION,
            formats: vec!["parquet".into(), "csv".into(), "paimon".into()],
            build: option_env!("PROTOTYPE_WORKER_BUILD")
                .unwrap_or("baseline")
                .into(),
        },
    )?;
    // Open and its optional descriptor transfer finish before the command
    // reader starts, so no framed reader can consume the ancillary marker.
    let command = receive::<HostMessage>(&mut control)?;
    let open_started = Instant::now();
    let (opened, response) = match open(command, &control, ranges, open_started) {
        Ok(opened) => opened,
        Err(error) => {
            send_error(&mut control, error)?;
            return Ok(());
        }
    };
    send(&mut control, &response)?;
    let mut reader = control.try_clone()?;
    let (tx, rx) = mpsc::sync_channel(8);
    let command_reader = std::thread::spawn(move || {
        loop {
            match receive_idle::<HostMessage>(&mut reader) {
                Ok(command) => {
                    if tx.send(Ok(command)).is_err() {
                        return;
                    }
                }
                Err(error) => {
                    let _ = tx.send(Err(error));
                    return;
                }
            }
        }
    });
    let mut running: Option<(u64, query_runner::RunningQuery)> = None;
    let mut progress = Instant::now();
    let mut commands = 1;
    loop {
        match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(Ok(command)) => {
                commands += 1;
                if commands > 64 {
                    return Err("command limit exceeded".into());
                }
                match command {
                    HostMessage::Query {
                        request_id,
                        sql,
                        hold_after_bytes,
                    } if running.is_none() => {
                        match query_runner::start(
                            opened.subject.clone(),
                            opened.source.clone(),
                            sql,
                            request_id,
                            hold_after_bytes,
                            opened.limits,
                        ) {
                            Ok(query) => {
                                running = Some((request_id, query));
                                send(&mut control, &WorkerMessage::QueryStarted { request_id })?;
                                progress = Instant::now();
                            }
                            Err(error) => send_error(&mut control, error)?,
                        }
                    }
                    HostMessage::Cancel { request_id } => {
                        if let Some((id, query)) = &running {
                            if request_id == *id {
                                let snapshot = query.cancel();
                                if snapshot.cancellation_requested {
                                    send(
                                        &mut control,
                                        &WorkerMessage::CancelAccepted {
                                            request_id,
                                            reads: opened.source.reads()?,
                                            ownership: ownership(snapshot),
                                        },
                                    )?;
                                } else {
                                    send(
                                        &mut control,
                                        &WorkerMessage::CancelRejected {
                                            request_id,
                                            reason: "query already retired".into(),
                                        },
                                    )?;
                                }
                            } else {
                                send(
                                    &mut control,
                                    &WorkerMessage::CancelRejected {
                                        request_id,
                                        reason: "request identity does not match".into(),
                                    },
                                )?;
                            }
                        } else {
                            send(
                                &mut control,
                                &WorkerMessage::CancelRejected {
                                    request_id,
                                    reason: "no active Query".into(),
                                },
                            )?;
                        }
                    }
                    HostMessage::RowGroups { offset, limit } if running.is_none() => {
                        let started = Instant::now();
                        if limit == 0 || limit > 64 {
                            send_error(&mut control, "projection limit must be 1..64".into())?;
                        } else if let Target::Parquet(subject) = &opened.subject {
                            send(
                                &mut control,
                                &WorkerMessage::RowGroups {
                                    page: serde_json::to_value(get_row_groups(
                                        subject, offset, limit,
                                    )?)?,
                                    reads: opened.source.reads()?,
                                    elapsed_micros: started.elapsed().as_micros() as u64,
                                },
                            )?;
                        } else {
                            send_error(&mut control, "Row Groups belongs to Parquet".into())?;
                        }
                    }
                    HostMessage::CsvColumns { offset, limit } if running.is_none() => {
                        let started = Instant::now();
                        if let Target::Csv(subject) = &opened.subject {
                            if limit == 0 || limit > 64 {
                                send_error(&mut control, "projection limit must be 1..64".into())?;
                            } else {
                                let fields = &subject.overview().fields;
                                let offset = offset.min(fields.len());
                                let items: Vec<_> = fields.iter().enumerate().skip(offset).take(limit).map(|(ordinal,name)| json!({"ordinal":ordinal,"name":name,"type":"Utf8"})).collect();
                                send(
                                    &mut control,
                                    &WorkerMessage::CsvColumns {
                                        page: json!({"total":fields.len(),"offset":offset,"limit":limit,"items":items}),
                                        reads: opened.source.reads()?,
                                        elapsed_micros: started.elapsed().as_micros() as u64,
                                    },
                                )?;
                            }
                        } else {
                            send_error(&mut control, "CSV Columns belongs to CSV".into())?;
                        }
                    }
                    command @ (HostMessage::PaimonCurrent {}
                    | HostMessage::PaimonManifests { .. }
                    | HostMessage::PaimonEntries { .. }
                    | HostMessage::PaimonChild { .. }
                    | HostMessage::PaimonQuickLook { .. })
                        if running.is_none() =>
                    {
                        if let Target::Paimon(target) = &opened.subject {
                            match target.project(command) {
                                Ok((view, evidence)) => send(
                                    &mut control,
                                    &WorkerMessage::PaimonProjection {
                                        view,
                                        evidence,
                                        reads: opened.source.reads()?,
                                    },
                                )?,
                                Err(error) => send_error(&mut control, error)?,
                            }
                        } else {
                            send_error(&mut control, "projection belongs to Paimon".into())?;
                        }
                    }
                    HostMessage::Shutdown {} => {
                        if let Some((_, query)) = running.take() {
                            query.cancel();
                            let _ = query.join()?;
                        }
                        drop(opened);
                        send(&mut control, &WorkerMessage::Bye {})?;
                        control.shutdown(Shutdown::Read)?;
                        drop(rx);
                        command_reader
                            .join()
                            .map_err(|_| "control reader panicked")?;
                        return Ok(());
                    }
                    _ => send_error(
                        &mut control,
                        "message is invalid in current command state".into(),
                    )?,
                }
            }
            Ok(Err(error)) => return Err(error),
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err("control reader disconnected".into());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if running
            .as_ref()
            .is_some_and(|(_, query)| query.is_finished())
        {
            let (request_id, query) = running.take().ok_or("missing finished Query")?;
            let terminal = match query
                .join()
                .and_then(|outcome| query_terminal(request_id, outcome))
            {
                Ok(terminal) => terminal,
                Err(error) => {
                    // QueryStarted has already been published. Without final
                    // reads and joined zero-drain evidence there is no valid
                    // terminal message, so fence this worker instead.
                    let _ = control.shutdown(Shutdown::Both);
                    drop(rx);
                    let _ = command_reader.join();
                    return Err(error);
                }
            };
            send(&mut control, &terminal)?;
        } else if progress.elapsed() >= Duration::from_millis(50) {
            if let Some((request_id, query)) = &running {
                send(
                    &mut control,
                    &WorkerMessage::QueryProgress {
                        request_id: *request_id,
                        reads: opened.source.reads()?,
                        ownership: ownership(query.snapshot()),
                    },
                )?;
            }
            progress = Instant::now();
        }
    }
}

fn query_terminal(request_id: u64, outcome: query_runner::QueryOutcome) -> Result<WorkerMessage> {
    if !outcome.joined
        || !outcome.runtime_dropped
        || outcome.snapshot.reads.active != 0
        || outcome.snapshot.work.active != 0
        || outcome.snapshot.held_reads != 0
    {
        return Err("Query terminal lacks joined drain evidence".into());
    }
    if outcome.cancelled {
        return Ok(WorkerMessage::Cancelled {
            request_id,
            reads: outcome.reads,
            ownership: ownership(outcome.snapshot),
            runtime_dropped: true,
            joined: true,
            elapsed_micros: outcome.elapsed_micros,
        });
    }
    if let Some(message) = outcome.failure {
        return Ok(WorkerMessage::QueryFailed {
            request_id,
            message,
            reads: outcome.reads,
            ownership: ownership(outcome.snapshot),
            runtime_dropped: true,
            joined: true,
            elapsed_micros: outcome.elapsed_micros,
        });
    }
    Ok(WorkerMessage::Query {
        request_id,
        result: outcome.result.ok_or("completed Query lacks result")?,
        reads: outcome.reads,
        elapsed_micros: outcome.elapsed_micros,
    })
}

fn send_error(
    control: &mut UnixStream,
    error: Box<dyn std::error::Error + Send + Sync>,
) -> Result<()> {
    send(
        control,
        &WorkerMessage::Error {
            message: error.to_string().chars().take(4096).collect(),
        },
    )
}

fn open(
    command: HostMessage,
    control: &UnixStream,
    ranges: UnixStream,
    started: Instant,
) -> Result<(Opened, WorkerMessage)> {
    let limits = match &command {
        HostMessage::Open { limits, .. } | HostMessage::OpenPaimon { limits, .. } => *limits,
        _ => return Err("first command must be Open".into()),
    };
    limits.validate()?;
    let owned_control = control.try_clone()?;
    let completed = open_runner::run(
        started,
        Duration::from_secs(limits.operation_timeout_secs),
        move |context| open_capture(command, &owned_control, ranges, context),
    )?;
    configure(control, limits)?;
    let (opened, mut response) = completed.value;
    if let WorkerMessage::Opened {
        elapsed_micros,
        local_io,
        ..
    } = &mut response
    {
        *elapsed_micros = completed.evidence.elapsed_micros;
        local_io["openLifecycle"] = json!({
            "runtimeDropped":completed.evidence.runtime_dropped,
            "joined":completed.evidence.joined,
            "activeReads":completed.evidence.ownership.reads.active,
            "activeWork":completed.evidence.ownership.work.active,
            "deadlineExceeded":completed.evidence.deadline_exceeded,
        });
    }
    Ok((opened, response))
}

fn open_capture(
    command: HostMessage,
    control: &UnixStream,
    ranges: UnixStream,
    context: open_runner::OpenContext,
) -> Result<(Opened, WorkerMessage)> {
    if let HostMessage::OpenPaimon { version, limits } = &command {
        if *version != VERSION {
            return Err("unsupported protocol version".into());
        }
        configure(control, *limits)?;
        configure(&ranges, *limits)?;
        return paimon_target::open(ranges, *limits, context);
    }
    let HostMessage::Open {
        version,
        format,
        mode,
        revision: bound,
        limits,
    } = command
    else {
        return Err("first command must be Open".into());
    };
    if version != VERSION || !matches!(format.as_str(), "parquet" | "csv") {
        return Err("unsupported protocol or format".into());
    }
    limits.validate()?;
    if bound.bytes > limits.max_file_bytes {
        return Err("file exceeds selected experiment cap".into());
    }
    configure(control, limits)?;
    configure(&ranges, limits)?;
    control.set_read_timeout(Some(context.remaining()?))?;
    let started = Instant::now(); // Temporary projection only; owner replaces elapsed after join.
    let source = match mode {
        Mode::Descriptor => {
            let file = receive_fd(control)?;
            if revision(&file)? != bound {
                return Err("descriptor revision mismatch".into());
            }
            Source::descriptor(bound.clone(), file, limits)
        }
        Mode::Proxy => Source::proxy(bound.clone(), ranges, limits),
    }
    .for_open(context.clone());
    context.check_live()?;
    if format == "csv" {
        let subject = csv_target::open(&source, limits)?;
        let response = WorkerMessage::Opened {
            algorithm: "csv-standard-v1-stream".into(),
            read_unit: "positioned-range-delivery".into(),
            local_io: source.local_io()?,
            overview: serde_json::to_value(subject.overview())?,
            counts: json!({"columns":subject.overview().column_count,"rows":subject.overview().row_count,"retainedBytes":subject.retained_bytes()}),
            reads: source.reads()?,
            elapsed_micros: started.elapsed().as_micros() as u64,
        };
        return Ok((
            Opened {
                source: source.after_open().into(),
                subject: Target::Csv(subject),
                limits,
            },
            response,
        ));
    }
    let mut policy = OpenBudgetPolicy::default().parquet;
    if limits == ExperimentLimits::SMALL {
        policy.subject_retained_bytes = 32 * 1024 * 1024;
        policy.footer_bytes = 8 * 1024 * 1024;
        policy.row_groups = 4096;
        policy.column_chunks = 32768;
        policy.pages = 100_000;
        policy.offset_index_bytes_per_subject = 4 * 1024 * 1024;
        policy.offset_index_bytes_per_session = 4 * 1024 * 1024;
    }
    policy.schema_fields = 256;
    let modified_at = chrono::DateTime::from_timestamp(
        bound.modified_seconds,
        u32::try_from(bound.modified_nanos)?,
    )
    .ok_or("invalid modification time")?
    .to_rfc3339();
    let provenance = RemoteParquetOverviewProvenance {
        source_name: "bound-source.parquet".into(),
        source_path: "capability://source/1".into(),
        source_revision: serde_json::to_string(&bound)?,
        modified_at,
    };
    let (subject, mut overview, algorithm, read_unit) = match mode {
        Mode::Descriptor => {
            let control = source.local_control();
            let (subject, overview) = inspect_parquet_file_from_file_with_control(
                source.file_for_capture()?,
                Path::new("capability://source/1"),
                1,
                &policy,
                control,
            )?;
            source.validate_file()?;
            (
                subject,
                overview,
                "local-file-seek-prefix64",
                "actual-file-read",
            )
        }
        Mode::Proxy => {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()?;
            let (subject, overview) = runtime.block_on(inspect_parquet_file_from_random_access(
                &source,
                provenance.clone(),
                1,
                &policy,
            ))?;
            drop(runtime);
            (
                subject,
                overview,
                "random-access-column-blocks",
                "broker-range-delivery",
            )
        }
    };
    overview.source_name = provenance.source_name;
    overview.source_path = provenance.source_path;
    overview.source_revision = provenance.source_revision;
    overview.modified_at = provenance.modified_at;
    overview.warnings[0] = format!(
        "Prototype capture algorithm: {algorithm}. Retained projections perform no reads; Query uses the bound source."
    );
    let counts = subject.structure_counts();
    let response = WorkerMessage::Opened {
        algorithm: algorithm.into(),
        read_unit: read_unit.into(),
        local_io: source.local_io()?,
        overview: serde_json::to_value(overview)?,
        counts: json!({"rowGroups":counts.row_groups,"columnChunks":counts.column_chunks,"pages":counts.pages,"retainedBytes":subject.retained_bytes()}),
        reads: source.reads()?,
        elapsed_micros: started.elapsed().as_micros() as u64,
    };
    Ok((
        Opened {
            source: source.after_open().into(),
            subject: Target::Parquet(subject),
            limits,
        },
        response,
    ))
}

fn ownership(snapshot: cancellation::Snapshot) -> Value {
    fn counts(c: cancellation::Counts) -> Value {
        json!({"admitted":c.admitted,"active":c.active,"finished":c.finished,"canceled":c.canceled,"rejected":c.rejected})
    }
    json!({"cancellationRequested":snapshot.cancellation_requested,"work":counts(snapshot.work),"reads":counts(snapshot.reads),"heldReads":snapshot.held_reads})
}

#[cfg(test)]
mod terminal_tests {
    use super::*;

    fn failed() -> query_runner::QueryOutcome {
        query_runner::QueryOutcome {
            cancelled: false,
            result: None,
            failure: Some("SQL rejected".into()),
            reads: format_worker_protocol::Reads {
                calls: 2,
                bytes: 37,
            },
            elapsed_micros: 10,
            snapshot: cancellation::Snapshot::default(),
            runtime_dropped: true,
            joined: true,
        }
    }

    #[test]
    fn failed_query_exports_final_counts_only_after_joined_drain() {
        assert!(matches!(
            query_terminal(7, failed()).unwrap(),
            WorkerMessage::QueryFailed {
                request_id: 7,
                reads: format_worker_protocol::Reads {
                    calls: 2,
                    bytes: 37
                },
                joined: true,
                runtime_dropped: true,
                ..
            }
        ));
        let mut active = failed();
        active.snapshot.reads.active = 1;
        assert!(query_terminal(7, active).is_err());
        let mut unjoined = failed();
        unjoined.joined = false;
        assert!(query_terminal(7, unjoined).is_err());
    }
}
