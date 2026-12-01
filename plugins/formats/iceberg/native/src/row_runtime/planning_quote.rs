//! Source-derived P envelope for the pinned official same-task planner.
//!
//! Positive slice: V1/V2, no official predicate, direct flat primitive columns,
//! truly empty specs or one stable scalar Identity spec with original scoped deletes, no
//! default name mapping, Parquet data/position/equality delete entries. Required variants are explicit; no numeric fallback.
//! This buys neither Table/FileIO construction, physical/deletes decoding nor
//! generic async planning. Production remains None until source/cohort/owner
//! gates and the actual closed Fn4 construction route are qualified.

use std::alloc::Layout;
use std::fmt;
use std::mem::size_of;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use iceberg::scan::{FileScanTask, FileScanTaskDeleteFile};
use iceberg::spec::checked_records::retained_storage;
use iceberg::spec::{
    DataContentType, DataFile, DataFileFormat, FormatVersion, Manifest, ManifestContentType,
    ManifestList, SortOrderRef, TableMetadata, Type,
};
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease, QueryPlanningOwner};

use super::ranges::{
    ExecutionSource, PlannedExecution, PlanningError, PlanningFailure, QuerySource, RangeError,
};
use crate::official_quote::layout_math as m;
use crate::snapshot_capture::{CapturedSelection, RetainedSnapshot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Required {
    Arithmetic,
    Layouts,
    Snapshot,
    Repeated,
    Occurrences,
    Version,
    Predicate,
    PrimitiveColumns,
    Projection,
    Partition,
    NameMapping,
    FileFormat,
    EntryContent,
    DeleteCoordinates,
    CapturedHistory,
    FileIO,
}
impl From<m::Overflow> for Required {
    fn from(_: m::Overflow) -> Self {
        Self::Arithmetic
    }
}

/// Only arithmetic and borrowed-source dimensions. This is not a budget owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlanningQuote {
    total: usize,
    scan_controls: usize,
    manifest_context_copies: usize,
    delete_index: usize,
    file_tasks: usize,
    first_error: usize,
    data_entries: usize,
    delete_entries: usize,
    manifest_occurrences: usize,
    check_calls_upper: usize,
}
impl PlanningQuote {
    pub fn total(&self) -> usize {
        self.total
    }
    pub fn scan_controls(&self) -> usize {
        self.scan_controls
    }
    pub fn manifest_context_copies(&self) -> usize {
        self.manifest_context_copies
    }
    pub fn delete_index(&self) -> usize {
        self.delete_index
    }
    pub fn file_tasks(&self) -> usize {
        self.file_tasks
    }
    pub fn first_error(&self) -> usize {
        self.first_error
    }
    pub fn data_entries(&self) -> usize {
        self.data_entries
    }
    pub fn delete_entries(&self) -> usize {
        self.delete_entries
    }
    pub fn manifest_occurrences(&self) -> usize {
        self.manifest_occurrences
    }
    pub fn check_calls_upper(&self) -> usize {
        self.check_calls_upper
    }
    /// Debit the SAME original P before all scan/planner constructors. Failure
    /// creates no source value, error Box, replacement account or credit.
    pub fn reserve(&self, original: &QueryPlanningOwner) -> Result<PlanningLease, FundingError> {
        original.reserve(self.total)
    }
}

/// Attach this original payment to the actual metadata/plan/error/output owner.
/// Cloning an Arc extends this debit; it does not mint another allowance.
/// Integration MUST retain it in PaidMetadata before any official construction
/// so a first-error OwnedFailure/PlanningFailure retains it too. Successful
/// aliases must keep the same owner; a bare FileScanTask clone does not do so.
pub struct PlanningPayment {
    source: QuerySource,
    total: usize,
    built: AtomicBool,
    planned: AtomicBool,
    bootstrap: Arc<super::bootstrap::BootstrapPayment>,
    _lease: PlanningLease,
}
impl fmt::Debug for PlanningPayment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalInlinePlanningPayment")
    }
}
impl PlanningPayment {
    pub fn new(
        source: &QuerySource,
        quote: PlanningQuote,
        bootstrap: Arc<super::bootstrap::BootstrapPayment>,
    ) -> Result<Arc<Self>, RangeError> {
        if !bootstrap.matches(source) {
            return Err(RangeError::Refused(
                "Different original Table constructor payment",
            ));
        }
        let lease = quote.reserve(&source.planning())?;
        Ok(Arc::new(Self {
            source: source.clone(),
            total: quote.total,
            built: AtomicBool::new(false),
            planned: AtomicBool::new(false),
            bootstrap,
            _lease: lease,
        }))
    }
    pub fn matches(&self, source: &QuerySource) -> bool {
        self.source.same_owner(source)
    }

    /// The only admitted scan constructor route for this positive quote.
    /// It hardcodes no official predicate / case-sensitive direct projection,
    /// uses the captured Snapshot, and avoids the default builder's OS probe.
    /// Caller supplies the actual finite runtime option, not a replacement
    /// runtime. All constructed plans/aliases must retain this payment.
    pub fn build_scan(
        self: &Arc<Self>,
        table: &iceberg::table::Table,
        projection: Option<&[String]>,
        parallelism: NonZeroUsize,
    ) -> Result<PaidScan, BuildError> {
        let captured = self.source.session();
        if !self.bootstrap.owns_table(table) {
            return Err(BuildError::Before(Required::CapturedHistory));
        }
        // TableScanBuilder copies FileIO's owned StorageConfig. This positive
        // bill covers an actually empty zero-capacity config only; an empty
        // but formerly populated map may still clone backing storage.
        if table.file_io().config().props().capacity() != 0 {
            return Err(BuildError::Before(Required::FileIO));
        }
        if table.metadata() != captured.table_metadata() {
            return Err(BuildError::Before(Required::Snapshot));
        }
        let id = match captured.selection() {
            CapturedSelection::Snapshot(id) => Some(id),
            _ if super::bootstrap::declared_empty(captured) => None,
            _ => return Err(BuildError::Before(Required::Snapshot)),
        };
        if let Some(id) = id {
            let selected = captured
                .table_metadata()
                .snapshot_by_id(id)
                .ok_or(BuildError::Before(Required::Snapshot))?;
            let schema_id = selected
                .schema_id()
                .unwrap_or_else(|| captured.table_metadata().current_schema_id());
            let original = captured
                .table_metadata()
                .schema_by_id(schema_id)
                .ok_or(BuildError::Before(Required::Snapshot))?;
            let actual = table
                .metadata()
                .schema_by_id(schema_id)
                .ok_or(BuildError::Before(Required::Snapshot))?;
            if !Arc::ptr_eq(actual, original) {
                // Value equality alone would not prove the actual StructType's
                // OnceLock caches were warmed under the original account.
                return Err(BuildError::Before(Required::CapturedHistory));
            }
        } else if !Arc::ptr_eq(
            table.metadata().current_schema(),
            captured.table_metadata().current_schema(),
        ) {
            return Err(BuildError::Before(Required::CapturedHistory));
        }
        let requested = quote(captured, projection, false).map_err(BuildError::Before)?;
        if requested.total > self.total {
            return Err(BuildError::Before(Required::Arithmetic));
        }
        self.built
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| BuildError::Before(Required::Repeated))?;
        let builder = iceberg::scan::TableScanBuilder::new_with_parallelism(table, parallelism)
            .with_case_sensitive(true);
        let builder = match id {
            Some(id) => builder.snapshot_id(id),
            None => builder,
        };
        let builder = match projection {
            Some(names) => builder.select(names.iter().map(String::as_str)),
            None => builder.select_all(),
        };
        let scan = builder.build().map_err(|cause| {
            BuildError::Official(Arc::new(BuildFailure {
                cause,
                _payment: Arc::clone(self),
            }))
        })?;
        Ok(PaidScan {
            scan,
            payment: Arc::clone(self),
        })
    }
}

/// The scan is reachable for planning only through a move-only source token.
/// No raw getter or Clone is exposed. Field order drops the real scan before
/// its original planning payment. The range/closed-consumer integration must
/// consume this token (or retain it) through actual read/plan/output cleanup.
pub struct PaidScan {
    scan: iceberg::scan::TableScan,
    payment: Arc<PlanningPayment>,
}
impl fmt::Debug for PaidScan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalPaidInlineScan")
    }
}
impl PaidScan {
    fn claim<'a>(&'a self, source: &QuerySource) -> Result<&'a iceberg::scan::TableScan, Required> {
        if !self.payment.matches(source) {
            return Err(Required::Snapshot);
        }
        self.payment
            .planned
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Required::Repeated)?;
        Ok(&self.scan)
    }
    /// Execute the one admitted official planner, preserving its actual result
    /// and original P. This introduces no alternate planner or runtime task.
    pub fn plan(self, execution: ExecutionSource) -> Result<PaidPlanned, PaidPlanError> {
        let scan = self
            .claim(execution.query_source())
            .map_err(PaidPlanError::Before)?;
        let execution = execution
            .bind_metadata(self.payment.clone())
            .map_err(PaidPlanError::Source)?;
        let result = execution.plan_files_inline(scan, &self.payment);
        match result {
            Ok(planned) => Ok(PaidPlanned {
                planned,
                scan: self,
            }),
            Err(cause) => Err(PaidPlanError::Official(PaidPlanFailure {
                cause,
                _payment: Arc::clone(&self.payment),
            })),
        }
    }
}
/// Drop task/metadata execution payloads before the original scan/payment.
/// Integration still must bind this same payment to MetadataReader's state and
/// every physical/Arrow/error alias; this wrapper is not a lease for bare clones.
pub struct PaidPlanned {
    planned: PlannedExecution,
    scan: PaidScan,
}
impl fmt::Debug for PaidPlanned {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalPaidInlinePlan")
    }
}
impl PaidPlanned {
    pub(super) fn execution(&self) -> &ExecutionSource {
        self.planned.execution()
    }
    pub(super) fn read_checked(
        self,
        reader: Arc<super::reader::NativeReader>,
    ) -> iceberg::Result<iceberg::arrow::ScanResult> {
        // Consume the exact planned tasks and their bound execution. No hidden
        // planner/executor, raw FileIO or independently rebuilt plan is used.
        let (tasks, _execution) = self.planned.into_parts();
        self.scan.scan.read_planned_checked_inline(tasks, reader)
    }
    pub fn task_count(&self) -> usize {
        self.planned.task_count()
    }
    pub fn matches(&self, source: &QuerySource) -> bool {
        self.scan.payment.matches(source)
    }
}
#[derive(Debug)]
pub enum PaidPlanError {
    Before(Required),
    Source(RangeError),
    Official(PaidPlanFailure),
}
pub struct PaidPlanFailure {
    cause: PlanningError,
    _payment: Arc<PlanningPayment>,
}
impl fmt::Debug for PaidPlanFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.cause, f)
    }
}
impl fmt::Display for PaidPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Before(_) => f.write_str("One original paid inline plan required"),
            Self::Source(e) => e.fmt(f),
            Self::Official(v) => fmt::Display::fmt(&v.cause, f),
        }
    }
}
impl std::error::Error for PaidPlanError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Official(v) => Some(&v.cause),
            Self::Source(e) => Some(e),
            Self::Before(_) => None,
        }
    }
}

/// Before variants are static and allocate nothing. The actual original
/// official cause is preserved in one prior-paid Arc with its original owner
/// on the covered builder error branch, never formatted or recreated here.
#[derive(Debug)]
pub enum BuildError {
    Before(Required),
    Official(Arc<BuildFailure>),
}
pub struct BuildFailure {
    cause: iceberg::Error,
    _payment: Arc<PlanningPayment>,
}
impl fmt::Debug for BuildFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.cause, f)
    }
}
impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Before(_) => f.write_str("Inline planning source profile required"),
            Self::Official(v) => fmt::Display::fmt(&v.cause, f),
        }
    }
}
impl std::error::Error for BuildError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Official(v) => Some(&v.cause),
            _ => None,
        }
    }
}

fn named(
    values: &[iceberg::spec::checked_records::requested_layouts::NamedLayout],
    name: &str,
) -> Result<Layout, Required> {
    values
        .iter()
        .find(|v| v.name == name)
        .map(|v| v.layout)
        .ok_or(Required::Layouts)
}
fn string(n: usize) -> Result<usize, Required> {
    Ok(m::mul(n, size_of::<u8>())?)
}
fn copied_slice(n: usize, element: Layout) -> Result<usize, Required> {
    Ok(m::mul(n, element.size())?)
}
fn add(total: &mut usize, n: usize) -> Result<(), Required> {
    *total = m::add(*total, n)?;
    Ok(())
}

/// Real captured inputs only; no transformed/mutated object is constructed to
/// discover q. Actual official constructor/cache history remains separately
/// qualified. The original covered Session must outlive the returned payment.
pub fn quote(
    snapshot: &RetainedSnapshot,
    projection: Option<&[String]>,
    official_predicate_present: bool,
) -> Result<PlanningQuote, Required> {
    if super::bootstrap::declared_empty(snapshot) {
        return quote_empty_borrowed(
            snapshot.table_metadata(),
            projection,
            official_predicate_present,
        );
    }
    let CapturedSelection::Snapshot(id) = snapshot.selection() else {
        return Err(Required::Snapshot);
    };
    let list = snapshot.manifest_list().ok_or(Required::Snapshot)?;
    quote_borrowed(
        snapshot.table_metadata(),
        id,
        list,
        snapshot
            .occurrences()
            .iter()
            .map(|o| (o.parent_index(), o.manifest())),
        projection,
        official_predicate_present,
    )
}

/// Official TableScanBuilder::build's canonical no-current early branch makes
/// no PlanContext/index/manifest/task. It still clones selected names and the
/// empty FileIO config. Source authority is checked only by quote(snapshot).
pub(crate) fn quote_empty_borrowed(
    table: &TableMetadata,
    projection: Option<&[String]>,
    predicate: bool,
) -> Result<PlanningQuote, Required> {
    if table.current_snapshot_id().is_some() {
        return Err(Required::Snapshot);
    }
    if predicate {
        return Err(Required::Predicate);
    }
    if !matches!(
        table.format_version(),
        FormatVersion::V1 | FormatVersion::V2
    ) {
        return Err(Required::Version);
    }
    let schema = table.current_schema();
    retained_storage::schema(schema.as_ref()).map_err(|_| Required::CapturedHistory)?;
    let fields = schema.as_struct().fields();
    if fields.len() > 16 {
        return Err(Required::PrimitiveColumns);
    }
    let mut scan_controls = m::arc(Layout::new::<PlanningPayment>())?;
    if let Some(names) = projection {
        if names.len() > 16 {
            return Err(Required::Projection);
        }
        add(
            &mut scan_controls,
            m::vector(names.len(), Layout::new::<String>())?,
        )?;
        for name in names {
            if name.starts_with('_') || !fields.iter().any(|field| field.name == *name) {
                return Err(Required::Projection);
            }
            add(&mut scan_controls, string(name.len())?)?;
        }
    }
    let first_error = m::sum(&[
        m::arc(super::metadata::inline_failure_layout())?,
        m::arc(Layout::new::<PlanningFailure>())?,
    ])?
    .max(m::arc(Layout::new::<BuildFailure>())?);
    Ok(PlanningQuote {
        total: m::add(scan_controls, first_error)?,
        scan_controls,
        manifest_context_copies: 0,
        delete_index: 0,
        file_tasks: 0,
        first_error,
        data_entries: 0,
        delete_entries: 0,
        manifest_occurrences: 0,
        check_calls_upper: 1,
    })
}

/// Arithmetic/test seam over already captured immutable official objects. It
/// grants no source authority and performs no reads/clones/constructors. The
/// production wrapper above obtains every object from the same covered input.
pub(crate) fn quote_borrowed<'a, I>(
    table: &TableMetadata,
    id: i64,
    list: &ManifestList,
    occurrences: I,
    projection: Option<&[String]>,
    official_predicate_present: bool,
) -> Result<PlanningQuote, Required>
where
    I: Iterator<Item = (usize, &'a Manifest)> + Clone,
{
    if official_predicate_present {
        return Err(Required::Predicate);
    }
    if !matches!(
        table.format_version(),
        FormatVersion::V1 | FormatVersion::V2
    ) {
        return Err(Required::Version);
    }
    if table
        .properties()
        .contains_key("schema.name-mapping.default")
    {
        return Err(Required::NameMapping);
    }
    let selected = table.snapshot_by_id(id).ok_or(Required::Snapshot)?;
    let schema = match selected.schema_id() {
        Some(id) => table.schema_by_id(id).ok_or(Required::Snapshot)?,
        None => table.current_schema(),
    };
    let partitioned = table.partition_specs_iter().any(|s| !s.fields().is_empty());
    if partitioned && table.partition_specs_iter().len() > 1 {
        return Err(Required::Partition);
    }
    for spec in table.partition_specs_iter() {
        crate::official_quote::identity_partition::spec(spec, schema)
            .map_err(|_| Required::Partition)?;
    }
    let fields = schema.as_struct().fields();
    if fields.len() > 16
        || fields
            .iter()
            .any(|f| !matches!(f.field_type.as_ref(), Type::Primitive(_)))
    {
        return Err(Required::PrimitiveColumns);
    }
    // Pure getter validates already-warmed immutable history. It is NOT a new
    // schema constructor bill and never calls field_by_* / get_or_init.
    retained_storage::schema(schema.as_ref()).map_err(|_| Required::CapturedHistory)?;
    let project = projection.map_or(fields.len(), <[String]>::len);
    let mut select_strings = 0;
    if let Some(names) = projection {
        if names.len() > 16 {
            return Err(Required::Projection);
        }
        for name in names {
            // Reserved metadata projections have extra constructor families.
            // This positive slice rejects all leading '_' names explicitly.
            if name.starts_with('_') || !fields.iter().any(|f| f.name == *name) {
                return Err(Required::Projection);
            }
            add(&mut select_strings, string(name.len())?)?;
        }
    }

    let n = list.entries().len();
    if occurrences.clone().count() != n {
        return Err(Required::Occurrences);
    }
    let mut data = 0usize;
    let mut deletes = 0usize;
    let mut all_entries = 0usize;
    let mut data_payload = 0usize;
    let mut delete_payload = 0usize;
    let mut reference_key_payload = 0usize;
    let mut scoped_positions = 0usize;
    let mut partition_positions = 0usize;
    let mut partition_equalities = 0usize;
    let mut partition_key_payload = 0usize;
    for (expected, (parent_index, manifest)) in occurrences.enumerate() {
        if parent_index != expected {
            return Err(Required::Occurrences);
        }
        let parent = list
            .entries()
            .get(parent_index)
            .ok_or(Required::Occurrences)?;
        let header = manifest.metadata();
        if header.format_version != table.format_version() {
            return Err(Required::Version);
        }
        if header.partition_spec.spec_id() != parent.partition_spec_id
            || header.content != parent.content
            || table
                .partition_spec_by_id(parent.partition_spec_id)
                .is_none_or(|s| s.as_ref() != &header.partition_spec)
        {
            return Err(Required::Partition);
        }
        let partition =
            crate::official_quote::identity_partition::spec(&header.partition_spec, &header.schema)
                .map_err(|_| Required::Partition)?;
        for p in header.partition_spec.fields() {
            let actual = header
                .schema
                .as_struct()
                .fields()
                .iter()
                .find(|f| f.id == p.source_id)
                .ok_or(Required::Partition)?;
            let target = schema
                .as_struct()
                .fields()
                .iter()
                .find(|f| f.id == p.source_id)
                .ok_or(Required::Partition)?;
            if actual.field_type != target.field_type {
                return Err(Required::Partition);
            }
        }
        add(&mut all_entries, manifest.entries().len())?;
        for entry in manifest.entries() {
            // The official select_* functions skip dead entries before content
            // validation. Their context consists only of Arc/value copies here.
            if !entry.is_alive() {
                continue;
            }
            let file = entry.data_file();
            if file.file_format() != DataFileFormat::Parquet {
                return Err(Required::FileFormat);
            }
            let partition_clone = crate::official_quote::identity_partition::partition(
                file.partition(),
                &header.partition_spec,
                &header.schema,
            )
            .map_err(|_| Required::Partition)?;
            let borrowed = file.checked_inline_planning_fields();
            match (parent.content, entry.content_type()) {
                (ManifestContentType::Data, DataContentType::Data) => {
                    add(&mut data, 1)?;
                    add(&mut data_payload, string(file.file_path().len())?)?;
                    // Context clones the actual DataFile partition into THIS
                    // task. Its builder validate() independently creates and
                    // drops partition_type, a separate real request family.
                    add(&mut data_payload, partition_clone)?;
                    add(
                        &mut data_payload,
                        crate::official_quote::identity_partition::derived_type(partition, false)
                            .map_err(|_| Required::Arithmetic)?,
                    )?;
                    add(
                        &mut data_payload,
                        copied_slice(project, Layout::new::<i32>())?,
                    )?;
                    add(
                        &mut data_payload,
                        file.key_metadata().map_or(0, <[u8]>::len),
                    )?;
                }
                (
                    ManifestContentType::Deletes,
                    DataContentType::PositionDeletes | DataContentType::EqualityDeletes,
                ) => {
                    if borrowed.content_offset.is_some_and(|n| n < 0)
                        || borrowed.content_size_in_bytes.is_some_and(|n| n < 0)
                        || (borrowed.content_offset.is_some()
                            && borrowed.content_size_in_bytes.is_none())
                    {
                        return Err(Required::DeleteCoordinates);
                    }
                    add(&mut deletes, 1)?;
                    add(&mut delete_payload, string(file.file_path().len())?)?;
                    if let Some(ids) = borrowed.equality_ids {
                        add(
                            &mut delete_payload,
                            copied_slice(ids.len(), Layout::new::<i32>())?,
                        )?;
                    }
                    if let Some(path) = borrowed.referenced_data_file {
                        add(&mut delete_payload, string(path.len())?)?;
                    }
                    add(
                        &mut delete_payload,
                        file.key_metadata().map_or(0, <[u8]>::len),
                    )?;
                    if entry.content_type() == DataContentType::EqualityDeletes
                        && !file.partition().fields().is_empty()
                    {
                        add(&mut partition_equalities, 1)?;
                        add(&mut partition_key_payload, partition_clone)?;
                    }
                    if entry.content_type() == DataContentType::PositionDeletes {
                        if let Some(path) = index_reference(file, borrowed.referenced_data_file) {
                            add(&mut scoped_positions, 1)?;
                            // referenced_data_file() / equal bounds clone one
                            // source String before hash entry insertion, even
                            // when a key equal to an earlier one already exists.
                            add(&mut reference_key_payload, string(path.len())?)?;
                        } else {
                            add(&mut partition_positions, 1)?;
                            // entry(partition.clone()) runs even for an equal
                            // existing key. Each actual input owns its own new
                            // Struct Vec/String clone before map insertion.
                            add(&mut partition_key_payload, partition_clone)?;
                        }
                    }
                }
                _ => return Err(Required::EntryContent),
            }
        }
    }

    // These are genuine private layouts returned by the inventoried source;
    // there are no mirror structs or guessed private constants in native code.
    let layouts = iceberg::scan::checked_inline_planning_layouts();
    let mut scan_controls = m::arc(Layout::new::<PlanningPayment>())?;
    // TableScanBuilder::build formats its snapshot-not-found message before the
    // lookup (scan/mod.rs 350-354) and drops it once the snapshot is found.
    // core 1.98.1 fmt/mod.rs 754-805 pre-doubles the literal pieces; the
    // widest i64 still fits in that capacity, so the String never grows.
    add(
        &mut scan_controls,
        m::mul(2, "Snapshot with id ".len() + " not found".len())?,
    )?;
    for label in [
        "InlinePartitionFilterCache",
        "InlineManifestEvaluatorCache",
        "InlineExpressionEvaluatorCache",
    ] {
        add(&mut scan_controls, m::arc(named(&layouts, label)?)?)?;
    }
    add(&mut scan_controls, m::arc(Layout::new::<Vec<i32>>())?)?;
    add(
        &mut scan_controls,
        m::vector(project, Layout::new::<i32>())?,
    )?;
    if projection.is_some() {
        add(
            &mut scan_controls,
            m::vector(project, Layout::new::<String>())?,
        )?;
        add(&mut scan_controls, select_strings)?;
    }
    add(
        &mut scan_controls,
        m::arc(Layout::new::<std::collections::HashMap<i64, SortOrderRef>>())?,
    )?;
    add(
        &mut scan_controls,
        m::hash(
            table.sort_orders_iter().len(),
            Layout::new::<(i64, SortOrderRef)>(),
        )?,
    )?;

    // One MFC clone per parent. This source getter counts original capacities
    // of all path/key/summary backing stores; copied lengths cannot exceed
    // them. Its extra root/list-Vec terms conservatively overcount, and are
    // stated rather than pretending a whole new list is actually constructed.
    let manifest_context_copies =
        retained_storage::manifest_list(list).map_err(|_| Required::CapturedHistory)?;
    let context = named(&layouts, "InlineDeleteContext")?;
    let context_arc = named(&layouts, "InlineDeleteContextArc")?;
    let mut delete_index = m::vector(deletes, context)?;
    add(&mut delete_index, m::mul(deletes, m::arc(context)?)?)?;
    add(
        &mut delete_index,
        named(&layouts, "InlinePopulatedDeleteIndex")?.size(),
    )?;
    add(
        &mut delete_index,
        m::arc(named(&layouts, "InlineDeleteIndexState")?)?,
    )?;
    // The source puts each context in exactly one global/list bucket. Across
    // all groups, sum of geometric Vec requests <=4*D Arc slots (min cap4),
    // covered by vector(D, actual Arc<DeleteFileContext> Layout).
    add(&mut delete_index, m::vector(deletes, context_arc)?)?;
    add(
        &mut delete_index,
        m::hash(scoped_positions, named(&layouts, "InlinePosPathEntry")?)?,
    )?;
    // Both official maps have EXACTLY this same private tuple type:
    // (Struct,Vec<Arc<DeleteFileContext>>). Reflect once, count each map's
    // independent source growth; no representation mirror or shared payment.
    let partition_entry = named(&layouts, "InlinePosPartitionEntry")?;
    add(
        &mut delete_index,
        m::hash(partition_positions, partition_entry)?,
    )?;
    add(
        &mut delete_index,
        m::hash(partition_equalities, partition_entry)?,
    )?;
    add(&mut delete_index, partition_key_payload)?;
    add(&mut delete_index, reference_key_payload)?;
    // The non-Puffin family keeps dvs_by_referenced_data_file empty. Existing
    // grouped Vec<Arc<Context>> history above covers each delete exactly once.

    let mut file_tasks = m::vector(data, Layout::new::<FileScanTask>())?;
    add(&mut file_tasks, data_payload)?;
    // A no-predicate data task may match every live admitted delete. Count
    // A*D potential DTOs/payload copies from THIS actual captured graph. It is
    // a conservative source multiplicity, never compressed-byte expansion.
    add(
        &mut file_tasks,
        m::mul(
            data,
            m::vector(deletes, Layout::new::<FileScanTaskDeleteFile>())?,
        )?,
    )?;
    add(&mut file_tasks, m::mul(data, delete_payload)?)?;

    // Inline check_live aborts on its FIRST error, despite 2+2*N+E checks.
    // All other Error::new branches are excluded by the borrowed guards and
    // private fresh, serial, never-written delete-index lock. The original
    // checkpoint's deep cause already owns its original SDK P/W payment.
    let callback_error = m::sum(&[
        m::arc(super::metadata::inline_failure_layout())?,
        m::arc(Layout::new::<PlanningFailure>())?,
    ])?;
    // A failed build never enters the inline planner. Keep its genuine typed
    // cause/owner shell too; max is from these disjoint source branches.
    let first_error = callback_error.max(m::arc(Layout::new::<BuildFailure>())?);
    let total = m::sum(&[
        scan_controls,
        manifest_context_copies,
        delete_index,
        file_tasks,
        first_error,
    ])?;
    Ok(PlanningQuote {
        total,
        scan_controls,
        manifest_context_copies,
        delete_index,
        file_tasks,
        first_error,
        data_entries: data,
        delete_entries: deletes,
        manifest_occurrences: n,
        check_calls_upper: m::sum(&[2, m::mul(2, n)?, all_entries])?,
    })
}

fn index_reference<'a>(file: &'a DataFile, explicit: Option<&'a str>) -> Option<&'a str> {
    if explicit.is_some() {
        return explicit;
    }
    // Same borrowed facts used by the official index fallback. This only
    // prices its clone; it does not perform selection or produce a file task.
    let lower = file
        .lower_bounds()
        .get(&iceberg::metadata_columns::RESERVED_FIELD_ID_DELETE_FILE_PATH)?;
    let upper = file
        .upper_bounds()
        .get(&iceberg::metadata_columns::RESERVED_FIELD_ID_DELETE_FILE_PATH)?;
    if lower != upper {
        return None;
    }
    match lower.literal() {
        iceberg::spec::PrimitiveLiteral::String(path) => Some(path),
        _ => None,
    }
}
