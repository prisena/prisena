//! Normal compiled Preview candidate: same captured Session, actual central
//! LocalLiveRead Task/Plan, original source P/W and separate pure result ledger.
//! This source has not been compiled/qualified and is not native acceptance.
use std::sync::Arc;

use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, PayloadMemoryError,
};
use prisena_plugin_sdk::adapter::{LocalLiveReadContext, QueryTableGuard};
use prisena_plugin_sdk::document_support::{
    MAX_ROWS_RESPONSE_BYTES, RowsWindow, decode_rows_request,
};
use prisena_plugin_sdk::query_funding::{FundingError, QueryEncodingScope, QueryPlanningOwner};
use prisena_plugin_sdk::rows_frame_funding::{
    encode_rows_frame_with_source_funding, flat_rows_frame_quote,
};
use serde::Deserialize;

use crate::ordinary_rows::{Policy, binding_failure, funding_detail, pool_admission_detail};
use crate::row_runtime::{
    bootstrap::PaidProvider, query_execution::CheckedQuery, ranges::QuerySource,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {}
struct Stop(Arc<dyn QueryTableGuard>);
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.request_stop();
    }
}
fn memory(error: PayloadMemoryError) -> AdapterFailure {
    match error {
        PayloadMemoryError::Canceled => AdapterFailure::canceled(),
        PayloadMemoryError::OperationMemoryLimit => AdapterFailure::operation_memory_limit(),
        PayloadMemoryError::Capacity => AdapterFailure::new("resultTooLarge", "iceberg-preview"),
        PayloadMemoryError::Closed | PayloadMemoryError::Shutdown => {
            AdapterFailure::new("operationUnavailable", "iceberg-preview")
        }
        PayloadMemoryError::Foreign | PayloadMemoryError::Invariant => {
            AdapterFailure::new("adapterState", "iceberg-preview")
        }
    }
}
fn frame_window(offset: u64, limit: u64, columns: usize) -> RowsWindow<'static> {
    RowsWindow {
        offset,
        limit,
        // The physical plan has a fetch prefix. Exhausting it does not prove
        // complete table population; Manifest counts remain declarations.
        total: None,
        scope: &[],
        unavailable: None,
        total_columns: columns as u64,
        annotations: &[],
        notes: &[],
        warnings: &[],
    }
}
/// No precollection: offset skips are zero-copy Drops, boundary slice happens
/// only when the funded encoder invokes this iterator, AFTER its real W lease.
/// Native output buffers keep their original processing/source leases.
struct Window<N> {
    next: N,
    skip: u64,
    remaining: usize,
    stopped: bool,
}
impl<N> Iterator for Window<N>
where
    N: FnMut() -> Option<datafusion::error::Result<datafusion::arrow::record_batch::RecordBatch>>,
{
    type Item = Result<datafusion::arrow::record_batch::RecordBatch, AdapterFailure>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.stopped || self.remaining == 0 {
            return None;
        }
        loop {
            let next = (self.next)();
            let batch = match next {
                Some(Ok(batch)) => batch,
                Some(Err(error)) => {
                    self.stopped = true;
                    return Some(Err(binding_failure(&error)));
                }
                None => {
                    self.stopped = true;
                    return None;
                }
            };
            if batch.num_rows() as u64 <= self.skip {
                self.skip -= batch.num_rows() as u64;
                continue;
            }
            let start = match usize::try_from(self.skip) {
                Ok(start) => start,
                Err(_) => {
                    self.stopped = true;
                    return Some(Err(AdapterFailure::new("invalidWindow", "iceberg-preview")));
                }
            };
            self.skip = 0;
            let rows = self.remaining.min(batch.num_rows() - start);
            self.remaining -= rows;
            return Some(Ok(if start == 0 && rows == batch.num_rows() {
                batch
            } else {
                batch.slice(start, rows)
            }));
        }
    }
}
fn first(guard: &dyn QueryTableGuard, original: AdapterFailure) -> AdapterFailure {
    guard
        .source_failure()
        .filter(|failure| failure.code != original.code || failure.subject != original.subject)
        .unwrap_or(original)
}
/// Called only by the generated adapter's actual compiled local entrance.
/// Failure always stops the original Query; success requires the same guard's
/// one-use final Required/drain future before minting source-free output.
pub(crate) fn execute(
    adapter: &crate::IcebergAdapter,
    job: AdapterJob,
    context: JobExecutionContext,
    actual: LocalLiveReadContext<'_>,
) -> Result<AdapterResult, AdapterFailure> {
    let (_, request) = decode_rows_request::<Request>(&job.private_request, "iceberg-preview")?;
    let session_id = job
        .session_id
        .as_deref()
        .ok_or_else(|| AdapterFailure::new("missingSession", "iceberg-preview"))?;
    let session = crate::ordinary_rows::row_session(
        adapter,
        session_id,
        job.owner.window_id.as_deref(),
        "iceberg-preview",
    )?;
    context.authorize_read_attempt()?;
    let delegated = job
        .source
        .as_ref()
        .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "iceberg-preview"))?;
    session.source().bind_current_source(delegated)?;
    let planning = QueryPlanningOwner::admit(actual.task_context, Policy::LOCAL_V1.planning)
        .map_err(|error| {
            let detail = pool_admission_detail(error);
            AdapterFailure::new("queryMemoryExhausted", "iceberg-preview-planning")
                .with_static_developer_detail(detail)
        })?;
    let source = QuerySource::new(
        session,
        &actual,
        actual.task_context,
        &job,
        context.clone(),
        planning.clone(),
        Policy::LOCAL_V1.reads,
    )
    .map_err(|error| binding_failure(&error))?;
    // Failure before CheckedQuery's guard exists must still stop this source.
    let mut attempt = crate::ordinary_rows::Attempt::new(source.clone());
    let paid = PaidProvider::new(&source, &actual).map_err(|error| binding_failure(&error))?;
    let query = CheckedQuery::new(&source, paid, actual.task_context, Policy::LOCAL_V1.working)
        .map_err(|error| binding_failure(&error))?;
    let provider = query.provider();
    let guard = Stop(query.into_guard());
    attempt.transfer();
    let outcome = (|| {
        let schema = provider.schema();
        let window = frame_window(request.offset, request.limit, schema.fields().len());
        let quote = flat_rows_frame_quote(&schema, &window).map_err(|error| {
            let detail = match error {
                FundingError::ControlStorage => {
                    "The Iceberg Preview schema or window is outside the supported encoding profile"
                }
                _ => funding_detail(error),
            };
            AdapterFailure::new("unsupported", "iceberg-preview-encoding-profile")
                .with_static_developer_detail(detail)
        })?;
        let mut encoding_scope =
            QueryEncodingScope::bind(&planning, actual.task_context, quote.working_bytes())
                .map_err(|error| {
                    AdapterFailure::new("queryMemoryExhausted", "iceberg-preview-encoding")
                        .with_static_developer_detail(funding_detail(error))
                })?;
        let work = encoding_scope
            .enter(&planning, actual.task_context)
            .map_err(|error| {
                let detail = pool_admission_detail(error);
                AdapterFailure::new("queryMemoryExhausted", "iceberg-preview-encoding")
                    .with_static_developer_detail(detail)
            })?;
        let fetch = request
            .offset
            .checked_add(request.limit)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| AdapterFailure::new("invalidWindow", "iceberg-preview"))?;
        // Actual source-paid scan constructor and ONE original DataSourceExec
        // PlanArc. No read_table Session clone/hidden plan or alternate runtime.
        let plan = actual
            .with_current_default_state(|state| {
                actual
                    .runtime
                    .block_on(provider.scan(state, None, &[], Some(fetch)))
            })
            .map_err(|error| {
                AdapterFailure::new("queryContextInvalid", "iceberg-preview")
                    .with_static_developer_detail(crate::local_context_detail(error))
            })?
            .map_err(|error| binding_failure(&error))?;
        let mut stream = plan
            .execute(0, actual.task_context.clone())
            .map_err(|error| binding_failure(&error))?;
        let batches = Window {
            next: || {
                actual
                    .runtime
                    .block_on(std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)))
            },
            skip: request.offset,
            remaining: usize::try_from(request.limit)
                .map_err(|_| AdapterFailure::new("invalidWindow", "iceberg-preview"))?,
            stopped: false,
        };
        let receiver = context
            .live_read_result_receiver()
            .ok_or_else(|| AdapterFailure::new("resultReceiverUnavailable", "iceberg-preview"))?;
        let capacity = usize::try_from(
            receiver
                .frozen_bounds()
                .payload_bytes
                .min(MAX_ROWS_RESPONSE_BYTES),
        )
        .map_err(|_| AdapterFailure::new("resultTooLarge", "iceberg-preview"))?;
        let price = receiver.encoded_bytes_quote(capacity).map_err(memory)?;
        let permit = receiver.reserve(price).map_err(memory)?;
        let mut writer = receiver
            .writer(&context, permit, capacity)
            .map_err(|error| memory(error.error()))?;
        let encoded = encode_rows_frame_with_source_funding(
            &work,
            schema,
            batches,
            window,
            capacity as u64,
            &mut writer,
        );
        if let Some(error) = writer.failure() {
            return Err(memory(error));
        }
        encoded?;
        // The iterator/stream and all Arrow/encoder scratch have dropped here.
        // Retain exactly the executed PlanArc until its source is stopped, then
        // remove its provider/working controls before actual runtime account-zero.
        drop(stream);
        drop(plan);
        drop(work);
        drop(encoding_scope);
        Ok(writer)
    })();
    guard.0.request_stop();
    let final_check = actual.runtime.block_on(guard.0.validate_after_execution());
    let writer = match outcome {
        Err(error) => return Err(first(guard.0.as_ref(), error)),
        Ok(writer) => {
            final_check.map_err(|error| first(guard.0.as_ref(), error))?;
            writer
        }
    };
    drop(provider);
    drop(guard);
    drop(attempt);
    drop(source);
    drop(planning);
    let payload = writer
        .mint(&context)
        .map_err(|error| memory(error.error()))?;
    Ok(AdapterResult {
        private_result: payload,
        published_session_id: None,
        query_run: None,
        generation_result: None,
    })
}
