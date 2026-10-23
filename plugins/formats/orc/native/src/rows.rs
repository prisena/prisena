//! The ORC adapter's source hold, bounded Preview and fresh Query scans.

use std::io::{self, Read};
use std::sync::{Arc, Mutex};

use bytes::Bytes;
use datafusion::arrow::datatypes::{Schema, SchemaRef};
use datafusion::error::{DataFusionError, Result as QueryResult};
use prisena_format_plugin_contract::{OperationDiagnosticV1, OperationFailureStage};
use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext};
use prisena_model::document::MAX_ROWS_COLUMNS;
use prisena_orc::{OrcChunkReader, OrcReadBinding, OrcReaderCheckpoint};
use prisena_plugin_sdk::adapter::{GuardFuture, QueryTable, QueryTableGuard};
use prisena_plugin_sdk::blocking_source::{BlockingBatches, SourceDrain, blocking_source_table};
use prisena_plugin_sdk::document_support::{RowsWindow, encode_rows_frame_from_iter};
use prisena_plugin_sdk::local_source::LocalSource;

const SOURCE_QUANTUM: usize = 64 * 1024;
type Gate = Arc<dyn Fn() -> Result<(), AdapterFailure> + Send + Sync>;

#[derive(Clone)]
struct ReadGate {
    attempt: Gate,
    complete: Gate,
    live: Gate,
}

impl ReadGate {
    fn new(context: JobExecutionContext) -> Self {
        let attempt = context.clone();
        let complete = context.clone();
        Self {
            attempt: Arc::new(move || attempt.authorize_read_attempt()),
            complete: Arc::new(move || complete.admit_read_completion()),
            live: Arc::new(move || context.check_cancelled()),
        }
    }
}

#[derive(Clone)]
pub(super) struct Source {
    local: LocalSource,
    gate: ReadGate,
    failure: Arc<Mutex<Option<AdapterFailure>>>,
}

impl Source {
    pub(super) fn new(local: LocalSource, context: JobExecutionContext) -> Self {
        Self {
            local,
            gate: ReadGate::new(context),
            failure: Arc::new(Mutex::new(None)),
        }
    }

    fn record<T>(&self, result: Result<T, AdapterFailure>) -> io::Result<T> {
        self.remember(result)
            .map_err(|error| io::Error::other(format!("{}:{}", error.code, error.subject)))
    }

    fn remember<T>(&self, result: Result<T, AdapterFailure>) -> Result<T, AdapterFailure> {
        if let Err(error) = &result
            && let Ok(mut failure) = self.failure.lock()
        {
            failure.get_or_insert_with(|| error.clone());
        }
        result
    }

    fn begin(&self) -> Result<(), AdapterFailure> {
        self.remember((self.gate.attempt)().and_then(|()| self.local.ensure_unchanged()))
    }

    fn finish(&self) -> Result<(), AdapterFailure> {
        self.remember((self.gate.complete)().and_then(|()| self.local.ensure_unchanged()))
    }

    fn explain(&self, fallback: AdapterFailure) -> AdapterFailure {
        self.failure
            .lock()
            .ok()
            .and_then(|failure| failure.clone())
            .or_else(|| self.local.ensure_unchanged().err())
            .unwrap_or(fallback)
    }

    fn checkpoint(&self) -> OrcReaderCheckpoint {
        let source = self.clone();
        Arc::new(move || source.record((source.gate.live)()))
    }
}

impl OrcChunkReader for Source {
    type T = SourceReader;

    fn len(&self) -> u64 {
        self.local.stamp().bytes
    }

    fn get_read(&self, offset: u64) -> io::Result<Self::T> {
        if offset > self.len() {
            return Err(io::Error::other(
                "ORC reader offset is outside the observed source",
            ));
        }
        self.record(self.begin())?;
        Ok(SourceReader {
            source: self.clone(),
            offset,
        })
    }

    fn get_bytes(&self, offset: u64, length: u64) -> io::Result<Bytes> {
        self.record((self.gate.attempt)())?;
        if length > SOURCE_QUANTUM as u64 {
            return Err(io::Error::other(
                "ORC source range exceeds its 64 KiB delivery quantum",
            ));
        }
        let end = offset
            .checked_add(length)
            .ok_or_else(|| io::Error::other("ORC source range overflows"))?;
        let bytes = self.record(self.local.read_range(offset..end))?;
        self.record((self.gate.complete)())?;
        Ok(bytes)
    }
}

pub(super) struct SourceReader {
    source: Source,
    offset: u64,
}

impl Read for SourceReader {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let remaining = self.source.len().saturating_sub(self.offset);
        let length = output
            .len()
            .min(SOURCE_QUANTUM)
            .min(usize::try_from(remaining).unwrap_or(usize::MAX));
        if length == 0 {
            return Ok(0);
        }
        let bytes = self.source.get_bytes(self.offset, length as u64)?;
        output[..length].copy_from_slice(&bytes);
        self.offset += length as u64;
        Ok(length)
    }
}

pub(super) fn failure(code: &str, message: &str) -> AdapterFailure {
    AdapterFailure::new(code, "orc-rows").with_diagnostic(OperationDiagnosticV1::public_message(
        OperationFailureStage::Execution,
        message,
    ))
}

fn window_schema(schema: &SchemaRef) -> (SchemaRef, Vec<usize>) {
    let columns = (0..schema.fields().len().min(MAX_ROWS_COLUMNS)).collect::<Vec<_>>();
    (
        Arc::new(Schema::new(
            columns
                .iter()
                .map(|&column| schema.field(column).clone())
                .collect::<Vec<_>>(),
        )),
        columns,
    )
}

pub(super) fn preview(
    source: &Source,
    binding: &OrcReadBinding,
    total: u64,
    requested_offset: u64,
    limit: u64,
    payload_bytes: u64,
) -> Result<Vec<u8>, AdapterFailure> {
    source.begin()?;
    let schema = binding.schema();
    let (window_schema, projection) = window_schema(&schema);
    let offset = requested_offset.min(total);
    let mut skip = offset;
    let mut remaining = limit.min(total - offset);
    let mut reader = binding
        .reader(source.clone(), 100, source.checkpoint())
        .map_err(|message| source.explain(failure("previewFailed", &message)))?;
    let batches = std::iter::from_fn(|| {
        while remaining != 0 {
            let batch = match reader.next() {
                Some(Ok(batch)) => batch,
                Some(Err(error)) => {
                    return Some(Err(
                        source.explain(failure("previewFailed", &error.to_string()))
                    ));
                }
                None => {
                    return Some(Err(failure(
                        "previewFailed",
                        "The ORC row reader ended before its admitted row window",
                    )));
                }
            };
            let rows = batch.num_rows() as u64;
            if skip >= rows {
                skip -= rows;
                continue;
            }
            let take = (rows - skip).min(remaining);
            let batch = batch
                .slice(skip as usize, take as usize)
                .project(&projection)
                .map_err(|_| AdapterFailure::new("privateResult", "orc-preview-columns"));
            remaining -= take;
            skip = 0;
            return Some(batch);
        }
        None
    });
    let warnings = if schema.fields().len() > MAX_ROWS_COLUMNS {
        vec![format!(
            "This window carries the first {MAX_ROWS_COLUMNS} of {} columns.",
            schema.fields().len()
        )]
    } else {
        Vec::new()
    };
    let private_result = encode_rows_frame_from_iter(
        window_schema,
        batches,
        RowsWindow {
            offset,
            limit,
            total: Some(total),
            scope: &[],
            unavailable: None,
            total_columns: schema.fields().len() as u64,
            annotations: &[],
            notes: &[],
            warnings: &warnings,
        },
        payload_bytes,
    )?;
    drop(reader);
    source.finish()?;
    Ok(private_result)
}

pub(super) fn table(
    source: Source,
    binding: OrcReadBinding,
    revision_id: String,
) -> Result<QueryTable, AdapterFailure> {
    source.begin()?;
    let bytes = binding
        .working_bytes_upper_bound()
        .map_err(|message| failure("providerBuildFailed", &message))?;
    let schema = binding.schema();
    let scan_source = source.clone();
    let scoped = blocking_source_table(
        schema,
        bytes,
        move |batch_rows, receiver_check| -> QueryResult<BlockingBatches> {
            receiver_check()?;
            scan_source.begin().map_err(|error| {
                DataFusionError::Execution(format!("{}:{}", error.code, error.subject))
            })?;
            let live = scan_source.checkpoint();
            let checkpoint: OrcReaderCheckpoint = Arc::new(move || {
                receiver_check().map_err(io::Error::other)?;
                live()
            });
            let reader = binding
                .reader(scan_source.clone(), batch_rows, checkpoint)
                .map_err(DataFusionError::Execution)?;
            Ok(Box::new(
                reader.map(|batch| batch.map_err(DataFusionError::from)),
            ))
        },
    )
    .map_err(|error| failure("providerBuildFailed", &error.to_string()))?;
    Ok(QueryTable {
        provider: scoped.table,
        metadata: Vec::new(),
        source_revision: source.local.source_revision(),
        revision_id,
        binding_profile_id: "binding.orc.v1",
        guard: Arc::new(RevisionGuard {
            source,
            drain: scoped.drain,
        }),
    })
}

struct RevisionGuard {
    source: Source,
    drain: SourceDrain,
}

impl QueryTableGuard for RevisionGuard {
    fn request_stop(&self) {
        // Stop always closes/wakes. A poisoned drain is reported by the
        // awaited final validation; error/cancel still joins the runtime.
        let _ = self.drain.request_close();
    }

    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async move {
            self.drain
                .close_and_wait()
                .await
                .map_err(|_| AdapterFailure::new("sourceDrainFailed", "orc-query"))?;
            self.source.finish()
        })
    }

    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        self.source.explain(AdapterFailure::new(code, subject))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::{Cursor, Write as _};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use datafusion::arrow::array::Int64Array;
    use datafusion::arrow::record_batch::RecordBatch;
    use datafusion::execution::context::{SessionConfig, SessionContext};
    use datafusion::execution::memory_pool::{GreedyMemoryPool, MemoryPool};
    use datafusion::execution::runtime_env::RuntimeEnvBuilder;
    use prisena_orc::OrcOpenBudget;
    use prisena_plugin_sdk::document_support::decode_rows_request;
    use prisena_plugin_sdk::tabular_frame::decode_frame;

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    struct Fixture {
        source: Source,
        binding: OrcReadBinding,
        path: PathBuf,
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    fn fixture() -> Fixture {
        fixture_with_bytes(prisena_orc::test_fixture_bytes().unwrap())
    }

    fn fixture_with_bytes(bytes: Vec<u8>) -> Fixture {
        let capture = prisena_orc::inspect_for_rows(
            &mut Cursor::new(&bytes),
            bytes.len() as u64,
            &OrcOpenBudget::default(),
            &mut || Ok(()),
        )
        .unwrap();
        let path = std::env::temp_dir().join(format!(
            "prisena-orc-rows-{}-{}.orc",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::write(&path, bytes).unwrap();
        Fixture {
            source: Source {
                local: LocalSource::for_tests(File::open(&path).unwrap(), &path),
                gate: ReadGate {
                    attempt: Arc::new(|| Ok(())),
                    complete: Arc::new(|| Ok(())),
                    live: Arc::new(|| Ok(())),
                },
                failure: Arc::new(Mutex::new(None)),
            },
            binding: capture.binding.unwrap(),
            path,
        }
    }

    fn values(batches: &[RecordBatch]) -> Vec<i64> {
        batches
            .iter()
            .flat_map(|batch| {
                batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .values()
                    .iter()
                    .copied()
            })
            .collect()
    }

    fn context(pool: Arc<dyn MemoryPool>) -> SessionContext {
        SessionContext::new_with_config_rt(
            SessionConfig::new().with_batch_size(2),
            RuntimeEnvBuilder::new()
                .with_memory_pool(pool)
                .build_arc()
                .unwrap(),
        )
    }

    #[test]
    fn preview_offsets_empty_windows_and_result_caps_use_real_rows() {
        let fixture = fixture();
        let full = preview(
            &fixture.source,
            &fixture.binding,
            4,
            0,
            100,
            2 * 1024 * 1024,
        )
        .unwrap();
        let (header, _, batches) = decode_frame(&full);
        assert_eq!(header["total"], 4);
        assert_eq!(values(&batches), [1, 2, 3, 4]);
        let middle = preview(&fixture.source, &fixture.binding, 4, 1, 2, 2 * 1024 * 1024).unwrap();
        let (header, _, batches) = decode_frame(&middle);
        assert_eq!(header["offset"], 1);
        assert_eq!(header["limit"], 2);
        assert_eq!(values(&batches), [2, 3]);
        let empty = preview(
            &fixture.source,
            &fixture.binding,
            4,
            999,
            100,
            2 * 1024 * 1024,
        )
        .unwrap();
        let (header, _, batches) = decode_frame(&empty);
        assert_eq!(header["offset"], 4);
        assert_eq!(header["retainedRows"], 0);
        assert!(values(&batches).is_empty());
        assert_eq!(
            preview(&fixture.source, &fixture.binding, 4, 0, 100, 1)
                .unwrap_err()
                .code,
            "resultTooLarge"
        );
        let cap = full.len() as u64 - 1;
        let limited = preview(&fixture.source, &fixture.binding, 4, 0, 100, cap).unwrap();
        assert!(limited.len() as u64 <= cap);
        let (header, _, _) = decode_frame(&limited);
        assert_eq!(header["byteLimited"], true);
    }

    #[test]
    fn invalid_preview_windows_fail_before_any_source_access() {
        for request in [
            br#"{"request":{},"offset":0,"limit":0}"#.as_slice(),
            br#"{"request":{},"offset":0,"limit":101}"#,
            br#"{"request":{},"offset":18446744073709551615,"limit":1}"#,
            br#"{"request":{"stripe":0},"offset":0,"limit":1}"#,
        ] {
            assert!(decode_rows_request::<crate::PreviewRequest>(request, "orc-preview").is_err());
        }
    }

    #[tokio::test]
    async fn nullable_unicode_union_and_nested_rows_cross_the_real_preview_frame_and_sql_scan() {
        use datafusion::arrow::array::{Array, StringArray};
        let fixture = fixture_with_bytes(prisena_orc::test_rich_fixture_bytes().unwrap());
        let payload = preview(&fixture.source, &fixture.binding, 3, 1, 2, 2 * 1024 * 1024).unwrap();
        let (header, schema, batches) = decode_frame(&payload);
        assert_eq!(header["totalColumns"], 5);
        assert_eq!(schema.fields().len(), 5);
        assert_eq!(values(&batches), [2, 3]);
        assert!(batches[0].column(1).is_null(0));
        assert_eq!(
            batches[1]
                .column(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap()
                .value(0),
            "猫"
        );
        let bound = table(
            fixture.source.clone(),
            fixture.binding.clone(),
            "query-revision".into(),
        )
        .unwrap();
        let context = SessionContext::new();
        context.register_table("data", bound.provider).unwrap();
        let batches = context
            .sql("SELECT SUM(id) FROM data")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(values(&batches), [6]);
        bound.guard.validate_after_execution().await.unwrap();
    }

    #[tokio::test]
    async fn finite_64_mib_query_pool_runs_exact_sql_and_fresh_self_join_scans() {
        let fixture = fixture();
        let reads = Arc::new(AtomicUsize::new(0));
        let mut source = fixture.source.clone();
        let observed = Arc::clone(&reads);
        source.gate.attempt = Arc::new(move || {
            observed.fetch_add(1, Ordering::SeqCst);
            Ok(())
        });
        assert!(fixture.binding.working_bytes_upper_bound().unwrap() < 32 * 1024 * 1024);
        let bound = table(source, fixture.binding.clone(), "query-revision".into()).unwrap();
        assert_eq!(
            bound.source_revision,
            fixture.source.local.source_revision()
        );
        let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(64 * 1024 * 1024));
        let context = context(Arc::clone(&pool));
        context
            .register_table("data", bound.provider.clone())
            .unwrap();
        let batches = context
            .sql("SELECT SUM(a.id + b.id) FROM data a JOIN data b ON a.id = b.id")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(values(&batches), [20]);
        assert!(
            reads.load(Ordering::SeqCst) >= 7,
            "each join input creates a fresh two-Stripe reader"
        );
        bound.guard.validate_after_execution().await.unwrap();
        assert_eq!(pool.reserved(), 0);
    }

    #[tokio::test]
    async fn sql_limit_drains_the_real_source_before_final_revision_validation() {
        let fixture = fixture();
        let bound = table(
            fixture.source.clone(),
            fixture.binding.clone(),
            "query-revision".into(),
        )
        .unwrap();
        let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(64 * 1024 * 1024));
        let context = context(Arc::clone(&pool));
        context
            .register_table("data", bound.provider.clone())
            .unwrap();
        let batches = context
            .sql("SELECT id FROM data LIMIT 1")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(values(&batches), [1]);
        bound.guard.validate_after_execution().await.unwrap();
        assert_eq!(pool.reserved(), 0);
        let late = context
            .sql("SELECT id FROM data")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap_err();
        assert!(late.to_string().contains("registration is closed"));
    }

    #[tokio::test]
    async fn source_change_fences_preview_query_and_its_final_guard() {
        let fixture = fixture();
        let bound = table(
            fixture.source.clone(),
            fixture.binding.clone(),
            "query-revision".into(),
        )
        .unwrap();
        let mut changed = File::options().append(true).open(&fixture.path).unwrap();
        changed.write_all(b"changed").unwrap();
        changed.sync_all().unwrap();
        assert_eq!(
            preview(&fixture.source, &fixture.binding, 4, 0, 2, 2 * 1024 * 1024)
                .unwrap_err()
                .code,
            "sourceChanged"
        );
        let context = SessionContext::new();
        context.register_table("data", bound.provider).unwrap();
        assert!(
            context
                .sql("SELECT SUM(id) FROM data")
                .await
                .unwrap()
                .collect()
                .await
                .is_err()
        );
        assert_eq!(
            bound
                .guard
                .explain_failure("queryExecutionFailed", "query")
                .code,
            "sourceChanged"
        );
        assert_eq!(
            bound
                .guard
                .validate_after_execution()
                .await
                .unwrap_err()
                .code,
            "sourceChanged"
        );
    }

    #[tokio::test]
    async fn replacing_the_path_preserves_the_opened_descriptor_and_real_query_rows() {
        let fixture = fixture();
        let replacement = fixture.path.with_extension("replacement");
        std::fs::write(&replacement, b"different object").unwrap();
        std::fs::rename(replacement, &fixture.path).unwrap();
        let bound = table(
            fixture.source.clone(),
            fixture.binding.clone(),
            "query-revision".into(),
        )
        .unwrap();
        let context = SessionContext::new();
        context.register_table("data", bound.provider).unwrap();
        let batches = context
            .sql("SELECT SUM(id) FROM data")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(values(&batches), [10]);
        bound.guard.validate_after_execution().await.unwrap();
    }

    #[tokio::test]
    async fn caller_cancellation_is_retained_as_the_query_failure_and_stops_preview() {
        let mut fixture = fixture();
        let cancelled = Arc::new(AtomicBool::new(false));
        let observed = Arc::clone(&cancelled);
        let gate: Gate = Arc::new(move || {
            if observed.load(Ordering::SeqCst) {
                Err(AdapterFailure::canceled())
            } else {
                Ok(())
            }
        });
        fixture.source.gate = ReadGate {
            attempt: Arc::clone(&gate),
            complete: Arc::clone(&gate),
            live: gate,
        };
        let bound = table(
            fixture.source.clone(),
            fixture.binding.clone(),
            "query-revision".into(),
        )
        .unwrap();
        cancelled.store(true, Ordering::SeqCst);
        let context = SessionContext::new();
        context.register_table("data", bound.provider).unwrap();
        assert!(
            context
                .sql("SELECT SUM(id) FROM data")
                .await
                .unwrap()
                .collect()
                .await
                .is_err()
        );
        assert_eq!(
            bound
                .guard
                .explain_failure("queryExecutionFailed", "query")
                .code,
            "canceled"
        );
        assert_eq!(
            bound
                .guard
                .validate_after_execution()
                .await
                .unwrap_err()
                .code,
            "canceled"
        );
        assert_eq!(
            preview(&fixture.source, &fixture.binding, 4, 0, 2, 2 * 1024 * 1024)
                .unwrap_err()
                .code,
            "canceled"
        );
    }
}
