//! One held Parquet base file's checked footer, read by the current local
//! LiveRead callback (`hudi.physical`) and drawn by the shared footer leaf
//! (ADR-0233).
//!
//! The callback admits one P on its actual Task. The SDK read controls, the
//! Required verification attempts, every footer read, the neutral helper's
//! working requests and every page request pay from it before they are made.
//! Only Metadata ranges of the selected held base member are read, under the
//! helper's Hudi v6 footer profile; no Column Chunk, log file, provider, row,
//! path reopen or Open control is used. The encoded page is written to the
//! separate LiveRead result receiver, and the read is fenced by the final
//! Required verification before the result is minted.
use super::{HudiAdapter, HudiSession, cow_capture::CowScope};
use bytes::Bytes;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterLocalSourceForm, AdapterResult, JobExecutionContext,
    PayloadMemoryError,
};
use prisena_hudi::commit::mor::WrittenMemberKind;
use prisena_model::document::{
    DocumentPageResultV1, LinkTarget, MAX_REQUEST_BYTES, OperationRef, PageDescriptor, Value,
};
use prisena_parquet_admission::physical::{
    self, ExactRangeSource, PhysicalControl, PhysicalError, PhysicalLimits, PhysicalOptions,
    RangeLimits, RangePurpose,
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
use prisena_plugin_sdk::plugin_support::decode;
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease, QueryPlanningOwner};
use prisena_plugin_sdk::session_store::CoveredSession;
use serde::{Deserialize, Serialize};
use std::{alloc::Layout, error::Error, fmt, io, mem::size_of, ops::Range};

const SUBJECT: &str = "hudi-physical-footer";
pub(super) const OPERATION: &str = "hudi.physical.v1";
const FUNCTION: &str = "hudi.physical";
/// The requests one link makes: its request map, that map's validation
/// scratch, id, title, kind, icon, function and the descriptor's Box, and a
/// data file page action's own label and icon.
const LINK_REQUESTS: usize = 10;
/// A page's requests: the builder's own, its links', its id and its envelope.
const REQUESTS: usize = footer::MAX_REQUESTS + footer::MAX_LINKS * LINK_REQUESTS + 2;
/// The longest private request, every selector at u32 max and a 128-byte
/// revision; a test holds it.
const MAX_OPERATION_BYTES: usize = 256;
/// Every Hudi Revision is a short prefix and one SHA256 hex digest.
const MAX_REVISION_BYTES: usize = 128;
const KEYS: [&str; 6] = [
    "file", "section", "offset", "rowGroup", "column", "revision",
];
const KIND: &str = "Data file";
/// The way into a held base file's footer, on the pages that list the file.
pub(super) const NAVIGATION: &str = "Parquet footer";
const NAVIGATION_ICON: &str = "tableDataFile";
/// The data file page's ways back (D21): a COW slice's rows and its page, or
/// the MOR associations that list the base member.
const SLICE: &str = "File slice";
const SLICE_ICON: &str = "fileSlice";
const ASSOCIATIONS: &str = "Base and log associations";
const ROWS: &str = "Preview data";
const ROWS_ICON: &str = "preview";
const PREVIEW_FUNCTION: &str = "hudi.preview";

/// The selected held base file and footer page.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FooterRequest {
    /// The base file's ordinal in the captured physical inventory, as the
    /// evidence pages list it.
    file: u32,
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
    file: u32,
    section: Section,
    offset: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    row_group: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    column: Option<u32>,
    revision: &'a str,
}

fn refused(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiPhysicalFooterRefused", subject)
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
        f.write_str("Hudi held footer read interrupted")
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
                    "The held Hudi member ended before its witnessed length",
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
        Cause::Funding(_) => AdapterFailure::new("hudiBudgetExceeded", SUBJECT),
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
        _ => AdapterFailure::new("hudiPhysicalResultRefused", SUBJECT),
    }
}

/// A closed private request: an object, decoded with no fallback.
fn request(bytes: &[u8]) -> Result<FooterRequest, AdapterFailure> {
    if bytes
        .iter()
        .find(|byte| !matches!(byte, b' ' | b'\r' | b'\n' | b'\t'))
        != Some(&b'{')
    {
        return Err(AdapterFailure::new("privateSchemaMismatch", SUBJECT));
    }
    decode(bytes, SUBJECT)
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
        .max(map_bytes(MAX_REVISION_BYTES))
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
    session: &'a CoveredSession<HudiSession>,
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

/// The page id names the base file, the section, the Row Group, the Column
/// Chunk and the window, so one window never replaces another.
fn id<P: Payer>(model: &mut Model<'_, P>, file: u32, page: FooterPage) -> Result<String, P::Error> {
    model.format(format_args!(
        "hudi-held-data-{file}-{}-rg-{}-col-{}-window-{}",
        page.section().name(),
        page.row_group().unwrap_or(u32::MAX),
        page.column().unwrap_or(u32::MAX),
        page.offset()
    ))
}

/// Page ids and `hudi.physical` links of one held base file, and where its
/// data file page leads back to.
struct Links<'r> {
    request: &'r FooterRequest,
    back: Option<Back>,
}
impl Links<'_> {
    /// A COW slice's own rows, as its page offers them (S6d2).
    fn slice_rows<P: Payer<Error = AdapterFailure>>(
        &self,
        model: &mut Model<'_, P>,
        slice: usize,
    ) -> Result<LinkTarget, AdapterFailure> {
        let map = map_bytes(0);
        model.pay(RequestKind::Map, map)?;
        model.validation(4 * MAX_OPERATION_BYTES)?;
        let request = model.construct(RequestKind::Map, map, || {
            Ok(serde_json::json!({ "slice": slice }))
        })?;
        Ok(LinkTarget::rows(OperationRef::with_request(
            model.text(PREVIEW_FUNCTION)?,
            request,
        )))
    }
    /// One action that opens an inline page of the Open's Document.
    fn page<P: Payer<Error = AdapterFailure>>(
        model: &mut Model<'_, P>,
        id: std::fmt::Arguments<'_>,
        label: &str,
        icon: &str,
    ) -> Result<Value, AdapterFailure> {
        let target = LinkTarget::Page {
            page_id: model.format(id)?,
        };
        Ok(Value::icon_link(
            model.text(label)?,
            target,
            model.text(icon)?,
        ))
    }
}
impl<P: Payer<Error = AdapterFailure>> Navigator<P> for Links<'_> {
    fn page_id(
        &self,
        model: &mut Model<'_, P>,
        page: FooterPage,
    ) -> Result<String, AdapterFailure> {
        id(model, self.request.file, page)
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
            file: self.request.file,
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
            id: id(model, self.request.file, page)?,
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
        match self.back {
            Some(Back::Slice { ordinal, page }) => {
                // The slice's own rows first, as its page offers them.
                if actions.len() < room {
                    let target = self.slice_rows(model, ordinal)?;
                    actions.push(Value::icon_link(
                        model.text(ROWS)?,
                        target,
                        model.text(ROWS_ICON)?,
                    ));
                }
                if actions.len() < room {
                    let window = ordinal / super::document::COW_CATALOG_WINDOW
                        * super::document::COW_CATALOG_WINDOW;
                    actions.push(if page {
                        Self::page(
                            model,
                            format_args!("cow-slice-{ordinal}"),
                            SLICE,
                            SLICE_ICON,
                        )?
                    } else {
                        Self::page(
                            model,
                            format_args!("cow-slices-{window}"),
                            SLICE,
                            SLICE_ICON,
                        )?
                    });
                }
            }
            Some(Back::Associations { ordinal }) if actions.len() < room => {
                let window = ordinal / super::document::MOR_ASSOCIATION_WINDOW
                    * super::document::MOR_ASSOCIATION_WINDOW;
                actions.push(Self::page(
                    model,
                    format_args!("mor-associated-{window}"),
                    ASSOCIATIONS,
                    NAVIGATION_ICON,
                )?);
            }
            Some(Back::Associations { .. }) | None => {}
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

/// A held base file's link to its footer, drawn at Open on the pages that
/// list the file: `file` is its ordinal in the captured physical inventory.
pub(super) fn link(file: usize, revision: &str) -> Result<Value, AdapterFailure> {
    Ok(Value::icon_link(
        NAVIGATION,
        LinkTarget::DeferredPage {
            page: Box::new(descriptor(file, revision)?),
        },
        NAVIGATION_ICON,
    ))
}

/// The footer page of held base file `file`, as a [`link`] opens it and a
/// slice's rows annotation names it.
pub(super) fn descriptor(file: usize, revision: &str) -> Result<PageDescriptor, AdapterFailure> {
    let file = u32::try_from(file).map_err(|_| refused("link-file"))?;
    if revision.len() > MAX_REVISION_BYTES {
        return Err(refused("link-revision"));
    }
    let request = serde_json::to_value(Load {
        file,
        section: Section::File,
        offset: 0,
        row_group: None,
        column: None,
        revision,
    })
    .map_err(|_| refused("link-request"))?;
    Ok(PageDescriptor {
        id: format!(
            "hudi-held-data-{file}-file-rg-{}-col-{}-window-0",
            u32::MAX,
            u32::MAX
        ),
        title: NAVIGATION.to_owned(),
        kind: Some(KIND.to_owned()),
        icon: Some(NAVIGATION_ICON.to_owned()),
        breadcrumbs: Vec::new(),
        load: OperationRef::with_request(FUNCTION, request),
    })
}

/// The Open's requested bytes for one [`link`]: its descriptor's Box, every
/// String of the link and its descriptor, and its request map at the longest
/// revision. The Document quotes add it once per held base file they link;
/// it also covers one [`descriptor`].
pub(super) fn link_bytes() -> usize {
    size_of::<PageDescriptor>()
        + "hudi-held-data--file-rg--col--window-0".len()
        + 3 * u32::MAX.ilog10() as usize
        + 3
        + 2 * NAVIGATION.len()
        + KIND.len()
        + 2 * NAVIGATION_ICON.len()
        + FUNCTION.len()
        + map_bytes(MAX_REVISION_BYTES)
}

/// A held base file: its member, its captured length and its relative path.
struct Held<'s> {
    member: TableMemberId,
    length: u64,
    relative: &'s str,
}

/// The held base file at `file` in the captured physical inventory. A COW
/// recipe holds its selected base files; a MOR candidate its base members,
/// never a log file.
/// Where a held base file's data file page leads back to (D21).
#[derive(Clone, Copy)]
enum Back {
    /// A COW slice: its own rows, and its page when the Open gave it one,
    /// else the Slices window that lists it.
    Slice { ordinal: usize, page: bool },
    /// A MOR base member: the associations window that lists it.
    Associations { ordinal: usize },
}
fn back(session: &HudiSession, file: usize) -> Option<Back> {
    if let Some(candidate) = &session.mor {
        let ordinal = candidate.held.iter().position(|held| {
            matches!(held.kind, WrittenMemberKind::Base) && held.physical_ordinal == file
        })?;
        return Some(Back::Associations { ordinal });
    }
    let CowScope::Frozen(recipe) = &session.cow else {
        return None;
    };
    let ordinal = recipe
        .selection
        .selected()
        .iter()
        .position(|selected| selected.physical_ordinal == file)?;
    Some(Back::Slice {
        ordinal,
        page: session.cow_pages,
    })
}

fn held(session: &HudiSession, file: usize) -> Option<Held<'_>> {
    if let Some(candidate) = &session.mor {
        let base = candidate.held.iter().find(|held| {
            matches!(held.kind, WrittenMemberKind::Base) && held.physical_ordinal == file
        })?;
        return Some(Held {
            member: base.member,
            length: base.observed.length,
            relative: &candidate.physical.get(file)?.relative,
        });
    }
    let CowScope::Frozen(recipe) = &session.cow else {
        return None;
    };
    let selected = recipe
        .selection
        .selected()
        .iter()
        .position(|selected| selected.physical_ordinal == file)?;
    let physical = recipe.physical.get(file)?;
    Some(Held {
        member: *recipe.selected_members.get(selected)?,
        length: physical.witness.length,
        relative: &physical.relative,
    })
}

pub(super) fn execute(
    adapter: &HudiAdapter,
    job: AdapterJob,
    context: JobExecutionContext,
    actual: LocalLiveReadContext<'_>,
) -> Result<AdapterResult, AdapterFailure> {
    if job.operation_key != OPERATION {
        return Err(refused("operation"));
    }
    // Framework request bytes already belong to the current operation. Reject
    // outside the existing Document OperationRef contract before decoding.
    if job.private_request.len() > MAX_REQUEST_BYTES {
        return Err(refused("request-size"));
    }
    actual.with_current_default_state(|_| ()).map_err(|error| {
        AdapterFailure::new("localExecutionInvalid", SUBJECT)
            .with_static_developer_detail(crate::local_context_detail(error))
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
    if job.credential.is_some()
        || authority.is_remote()
        || authority.local_form() != Some(AdapterLocalSourceForm::TableRoot)
    {
        return Err(AdapterFailure::new("unsupportedSource", SUBJECT));
    }
    // As Hudi's Preview and Query binding: the Session's own table root.
    if authority.source_reference() != session.source_reference
        || authority.local_table_root_path() != Some(session.source_root.as_path())
    {
        return Err(AdapterFailure::new(
            "sourceChanged",
            "hudi-physical-binding",
        ));
    }
    session.source.bind_current_source(authority)?;
    context.authorize_read_attempt()?;
    let receiver = context
        .live_read_result_receiver()
        .ok_or_else(|| AdapterFailure::new("resultReceiverUnavailable", SUBJECT))?;
    if receiver.frozen_bounds().payload_bytes != job.result_policy.payload_bytes {
        return Err(refused("frozen-result-bounds"));
    }
    let limits = PhysicalLimits::hudi_v6_cow();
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
                usize::try_from(limits.max_working_bytes).map_err(|_| refused("arithmetic"))?,
            )?,
        )?,
        add(model_upper()?, decode_bytes(job.private_request.len())?)?,
    )?;
    // No room on the actual pool is the read's memory, never a source failure.
    let planning = QueryPlanningOwner::admit(actual.task_context, total)
        .map_err(|_| AdapterFailure::new("queryMemoryExhausted", SUBJECT))?;
    // Decode after the same original P exists; it pays its own scratch first.
    let decode = planning
        .reserve(decode_bytes(job.private_request.len())?)
        .map_err(|error| failure(Cause::Funding(error)))?;
    let request = request(&job.private_request)?;
    if request.revision != session.source_revision || request.revision.len() > MAX_REVISION_BYTES {
        return Err(
            AdapterFailure::new("sourceChanged", "hudi-physical-revision")
                .with_static_developer_detail(
                    "The requested footer revision differs from the Hudi Session revision",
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
    let file =
        held(&session, request.file as usize).ok_or_else(|| refused("unknown-held-base-file"))?;
    // All selectors have passed with no Required or member I/O. The held
    // extent must be the capture's own; a later change on disk is found by
    // the reads and the Required verification.
    if session.source.member_size(file.member)? != file.length {
        return Err(AdapterFailure::new("sourceChanged", "hudi-physical-extent"));
    }
    // The Hudi v6 profile admits the larger footers Hudi writes.
    let metadata = limits.footer.max_input_bytes as u64 + 12;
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
        let prepared = physical::prepare_ranges_with_options(
            Member {
                session: &session,
                reads: &reads,
                context: &context,
                member: file.member,
                length: file.length,
            },
            (),
            RangeLimits::bounded_columns(),
            PhysicalOptions::hudi_v6_cow(),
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
            back: back(&session, request.file as usize),
        };
        let subject = Subject {
            name: file.relative,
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
            None => refused("encode"),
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
