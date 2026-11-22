//! One held Parquet data file's checked footer, read by the current local
//! LiveRead callback (`paimon.physical`) and drawn by the shared footer leaf
//! (ADR-0233).
//!
//! The callback admits one P on its actual Task. The SDK read controls, the
//! Required verification attempts, every footer read, the neutral helper's
//! working requests and every page request pay from it before they are made.
//! Only Metadata ranges of the selected held member are read; no Column Chunk,
//! provider, row, path reopen or Open control is used. The encoded page is
//! written to the separate LiveRead result receiver, and the read is fenced by
//! the final Required verification before the result is minted.
use super::{PaimonAdapter, PaimonSession};
use bytes::Bytes;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterLocalSourceForm, AdapterResult, JobExecutionContext,
    PayloadMemoryError,
};
use prisena_model::document::{
    DocumentPageResultV1, LinkTarget, MAX_REQUEST_BYTES, OperationRef, PageDescriptor, Value,
};
use prisena_parquet_admission::physical::{
    self, ExactRangeSource, PhysicalControl, PhysicalError, PhysicalLimits, RangeLimits,
    RangePurpose,
};
use prisena_parquet_footer_document::{
    self as footer, FooterPage, Model, Navigator, Payer, RequestKind, Section, Subject,
};
use prisena_plugin_sdk::adapter::LocalLiveReadContext;
use prisena_plugin_sdk::local_table::{
    TABLE_READ_QUANTUM, TableMemberId,
    query_reads::{
        QueryReadLimits, QueryTableReads, TableReadClass, TableReadError, TableReadRefusal,
    },
};
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease, QueryPlanningOwner};
use prisena_plugin_sdk::session_store::CoveredSession;
use serde::{Deserialize, Serialize};
use std::{alloc::Layout, error::Error, fmt, io, mem::size_of, ops::Range};

const SUBJECT: &str = "paimon-physical-footer";
const FUNCTION: &str = "paimon.physical";
/// The requests one link makes: its request map, that map's validation
/// scratch, id, title, kind, icon, function and the descriptor's Box, and a
/// data file page action's own label and icon.
const LINK_REQUESTS: usize = 10;
/// A page's requests: the builder's own, its links', its id and its envelope.
const REQUESTS: usize = footer::MAX_REQUESTS + footer::MAX_LINKS * LINK_REQUESTS + 2;
/// The longest private request, every selector at u32 max and a 128-byte
/// revision; a test holds it.
const MAX_OPERATION_BYTES: usize = 256;
const KEYS: [&str; 6] = [
    "entry", "section", "offset", "rowGroup", "column", "revision",
];
const KIND: &str = "Data file";
const NAVIGATION: &str = "Parquet footer";
const NAVIGATION_ICON: &str = "tableDataFile";
/// The data file page's ways back (D21): the table's page for the file's
/// manifest entry, and the file's own rows when that page offers them.
const ENTRY: &str = "Manifest entry";
const PAGE_FUNCTION: &str = "paimon.page";
const ROWS: &str = "Preview data";
const ROWS_ICON: &str = "preview";
const PREVIEW_FUNCTION: &str = "paimon.preview";

/// The selected held data file and footer page.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct FooterRequest {
    /// The data file's manifest entry ordinal, as the Data files page lists it.
    entry: u32,
    #[serde(default)]
    section: Section,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    row_group: Option<u32>,
    #[serde(default)]
    column: Option<u32>,
    revision: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Load<'a> {
    entry: u32,
    section: Section,
    offset: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    row_group: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<u32>,
    revision: &'a str,
}

#[track_caller]
fn refused(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("paimonPhysicalFooterRefused", subject)
}

fn add(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or_else(|| refused("arithmetic"))
}

/// Why a footer read stopped: the SDK read, this P, the Job, or a refusal.
#[derive(Debug)]
enum Cause {
    Table(TableReadError),
    Funding(FundingError),
    Canceled,
    Refused(&'static str),
}
impl fmt::Display for Cause {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Paimon held footer read interrupted")
    }
}
impl Error for Cause {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Table(error) => Some(error),
            Self::Funding(error) => Some(error),
            Self::Canceled | Self::Refused(_) => None,
        }
    }
}

/// The first cause as the operation's failure, its original code kept.
fn failure(cause: Cause) -> AdapterFailure {
    match cause {
        Cause::Canceled => AdapterFailure::canceled(),
        // A source error carries the SDK's own failure, such as a Required
        // member's change.
        Cause::Table(error) => match (error.adapter_failure(), error.refusal()) {
            (Some(original), _) => original.clone(),
            (_, Some(TableReadRefusal::SourceChanged)) => {
                AdapterFailure::new("sourceChanged", SUBJECT).with_static_developer_detail(
                    "The held Paimon member ended before its witnessed length",
                )
            }
            (_, Some(TableReadRefusal::Funding(error))) => failure(Cause::Funding(error)),
            _ if error.io_error().is_some() => AdapterFailure::new("sourceReadFailed", SUBJECT),
            _ => refused("held-footer-read"),
        },
        Cause::Funding(FundingError::Capacity) => {
            AdapterFailure::new("queryMemoryExhausted", SUBJECT)
        }
        Cause::Funding(FundingError::ResourceContext) => {
            AdapterFailure::new("queryAccountInvalid", SUBJECT)
        }
        Cause::Funding(_) => AdapterFailure::new("paimonBudgetExceeded", SUBJECT),
        Cause::Refused(subject) => refused(subject),
    }
}

fn physical_failure(error: PhysicalError<Cause>) -> AdapterFailure {
    match error {
        PhysicalError::Interrupted(cause)
        | PhysicalError::Footer(prisena_parquet_admission::FooterError::Interrupted(cause)) => {
            failure(cause)
        }
        _ => refused("checked-footer"),
    }
}

fn memory(error: PayloadMemoryError) -> AdapterFailure {
    match error {
        PayloadMemoryError::Canceled => AdapterFailure::canceled(),
        PayloadMemoryError::OperationMemoryLimit => AdapterFailure::operation_memory_limit(),
        _ => AdapterFailure::new("paimonPhysicalResultRefused", SUBJECT),
    }
}

/// Request decoding's three dynamic families: escaped-string scratch (<=4n),
/// the retained revision (<=n), and one serde error message, debug-escaped
/// and geometrically formatted (<=5(6n+fixed)): 36n plus the error owner.
fn decode_bytes(n: usize) -> Result<usize, AdapterFailure> {
    let fixed = "unknown field ``, expected one of ".len()
        + KEYS.iter().map(|key| key.len() + 4).sum::<usize>();
    let error = size_of::<Box<str>>() + size_of::<io::Error>() + 3 * size_of::<usize>() + 4 * 15;
    add(
        add(
            error,
            5 * fixed + "privateSchemaMismatch".len() + SUBJECT.len(),
        )?,
        n.checked_mul(36)
            .ok_or_else(|| refused("decode-arithmetic"))?,
    )
}

/// One request map: serde's SerializeStruct of at most six fields, either one
/// BTree leaf (the full internal-node upper also covers it) or an IndexMap of
/// six entries and eight raw buckets, with its key, section and revision
/// Strings and five decimal Strings an arbitrary-precision Number would make.
fn map_bytes(revision: usize) -> usize {
    let a = Layout::new::<serde_json::Value>()
        .align()
        .max(Layout::new::<String>().align())
        .max(8);
    let entry = size_of::<String>() + size_of::<serde_json::Value>() + 8 + 4 * (a - 1);
    let tree = 12 + 12 * size_of::<usize>() + 4 * (a - 1) + 11 * entry;
    let ordered = 6 * entry + 8 * (size_of::<usize>() + 1) + 16 + 2 * (a - 1);
    let keys = KEYS.iter().map(|key| key.len()).sum::<usize>();
    tree.max(ordered) + keys + "columnChunk".len() + revision + 5 * 10
}

/// The first error's storage: one model, JSON or IO classification, its
/// native copy and its message Box. No source text or error chain is kept.
fn error_bytes() -> usize {
    size_of::<prisena_model::document::DocumentError>()
        + 4 * (96 + 128 + 32)
        + size_of::<io::Error>()
        + size_of::<Box<str>>()
        + size_of::<[usize; 8]>()
}

/// The largest one request: the builder's, a request map at the longest
/// revision, the validator's scratch or a descriptor.
fn largest() -> usize {
    footer::MAX_REQUEST_BYTES
        .max(map_bytes(128))
        .max(4 * MAX_OPERATION_BYTES)
        .max(size_of::<PageDescriptor>())
}

/// The page model's prior P admission: a ceiling to admit, never credit.
fn model_upper() -> Result<usize, AdapterFailure> {
    footer::upper_bytes::<PlanningLease>(REQUESTS, largest(), error_bytes())
        .ok_or_else(|| refused("arithmetic"))
}

/// This read's original P, one request at a time, under the Job's
/// cancellation and the SDK read's first failure.
struct Funding<'a> {
    planning: &'a QueryPlanningOwner,
    reads: &'a QueryTableReads,
    context: &'a JobExecutionContext,
}
impl Funding<'_> {
    fn check(&self) -> Result<(), Cause> {
        if self.context.is_cancelled() {
            self.reads.request_close();
            return Err(Cause::Canceled);
        }
        match self.reads.first_failure() {
            Some(error) => Err(Cause::Table(error)),
            None => Ok(()),
        }
    }
}
impl Payer for Funding<'_> {
    type Lease = PlanningLease;
    type Error = AdapterFailure;
    fn reserve(&self, _: RequestKind, bytes: usize) -> Result<PlanningLease, AdapterFailure> {
        self.check().map_err(failure)?;
        self.planning
            .reserve(bytes)
            .map_err(|error| failure(Cause::Funding(error)))
    }
    fn checkpoint(&self) -> Result<(), AdapterFailure> {
        self.check().map_err(failure)
    }
    fn refused(&self, subject: &'static str) -> AdapterFailure {
        refused(subject)
    }
}

/// The neutral helper's control: its checkpoints and working requests on the
/// same P.
struct Control<'a>(Funding<'a>);
impl PhysicalControl for Control<'_> {
    type Error = Cause;
    type Permit = PlanningLease;
    fn checkpoint(&mut self) -> Result<(), Cause> {
        self.0.check()
    }
    fn reserve(&mut self, bytes: u64) -> Result<PlanningLease, Cause> {
        self.0.check()?;
        self.0
            .planning
            .reserve(usize::try_from(bytes).map_err(|_| Cause::Refused("footer-request"))?)
            .map_err(Cause::Funding)
    }
}

/// The held member's footer ranges, read as Metadata through the same SDK
/// reads; a Column Chunk read is refused before any I/O.
struct Member<'a> {
    session: &'a CoveredSession<PaimonSession>,
    reads: &'a QueryTableReads,
    context: &'a JobExecutionContext,
    member: TableMemberId,
    length: u64,
}
impl ExactRangeSource for Member<'_> {
    type Error = Cause;
    fn length(&self) -> u64 {
        self.length
    }
    fn read_exact<C: PhysicalControl<Error = Cause>>(
        &self,
        purpose: RangePurpose,
        range: Range<u64>,
        scratch_bytes: u64,
        control: &mut C,
    ) -> Result<Bytes, Cause>
    where
        C::Permit: Send + 'static,
    {
        control.checkpoint()?;
        if purpose != RangePurpose::FramingAndFooter {
            return Err(Cause::Refused("footer-column-chunk"));
        }
        let length = range
            .end
            .checked_sub(range.start)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= TABLE_READ_QUANTUM)
            .ok_or(Cause::Refused("footer-range"))?;
        if range.end > self.length {
            return Err(Cause::Refused("footer-extent"));
        }
        let scratch =
            usize::try_from(scratch_bytes).map_err(|_| Cause::Refused("footer-scratch"))?;
        if scratch < QueryTableReads::read_storage_bytes(length).map_err(Cause::Table)? {
            return Err(Cause::Refused("footer-scratch"));
        }
        let bytes = self
            .reads
            .planning()
            .read_member(
                &self.session.source,
                self.member,
                range,
                TableReadClass::Metadata,
                scratch,
                self.context,
            )
            .map_err(Cause::Table)?;
        control.checkpoint()?;
        Ok(bytes)
    }
}

/// The page id names the data file, the section, the Row Group, the Column
/// Chunk and the window, so one window never replaces another.
fn id<P: Payer>(
    model: &mut Model<'_, P>,
    entry: u32,
    page: FooterPage,
) -> Result<String, P::Error> {
    model.format(format_args!(
        "paimon-held-data-{entry}-{}-rg-{}-col-{}-window-{}",
        page.section().name(),
        page.row_group().unwrap_or(u32::MAX),
        page.column().unwrap_or(u32::MAX),
        page.offset()
    ))
}

/// Page ids and `paimon.physical` links of one held data file, and whether
/// its Data file page offers the file's own rows.
struct Links<'r> {
    request: &'r FooterRequest,
    rows: bool,
    /// The held file's relative path, which titles its Data file page.
    path: &'r str,
}
impl Links<'_> {
    /// The table's page for this file's manifest entry, as the Data files
    /// listing opens it: the same id, title and request, so the Workbench
    /// keeps one page.
    fn entry<P: Payer<Error = AdapterFailure>>(
        &self,
        model: &mut Model<'_, P>,
    ) -> Result<LinkTarget, AdapterFailure> {
        let entry = self.request.entry;
        // Five fields of the six a request map is priced for.
        let map = map_bytes(0);
        model.pay(RequestKind::Map, map)?;
        model.validation(4 * MAX_OPERATION_BYTES)?;
        let request = model.construct(RequestKind::Map, map, || {
            serde_json::to_value(super::document::file_request(entry))
                .map_err(|_| refused("request"))
        })?;
        // Titled as the Data files page titles it (`document::file_title`).
        let title = match super::document::named(super::document::file_name(self.path)) {
            Some(name) => model.text(name)?,
            None => model.format(format_args!("Data file #{entry}"))?,
        };
        let descriptor = PageDescriptor {
            id: model.format(format_args!("paimon-files-item-{entry}"))?,
            title,
            kind: Some(model.text(KIND)?),
            icon: Some(model.text(NAVIGATION_ICON)?),
            breadcrumbs: Vec::new(),
            load: OperationRef::with_request(model.text(PAGE_FUNCTION)?, request),
        };
        Ok(LinkTarget::DeferredPage {
            page: model.boxed(descriptor)?,
        })
    }
    /// This file's own rows, as its Data file page offers them (S6e).
    fn rows<P: Payer<Error = AdapterFailure>>(
        &self,
        model: &mut Model<'_, P>,
    ) -> Result<LinkTarget, AdapterFailure> {
        let entry = self.request.entry;
        let map = map_bytes(0);
        model.pay(RequestKind::Map, map)?;
        model.validation(4 * MAX_OPERATION_BYTES)?;
        let request = model.construct(RequestKind::Map, map, || {
            Ok(serde_json::json!({ "entry": entry }))
        })?;
        Ok(LinkTarget::rows(OperationRef::with_request(
            model.text(PREVIEW_FUNCTION)?,
            request,
        )))
    }
}
impl<P: Payer<Error = AdapterFailure>> Navigator<P> for Links<'_> {
    fn page_id(
        &self,
        model: &mut Model<'_, P>,
        page: FooterPage,
    ) -> Result<String, AdapterFailure> {
        id(model, self.request.entry, page)
    }
    fn target(
        &self,
        model: &mut Model<'_, P>,
        page: FooterPage,
        title: &str,
        kind: &str,
        icon: &str,
    ) -> Result<LinkTarget, AdapterFailure> {
        let map = map_bytes(self.request.revision.len());
        model.pay(RequestKind::Map, map)?;
        // The validator serializes this request once.
        model.validation(4 * MAX_OPERATION_BYTES)?;
        let load = Load {
            entry: self.request.entry,
            section: page.section(),
            offset: page.offset(),
            row_group: page.row_group(),
            column: page.column(),
            revision: &self.request.revision,
        };
        let request = model.construct(RequestKind::Map, map, || {
            serde_json::to_value(load).map_err(|_| refused("request"))
        })?;
        let descriptor = PageDescriptor {
            id: id(model, self.request.entry, page)?,
            title: model.text(title)?,
            kind: Some(model.text(kind)?),
            icon: Some(model.text(icon)?),
            breadcrumbs: Vec::new(),
            load: OperationRef::with_request(model.text(FUNCTION)?, request),
        };
        Ok(LinkTarget::DeferredPage {
            page: model.boxed(descriptor)?,
        })
    }
    fn member_links(
        &self,
        model: &mut Model<'_, P>,
        room: usize,
        actions: &mut Vec<Value>,
    ) -> Result<(), AdapterFailure> {
        let room = room.min(actions.capacity());
        // The file's own rows first, as its Data file page offers them.
        if self.rows && actions.len() < room {
            let target = self.rows(model)?;
            actions.push(Value::icon_link(
                model.text(ROWS)?,
                target,
                model.text(ROWS_ICON)?,
            ));
        }
        // Then back to the table's page for its manifest entry (D21).
        if actions.len() < room {
            let target = self.entry(model)?;
            actions.push(Value::icon_link(
                model.text(ENTRY)?,
                target,
                model.text(NAVIGATION_ICON)?,
            ));
        }
        Ok(())
    }
}

/// The encoded length, counted on serde's direct write path without
/// allocating, for the receiver's exact output quote.
fn encoded_len(value: &DocumentPageResultV1) -> Result<usize, AdapterFailure> {
    struct Count(usize);
    impl io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_add(bytes.len())
                .ok_or_else(|| io::Error::from(io::ErrorKind::Other))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    serde_json::to_writer(&mut count, value).map_err(|_| refused("encode"))?;
    Ok(count.0)
}

/// The Data files page's link from a held data file to its footer.
pub(super) fn navigation(session: &PaimonSession, entry: usize) -> Option<Value> {
    let bindings = session.rows.bindings()?;
    bindings
        .files
        .iter()
        .any(|file| file.entry_index == entry)
        .then_some(())?;
    let entry = u32::try_from(entry).ok()?;
    let request = serde_json::to_value(Load {
        entry,
        section: Section::File,
        offset: 0,
        row_group: None,
        column: None,
        revision: &session.overview.source_revision,
    })
    .ok()?;
    Some(Value::icon_link(
        NAVIGATION,
        LinkTarget::DeferredPage {
            page: Box::new(PageDescriptor {
                id: format!(
                    "paimon-held-data-{entry}-file-rg-{}-col-{}-window-0",
                    u32::MAX,
                    u32::MAX
                ),
                title: NAVIGATION.to_owned(),
                kind: Some(KIND.to_owned()),
                icon: Some(NAVIGATION_ICON.to_owned()),
                breadcrumbs: Vec::new(),
                load: OperationRef::with_request(FUNCTION, request),
            }),
        },
        NAVIGATION_ICON,
    ))
}

pub(super) fn execute(
    adapter: &PaimonAdapter,
    job: AdapterJob,
    context: JobExecutionContext,
    actual: LocalLiveReadContext<'_>,
) -> Result<AdapterResult, AdapterFailure> {
    if job.operation_key != "paimon.physical.v1" {
        return Err(refused("operation"));
    }
    // Framework request bytes already belong to the current operation. Reject
    // outside the existing Document OperationRef contract before decoding.
    if job.private_request.len() > MAX_REQUEST_BYTES {
        return Err(refused("request-size"));
    }
    actual.with_current_default_state(|_| ()).map_err(|error| {
        AdapterFailure::new("localExecutionInvalid", SUBJECT)
            .with_static_developer_detail(super::local_context_detail(error))
    })?;
    job.local_execution
        .as_ref()
        .filter(|account| account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch))
        .ok_or_else(|| AdapterFailure::new("localExecutionInvalid", SUBJECT))?;
    let id = job
        .session_id
        .as_deref()
        .ok_or_else(|| AdapterFailure::new("sessionUnavailable", SUBJECT))?;
    let window = job
        .owner
        .window_id
        .as_deref()
        .ok_or_else(|| AdapterFailure::new("sessionUnavailable", SUBJECT))?;
    let session = adapter.sessions.owned(id, Some(window), SUBJECT)?;
    let authority = job
        .source
        .as_ref()
        .ok_or_else(|| AdapterFailure::new("sourceUnavailable", SUBJECT))?;
    if authority.is_remote()
        || authority.local_form() != Some(AdapterLocalSourceForm::TableRoot)
        || authority.source_reference() != session.source_reference
    {
        return Err(AdapterFailure::new("sessionSourceMismatch", SUBJECT));
    }
    session.source.bind_current_source(authority)?;
    let bindings = session
        .rows
        .bindings()
        .ok_or_else(|| refused("held-data-files"))?;
    context.authorize_read_attempt()?;
    let receiver = context
        .live_read_result_receiver()
        .ok_or_else(|| AdapterFailure::new("resultReceiverUnavailable", SUBJECT))?;
    if receiver.frozen_bounds().payload_bytes != job.result_policy.payload_bytes {
        return Err(refused("frozen-result-bounds"));
    }
    // The P admission: the SDK read controls, two Required verification
    // attempts (one remembered earlier failure overlapping the final), the
    // helper's inherited joint working ceiling, the page model's upper and the
    // raw request. Every later request still pays its own bytes first.
    let required = QueryTableReads::required_verification_attempt_bytes(&session.source)
        .map_err(|error| failure(Cause::Table(error)))?;
    let total = add(
        add(
            add(
                QueryPlanningOwner::control_bytes()
                    .map_err(|error| failure(Cause::Funding(error)))?,
                QueryTableReads::control_bytes().map_err(|error| failure(Cause::Table(error)))?,
            )?,
            add(
                required
                    .checked_mul(2)
                    .ok_or_else(|| refused("arithmetic"))?,
                usize::try_from(PhysicalLimits::default().max_working_bytes)
                    .map_err(|_| refused("arithmetic"))?,
            )?,
        )?,
        add(model_upper()?, decode_bytes(job.private_request.len())?)?,
    )?;
    // As the append reader's admission: no room on the actual pool is the
    // Query's memory, never a source failure.
    let planning = QueryPlanningOwner::admit(actual.task_context, total).map_err(|error| {
        let detail = super::append_read::pool_admission_detail(error);
        AdapterFailure::new("queryMemoryExhausted", SUBJECT).with_static_developer_detail(detail)
    })?;
    // Decode after the same original P exists; it pays its own scratch first.
    let decode = planning
        .reserve(decode_bytes(job.private_request.len())?)
        .map_err(|error| failure(Cause::Funding(error)))?;
    let request: FooterRequest = super::request(&job.private_request, SUBJECT)?;
    if request.revision != session.overview.source_revision || request.revision.len() > 128 {
        return Err(
            AdapterFailure::new("sourceChanged", "paimon-physical-revision")
                .with_static_developer_detail(
                    "The requested footer revision differs from the Paimon Session revision",
                ),
        );
    }
    let selected = FooterPage::from_parts(
        request.section,
        request.offset,
        request.row_group,
        request.column,
    )
    .ok_or_else(|| refused("selector"))?;
    let file = bindings
        .files
        .iter()
        .find(|file| file.entry_index == request.entry as usize)
        .ok_or_else(|| refused("unknown-held-data-file"))?;
    // All selectors have passed with no Required or member I/O. The binding's
    // extent must be the capture's own; a later change on disk is found by
    // the reads and the Required verification.
    if session.source.member_size(file.member)? != file.witness.length {
        return Err(AdapterFailure::new(
            "sourceChanged",
            "paimon-physical-extent",
        ));
    }
    let metadata = prisena_parquet_admission::FooterLimits::default().max_input_bytes as u64 + 12;
    let reads = QueryTableReads::new(
        &session.source,
        planning.clone(),
        actual.task_context,
        QueryReadLimits {
            metadata_bytes: metadata,
            data_bytes: 0,
            total_bytes: metadata,
        },
    )
    .map_err(|error| failure(Cause::Table(error)))?;
    let outcome = (|| {
        reads
            .verify_required(&session.source, &context)
            .map_err(|error| failure(Cause::Table(error)))?;
        let prepared = physical::prepare_ranges(
            Member {
                session: &session,
                reads: &reads,
                context: &context,
                member: file.member,
                length: file.witness.length,
            },
            (),
            RangeLimits::bounded_columns(),
            &mut Control(Funding {
                planning: &planning,
                reads: &reads,
                context: &context,
            }),
        )
        .map_err(physical_failure)?;
        let read = reads.snapshot();
        context.check_cancelled()?;
        let funding = Funding {
            planning: &planning,
            reads: &reads,
            context: &context,
        };
        let mut model = Model::new(&funding, REQUESTS, largest(), error_bytes())?;
        let links = Links {
            request: &request,
            rows: super::append_preview::file_rows(&session.rows, &session.inspection),
            path: &file.relative_path,
        };
        let subject = Subject {
            name: &file.relative_path,
            kind: KIND,
            read: [read.metadata_delivered, read.data_delivered],
        };
        let page = footer::build(
            &mut model,
            &links,
            prepared.footer_evidence(),
            &subject,
            selected,
        )?;
        let value = model.envelope(page)?;
        // No Arrow/schema/FD/source alias enters this owned model.
        drop(prepared);
        context.check_cancelled()?;
        model.validate(&value)?;
        let length = encoded_len(&value)?;
        if length as u64 > receiver.frozen_bounds().payload_bytes {
            return Err(AdapterFailure::new("resultTooLarge", SUBJECT));
        }
        let quote = receiver.encoded_bytes_quote(length).map_err(memory)?;
        let permit = receiver.reserve(quote).map_err(memory)?;
        let mut writer = receiver
            .writer(&context, permit, length)
            .map_err(|error| memory(error.error()))?;
        serde_json::to_writer(&mut writer, &value).map_err(|_| match writer.failure() {
            Some(error) => memory(error),
            None => refused("encode")
                .with_static_developer_detail("Could not serialize the Paimon footer page as JSON"),
        })?;
        // The model's leases outlive every value they paid for.
        drop(value);
        drop(model);
        Ok::<_, AdapterFailure>(writer)
    })();
    reads.request_close();
    let fence = actual.runtime.block_on(async {
        reads
            .close()?
            .wait()
            .await?
            .verify_final(&session.source, &context)
    });
    // The first real body error wins; even then the reads were drained.
    let writer = outcome?;
    let fence = fence.map_err(|error| failure(Cause::Table(error)))?;
    let snapshot = fence.snapshot();
    if snapshot.data_delivered != 0
        || snapshot.metadata_in_flight != 0
        || snapshot.data_in_flight != 0
    {
        return Err(refused("source-account"));
    }
    drop(reads);
    drop(decode);
    drop(planning);
    drop(request);
    drop(session);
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
#[path = "footer_tests.rs"]
mod tests;
