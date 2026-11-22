//! Candidate COW/MOR Snapshot Preview over the real local LiveRead context.
//!
//! The selected helper, source/value P/W, local Some profile, output storage
//! and combined native cohort await qualification before adoption.
//! No new context/Task/runtime,
//! source reopening, private SQL executor or replacement allowance is created.
use crate::HudiAdapter;
use crate::document::{SliceRequest, SliceWindow};
use arrow_array::RecordBatch;
use datafusion::error::DataFusionError;
use datafusion::physical_plan::{ExecutionPlan, SendableRecordBatchStream, execute_stream};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, LocalExecutionResourceProfile,
    PayloadMemoryError,
};
use prisena_parquet_admission::physical::PhysicalLimits;
use prisena_plugin_sdk::adapter::{
    LocalExecutionOptions, LocalLiveReadContext, LocalLiveReadProfile, QueryTable, QueryTableGuard,
    QueryTableRequest, RetainedValueOwner,
};
use prisena_plugin_sdk::document_support::{
    MAX_ROWS_RESPONSE_BYTES, RowsWindow, decode_rows_request,
};
use prisena_plugin_sdk::nested_rows_frame_funding::{
    RowsArrayBounds, encode_staged_rows_frame_with_source_funding, rows_staging_quote,
    staged_rows_frame_quote,
};
use prisena_plugin_sdk::query_funding::{
    FundingError, QueryEncodingScope, QueryPlanningOwner, QueryWorkingOwner, WorkingLease,
};
use serde::Deserialize;
use std::future::poll_fn;
use std::sync::Arc;

pub(super) const OPERATION: &str = "hudi.preview.v1";
const LOCAL_MEMORY_BYTES: u64 = 512 * 1024 * 1024;

/// Explicit first Hudi local profile. This is a compiled source policy, not a
/// user-selected allowance or a claim to account for all global heap/engine
/// constructors. COW and MOR each derive their own original P/W composition;
/// every admission must fit the same actual pool alongside framework/output
/// overlap and pass the real Some cohort. No component maxima imply success.
pub(super) fn profile(operation: &str) -> Option<LocalLiveReadProfile> {
    if operation != OPERATION {
        return None;
    }
    Some(LocalLiveReadProfile {
        resources: LocalExecutionResourceProfile::new(LOCAL_MEMORY_BYTES, 1).ok()?,
        execution: LocalExecutionOptions {
            executor_threads: 1,
            target_partitions: 1,
            batch_size: 1024,
            enforce_batch_size_in_joins: true,
        },
    })
}

/// The whole snapshot's rows, or one COW file slice's: the recipe's selected
/// base file `slice` (S6d2).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    #[serde(default)]
    slice: Option<usize>,
}

#[track_caller]
fn refused(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiPreviewRefused", subject)
}

/// Bound work from offset as well as retained rows. This is the largest possible
/// physical population under the SAME helper rows/member and captured-member
/// ceilings, not a row count inferred from commit metadata. A narrower actual
/// source/read/work bound may still refuse before reaching this endpoint.
fn checked_window(
    offset: u64,
    limit: u64,
    job_rows: u64,
) -> Result<(usize, usize), AdapterFailure> {
    let population_ceiling = PhysicalLimits::hudi_v6_cow()
        .footer
        .max_rows
        .checked_mul(crate::cow_capture::MAX_SELECTED as u64)
        .ok_or_else(|| refused("window-arithmetic"))?;
    let end = offset
        .checked_add(limit)
        .filter(|end| *end <= population_ceiling)
        .ok_or_else(|| refused("window-end"))?;
    if limit == 0 || limit > prisena_model::document::MAX_ROWS_WINDOW || limit > job_rows {
        return Err(refused("window-limit"));
    }
    let offset = usize::try_from(offset).map_err(|_| refused("window-offset"))?;
    let limit = usize::try_from(end - offset as u64).map_err(|_| refused("window-limit"))?;
    Ok((offset, limit))
}

/// Stream/plan aliases drop before the source guard, and the separately admitted
/// schema/value hold drops last. Drop signals stop on errors and unwind; normal
/// paths additionally perform the real async drain and Required final fence.
struct Attempt {
    stream: Option<SendableRecordBatchStream>,
    plan: Option<Arc<dyn ExecutionPlan>>,
    table: QueryTable,
    _values: RetainedValueOwner,
    // A file slice's scope and annotation, paid from the same original P.
    slice: Option<SliceWindow>,
    // Pure SAME original P, after every stream/provider/schema/value alias.
    original_planning: QueryPlanningOwner,
}
impl Attempt {
    fn new(binding: crate::row_source::LocalBinding) -> Result<Self, AdapterFailure> {
        let Some(values) = binding.table.guard.retained_value_owner() else {
            binding.table.guard.request_stop();
            return Err(refused("value-owner"));
        };
        Ok(Self {
            stream: None,
            plan: None,
            table: binding.table,
            _values: values,
            slice: binding.slice,
            original_planning: binding.original_planning,
        })
    }
    fn stop_execution(&mut self) {
        self.table.guard.request_stop();
        drop(self.stream.take());
        drop(self.plan.take());
    }
    #[track_caller]
    fn engine_failure(&self, cause: DataFusionError, fallback: &'static str) -> AdapterFailure {
        preview_execution_failure(self.table.guard.as_ref(), cause, fallback)
    }
}
impl Drop for Attempt {
    fn drop(&mut self) {
        self.table.guard.request_stop();
    }
}

#[track_caller]
fn preview_execution_failure(
    guard: &dyn QueryTableGuard,
    cause: DataFusionError,
    fallback: &'static str,
) -> AdapterFailure {
    let explanation = preview_developer_detail(&cause).unwrap_or(fallback);
    // The native error must release its original owners before the guard
    // returns the owning source failure or the fixed execution refusal.
    drop(cause);
    // Prefer the original SDK, Job or native cause.
    if let Some(failure) = guard.source_failure() {
        return failure;
    }
    AdapterFailure::new("hudiPreviewExecutionFailed", "datafusion")
        .with_static_developer_detail(explanation)
}

fn preview_developer_detail(cause: &DataFusionError) -> Option<&'static str> {
    let mut current = cause;
    for _ in 0..16 {
        current = match current {
            DataFusionError::Shared(inner) => inner,
            DataFusionError::Context(_, inner) | DataFusionError::Diagnostic(_, inner) => inner,
            DataFusionError::ResourcesExhausted(_) => {
                return Some("Managed resources refused the Hudi Preview operation");
            }
            _ => return None,
        };
    }
    None
}

struct Batches<'a> {
    stream: &'a mut SendableRecordBatchStream,
    guard: &'a dyn QueryTableGuard,
    actual: &'a LocalLiveReadContext<'a>,
    context: &'a JobExecutionContext,
    done: bool,
}
impl Iterator for Batches<'_> {
    type Item = Result<RecordBatch, AdapterFailure>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let next = self.actual.runtime.block_on(async {
            tokio::select! {
                biased;
                _ = self.context.cancelled() => Some(Err(AdapterFailure::canceled())),
                next = poll_fn(|cx| self.stream.as_mut().poll_next(cx)) => {
                    next.map(|result| result.map_err(|error| {
                        preview_execution_failure(
                            self.guard,
                            error,
                            "The Hudi Preview stream failed while producing a batch",
                        )
                    }))
                },
            }
        });
        if next.is_none() || next.as_ref().is_some_and(Result::is_err) {
            self.done = true;
        }
        next
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum StagingError {
    Budget,
    Allocation,
    Capacity,
}
impl StagingError {
    fn failure(self) -> AdapterFailure {
        match self {
            Self::Budget => budget("staging-storage"),
            Self::Allocation => AdapterFailure::new("hudiPreviewAllocationFailed", "staging"),
            Self::Capacity => refused("staging-capacity"),
        }
    }
}
fn budget(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiPreviewBudgetExceeded", subject)
}
fn quote_failure(error: FundingError) -> AdapterFailure {
    match error {
        FundingError::ControlStorage => {
            AdapterFailure::new("hudiPreviewEncodingUnsupported", "bounded-nested-profile")
        }
        FundingError::Capacity | FundingError::Arithmetic => budget("encoding-quote"),
        FundingError::ResourceContext | FundingError::Accounting | FundingError::Platform => {
            refused("encoding-quote-context")
        }
    }
}
fn receiver_failure(error: PayloadMemoryError) -> AdapterFailure {
    match error {
        PayloadMemoryError::Canceled => AdapterFailure::canceled(),
        PayloadMemoryError::OperationMemoryLimit => AdapterFailure::operation_memory_limit(),
        PayloadMemoryError::Capacity => budget("result-storage"),
        PayloadMemoryError::Closed | PayloadMemoryError::Shutdown => {
            AdapterFailure::new("hudiPreviewResultUnavailable", "result-receiver")
        }
        PayloadMemoryError::Foreign | PayloadMemoryError::Invariant => {
            refused("result-receiver-identity")
        }
    }
}
fn working_scope(
    original: &QueryPlanningOwner,
    actual: &LocalLiveReadContext<'_>,
    bytes: usize,
    subject: &'static str,
) -> Result<QueryWorkingOwner, AdapterFailure> {
    let mut scope = QueryEncodingScope::bind(original, actual.task_context, bytes)
        .map_err(|_| budget(subject))?;
    scope.enter(original, actual.task_context).map_err(|error| {
        drop(error);
        budget(subject)
    })
}

/// Preview has only the native streaming source plus a LIMIT. COW's finite
/// member/row-group population bounds empty source yields; MOR emits one
/// selected original row per nonempty output. This conservative transport-work
/// bound supplies no table row count and never becomes provider statistics.
fn empty_batch_limit() -> Result<usize, AdapterFailure> {
    PhysicalLimits::hudi_v6_cow()
        .footer
        .max_row_groups
        .checked_mul(crate::cow_capture::MAX_SELECTED)
        .filter(|n| *n != 0)
        .ok_or_else(|| refused("empty-batch-bound"))
}
#[derive(Default)]
struct StageCounts {
    rows: usize,
    nonempty: usize,
    empty: usize,
}
impl StageCounts {
    fn offer(
        &mut self,
        rows: usize,
        limit: usize,
        empty_limit: usize,
    ) -> Result<bool, AdapterFailure> {
        if rows == 0 {
            self.empty = self
                .empty
                .checked_add(1)
                .ok_or_else(|| budget("empty-batch-work"))?;
            if self.empty > empty_limit {
                return Err(budget("empty-batch-work"));
            }
            return Ok(false);
        }
        let total = self
            .rows
            .checked_add(rows)
            .filter(|n| *n <= limit)
            .ok_or_else(|| refused("source-row-window"))?;
        self.nonempty = self
            .nonempty
            .checked_add(1)
            .filter(|n| *n <= limit)
            .ok_or_else(|| refused("source-batch-window"))?;
        self.rows = total;
        Ok(true)
    }
}
/// Only this Vec's backing invoice is new staging W. The moved batches'
/// original physical W is already attached to their buffers. Vec and every
/// batch/array alias deallocate BEFORE this same original storage fee refunds.
struct StagedBatches {
    batches: Vec<RecordBatch>,
    counts: StageCounts,
    _storage: WorkingLease,
}
impl StagedBatches {
    fn new(work: &QueryWorkingOwner, capacity: usize) -> Result<Self, StagingError> {
        let quote = rows_staging_quote(capacity).map_err(|_| StagingError::Capacity)?;
        let storage = work
            .reserve(quote.scratch_bytes())
            .map_err(|_| StagingError::Budget)?;
        let mut staged = Self {
            batches: Vec::new(),
            counts: StageCounts::default(),
            _storage: storage,
        };
        staged
            .batches
            .try_reserve_exact(capacity)
            .map_err(|_| StagingError::Allocation)?;
        if staged.batches.capacity() != capacity {
            return Err(StagingError::Capacity);
        }
        Ok(staged)
    }
    fn collect(
        &mut self,
        mut source: impl Iterator<Item = Result<RecordBatch, AdapterFailure>>,
        limit: usize,
        empty_limit: usize,
        mut checkpoint: impl FnMut() -> Result<(), AdapterFailure>,
    ) -> Result<(), AdapterFailure> {
        while self.counts.rows < limit {
            checkpoint()?;
            let Some(next) = source.next() else { break };
            let batch = next?;
            if self.counts.offer(batch.num_rows(), limit, empty_limit)? {
                if self.batches.len() == self.batches.capacity() {
                    return Err(refused("staging-capacity"));
                }
                // Move only. No take/slice/value reconstruction or cloning.
                self.batches.push(batch);
            }
        }
        Ok(())
    }
}

/// Called synchronously by the generated local hook on the Worker's blocking
/// caller. The borrowed actual runtime is already outside block_on here.
pub(super) fn execute(
    adapter: &HudiAdapter,
    mut job: AdapterJob,
    context: JobExecutionContext,
    actual: LocalLiveReadContext<'_>,
) -> Result<AdapterResult, AdapterFailure> {
    if job.operation_key != OPERATION {
        return Err(refused("operation"));
    }
    let (request, window) = decode_rows_request::<Request>(&job.private_request, "hudi-preview")?;
    let (offset, limit) = checked_window(window.offset, window.limit, job.result_policy.rows)?;
    let slice = request.slice.map(|ordinal| SliceRequest {
        ordinal,
        rows: limit,
    });
    context.check_cancelled()?;
    actual.with_current_default_state(|_| ()).map_err(|error| {
        refused("actual-context-origin")
            .with_static_developer_detail(crate::local_context_detail(error))
    })?;
    let session_id = job
        .session_id
        .as_deref()
        .ok_or_else(|| refused("session"))?;
    // Move the already framework-owned identifier; no pre-P native String copy.
    // Receiver/context identities were minted independently from the original
    // dispatch and never borrow this mutable callback Job's owner field.
    let window_id = job
        .owner
        .window_id
        .take()
        .ok_or_else(|| refused("owner-window"))?;
    // bind derives its private policy from THIS retained Session. No arbitrary
    // QueryLimits are supplied by Preview and no stronger Session is created.
    let local = job
        .local_execution
        .as_ref()
        .ok_or_else(|| refused("actual-local-account"))?;
    let receiver = context
        .live_read_result_receiver()
        .ok_or_else(|| refused("result-receiver"))?;
    let maximum = receiver
        .frozen_bounds()
        .payload_bytes
        .min(MAX_ROWS_RESPONSE_BYTES);
    if maximum != job.result_policy.payload_bytes.min(MAX_ROWS_RESPONSE_BYTES) {
        return Err(refused("frozen-result-bounds"));
    }
    let capacity = usize::try_from(maximum).map_err(|_| refused("result-capacity"))?;
    let result_quote = receiver
        .encoded_bytes_quote(capacity)
        .map_err(receiver_failure)?;
    let result_permit = receiver.reserve(result_quote).map_err(receiver_failure)?;
    let mut writer = receiver
        .writer(&context, result_permit, capacity)
        .map_err(|error| receiver_failure(error.error()))?;
    let binding = crate::row_source::bind_local(
        adapter,
        session_id,
        QueryTableRequest {
            window_id,
            source: job.source.take(),
            credential: job.credential.take(),
            context: context.clone(),
            query_job: None,
            task_context: actual.task_context,
            query_runtime: actual.runtime,
        },
        local,
        slice,
    )?;
    let mut attempt = Attempt::new(binding)?;
    let frame = (|| -> Result<(), AdapterFailure> {
        let dataframe = actual
            .session
            .read_table(Arc::clone(&attempt.table.provider))
            .and_then(|dataframe| dataframe.limit(offset, Some(limit)))
            .map_err(|error| {
                attempt.engine_failure(error, "The Hudi Preview frame could not be prepared")
            })?;
        let (snapshot, logical) = dataframe.into_parts();
        // Authenticate the ordinary owning read_table Snapshot before immutable
        // planning. Do not swap planners/rules/maps or reconstruct its context.
        actual
            .validate_snapshot_origin(&snapshot)
            .map_err(|error| {
                refused("snapshot-origin")
                    .with_static_developer_detail(crate::local_context_detail(error))
            })?;
        let plan = actual.runtime.block_on(async {
            tokio::select! {
                biased;
                _ = context.cancelled() => Err(AdapterFailure::canceled()),
                planned = snapshot.create_physical_plan(&logical) => {
                    planned.map_err(|error| {
                        attempt.engine_failure(error, "DataFusion could not plan Hudi Preview")
                    })
                },
            }
        })?;
        attempt.plan = Some(plan);
        // execute_stream uses the original borrowed Task Arc supplied by Worker;
        // DataFrame::collect/task_ctx would construct a different executing Arc.
        let plan = Arc::clone(attempt.plan.as_ref().ok_or_else(|| refused("plan"))?);
        // The source's execute path spawns onto Handle::current. This callback
        // runs outside block_on, so enter the SAME actual runtime for dispatch.
        attempt.stream = Some(
            actual
                .runtime
                .block_on(async { execute_stream(plan, Arc::clone(actual.task_context)) })
                .map_err(|error| {
                    attempt.engine_failure(error, "The Hudi Preview batch stream could not start")
                })?,
        );
        let stream = attempt.stream.as_mut().ok_or_else(|| refused("stream"))?;
        let schema = stream.schema();
        let columns = schema.fields().len() as u64;
        // A slice's rows state the slice and their base file; the whole
        // snapshot's state neither, since the engine's plan keeps no row's
        // member.
        let (scope, annotations) = match &attempt.slice {
            Some(slice) => (&slice.scope[..], &slice.annotations[..]),
            None => (&[][..], &[][..]),
        };
        let rows_window = RowsWindow {
            offset: window.offset,
            limit: window.limit,
            total: None,
            scope,
            unavailable: None,
            total_columns: columns,
            annotations,
            notes: &[],
            warnings: &[],
        };
        let staging_quote = rows_staging_quote(limit).map_err(quote_failure)?;
        let staging_work = working_scope(
            &attempt.original_planning,
            &actual,
            staging_quote.working_bytes(),
            "staging-working",
        )?;
        let mut staged = StagedBatches::new(&staging_work, limit).map_err(StagingError::failure)?;
        staged.collect(
            Batches {
                stream,
                guard: attempt.table.guard.as_ref(),
                actual: &actual,
                context: &context,
                done: false,
            },
            limit,
            empty_batch_limit()?,
            || context.check_cancelled(),
        )?;
        // The staged values already have source W. This next quote is a PURE
        // borrowed bounded walk; it performs no to_data/array construction.
        // It prices actual spans, not fixed32MiB times every IPC message.
        let bounds = RowsArrayBounds::default();
        let quote = staged_rows_frame_quote(&schema, &staged.batches, &rows_window, bounds)
            .map_err(quote_failure)?;
        let encoding_work = working_scope(
            &attempt.original_planning,
            &actual,
            quote.working_bytes(),
            "encoding-working",
        )?;
        // Schema P remains in Attempt. Input buffers keep physical W; this
        // separate encoder W prepays all NEW retainer/header/IPC scratch.
        // Final bytes are independently paid by the receiver's fixed writer.
        encode_staged_rows_frame_with_source_funding(
            &encoding_work,
            schema,
            &staged.batches,
            rows_window,
            bounds,
            maximum,
            &mut writer,
        )
    })();
    // This executes on BOTH frame success and ordinary error/cancel. First drop
    // every execution alias, then await producer/activity cleanup and Required
    // verification on the same runtime. Keep source and value grants alive.
    let frame = frame.map_err(|original| {
        if let Some(error) = writer.failure() {
            receiver_failure(error)
        } else {
            original
        }
    });
    attempt.stop_execution();
    let final_result = actual
        .runtime
        .block_on(attempt.table.guard.validate_after_execution());
    let result = match frame {
        Err(original) => {
            drop(final_result);
            Err(original)
        }
        Ok(()) => final_result,
    };
    drop(attempt);
    result?;
    context.admit_read_completion()?;
    let payload = writer
        .mint(&context)
        .map_err(|error| receiver_failure(error.error()))?;
    // Only independently paid result bytes escape. Worker then drops its
    // actual Task/Session, joins runtime, and checks original local account-zero.
    Ok(AdapterResult {
        private_result: payload,
        published_session_id: None,
        query_run: None,
        generation_result: None,
    })
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod tests;
