//! Bounded local Hudi metadata through the generic plugin path.
//! Active names and raw payloads supply no snapshot, rows or Query semantics.
use std::convert::Infallible;
use std::fmt::Write as _;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use prisena_capture::{
    CaptureFailure, CaptureLimits, CaptureRuntime, ResourceDelta, RetainedAudit,
};
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{
    MAX_OPERATION_DIAGNOSTIC_BYTES, MAX_OPERATION_FAILURE_VALUE_BYTES, OperationDiagnosticV1,
    OperationFailureStage,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterLocalSourceForm, AdapterResult, JobExecutionContext,
    LOCAL_TABLE_LISTING_SCRATCH_BYTES, LocalSourceTreeLimits, LocalSourceWitness,
};
use prisena_hudi::{
    MAX_DECODED_BYTES, MAX_INPUT_BYTES, MAX_OCCURRENCES, PropertiesError, PropertiesInspection,
    PropertiesLimits, inspect_properties, properties_storage_quote,
};
use prisena_model::DataTypeFamily;
use prisena_model::document::{DocumentOverviewV1, TableColumn, ValueKind};
use prisena_plugin_sdk::document_support::{columns_hint, hint_kind, withheld_caveat};
use prisena_plugin_sdk::local_context::LocalContextOriginError;
use prisena_plugin_sdk::local_table::{FrozenTableInput, TableInputCapture, TableInputLimits};
use prisena_plugin_sdk::plugin::PluginSessions;
use prisena_plugin_sdk::plugin_support::decode;
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::{CoveredSession, CoveredSessionError, SessionStore};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use declaration::HudiFunctions;
mod cow_capture;
#[path = "declaration.generated.rs"]
mod declaration;
mod document;
#[cfg(test)]
mod drop_observers;
mod footer;
mod metadata_tables;
mod preview;
mod row_source;
mod source_capture;
#[cfg(test)]
#[path = "test_alloc.rs"]
mod test_alloc;
mod timeline_capture;
pub use declaration::{MANIFEST, create};

const MIB: u64 = 1024 * 1024;
const RETAINED_CEILING: u64 = 2 * MIB;
const OFFSET_DIGITS: usize = usize::MAX.ilog10() as usize + 1;
const UNICODE_PREFIX: &str = "Malformed properties Unicode escape at original source byte ";
const SURROGATE_PREFIX: &str = "Unpaired UTF-16 surrogate at original source byte ";
const SURROGATE_SUFFIX: &str = " is outside the scalar-only properties profile";

fn local_context_detail(error: LocalContextOriginError) -> &'static str {
    match error {
        LocalContextOriginError::StateBusy => "The original local execution state is busy",
        LocalContextOriginError::NotOriginalResources => {
            "Local execution does not hold its original resources"
        }
        LocalContextOriginError::NotOriginalDefaultRules => {
            "Local execution does not hold the expected default rules"
        }
    }
}

/// The leaf excludes the caller's E. Price the actual SDK first-failure family:
/// one returned error and one cached clone can overlap, each with code/subject
/// at the existing 96-byte bound and one 2KiB diagnostic. Their inline shells
/// are included once per owner. The native Unicode formatter additionally
/// requests one fixed-capacity prefix/usize-digits/suffix String. No arbitrary
/// margin, source excerpt, allocator overhead or total native-C claim is added.
fn error_working_quote() -> u64 {
    let offset_message = (UNICODE_PREFIX.len() + OFFSET_DIGITS)
        .max(SURROGATE_PREFIX.len() + OFFSET_DIGITS + SURROGATE_SUFFIX.len());
    (2 * (size_of::<AdapterFailure>()
        + 2 * MAX_OPERATION_FAILURE_VALUE_BYTES
        + MAX_OPERATION_DIAGNOSTIC_BYTES)
        + offset_message) as u64
}
/// Exact capture/Required-verification limits shared by Open and Query policy.
fn table_input_limits() -> TableInputLimits {
    TableInputLimits {
        max_metadata_file_bytes: MAX_INPUT_BYTES as u64,
        max_metadata_bytes: (MAX_INPUT_BYTES + timeline_capture::MAX_PAYLOAD_TOTAL) as u64,
        max_listings: cow_capture::MAX_DIRECTORIES,
        max_raw_entries: cow_capture::MAX_RAW_ENTRIES,
        max_members: cow_capture::MAX_MEMBERS,
        max_descriptors: cow_capture::MAX_DESCRIPTORS,
        directory: LocalSourceTreeLimits {
            raw_entries: timeline_capture::MAX_ENTRIES + 2,
            retained_bytes: 64 * 1024,
            name_bytes: timeline_capture::MAX_NAME_BYTES,
            depth: cow_capture::MAX_DEPTH,
        },
        max_read_bytes: MAX_INPUT_BYTES,
        ..TableInputLimits::default()
    }
}

const PROPERTIES_MEMBER: &str = ".hoodie/hoodie.properties";
/// The lead of the caveat that says why rows are withheld (D19).
const WITHHELD: &str = "Preview and Query are unavailable";
/// The Open's caveats, one plain sentence each (D19), by what it captured.
pub(crate) const FROZEN: &str = "Frozen at the captured instant; later commits need a new Open.";
const CHECKED_ON_READ: &str = "Preview and Query check the schema and data files when they read, and refuse what they do not support.";
const MERGED_ON_READ: &str = "Preview and Query merge base and log files when they read, and refuse a table they cannot merge completely.";
pub(crate) const PROPERTIES_ONLY: &str = "Only hoodie.properties was read.";
pub(crate) const ACTIVE_ONLY: &str = "Only the properties and the active timeline were read.";

/// Why the landing page offers no rows, as a sentence without its full stop:
/// the Rows card states it and the Open's first caveat repeats it. None when
/// the captured recipe or candidate offers them.
fn withheld(
    timeline: &timeline_capture::ActiveTimeline,
    cow: &cow_capture::CowScope,
    mor: Option<&cow_capture::mor::FrozenMorCandidate>,
) -> Option<&'static str> {
    match (mor, cow, timeline.scope) {
        (Some(candidate), ..) => candidate
            .origins
            .is_empty()
            .then_some("No captured file group holds a base file"),
        (None, cow_capture::CowScope::Frozen(recipe), _) => recipe
            .selected_members
            .is_empty()
            .then_some("The captured instant holds no base files"),
        (None, _, timeline_capture::Scope::PropertiesOnly(reason)) => Some(reason),
        (None, cow_capture::CowScope::MetadataOnly { reason, .. }, _) => Some(reason),
    }
}

/// What an Open captured, as its caveats name it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Captured {
    Properties,
    ActiveTimeline,
    CowRecipe,
    MorCandidate,
}
impl Captured {
    fn of(
        timeline: &timeline_capture::ActiveTimeline,
        cow: &cow_capture::CowScope,
        mor: bool,
    ) -> Self {
        match (mor, cow, timeline.scope) {
            (true, ..) => Self::MorCandidate,
            (false, cow_capture::CowScope::Frozen(_), _) => Self::CowRecipe,
            (false, _, timeline_capture::Scope::PropertiesOnly(_)) => Self::Properties,
            _ => Self::ActiveTimeline,
        }
    }
}

/// What the Open could not settle: why rows are withheld first, when they
/// are, then what it captured and what a read still checks.
fn caveats(withheld: Option<&str>, captured: Captured) -> Vec<String> {
    let offered = withheld.is_none();
    let standing: &[&str] = match captured {
        Captured::MorCandidate if offered => &[FROZEN, MERGED_ON_READ],
        Captured::CowRecipe if offered => &[FROZEN, CHECKED_ON_READ],
        Captured::MorCandidate | Captured::CowRecipe => &[FROZEN],
        Captured::Properties => &[PROPERTIES_ONLY],
        Captured::ActiveTimeline => &[ACTIVE_ONLY],
    };
    withheld
        .map(|reason| withheld_caveat(WITHHELD, reason))
        .into_iter()
        .chain(standing.iter().map(|caveat| (*caveat).to_owned()))
        .collect()
}

pub(crate) struct HudiAdapter {
    #[cfg(test)]
    test_admission: Arc<SessionAdmission>,
    sessions: SessionStore<CoveredSession<HudiSession>>,
    #[cfg(feature = "test-support")]
    observer: Option<Arc<dyn Fn(cow_capture::CaptureStage) + Send + Sync>>,
}

fn hints_failure() -> AdapterFailure {
    failure(
        "hudiBudgetExceeded",
        "Query hints exceed their Open allowance",
    )
}

/// What Open's Query hints request: the stated tables, the declared schema's
/// parse and names, the hint vector with the meta columns' copies, and the
/// landing Rows block's hint of the same columns.
fn query_hints_quote() -> Result<u64, AdapterFailure> {
    let meta = row_source::META
        .iter()
        .map(|name| name.len())
        .sum::<usize>();
    metadata_tables::describe_all_bytes()
        .and_then(|tables| {
            let slots = (row_source::META.len() + prisena_hudi::cow_schema::MAX_FIELDS)
                .checked_mul(size_of::<String>())?;
            tables
                .checked_add(slots)?
                .checked_add(meta)?
                .checked_add(rows_hint_quote()?)
        })
        .and_then(|bytes| u64::try_from(bytes).ok())
        .and_then(|bytes| bytes.checked_add(document::schema_names_working_quote().ok()?))
        .ok_or_else(hints_failure)
}

/// What the landing Rows block's hint requests: a slot for every stated
/// column, and each name twice, as its id and its label (D23).
fn rows_hint_quote() -> Option<usize> {
    let meta = row_source::META
        .iter()
        .map(|name| name.len())
        .sum::<usize>();
    (row_source::META.len() + prisena_hudi::cow_schema::MAX_FIELDS)
        .checked_mul(size_of::<TableColumn>())?
        .checked_add(
            meta.checked_add(prisena_hudi::cow_schema::MAX_NAME_BYTES)?
                .checked_mul(2)?,
        )
}

/// Whether `data` holds Hudi's meta columns: a MOR candidate, or
/// `hoodie.populate.meta.fields` absent or true (D15).
fn meta_stored(inspection: &PropertiesInspection, mor: bool) -> bool {
    mor || matches!(
        inspection.get("hoodie.populate.meta.fields"),
        None | Some("true")
    )
}

/// The stored meta columns, then each declared top-level name a column hint
/// can carry, once each; and the same columns as the landing Rows block's
/// hint, kinds by their declared families (D23). There is no hint when a
/// declared name was left out, since it would misstate the snapshot's rows.
fn query_columns(
    declared: Vec<(String, DataTypeFamily)>,
) -> Result<(Vec<String>, Option<Vec<TableColumn>>), AdapterFailure> {
    let hint = columns_hint(
        row_source::META
            .iter()
            .map(|name| (*name, ValueKind::Text))
            .chain(
                declared
                    .iter()
                    .map(|(name, family)| (name.as_str(), hint_kind(*family))),
            ),
    );
    let mut columns = Vec::new();
    columns
        .try_reserve_exact(row_source::META.len() + declared.len())
        .map_err(|_| hints_failure())?;
    for name in row_source::META {
        columns.push(name.to_owned());
    }
    for (name, _) in declared {
        if name.is_empty()
            || name.len() > prisena_model::document::MAX_LABEL_BYTES
            || name.chars().any(char::is_control)
            || columns.contains(&name)
        {
            continue;
        }
        columns.push(name);
    }
    Ok((columns, hint))
}

struct HudiSession {
    source_root: PathBuf,
    source_reference: String,
    source_revision: String,
    source: FrozenTableInput,
    inspection: PropertiesInspection,
    timeline: timeline_capture::ActiveTimeline,
    cow: cow_capture::CowScope,
    // Independent actual held-member candidate, not a COW/row snapshot.
    mor: Option<cow_capture::mor::FrozenMorCandidate>,
    // Whether the Open gave each selected COW slice its own page, which a
    // held base file's footer page links back to (D21).
    cow_pages: bool,
    // CoveredSession's admission field is later than the WHOLE HudiSession.
    #[cfg(test)]
    _after_payloads: drop_observers::AfterPayloads,
}

impl HudiSession {
    fn retained_audit(&self) -> Result<RetainedAudit, AdapterFailure> {
        let mut audit = self.source.retained_audit();
        let semantic = self
            .inspection
            .retained_storage_bytes()
            .and_then(|bytes| u64::try_from(bytes).ok())
            .ok_or_else(|| failure("hudiBudgetExceeded", "Properties retention overflowed"))?;
        let shell = size_of::<Self>()
            .checked_sub(size_of::<FrozenTableInput>() + size_of::<PropertiesInspection>())
            .and_then(|bytes| u64::try_from(bytes).ok())
            .ok_or_else(|| failure("hudiBudgetExceeded", "Session retention overflowed"))?;
        audit.retained_bytes = audit
            .retained_bytes
            .checked_add(semantic)
            .and_then(|bytes| bytes.checked_add(self.source_root.capacity() as u64))
            .and_then(|bytes| bytes.checked_add(self.source_reference.capacity() as u64))
            .and_then(|bytes| bytes.checked_add(self.source_revision.capacity() as u64))
            .and_then(|bytes| bytes.checked_add(self.timeline.heap_bytes()? as u64))
            .and_then(|bytes| {
                bytes.checked_add(
                        source_capture::captured_heap(&self.cow, self.mor.as_ref())? as u64
                    )
            })
            .and_then(|bytes| bytes.checked_add(shell))
            .ok_or_else(|| failure("hudiBudgetExceeded", "Session retention overflowed"))?;
        Ok(audit)
    }
}

impl HudiAdapter {
    fn observe(&self, stage: cow_capture::CaptureStage) {
        #[cfg(feature = "test-support")]
        if let Some(observer) = &self.observer {
            observer(stage);
        }
        #[cfg(not(feature = "test-support"))]
        let _ = stage;
    }
    fn new(admission: Arc<SessionAdmission>) -> Self {
        #[cfg(test)]
        let test_admission = admission.clone();
        Self {
            #[cfg(test)]
            test_admission,
            sessions: SessionStore::new(admission),
            #[cfg(feature = "test-support")]
            observer: None,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenRequest {}

fn request(bytes: &[u8]) -> Result<OpenRequest, AdapterFailure> {
    if bytes
        .iter()
        .find(|byte| !matches!(byte, b' ' | b'\r' | b'\n' | b'\t'))
        != Some(&b'{')
    {
        return Err(AdapterFailure::new("privateSchemaMismatch", "hudi-open")
            .with_static_developer_detail("Hudi Open requests must be JSON objects"));
    }
    decode(bytes, "hudi-open")
}

fn failure(code: &str, reason: &str) -> AdapterFailure {
    AdapterFailure::new(code, "hudi-properties").with_diagnostic(
        OperationDiagnosticV1::public_message(OperationFailureStage::Execution, reason),
    )
}

fn capture_failure(error: CaptureFailure) -> AdapterFailure {
    match error {
        CaptureFailure::Canceled => AdapterFailure::canceled(),
        CaptureFailure::DeadlineExceeded { .. } => {
            AdapterFailure::new("openDeadlineExceeded", "hudi")
        }
        _ => failure(
            "hudiBudgetExceeded",
            "Hudi metadata capture allowance refused",
        ),
    }
}

fn offset_failure(code: &str, prefix: &str, suffix: &str, offset: usize) -> AdapterFailure {
    let mut message = String::with_capacity(prefix.len() + OFFSET_DIGITS + suffix.len());
    message.push_str(prefix);
    // fmt::Write for String is infallible; the prior decimal-digit ceiling
    // includes every usize and prevents any String growth here.
    let _ = write!(&mut message, "{offset}");
    message.push_str(suffix);
    failure(code, &message)
}

fn leaf_failure(error: PropertiesError<AdapterFailure>) -> AdapterFailure {
    match error {
        PropertiesError::Interrupted(error) => error,
        PropertiesError::InvalidLimits => failure(
            "hudiInvalidPolicy",
            "Properties limits exceed their fixed ceiling",
        ),
        PropertiesError::Limit(_) | PropertiesError::Allocation => failure(
            "hudiBudgetExceeded",
            "Properties input, decoded storage or work exceeds its finite allowance",
        ),
        PropertiesError::MalformedUnicode { offset } => {
            offset_failure("hudiInvalidProperties", UNICODE_PREFIX, "", offset)
        }
        PropertiesError::UnpairedSurrogate { offset } => offset_failure(
            "hudiUnsupportedProperties",
            SURROGATE_PREFIX,
            SURROGATE_SUFFIX,
            offset,
        ),
    }
}

fn quote_failure(error: PropertiesError<Infallible>) -> AdapterFailure {
    match error {
        PropertiesError::Interrupted(never) => match never {},
        _ => failure(
            "hudiBudgetExceeded",
            "Properties prior storage quote refused",
        ),
    }
}

fn publication_failure(error: CoveredSessionError) -> AdapterFailure {
    match error {
        CoveredSessionError::Capture(error) => capture_failure(error),
        CoveredSessionError::Admission(error) => error,
    }
}

fn result_payload(bytes: Vec<u8>, allowance: u64) -> Result<Vec<u8>, AdapterFailure> {
    if bytes.len() as u64 > allowance {
        return Err(AdapterFailure::new("resultTooLarge", "hudi-document"));
    }
    // The framework reserved this Job's result allowance before invoking the
    // adapter. Remove encoder spare capacity while original Document working
    // admission still covers any shrink/move overlap. The returned Vec's full
    // allocation then fits that same existing result reservation.
    Ok(bytes.into_boxed_slice().into_vec())
}

fn revision(root_label: &[u8], bytes: &[u8], witness: LocalSourceWitness) -> String {
    let mut digest = Sha256::new();
    digest.update(b"prisena-hudi-properties-v1\0");
    digest.update((root_label.len() as u64).to_le_bytes());
    digest.update(root_label);
    digest.update(PROPERTIES_MEMBER.as_bytes());
    digest.update((bytes.len() as u64).to_le_bytes());
    digest.update(bytes);
    for value in [
        witness.device,
        witness.inode,
        witness.length,
        witness.modified_seconds as u64,
        witness.modified_nanoseconds as u64,
        witness.changed_seconds as u64,
        witness.changed_nanoseconds as u64,
    ] {
        digest.update(value.to_le_bytes());
    }
    format!("hudi-properties-sha256:{:x}", digest.finalize())
}

fn metadata_revision(
    properties_revision: &str,
    timeline: &timeline_capture::ActiveTimeline,
    cow: &cow_capture::CowScope,
    mor: Option<&cow_capture::mor::FrozenMorCandidate>,
) -> String {
    if let Some(candidate) = mor {
        let mut digest = Sha256::new();
        digest.update(b"prisena-hudi-mor-candidate-revision-v1\0");
        digest.update(properties_revision.as_bytes());
        digest.update(timeline.digest);
        digest.update(candidate.digest);
        return format!("hudi-mor-candidate-sha256:{:x}", digest.finalize());
    }
    if matches!(timeline.scope, timeline_capture::Scope::PropertiesOnly(_)) {
        return properties_revision.to_owned();
    }
    let mut digest = Sha256::new();
    digest.update(b"prisena-hudi-metadata-revision-v1\0");
    digest.update(properties_revision.as_bytes());
    digest.update(timeline.digest);
    if let cow_capture::CowScope::Frozen(recipe) = cow {
        digest.update(b"prisena-hudi-frozen-cow-recipe-v1\0");
        digest.update(recipe.digest);
        format!("hudi-cow-recipe-sha256:{:x}", digest.finalize())
    } else {
        if let cow_capture::CowScope::MetadataOnly {
            observed_digest: Some(observed),
            ..
        } = cow
        {
            digest.update(b"prisena-hudi-cow-unqualified-evidence-v1\0");
            digest.update(observed);
        }
        format!("hudi-metadata-sha256:{:x}", digest.finalize())
    }
}

impl HudiFunctions for HudiAdapter {
    fn local_live_read_profile(
        &self,
        operation: &str,
    ) -> Option<prisena_plugin_sdk::adapter::LocalLiveReadProfile> {
        // A held footer read uses the same compiled local resource core.
        if operation == footer::OPERATION {
            return preview::profile(preview::OPERATION);
        }
        preview::profile(operation)
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: prisena_plugin_sdk::adapter::LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key == footer::OPERATION {
            return footer::execute(self, job, context, actual);
        }
        preview::execute(self, job, context, actual)
    }
    fn physical(
        &self,
        _job: AdapterJob,
        _context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        // As Preview: only the actual local callback reads a footer.
        Err(AdapterFailure::new(
            "localExecutionUnavailable",
            "hudi-physical-footer",
        ))
    }
    fn preview(
        &self,
        _job: AdapterJob,
        _context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        // A missing actual local context is a refusal, never a stock reader or a
        // newly constructed Session/task/runtime fallback. Normal selected Worker
        // dispatch routes the cached Some profile to execute_local_live_read.
        Err(AdapterFailure::new(
            "localExecutionUnavailable",
            "hudi-preview",
        ))
    }

    fn query(
        &self,
        session_id: &str,
        request: prisena_plugin_sdk::adapter::QueryTableRequest<'_>,
    ) -> Result<prisena_plugin_sdk::adapter::QueryTable, AdapterFailure> {
        row_source::bind(self, session_id, request)
    }

    fn open(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let _: OpenRequest = request(&job.private_request)?;
        let authority = job
            .source
            .as_ref()
            .filter(|source| {
                !source.is_remote()
                    && source.local_form() == Some(AdapterLocalSourceForm::TableRoot)
            })
            .ok_or_else(|| failure("unsupportedSource", "Select one local Hudi table root"))?;
        let root = authority
            .local_table_root_path()
            .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "table-root"))?;
        let owner = job
            .owner
            .window_id
            .as_deref()
            .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
        let retained_limit = RETAINED_CEILING
            .min(
                job.read_policy
                    .session_retained_mib
                    .checked_mul(MIB)
                    .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "retention"))?,
            )
            .min(self.sessions.retained_headroom(job.read_policy)?);
        let deadline_millis = job
            .read_policy
            .open_deadline_seconds
            .checked_mul(1000)
            .filter(|millis| *millis > 0)
            .ok_or_else(|| AdapterFailure::new("invalidReadPolicy", "deadline"))?;
        let limits = PropertiesLimits::default();
        let parser_maximum = properties_storage_quote(MAX_INPUT_BYTES, &limits)
            .map_err(quote_failure)?
            .peak_requested_bytes as u64;
        let timeline_maximum = timeline_capture::working_quote()?;
        let timeline_document_maximum = document::timeline_working_quote(
            timeline_capture::MAX_ENTRIES,
            timeline_capture::MAX_PAYLOAD_TOTAL,
        )?;
        let document_maximum = document::open_working_quote(
            root.as_os_str().len(),
            job.job_id.len(),
            MAX_INPUT_BYTES,
            MAX_OCCURRENCES,
            MAX_DECODED_BYTES,
        )?;
        // These are named overlapping source components. The policy is not a
        // claimed total process-C/RSS allowance. SDK input reads use their own
        // original runtime reservations within the same high-water ceiling.
        let high_water = retained_limit
            .checked_add(parser_maximum)
            .and_then(|bytes| bytes.checked_add(document_maximum))
            .and_then(|bytes| bytes.checked_add(timeline_maximum))
            .and_then(|bytes| bytes.checked_add(timeline_document_maximum))
            .and_then(|bytes| bytes.checked_add(source_capture::high_water_quote().ok()?))
            .and_then(|bytes| bytes.checked_add(document::cow_working_quote().ok()?))
            .and_then(|bytes| bytes.checked_add(document::cow_evidence_working_quote().ok()?))
            .and_then(|bytes| bytes.checked_add(document::mor_evidence_working_quote().ok()?))
            .and_then(|bytes| bytes.checked_add(document::schema_working_quote().ok()?))
            .and_then(|bytes| bytes.checked_add(document::encoding_working_quote().ok()?))
            .and_then(|bytes| bytes.checked_add(document::LANDING_WORKING_QUOTE))
            .and_then(|bytes| bytes.checked_add(document::OUTLINE_WORKING_QUOTE))
            .and_then(|bytes| bytes.checked_add(error_working_quote()))
            // Exact source grant ID (wire<=96) and this revision family's
            // longest prefix plus one SHA256 hex. The original capture pays
            // these new Session binding values before either String clone.
            .and_then(|bytes| {
                bytes.checked_add(
                    (root.as_os_str().len()
                        + 96
                        + "hudi-properties-sha256:"
                            .len()
                            .max("hudi-mor-candidate-sha256:".len())
                        + 64) as u64,
                )
            })
            .and_then(|bytes| bytes.checked_add(2 * MAX_INPUT_BYTES as u64))
            .and_then(|bytes| {
                bytes.checked_add(64 * 1024 + LOCAL_TABLE_LISTING_SCRATCH_BYTES as u64)
            })
            .ok_or_else(|| failure("hudiBudgetExceeded", "Properties source quote overflowed"))?;
        let runtime = CaptureRuntime::new(
            "hudi-active-metadata-v1",
            CaptureLimits {
                retained_bytes: retained_limit,
                accounted_high_water_bytes: high_water,
                metadata_source_read_bytes: (MAX_INPUT_BYTES + timeline_capture::MAX_PAYLOAD_TOTAL)
                    as u64,
                witnessed_subjects: cow_capture::MAX_OBSERVATIONS as u64,
                provider_paths: cow_capture::MAX_OBSERVATIONS as u64,
                opaque_handles: cow_capture::MAX_DESCRIPTORS as u64,
                deadline_millis,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .map_err(capture_failure)?;
        #[cfg(test)]
        drop_observers::actual_open(&runtime, &self.test_admission, job.read_policy);
        context.authorize_read_attempt()?;
        let error_working = runtime
            .reserve(ResourceDelta::default().working_bytes(error_working_quote()))
            .map_err(capture_failure)?;
        let mut capture =
            TableInputCapture::new(authority.clone(), runtime.clone(), table_input_limits())?;
        let member = capture.capture_metadata(
            Path::new(PROPERTIES_MEMBER),
            MAX_INPUT_BYTES as u64,
            &mut || context.authorize_read_attempt(),
        )?;
        let bytes = Arc::clone(capture.metadata_bytes(member)?);
        let parser_quote = properties_storage_quote(bytes.len(), &limits)
            .map_err(quote_failure)?
            .peak_requested_bytes as u64;
        let parser_working = runtime
            .reserve(ResourceDelta::default().working_bytes(parser_quote))
            .map_err(capture_failure)?;
        let inspection = inspect_properties(&bytes, &limits, || {
            runtime.check_live().map_err(capture_failure)?;
            context.authorize_read_attempt()
        })
        .map_err(leaf_failure)?;
        context.admit_read_completion()?;
        let timeline_working = runtime
            .reserve(ResourceDelta::default().working_bytes(timeline_maximum))
            .map_err(capture_failure)?;
        let timeline = timeline_capture::capture(&mut capture, &inspection, &runtime, &mut || {
            context.authorize_read_attempt()
        })?;
        context.admit_read_completion()?;
        // The aggregate drops scope before its original guards on every error.
        // After moving scope into Session, the remaining guards still outlive it.
        let captured_sources = source_capture::capture(
            &mut capture,
            source_capture::PropertiesEvidence {
                member,
                bytes: &bytes,
                inspection: &inspection,
            },
            &timeline,
            &runtime,
            &mut || context.authorize_read_attempt(),
            &mut |stage| self.observe(stage),
        )?;
        context.admit_read_completion()?;
        let cow_document_working = runtime
            .reserve(ResourceDelta::default().working_bytes(document::cow_working_quote()?))
            .map_err(capture_failure)?;
        // H5a: original Open C precedes all catalog constructors and
        // outlives their model plus the one shared H5b encoder.
        let cow_evidence_working = runtime
            .reserve(
                ResourceDelta::default().working_bytes(document::cow_evidence_working_quote()?),
            )
            .map_err(capture_failure)?;
        // Independent H5c original-C contribution, never unpaid COW credit.
        let mor_evidence_working = if captured_sources.mor.is_some() {
            Some(
                runtime
                    .reserve(
                        ResourceDelta::default()
                            .working_bytes(document::mor_evidence_working_quote()?),
                    )
                    .map_err(capture_failure)?,
            )
        } else {
            None
        };
        let timeline_document_working = runtime
            .reserve(
                ResourceDelta::default().working_bytes(document::timeline_working_quote(
                    timeline.entries.len(),
                    timeline.payload_bytes,
                )?),
            )
            .map_err(capture_failure)?;
        let stats = inspection.stats();
        let document_working = runtime
            .reserve(
                ResourceDelta::default().working_bytes(document::open_working_quote(
                    root.as_os_str().len(),
                    job.job_id.len(),
                    bytes.len(),
                    stats.occurrences,
                    stats.decoded_bytes,
                )?),
            )
            .map_err(capture_failure)?;
        // H5b: original Open C covers the metadata Index/strict arena/new
        // model and both common encoding passes; these guards outlive them.
        let schema_document_working = runtime
            .reserve(ResourceDelta::default().working_bytes(document::schema_working_quote()?))
            .map_err(capture_failure)?;
        let encoding_working = runtime
            .reserve(ResourceDelta::default().working_bytes(document::encoding_working_quote()?))
            .map_err(capture_failure)?;
        let witness = capture.member_witness(member)?;
        let properties_revision = revision(root.as_os_str().as_encoded_bytes(), &bytes, witness);
        let source_revision = metadata_revision(
            &properties_revision,
            &timeline,
            &captured_sources.cow,
            captured_sources.mor.as_ref(),
        );
        let binding_working = runtime
            .reserve(ResourceDelta::default().working_bytes(
                (root.as_os_str().len()
                    + authority.source_reference().len()
                    + source_revision.len()) as u64,
            ))
            .map_err(capture_failure)?;
        let source_root = root.to_path_buf();
        let source_reference = authority.source_reference().to_owned();
        let retained_revision = source_revision.clone();
        let id = format!("session-{}", job.job_id);
        let rows_withheld = withheld(
            &timeline,
            &captured_sources.cow,
            captured_sources.mor.as_ref(),
        );
        let mut overview = DocumentOverviewV1 {
            session_id: id.clone(),
            source_name: root
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Hudi table".into()),
            source_path: root.display().to_string(),
            source_revision,
            file_size: None,
            modified_at: None,
            warnings: caveats(
                rows_withheld,
                Captured::of(
                    &timeline,
                    &captured_sources.cow,
                    captured_sources.mor.is_some(),
                ),
            ),
            query_columns: Vec::new(),
            query_tables: Vec::new(),
            query_catalog: None,
        };
        let mut document = document::open(&inspection, &bytes, &overview);
        document::append_timeline(
            &mut document,
            &timeline,
            |member| capture.metadata_bytes(member).map(|bytes| bytes.as_ref()),
            || {
                runtime.check_live().map_err(capture_failure)?;
                context.authorize_read_attempt()
            },
        )?;
        if let Some(candidate) = &captured_sources.mor {
            document::append_mor(&mut document, !candidate.origins.is_empty(), || {
                runtime.check_live().map_err(capture_failure)?;
                context.authorize_read_attempt()
            })?;
        } else {
            document::append_cow(
                &mut document,
                &captured_sources.cow,
                &overview.source_revision,
                || {
                    runtime.check_live().map_err(capture_failure)?;
                    context.authorize_read_attempt()
                },
            )?;
        }
        document::append_schema(
            &mut document,
            &captured_sources.cow,
            captured_sources.mor.as_ref(),
            &timeline,
            |member| capture.metadata_bytes(member).map(|bytes| bytes.as_ref()),
            || {
                runtime.check_live().map_err(capture_failure)?;
                context.authorize_read_attempt()
            },
        )?;
        let cow_pages = if let Some(candidate) = &captured_sources.mor {
            document::append_mor_evidence(
                &mut document,
                candidate,
                &timeline,
                &overview.source_revision,
                |member| capture.metadata_bytes(member).map(|bytes| bytes.as_ref()),
                || {
                    runtime.check_live().map_err(capture_failure)?;
                    context.authorize_read_attempt()
                },
            )?;
            false
        } else {
            document::append_cow_evidence(
                &mut document,
                &captured_sources.cow,
                &overview.source_revision,
                timeline.entries.len(),
                |ordinal| {
                    let member = timeline
                        .entries
                        .get(ordinal)
                        .and_then(|entry| entry.payload)
                        .ok_or_else(|| {
                            AdapterFailure::new("hudiDocumentEvidenceMismatch", "captured-metadata")
                        })?;
                    capture.metadata_bytes(member).map(|bytes| bytes.as_ref())
                },
                || {
                    runtime.check_live().map_err(capture_failure)?;
                    context.authorize_read_attempt()
                },
            )?
        };
        let landing = document::Landing {
            completed_instants: (!matches!(
                timeline.scope,
                timeline_capture::Scope::PropertiesOnly(_)
            ))
            .then(|| {
                timeline
                    .entries
                    .iter()
                    .filter(|entry| entry.canonical && entry.completed)
                    .count()
            }),
            base_files: match (&captured_sources.mor, &captured_sources.cow) {
                (Some(candidate), _) => Some((
                    candidate.origins.len(),
                    candidate
                        .origins
                        .iter()
                        .filter_map(|origin| candidate.physical.get(origin.physical_ordinal))
                        .map(|physical| physical.witness.length)
                        .fold(0u64, u64::saturating_add),
                    "mor-associated-0",
                )),
                (None, cow_capture::CowScope::Frozen(recipe)) => Some((
                    recipe.selection.selected().len(),
                    recipe
                        .selection
                        .selected()
                        .iter()
                        .filter_map(|selected| recipe.physical.get(selected.physical_ordinal))
                        .map(|physical| physical.witness.length)
                        .fold(0u64, u64::saturating_add),
                    "cow-recipe",
                )),
                _ => None,
            },
            base_parts: match (&captured_sources.mor, &captured_sources.cow) {
                (Some(candidate), _) => document::held_parts(
                    candidate
                        .origins
                        .iter()
                        .filter_map(|origin| candidate.physical.get(origin.physical_ordinal)),
                )?,
                (None, cow_capture::CowScope::Frozen(recipe)) => document::held_parts(
                    recipe
                        .selection
                        .selected()
                        .iter()
                        .filter_map(|selected| recipe.physical.get(selected.physical_ordinal)),
                )?,
                _ => Vec::new(),
            },
            title: &overview.source_name,
            withheld: rows_withheld,
        };
        document::finish_landing(&mut document, &inspection, &landing)?;
        // A row-admitted Query registers the retained capture as SQL tables
        // beside `data`, whose columns are the stored meta columns and then
        // the declared ones (ADR-0234, D15). Open states both for completion.
        let hints_working = runtime
            .reserve(ResourceDelta::default().working_bytes(query_hints_quote()?))
            .map_err(capture_failure)?;
        if metadata_tables::rows_admitted(&captured_sources.cow, captured_sources.mor.as_ref()) {
            overview
                .query_tables
                .try_reserve_exact(metadata_tables::TABLE_COUNT)
                .map_err(|_| hints_failure())?;
            overview
                .query_tables
                .extend(metadata_tables::describe_all());
            if meta_stored(&inspection, captured_sources.mor.is_some()) {
                let declared = document::schema_top_level_fields(
                    &captured_sources.cow,
                    captured_sources.mor.as_ref(),
                    &timeline,
                    |member| capture.metadata_bytes(member).map(|bytes| bytes.as_ref()),
                    || {
                        runtime.check_live().map_err(capture_failure)?;
                        context.authorize_read_attempt()
                    },
                )?;
                let (columns, hint) = query_columns(declared)?;
                overview.query_columns = columns;
                document::hint_snapshot_rows(&mut document, hint);
            }
        }
        let private_result = result_payload(
            document::encode_open_bounded(
                overview,
                document,
                job.result_policy.payload_bytes,
                || {
                    runtime.check_live().map_err(capture_failure)?;
                    context.authorize_read_attempt()
                },
            )?,
            job.result_policy.payload_bytes,
        )?;
        self.observe(cow_capture::CaptureStage::BeforeFinish);
        let source = capture.finish(&mut || context.authorize_read_attempt())?;
        self.observe(cow_capture::CaptureStage::AfterFinish);
        let session = HudiSession {
            source_root,
            source_reference,
            source_revision: retained_revision,
            source,
            inspection,
            timeline,
            cow: captured_sources.cow,
            mor: captured_sources.mor,
            cow_pages,
            #[cfg(test)]
            _after_payloads: captured_sources._after_payloads.into_session(),
        };
        let audit = session.retained_audit()?;
        let semantic = audit
            .retained_bytes
            .checked_sub(session.source.retained_audit().retained_bytes)
            .ok_or_else(|| {
                failure(
                    "hudiBudgetExceeded",
                    "Properties retention audit overflowed",
                )
            })?;
        runtime
            .reserve(ResourceDelta::default().retained_bytes(semantic))
            .map_err(capture_failure)?
            .commit()
            .map_err(capture_failure)?;
        let publication = self
            .sessions
            .prepare_covered(&runtime, &id, owner, audit, job.read_policy, session)
            .map_err(publication_failure)?;
        publication
            .session()
            .source
            .verify(&runtime, &mut || context.authorize_read_attempt())?;
        let audit = publication.retained_audit(publication.session().retained_audit()?)?;
        drop(bytes);
        drop(cow_document_working);
        drop(cow_evidence_working);
        drop(mor_evidence_working);
        drop(captured_sources.working);
        drop(timeline_document_working);
        drop(timeline_working);
        drop(binding_working);
        drop(hints_working);
        drop(document_working);
        drop(schema_document_working);
        drop(encoding_working);
        drop(parser_working);
        drop(error_working);
        runtime.seal(audit).map_err(capture_failure)?;
        runtime.check_live().map_err(capture_failure)?;
        context.admit_read_completion()?;
        self.sessions.publish_covered(publication)?;
        // The inline model has dropped, and result_payload made capacity equal
        // to length under original Document working admission. The framework's
        // pre-dispatch result reservation covers these returned bytes through
        // actual PreparedResult ownership/settlement; no Open runtime or Job
        // back-reference is retained by the Session or response.
        Ok(AdapterResult {
            private_result: private_result.into(),
            published_session_id: Some(id),
            query_run: None,
            generation_result: None,
        })
    }
}

impl PluginSessions for HudiAdapter {
    fn release_session(&self, session_id: &str) {
        self.sessions.release_session(session_id);
    }

    fn release_owner(&self, owner: &OwnerReference) {
        self.sessions.release_owner(owner);
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod cow_selection {
    pub use prisena_hudi::cow_selection::*;
}
#[cfg(test)]
#[path = "../../../../../crates/prisena-hudi/src/cow_selection_fixture_sources.rs"]
mod cow_original_fixtures;

/// Test-only stages on the actual generated adapter path. The caller owns the
/// observer/control storage; it receives no source, Job, runtime or read grant.
#[cfg(feature = "test-support")]
pub use cow_capture::CaptureStage as CowCaptureStage;
#[cfg(feature = "test-support")]
pub fn create_with_capture_observer(
    admission: Arc<SessionAdmission>,
    observer: Arc<dyn Fn(CowCaptureStage) + Send + Sync>,
) -> Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter> {
    let mut adapter = HudiAdapter::new(admission);
    adapter.observer = Some(observer);
    Arc::new(declaration::HudiPlugin(adapter))
}
