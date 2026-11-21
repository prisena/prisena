//! Closed COW/MOR Query binding over the same original source, P and W.
//! New MOR paths remain source-only until their actual qualification gates pass.
use super::ranges::{ReadError, ReadState};
use super::read_allocation::{ReadAllocation, allocation_quote};
use super::scan::{self, Values};
use crate::document::{SliceRequest, SliceWindow};
use crate::{HudiAdapter, cow_capture};
use arrow_schema::SchemaRef;
use datafusion::catalog::streaming::StreamingTable;
use datafusion::execution::TaskContext;
use datafusion::physical_plan::{SendableRecordBatchStream, streaming::PartitionStream};
use prisena_format_worker_runtime::{AdapterFailure, AdapterLocalSourceForm, LocalExecutionHandle};
use prisena_parquet_admission::physical::{
    PhysicalError, PhysicalOptions, RangeLimits, prepare_ranges_with_options,
};
use prisena_plugin_sdk::adapter::{
    GuardFuture, QueryTable, QueryTableGuard, QueryTableRequest, RetainedValueOwner,
};
use prisena_plugin_sdk::blocking_source::{
    BlockingBatchSource, BlockingBatches, ScanCheckpoint, SourceDrain,
    funded_task_source_declaration_bytes, funded_task_table_blocking_batch_source,
};
use prisena_plugin_sdk::local_table::query_reads::{
    QueryReadLimits, QueryTableReads, QuiescentTableReads, ReadByteAxis, TableReadError,
    TableReadRefusal,
};
use prisena_plugin_sdk::metadata_table::combined_value_owner;
use prisena_plugin_sdk::query_funding::{
    FundingError, PlanningLease, QueryPlanningOwner, QueryWorkingOwner,
};
use sha2::{Digest, Sha256};
use std::alloc::Layout;
use std::fmt;
use std::future::Future;
use std::mem::size_of;
use std::pin::Pin;
use std::sync::{Arc, Mutex, atomic::AtomicUsize};
use std::task::{Context, Poll};

/// Private ceilings computed from this captured Session by the compiled policy.
/// Each real helper/SDK/native allocation still reserves its own prior quote.
/// Source integration is unqualified until its automated and native gates pass.
#[derive(Clone, Copy)]
pub(crate) struct QueryLimits {
    pub planning_bytes: usize,
    pub working_bytes: usize,
    pub reads: QueryReadLimits,
}
fn refusal() -> AdapterFailure {
    AdapterFailure::new("hudiQueryRefused", "checked-cow")
}
fn refusal_failure(error: TableReadRefusal) -> AdapterFailure {
    match error {
        TableReadRefusal::ByteLimit(axis) => AdapterFailure::new(
            "hudiSourceByteLimit",
            match axis {
                ReadByteAxis::Metadata => "metadata-bytes",
                ReadByteAxis::Data => "data-bytes",
                ReadByteAxis::Total => "total-bytes",
            },
        ),
        TableReadRefusal::SourceChanged => AdapterFailure::new("sourceChanged", "hudi-cow")
            .with_static_developer_detail("The held Hudi member ended before its witnessed length"),
        TableReadRefusal::Funding(_) | TableReadRefusal::ScratchLimit => {
            AdapterFailure::new("hudiQueryBudgetExceeded", "source-storage")
        }
        TableReadRefusal::Allocation => {
            AdapterFailure::new("hudiQueryAllocationFailed", "source-storage")
        }
        TableReadRefusal::Closed => AdapterFailure::new("hudiSourceClosed", "query-source"),
        _ => AdapterFailure::new("hudiSourceBindingMismatch", "held-input"),
    }
}
fn source_failure(error: TableReadError) -> AdapterFailure {
    if let Some(original) = error.adapter_failure() {
        return original.clone();
    }
    if let Some(refusal) = error.refusal() {
        return refusal_failure(refusal);
    }
    AdapterFailure::new("hudiSourceReadFailed", "held-member")
}
fn read_failure(error: ReadError) -> AdapterFailure {
    match error {
        ReadError::Source(error) => source_failure(error),
        ReadError::Canceled => AdapterFailure::canceled(),
        ReadError::Funding(_) | ReadError::Scratch => {
            AdapterFailure::new("hudiQueryBudgetExceeded", "storage")
        }
        ReadError::Closed => AdapterFailure::new("hudiSourceClosed", "query-source"),
        _ => AdapterFailure::new("hudiSourceBindingMismatch", "query-source"),
    }
}
fn physical_failure(error: PhysicalError<ReadError>) -> AdapterFailure {
    match error {
        PhysicalError::Interrupted(error) => read_failure(error),
        PhysicalError::Footer(prisena_parquet_admission::FooterError::Interrupted(error)) => {
            read_failure(error)
        }
        error => {
            let (code, axis) = super::failure::physical(&error).labels();
            AdapterFailure::new(code, axis)
        }
    }
}
// Exact SDK-compatible bounded encoder: same validation, SHA256 and first24
// lowercase digest characters, with no formatter/intermediate digest String.
fn wire_revision(source: &str) -> String {
    if prisena_format_plugin_contract::grpc::valid_wire_id(source, 160) {
        return source.to_owned();
    }
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(source.as_bytes());
    let mut id = String::with_capacity(9 + 24);
    id.push_str("revision-");
    for byte in &digest[..12] {
        id.push(HEX[(byte >> 4) as usize] as char);
        id.push(HEX[(byte & 15) as usize] as char);
    }
    id
}
fn revision_storage_bytes(source_bytes: usize) -> Result<usize, FundingError> {
    // Source copy plus exact bounded ID constructor. Digest state stays inline;
    // no temporary format String or capacity growth occurs in the fallback.
    source_bytes
        .checked_add(source_bytes.max(9 + 24))
        .ok_or(FundingError::Arithmetic)
}

fn arc_bytes<T>() -> Result<usize, FundingError> {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| FundingError::ControlStorage)
}
fn add(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b).ok_or_else(refusal)
}

// The data-only hold is shared by the native wrappers and guard. It contains no
// provider, source, Session, Task or runtime, and grants no independently repaid P.
struct ProviderPayment {
    _original: PlanningLease,
}
struct OnePartition {
    source: BlockingBatchSource,
    schema: SchemaRef,
    _payment: Arc<ProviderPayment>,
}
impl fmt::Debug for OnePartition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HudiCheckedSnapshotPartition")
    }
}
impl PartitionStream for OnePartition {
    fn schema(&self) -> &SchemaRef {
        &self.schema
    }
    fn execute(&self, task: Arc<TaskContext>) -> SendableRecordBatchStream {
        self.source.execute(task)
    }
}

// No asynchronous work is polled during binding. Explicit field order also
// drains a canceled/unpolled future before its original frame payment.
struct PaidFuture<F> {
    future: F,
    _original: PlanningLease,
}
impl<F: Future> Future for PaidFuture<F> {
    type Output = F::Output;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        // SAFETY: future is structurally pinned in this Box, never moved by any
        // method or Drop implementation. The payment field is not projected.
        unsafe { self.map_unchecked_mut(|this| &mut this.future) }.poll(cx)
    }
}
fn paid_future<F>(
    planning: &QueryPlanningOwner,
    future: F,
) -> Result<GuardFuture<'static>, AdapterFailure>
where
    F: Future<Output = Result<(), AdapterFailure>> + Send + 'static,
{
    let original = planning
        .reserve(size_of::<PaidFuture<F>>())
        .map_err(|_| refusal())?;
    Ok(Box::pin(PaidFuture {
        future,
        _original: original,
    }))
}
struct Guard {
    // Unused/canceled validation future drops before operational source holds.
    validation: Mutex<Option<GuardFuture<'static>>>,
    scope: ReadAllocation<ReadState>,
    drain: SourceDrain,
    // Data's values (for a Query joined with the metadata tables' schemas):
    // the same original allocation, dropped in the same place.
    value_owner: RetainedValueOwner,
    // The metadata tables' vector, which the Query drops with its providers.
    _metadata_vector: Option<PlanningLease>,
    _provider_payment: Arc<ProviderPayment>,
    _original: PlanningLease,
    _failure_copy: PlanningLease,
}
impl QueryTableGuard for Guard {
    fn request_stop(&self) {
        let _ = self.drain.request_close();
        self.scope.get().stop();
    }
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        Some(self.value_owner.clone())
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        if let Ok(mut slot) = self.validation.lock()
            && let Some(future) = slot.take()
        {
            return future;
        }
        // Actual Worker query_engine's settlement calls this once. Repeated or
        // poisoned private Rust misuse takes a bounded framework refusal frame;
        // it is deliberately NOT labelled as an original-P-funded source frame.
        Box::pin(async { Err(AdapterFailure::new("hudiValidationAlreadyClaimed", "query")) })
    }
    fn source_failure(&self) -> Option<AdapterFailure> {
        if let Some(original) = self.scope.get().reads.first_failure() {
            return Some(source_failure(original));
        }
        if self.scope.get().current_job.is_cancelled() {
            return Some(AdapterFailure::canceled());
        }
        if let Some(first) = self.scope.get().native_failure() {
            let (code, axis) = first.labels();
            return Some(AdapterFailure::new(code, axis));
        }
        None
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.request_stop();
    }
}

fn schema(scope: &ReadAllocation<ReadState>) -> Result<Values, AdapterFailure> {
    let mut first: Option<Values> = None;
    let mut index = 0;
    while let Some(member) = scan::member(scope, index) {
        let (source, mut control) =
            super::ranges::HeldRange::planning(scope, member).map_err(read_failure)?;
        // Consume this private pair together; prepared metadata is P-paid and
        // dies each iteration. Only the originally paid Arrow values escape.
        let prepared = prepare_ranges_with_options(
            source,
            (),
            RangeLimits::bounded_columns(),
            PhysicalOptions::hudi_v6_cow(),
            &mut control,
        )
        .map_err(physical_failure)?;
        let value = prepared
            .owned_arrow_schema(&mut control)
            .map_err(physical_failure)?;
        if let Some(expected) = &first {
            // Both complete trees came only from the bounded helper constructor
            // (<=2048 raw nodes/depth32/1024B names, one field-ID metadata pair).
            // No external Arrow hint, schema mutation or normalization enters.
            scope.get().current_job.check_cancelled()?;
            if expected.schema().as_ref() != value.schema().as_ref() {
                return Err(refusal());
            }
        } else {
            first = Some(value);
        }
        drop(prepared);
        index += 1;
    }
    // No physical schema exists for an empty captured recipe; do not turn the
    // stored Hudi schema declaration into a fabricated logical empty table.
    first.ok_or_else(refusal)
}

/// A COW execution reads the selected members in `members`; a MOR one reads
/// its whole candidate.
fn make_factory(
    scope: ReadAllocation<ReadState>,
    values: Values,
    members: std::ops::Range<usize>,
) -> impl Fn(
    usize,
    ScanCheckpoint,
    QueryWorkingOwner,
    &Arc<TaskContext>,
) -> datafusion::error::Result<BlockingBatches>
+ Send
+ Sync
+ 'static {
    move |rows, checkpoint, working, actual_task| {
        // Candidate presence chooses the closed implementation, never a
        // fallback after failed metadata, payload or merge admission. Each
        // producer still validates the actual Task and same original W.
        if scope.get().session.mor.is_some() {
            super::mor_scan::start(
                scope.clone(),
                values.clone(),
                rows,
                checkpoint,
                working,
                actual_task,
            )
        } else {
            scan::start(
                scope.clone(),
                values.clone(),
                members.clone(),
                rows,
                checkpoint,
                working,
                actual_task,
            )
        }
    }
}
// Named source-only contribution to the actual Tokio blocking-task capture.
// The opaque Tokio task cell remains its existing framework ownership; this
// quote is not a copied/guessed private whole-task Layout.
struct FinalVerification {
    scope: ReadAllocation<ReadState>,
    quiet: QuiescentTableReads,
    _original: PlanningLease,
}
impl FinalVerification {
    fn run(self) -> Result<(), AdapterFailure> {
        self.quiet
            .verify_final(
                &self.scope.get().session.source,
                &self.scope.get().current_job,
            )
            .map(|_| ())
            .map_err(source_failure)
    }
}
fn verification_task(
    payload: FinalVerification,
) -> impl FnOnce() -> Result<(), AdapterFailure> + Send + 'static {
    move || payload.run()
}
fn verification_capture_quote<F, Maker>(_: Maker) -> usize
where
    Maker: Fn(FinalVerification) -> F,
{
    size_of::<F>()
}
fn on_actual_runtime(expected: tokio::runtime::Id) -> bool {
    // The transient Handle drops here; no Handle/runtime is stored in a guard,
    // range, value owner, final future or task payload.
    tokio::runtime::Handle::try_current().is_ok_and(|actual| actual.id() == expected)
}
async fn final_validation(
    scope: ReadAllocation<ReadState>,
    drain: SourceDrain,
    planning: QueryPlanningOwner,
) -> Result<(), AdapterFailure> {
    if !on_actual_runtime(scope.get().runtime_id()) {
        return Err(AdapterFailure::new("hudiRuntimeMismatch", "query-runtime"));
    }
    // Publish the SDK receiver stop before native/source closed state. A live
    // producer must observe the original funded cooperative-stop checkpoint.
    let _ = drain.request_close();
    scope.get().stop();
    let drain_result = drain.close_and_wait().await;
    let fence_result = async {
        let closing = scope.get().reads.close().map_err(source_failure)?;
        let quiet = closing.wait().await.map_err(source_failure)?;
        // Admit the REAL FnOnce capture before scheduling. The exact same P
        // payment travels with its operational scope until actual blocking
        // cleanup, even when the outer future/JoinHandle is canceled/dropped.
        let original = planning
            .reserve(verification_capture_quote(verification_task))
            .map_err(|_| refusal())?;
        let payload = FinalVerification {
            scope: scope.clone(),
            quiet,
            _original: original,
        };
        tokio::task::spawn_blocking(verification_task(payload))
            .await
            .map_err(|error| {
                let explanation = if error.is_panic() {
                    "The blocking task panicked during Hudi source verification"
                } else {
                    "The blocking Hudi source verification task did not finish"
                };
                AdapterFailure::new("hudiFinalVerificationFailed", "blocking-task")
                    .with_static_developer_detail(explanation)
            })?
    }
    .await;
    // Await before success. On cancellation the ordinary Worker stops and joins
    // this SAME Query runtime; no replacement runtime or detached source owner
    // is invented. A dropped future never manufactures a verified final fence.
    if drain_result.is_err() {
        drop(fence_result);
        return Err(refusal());
    }
    fence_result
}
fn declaration_quote<F, Maker>(_: Maker) -> Result<usize, FundingError>
where
    Maker: Fn(ReadAllocation<ReadState>, Values, std::ops::Range<usize>) -> F,
{
    funded_task_source_declaration_bytes::<F>()
}
fn validation_quote<Fut, Maker>(_: Maker) -> usize
where
    Maker: Fn(ReadAllocation<ReadState>, SourceDrain, QueryPlanningOwner) -> Fut,
{
    size_of::<PaidFuture<Fut>>()
}
/// Exact native/SDK control contribution. A pure function-item witness infers
/// the REAL factory/future types without constructing an owner or a dummy Task.
/// Caller policy must add live schema/helper/verification overlap separately.
pub(crate) fn planning_control_quote(revision_bytes: usize) -> Result<usize, FundingError> {
    let revision = revision_storage_bytes(revision_bytes)?;
    let terms = [
        QueryPlanningOwner::control_bytes()?,
        QueryTableReads::control_bytes().map_err(|_| FundingError::ControlStorage)?,
        allocation_quote::<ReadState>()?,
        arc_bytes::<OnePartition>()?,
        arc_bytes::<StreamingTable>()?,
        size_of::<Arc<dyn PartitionStream>>(),
        arc_bytes::<ProviderPayment>()?,
        arc_bytes::<Guard>()?,
        64,
        revision,
        2 * 96,
        declaration_quote(make_factory)?,
        validation_quote(final_validation),
        verification_capture_quote(verification_task),
    ];
    terms.into_iter().try_fold(0usize, |sum, n| {
        sum.checked_add(n).ok_or(FundingError::Arithmetic)
    })
}

/// One query-wide source budget. Two ordinary executions (for example a
/// self-join) spend the SAME cumulative SDK read limits; no factory invocation
/// renews them. Each live W is admitted from the actual Task pool alongside P.
fn mor_limits(session: &crate::HudiSession) -> Result<QueryLimits, FundingError> {
    let planning = super::mor_policy::planning(
        session,
        planning_control_quote(session.source_revision.len())?,
    )?;
    let working = super::mor_scan::working_budget()?;
    compose_mor_limits(planning, working)
}
fn compose_mor_limits(
    planning: super::mor_policy::Planning,
    working: super::mor_scan::WorkingBudget,
) -> Result<QueryLimits, FundingError> {
    let two = |bytes: u64| bytes.checked_mul(2).ok_or(FundingError::Arithmetic);
    let metadata_bytes = planning
        .metadata_reads
        .checked_add(two(working.metadata_reads)?)
        .ok_or(FundingError::Arithmetic)?;
    let data_bytes = two(working.data_reads)?;
    let total_bytes = planning
        .metadata_reads
        .checked_add(two(working.total_reads)?)
        .ok_or(FundingError::Arithmetic)?;
    Ok(QueryLimits {
        planning_bytes: planning.bytes,
        working_bytes: working.bytes,
        reads: QueryReadLimits {
            metadata_bytes,
            data_bytes,
            total_bytes,
        },
    })
}

// Preserve source/cancellation identity; semantic refusals use source-free labels.
fn schema_failure(error: super::logical_schema::Error) -> AdapterFailure {
    match error {
        super::logical_schema::Error::Read(error) => read_failure(error),
        super::logical_schema::Error::Refused { code, subject } => {
            AdapterFailure::new(code, subject)
        }
    }
}

pub(crate) fn bind(
    adapter: &HudiAdapter,
    session_id: &str,
    request: QueryTableRequest<'_>,
) -> Result<QueryTable, AdapterFailure> {
    // Refuse before even Session lookup/P/source construction. Only the real
    // Worker may lend this original ordinary Job/account/Task witness.
    let original = request
        .query_job
        .as_ref()
        .ok_or_else(|| AdapterFailure::new("queryAccountInvalid", "binding"))?;
    original.validate(request.task_context, &request.context)?;
    if original.window_id() != request.window_id || original.session_id() != session_id {
        return Err(AdapterFailure::new("queryAccountInvalid", "binding"));
    }
    bind_inner(adapter, session_id, request, None, None).map(|bound| bound.table)
}

/// Original source binding plus its SAME admitted P for local encoder scopes.
/// The table's providers/guard retire before this pure payment clone. Nothing
/// here constructs another account, Task, Session, source or runtime.
pub(crate) struct LocalBinding {
    pub(crate) table: QueryTable,
    /// A file slice's scope and annotation, paid from `original_planning`.
    pub(crate) slice: Option<SliceWindow>,
    pub(crate) original_planning: QueryPlanningOwner,
}

/// Same source/policy constructor for the actual local LiveRead Job. The handle
/// is borrowed only to install the existing original payment in its one unwind
/// slot; no source/Job/Task/runtime is retained in that data-only payment.
/// A `slice` reads one COW file slice's base file alone; every other check,
/// Required verification and schema admission still covers the whole recipe.
pub(crate) fn bind_local(
    adapter: &HudiAdapter,
    session_id: &str,
    request: QueryTableRequest<'_>,
    local: &LocalExecutionHandle,
    slice: Option<SliceRequest>,
) -> Result<LocalBinding, AdapterFailure> {
    if request.query_job.is_some() {
        return Err(AdapterFailure::new("queryAccountInvalid", "local-binding"));
    }
    bind_inner(adapter, session_id, request, Some(local), slice)
}

fn bind_inner(
    adapter: &HudiAdapter,
    session_id: &str,
    request: QueryTableRequest<'_>,
    local: Option<&LocalExecutionHandle>,
    slice: Option<SliceRequest>,
) -> Result<LocalBinding, AdapterFailure> {
    let session = adapter
        .sessions
        .owned(session_id, Some(&request.window_id), "session")?;
    let authority = request.source.as_ref().ok_or_else(refusal)?;
    if request.credential.is_some()
        || authority.local_form() != Some(AdapterLocalSourceForm::TableRoot)
    {
        return Err(AdapterFailure::new(
            "unsupportedSource",
            "hudi-query-local-table",
        ));
    }
    if authority.source_reference() != session.source_reference
        || authority.local_table_root_path() != Some(session.source_root.as_path())
    {
        return Err(AdapterFailure::new("sourceChanged", "hudi-query-binding"));
    }
    let is_mor = session.mor.is_some();
    // Only a COW recipe has file slices to read alone (D8's slice pages).
    if is_mor && slice.is_some() {
        return Err(AdapterFailure::new("hudiPreviewRefused", "slice-profile"));
    }
    let limits = if is_mor {
        if session
            .mor
            .as_ref()
            .is_some_and(|candidate| candidate.origins.is_empty())
        {
            return Err(AdapterFailure::new(
                "hudiEmptySchemaUnadmitted",
                "no-physical-member",
            ));
        }
        mor_limits(&session)
    } else {
        match &session.cow {
            cow_capture::CowScope::MetadataOnly { .. } => {
                return Err(AdapterFailure::new(
                    "hudiCowRecipeUnavailable",
                    "captured-metadata-only",
                )
                .with_static_developer_detail(
                    "The Hudi Session has metadata without a captured row recipe",
                ));
            }
            cow_capture::CowScope::Frozen(recipe) if recipe.selected_members.is_empty() => {
                return Err(AdapterFailure::new(
                    "hudiEmptySchemaUnadmitted",
                    "no-physical-member",
                ));
            }
            cow_capture::CowScope::Frozen(_) => {}
        }
        super::policy::for_session(&session)
    }
    .map_err(|_| AdapterFailure::new("hudiQueryBudgetExceeded", "native-policy"))?;
    request.context.authorize_read_attempt()?;
    // An ordinary Query also registers the retained capture as SQL tables
    // beside `data` (ADR-0234); the local Preview binding has none. Their bill
    // joins the same original P.
    let tables_session = local.is_none().then(|| Arc::clone(&session));
    let metadata_bytes = match &tables_session {
        Some(session) => crate::metadata_tables::planning_bytes(
            session,
            request.task_context.session_config().batch_size(),
        )?,
        None => 0,
    };
    // A file slice's Preview also states its scope and annotation, paid from
    // the same original P.
    let slice_bytes = slice.map_or(0, |_| crate::document::slice_window_bytes());
    // The actual borrowed executing Arc supplies original P before metadata,
    // source controls or schema constructors. No replacement Task/runtime.
    let planning = QueryPlanningOwner::admit(
        request.task_context,
        add(add(limits.planning_bytes, metadata_bytes)?, slice_bytes)?,
    )
    .map_err(|_| refusal())?;
    // Pay the bounded caller category/subject copy before source/metadata work,
    // not only after successful planning. Wire/framework error delivery keeps
    // its existing separate ownership; this is the native construction scope.
    let failure_copy = planning.reserve(2 * 96).map_err(|_| refusal())?;
    // This is the SAME originally quoted ProviderPayment Arc used below by
    // partition/provider/guard. Admit it before any source/read/schema work so
    // the local outcome can retain original P through an owning panic payload.
    let wrapper_bytes = add(
        add(
            arc_bytes::<OnePartition>().map_err(|_| refusal())?,
            arc_bytes::<StreamingTable>().map_err(|_| refusal())?,
        )?,
        add(
            size_of::<Arc<dyn PartitionStream>>(),
            arc_bytes::<ProviderPayment>().map_err(|_| refusal())?,
        )?,
    )?;
    let wrapper_permit = planning.reserve(wrapper_bytes).map_err(|_| refusal())?;
    let payment = Arc::new(ProviderPayment {
        _original: wrapper_permit,
    });
    if let Some(local) = local {
        local
            .retain_unwind_payment(payment.clone())
            .map_err(|_| AdapterFailure::new("hudiPreviewUnwindUnavailable", "local-account"))?;
    }
    // A COW scan reads every selected member, or a slice's one. Its window is
    // built from the frozen recipe before the Session moves into the reads.
    let (members, slice) = match (&session.cow, slice) {
        (cow_capture::CowScope::Frozen(recipe), Some(request)) => (
            request.ordinal..request.ordinal.saturating_add(1),
            Some(crate::document::slice_window(
                recipe,
                request,
                &session.source_revision,
                &planning,
            )?),
        ),
        (cow_capture::CowScope::Frozen(recipe), None) => (0..recipe.selected_members.len(), None),
        (cow_capture::CowScope::MetadataOnly { .. }, None) => (0..0, None),
        (cow_capture::CowScope::MetadataOnly { .. }, Some(_)) => {
            return Err(AdapterFailure::new("hudiPreviewRefused", "slice-profile"));
        }
    };
    let state = ReadState::new(
        session,
        request.context,
        planning.clone(),
        limits.reads,
        request.task_context,
        request.query_runtime.handle().id(),
    )
    .map_err(read_failure)?;
    // Allocation and QueryTableReads are created from this SAME local P; neither
    // arbitrary P nor a separately constructed read scope is exposed by bind.
    let scope = ReadAllocation::new(&planning, state).map_err(|_| refusal())?;
    scope
        .get()
        .reads
        .verify_required(&scope.get().session.source, &scope.get().current_job)
        .map_err(source_failure)?;
    let values = if is_mor {
        // All original-P metadata/schema admission finishes before the common
        // provider is published. The real W factory must then admit every body
        // and the complete merge before emitting its first full original row.
        super::mor_plan::prepare(&scope).map_err(schema_failure)?
    } else {
        let values = schema(&scope)?;
        super::logical_schema::admit(&scope, values.schema()).map_err(schema_failure)?;
        values
    };
    let revision_len = scope.get().session.source_revision.len();
    // Guard Arc, eagerly initialized macOS native Mutex64B, two bounded returned
    // Revision copies and one current bounded failure's code/subject overlap.
    let guard_bytes = add(
        add(arc_bytes::<Guard>().map_err(|_| refusal())?, 64)?,
        revision_storage_bytes(revision_len).map_err(|_| refusal())?,
    )?;
    let guard_permit = planning.reserve(guard_bytes).map_err(|_| refusal())?;
    let source = funded_task_table_blocking_batch_source(
        values.schema().clone(),
        limits.working_bytes,
        planning.clone(),
        scope.get().reads.clone(),
        make_factory(scope.clone(), values.clone(), members),
    )
    .map_err(|_| refusal())?;
    let drain = source.drain.clone();
    let validation = paid_future(
        &planning,
        final_validation(scope.clone(), drain.clone(), planning.clone()),
    )?;
    let partition: Arc<dyn PartitionStream> = Arc::new(OnePartition {
        source,
        schema: values.schema().clone(),
        _payment: payment.clone(),
    });
    let mut partitions = Vec::new();
    partitions.try_reserve_exact(1).map_err(|_| refusal())?;
    if partitions.capacity() != 1 {
        return Err(refusal());
    }
    partitions.push(partition);
    // StreamingTable has no admitted provider statistics and applies projection
    // only AFTER our full-schema source reads. COUNT therefore decodes real rows.
    let provider = Arc::new(
        StreamingTable::try_new(values.schema().clone(), partitions).map_err(|_| refusal())?,
    );
    let validation = Mutex::new(Some(validation));
    drop(validation.lock().map_err(|_| refusal())?);
    let data_values = RetainedValueOwner::from_arc(values.clone());
    let (value_owner, metadata, metadata_vector) = match &tables_session {
        Some(session) => {
            let tables = crate::metadata_tables::bind(session, &planning)?;
            let [timeline, properties, files] = tables.values;
            let owner = combined_value_owner([data_values, timeline, properties, files], &planning)
                .map_err(|_| refusal())?;
            (owner, tables.tables, Some(tables.vector))
        }
        None => (data_values, Vec::new(), None),
    };
    drop(tables_session);
    let guard = Arc::new(Guard {
        validation,
        scope,
        drain,
        value_owner,
        _metadata_vector: metadata_vector,
        _provider_payment: payment,
        _original: guard_permit,
        _failure_copy: failure_copy,
    });
    let source_revision = guard.scope.get().session.source_revision.clone();
    let revision_id = wire_revision(&source_revision);
    Ok(LocalBinding {
        table: QueryTable {
            provider,
            metadata,
            source_revision,
            revision_id,
            binding_profile_id: if is_mor {
                "target.hudi.mor-held-v6.v1"
            } else {
                "target.hudi.cow-held-v6.v1"
            },
            guard,
        },
        slice,
        original_planning: planning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_wire_revision_matches_canonical_sdk_and_actual_layout_quote() {
        for source in [
            format!("hudi-cow-recipe-sha256:{}", "a".repeat(64)),
            format!("hudi-metadata-sha256:{}", "b".repeat(64)),
            "valid_revision-1".to_owned(),
        ] {
            let expected = prisena_plugin_sdk::plugin_support::query_revision(&source);
            let (actual, peak, reallocations) =
                crate::test_alloc::measure(|| wire_revision(&source));
            assert_eq!(actual, expected);
            assert!(prisena_format_plugin_contract::grpc::valid_wire_id(
                &actual, 160
            ));
            assert!(peak <= source.len().max(33));
            assert_eq!(reallocations, 0);
            assert!(source.len() + peak <= revision_storage_bytes(source.len()).unwrap());
        }
    }
    #[test]
    fn mor_source_limits_share_planning_and_two_execution_windows_without_renewal() {
        let p = super::super::mor_policy::Planning {
            bytes: 111,
            metadata_reads: 17,
        };
        let w = super::super::mor_scan::WorkingBudget {
            bytes: 222,
            metadata_reads: 19,
            data_reads: 23,
            total_reads: 42,
        };
        let limits = compose_mor_limits(p, w).unwrap();
        assert_eq!(limits.planning_bytes, 111);
        assert_eq!(limits.working_bytes, 222);
        assert_eq!(limits.reads.metadata_bytes, 55);
        assert_eq!(limits.reads.data_bytes, 46);
        assert_eq!(limits.reads.total_bytes, 101);
        assert_eq!(
            limits.reads.total_bytes,
            limits.reads.metadata_bytes + limits.reads.data_bytes,
        );
        for overflow in [
            super::super::mor_scan::WorkingBudget {
                metadata_reads: u64::MAX,
                ..w
            },
            super::super::mor_scan::WorkingBudget {
                data_reads: u64::MAX,
                ..w
            },
            super::super::mor_scan::WorkingBudget {
                total_reads: u64::MAX,
                ..w
            },
        ] {
            assert!(compose_mor_limits(p, overflow).is_err());
        }
        assert!(
            compose_mor_limits(
                super::super::mor_policy::Planning {
                    metadata_reads: u64::MAX,
                    ..p
                },
                w,
            )
            .is_err()
        );
    }
    #[test]
    fn source_byte_axes_and_helper_static_categories_remain_actionable() {
        for (axis, subject) in [
            (ReadByteAxis::Metadata, "metadata-bytes"),
            (ReadByteAxis::Data, "data-bytes"),
            (ReadByteAxis::Total, "total-bytes"),
        ] {
            let failure = refusal_failure(TableReadRefusal::ByteLimit(axis));
            assert_eq!(failure.code, "hudiSourceByteLimit");
            assert_eq!(failure.subject, subject);
            assert!(failure.diagnostic().is_none());
        }
        for (error, code, axis) in [
            (
                PhysicalError::Unsupported("compression"),
                "hudiUnsupportedPhysical",
                "compression",
            ),
            (
                PhysicalError::Invalid("page-crc"),
                "hudiMalformedPhysical",
                "physical-values",
            ),
            (
                PhysicalError::Limit("pages"),
                "hudiQueryBudgetExceeded",
                "pages",
            ),
        ] {
            let failure = physical_failure(error);
            assert_eq!(failure.code, code);
            assert_eq!(failure.subject, axis);
            assert!(failure.diagnostic().is_none());
            assert!(failure.code.capacity() <= 96 && failure.subject.capacity() <= 96);
        }
    }
    #[test]
    fn final_dispatch_checks_actual_runtime_id_without_retaining_a_handle() {
        let a = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let b = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let aid = a.handle().id();
        let bid = b.handle().id();
        assert!(!on_actual_runtime(aid));
        {
            let _entered = a.enter();
            assert!(on_actual_runtime(aid));
            assert!(!on_actual_runtime(bid));
        }
        {
            let _entered = b.enter();
            assert!(on_actual_runtime(bid));
            assert!(!on_actual_runtime(aid));
        }
    }
}
