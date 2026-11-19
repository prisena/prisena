//! Fresh checked Avro scans supplied to the shared Query runtime.

use std::sync::{Arc, Mutex};

use datafusion::arrow::datatypes::{DataType, SchemaRef};
use datafusion::error::{DataFusionError, Result as EngineResult};
use prisena_avro::AvroReadBudget;
use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext};
use prisena_plugin_sdk::adapter::{GuardFuture, QueryTable, QueryTableGuard, QueryTableRequest};
use prisena_plugin_sdk::blocking_source::{
    BlockingBatches, ScanCheckpoint, SourceDrain, blocking_source_table,
};
use prisena_plugin_sdk::plugin_support::query_revision;

use super::{AvroAdapter, AvroSession, format_failure, read_checkpoint};

#[derive(Default)]
struct Failures(Mutex<Option<AdapterFailure>>);
impl Failures {
    fn remember(&self, failure: AdapterFailure) -> DataFusionError {
        let mut value = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if value.is_none() {
            *value = Some(failure.clone());
        }
        DataFusionError::Execution(format!("{}:{}", failure.code, failure.subject))
    }
}

struct RevisionGuard {
    session: Arc<AvroSession>,
    context: JobExecutionContext,
    failures: Arc<Failures>,
    drain: SourceDrain,
}
impl QueryTableGuard for RevisionGuard {
    fn developer_detail_storage(&self) -> prisena_format_worker_runtime::DeveloperDetailStorage {
        prisena_format_worker_runtime::DeveloperDetailStorage::Owned
    }

    fn request_stop(&self) {
        // Stop always closes/wakes. A poisoned drain is reported by the
        // awaited final validation; error/cancel still joins the runtime.
        let _ = self.drain.request_close();
    }

    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async move {
            // A SQL limit can finish its consumer before the blocking decoder
            // unwinds. Validate only once every source-owning iterator dropped.
            self.drain
                .close_and_wait()
                .await
                .map_err(|_| AdapterFailure::new("queryDrainFailed", "avro"))?;
            self.context.admit_read_completion()?;
            self.session.source.ensure_unchanged()
        })
    }
    fn source_failure(&self) -> Option<AdapterFailure> {
        self.session
            .source
            .ensure_unchanged()
            .err()
            .or_else(|| self.context.authorize_read_attempt().err())
            .or_else(|| {
                self.failures
                    .0
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .clone()
            })
    }
}

struct ScanHold<I> {
    inner: I,
    session: Arc<AvroSession>,
    context: JobExecutionContext,
    failures: Arc<Failures>,
    check: ScanCheckpoint,
    finished: bool,
}
impl<
    I: Iterator<
        Item = Result<
            datafusion::arrow::record_batch::RecordBatch,
            datafusion::arrow::error::ArrowError,
        >,
    >,
> Iterator for ScanHold<I>
{
    type Item = EngineResult<datafusion::arrow::record_batch::RecordBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        if let Err(error) = (self.check)() {
            self.finished = true;
            return Some(Err(error));
        }
        if let Err(failure) = self
            .context
            .authorize_read_attempt()
            .and_then(|_| self.session.source.ensure_unchanged())
        {
            self.finished = true;
            return Some(Err(self.failures.remember(failure)));
        }
        match self.inner.next() {
            Some(Ok(batch)) => Some(Ok(batch)),
            Some(Err(error)) => {
                self.finished = true;
                let failure = self
                    .session
                    .source
                    .ensure_unchanged()
                    .err()
                    .or_else(|| self.context.authorize_read_attempt().err())
                    .unwrap_or_else(|| format_failure(&error.to_string(), "query-source"));
                Some(Err(self.failures.remember(failure)))
            }
            None => {
                self.finished = true;
                match self.session.source.ensure_unchanged() {
                    Ok(()) => None,
                    Err(failure) => Some(Err(self.failures.remember(failure))),
                }
            }
        }
    }
}

fn field_shape(field: &datafusion::arrow::datatypes::Field) -> (usize, bool, u64) {
    let (nodes, collections, fixed) = shape(field.data_type());
    (nodes + usize::from(field.is_nullable()), collections, fixed)
}

fn shape(data_type: &DataType) -> (usize, bool, u64) {
    match data_type {
        DataType::Struct(fields) => fields.iter().fold((1, false, 0), |(n, c, p), field| {
            let (a, b, d) = field_shape(field);
            (n + a, c || b, p.saturating_add(d))
        }),
        DataType::List(field)
        | DataType::LargeList(field)
        | DataType::ListView(field)
        | DataType::LargeListView(field)
        | DataType::FixedSizeList(field, _)
        | DataType::Map(field, _) => {
            let (n, _, p) = field_shape(field);
            (n + 1, true, p)
        }
        DataType::Union(fields, _) => fields.iter().fold((1, false, 0), |(n, c, p), (_, field)| {
            let (a, b, d) = field_shape(field);
            (n + a, c || b, p.saturating_add(d))
        }),
        DataType::Dictionary(key, value) => {
            let (n, c, p) = shape(value);
            let (k, b, d) = shape(key);
            (n + k + 1, c || b, p.saturating_add(d))
        }
        DataType::FixedSizeBinary(size) => (1, false, (*size).max(0) as u64),
        _ => (1, false, 0),
    }
}

/// Admit base builders/metadata, codec workspace, stored/decoded block buffers,
/// and four accounted batch allowances (queued/in-progress capacity growth).
pub(super) fn scan_budget(
    session: &AvroSession,
    schema: &SchemaRef,
    batch_size: usize,
) -> (AvroReadBudget, usize) {
    let mut budget = AvroReadBudget {
        batch_size: batch_size.clamp(1, 1024),
        ..Default::default()
    };
    let (nodes, collections, fixed) =
        schema
            .fields()
            .iter()
            .fold((1usize, false, 0u64), |(n, c, p), f| {
                let (a, b, d) = field_shape(f);
                (n + a, c || b, p.saturating_add(d))
            });
    let stored = session
        .inspection
        .blocks
        .iter()
        .map(|b| b.stored_bytes)
        .max()
        .unwrap_or(0);
    let rows = session.inspection.total_rows.min(budget.batch_size as u64);
    let block_rows = session
        .inspection
        .blocks
        .iter()
        .map(|b| b.record_count)
        .max()
        .unwrap_or(0);
    let total_stored = session
        .inspection
        .blocks
        .iter()
        .map(|b| b.stored_bytes)
        .sum::<u64>()
        .min(budget.max_source_bytes);
    if !collections && session.inspection.compression == "null" {
        budget.max_batch_bytes = ((nodes as u64)
            .saturating_mul(rows)
            .saturating_mul(64)
            .saturating_add(total_stored)
            .saturating_add(fixed.saturating_mul(rows)))
        .clamp(1, budget.max_batch_bytes as u64) as usize;
    }
    let decoded = if session.inspection.compression == "null" && !collections {
        stored
            .saturating_add(fixed.saturating_mul(block_rows))
            .min(budget.max_decoded_block_bytes as u64)
    } else {
        budget.max_decoded_block_bytes as u64
    };
    let codec = match session.inspection.compression.as_str() {
        "xz" => 64 * 1024 * 1024,
        "zstandard" => 8 * 1024 * 1024,
        "bzip2" => 8 * 1024 * 1024,
        "deflate" => 64 * 1024,
        _ => 0,
    };
    let schema_bytes = schema
        .fields()
        .iter()
        .map(|f| f.size() as u64)
        .sum::<u64>()
        .saturating_mul(16)
        .saturating_add((nodes as u64).saturating_mul(32 * 1024));
    let working = stored
        .saturating_add(decoded)
        .saturating_add(codec)
        .saturating_add(schema_bytes)
        .saturating_add(session.inspection.header_bytes.saturating_mul(3))
        .saturating_add((budget.max_batch_bytes as u64).saturating_mul(4));
    (budget, usize::try_from(working).unwrap_or(usize::MAX))
}

pub(super) fn bind(
    adapter: &AvroAdapter,
    id: &str,
    request: QueryTableRequest<'_>,
) -> Result<QueryTable, AdapterFailure> {
    let session = adapter.bound_session(id, Some(&request.window_id), request.source.as_ref())?;
    let schema = session.schema()?;
    request.context.authorize_read_attempt()?;
    let failures = Arc::new(Failures::default());
    let (_, working) = scan_budget(&session, &schema, 1024);
    let provider = {
        let (session, failures, schema, context) = (
            Arc::clone(&session),
            Arc::clone(&failures),
            Arc::clone(&schema),
            request.context.clone(),
        );
        blocking_source_table(
            schema.clone(),
            working,
            move |batch_size, receiver_check| -> EngineResult<BlockingBatches> {
                receiver_check()?;
                context
                    .authorize_read_attempt()
                    .and_then(|_| session.source.ensure_unchanged())
                    .map_err(|failure| failures.remember(failure))?;
                let (budget, _) = scan_budget(&session, &schema, batch_size);
                let decode_check = Arc::clone(&receiver_check);
                let control = context.clone();
                let reader = prisena_avro::read_batches(
                    session.source.reader(),
                    &session.inspection,
                    budget,
                    None,
                    move || {
                        decode_check().map_err(|_| "avro-consumer-closed".to_owned())?;
                        read_checkpoint(&control)
                    },
                )
                .map_err(|message| {
                    failures.remember(
                        session
                            .source
                            .ensure_unchanged()
                            .err()
                            .or_else(|| context.authorize_read_attempt().err())
                            .unwrap_or_else(|| format_failure(&message, "query-source")),
                    )
                })?;
                Ok(Box::new(ScanHold {
                    inner: reader,
                    session: Arc::clone(&session),
                    context: context.clone(),
                    failures: Arc::clone(&failures),
                    check: receiver_check,
                    finished: false,
                }))
            },
        )
        .map_err(|_| AdapterFailure::new("queryProviderFailed", "avro"))?
    };
    let revision = session.source.source_revision();
    Ok(QueryTable {
        provider: provider.table,
        metadata: Vec::new(),
        source_revision: revision.clone(),
        revision_id: query_revision(&revision),
        binding_profile_id: "target.avro.session.v1",
        guard: Arc::new(RevisionGuard {
            session,
            context: request.context,
            failures,
            drain: provider.drain,
        }),
    })
}
