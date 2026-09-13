//! One local table per invocation. Paths stay exclusively in TableAuthority.
use crate::table_authority::{self as authority, AuthorityLimits, ObjectId, TableAuthority};
use crate::{CancelMode, Reap, query_response};
use format_worker_protocol::{
    BindingRole, ClosureReport, ExperimentLimits, HostMessage, MAX_RANGE, ObjectBinding,
    ObjectErrorCode, PaimonChildView, PaimonQuickLookSubject, QuickLookDetail, Reads, Result,
    Revision, VERSION, WorkerMessage, configure, receive, receive_idle, send, send_fd,
};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::io::Write;
use std::net::Shutdown;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct BrokerOwner {
    shutdown: UnixStream,
    thread: Option<std::thread::JoinHandle<Result<()>>>,
}
impl BrokerOwner {
    fn finish(mut self) -> Result<()> {
        let _ = self.shutdown.shutdown(Shutdown::Both);
        self.thread
            .take()
            .ok_or("broker already joined")?
            .join()
            .map_err(|_| "table broker panicked")?
    }
}
impl Drop for BrokerOwner {
    fn drop(&mut self) {
        let _ = self.shutdown.shutdown(Shutdown::Both);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn error_code(error: &(dyn std::error::Error + Send + Sync + 'static)) -> ObjectErrorCode {
    use authority::AuthorityError as E;
    match error.downcast_ref::<E>() {
        Some(
            E::InvalidLimits(_)
            | E::InvalidKey { .. }
            | E::InvalidObjectId
            | E::EmptyRange
            | E::RangeTooLarge
            | E::RangeOverflow
            | E::RangeOutsideObject,
        ) => ObjectErrorCode::InvalidRequest,
        Some(
            E::ObservationChanged { .. } | E::RevisionChanged { .. } | E::NegativeAppeared { .. },
        ) => ObjectErrorCode::SourceChanged,
        Some(E::ObjectCapacityExceeded | E::ReadBudgetExceeded) => ObjectErrorCode::BudgetExceeded,
        Some(E::AuthorityIdExhausted | E::ObjectIdExhausted | E::LockPoisoned | E::Io { .. }) => {
            ObjectErrorCode::Internal
        }
        Some(_) => ObjectErrorCode::AuthorityRejected,
        None => ObjectErrorCode::InvalidRequest,
    }
}

fn wire_revision(r: authority::ObjectRevision) -> Revision {
    Revision {
        device: r.device,
        inode: r.inode,
        bytes: r.bytes,
        modified_seconds: r.modified_seconds,
        modified_nanos: r.modified_nanos,
        changed_seconds: r.changed_seconds,
        changed_nanos: r.changed_nanos,
    }
}
fn broker(
    mut channel: UnixStream,
    table: Arc<TableAuthority>,
    limits: AuthorityLimits,
) -> Result<()> {
    loop {
        let command = match receive_idle::<WorkerMessage>(&mut channel) {
            Ok(value) => value,
            Err(error)
                if error.downcast_ref::<std::io::Error>().is_some_and(|e| {
                    matches!(
                        e.kind(),
                        std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset
                    )
                }) =>
            {
                return Ok(());
            }
            Err(error) => {
                let _ = channel.shutdown(Shutdown::Both);
                return Err(error);
            }
        };
        // Only preparation/authority failures can become an error frame.
        // Once commit starts, any failure closes this owner and its socket.
        let reply = prepare_reply(&table, limits, command);
        commit_reply(&mut channel, reply)?;
    }
}
enum ReplyBody {
    None,
    Bytes(Vec<u8>),
    Descriptor(std::fs::File),
    #[cfg(test)]
    InjectFailure,
}
struct PreparedReply {
    frame: HostMessage,
    body: ReplyBody,
}
fn commit_reply(channel: &mut UnixStream, prepared: Result<PreparedReply>) -> Result<()> {
    let prepared = match prepared {
        Ok(prepared) => prepared,
        Err(error) => PreparedReply {
            frame: HostMessage::ObjectError {
                code: error_code(error.as_ref()),
                message: "table capability rejected the operation".into(),
            },
            body: ReplyBody::None,
        },
    };
    let result = (|| {
        send(channel, &prepared.frame)?;
        match prepared.body {
            ReplyBody::None => Ok(()),
            ReplyBody::Bytes(bytes) => Ok(channel.write_all(&bytes)?),
            ReplyBody::Descriptor(file) => send_fd(channel, file.as_raw_fd()),
            #[cfg(test)]
            ReplyBody::InjectFailure => Err("injected failure after frame commit".into()),
        }
    })();
    if result.is_err() {
        let _ = channel.shutdown(Shutdown::Both);
    }
    result
}
fn prepare_reply(
    table: &TableAuthority,
    limits: AuthorityLimits,
    command: WorkerMessage,
) -> Result<PreparedReply> {
    match command {
        WorkerMessage::BindObject { relative_key, role } => {
            if (role == BindingRole::SelectionOnly) != (relative_key == "snapshot/LATEST") {
                return Err("invalid binding role".into());
            }
            let role = match role {
                BindingRole::SelectionOnly => authority::BindingRole::SelectionOnly,
                BindingRole::QueryRequired => authority::BindingRole::QueryRequired,
            };
            let binding = match table.bind_key(&relative_key, role)? {
                authority::ObjectBinding::Present {
                    object_id,
                    revision,
                    ..
                } => ObjectBinding::Present {
                    object_id: object_id.token(),
                    revision: wire_revision(revision),
                },
                authority::ObjectBinding::Missing { observation_id } => ObjectBinding::Missing {
                    observation_id: observation_id.token(),
                },
            };
            Ok(PreparedReply {
                frame: HostMessage::ObjectBound {
                    relative_key,
                    binding,
                },
                body: ReplyBody::None,
            })
        }
        WorkerMessage::ReadObject {
            object_id,
            offset,
            length,
        } => {
            let bytes = table.read_range(ObjectId::from_token(&object_id)?, offset, length)?;
            Ok(PreparedReply {
                frame: HostMessage::ObjectRange {
                    object_id,
                    offset,
                    length,
                },
                body: ReplyBody::Bytes(bytes),
            })
        }
        WorkerMessage::AcquireObject { object_id } => {
            let file = table.acquire_fd(ObjectId::from_token(&object_id)?)?;
            Ok(PreparedReply {
                frame: HostMessage::ObjectDescriptor {
                    object_id,
                    revision: format_worker_protocol::revision(&file)?,
                },
                body: ReplyBody::Descriptor(file),
            })
        }
        WorkerMessage::FreezeObjects {} => {
            let report = table.freeze()?;
            let selection_objects = report
                .positives
                .iter()
                .filter(|p| p.role == authority::BindingRole::SelectionOnly)
                .count() as u64;
            let bound_bytes = report.positives.iter().try_fold(0u64, |sum, p| {
                sum.checked_add(p.revision.bytes)
                    .ok_or("closure byte overflow")
            })?;
            let report = ClosureReport {
                present_objects: report.positives.len() as u64,
                missing_observations: report.negatives.len() as u64,
                query_objects: report.positives.len() as u64 - selection_objects,
                selection_objects,
                bound_bytes,
                digest: report.digest,
                max_objects: limits.max_objects as u64,
                max_range_bytes: limits.max_range_bytes,
                max_read_calls: limits.max_read_calls,
                max_read_bytes: limits.max_read_bytes,
            };
            Ok(PreparedReply {
                frame: HostMessage::ClosureFrozen { report },
                body: ReplyBody::None,
            })
        }
        _ => Err("invalid message on table broker".into()),
    }
}

pub(super) fn run(
    worker: OsString,
    fixture: OsString,
    limits: ExperimentLimits,
    open_only: bool,
    cancel: Option<CancelMode>,
) -> Result<()> {
    let authority_limits = AuthorityLimits {
        max_key_bytes: 8192,
        max_component_bytes: 255,
        max_objects: 2048,
        max_range_bytes: MAX_RANGE,
        max_read_calls: limits.max_read_calls,
        max_read_bytes: limits.max_read_bytes,
    };
    let table = Arc::new(TableAuthority::open(Path::new(&fixture), authority_limits)?);
    let (mut control, worker_control) = UnixStream::pair()?;
    let (ranges, worker_ranges) = UnixStream::pair()?;
    configure(&control, limits)?;
    configure(&ranges, limits)?;
    let control_fd = worker_control.as_raw_fd();
    let ranges_fd = worker_ranges.as_raw_fd();
    let mut command = Command::new(worker);
    command
        .env_clear()
        .arg(control_fd.to_string())
        .arg(ranges_fd.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());
    unsafe {
        command.pre_exec(move || {
            for fd in [control_fd, ranges_fd] {
                if libc::fcntl(fd, libc::F_SETFD, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let shutdown = ranges.try_clone()?;
    let broker_table = table.clone();
    let broker_thread = std::thread::spawn(move || broker(ranges, broker_table, authority_limits));
    let broker_owner = BrokerOwner {
        shutdown,
        thread: Some(broker_thread),
    };
    let started = Instant::now();
    let mut child = Reap(command.spawn()?);
    drop(worker_control);
    drop(worker_ranges);
    let hello = receive::<WorkerMessage>(&mut control)?;
    if !matches!(&hello, WorkerMessage::Hello { version, formats, .. } if *version == VERSION && formats.iter().any(|f| f == "paimon"))
    {
        return Err("invalid Paimon worker handshake".into());
    }
    send(
        &mut control,
        &HostMessage::OpenPaimon {
            version: VERSION,
            limits,
        },
    )?;
    let opened = receive::<WorkerMessage>(&mut control)?;
    let mut reads = match &opened {
        WorkerMessage::Opened { reads, .. } => *reads,
        _ => return Err(format!("Paimon Open failed: {opened:?}").into()),
    };
    let mut projections = vec![];
    for message in [
        HostMessage::PaimonCurrent {},
        HostMessage::PaimonManifests {
            offset: 0,
            limit: 64,
        },
        HostMessage::PaimonQuickLook {
            subject: PaimonQuickLookSubject::Target { row_filter: None },
            detail: QuickLookDetail::Folded,
        },
    ] {
        send(&mut control, &message)?;
        let response = receive::<WorkerMessage>(&mut control)?;
        if !matches!(&response, WorkerMessage::PaimonProjection { reads:current, .. } if *current == reads)
        {
            return Err("Paimon retained projection failed or caused I/O".into());
        }
        projections.push(response);
    }
    let manifest_page = match &projections[1] {
        WorkerMessage::PaimonProjection { evidence, .. } => evidence,
        _ => return Err("missing manifest projection".into()),
    };
    if manifest_page["total"].as_u64().is_none_or(|n| n > 64) {
        return Err("fixture driver supports at most 64 manifest occurrences".into());
    }
    let manifests: Vec<String> = manifest_page["items"]
        .as_array()
        .ok_or("missing manifests")?
        .iter()
        .map(|m| {
            m["reference"]
                .as_str()
                .map(str::to_owned)
                .ok_or("missing Manifest Reference")
        })
        .collect::<std::result::Result<_, _>>()?;
    let mut children = std::collections::BTreeMap::new();
    for manifest in manifests {
        let response = project(
            &mut control,
            HostMessage::PaimonEntries {
                manifest,
                offset: 0,
                limit: 64,
            },
            reads,
        )?;
        let WorkerMessage::PaimonProjection { evidence, .. } = &response else {
            unreachable!()
        };
        if evidence["total"].as_u64().is_none_or(|n| n > 64) {
            return Err("fixture driver supports at most 64 entries per manifest".into());
        }
        for entry in evidence["items"].as_array().ok_or("missing entries")? {
            if entry["drillIn"]["status"] == "available" {
                let reference = entry["drillIn"]["fileReference"]
                    .as_str()
                    .ok_or("missing File Reference")?;
                let format = entry["fileFormat"]
                    .as_str()
                    .ok_or("missing native child format")?;
                children.insert(reference.to_owned(), format.to_ascii_lowercase());
            }
        }
        projections.push(response);
    }
    if children.is_empty() {
        return Err("fixture Open retained no available native child".into());
    }
    for (file_reference, format) in children {
        let view = match format.as_str() {
            "parquet" => PaimonChildView::ParquetRowGroups,
            "orc" => PaimonChildView::OrcStripes,
            "avro" => PaimonChildView::AvroBlocks,
            _ => return Err("unsupported retained child format".into()),
        };
        projections.push(project(
            &mut control,
            HostMessage::PaimonChild {
                file_reference,
                view,
                offset: 0,
                limit: 64,
            },
            reads,
        )?);
    }
    let mut request_id = 0;
    let mut cancellations = vec![];
    if let Some(mode) = cancel {
        request_id += 1;
        table.validate_query()?;
        send(
            &mut control,
            &HostMessage::Query {
                request_id,
                sql: "SELECT COUNT(*) AS row_count FROM data".into(),
                hold_after_bytes: matches!(mode, CancelMode::Held).then_some(1),
            },
        )?;
        let outcome = query_response(&mut control, request_id, reads, Some((mode, 1)), limits)?;
        let WorkerMessage::Cancelled { reads: current, .. } = outcome.terminal else {
            return Err("missing joined Paimon cancellation".into());
        };
        reads = current;
        cancellations.push(outcome.evidence);
    }
    let mut queries = vec![];
    let mut rejected = vec![];
    if !open_only {
        for sql in [
            "SELECT COUNT(*) AS row_count FROM data",
            "SELECT * FROM data",
            "DELETE FROM data",
            "CREATE TABLE forbidden AS SELECT * FROM data",
            "COPY data TO '/tmp/prisena-worker-forbidden.parquet' STORED AS PARQUET",
        ] {
            request_id += 1;
            table.validate_query()?;
            let before = reads;
            send(
                &mut control,
                &HostMessage::Query {
                    request_id,
                    sql: sql.into(),
                    hold_after_bytes: None,
                },
            )?;
            let candidate = query_response(&mut control, request_id, reads, None, limits)?.terminal;
            // Host owns publication authority; a candidate cannot escape if
            // any Query-required positive drifted while the worker ran.
            table.validate_query()?;
            match &candidate {
                WorkerMessage::Query {
                    reads: current,
                    result,
                    ..
                } if sql.starts_with("SELECT") => {
                    if result["planEvidence"]["artifacts"]
                        .as_array()
                        .is_none_or(|a| a.len() != 4)
                        || result["rows"].as_array().is_none_or(|r| r.len() > 32)
                    {
                        return Err("native plan or result bound missing".into());
                    }
                    reads = *current;
                    queries.push(json!({"sql":sql,"sourceReads":{"calls":reads.calls-before.calls,"bytes":reads.bytes-before.bytes},"response":candidate}));
                }
                WorkerMessage::QueryFailed { reads: current, .. } if !sql.starts_with("SELECT") => {
                    reads = *current;
                    rejected.push(candidate)
                }
                _ => return Err(format!("unexpected Paimon Query outcome: {candidate:?}").into()),
            }
        }
    }
    send(&mut control, &HostMessage::PaimonCurrent {})?;
    if !matches!(receive::<WorkerMessage>(&mut control)?, WorkerMessage::PaimonProjection { reads:current, .. } if current == reads)
    {
        return Err("source reads continued beyond terminal".into());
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
                return Err("worker exit failure".into());
            }
            break;
        }
        if Instant::now() >= deadline {
            return Err("worker did not exit".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    broker_owner.finish()?;
    let audit = table.audit()?;
    let broker_reads = Reads {
        calls: audit.range_reads,
        bytes: audit.range_bytes,
    };
    let mut report: Value = json!({"prototype":true,"format":"paimon","mode":"host-table-capability","oneTablePerInvocation":true,"hello":hello,"limits":limits,"opened":opened,"retainedProjections":projections,"queries":queries,"cancellations":cancellations,"rejectedWrites":rejected,"brokerReads":broker_reads,"workerReads":reads,"authority":{"bindAttempts":audit.bind_attempts,"filesystemProbes":audit.filesystem_probes,"descriptorAcquisitions":audit.descriptor_acquisitions,"freezeValidations":audit.freeze_validations,"queryValidations":audit.query_validations},"shutdownReaped":true,"totalWallMicros":started.elapsed().as_micros() as u64});
    report["authority"]["rangeIo"] = json!({"attemptedCalls":audit.range_reads,"requestedBytes":audit.range_requested_bytes,"sourceDeliveredBytes":audit.range_bytes,"failedCalls":audit.range_failed_reads,"callsWithShortSyscall":audit.range_short_reads});
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

fn project(control: &mut UnixStream, request: HostMessage, reads: Reads) -> Result<WorkerMessage> {
    send(control, &request)?;
    let response = receive::<WorkerMessage>(control)?;
    if !matches!(&response, WorkerMessage::PaimonProjection { reads:current, .. } if *current == reads)
    {
        return Err("retained Paimon projection failed or read source".into());
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    #[test]
    fn failure_after_reply_frame_closes_endpoint_without_a_second_frame() {
        let (mut broker, mut worker) = UnixStream::pair().unwrap();
        let _retained_host_clone = broker.try_clone().unwrap();
        worker
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let reply = PreparedReply {
            frame: HostMessage::ObjectRange {
                object_id: "object".into(),
                offset: 0,
                length: 4,
            },
            body: ReplyBody::InjectFailure,
        };
        assert!(commit_reply(&mut broker, Ok(reply)).is_err());
        assert!(matches!(
            receive::<HostMessage>(&mut worker).unwrap(),
            HostMessage::ObjectRange { length: 4, .. }
        ));
        let mut next = [0; 1];
        let started = Instant::now();
        assert_eq!(worker.read(&mut next).unwrap(), 0);
        assert!(started.elapsed() < Duration::from_millis(250));
    }
    #[test]
    fn validation_failure_before_commit_has_exactly_one_safe_error_frame() {
        assert_eq!(
            error_code(&authority::AuthorityError::RevisionChanged {
                key: "relative".into()
            }),
            ObjectErrorCode::SourceChanged
        );
        let (mut broker, mut worker) = UnixStream::pair().unwrap();
        commit_reply(
            &mut broker,
            Err(authority::AuthorityError::InvalidObjectId.into()),
        )
        .unwrap();
        assert!(matches!(
            receive::<HostMessage>(&mut worker).unwrap(),
            HostMessage::ObjectError {
                code: ObjectErrorCode::InvalidRequest,
                ..
            }
        ));
        worker.set_nonblocking(true).unwrap();
        assert_eq!(
            worker.read(&mut [0]).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}
