//! Throwaway native worker. First-party process isolation, no OS sandbox.
mod source;
mod table;

use std::os::fd::FromRawFd;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use datafusion::execution::disk_manager::{DiskManagerBuilder, DiskManagerMode};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::prelude::{SQLOptions, SessionConfig, SessionContext};
use format_worker_protocol::{
    HostMessage, MAX_SQL, Mode, Result, VERSION, WorkerMessage, configure, receive, receive_fd,
    revision, send,
};
use prisena_model::OpenBudgetPolicy;
use prisena_parquet::{
    ParquetSubject, RemoteParquetOverviewProvenance, get_row_groups,
    inspect_parquet_file_from_random_access,
};
use serde_json::json;
use source::Source;
use table::BoundTable;

struct Opened {
    source: Source,
    subject: ParquetSubject,
    context: SessionContext,
}

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() -> Result<()> {
    let fd = std::env::args()
        .nth(1)
        .ok_or("missing inherited control descriptor")?
        .parse::<i32>()?;
    if fd < 3 {
        return Err("invalid control descriptor".into());
    }
    // The host transfers ownership of this one inherited socket at exec.
    let mut stream = unsafe { UnixStream::from_raw_fd(fd) };
    configure(&stream)?;
    send(
        &mut stream,
        &WorkerMessage::Hello {
            version: VERSION,
            formats: vec!["parquet".into()],
            build: option_env!("PROTOTYPE_WORKER_BUILD")
                .unwrap_or("baseline")
                .into(),
        },
    )?;
    let mut opened: Option<Opened> = None;
    for _ in 0..64 {
        let command = receive::<HostMessage>(&mut stream)?;
        if matches!(command, HostMessage::Shutdown {}) {
            drop(opened);
            send(&mut stream, &WorkerMessage::Bye {})?;
            return Ok(());
        }
        let outcome = tokio::time::timeout(
            Duration::from_secs(30),
            handle(command, &stream, &mut opened),
        )
        .await;
        let response = match outcome {
            Ok(Ok(response)) => response,
            Ok(Err(error)) => WorkerMessage::Error {
                message: error.to_string().chars().take(4096).collect(),
            },
            Err(_) => {
                send(
                    &mut stream,
                    &WorkerMessage::Error {
                        message: "operation deadline exceeded".into(),
                    },
                )?;
                return Err("operation deadline exceeded".into());
            }
        };
        send(&mut stream, &response)?;
    }
    Err("command limit exceeded".into())
}

async fn handle(
    command: HostMessage,
    stream: &UnixStream,
    opened: &mut Option<Opened>,
) -> Result<WorkerMessage> {
    let started = Instant::now();
    match command {
        HostMessage::Open {
            version,
            format,
            mode,
            revision: bound,
        } => {
            if version != VERSION || format != "parquet" || opened.is_some() {
                return Err("unsupported protocol/format or already open".into());
            }
            if bound.bytes > format_worker_protocol::MAX_FILE {
                return Err("file exceeds prototype cap".into());
            }
            let source = match mode {
                Mode::Descriptor => {
                    let file = receive_fd(stream)?;
                    if revision(&file)? != bound {
                        return Err("descriptor revision mismatch".into());
                    }
                    Source::descriptor(bound.clone(), file)
                }
                Mode::Proxy => Source::proxy(bound.clone(), stream.try_clone()?),
            };
            let mut policy = OpenBudgetPolicy::default().parquet;
            policy.subject_retained_bytes = 32 * 1024 * 1024;
            policy.footer_bytes = 8 * 1024 * 1024;
            policy.schema_fields = 256;
            policy.row_groups = 4096;
            policy.column_chunks = 32768;
            policy.pages = 100_000;
            policy.offset_index_bytes_per_subject = 4 * 1024 * 1024;
            policy.offset_index_bytes_per_session = 4 * 1024 * 1024;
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
            let (subject, mut overview) =
                inspect_parquet_file_from_random_access(&source, provenance, 1, &policy).await?;
            // The reusable leaf calls this entry point Remote. Identify the
            // actual local capability transport in the prototype evidence.
            overview.warnings[0] = "Prototype local capability capture. Retained projections perform no reads; Query scans the bound descriptor or host range broker.".into();
            let counts = subject.structure_counts();
            let runtime = RuntimeEnvBuilder::new()
                .with_memory_limit(256 * 1024 * 1024, 1.0)
                .with_disk_manager_builder(
                    DiskManagerBuilder::default().with_mode(DiskManagerMode::Disabled),
                )
                .build_arc()?;
            let config = SessionConfig::new()
                .with_target_partitions(1)
                .with_batch_size(1024);
            let context = SessionContext::new_with_config_rt(config, runtime);
            context.register_table(
                "data",
                Arc::new(BoundTable::new(subject.clone(), source.clone())?),
            )?;
            let response = WorkerMessage::Opened {
                overview: serde_json::to_value(overview)?,
                counts: json!({"rowGroups":counts.row_groups,"columnChunks":counts.column_chunks,"pages":counts.pages,"retainedBytes":subject.retained_bytes()}),
                reads: source.reads()?,
                elapsed_micros: started.elapsed().as_micros() as u64,
            };
            *opened = Some(Opened {
                source,
                subject,
                context,
            });
            Ok(response)
        }
        HostMessage::RowGroups { offset, limit } => {
            if limit == 0 || limit > 64 {
                return Err("projection limit must be 1..64".into());
            }
            let session = opened.as_ref().ok_or("source not open")?;
            Ok(WorkerMessage::RowGroups {
                page: serde_json::to_value(get_row_groups(&session.subject, offset, limit)?)?,
                reads: session.source.reads()?,
                elapsed_micros: started.elapsed().as_micros() as u64,
            })
        }
        HostMessage::Query { sql } => {
            if sql.len() > MAX_SQL {
                return Err("SQL exceeds 16 KiB".into());
            }
            let session = opened.as_ref().ok_or("source not open")?;
            let options = SQLOptions::new()
                .with_allow_ddl(false)
                .with_allow_dml(false)
                .with_allow_statements(false);
            let dataframe = session.context.sql_with_options(&sql, options).await?;
            if dataframe.schema().fields().len() > 64 {
                return Err("query output exceeds 64 columns".into());
            }
            let output = prisena_query::execute_datafusion_run(
                &session.context,
                dataframe,
                "prototype-run-1",
                32,
            )
            .await?;
            Ok(WorkerMessage::Query {
                result: json!({"planEvidence":output.plan_evidence,"columns":output.columns,"rows":output.rows,"totalRows":output.total_rows,"totalBatches":output.total_batches,"batches":output.batches}),
                reads: session.source.reads()?,
                elapsed_micros: started.elapsed().as_micros() as u64,
            })
        }
        _ => Err("message is invalid in command state".into()),
    }
}
