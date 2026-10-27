//! Ordinary Preview wiring CANDIDATE, UNCOMPILED/UNRUN. Append and ordinary PK
//! reuse the one Query source/worker; full consumer qualification is pending.
//! FULL source EOF precedes encoding of only the collected window. Final bytes
//! use the actual receiver ledger, never source P/W or a returned naked Vec.

use std::alloc::Layout;
use std::future::poll_fn;
use std::mem::size_of;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, OnceLock};

use datafusion::arrow::array::{
    ArrayRef, BooleanArray, Int32Array, Int64Array, RecordBatch, StringArray,
};
use datafusion::arrow::datatypes::{DataType, SchemaRef};
use datafusion::error::DataFusionError;
use datafusion::execution::TaskContext;
use datafusion::physical_plan::SendableRecordBatchStream;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterLocalSourceForm, AdapterResult, JobExecutionContext,
    LiveReadResultWriter, LocalExecutionResourceProfile, PayloadMemoryError,
};
use prisena_model::document::MAX_ROWS_WINDOW;
use prisena_plugin_paimon_wire::PaimonPreviewRequest;
use prisena_plugin_sdk::adapter::{
    LocalLiveReadContext, QueryTableGuard, QueryTableRequest, RetainedValueOwner,
};
use prisena_plugin_sdk::document_support::{
    MAX_ROWS_RESPONSE_BYTES, ROWS_CELL_CHARACTERS, RowsWindow, decode_rows_request,
};
use prisena_plugin_sdk::query_funding::{
    FundingError, PlanningLease, QueryEncodingScope, QueryPlanningOwner, QueryWorkingOwner,
};
use prisena_plugin_sdk::rows_frame_funding::{
    FlatRowsFrameQuote, MAX_FLAT_ROWS, MAX_FLAT_ROWS_COLUMNS,
    encode_rows_frame_with_source_funding, flat_rows_frame_quote,
};

use super::{PaimonAdapter, append_read};

const COLUMNS: usize = 16; // Fixed Paimon profile; Query/SDK upgrades grant no widening.
const ROWS: usize = 100;
const NAME_BYTES: usize = 255;
const BATCH_ROWS: usize = 256;
const JOB_ROW_WARNING: &str = "The frozen Job row ceiling limits this window.";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Error {
    Platform,
    Arithmetic,
    Window,
    Schema,
    BatchSchema,
    Allocation,
    Funding(FundingError),
    ValueOwner,
}
impl Error {
    fn adapter(self) -> AdapterFailure {
        AdapterFailure::new(
            match self {
                Self::Funding(_) => "queryMemoryExhausted",
                Self::Window => "invalidRowsWindow",
                Self::Schema => "unsupported",
                Self::BatchSchema => "paimonPhysicalSchemaMismatch",
                Self::ValueOwner => "paimonPreviewValueOwner",
                _ => "paimonPreviewBudget",
            },
            "paimon-preview",
        )
    }
}
fn add(a: usize, b: usize) -> Result<usize, Error> {
    a.checked_add(b).ok_or(Error::Arithmetic)
}
fn mul(a: usize, b: usize) -> Result<usize, Error> {
    a.checked_mul(b).ok_or(Error::Arithmetic)
}
fn arc_bytes<T>() -> Result<usize, Error> {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| Error::Arithmetic)
}
fn sum(terms: &[usize]) -> Result<usize, Error> {
    terms.iter().try_fold(0, |total, &bytes| add(total, bytes))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Window {
    offset: u64,
    limit: u64,
    keep: usize,
    end: u64,
}
impl Window {
    pub(super) fn new(offset: u64, limit: u64, job_rows: u64) -> Result<Self, Error> {
        if limit == 0 || limit > ROWS as u64 {
            return Err(Error::Window);
        }
        offset.checked_add(limit).ok_or(Error::Window)?;
        let keep = limit.min(job_rows) as usize;
        Ok(Self {
            offset,
            limit,
            keep,
            end: offset + keep as u64,
        })
    }
}

/// Only native collector slice/Vec/control requests. Shared retainer/truncation,
/// IPC/header/error scratch is quoted once by SDK from the actual schema/window
/// and paid by a separate same-P/actual-Task encoding W. Durable bytes are not P.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct CollectorQuote {
    pub slice_containers: usize,
    pub controls: usize,
}
impl CollectorQuote {
    pub(super) fn maximum() -> Result<Self, Error> {
        if !cfg!(all(target_os = "macos", target_pointer_width = "64"))
            || COLUMNS > MAX_FLAT_ROWS_COLUMNS
            || ROWS > MAX_FLAT_ROWS
            || ROWS as u64 > MAX_ROWS_WINDOW
        {
            return Err(Error::Platform);
        }
        let array_arc = [
            arc_bytes::<BooleanArray>()?,
            arc_bytes::<Int32Array>()?,
            arc_bytes::<Int64Array>()?,
            arc_bytes::<StringArray>()?,
        ]
        .into_iter()
        .max()
        .ok_or(Error::Arithmetic)?;
        let slice_containers = mul(
            ROWS,
            sum(&[
                size_of::<RecordBatch>(),
                mul(COLUMNS, size_of::<ArrayRef>())?,
                mul(COLUMNS, array_arc)?,
            ])?,
        )?;
        let controls = sum(&[
            arc_bytes::<Payment>()?,
            size_of::<Collector>(),
            size_of::<Completed>(),
            size_of::<Preparation>(),
            2 * size_of::<AdapterFailure>(),
            2 * ("paimonPreviewSchemaUnsupported".len() + "paimon-preview".len()),
            JOB_ROW_WARNING.len(),
        ])?;
        Ok(Self {
            slice_containers,
            controls,
        })
    }
    pub(super) fn total(self) -> Result<usize, Error> {
        add(self.slice_containers, self.controls)
    }
}

/// Original funded value-only hold. Framework unwind escrow may retain this
/// same paid allocation after callback return, until its existing outcome close
/// before the actual local zero seal. It never enters the durable payload.
pub(super) struct Payment {
    values: OnceLock<RetainedValueOwner>,
    warning: String,
    _storage: PlanningLease,
}
impl Payment {
    pub(super) fn prepare(
        planning: &QueryPlanningOwner,
        quote: CollectorQuote,
        install: impl FnOnce(Arc<Self>) -> Result<(), Error>,
    ) -> Result<Arc<Self>, Error> {
        let storage = planning.reserve(quote.total()?).map_err(Error::Funding)?;
        let mut warning = String::new();
        warning
            .try_reserve_exact(JOB_ROW_WARNING.len())
            .map_err(|_| Error::Allocation)?;
        if warning.capacity() != JOB_ROW_WARNING.len() {
            return Err(Error::Allocation);
        }
        warning.push_str(JOB_ROW_WARNING);
        let payment = Arc::new(Self {
            values: OnceLock::new(),
            warning,
            _storage: storage,
        });
        install(Arc::clone(&payment))?;
        Ok(payment)
    }
    fn values(&self, owner: RetainedValueOwner) -> Result<(), Error> {
        self.values.set(owner).map_err(|_| Error::ValueOwner)
    }
}
struct PendingEncoding {
    scope: QueryEncodingScope,
    working_bytes: usize,
}
struct Preparation {
    payment: Arc<Payment>,
    planning: QueryPlanningOwner,
}
pub(super) struct Collector {
    batches: Vec<RecordBatch>,
    schema: SchemaRef,
    total: u64,
    window: Window,
    payment: Arc<Payment>,
}
pub(super) struct Completed {
    batches: Vec<RecordBatch>,
    schema: SchemaRef,
    total: u64,
    window: Window,
    payment: Arc<Payment>,
}
/// Source-free projection of genuine retained row admission. Query hints are
/// presentation only and cannot authorize a Rows action. Native Arrow schema
/// is checked again after the funded bind, before the collector allocates.
pub(super) fn availability(
    rows: &super::append_sources::RowAdmission,
    inspection: &super::input::Inspection,
) -> Result<(), &'static str> {
    let bindings = rows
        .bindings()
        .ok_or("This table profile has no admitted row source.")?;
    // Match the existing physical-helper bind refusal even for genuine
    // schema-only None: a row recipe alone does not admit an empty physical
    // projection. Keep metadata available without advertising an unusable action.
    if inspection.schema().partition_keys.len() == bindings.columns.len() {
        return Err("Preview requires at least one non-partition physical column.");
    }
    if bindings.columns.is_empty() || bindings.columns.len() > COLUMNS {
        return Err("Preview supports 1 to 16 columns; the complete schema is not truncated.");
    }
    for column in &bindings.columns {
        let field = inspection
            .schema()
            .fields
            .get(column.field_index)
            .ok_or("The admitted column binding does not match the selected schema.")?;
        if !admitted_name(&field.name) {
            return Err(
                "Preview requires nonempty column names of at most 255 bytes without control characters.",
            );
        }
        // ScalarKind is closed to Boolean/Int/BigInt/String. The independently
        // audited RowAdmission binds those exact kinds to the selected Schema.
        match column.kind {
            prisena_paimon::append::ScalarKind::Boolean
            | prisena_paimon::append::ScalarKind::Int
            | prisena_paimon::append::ScalarKind::BigInt
            | prisena_paimon::append::ScalarKind::String => {}
        }
    }
    Ok(())
}
fn admitted_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= NAME_BYTES && !name.chars().any(char::is_control)
}
fn validate_schema(schema: &SchemaRef) -> Result<(), Error> {
    if schema.fields().is_empty()
        || schema.fields().len() > COLUMNS
        || !schema.metadata().is_empty()
        || schema.fields().iter().any(|field| {
            !admitted_name(field.name())
                || !field.metadata().is_empty()
                || !matches!(
                    field.data_type(),
                    DataType::Boolean | DataType::Int32 | DataType::Int64 | DataType::Utf8
                )
        })
    {
        return Err(Error::Schema);
    }
    Ok(())
}
impl Collector {
    pub(super) fn new(
        schema: SchemaRef,
        window: Window,
        payment: Arc<Payment>,
        values: RetainedValueOwner,
    ) -> Result<Self, Error> {
        validate_schema(&schema)?;
        payment.values(values)?;
        let mut batches = Vec::new();
        batches
            .try_reserve_exact(window.keep)
            .map_err(|_| Error::Allocation)?;
        if batches.capacity() != window.keep {
            return Err(Error::Allocation);
        }
        Ok(Self {
            batches,
            schema,
            total: 0,
            window,
            payment,
        })
    }
    fn offer(&mut self, batch: RecordBatch) -> Result<(), Error> {
        if batch.num_rows() > BATCH_ROWS || batch.schema_ref() != &self.schema {
            return Err(Error::BatchSchema);
        }
        let start = self.total;
        let end = start
            .checked_add(batch.num_rows() as u64)
            .ok_or(Error::Arithmetic)?;
        let first = start.max(self.window.offset);
        let last = end.min(self.window.end);
        if first < last {
            if self.batches.len() == self.window.keep {
                return Err(Error::Window);
            }
            self.batches
                .push(batch.slice((first - start) as usize, (last - first) as usize));
        }
        self.total = end;
        Ok(())
    }
    /// Pure borrowed source price frozen before asking the source for a batch.
    /// Scalar header values have a fixed20-digit bound; actual EOF total and
    /// offset clamping do not enlarge any request family. No W is admitted here.
    fn encoding_quote_before_source(&self) -> Result<FlatRowsFrameQuote, FundingError> {
        flat_rows_frame_quote(
            &self.schema,
            &RowsWindow {
                offset: self.window.offset,
                limit: self.window.limit,
                total: None,
                scope: &[],
                unavailable: None,
                total_columns: self.schema.fields().len() as u64,
                annotations: &[],
                notes: &[],
                warnings: if self.window.keep < self.window.limit as usize {
                    std::slice::from_ref(&self.payment.warning)
                } else {
                    &[]
                },
            },
        )
    }
    fn prepare_encoding(
        &self,
        planning: &QueryPlanningOwner,
        task: &Arc<TaskContext>,
    ) -> Result<PendingEncoding, AdapterFailure> {
        let quote = self
            .encoding_quote_before_source()
            .map_err(|_| Error::Schema.adapter())?;
        let scope = QueryEncodingScope::bind(planning, task, quote.working_bytes())
            .map_err(|_| Error::Funding(FundingError::Capacity).adapter())?;
        Ok(PendingEncoding {
            scope,
            working_bytes: quote.working_bytes(),
        })
    }
    fn eof(self) -> Completed {
        Completed {
            batches: self.batches,
            schema: self.schema,
            total: self.total,
            window: self.window,
            payment: self.payment,
        }
    }
}
impl Completed {
    fn frame_window(&self) -> RowsWindow<'_> {
        RowsWindow {
            offset: self.window.offset.min(self.total),
            limit: self.window.limit,
            total: Some(self.total),
            scope: &[],
            unavailable: None,
            total_columns: self.schema.fields().len() as u64,
            annotations: &[],
            notes: &[],
            warnings: if self.window.keep < self.window.limit as usize {
                std::slice::from_ref(&self.payment.warning)
            } else {
                &[]
            },
        }
    }
    fn encoding_quote(&self) -> Result<FlatRowsFrameQuote, FundingError> {
        flat_rows_frame_quote(&self.schema, &self.frame_window())
    }
    /// Only already-windowed, FULL-EOF input reaches the shared early-stopping
    /// encoder. Offset is presentation only; it is never applied a second time.
    fn encode_with_work(
        self,
        work: &QueryWorkingOwner,
        maximum: u64,
        writer: &mut impl std::io::Write,
    ) -> Result<(), AdapterFailure> {
        let mut hold = self;
        let batches = std::mem::take(&mut hold.batches);
        let outcome = encode_rows_frame_with_source_funding(
            work,
            Arc::clone(&hold.schema),
            batches.into_iter().map(Ok),
            hold.frame_window(),
            maximum,
            writer,
        );
        drop(hold);
        outcome
    }
    fn encode_actual(
        self,
        actual: &LocalLiveReadContext<'_>,
        planning: &QueryPlanningOwner,
        mut pending: PendingEncoding,
        maximum: u64,
        writer: &mut LiveReadResultWriter,
    ) -> Result<(), AdapterFailure> {
        let quote = self.encoding_quote().map_err(|_| Error::Schema.adapter())?;
        if quote.working_bytes() > pending.working_bytes {
            return Err(Error::Funding(FundingError::Capacity).adapter());
        }
        let work = pending
            .scope
            .enter(planning, actual.task_context)
            .map_err(|_| Error::Funding(FundingError::Capacity).adapter())?;
        let outcome = self.encode_with_work(&work, maximum, writer);
        drop(work);
        drop(pending);
        outcome
    }
}

/// No boxed polling future or alternate runtime. A post-window failure discards
/// everything; measured total exists only after checked source EOF.
pub(super) async fn collect(
    mut stream: SendableRecordBatchStream,
    mut collector: Collector,
    context: &JobExecutionContext,
    guard: &dyn QueryTableGuard,
) -> Result<Completed, AdapterFailure> {
    loop {
        context.check_cancelled()?;
        let Some(batch) = poll_fn(|cx| stream.as_mut().poll_next(cx)).await else {
            break;
        };
        context.check_cancelled()?;
        let batch = batch.map_err(|error| {
            let code = if matches!(error.find_root(), DataFusionError::ResourcesExhausted(_)) {
                "queryMemoryExhausted"
            } else {
                "queryExecutionFailed"
            };
            guard.explain_failure(code, "paimon-preview")
        })?;
        collector.offer(batch).map_err(Error::adapter)?;
    }
    context.check_cancelled()?;
    Ok(collector.eof())
}
fn memory(error: PayloadMemoryError) -> AdapterFailure {
    match error {
        PayloadMemoryError::Canceled => AdapterFailure::canceled(),
        _ => AdapterFailure::new("paimonPreviewResultRefused", "paimon-preview"),
    }
}
struct Stop(append_read::AppendBinding<Preparation>);
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.table.guard.request_stop();
    }
}
/// Same compiled-local consumer for ordinary and Rust-observed adapters.
/// Context/receiver/account come only from the actual SDK/Worker callback.
/// `expected_resources` is the matching compiled profile, never a wire value.
pub(super) fn execute_private(
    adapter: &PaimonAdapter,
    mut job: AdapterJob,
    context: JobExecutionContext,
    actual: LocalLiveReadContext<'_>,
    expected_resources: LocalExecutionResourceProfile,
) -> Result<AdapterResult, AdapterFailure> {
    if job.operation_key != "paimon.preview.v1" {
        return Err(AdapterFailure::new("unsupported", "paimon-preview"));
    }
    let (_, request) =
        decode_rows_request::<PaimonPreviewRequest>(&job.private_request, "paimon-preview")?;
    let window = Window::new(request.offset, request.limit, job.result_policy.rows)
        .map_err(Error::adapter)?;
    actual
        .with_current_default_state(|_| ())
        .map_err(|_| AdapterFailure::new("localExecutionInvalid", "paimon-preview"))?;
    let receiver = context
        .live_read_result_receiver()
        .ok_or_else(|| AdapterFailure::new("resultReceiverUnavailable", "paimon-preview"))?;
    let bounds = receiver.frozen_bounds();
    if bounds != job.result_policy || bounds.cell_characters < ROWS_CELL_CHARACTERS as u64 {
        return Err(AdapterFailure::new(
            "resultBoundsMismatch",
            "paimon-preview",
        ));
    }
    let maximum = bounds.payload_bytes.min(MAX_ROWS_RESPONSE_BYTES);
    let capacity = usize::try_from(maximum).map_err(|_| Error::Arithmetic.adapter())?;
    let quote = receiver.encoded_bytes_quote(capacity).map_err(memory)?;
    let permit = receiver.reserve(quote).map_err(memory)?;
    let mut writer = receiver
        .writer(&context, permit, capacity)
        .map_err(|error| memory(error.error()))?;
    let id = job
        .session_id
        .as_deref()
        .ok_or_else(|| AdapterFailure::new("sessionUnavailable", "paimon-preview"))?;
    let owner = job
        .owner
        .window_id
        .take()
        .ok_or_else(|| AdapterFailure::new("sessionUnavailable", "paimon-preview"))?;
    let session = adapter.sessions.owned(id, Some(&owner), "paimon-preview")?;
    let authority = job
        .source
        .as_ref()
        .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "paimon-preview"))?;
    if authority.is_remote()
        || authority.local_form() != Some(AdapterLocalSourceForm::TableRoot)
        || authority.source_reference() != session.source_reference
    {
        return Err(AdapterFailure::new(
            "sessionSourceMismatch",
            "paimon-preview",
        ));
    }
    session.source.bind_current_source(authority)?;
    availability(&session.rows, &session.inspection).map_err(|_| Error::Schema.adapter())?;
    let handle = job
        .local_execution
        .as_ref()
        .filter(|h| {
            h.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch)
                && h.profile() == expected_resources
        })
        .ok_or_else(|| AdapterFailure::new("localExecutionInvalid", "paimon-preview"))?
        .clone();
    let collector_quote = CollectorQuote::maximum().map_err(Error::adapter)?;
    let binding = append_read::bind_with_planning(
        session,
        QueryTableRequest {
            window_id: owner,
            source: job.source.take(),
            credential: job.credential.take(),
            context: context.clone(),
            query_job: None,
            task_context: actual.task_context,
            query_runtime: actual.runtime,
        },
        collector_quote.total().map_err(Error::adapter)?,
        |planning| {
            let payment = Payment::prepare(planning, collector_quote, |owner| {
                handle
                    .retain_unwind_payment(owner)
                    .map_err(|_| Error::ValueOwner)
            })
            .map_err(Error::adapter)?;
            Ok(Preparation {
                payment,
                planning: planning.clone(),
            })
        },
    )?;
    let attempt = Stop(binding);
    let outcome = (|| {
        let schema = attempt.0.table.provider.schema();
        let values = attempt
            .0
            .table
            .guard
            .retained_value_owner()
            .ok_or_else(|| Error::ValueOwner.adapter())?;
        let collector = Collector::new(
            schema,
            window,
            Arc::clone(&attempt.0.preparation.payment),
            values,
        )
        .map_err(Error::adapter)?;
        let pending =
            collector.prepare_encoding(&attempt.0.preparation.planning, actual.task_context)?;
        let stream = attempt.0.source.execute(Arc::clone(actual.task_context));
        let completed = actual.runtime.block_on(collect(
            stream,
            collector,
            &context,
            attempt.0.table.guard.as_ref(),
        ))?;
        if completed.batches.len() as u64 > bounds.batch_summaries {
            return Err(AdapterFailure::new(
                "resultBoundsMismatch",
                "paimon-preview-batches",
            ));
        }
        completed.encode_actual(
            &actual,
            &attempt.0.preparation.planning,
            pending,
            maximum,
            &mut writer,
        )
    })();
    attempt.0.table.guard.request_stop();
    let validation = actual
        .runtime
        .block_on(attempt.0.table.guard.validate_after_execution());
    let outcome = outcome.map_err(|error| {
        if writer.failure() == Some(PayloadMemoryError::Canceled) {
            AdapterFailure::canceled()
        } else {
            error
        }
    });
    outcome?;
    validation?;
    // Drop every plugin-owned source/schema/collector/encoding/P reference.
    // Framework escrow still owns its original paid Payment until outcome close
    // after callback/runtime cleanup. Mint is NOT a claim of local account-zero.
    drop(attempt);
    drop(handle);
    drop(job);
    context.admit_read_completion()?;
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

#[cfg(test)]
#[path = "append_preview_tests.rs"]
mod tests;
