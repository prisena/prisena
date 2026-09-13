//! Lightweight first-party CLI host: no Arrow, DataFusion, Tauri, or format leaf.
use std::fs::File;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use format_worker_protocol::{
    HostMessage, Mode, Reads, Result, Revision, VERSION, WorkerMessage, configure, read_bound,
    receive, revision, send, send_fd,
};
use serde_json::{Value, json};

const AGGREGATE_SQL: &str = "SELECT vendor_id, COUNT(*) AS row_count, SUM(trip_id) AS sum_trip_id FROM data GROUP BY vendor_id ORDER BY vendor_id";
const DRAIN_SQL: &str = "SELECT trip_id FROM data ORDER BY trip_id";

struct Reap(Child);
impl Drop for Reap {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
        }
        let _ = self.0.wait();
    }
}

struct Broker {
    mode: Mode,
    file: File,
    bound: Revision,
    reads: Reads,
}
impl Broker {
    fn response(&mut self, stream: &mut UnixStream) -> Result<WorkerMessage> {
        let started = Instant::now();
        loop {
            if started.elapsed() > Duration::from_secs(30) {
                return Err("host operation deadline exceeded".into());
            }
            let message = receive::<WorkerMessage>(stream)?;
            match message {
                WorkerMessage::Read { offset, length } => {
                    if self.mode != Mode::Proxy {
                        return Err("unexpected read RPC in descriptor mode".into());
                    }
                    self.reads.check(length)?;
                    let bytes = read_bound(&self.file, &self.bound, offset, length)?;
                    self.reads.delivered(length)?;
                    send(stream, &HostMessage::Range { length })?;
                    stream.write_all(&bytes)?;
                }
                other => return Ok(other),
            }
        }
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let worker = args
        .next()
        .ok_or("usage: format-worker-host WORKER FIXTURE descriptor|proxy")?;
    let fixture = args.next().ok_or("missing fixture")?;
    let mode = match args.next().as_deref().and_then(|v| v.to_str()) {
        Some("descriptor") => Mode::Descriptor,
        Some("proxy") => Mode::Proxy,
        _ => return Err("mode must be descriptor or proxy".into()),
    };
    let aggregate_only = match args.next().as_deref().and_then(|v| v.to_str()) {
        None => false,
        Some("aggregate-only") => true,
        _ => return Err("optional query set must be aggregate-only".into()),
    };
    if args.next().is_some() {
        return Err("unexpected CLI argument".into());
    }
    let file = File::open(fixture)?;
    let bound = revision(&file)?;
    let mut broker = Broker {
        mode,
        file,
        bound: bound.clone(),
        reads: Reads::default(),
    };
    // Rust's pair maps directly to socketpair(AF_UNIX, SOCK_STREAM, ...).
    let (mut stream, worker_stream) = UnixStream::pair()?;
    configure(&stream)?;
    let child_fd = worker_stream.as_raw_fd();
    let mut command = Command::new(worker);
    command
        .env_clear()
        .arg(child_fd.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    unsafe {
        command.pre_exec(move || {
            // Only this socket is inherited. The source file stays CLOEXEC;
            // descriptor mode transfers it later via SCM_RIGHTS.
            if libc::fcntl(child_fd, libc::F_SETFD, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let process_started = Instant::now();
    let mut child = Reap(command.spawn()?);
    drop(worker_stream);
    let hello = receive::<WorkerMessage>(&mut stream)?;
    match &hello {
        WorkerMessage::Hello {
            version, formats, ..
        } if *version == VERSION && formats.iter().any(|f| f == "parquet") => {}
        _ => return Err("worker handshake lacks supported protocol/format".into()),
    }
    let startup_micros = process_started.elapsed().as_micros() as u64;
    let started = Instant::now();
    send(
        &mut stream,
        &HostMessage::Open {
            version: VERSION,
            format: "parquet".into(),
            mode,
            revision: bound.clone(),
        },
    )?;
    if mode == Mode::Descriptor {
        send_fd(&stream, broker.file.as_raw_fd())?;
    }
    let opened = broker.response(&mut stream)?;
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

    let before_projection = broker.reads;
    send(
        &mut stream,
        &HostMessage::RowGroups {
            offset: 0,
            limit: 64,
        },
    )?;
    let projection = broker.response(&mut stream)?;
    match &projection {
        WorkerMessage::RowGroups { reads, .. }
            if *reads == open_reads && broker.reads == before_projection => {}
        _ => return Err("retained Row Groups projection performed reads or failed".into()),
    }

    let mut query_reports = Vec::new();
    let mut previous_reads = open_reads;
    let queries = [AGGREGATE_SQL, DRAIN_SQL];
    for &sql in &queries[..if aggregate_only { 1 } else { 2 }] {
        let started = Instant::now();
        let before_query_reads = previous_reads;
        send(&mut stream, &HostMessage::Query { sql: sql.into() })?;
        let response = broker.response(&mut stream)?;
        match &response {
            WorkerMessage::Query { result, reads, .. } => {
                if reads.bytes <= previous_reads.bytes {
                    return Err("Query did not read native Parquet data".into());
                }
                check_plan(result)?;
                if sql == AGGREGATE_SQL {
                    let mut counted = 0_u64;
                    for row in result["rows"].as_array().ok_or("missing aggregate rows")? {
                        counted = counted
                            .checked_add(
                                row[1]
                                    .as_str()
                                    .ok_or("missing aggregate count")?
                                    .parse::<u64>()?,
                            )
                            .ok_or("aggregate count overflow")?;
                    }
                    if counted != expected_rows {
                        return Err("aggregate did not scan the complete fixture".into());
                    }
                }
                if sql == DRAIN_SQL
                    && (result["totalRows"].as_u64() != Some(expected_rows)
                        || result["rows"].as_array().is_none_or(|rows| rows.len() > 32))
                {
                    return Err("query stream was not fully drained with bounded retention".into());
                }
                previous_reads = *reads;
            }
            _ => return Err(format!("Query failed: {response:?}").into()),
        }
        query_reports.push(json!({"sql": sql, "wallMicros": started.elapsed().as_micros() as u64, "sourceReads": {"calls": previous_reads.calls - before_query_reads.calls, "bytes": previous_reads.bytes - before_query_reads.bytes}, "response": response}));
    }

    let before_writes = broker.reads;
    let mut rejected_writes = Vec::new();
    for sql in [
        "DELETE FROM data",
        "CREATE TABLE forbidden AS SELECT * FROM data",
        "COPY data TO '/tmp/prisena-worker-forbidden.parquet' STORED AS PARQUET",
    ] {
        send(&mut stream, &HostMessage::Query { sql: sql.into() })?;
        match broker.response(&mut stream)? {
            WorkerMessage::Error { message } => {
                rejected_writes.push(json!({"sql":sql,"error":message}))
            }
            other => return Err(format!("write statement was not rejected: {other:?}").into()),
        }
    }
    send(
        &mut stream,
        &HostMessage::RowGroups {
            offset: 0,
            limit: 1,
        },
    )?;
    match broker.response(&mut stream)? {
        WorkerMessage::RowGroups { reads, .. }
            if reads == previous_reads && broker.reads == before_writes => {}
        _ => return Err("write rejection performed source reads".into()),
    }
    if mode == Mode::Proxy && broker.reads != previous_reads {
        return Err("host and worker source byte accounting disagree".into());
    }
    if revision(&broker.file)? != bound {
        return Err("fixture changed".into());
    }
    send(&mut stream, &HostMessage::Shutdown {})?;
    if !matches!(
        receive::<WorkerMessage>(&mut stream)?,
        WorkerMessage::Bye {}
    ) {
        return Err("worker did not acknowledge shutdown".into());
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = child.0.try_wait()? {
            if !status.success() {
                return Err(format!("worker exited with {status}").into());
            }
            break;
        }
        if Instant::now() >= deadline {
            return Err("worker did not exit after shutdown".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let report = json!({"prototype":true,"mode":mode,"hello":hello,"startupMicros":startup_micros,"openWallMicros":open_wall_micros,"opened":opened,"retainedProjection":projection,"queries":query_reports,"rejectedWrites":rejected_writes,"brokerReads":broker.reads,"workerReads":previous_reads,"shutdownReaped":true,"totalWallMicros":process_started.elapsed().as_micros() as u64});
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn check_plan(result: &Value) -> Result<()> {
    let artifacts = result["planEvidence"]["artifacts"]
        .as_array()
        .ok_or("missing native plan artifacts")?;
    if artifacts.len() != 4
        || !artifacts
            .iter()
            .any(|v| v["phase"]["nativeId"] == "physical.executed")
    {
        return Err("missing exact executed native plan artifact".into());
    }
    if !serde_json::to_string(artifacts)?.contains("file_type=parquet") {
        return Err("execution did not expose native Parquet scan plan".into());
    }
    Ok(())
}
