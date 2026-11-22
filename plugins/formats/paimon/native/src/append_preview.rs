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
use prisena_model::document::{
    Breadcrumb, DocumentRowsAnnotation, DocumentRowsAnnotationTarget, MAX_LABEL_BYTES,
    MAX_ROWS_WINDOW, TableColumn, ValueKind,
};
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

use super::append_sources::{DataBinding, RowAdmission};
use super::{PaimonAdapter, append_read, document};

const COLUMNS: usize = 16; // Fixed Paimon profile; Query/SDK upgrades grant no widening.
const ROWS: usize = 100;
const NAME_BYTES: usize = 255;
const BATCH_ROWS: usize = 256;
const JOB_ROW_WARNING: &str = "The frozen Job row ceiling limits this window.";
/// The bound files of the append row profile; a whole table's annotation
/// names at most this many pages.
const FILES: usize = 16;
const DATA_FILE: &str = "tableDataFile";
const DATA_FILE_ID: &str = "dataFile";
const DATA_FILE_LABEL: &str = "Data file";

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
    #[track_caller]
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
#[track_caller]
fn encoding_quote_failure(error: FundingError) -> AdapterFailure {
    let detail = match error {
        FundingError::ControlStorage => {
            "The Paimon Preview schema or window is outside the supported encoding profile"
        }
        _ => append_read::funding_detail(error),
    };
    Error::Schema.adapter().with_static_developer_detail(detail)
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
    facts: Option<Facts>,
}
pub(super) struct Collector {
    batches: Vec<RecordBatch>,
    schema: SchemaRef,
    total: u64,
    window: Window,
    payment: Arc<Payment>,
    facts: Facts,
}
pub(super) struct Completed {
    batches: Vec<RecordBatch>,
    schema: SchemaRef,
    total: u64,
    window: Window,
    payment: Arc<Payment>,
    facts: Facts,
}
/// Source-free projection of genuine retained row admission. Query hints are
/// presentation only and cannot authorize a Rows action. Native Arrow schema
/// is checked again after the funded bind, before the collector allocates.
/// The reads a landing page withholds and why (D19).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Withheld {
    /// No row source is admitted, so Preview and Query are both unavailable;
    /// the refusal's subject, such as "table options".
    Rows(&'static str),
    /// The source is admitted for Query, but Preview's column profile
    /// refuses it; why, as a sentence without its full stop.
    Preview(&'static str),
}
impl Withheld {
    /// The reads, as the landing page's Rows card names them.
    pub fn reads(self) -> &'static str {
        match self {
            Self::Rows(_) => "Preview and Query",
            Self::Preview(_) => "Preview",
        }
    }
    /// Why, as the Rows card states it: a sentence without its full stop.
    pub fn reason(self) -> String {
        match self {
            Self::Rows(subject) => format!("Not supported for this table ({subject})"),
            Self::Preview(reason) => reason.to_owned(),
        }
    }
    /// The Open's first caveat.
    pub fn caveat(self) -> String {
        let lead = match self {
            Self::Rows(_) => "Preview and Query are unavailable",
            Self::Preview(_) => "Preview is unavailable",
        };
        prisena_plugin_sdk::document_support::withheld_caveat(lead, &self.reason())
    }
}
/// Whether the landing page offers rows, or which reads it withholds and why.
pub(super) fn withheld(
    rows: &super::append_sources::RowAdmission,
    inspection: &super::input::Inspection,
) -> Result<(), Withheld> {
    if let super::append_sources::RowAdmission::MetadataOnly(reason) = rows {
        return Err(Withheld::Rows(super::row_refusal_subject(*reason)));
    }
    availability(rows, inspection).map_err(Withheld::Preview)
}
/// Whether Preview's column profile admits the row source; why not, as a
/// sentence without its full stop.
pub(super) fn availability(
    rows: &super::append_sources::RowAdmission,
    inspection: &super::input::Inspection,
) -> Result<(), &'static str> {
    let bindings = rows.bindings().ok_or("No row source is admitted")?;
    // Match the existing physical-helper bind refusal even for genuine
    // schema-only None: a row recipe alone does not admit an empty physical
    // projection. Keep metadata available without advertising an unusable action.
    if inspection.schema().partition_keys.len() == bindings.columns.len() {
        return Err("The table has no physical column besides its partition keys");
    }
    if bindings.columns.is_empty() || bindings.columns.len() > COLUMNS {
        return Err("Only tables of 1 to 16 columns are read");
    }
    for column in &bindings.columns {
        let field = inspection
            .schema()
            .fields
            .get(column.field_index)
            .ok_or("The admitted columns do not match the selected schema")?;
        if !admitted_name(&field.name) {
            return Err(
                "A column name is empty, longer than 255 bytes or holds a control character",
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
/// The columns Preview reads, as its Rows block names them (D23): the bound
/// columns in order, each of its scalar kind. Empty while Preview is
/// withheld, or when a column's name could not name it.
pub(super) fn columns_hint(
    rows: &super::append_sources::RowAdmission,
    inspection: &super::input::Inspection,
) -> Vec<TableColumn> {
    let Some(bindings) = rows.bindings() else {
        return Vec::new();
    };
    if availability(rows, inspection).is_err() {
        return Vec::new();
    }
    let fields = &inspection.schema().fields;
    prisena_plugin_sdk::document_support::columns_hint(bindings.columns.iter().filter_map(
        |column| {
            let kind = match column.kind {
                prisena_paimon::append::ScalarKind::Boolean => ValueKind::Boolean,
                prisena_paimon::append::ScalarKind::Int
                | prisena_paimon::append::ScalarKind::BigInt => ValueKind::Number,
                prisena_paimon::append::ScalarKind::String => ValueKind::Text,
            };
            Some((fields.get(column.field_index)?.name.as_str(), kind))
        },
    ))
    .unwrap_or_default()
}
/// Whether each held file's page offers its own rows: an append table whose
/// Preview is admitted. A primary-key merge's rows stay whole-table.
pub(super) fn file_rows(
    rows: &super::append_sources::RowAdmission,
    inspection: &super::input::Inspection,
) -> bool {
    matches!(rows, RowAdmission::Append(_)) && availability(rows, inspection).is_ok()
}

/// What an append window's rows state beside them (S6e). One file's Preview
/// names that file as its scope. Every row names its data file, whose page
/// the annotation's targets open, where the reader proves it: one file's
/// rows are all that file's, and a whole table's follow each file's declared
/// row count, which the scan checks against the rows it reads before the
/// next file. A file that declares none leaves the annotation out.
///
/// Built from the bound recipe in the original P before the source runs,
/// with each kept row's value at the largest entry, so the encoding quoted
/// before the source covers the values settled after it. The payment is
/// the last field.
pub(super) struct Facts {
    scope: Vec<Breadcrumb>,
    annotations: Vec<DocumentRowsAnnotation>,
    /// Each read file's declared row count, in scan order.
    declared: Vec<Option<u64>>,
    single: bool,
    _storage: Option<PlanningLease>,
}
impl Facts {
    /// No scope or annotation: a primary-key merge's rows.
    pub(super) fn none() -> Self {
        Self {
            scope: Vec::new(),
            annotations: Vec::new(),
            declared: Vec::new(),
            single: false,
            _storage: None,
        }
    }
    /// The original P one window's facts take: a crumb, an annotation with a
    /// value per kept row, and a target page and a declared count per file.
    pub(super) fn bytes() -> Result<usize, Error> {
        sum(&[
            size_of::<Breadcrumb>(),
            MAX_LABEL_BYTES,
            DATA_FILE.len(),
            size_of::<DocumentRowsAnnotation>(),
            DATA_FILE_ID.len(),
            DATA_FILE_LABEL.len(),
            DATA_FILE.len(),
            mul(ROWS, size_of::<Option<u64>>())?,
            mul(
                FILES,
                sum(&[
                    size_of::<DocumentRowsAnnotationTarget>(),
                    document::FILE_PAGE_BYTES,
                    size_of::<Option<u64>>(),
                ])?,
            )?,
        ])
    }
    /// The facts of the read `files`, in scan order, for a window keeping
    /// `keep` rows; `single` when they are one file's own Preview.
    pub(super) fn prepare<'a>(
        planning: &QueryPlanningOwner,
        files: impl ExactSizeIterator<Item = ReadFile<'a>> + Clone,
        single: bool,
        keep: usize,
    ) -> Result<Self, Error> {
        // An empty table's window has no rows to name.
        if files.len() == 0 && !single {
            return Ok(Self::none());
        }
        if files.len() > FILES || (single && files.len() != 1) {
            return Err(Error::Window);
        }
        let storage = planning.reserve(Self::bytes()?).map_err(Error::Funding)?;
        let largest = files.clone().map(|file| file.entry as u64).max();
        Ok(Self {
            scope: match files.clone().next() {
                Some(file) if single => {
                    vec![Breadcrumb::with_icon(file.label(), DATA_FILE)]
                }
                _ => Vec::new(),
            },
            annotations: vec![DocumentRowsAnnotation {
                id: DATA_FILE_ID.into(),
                label: DATA_FILE_LABEL.into(),
                icon: Some(DATA_FILE.into()),
                values: vec![largest; keep],
                targets: files
                    .clone()
                    .map(|file| DocumentRowsAnnotationTarget {
                        value: file.entry as u64,
                        page: document::file_page(file.path, file.entry),
                    })
                    .collect(),
            }],
            declared: files.map(|file| file.declared).collect(),
            single,
            _storage: Some(storage),
        })
    }
    /// After full EOF: the `rows` kept from source row `first` of `total`
    /// each name their file, or the annotation is left out.
    fn settle(&mut self, first: u64, rows: usize, total: u64) {
        if self.annotations.is_empty() {
            return;
        }
        // A whole table's files, in scan order, end at their declared counts,
        // which together must be every row the source gave.
        if !self.single {
            let counted = self
                .declared
                .iter()
                .try_fold(0u64, |sum, declared| sum.checked_add((*declared)?));
            if counted != Some(total) {
                self.annotations.clear();
                return;
            }
        }
        let annotation = &mut self.annotations[0];
        annotation.values.truncate(rows);
        let mut file = 0;
        let mut end = self.declared.first().copied().flatten().unwrap_or(0);
        for (row, value) in (first..).zip(annotation.values.iter_mut()) {
            while !self.single && row >= end && file + 1 < self.declared.len() {
                file += 1;
                end = end.saturating_add(self.declared[file].unwrap_or(0));
            }
            *value = Some(annotation.targets[file].value);
        }
    }
}
/// One read file, as a window's facts need it: its manifest entry ordinal,
/// its declared row count and its path.
#[derive(Clone, Copy, Debug)]
pub(super) struct ReadFile<'a> {
    pub entry: usize,
    pub declared: Option<u64>,
    pub path: &'a str,
}
impl<'a> From<&'a DataBinding> for ReadFile<'a> {
    fn from(file: &'a DataBinding) -> Self {
        Self {
            entry: file.entry_index,
            declared: file.declared_rows,
            path: &file.relative_path,
        }
    }
}
impl ReadFile<'_> {
    /// Its name, the last segment of its path, as a crumb states it.
    fn label(&self) -> String {
        document::file_title(self.path, self.entry)
    }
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
        facts: Facts,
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
            facts,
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
                scope: &self.facts.scope,
                unavailable: None,
                total_columns: self.schema.fields().len() as u64,
                annotations: &self.facts.annotations,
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
            .map_err(|error| encoding_quote_failure(error))?;
        let scope =
            QueryEncodingScope::bind(planning, task, quote.working_bytes()).map_err(|error| {
                Error::Funding(error)
                    .adapter()
                    .with_static_developer_detail(append_read::funding_detail(error))
            })?;
        Ok(PendingEncoding {
            scope,
            working_bytes: quote.working_bytes(),
        })
    }
    fn eof(mut self) -> Completed {
        let rows = self.batches.iter().map(RecordBatch::num_rows).sum();
        self.facts
            .settle(self.window.offset.min(self.total), rows, self.total);
        Completed {
            batches: self.batches,
            schema: self.schema,
            total: self.total,
            window: self.window,
            payment: self.payment,
            facts: self.facts,
        }
    }
}
impl Completed {
    fn frame_window(&self) -> RowsWindow<'_> {
        RowsWindow {
            offset: self.window.offset.min(self.total),
            limit: self.window.limit,
            total: Some(self.total),
            scope: &self.facts.scope,
            unavailable: None,
            total_columns: self.schema.fields().len() as u64,
            annotations: &self.facts.annotations,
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
        let quote = self
            .encoding_quote()
            .map_err(|error| encoding_quote_failure(error))?;
        if quote.working_bytes() > pending.working_bytes {
            return Err(Error::Funding(FundingError::Capacity).adapter());
        }
        let work = pending
            .scope
            .enter(planning, actual.task_context)
            .map_err(|error| {
                let detail = append_read::pool_admission_detail(error);
                AdapterFailure::new("queryMemoryExhausted", "paimon-preview")
                    .with_static_developer_detail(detail)
            })?;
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
            guard.source_failure().unwrap_or_else(|| {
                let subject = guard.engine_failure_subject().unwrap_or("paimon-preview");
                AdapterFailure::new(code, subject)
            })
        })?;
        collector.offer(batch).map_err(Error::adapter)?;
    }
    context.check_cancelled()?;
    Ok(collector.eof())
}
fn file_unavailable() -> AdapterFailure {
    AdapterFailure::new("paimonPreviewFileUnavailable", "paimon-preview")
        .with_static_developer_detail(
            "A file-scoped Paimon Preview requires an entry held for append rows",
        )
}
fn memory(error: PayloadMemoryError) -> AdapterFailure {
    match error {
        PayloadMemoryError::Canceled => AdapterFailure::canceled(),
        PayloadMemoryError::OperationMemoryLimit => AdapterFailure::operation_memory_limit(),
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
    let (own, request) =
        decode_rows_request::<PaimonPreviewRequest>(&job.private_request, "paimon-preview")?;
    let window = Window::new(request.offset, request.limit, job.result_policy.rows)
        .map_err(Error::adapter)?;
    actual.with_current_default_state(|_| ()).map_err(|error| {
        AdapterFailure::new("localExecutionInvalid", "paimon-preview")
            .with_static_developer_detail(super::local_context_detail(error))
    })?;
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
    availability(&session.rows, &session.inspection)
        .map_err(|reason| Error::Schema.adapter().with_static_developer_detail(reason))?;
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
    // An append table reads all its bound files, or one named file alone, and
    // its rows name their files; a primary-key merge's rows stay whole-table.
    let (file, files) = match (&session.rows, own.entry) {
        (RowAdmission::Append(bindings), entry) => {
            let file = match entry {
                Some(entry) => Some(
                    bindings
                        .files
                        .iter()
                        .position(|file| file.entry_index == entry as usize)
                        .ok_or_else(file_unavailable)?,
                ),
                None => None,
            };
            let files = file.map_or(0..bindings.files.len(), |file| file..file + 1);
            (file, Some(files))
        }
        (_, None) => (None, None),
        (_, Some(_)) => return Err(file_unavailable()),
    };
    let facts_bytes = match files {
        Some(_) => Facts::bytes().map_err(Error::adapter)?,
        None => 0,
    };
    let held = Arc::clone(&session);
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
        add(
            collector_quote.total().map_err(Error::adapter)?,
            facts_bytes,
        )
        .map_err(Error::adapter)?,
        file,
        |planning| {
            let payment = Payment::prepare(planning, collector_quote, |owner| {
                handle
                    .retain_unwind_payment(owner)
                    .map_err(|_| Error::ValueOwner)
            })
            .map_err(Error::adapter)?;
            let facts = match (held.rows.bindings(), files) {
                (Some(bindings), Some(files)) => Facts::prepare(
                    planning,
                    bindings.files[files].iter().map(ReadFile::from),
                    file.is_some(),
                    window.keep,
                )
                .map_err(Error::adapter)?,
                _ => Facts::none(),
            };
            Ok(Preparation {
                payment,
                planning: planning.clone(),
                facts: Some(facts),
            })
        },
    )?;
    drop(held);
    let mut attempt = Stop(binding);
    let outcome = (|| {
        let schema = attempt.0.table.provider.schema();
        let values = attempt
            .0
            .table
            .guard
            .retained_value_owner()
            .ok_or_else(|| Error::ValueOwner.adapter())?;
        let facts = attempt
            .0
            .preparation
            .facts
            .take()
            .ok_or_else(|| Error::ValueOwner.adapter())?;
        let collector = Collector::new(
            schema,
            window,
            Arc::clone(&attempt.0.preparation.payment),
            values,
            facts,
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
