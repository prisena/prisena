//! Original-P construction of the immutable official Table and expected schema.
//!
//! This is one concrete constructor slice, not a whole provider/scan/working
//! allowance. Only the closed native reader may clone its borrowed objects,
//! while retaining the exact BootstrapPayment through every resulting alias.
use std::alloc::Layout;
use std::fmt;
use std::sync::{Arc, OnceLock};

use arrow_schema::{Field, Schema, SchemaRef};
use datafusion::error::DataFusionError;
use iceberg::io::{FileIO, MemoryStorageFactory, Storage};
use iceberg::spec::checked_records::retained_storage;
use iceberg::spec::{FormatVersion, PrimitiveType, TableMetadata, Type};
use iceberg::{NamespaceIdent, TableIdent};
use iceberg_datafusion::IcebergStaticTableProvider;
use prisena_plugin_sdk::adapter::LocalLiveReadContext;
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease, QueryPlanningOwner};

use super::ranges::{QuerySource, RangeError};
use crate::official_quote::layout_math as m;
use crate::snapshot_capture::{CapturedSelection, RetainedSnapshot};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Required {
    Arithmetic,
    Version,
    Snapshot,
    CapturedHistory,
    ScalarSchema,
}
impl From<m::Overflow> for Required {
    fn from(_: m::Overflow) -> Self {
        Self::Arithmetic
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BootstrapQuote {
    total: usize,
    metadata: usize,
    table: usize,
    expected_schema: usize,
    controls: usize,
}
impl BootstrapQuote {
    pub fn total(&self) -> usize {
        self.total
    }
    pub fn metadata(&self) -> usize {
        self.metadata
    }
    pub fn table(&self) -> usize {
        self.table
    }
    pub fn expected_schema(&self) -> usize {
        self.expected_schema
    }
    pub fn controls(&self) -> usize {
        self.controls
    }
    /// Reserve the actual original P before any metadata/String/Arc/FileIO,
    /// Table, Arrow schema or provider constructor. No replacement account.
    pub fn reserve(&self, original: &QueryPlanningOwner) -> Result<PlanningLease, FundingError> {
        original.reserve(self.total)
    }
}

// Exact inventoried ToArrowSchemaConverter result source has three variants:
// Schema(ArrowSchema), Field(Field), Type(DataType), with NO hidden payload.
// Bound every repr(Rust) ordering by the maximum actual public payload Layout
// plus a complete usize discriminant and alignment padding. This is a source
// upper, not a reflected private Layout or a mirror/cast of the private enum;
// changing that complete source invalidates this quote/cohort proof.
fn visitor_result_upper() -> Result<Layout, Required> {
    let variants = [
        Layout::new::<Schema>(),
        Layout::new::<Field>(),
        Layout::new::<arrow_schema::DataType>(),
    ];
    let size = variants
        .iter()
        .map(Layout::size)
        .max()
        .ok_or(Required::Arithmetic)?;
    let alignment = variants
        .iter()
        .map(Layout::align)
        .max()
        .ok_or(Required::Arithmetic)?;
    Layout::from_size_align(m::align(size, alignment)?, alignment)
        .map_err(|_| Required::Arithmetic)?
        .extend(Layout::new::<usize>())
        .map(|(layout, _)| layout.pad_to_align())
        .map_err(|_| Required::Arithmetic)
}

pub fn quote(snapshot: &RetainedSnapshot) -> Result<BootstrapQuote, Required> {
    match snapshot.selection() {
        CapturedSelection::Snapshot(id) => quote_borrowed(snapshot.table_metadata(), id),
        _ if declared_empty(snapshot) => quote_declared_empty_borrowed(snapshot.table_metadata()),
        _ => Err(Required::Snapshot),
    }
}

/// No constructor/cache/clone/formatting occurs here. Source inputs have the
/// same frozen direct-serde history required by retained_storage. This five-
/// scalar family matches the currently checked physical decoder/forwarder;
/// unsupported schemas refuse before a constructor instead of guessing q.
pub fn quote_borrowed(table: &TableMetadata, snapshot_id: i64) -> Result<BootstrapQuote, Required> {
    if !matches!(
        table.format_version(),
        FormatVersion::V1 | FormatVersion::V2
    ) {
        return Err(Required::Version);
    }
    let snapshot = table
        .snapshot_by_id(snapshot_id)
        .ok_or(Required::Snapshot)?;
    let schema = table
        .schema_by_id(
            snapshot
                .schema_id()
                .unwrap_or_else(|| table.current_schema_id()),
        )
        .ok_or(Required::Snapshot)?;
    quote_schema(table, schema)
}
/// Pure constructor quote only. Native entry additionally requires the sealed
/// capture's explicit declaration and empty complete row closure below.
pub(crate) fn quote_declared_empty_borrowed(
    table: &TableMetadata,
) -> Result<BootstrapQuote, Required> {
    if table.current_snapshot_id().is_some() {
        return Err(Required::Snapshot);
    }
    quote_schema(table, table.current_schema())
}
/// NotDeclared and a metadata-only (row_members None) capture never prove this.
/// Canonical official no-current semantics, explicit source declaration and a
/// complete empty closure must all agree before the actual empty plan is used.
pub(super) fn declared_empty(snapshot: &RetainedSnapshot) -> bool {
    matches!(
        snapshot.selection(),
        CapturedSelection::DeclaredNone(
            prisena_iceberg::CurrentSnapshotDeclaration::ExplicitNull
                | prisena_iceberg::CurrentSnapshotDeclaration::ExplicitNone
        )
    ) && snapshot.table_metadata().current_snapshot_id().is_none()
        && snapshot.manifest_list().is_none()
        && snapshot.occurrences().is_empty()
        && snapshot
            .row_members()
            .is_some_and(<[super::BoundMember]>::is_empty)
}
fn quote_schema(
    table: &TableMetadata,
    schema: &iceberg::spec::SchemaRef,
) -> Result<BootstrapQuote, Required> {
    if !matches!(
        table.format_version(),
        FormatVersion::V1 | FormatVersion::V2
    ) {
        return Err(Required::Version);
    }
    let fields = schema.as_struct().fields();
    if fields.is_empty()
        || fields.len() > 16
        || fields.iter().any(|f| {
            !matches!(
                f.field_type.as_ref(),
                Type::Primitive(
                    PrimitiveType::Boolean
                        | PrimitiveType::Int
                        | PrimitiveType::Long
                        | PrimitiveType::Double
                        | PrimitiveType::String
                )
            )
        })
    {
        return Err(Required::ScalarSchema);
    }
    // Clone's fresh std/hashbrown groups have an at-most16 control suffix.
    // All source Strings/Vecs and immutable private capacities are read, not
    // reconstructed from JSON lengths. Shared pointees deliberately overcount.
    let metadata = m::add(
        retained_storage::table_metadata_clone(table).map_err(|_| Required::CapturedHistory)?,
        m::arc(Layout::new::<TableMetadata>())?,
    )?;
    let table_controls = m::sum(&[
        // new_with_memory initializes neither MemoryStorage nor its map. All
        // admitted reads use the held source; this is NOT a fallback authority.
        m::arc(Layout::new::<MemoryStorageFactory>())?,
        m::arc(Layout::new::<OnceLock<Arc<dyn Storage>>>())?,
        m::arc(iceberg::table::Table::checked_disabled_cache_layout())?,
        // The disabled cache (table.rs 165-170) still allocates its lazy Moka
        // cell behind an Arc (io/object_cache.rs 109-123), never initialized
        // at zero capacity.
        m::arc(iceberg::table::Table::checked_disabled_cache_cell_layout())?,
        // NamespaceIdent::new owns one String slot; names are private constants.
        m::vector(1, Layout::new::<String>())?,
        b"prisena".len(),
        b"data".len(),
    ])?;
    let expected_schema = flat_arrow_schema_bytes(schema.as_ref())?;
    let controls = m::sum(&[
        m::arc(Layout::new::<BootstrapPayment>())?,
        m::arc(Layout::new::<BootstrapSchemaOwner>())?,
        m::arc(Layout::new::<BootstrapFailure>())?,
        // Only the unexpected existing official cause conversion. All ordinary
        // Error::new branches are excluded by the concrete guards above and
        // by the fully populated readonly V1/V2 disabled-cache builder below.
        Layout::new::<iceberg::Error>().size(),
    ])?;
    Ok(BootstrapQuote {
        total: m::sum(&[metadata, table_controls, expected_schema, controls])?,
        metadata,
        table: table_controls,
        expected_schema,
        controls,
    })
}

/// Same official scalar schema conversion bill used by the bootstrap and
/// the transformer's lazy mapped schema. This is a borrowed source quote only;
/// each real invocation obtains its OWN original P or W before construction.
pub(super) fn flat_arrow_schema_bytes(schema: &iceberg::spec::Schema) -> Result<usize, Required> {
    flat_arrow_fields_bytes(schema.as_struct().fields().iter().map(AsRef::as_ref))
}
/// The same conversion of a schema holding exactly these top-level fields,
/// such as a Schema the official reader builds over a subset of a table.
pub(super) fn flat_arrow_fields_bytes<'a>(
    fields: impl Iterator<Item = &'a iceberg::spec::NestedField> + Clone,
) -> Result<usize, Required> {
    let n = fields.clone().count();
    if n > 16
        || fields.clone().any(|field| {
            !matches!(
                field.field_type.as_ref(),
                Type::Primitive(
                    PrimitiveType::Boolean
                        | PrimitiveType::Int
                        | PrimitiveType::Long
                        | PrimitiveType::Double
                        | PrimitiveType::String
                )
            )
        })
    {
        return Err(Required::ScalarSchema);
    }
    // visit_struct first owns Vec<the complete source-bounded result enum>. Converting
    // that vector to Fields creates n Arc<Field>s and an Arc slice, with a
    // temporary pointer Vec/boxed-slice conversion covered independently.
    let mut expected_schema = m::sum(&[
        m::vector(n, visitor_result_upper()?)?,
        m::vector(n, Layout::new::<Arc<Field>>())?,
        m::arc(Layout::array::<Arc<Field>>(n).map_err(|_| Required::Arithmetic)?)?,
        m::mul(n, m::arc(Layout::new::<Field>())?)?,
        m::arc(Layout::new::<Schema>())?,
    ])?;
    let copy = ordered_metadata_copy_bytes()?;
    for field in fields {
        let count = 1 + usize::from(field.doc.is_some());
        // Official ToArrowSchemaConverter::field (arrow/schema.rs 800-818):
        // cloned name, ID.to_string (signed i32, at most11 decimal bytes;32
        // covers selected fmt growth), exact constant metadata keys, optional
        // doc clone and its fresh map, then Arrow 60's ordered copy of it.
        expected_schema = m::add(
            expected_schema,
            m::sum(&[
                field.name.len(),
                b"PARQUET:field_id".len(),
                32,
                field.doc.as_ref().map_or(0, |doc| doc.len() + b"doc".len()),
                m::hash(count, Layout::new::<(String, String)>())?,
                copy,
            ])?,
        )?;
    }
    Ok(expected_schema)
}

/// Arrow 60 keeps a Field's metadata as an ordered map behind an Arc
/// (arrow-schema 60.2.0 metadata.rs 190-204, field.rs 347-355). Converting the
/// converter's HashMap of at most two entries copies it through
/// `BTreeMap::from_iter` (alloc 1.98.1 btree/map.rs 2539-2553): a pair Vec of
/// at least four slots, then one B-tree node, charged as internal (a parent
/// pointer and two u16 counters, eleven keys and values and twelve edges,
/// rounded to eight plus eight), then the Metadata's Arc. The caller prices
/// the HashMap and its Strings. This is the core step's field-ID map pattern.
pub(super) fn ordered_metadata_copy_bytes() -> Result<usize, m::Overflow> {
    let node = m::add(
        m::align(
            m::sum(&[
                size_of::<usize>(),
                4,
                m::mul(22, size_of::<String>())?,
                m::mul(12, size_of::<usize>())?,
            ])?,
            8,
        )?,
        8,
    )?;
    m::sum(&[
        m::mul(4, size_of::<(String, String)>())?,
        node,
        m::arc(Layout::new::<std::collections::BTreeMap<String, String>>())?,
    ])
}

/// Result-safe schema/P payload only: no current Job, source/read control,
/// Task, provider, plan or runtime. The full conservative constructor debit
/// remains paid while this independently built Arrow schema can be consumed.
pub struct BootstrapSchemaOwner {
    expected: SchemaRef,
    _lease: PlanningLease,
}
impl BootstrapSchemaOwner {
    pub fn schema(&self) -> &SchemaRef {
        &self.expected
    }
}
/// Concrete active original P/source binding. There is no constructor from a
/// usize/arbitrary owner, provider/reader back-reference or ownership cycle.
/// Cloning its schema owner extends the one real original debit separately.
pub struct BootstrapPayment {
    // Active Table metadata/source fields die before the schema/P payload.
    metadata: Arc<TableMetadata>,
    source: QuerySource,
    schema_owner: Arc<BootstrapSchemaOwner>,
}
impl BootstrapPayment {
    pub(super) fn query_source(&self) -> &QuerySource {
        &self.source
    }
    pub(super) fn matches(&self, source: &QuerySource) -> bool {
        self.source.same_owner(source)
    }
    pub(super) fn owns_table(&self, table: &iceberg::table::Table) -> bool {
        Arc::ptr_eq(&self.metadata, &table.metadata_ref())
    }
    /// Borrowing this schema does not attach payment to arbitrary naked Arc
    /// aliases. The closed reader stores this same payment through last use.
    pub fn expected_schema(&self) -> &SchemaRef {
        self.schema_owner.schema()
    }
    pub(super) fn schema_owner(&self) -> &Arc<BootstrapSchemaOwner> {
        &self.schema_owner
    }
}
impl fmt::Debug for BootstrapPayment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalBootstrapPayment")
    }
}

/// Both official payload and private expected schema die before the original
/// P owner. No naked provider/Schema Arc getter is exposed: actual integration
/// must move the payment into its factory and every error/buffer alias first.
pub struct PaidProvider {
    provider: IcebergStaticTableProvider,
    payment: Arc<BootstrapPayment>,
}
impl PaidProvider {
    pub fn new(
        source: &QuerySource,
        actual: &LocalLiveReadContext<'_>,
    ) -> Result<Self, BootstrapError> {
        source.check_job().map_err(BootstrapError::BeforeSource)?;
        source
            .validate_task(actual.task_context)
            .map_err(BootstrapError::BeforeSource)?;
        Self::with_runtime(source, iceberg::Runtime::new(actual.runtime))
    }
    /// Ordinary Query uses the same immutable official constructor after the
    /// actual borrowed Job/account/Task witness and original source binding.
    /// It does not synthesize a LocalLiveReadContext or replacement runtime.
    pub fn new_ordinary(
        source: &QuerySource,
        request: &prisena_plugin_sdk::adapter::QueryTableRequest<'_>,
    ) -> Result<Self, BootstrapError> {
        source
            .validate_ordinary(request)
            .map_err(BootstrapError::BeforeSource)?;
        Self::with_runtime(source, iceberg::Runtime::new(request.query_runtime))
    }
    fn with_runtime(
        source: &QuerySource,
        runtime: iceberg::Runtime,
    ) -> Result<Self, BootstrapError> {
        let q = quote(source.session()).map_err(BootstrapError::Before)?;
        let lease = q
            .reserve(&source.planning())
            .map_err(BootstrapError::Funding)?;
        let provider = match source.session().selection() {
            CapturedSelection::Snapshot(id) => {
                construct(source.session().table_metadata(), id, runtime)
            }
            _ if declared_empty(source.session()) => {
                construct_empty(source.session().table_metadata(), runtime)
            }
            _ => return Err(BootstrapError::Before(Required::Snapshot)),
        };
        let provider = match provider {
            Ok(provider) => provider,
            Err(cause) => {
                return Err(BootstrapError::Official(Arc::new(BootstrapFailure {
                    cause,
                    _source: source.clone(),
                    _lease: lease,
                })));
            }
        };
        let schema_owner = Arc::new(BootstrapSchemaOwner {
            expected: provider.schema_ref().clone(),
            _lease: lease,
        });
        let payment = Arc::new(BootstrapPayment {
            metadata: provider.table().metadata_ref(),
            source: source.clone(),
            schema_owner,
        });
        Ok(Self { provider, payment })
    }
    /// Borrow only. The eventual native reader may clone while storing the
    /// exact payment; arbitrary Schema/Field clones do not acquire payment.
    pub fn schema(&self) -> &SchemaRef {
        self.provider.schema_ref()
    }
    /// The actual planning constructor keeps this same bootstrap payment;
    /// schema/metadata aliases cannot outlive it by dropping PaidProvider.
    pub fn prepare_scan(
        &self,
        projection: Option<&[String]>,
        parallelism: std::num::NonZeroUsize,
    ) -> Result<super::planning_quote::PaidScan, PreparedScanError> {
        let source = &self.payment.source;
        let quote = super::planning_quote::quote(source.session(), projection, false)
            .map_err(PreparedScanError::Quote)?;
        let payment =
            super::planning_quote::PlanningPayment::new(source, quote, self.payment.clone())
                .map_err(PreparedScanError::Source)?;
        payment
            .build_scan(self.provider.table(), projection, parallelism)
            .map_err(PreparedScanError::Build)
    }
    pub fn expected(
        &self,
        projection: Option<&[usize]>,
    ) -> Result<
        Arc<super::expected_schema::ProjectedExpected>,
        super::expected_schema::ProjectionError,
    > {
        super::expected_schema::ProjectedExpected::new(self.payment.clone(), projection)
    }
    pub(super) fn official(&self) -> &IcebergStaticTableProvider {
        &self.provider
    }
    pub fn payment(&self) -> &Arc<BootstrapPayment> {
        &self.payment
    }
}
impl fmt::Debug for PaidProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PaidCapturedStaticProvider")
    }
}

// Exactly one fully guarded constructor route, shared with focused source
// tests. Caller must own BootstrapQuote on original P before entering this fn.
fn construct(
    table: &TableMetadata,
    snapshot_id: i64,
    runtime: iceberg::Runtime,
) -> datafusion::error::Result<IcebergStaticTableProvider> {
    let table = construct_table(table, runtime)?;
    IcebergStaticTableProvider::try_new_from_table_snapshot(table, snapshot_id)
        .map(IcebergStaticTableProvider::with_residual_filters)
}

fn construct_empty(
    table: &TableMetadata,
    runtime: iceberg::Runtime,
) -> datafusion::error::Result<IcebergStaticTableProvider> {
    let table = construct_table(table, runtime)?;
    IcebergStaticTableProvider::try_new_from_table(table)
        .map(IcebergStaticTableProvider::with_residual_filters)
}
fn construct_table(
    table: &TableMetadata,
    runtime: iceberg::Runtime,
) -> datafusion::error::Result<iceberg::table::Table> {
    iceberg::table::Table::builder()
        .metadata(Arc::new(table.clone()))
        .identifier(TableIdent::new(
            NamespaceIdent::new("prisena".to_owned()),
            "data".to_owned(),
        ))
        .file_io(FileIO::new_with_memory())
        .runtime(runtime)
        .readonly(true)
        .disable_cache()
        .build()
        .map_err(|e| DataFusionError::External(Box::new(e)))
}

pub struct BootstrapFailure {
    cause: DataFusionError,
    _source: QuerySource,
    _lease: PlanningLease,
}
impl fmt::Debug for BootstrapFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl fmt::Display for BootstrapFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::error::Error for BootstrapFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.cause)
    }
}
#[derive(Debug)]
pub enum BootstrapError {
    Before(Required),
    BeforeSource(RangeError),
    Funding(FundingError),
    Official(Arc<BootstrapFailure>),
}
impl fmt::Display for BootstrapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Before(_) => {
                f.write_str("Source-qualified flat captured Table constructor required")
            }
            Self::BeforeSource(e) => e.fmt(f),
            Self::Funding(e) => e.fmt(f),
            Self::Official(e) => e.fmt(f),
        }
    }
}
impl std::error::Error for BootstrapError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Before(_) => None,
            Self::BeforeSource(e) => Some(e),
            Self::Funding(e) => Some(e),
            Self::Official(e) => Some(e.as_ref()),
        }
    }
}

#[derive(Debug)]
pub enum PreparedScanError {
    Quote(super::planning_quote::Required),
    Source(RangeError),
    Build(super::planning_quote::BuildError),
}

impl fmt::Display for PreparedScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Quote(_) => f.write_str("Source-qualified inline planning profile required"),
            Self::Source(cause) => cause.fmt(f),
            Self::Build(cause) => cause.fmt(f),
        }
    }
}
impl std::error::Error for PreparedScanError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Quote(_) => None,
            Self::Source(cause) => Some(cause),
            Self::Build(cause) => Some(cause),
        }
    }
}
