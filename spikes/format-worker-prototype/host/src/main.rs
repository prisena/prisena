//! Lightweight first-party CLI host: serde/libc only; no format or engine graph.
mod paimon_driver;
mod table_authority;
use format_worker_protocol::{
    ExperimentLimits, HostMessage, Mode, Reads, Result, Revision, VERSION, WorkerMessage,
    configure, read_bound, receive, receive_idle, revision, send, send_fd,
};
use serde_json::{Value, json};
use std::fs::File;
use std::io::Write;
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const AGGREGATE_SQL: &str = "SELECT vendor_id, COUNT(*) AS row_count, SUM(trip_id) AS sum_trip_id FROM data GROUP BY vendor_id ORDER BY vendor_id";
const DRAIN_SQL: &str = "SELECT trip_id FROM data ORDER BY trip_id";
const CSV_AGGREGATE_SQL: &str = "SELECT vendor_id, COUNT(*) AS row_count, SUM(CAST(trip_id AS BIGINT)) AS sum_trip_id FROM data GROUP BY vendor_id ORDER BY vendor_id";
const CSV_DRAIN_SQL: &str = "SELECT trip_id FROM data ORDER BY CAST(trip_id AS BIGINT)";
const RECOVERY_SQL: &str = "SELECT trip_id FROM data LIMIT 1";
struct Reap(Child);
impl Drop for Reap {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}
#[derive(Clone, Copy)]
enum CancelMode {
    Natural,
    Held,
}
struct CancellationReport {
    terminal: WorkerMessage,
    evidence: Value,
}

fn broker(
    mut stream: UnixStream,
    file: File,
    bound: Revision,
    mode: Mode,
    limits: ExperimentLimits,
    counters: Arc<Mutex<Reads>>,
) -> Result<()> {
    loop {
        let message = match receive_idle::<WorkerMessage>(&mut stream) {
            Ok(message) => message,
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::UnexpectedEof) =>
            {
                return Ok(());
            }
            Err(error) => return Err(error),
        };
        let WorkerMessage::Read { offset, length } = message else {
            return Err("unexpected message on range channel".into());
        };
        if mode != Mode::Proxy {
            return Err("range RPC in descriptor mode".into());
        }
        counters
            .lock()
            .map_err(|_| "broker counters poisoned")?
            .check_with_limits(length, limits)?;
        let bytes = read_bound(&file, &bound, offset, length)?;
        commit_range_reply(&mut stream, length, |stream| {
            stream.write_all(&bytes)?;
            Ok(())
        })?;
        counters
            .lock()
            .map_err(|_| "broker counters poisoned")?
            .delivered_with_limits(length, limits)?;
    }
}

fn commit_range_reply(
    stream: &mut UnixStream,
    length: u64,
    body: impl FnOnce(&mut UnixStream) -> Result<()>,
) -> Result<()> {
    let result = (|| {
        send(stream, &HostMessage::Range { length })?;
        body(stream)
    })();
    if result.is_err() {
        let _ = stream.shutdown(Shutdown::Both);
    }
    result
}

fn query_response(
    control: &mut UnixStream,
    request_id: u64,
    baseline: Reads,
    cancel: Option<(CancelMode, u64)>,
    limits: ExperimentLimits,
) -> Result<CancellationReport> {
    let started = Instant::now();
    let mut query_started = false;
    let mut issued = None;
    let mut accepted = None;
    let mut last_progress = None;
    let mut last_reads = baseline;
    loop {
        if started.elapsed() > Duration::from_secs(limits.operation_timeout_secs + 10) {
            return Err("host Query/deadline drain exceeded".into());
        }
        let response = receive::<WorkerMessage>(control)?;
        match &response {
            WorkerMessage::QueryStarted { request_id: id } if *id == request_id => {
                if query_started {
                    return Err("duplicate QueryStarted".into());
                }
                query_started = true;
            }
            WorkerMessage::QueryProgress {
                request_id: id,
                reads,
                ownership,
            } if *id == request_id => {
                if !query_started || !reads_are_monotonic(last_reads, *reads) {
                    return Err("QueryProgress reads are stale or uncorrelated".into());
                }
                last_reads = *reads;
                let delivered = reads.bytes.saturating_sub(baseline.bytes);
                last_progress = Some(json!({"reads":reads,"ownership":ownership}));
                if let Some((mode, threshold)) = cancel {
                    let ready = match mode {
                        CancelMode::Natural => delivered >= threshold,
                        CancelMode::Held => ownership["heldReads"].as_u64().unwrap_or(0) > 0,
                    };
                    if issued.is_none()
                        && ready
                        && ownership["work"]["active"].as_u64().unwrap_or(0) > 0
                    {
                        issued = last_progress.clone();
                        send(control, &HostMessage::Cancel { request_id })?;
                    }
                }
            }
            WorkerMessage::CancelAccepted {
                request_id: id,
                reads,
                ownership,
            } if *id == request_id => {
                if !query_started || !reads_are_monotonic(last_reads, *reads) {
                    return Err("CancelAccepted reads are stale or uncorrelated".into());
                }
                last_reads = *reads;
                accepted = Some(json!({"reads":reads,"ownership":ownership}));
            }
            WorkerMessage::CancelRejected {
                request_id: id,
                reason,
            } if *id == request_id => {
                return Err(format!("midway Cancel was rejected: {reason}").into());
            }
            WorkerMessage::Cancelled {
                request_id: id,
                reads,
                ownership,
                runtime_dropped,
                joined,
                ..
            } if *id == request_id => {
                if !query_started
                    || issued.is_none()
                    || accepted.is_none()
                    || !runtime_dropped
                    || !joined
                    || ownership["work"]["active"] != 0
                    || ownership["reads"]["active"] != 0
                    || ownership["heldReads"] != 0
                    || !reads_are_monotonic(last_reads, *reads)
                    || reads.bytes <= baseline.bytes
                {
                    return Err("cancellation lacks real work and joined drain evidence".into());
                }
                if matches!(cancel, Some((CancelMode::Held, _)))
                    && accepted.as_ref().unwrap()["ownership"]["reads"]["active"]
                        .as_u64()
                        .unwrap_or(0)
                        == 0
                {
                    return Err("held cancellation did not observe an active read".into());
                }
                let evidence = json!({"issuedAt":issued,"accepted":accepted,"lastProgress":last_progress,"terminal":response});
                return Ok(CancellationReport {
                    terminal: response,
                    evidence,
                });
            }
            WorkerMessage::Query {
                request_id: id,
                reads,
                ..
            } if *id == request_id => {
                if !query_started || cancel.is_some() || !reads_are_monotonic(last_reads, *reads) {
                    return Err("Query success lacks a correlated monotonic terminal".into());
                }
                return Ok(CancellationReport {
                    terminal: response,
                    evidence: Value::Null,
                });
            }
            WorkerMessage::QueryFailed {
                request_id: id,
                reads,
                ownership,
                runtime_dropped,
                joined,
                ..
            } if *id == request_id => {
                if !query_started
                    || cancel.is_some()
                    || !runtime_dropped
                    || !joined
                    || ownership["reads"]["active"] != 0
                    || ownership["work"]["active"] != 0
                    || ownership["heldReads"] != 0
                    || !reads_are_monotonic(last_reads, *reads)
                {
                    return Err("failed Query lacks complete drained terminal".into());
                }
                return Ok(CancellationReport {
                    terminal: response,
                    evidence: Value::Null,
                });
            }
            WorkerMessage::Error { .. } if !query_started => {
                return Ok(CancellationReport {
                    terminal: response,
                    evidence: Value::Null,
                });
            }
            WorkerMessage::Error { .. } => {
                return Err("uncorrelated Error after QueryStarted fences the worker".into());
            }
            _ => return Err("unexpected or stale control response".into()),
        }
    }
}

fn reads_are_monotonic(baseline: Reads, terminal: Reads) -> bool {
    terminal.calls >= baseline.calls && terminal.bytes >= baseline.bytes
}

fn validate_hello(message: &WorkerMessage, format: &str) -> Result<()> {
    match message {
        WorkerMessage::Hello {
            version, formats, ..
        } if *version == VERSION && formats.iter().any(|candidate| candidate == format) => Ok(()),
        _ => Err("invalid worker handshake".into()),
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let worker = args.next().ok_or("usage: format-worker-host WORKER FIXTURE descriptor|proxy [aggregate-only|open-only] [--multi-gb] [--cancel|--cancel-held]")?;
    let fixture = args.next().ok_or("missing fixture")?;
    let mode = match args.next().as_deref().and_then(|v| v.to_str()) {
        Some("descriptor") => Mode::Descriptor,
        Some("proxy") => Mode::Proxy,
        _ => return Err("invalid mode".into()),
    };
    let mut limits = ExperimentLimits::SMALL;
    let mut aggregate_only = false;
    let mut open_only = false;
    let mut cancel = None;
    let mut csv = false;
    let mut paimon = false;
    for arg in args {
        match arg.to_str() {
            Some("aggregate-only") => aggregate_only = true,
            Some("--csv") => csv = true,
            Some("--paimon") => paimon = true,
            Some("open-only") => open_only = true,
            Some("--multi-gb") => {
                limits = ExperimentLimits::MULTI_GB;
                aggregate_only = true;
            }
            Some("--cancel") => {
                cancel = Some(CancelMode::Natural);
                aggregate_only = true;
            }
            Some("--cancel-held") => {
                cancel = Some(CancelMode::Held);
                aggregate_only = true;
            }
            _ => return Err("unknown explicit experiment option".into()),
        }
    }
    if open_only && cancel.is_some() {
        return Err("open-only cannot cancel Query".into());
    }
    if paimon {
        if csv || mode != Mode::Descriptor {
            return Err("Paimon uses descriptor --paimon with one host table capability".into());
        }
        return paimon_driver::run(worker, fixture, limits, open_only, cancel);
    }
    let file = File::open(fixture)?;
    let format = if csv { "csv" } else { "parquet" };
    let aggregate_sql = if csv {
        CSV_AGGREGATE_SQL
    } else {
        AGGREGATE_SQL
    };
    let drain_sql = if csv { CSV_DRAIN_SQL } else { DRAIN_SQL };
    let bound = revision(&file)?;
    if bound.bytes > limits.max_file_bytes {
        return Err("file exceeds selected limit; --multi-gb is an explicit opt-in".into());
    }
    let (mut control, worker_control) = UnixStream::pair()?;
    let (range_host, worker_ranges) = UnixStream::pair()?;
    configure(&control, limits)?;
    configure(&range_host, limits)?;
    let child_control = worker_control.as_raw_fd();
    let child_ranges = worker_ranges.as_raw_fd();
    let mut command = Command::new(worker);
    command
        .env_clear()
        .arg(child_control.to_string())
        .arg(child_ranges.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    unsafe {
        command.pre_exec(move || {
            for fd in [child_control, child_ranges] {
                if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let broker_reads = Arc::new(Mutex::new(Reads::default()));
    let broker_file = file.try_clone()?;
    let broker_bound = bound.clone();
    let broker_counters = Arc::clone(&broker_reads);
    let broker_shutdown = range_host.try_clone()?;
    let broker_thread = std::thread::spawn(move || {
        broker(
            range_host,
            broker_file,
            broker_bound,
            mode,
            limits,
            broker_counters,
        )
    });
    let process_started = Instant::now();
    let mut child = Reap(command.spawn()?);
    drop(worker_control);
    drop(worker_ranges);
    let hello = receive::<WorkerMessage>(&mut control)?;
    validate_hello(&hello, format)?;
    let startup_micros = process_started.elapsed().as_micros() as u64;
    let started = Instant::now();
    send(
        &mut control,
        &HostMessage::Open {
            version: VERSION,
            format: format.into(),
            mode,
            revision: bound.clone(),
            limits,
        },
    )?;
    if mode == Mode::Descriptor {
        send_fd(&control, file.as_raw_fd())?;
    }
    let opened = receive::<WorkerMessage>(&mut control)?;
    let (open_reads, expected_rows) = match &opened {
        WorkerMessage::Opened {
            reads, overview, ..
        } => (
            *reads,
            overview["rowCount"].as_u64().ok_or("missing row count")?,
        ),
        _ => return Err(format!("Open failed: {opened:?}").into()),
    };
    let open_wall_micros = started.elapsed().as_micros() as u64;
    let projection = project(&mut control, csv, 64)?;
    if projection_reads(&projection) != Some(open_reads) {
        return Err("retained projection caused reads".into());
    }
    let mut previous_reads = open_reads;
    let mut request_id = 0;
    let mut cancellations = Vec::new();
    if let Some(cancel_mode) = cancel {
        request_id += 1;
        let threshold = (bound.bytes / 4).clamp(1, 64 * 1024 * 1024);
        send(
            &mut control,
            &HostMessage::Query {
                request_id,
                sql: aggregate_sql.into(),
                hold_after_bytes: matches!(cancel_mode, CancelMode::Held).then_some(threshold),
            },
        )?;
        let outcome = query_response(
            &mut control,
            request_id,
            previous_reads,
            Some((cancel_mode, threshold)),
            limits,
        )?;
        let WorkerMessage::Cancelled { reads, .. } = &outcome.terminal else {
            return Err("expected Cancelled terminal".into());
        };
        previous_reads = *reads;
        std::thread::sleep(Duration::from_millis(100));
        if projection_reads(&project(&mut control, csv, 1)?) != Some(previous_reads) {
            return Err("source work continued after Cancelled terminal".into());
        }
        cancellations.push(outcome.evidence);
    }
    let mut query_reports = Vec::new();
    let queries = [
        if cancel.is_some() {
            RECOVERY_SQL
        } else {
            aggregate_sql
        },
        drain_sql,
    ];
    for &sql in &queries[..if open_only {
        0
    } else if aggregate_only {
        1
    } else {
        2
    }] {
        request_id += 1;
        let started = Instant::now();
        let before = previous_reads;
        send(
            &mut control,
            &HostMessage::Query {
                request_id,
                sql: sql.into(),
                hold_after_bytes: None,
            },
        )?;
        let response = query_response(&mut control, request_id, before, None, limits)?.terminal;
        match &response {
            WorkerMessage::Query { result, reads, .. } => {
                if reads.bytes <= before.bytes {
                    return Err("Query performed no native source reads".into());
                }
                check_plan(result, csv)?;
                if sql == RECOVERY_SQL && result["totalRows"] != 1 {
                    return Err("post-cancellation native Query did not recover".into());
                }
                if sql == aggregate_sql {
                    let counted = result["rows"]
                        .as_array()
                        .ok_or("missing aggregate rows")?
                        .iter()
                        .try_fold(0u64, |sum, row| -> Result<u64> {
                            Ok(sum
                                .checked_add(row[1].as_str().ok_or("missing count")?.parse()?)
                                .ok_or("count overflow")?)
                        })?;
                    if counted != expected_rows {
                        return Err("aggregate did not scan complete fixture".into());
                    }
                }
                if sql == drain_sql
                    && (result["totalRows"].as_u64() != Some(expected_rows)
                        || result["rows"].as_array().is_none_or(|r| r.len() > 32))
                {
                    return Err("full stream/bounded result mismatch".into());
                }
                previous_reads = *reads;
            }
            _ => return Err(format!("Query failed: {response:?}").into()),
        }
        query_reports.push(json!({"sql":sql,"wallMicros":started.elapsed().as_micros() as u64,"sourceReads":{"calls":previous_reads.calls-before.calls,"bytes":previous_reads.bytes-before.bytes},"response":response}));
    }
    let mut rejected_writes = Vec::new();
    if !open_only {
        for sql in [
            "DELETE FROM data",
            "CREATE TABLE forbidden AS SELECT * FROM data",
            "COPY data TO '/tmp/prisena-worker-forbidden.parquet' STORED AS PARQUET",
        ] {
            request_id += 1;
            send(
                &mut control,
                &HostMessage::Query {
                    request_id,
                    sql: sql.into(),
                    hold_after_bytes: None,
                },
            )?;
            match query_response(&mut control, request_id, previous_reads, None, limits)?.terminal {
                WorkerMessage::QueryFailed { message, reads, .. } => {
                    previous_reads = reads;
                    rejected_writes.push(json!({"sql":sql,"error":message}))
                }
                other => return Err(format!("write not rejected: {other:?}").into()),
            }
        }
    }
    if projection_reads(&project(&mut control, csv, 1)?) != Some(previous_reads) {
        return Err("unexpected late source reads".into());
    }
    if revision(&file)? != bound {
        return Err("fixture changed".into());
    }
    send(&mut control, &HostMessage::Shutdown {})?;
    if !matches!(
        receive::<WorkerMessage>(&mut control)?,
        WorkerMessage::Bye {}
    ) {
        return Err("missing shutdown acknowledgement".into());
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.0.try_wait()? {
            if !status.success() {
                return Err(format!("worker exited {status}").into());
            }
            break;
        }
        if Instant::now() >= deadline {
            return Err("worker did not exit".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = broker_shutdown.shutdown(Shutdown::Both);
    broker_thread.join().map_err(|_| "broker panicked")??;
    let broker_reads = *broker_reads
        .lock()
        .map_err(|_| "broker counters poisoned")?;
    if mode == Mode::Proxy && broker_reads != previous_reads {
        return Err("broker and worker byte accounting disagree".into());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"prototype":true,"format":format,"mode":mode,"limits":limits,"hello":hello,"startupMicros":startup_micros,"openWallMicros":open_wall_micros,"opened":opened,"retainedProjection":projection,"queries":query_reports,"cancellations":cancellations,"rejectedWrites":rejected_writes,"brokerReads":broker_reads,"workerReads":previous_reads,"shutdownReaped":true,"totalWallMicros":process_started.elapsed().as_micros() as u64})
        )?
    );
    Ok(())
}
fn check_plan(result: &Value, csv: bool) -> Result<()> {
    let artifacts = result["planEvidence"]["artifacts"]
        .as_array()
        .ok_or("missing native plans")?;
    if artifacts.len() != 4
        || !artifacts
            .iter()
            .any(|v| v["phase"]["nativeId"] == "physical.executed")
        || !serde_json::to_string(artifacts)?.contains(if csv {
            "StreamingTableExec"
        } else {
            "file_type=parquet"
        })
    {
        return Err("missing executed native format plan".into());
    }
    Ok(())
}

fn project(control: &mut UnixStream, csv: bool, limit: usize) -> Result<WorkerMessage> {
    let command = if csv {
        HostMessage::CsvColumns { offset: 0, limit }
    } else {
        HostMessage::RowGroups { offset: 0, limit }
    };
    send(control, &command)?;
    receive(control)
}
fn projection_reads(projection: &WorkerMessage) -> Option<Reads> {
    match projection {
        WorkerMessage::RowGroups { reads, .. } | WorkerMessage::CsvColumns { reads, .. } => {
            Some(*reads)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn committed_frames_and_query_terminals_preserve_protocol_boundaries() {
        let hello = |version| WorkerMessage::Hello {
            version,
            formats: vec!["parquet".into(), "csv".into()],
            build: "test".into(),
        };
        assert!(validate_hello(&hello(VERSION), "parquet").is_ok());
        assert!(validate_hello(&hello(VERSION - 1), "parquet").is_err());
        assert!(validate_hello(&hello(VERSION + 1), "parquet").is_err());

        let (mut broker, mut worker) = UnixStream::pair().unwrap();
        let _retained_host_clone = broker.try_clone().unwrap();
        worker
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        assert!(
            commit_range_reply(&mut broker, 4, |_| {
                Err("injected failure after frame commit".into())
            })
            .is_err()
        );
        assert!(matches!(
            receive::<HostMessage>(&mut worker).unwrap(),
            HostMessage::Range { length: 4 }
        ));
        let mut next = [0; 1];
        let started = Instant::now();
        assert_eq!(worker.read(&mut next).unwrap(), 0);
        assert!(started.elapsed() < Duration::from_millis(250));

        let baseline = Reads {
            calls: 2,
            bytes: 20,
        };
        let (mut host, mut worker) = UnixStream::pair().unwrap();
        send(&mut worker, &WorkerMessage::QueryStarted { request_id: 7 }).unwrap();
        send(
            &mut worker,
            &WorkerMessage::QueryFailed {
                request_id: 7,
                message: "settled failure".into(),
                reads: Reads {
                    calls: 3,
                    bytes: 40,
                },
                ownership: json!({"reads":{"active":0},"work":{"active":0},"heldReads":0}),
                runtime_dropped: true,
                joined: true,
                elapsed_micros: 10,
            },
        )
        .unwrap();
        assert!(matches!(
            query_response(&mut host, 7, baseline, None, ExperimentLimits::SMALL)
                .unwrap()
                .terminal,
            WorkerMessage::QueryFailed {
                reads: Reads {
                    calls: 3,
                    bytes: 40
                },
                ..
            }
        ));

        let (mut host, mut worker) = UnixStream::pair().unwrap();
        send(&mut worker, &WorkerMessage::QueryStarted { request_id: 8 }).unwrap();
        send(
            &mut worker,
            &WorkerMessage::Error {
                message: "missing final evidence".into(),
            },
        )
        .unwrap();
        assert!(query_response(&mut host, 8, baseline, None, ExperimentLimits::SMALL).is_err());

        let (mut host, mut worker) = UnixStream::pair().unwrap();
        send(&mut worker, &WorkerMessage::QueryStarted { request_id: 9 }).unwrap();
        send(
            &mut worker,
            &WorkerMessage::QueryFailed {
                request_id: 9,
                message: "counter rollback".into(),
                reads: Reads {
                    calls: 1,
                    bytes: 40,
                },
                ownership: json!({"reads":{"active":0},"work":{"active":0},"heldReads":0}),
                runtime_dropped: true,
                joined: true,
                elapsed_micros: 10,
            },
        )
        .unwrap();
        assert!(query_response(&mut host, 9, baseline, None, ExperimentLimits::SMALL).is_err());

        let (mut host, mut worker) = UnixStream::pair().unwrap();
        send(&mut worker, &WorkerMessage::QueryStarted { request_id: 10 }).unwrap();
        send(
            &mut worker,
            &WorkerMessage::QueryProgress {
                request_id: 10,
                reads: Reads {
                    calls: 3,
                    bytes: 40,
                },
                ownership: json!({"reads":{"active":1},"work":{"active":1},"heldReads":0}),
            },
        )
        .unwrap();
        send(
            &mut worker,
            &WorkerMessage::QueryFailed {
                request_id: 10,
                message: "terminal rollback".into(),
                reads: Reads {
                    calls: 3,
                    bytes: 39,
                },
                ownership: json!({"reads":{"active":0},"work":{"active":0},"heldReads":0}),
                runtime_dropped: true,
                joined: true,
                elapsed_micros: 10,
            },
        )
        .unwrap();
        assert!(query_response(&mut host, 10, baseline, None, ExperimentLimits::SMALL).is_err());
    }
}
