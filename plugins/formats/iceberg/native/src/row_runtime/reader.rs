//! Concrete held-source implementation of the official checked reader seam.
//!
//! Its own controls/typed refusals are prepaid on original P. It grants no
//! whole-working qualification: the official process stages still must obtain
//! their before-constructor same-W receipts before this reader may execute in
//! the ordinary plugin factory. No stock FileIO/Parquet fallback is provided.
use std::alloc::Layout;
use std::fmt;
use std::sync::Arc;

use arrow_schema::{DataType, SchemaRef};
use iceberg::arrow::{
    CheckedEqualityControl, CheckedParquetFile, CheckedParquetReader, CheckedPositionControl,
    CheckedProcessingControl, CheckedReadRefusal, CheckedWorkOwner, ScanMetrics,
};
use iceberg::spec::DataContentType;
use prisena_parquet_admission::physical::{PhysicalError, PhysicalLimits};
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease};

use super::members::MemberRole;
use super::ranges::{ExecutionSource, RangeError};
use super::schema_escrow::RegisteredExpected;
use super::transform_quote::{IdentityControl, IdentityRefusal};
use crate::official_quote::layout_math as m;

const PROFILE: [CheckedReadRefusal; 5] = [
    CheckedReadRefusal::TaskProfile,
    CheckedReadRefusal::SchemaProfile,
    CheckedReadRefusal::DeleteProfile,
    CheckedReadRefusal::RowPosition,
    CheckedReadRefusal::DeleteState,
];
const FUNDING: [FundingError; 6] = [
    FundingError::ResourceContext,
    FundingError::Capacity,
    FundingError::Arithmetic,
    FundingError::Accounting,
    FundingError::ControlStorage,
    FundingError::Platform,
];
struct ReaderOwner {
    execution: ExecutionSource,
    expected: RegisteredExpected,
    #[cfg(feature = "test-support")]
    drop_counter: std::sync::OnceLock<Arc<std::sync::atomic::AtomicUsize>>,
    // This real debit survives the reader, static errors and open failures.
    _payment: PlanningLease,
}
#[cfg(feature = "test-support")]
impl Drop for ReaderOwner {
    fn drop(&mut self) {
        if let Some(counter) = self.drop_counter.get() {
            counter.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        }
    }
}
#[derive(Clone, Copy, Debug)]
enum StaticReason {
    Profile(CheckedReadRefusal),
    Funding(FundingError),
    Identity(IdentityRefusal),
}
struct StaticFailure {
    reason: StaticReason,
    _owner: Arc<ReaderOwner>,
}
impl fmt::Debug for StaticFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.reason.fmt(f)
    }
}
impl fmt::Display for StaticFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.reason {
            StaticReason::Profile(reason) => {
                write!(f, "Unadmitted checked Iceberg read: {reason:?}")
            }
            StaticReason::Funding(cause) => cause.fmt(f),
            StaticReason::Identity(cause) => write!(f, "Unadmitted checked processing: {cause:?}"),
        }
    }
}
impl std::error::Error for StaticFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.reason {
            StaticReason::Funding(e) => Some(e),
            StaticReason::Profile(_) | StaticReason::Identity(_) => None,
        }
    }
}
struct OpenFailure {
    cause: PhysicalError<RangeError>,
    _owner: Arc<ReaderOwner>,
    _payment: PlanningLease,
}
impl fmt::Debug for OpenFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl fmt::Display for OpenFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.cause.fmt(f)
    }
}
impl std::error::Error for OpenFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(super::ranges::physical_cause(&self.cause))
    }
}

// The mapped delete stream is consumed inside the original official parser.
// Its schema and inner Box die before this original-P receipt is refunded.
struct DeleteStreamOwner {
    _schema: CheckedWorkOwner,
    _reader: Arc<ReaderOwner>,
    _payment: PlanningLease,
}
pub struct NativeReader {
    profiles: [Arc<StaticFailure>; PROFILE.len()],
    funding: [Arc<StaticFailure>; FUNDING.len()],
    processing: Arc<dyn CheckedProcessingControl>,
    positions: Arc<dyn CheckedPositionControl>,
    equality: Arc<dyn CheckedEqualityControl>,
    owner: Arc<ReaderOwner>,
    batch_rows: usize,
}
impl fmt::Debug for NativeReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OriginalHeldIcebergReader")
    }
}
fn math<T>(value: Result<T, m::Overflow>) -> Result<T, RangeError> {
    value.map_err(|_| RangeError::Refused("Checked reader control layout overflow"))
}
impl NativeReader {
    /// Only the concrete reader/error controls. Existing helper preparation,
    /// file/schema/iterator controls and official processing P/W are separate.
    pub fn control_bytes() -> Result<usize, RangeError> {
        math(m::sum(&[
            math(m::arc(Layout::new::<Self>()))?,
            math(m::arc(Layout::new::<ReaderOwner>()))?,
            math(m::mul(
                PROFILE.len() + FUNDING.len() + 3,
                math(m::arc(Layout::new::<StaticFailure>()))?,
            ))?,
        ]))
    }
    /// The concrete separately-paid expected schema for this projection. Its
    /// same-source owner is mandatory; a naked SchemaRef cannot substitute for
    /// the original debit. No Task is retained.
    pub(super) fn new(
        execution: ExecutionSource,
        expected: RegisteredExpected,
        requested_batch_rows: usize,
    ) -> Result<Arc<Self>, RangeError> {
        if !execution.has_planned_metadata() {
            return Err(RangeError::Refused("Actual completed inline plan required"));
        }
        if !expected.matches(execution.query_source()) {
            return Err(RangeError::Refused(
                "Different original expected-schema payment",
            ));
        }
        if requested_batch_rows == 0 {
            return Err(RangeError::Refused(
                "Nonzero actual Query batch size required",
            ));
        }
        let payment = execution
            .query_source()
            .planning()
            .reserve(Self::control_bytes()?)?;
        let owner = Arc::new(ReaderOwner {
            execution,
            expected,
            #[cfg(feature = "test-support")]
            drop_counter: std::sync::OnceLock::new(),
            _payment: payment,
        });
        let profiles = std::array::from_fn(|i| {
            Arc::new(StaticFailure {
                reason: StaticReason::Profile(PROFILE[i]),
                _owner: owner.clone(),
            })
        });
        let funding = std::array::from_fn(|i| {
            Arc::new(StaticFailure {
                reason: StaticReason::Funding(FUNDING[i]),
                _owner: owner.clone(),
            })
        });
        // These errors and the original ReaderOwner were paid on P before
        // their Arcs. The W control captures only those earlier owners; no
        // Reader/Control/metrics/Task back-edge is introduced.
        let identities = [
            IdentityRefusal::Profile,
            IdentityRefusal::Owner,
            IdentityRefusal::Repeated,
        ]
        .map(|reason| {
            Arc::new(StaticFailure {
                reason: StaticReason::Identity(reason),
                _owner: owner.clone(),
            })
        });
        let refusal_funding = funding.clone();
        let processing = IdentityControl::new_registered_positions(
            &owner.execution,
            owner.expected.clone(),
            owner.clone(),
            move |reason| {
                let cause = match reason {
                    IdentityRefusal::Funding(reason) => {
                        refusal_funding[funding_index(reason)].clone()
                    }
                    IdentityRefusal::Profile => identities[0].clone(),
                    IdentityRefusal::Owner => identities[1].clone(),
                    IdentityRefusal::Repeated => identities[2].clone(),
                };
                iceberg::Error::from_shared_source(iceberg::ErrorKind::PreconditionFailed, cause)
            },
        )?;
        // THREE trait views of the SAME prior-paid concrete control Arc. No
        // second controller/account/receipt registry is allocated here.
        let positions = processing.clone();
        let equality = processing.clone();
        Ok(Arc::new(Self {
            profiles,
            funding,
            processing,
            positions,
            equality,
            owner,
            batch_rows: requested_batch_rows.min(PhysicalLimits::default().max_batch_rows),
        }))
    }
    /// Only before publication by the explicit observation constructor. This
    /// is an external fixture atomic, not a Reader/observer/source back-edge.
    #[cfg(feature = "test-support")]
    pub(super) fn observe_owner_drop(&self, counter: Arc<std::sync::atomic::AtomicUsize>) {
        assert!(
            self.owner.drop_counter.set(counter).is_ok(),
            "one reader drop probe"
        );
    }
    fn funding(&self, error: FundingError) -> iceberg::Error {
        let index = funding_index(error);
        iceberg::Error::from_shared_source(
            iceberg::ErrorKind::PreconditionFailed,
            self.funding[index].clone(),
        )
    }
}
fn funding_index(error: FundingError) -> usize {
    match error {
        FundingError::ResourceContext => 0,
        FundingError::Capacity => 1,
        FundingError::Arithmetic => 2,
        FundingError::Accounting => 3,
        FundingError::ControlStorage => 4,
        FundingError::Platform => 5,
    }
}
/// Borrowed admission of the concrete two-column position family. Metadata
/// content alone cannot reinterpret an arbitrary same-type data payload. The
/// official parser still owns NULL/negative/path/run semantics; no decoder or
/// name/position fallback is introduced. Optional row/nested payload is later.
pub(crate) fn position_schema(file: &CheckedParquetFile) -> bool {
    if file.arrow_schema.fields().len() != 2 || file.parquet_schema.num_columns() != 2 {
        return false;
    }
    let key = datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
    for (index, (name, datatype, id)) in [
        ("file_path", DataType::Utf8, 2147483546),
        ("pos", DataType::Int64, 2147483545),
    ]
    .into_iter()
    .enumerate()
    {
        let field = file.arrow_schema.field(index);
        let leaf = file.parquet_schema.column(index);
        let basic = leaf.self_type().get_basic_info();
        if field.name() != name
            || field.data_type() != &datatype
            || !super::projection_source::canonical_id(field.metadata().get(key), id)
            || leaf.path().parts().len() != 1
            || leaf.path().parts()[0] != name
            || !basic.has_id()
            || basic.id() != id
        {
            return false;
        }
    }
    true
}
impl CheckedParquetReader for NativeReader {
    fn processing_control(&self) -> Option<Arc<dyn CheckedProcessingControl>> {
        // Mandatory for this concrete native reader. Default None in the
        // inventoried source remains solely for its trusted source callers.
        Some(self.processing.clone())
    }
    fn position_control(&self) -> Option<Arc<dyn CheckedPositionControl>> {
        Some(self.positions.clone())
    }
    fn equality_control(&self) -> Option<Arc<dyn CheckedEqualityControl>> {
        Some(self.equality.clone())
    }
    fn before_delete_stream(
        &self,
        inner: Layout,
        schema_owner: CheckedWorkOwner,
    ) -> iceberg::Result<CheckedWorkOwner> {
        let bytes = m::sum(&[
            inner.size(),
            m::arc(Layout::new::<DeleteStreamOwner>())
                .map_err(|_| self.funding(FundingError::Arithmetic))?,
        ])
        .map_err(|_| self.funding(FundingError::Arithmetic))?;
        let payment = self
            .owner
            .execution
            .query_source()
            .planning()
            .reserve(bytes)
            .map_err(|cause| self.funding(cause))?;
        Ok(Arc::new(DeleteStreamOwner {
            _schema: schema_owner,
            _reader: self.owner.clone(),
            _payment: payment,
        }))
    }
    fn open(
        &self,
        path: &str,
        extent: u64,
        role: DataContentType,
        key_metadata: Option<&[u8]>,
        metrics: &ScanMetrics,
    ) -> iceberg::Result<CheckedParquetFile> {
        if key_metadata.is_some() {
            return Err(self.refusal(CheckedReadRefusal::TaskProfile));
        }
        let role = match role {
            DataContentType::Data => MemberRole::Data,
            DataContentType::PositionDeletes => MemberRole::PositionDelete,
            DataContentType::EqualityDeletes => MemberRole::EqualityDelete,
        };
        // Each real open separately prepays its one possible typed physical
        // failure; arbitrary repeated opens do not reuse a numeric allowance.
        let bytes = match m::arc(Layout::new::<OpenFailure>()) {
            Ok(bytes) => bytes,
            Err(_) => return Err(self.funding(FundingError::Arithmetic)),
        };
        let payment = self
            .owner
            .execution
            .query_source()
            .planning()
            .reserve(bytes)
            .map_err(|cause| self.funding(cause))?;
        let file = self
            .owner
            .execution
            .open_declared_with_metrics(path, extent, role, self.batch_rows, metrics)
            .map_err(|cause| {
                iceberg::Error::from_shared_source(
                    iceberg::ErrorKind::DataInvalid,
                    Arc::new(OpenFailure {
                        cause,
                        _owner: self.owner.clone(),
                        _payment: payment,
                    }),
                )
            })?;
        if role == MemberRole::PositionDelete && !position_schema(&file) {
            return Err(self.refusal(CheckedReadRefusal::DeleteProfile));
        }
        Ok(file)
    }
    fn expected_schema(&self) -> &SchemaRef {
        self.owner.expected.schema()
    }
    fn refusal(&self, reason: CheckedReadRefusal) -> iceberg::Error {
        let index = match reason {
            CheckedReadRefusal::TaskProfile => 0,
            CheckedReadRefusal::SchemaProfile => 1,
            CheckedReadRefusal::DeleteProfile => 2,
            CheckedReadRefusal::RowPosition => 3,
            CheckedReadRefusal::DeleteState => 4,
        };
        iceberg::Error::from_shared_source(
            iceberg::ErrorKind::FeatureUnsupported,
            self.profiles[index].clone(),
        )
    }
}

/// Typed category observation only; this does not admit a reader or source.
#[cfg(feature = "test-support")]
pub use iceberg::ErrorKind as PositionParserErrorKind;
/// Borrowed actual parser cause, original receipt and physical-schema owner.
/// No Weak/strong alias escapes this view, so observation cannot extend a raw
/// schema/control header after its original payment refunds.
#[cfg(feature = "test-support")]
pub struct PositionParserErrorProbe<'a> {
    view: super::transform_quote::NativePositionErrorView<'a>,
    physical_schema: &'a CheckedWorkOwner,
}
#[cfg(feature = "test-support")]
impl PositionParserErrorProbe<'_> {
    pub fn kind(&self) -> PositionParserErrorKind {
        self.view.original.kind()
    }
    pub fn retryable(&self) -> bool {
        self.view.original.retryable()
    }
    pub fn message(&self) -> &str {
        self.view.original.message()
    }
    pub fn original_address(&self) -> usize {
        self.view.original as *const iceberg::Error as usize
    }
    pub fn schema_payment_address(&self) -> usize {
        Arc::as_ptr(self.physical_schema) as *const () as usize
    }
    pub fn raw_schema_address(&self) -> usize {
        Arc::as_ptr(self.view.raw_schema) as usize
    }
    pub fn paid_owner_counts(&self) -> (usize, usize) {
        (
            Arc::strong_count(self.view.payment),
            Arc::strong_count(self.physical_schema),
        )
    }
    pub fn raw_schema_field_count(&self) -> usize {
        self.view.raw_schema.fields().len()
    }
    pub fn raw_schema_name(&self, index: usize) -> Option<&str> {
        self.view
            .raw_schema
            .fields()
            .get(index)
            .map(|field| field.name().as_str())
    }
    pub fn raw_schema_id(&self, index: usize) -> Option<&str> {
        self.view
            .raw_schema
            .fields()
            .get(index)?
            .metadata()
            .get(datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY)
            .map(String::as_str)
    }
}
#[cfg(feature = "test-support")]
impl NativeReader {
    /// Only the genuine PositionPayment<private ReaderOwner> and actual
    /// DeleteStreamOwner chain match. It creates no errors, schemas or owners.
    pub fn probe_position_error<'a>(
        error: &'a (dyn std::error::Error + 'static),
    ) -> Option<PositionParserErrorProbe<'a>> {
        let view = super::transform_quote::native_position_error_view::<ReaderOwner>(error)?;
        let schema: &'a CheckedWorkOwner = view.schema;
        let owner = schema.as_ref().downcast_ref::<DeleteStreamOwner>()?;
        let physical_schema = &owner._schema;
        Some(PositionParserErrorProbe {
            view,
            physical_schema,
        })
    }
}

/// Borrow-only observation of a genuine native equality profile error and the
/// physical schema P retained by its real file-stage receipt. No owning Schema,
/// Weak, source, context or payment escapes this view.
#[cfg(feature = "test-support")]
pub struct EqualityErrorProbe<'a> {
    view: super::equality_source::NativeEqualityErrorView<'a>,
}
#[cfg(feature = "test-support")]
impl EqualityErrorProbe<'_> {
    pub fn kind(&self) -> iceberg::ErrorKind {
        self.view.original.kind()
    }
    pub fn retryable(&self) -> bool {
        self.view.original.retryable()
    }
    pub fn original_address(&self) -> usize {
        self.view.original as *const iceberg::Error as usize
    }
    pub fn schema_payment_address(&self) -> usize {
        Arc::as_ptr(self.view.schema) as *const () as usize
    }
    pub fn raw_schema_address(&self) -> usize {
        Arc::as_ptr(self.view.raw_schema) as usize
    }
    pub fn paid_owner_counts(&self) -> (usize, usize) {
        (
            Arc::strong_count(self.view.payment),
            Arc::strong_count(self.view.schema),
        )
    }
    pub fn raw_schema_field_count(&self) -> usize {
        self.view.raw_schema.fields().len()
    }
    pub fn raw_schema_id(&self, index: usize) -> Option<&str> {
        self.view
            .raw_schema
            .fields()
            .get(index)?
            .metadata()
            .get(datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY)
            .map(String::as_str)
    }
}
#[cfg(feature = "test-support")]
impl NativeReader {
    /// Matches only the actual equality Payment<private ReaderOwner>. A generic
    /// supplied owner, naked batch or preconstructed error cannot match.
    pub fn probe_equality_error<'a>(
        error: &'a (dyn std::error::Error + 'static),
    ) -> Option<EqualityErrorProbe<'a>> {
        Some(EqualityErrorProbe {
            view: super::equality_source::native_error_view::<ReaderOwner>(error)?,
        })
    }
}
