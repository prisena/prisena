//! Original-Session direct construction, source funding and checked rows.
//! The adapter's declaration and source-policy gate own activation; this module
//! grants no new source authority or complete table-format scope.
use std::fmt;
use std::path::Path;
#[cfg(feature = "test-support")]
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use delta_kernel::log_segment::{LogSegment, LogSegmentFiles};
use delta_kernel::path::ParsedLogPath;
#[cfg(feature = "test-support")]
use deltalake_core::datafusion::catalog::TableProvider;
use deltalake_core::delta_datafusion::{DeltaScanConfig, DeltaScanNext};
use deltalake_core::kernel::{
    ReconciledSnapshotControl, ReconciledSnapshotLayout, ReconciledSnapshotReservation, Snapshot,
};
use deltalake_core::{DeltaResult, DeltaTableError};
#[cfg(feature = "test-support")]
use prisena_format_worker_runtime::AdapterJob;
use prisena_format_worker_runtime::{AdapterFailure, JobExecutionContext};
use prisena_format_worker_runtime::{LocalExecutionError, LocalExecutionHandle};
#[cfg(feature = "test-support")]
use prisena_plugin_sdk::adapter::{DefaultFormatAdapter, LocalLiveReadContext};
use prisena_plugin_sdk::local_context::LocalContextOriginError;
use prisena_plugin_sdk::local_table::query_reads::{QueryReadLimits, QueryTableReads};
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease, QueryPlanningOwner};
#[cfg(feature = "test-support")]
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::CoveredSession;

#[cfg(feature = "test-support")]
use super::declaration;
use super::{DeltaAdapter, DeltaSession, row_source};
#[path = "dv_source.rs"]
mod dv_source;
#[path = "mapping_quote.rs"]
mod mapping_quote;
#[path = "mapping_source.rs"]
mod mapping_source;
pub(crate) use dv_source::CapturedDvPath;
pub(crate) fn original_dv_relative_path(
    vector: &prisena_delta::DeltaDeletionVector,
    root: &std::path::Path,
    runtime: &prisena_capture::CaptureRuntime,
) -> Result<Option<CapturedDvPath>, AdapterFailure> {
    dv_source::observe_path(vector, root, runtime)
}
#[path = "constructor_diagnostics.rs"]
mod constructor_diagnostics;
use constructor_diagnostics::ConstructorDiagnostics;
#[path = "checked_evaluation.rs"]
mod checked_evaluation;
#[path = "checked_query_binding.rs"]
pub(crate) mod checked_query_binding;
#[path = "footer_inspection.rs"]
pub(super) mod footer_inspection;
#[cfg(feature = "test-support")]
#[path = "ordinary_query_probe.rs"]
pub mod ordinary_query_probe;
#[path = "logical_fixture_inputs.rs"]
mod original_input;
#[path = "preview.rs"]
pub(super) mod preview;
#[path = "query_execution.rs"]
pub mod query_execution;
#[path = "query_validation.rs"]
mod query_validation;
#[path = "range_reader.rs"]
pub mod range_reader;
#[cfg(feature = "test-support")]
#[path = "same_session_probe.rs"]
pub mod same_session_probe;
#[path = "source_funding.rs"]
pub mod source_funding;

/// ADR-0209: force only this inventoried accessible fixed schema/name set.
/// Private ARROW_HANDLER is not forceable here; no fake Snapshot/data is built.
/// Fresh/user-derived schemas, inputs, evaluators, batches and errors remain P.
pub fn prepare_fixed_constructor_bootstrap() {
    drop(delta_kernel::scan::scan_row_schema());
    let _ = std::sync::LazyLock::force(&deltalake_core::kernel::transaction::PROTOCOL);
}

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
#[cfg(feature = "test-support")]
const TRUSTED_FIXTURE_C: usize = 96 * 1024 * 1024;

/// Caller-paid bounded setup cell. Only this strict submitted Open can populate it.
#[cfg(feature = "test-support")]
#[derive(Clone)]
pub struct FixtureInbox(Arc<Inbox>);
#[cfg(feature = "test-support")]
struct Inbox {
    expected_root: Arc<PathBuf>,
    held: Mutex<Option<HeldTableInput>>,
}
/// Opaque clone of the same original covered native Session; no bool admission.
#[derive(Clone)]
pub struct HeldTableInput {
    session: Arc<CoveredSession<DeltaSession>>,
    // Only older caller-paid fixture entry points keep a setup path Arc.
    // Real ordinary binding borrows the original held native label instead.
    #[cfg(feature = "test-support")]
    root: Option<Arc<PathBuf>>,
}
#[cfg(feature = "test-support")]
impl FixtureInbox {
    pub fn take(&self) -> Result<HeldTableInput, AdapterFailure> {
        self.0
            .held
            .lock()
            .map_err(|_| AdapterFailure::new("fixtureState", "held-open"))?
            .take()
            .ok_or_else(|| AdapterFailure::new("fixtureMissingOpen", "held-open"))
    }
    pub(super) fn accepts_root(&self, root: &Path) -> Result<(), AdapterFailure> {
        if root != self.0.expected_root.as_path() {
            return Err(AdapterFailure::new("fixtureDifferentRoot", "held-open"));
        }
        Ok(())
    }
    pub(super) fn record(
        &self,
        session: Arc<CoveredSession<DeltaSession>>,
    ) -> Result<(), AdapterFailure> {
        if !matches!(&session.row_sources, row_source::RowSources::Bound(_)) {
            return Err(AdapterFailure::new("fixtureNoStrictClosure", "held-open"));
        }
        let mut slot = self
            .0
            .held
            .lock()
            .map_err(|_| AdapterFailure::new("fixtureState", "held-open"))?;
        if slot.is_some() {
            return Err(AdapterFailure::new("fixtureDuplicateOpen", "held-open"));
        }
        *slot = Some(HeldTableInput {
            session,
            root: Some(self.0.expected_root.clone()),
        });
        Ok(())
    }
}
/// The expected canonical root/setup cell is caller-paid before submitted Open.
/// Normal generated factory and existing strict source probes are untouched.
#[cfg(feature = "test-support")]
pub fn create_strict_fixture_probe(
    admission: Arc<SessionAdmission>,
    expected_root: &Path,
) -> (Arc<dyn DefaultFormatAdapter>, FixtureInbox) {
    let inbox = FixtureInbox(Arc::new(Inbox {
        expected_root: Arc::new(expected_root.to_owned()),
        held: Mutex::new(None),
    }));
    let mut adapter = DeltaAdapter::new(admission);
    adapter.row_source_policy = row_source::RowSourcePolicy::STRICT_CANDIDATE;
    adapter.logical_fixture_inbox = Some(inbox.clone());
    (Arc::new(declaration::DeltaPlugin(adapter)), inbox)
}

/// Both original Session admission and original actual-task C survive paid errors.
pub struct ConstructorPayment {
    held: HeldTableInput,
    _constructor: Arc<ConstructorValuePayment>,
    _planning: QueryPlanningOwner,
}
// Immutable constructor values can outlive readable source activity. This
// owner contains only the original C lease/P, never the held Session/FD,
// provider, context, Task, runtime or source-authority object.
struct ConstructorValuePayment {
    _constructor: PlanningLease,
    planning: QueryPlanningOwner,
}
impl fmt::Debug for ConstructorPayment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConstructorPayment").finish_non_exhaustive()
    }
}
#[derive(Debug)]
pub enum ConstructorError {
    Profile(&'static str),
    Funding(FundingError),
    Escrow(LocalExecutionError),
    Paid {
        cause: DeltaTableError,
        _payment: Arc<ConstructorPayment>,
    },
}
impl fmt::Display for ConstructorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Profile(s) => write!(f, "Delta constructor profile: {s}"),
            Self::Funding(e) => fmt::Display::fmt(e, f),
            Self::Escrow(e) => write!(f, "Delta constructor escrow: {e:?}"),
            Self::Paid { cause, .. } => fmt::Display::fmt(cause, f),
        }
    }
}
impl std::error::Error for ConstructorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Funding(e) => Some(e),
            Self::Paid { cause, .. } => Some(cause),
            _ => None,
        }
    }
}
fn paid<E: std::error::Error + Send + Sync + 'static>(
    cause: E,
    payment: &Arc<ConstructorPayment>,
) -> ConstructorError {
    ConstructorError::Paid {
        cause: DeltaTableError::GenericError {
            source: Box::new(cause),
        },
        _payment: payment.clone(),
    }
}
// AdapterFailure is a bounded domain value, not std::error::Error. Preserve the
// complete original failure in this owned wrapper rather than formatting it away.
#[derive(Debug)]
struct SourceFailure(AdapterFailure);
impl fmt::Display for SourceFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.0.code, self.0.subject)
    }
}
impl std::error::Error for SourceFailure {}
fn source_failure(cause: AdapterFailure) -> DeltaTableError {
    DeltaTableError::GenericError {
        source: Box::new(SourceFailure(cause)),
    }
}
// Preserve the original checked conversion and signed-nanosecond policy.
// This pure helper grants no source authority; actual callers use the held witness.
fn recipe_modified_millis(seconds: i64, nanoseconds: i64) -> DeltaResult<i64> {
    seconds
        .checked_mul(1000)
        .and_then(|millis| millis.checked_add(nanoseconds / 1_000_000))
        .ok_or_else(|| DeltaTableError::Generic("fixture mtime overflow".into()))
}

/// Observation only, never a caller admission or budget qualification token.
#[cfg(feature = "test-support")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConstructorAllocationEvent {
    EnterSdkOriginalP,
    LeaveSdkOriginalP,
    EnterFixedArrowHandler,
    LeaveFixedArrowHandler,
    /// The actual DeltaScanNext Arc exists; next is native's Required fence.
    /// Observation only: no admission/payment/source permission is minted.
    ProviderCreated,
}
/// Explicit test-support observer. The caller prepays its own setup; it must
/// not retain a Task/runtime or manufacture source/constructor authority.
#[cfg(feature = "test-support")]
pub trait ConstructorAllocationObserver: Send + Sync {
    fn allocation_scope(&self, event: ConstructorAllocationEvent);
}
#[derive(Default)]
struct ConstructorObservation {
    #[cfg(feature = "test-support")]
    observer: Option<Arc<dyn ConstructorAllocationObserver>>,
}
impl ConstructorObservation {
    fn sdk_scope(&self) -> SdkAllocationScope<'_> {
        #[cfg(feature = "test-support")]
        if let Some(observer) = &self.observer {
            observer.allocation_scope(ConstructorAllocationEvent::EnterSdkOriginalP);
        }
        SdkAllocationScope(self)
    }
    fn arrow_enter(&self) {
        #[cfg(feature = "test-support")]
        if let Some(observer) = &self.observer {
            observer.allocation_scope(ConstructorAllocationEvent::EnterFixedArrowHandler);
        }
    }
    fn arrow_leave(&self) {
        #[cfg(feature = "test-support")]
        if let Some(observer) = &self.observer {
            observer.allocation_scope(ConstructorAllocationEvent::LeaveFixedArrowHandler);
        }
    }
}
struct SdkAllocationScope<'a>(&'a ConstructorObservation);
impl Drop for SdkAllocationScope<'_> {
    fn drop(&mut self) {
        #[cfg(feature = "test-support")]
        if let Some(observer) = &self.0.observer {
            observer.allocation_scope(ConstructorAllocationEvent::LeaveSdkOriginalP);
        }
        #[cfg(not(feature = "test-support"))]
        let _ = self.0;
    }
}
#[derive(Clone, Copy)]
struct ConstructorSource {
    diagnostics: ConstructorDiagnostics,
    headroom: usize,
    limits: QueryReadLimits,
}
#[cfg(feature = "test-support")]
impl ConstructorSource {
    fn metadata(headroom: usize) -> Self {
        Self {
            diagnostics: ConstructorDiagnostics::Legacy,
            headroom,
            limits: QueryReadLimits {
                metadata_bytes: 1024 * 1024,
                data_bytes: 0,
                total_bytes: 1024 * 1024,
            },
        }
    }
}
#[derive(Clone, Copy)]
enum ConstructorAdmission {
    Direct(ConstructorSource),
    #[cfg(feature = "test-support")]
    TrustedFixture,
}
struct Control {
    reads: QueryTableReads,
    job: JobExecutionContext,
    layouts: Mutex<Option<ReconciledSnapshotLayout>>,
    reserves: AtomicUsize,
    observation: ConstructorObservation,
    // All source controls/owning failure fields drop before this same C owner.
    payment: Arc<ConstructorPayment>,
}
impl fmt::Debug for Control {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeltaConstructorControl")
            .finish_non_exhaustive()
    }
}
impl ReconciledSnapshotControl for Control {
    fn admit_original_deletion_vector(
        &self,
        index: usize,
        typed: &deltalake_core::kernel::Add,
    ) -> DeltaResult<()> {
        self.checkpoint()?;
        let original = self
            .payment
            .held
            .session
            .inspection
            .active_files
            .get(index)
            .ok_or_else(|| DeltaTableError::Generic("original DV Add index".into()))?;
        let valid = typed.path == original.relative_path
            && typed
                .deletion_vector
                .as_ref()
                .zip(original.deletion_vector.as_ref())
                .is_some_and(|(typed, original)| dv_source::core_matches(original, typed));
        if !valid {
            return Err(DeltaTableError::Generic(
                "original DV descriptor binding mismatch".into(),
            ));
        }
        Ok(())
    }
    fn checkpoint(&self) -> DeltaResult<()> {
        let verified = {
            let _sdk = self.observation.sdk_scope();
            self.reads
                .verify_required(&self.payment.held.session.source, &self.job)
        };
        // SDK deep causes keep original P. This outer C Box is created only
        // after leaving the actual SDK scope, so observation attributes it to C.
        verified.map_err(|cause| DeltaTableError::GenericError {
            source: Box::new(cause),
        })
    }
    fn enter_source_free_arrow_handler(&self) {
        self.observation.arrow_enter();
    }
    fn leave_source_free_arrow_handler(&self) {
        self.observation.arrow_leave();
    }
    fn reserve(
        &self,
        layout: ReconciledSnapshotLayout,
    ) -> DeltaResult<Arc<dyn ReconciledSnapshotReservation>> {
        // The same C lease already exists before all typed copies below.
        let mut original = self
            .layouts
            .lock()
            .map_err(|_| DeltaTableError::Generic("constructor reservation unavailable".into()))?;
        if original.is_some() {
            return Err(DeltaTableError::Generic(
                "constructor reservation repeated".into(),
            ));
        }
        *original = Some(layout);
        self.reserves.fetch_add(1, Ordering::AcqRel);
        Ok(self.payment.clone())
    }
}
/// Keep this owner until EVERY plan/schema/error alias is gone. Naked schema
/// Arcs do not automatically acquire this C owner; this remains a caller duty.
pub struct ReconciledProvider {
    provider: Arc<DeltaScanNext>,
    snapshot: Snapshot,
    control: Arc<Control>,
    // Caller keeps this whole fixture until all naked schema/error aliases drop.
    _payment: Arc<ConstructorPayment>,
}
impl ReconciledProvider {
    #[cfg(feature = "test-support")]
    pub fn provider(&self) -> Arc<dyn TableProvider> {
        self.provider.clone()
    }
    /// The held constructor, not a shape/bool, identifies the fixed config.
    #[cfg(feature = "test-support")]
    pub fn validate_provider_origin(
        &self,
        provider: &Arc<dyn TableProvider>,
    ) -> Result<(), ConstructorError> {
        let original: Arc<dyn TableProvider> = self.provider.clone();
        if !Arc::ptr_eq(provider, &original) {
            return Err(ConstructorError::Profile("not original fixed provider"));
        }
        Ok(())
    }
    #[cfg(feature = "test-support")]
    pub fn original_layout(&self) -> ReconciledSnapshotLayout {
        self.control.layouts.lock().unwrap().unwrap()
    }
    #[cfg(feature = "test-support")]
    pub fn reserve_calls(&self) -> usize {
        self.control.reserves.load(Ordering::Acquire)
    }
    /// Fixed borrowed seed-owner pointers; the whole fixture must stay alive.
    /// This does not clone/expose Snapshot, arrays, payment or source authority.
    #[cfg(feature = "test-support")]
    pub fn constructor_nested_array_reference_witness(&self) -> Option<[(usize, usize); 2]> {
        self.snapshot.reconciled_seed_child_array_references()
    }
    /// Borrowed genuine seed evidence; no input reconstruction or source grant.
    /// Borrow the genuine complete reconciled seed's file cardinality, including
    /// Some(0) for its empty batch list. This is no source/row authority token.
    #[cfg(feature = "test-support")]
    pub fn constructor_seed_file_count(&self) -> Option<usize> {
        self.snapshot.reconciled_seed_file_count()
    }
    #[cfg(feature = "test-support")]
    pub fn constructor_seed_path(&self) -> Option<&str> {
        self.snapshot.reconciled_seed_path()
    }
    #[cfg(feature = "test-support")]
    pub fn payment_weak(&self) -> std::sync::Weak<ConstructorPayment> {
        Arc::downgrade(&self._payment)
    }
    #[cfg(feature = "test-support")]
    pub fn final_required(&self) -> Result<(), ConstructorError> {
        self.control
            .checkpoint()
            .map_err(|cause| ConstructorError::Paid {
                cause,
                _payment: self.control.payment.clone(),
            })
    }
    /// Deliberate negative controls over the SAME genuine seed/owner. This is
    /// test-only provider geometry, never a schema/source admission interface.
    #[cfg(feature = "test-support")]
    pub fn negative_view_provider(&self) -> Result<Arc<dyn TableProvider>, ConstructorError> {
        let mut config = config();
        config.schema_force_view_types = true;
        DeltaScanNext::new(self.snapshot.clone(), config)
            .map(|p| Arc::new(p) as Arc<dyn TableProvider>)
            .map_err(|cause| ConstructorError::Paid {
                cause: cause.into(),
                _payment: self.control.payment.clone(),
            })
    }
    #[cfg(feature = "test-support")]
    pub fn negative_schema_override_provider(
        &self,
        schema: deltalake_core::arrow::datatypes::SchemaRef,
    ) -> Result<Arc<dyn TableProvider>, ConstructorError> {
        let mut config = config();
        config.schema = Some(schema);
        DeltaScanNext::new(self.snapshot.clone(), config)
            .map(|p| Arc::new(p) as Arc<dyn TableProvider>)
            .map_err(|cause| ConstructorError::Paid {
                cause: cause.into(),
                _payment: self.control.payment.clone(),
            })
    }
}
fn config() -> DeltaScanConfig {
    DeltaScanConfig {
        file_column_name: None,
        wrap_partition_values: false,
        enable_parquet_pushdown: false,
        schema_force_view_types: false,
        schema: None,
    }
}
impl HeldTableInput {
    fn root_label(&self) -> Option<&Path> {
        #[cfg(feature = "test-support")]
        if let Some(root) = &self.root {
            return Some(root.as_path());
        }
        self.session.source.native_table_root_label()
    }
    /// Actual current-task original P must predate this call. It needs C plus
    /// source-verification/control headroom; no second pool/account is made.
    #[cfg(feature = "test-support")]
    pub fn reconciled_no_stats(
        &self,
        actual: &LocalLiveReadContext<'_>,
        planning: QueryPlanningOwner,
        job: JobExecutionContext,
    ) -> Result<ReconciledProvider, ConstructorError> {
        self.reconciled_no_stats_impl(
            actual.task_context,
            planning,
            job,
            None,
            ConstructorAdmission::TrustedFixture,
            ConstructorObservation::default(),
        )
    }
    /// Explicit mechanism probe: keep the SAME original payment through the
    /// actual Job's outcome/panic cleanup. The old fixture entry remains unchanged.
    /// Caller supplies the current callback's AdapterJob, never another account.
    #[cfg(feature = "test-support")]
    pub fn reconciled_no_stats_with_unwind_payment(
        &self,
        actual: &LocalLiveReadContext<'_>,
        planning: QueryPlanningOwner,
        job: JobExecutionContext,
        current: &AdapterJob,
    ) -> Result<ReconciledProvider, ConstructorError> {
        let account = current
            .local_execution
            .as_ref()
            .ok_or(ConstructorError::Profile(
                "current local Job account required",
            ))?;
        if !account.belongs_to(
            &current.job_id,
            &current.worker_group_id,
            &current.process_epoch,
        ) {
            return Err(ConstructorError::Profile("different local Job account"));
        }
        self.reconciled_no_stats_impl(
            actual.task_context,
            planning,
            job,
            Some(account),
            ConstructorAdmission::TrustedFixture,
            ConstructorObservation::default(),
        )
    }
    /// Match only the same held original recipe role/index, then compare exact
    /// captured bytes. No reopen, replacement DTO, new source or decoded row.
    fn constructor_member(
        &self,
        member: original_input::RecipeMember,
    ) -> DeltaResult<(prisena_plugin_sdk::local_table::TableMemberId, &[u8])> {
        let row_source::RowSources::Bound(bound) = &self.session.row_sources else {
            return Err(DeltaTableError::Generic(
                "opaque fixture lost strict closure".into(),
            ));
        };
        let expected = original_input::recipe_member_bytes(&self.session.inspection, member)
            .ok_or_else(|| DeltaTableError::Generic("held recipe member missing".into()))?;
        let mut matches = bound
            .metadata
            .iter()
            .filter(|record| match (member, record.binding) {
                (original_input::RecipeMember::Json(a), row_source::RecipeBinding::Json(b)) => {
                    a == b
                }
                (
                    original_input::RecipeMember::Root(a),
                    row_source::RecipeBinding::CheckpointRoot(b),
                ) => a == b,
                (
                    original_input::RecipeMember::Sidecar(a),
                    row_source::RecipeBinding::CheckpointSidecar(b),
                ) => a == b,
                _ => false,
            });
        let record = matches
            .next()
            .ok_or_else(|| DeltaTableError::Generic("held recipe member missing".into()))?;
        if matches.next().is_some() {
            return Err(DeltaTableError::Generic(
                "held recipe member repeated".into(),
            ));
        }
        let bytes = self
            .session
            .source
            .metadata_bytes(record.id)
            .map_err(source_failure)?;
        if bytes.as_ref() != expected {
            return Err(DeltaTableError::Generic(
                "held recipe bytes mismatch".into(),
            ));
        }
        Ok((record.id, bytes))
    }
    fn reconciled_no_stats_impl(
        &self,
        actual: &Arc<deltalake_core::datafusion::execution::TaskContext>,
        planning: QueryPlanningOwner,
        job: JobExecutionContext,
        unwind_payment: Option<&LocalExecutionHandle>,
        admission: ConstructorAdmission,
        observation: ConstructorObservation,
    ) -> Result<ReconciledProvider, ConstructorError> {
        planning
            .validate_resource_context(actual)
            .map_err(ConstructorError::Funding)?;
        let inspection = &self.session.inspection;
        let canonical_root = self
            .root_label()
            .and_then(original_input::canonical_root_text)
            .ok_or(ConstructorError::Profile(
                "held absolute canonical root profile",
            ))?;
        original_input::borrowed_profile(inspection).map_err(ConstructorError::Profile)?;
        // Normal construction has no trusted allowance/fallback variant. The
        // only source dimensions come from this same original held input.
        #[cfg(not(feature = "test-support"))]
        let ConstructorAdmission::Direct(source) = admission;
        #[cfg(feature = "test-support")]
        let source = match admission {
            ConstructorAdmission::Direct(source) => source,
            ConstructorAdmission::TrustedFixture => ConstructorSource::metadata(0),
        };
        let constructor_bytes = match admission {
            ConstructorAdmission::Direct(source) => {
                self.constructor_candidate_for(source.diagnostics)?
                    .constructor_bytes
            }
            #[cfg(feature = "test-support")]
            ConstructorAdmission::TrustedFixture => TRUSTED_FIXTURE_C,
        };
        let source_headroom = match admission {
            ConstructorAdmission::Direct(source) => Some(
                planning
                    .reserve(source.headroom)
                    .map_err(ConstructorError::Funding)?,
            ),
            #[cfg(feature = "test-support")]
            ConstructorAdmission::TrustedFixture => None,
        };
        let constructor = planning
            .reserve(constructor_bytes)
            .map_err(ConstructorError::Funding)?;
        // C precedes root/Protocol/Metadata/Add/recipe/evaluator/provider copies.
        let payment = Arc::new(ConstructorPayment {
            held: self.clone(),
            _constructor: Arc::new(ConstructorValuePayment {
                _constructor: constructor,
                planning: planning.clone(),
            }),
            _planning: planning.clone(),
        });
        if let Some(account) = unwind_payment {
            // C and this exact Arc precede QueryTableReads and every typed copy.
            account
                .retain_unwind_payment(payment.clone())
                .map_err(ConstructorError::Escrow)?;
        }
        // The original P still owns all this capacity. SDK source controls,
        // verification listings and deep errors reserve their own P leases.
        drop(source_headroom);
        let reads = {
            let _sdk = observation.sdk_scope();
            QueryTableReads::new(&self.session.source, planning, actual, source.limits)
        }
        .map_err(|e| paid(e, &payment))?;
        let control = Arc::new(Control {
            payment: payment.clone(),
            reads,
            job,
            layouts: Mutex::new(None),
            reserves: AtomicUsize::new(0),
            observation,
        });
        control
            .checkpoint()
            .map_err(|cause| ConstructorError::Paid {
                cause,
                _payment: payment.clone(),
            })?;
        let build = || -> DeltaResult<ReconciledProvider> {
            let root_geometry = original_input::canonical_root_url(canonical_root)?;
            let root = root_geometry.get_url();
            let row_source::RowSources::Bound(bound) = &self.session.row_sources else {
                return Err(DeltaTableError::Generic(
                    "opaque fixture lost strict closure".into(),
                ));
            };
            let parse = |kind: original_input::RecipeMember,
                         relative_path: &str|
             -> DeltaResult<ParsedLogPath> {
                control.checkpoint()?;
                let (id, _) = self.constructor_member(kind)?;
                let witness = self
                    .session
                    .source
                    .member_witness(id)
                    .map_err(source_failure)?;
                let modified =
                    recipe_modified_millis(witness.modified_seconds, witness.modified_nanoseconds)?;
                ParsedLogPath::try_from(delta_kernel::FileMeta {
                    location: root.join(relative_path).map_err(|cause| {
                        DeltaTableError::GenericError {
                            source: Box::new(cause),
                        }
                    })?,
                    last_modified: modified,
                    size: witness.length,
                })
                .map_err(|cause| DeltaTableError::GenericError {
                    source: Box::new(cause),
                })?
                .ok_or_else(|| DeltaTableError::Generic("held recipe path".into()))
            };
            let mut commits = Vec::with_capacity(inspection.captured_logs.len());
            for (index, log) in inspection.captured_logs.iter().enumerate() {
                commits.push(parse(
                    original_input::RecipeMember::Json(index),
                    &log.relative_path,
                )?);
            }
            let roots = inspection
                .recipe
                .base
                .as_ref()
                .map_or(0, |base| base.members.len());
            let mut checkpoint_parts = Vec::with_capacity(roots);
            if let Some(base) = &inspection.recipe.base {
                for (index, member) in base.members.iter().enumerate() {
                    checkpoint_parts.push(parse(
                        original_input::RecipeMember::Root(index),
                        &member.relative_path,
                    )?);
                }
                for (index, member) in base.sidecars.iter().enumerate() {
                    control.checkpoint()?;
                    let (id, _) =
                        self.constructor_member(original_input::RecipeMember::Sidecar(index))?;
                    if self
                        .session
                        .source
                        .member_size(id)
                        .map_err(source_failure)?
                        != member.declared_size
                    {
                        return Err(DeltaTableError::Generic(
                            "held sidecar extent mismatch".into(),
                        ));
                    }
                    // Genuine sidecars are Required metadata evidence. They are
                    // NOT checkpoint parts/commits and never get a fake log path.
                }
            }
            let latest = commits.last().cloned();
            let segment = LogSegment::try_new(
                LogSegmentFiles {
                    max_published_version: latest.as_ref().map(|commit| commit.version),
                    ascending_commit_files: commits,
                    checkpoint_parts,
                    latest_commit_file: latest,
                    ..Default::default()
                },
                root.join("_delta_log/")
                    .map_err(|cause| DeltaTableError::GenericError {
                        source: Box::new(cause),
                    })?,
                Some(inspection.version),
                None,
            )
            .map_err(|cause| DeltaTableError::GenericError {
                source: Box::new(cause),
            })?;
            let original_input::OriginalInputs {
                protocol,
                metadata,
                adds,
            } = original_input::original_inputs_from_recipe(inspection, |member| {
                control.checkpoint()?;
                self.constructor_member(member).map(|(_, bytes)| bytes)
            })?;
            if metadata.schema_string() != &inspection.metadata.schema.raw
                || metadata.id() != inspection.metadata.id
                || adds.len() != inspection.active_files.len()
                || bound.adds.len() != inspection.active_files.len()
            {
                return Err(DeltaTableError::Generic(
                    "original held semantic inputs mismatch".into(),
                ));
            }
            for (index, ((typed, original), data)) in adds
                .iter()
                .zip(&inspection.active_files)
                .zip(&bound.adds)
                .enumerate()
            {
                if typed.path != original.relative_path
                    || u64::try_from(typed.size).ok() != Some(original.size)
                    || data.active_index != index
                    || self
                        .session
                        .source
                        .member_size(data.id)
                        .map_err(source_failure)?
                        != original.size
                {
                    return Err(DeltaTableError::Generic(
                        "original held Add binding mismatch".into(),
                    ));
                }
            }
            let constructor = if inspection
                .protocol
                .reader_features
                .iter()
                .any(|feature| feature == "deletionVectors")
            {
                Snapshot::try_from_reconciled_execution_dv
            } else if mapping_source::mode(inspection).is_some() {
                Snapshot::try_from_reconciled_mapped_no_dv
            } else {
                Snapshot::try_from_reconciled_no_dv
            };
            let snapshot = constructor(
                root,
                inspection.version,
                &segment,
                &protocol,
                &metadata,
                &adds,
                control.clone(),
            )?;
            if control.reserves.load(Ordering::Acquire) != 1 {
                return Err(DeltaTableError::Generic(
                    "constructor reservation absent".into(),
                ));
            }
            let provider = Arc::new(DeltaScanNext::new(snapshot.clone(), config())?);
            #[cfg(feature = "test-support")]
            if let Some(observer) = &control.observation.observer {
                observer.allocation_scope(ConstructorAllocationEvent::ProviderCreated);
            }
            // Real current-Job Required verification after constructor work;
            // repeated verification is not a producer stop/drain/final token.
            control.checkpoint()?;
            Ok(ReconciledProvider {
                provider,
                snapshot,
                control: control.clone(),
                _payment: payment.clone(),
            })
        };
        build().map_err(|cause| ConstructorError::Paid {
            cause,
            _payment: payment,
        })
    }
}

/// Direct original-input requested extent. This pure quote is not a source,
/// Layout/backend qualification or production row-admission token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectConstructorQuote {
    /// Complete direct constructor requested extent candidate; excludes SDK P.
    pub constructor_bytes: usize,
    /// Named actual native payment/control Arc payloads and one std mutex.
    #[cfg(feature = "test-support")]
    pub native_controls: usize,
    /// Single outer Box<TableReadError>; its deep owner is already original P.
    #[cfg(feature = "test-support")]
    pub required_error_box: usize,
    /// Actual first native LogSegment kind-refusal Box<delta_kernel::Error>.
    #[cfg(feature = "test-support")]
    pub kernel_recipe_error_box: usize,
    /// Error::generic owns this fixed 47-byte String, without Backtrace.
    #[cfg(feature = "test-support")]
    pub kernel_recipe_error_string: usize,
    /// First fixed native Generic refusal, notably extreme filesystem mtime.
    #[cfg(feature = "test-support")]
    pub native_refusal_string: usize,
}
fn constructor_candidate_refusal(_: impl std::fmt::Debug) -> ConstructorError {
    ConstructorError::Profile("direct constructor candidate source/Layout profile")
}
fn constructor_add(a: usize, b: usize) -> Result<usize, ConstructorError> {
    a.checked_add(b)
        .ok_or(ConstructorError::Profile("constructor arithmetic"))
}
fn constructor_sum(values: impl IntoIterator<Item = usize>) -> Result<usize, ConstructorError> {
    values.into_iter().try_fold(0, constructor_add)
}
fn map_strings(
    map: &std::collections::BTreeMap<String, Option<String>>,
) -> Result<usize, ConstructorError> {
    map.iter().try_fold(0, |n, (k, v)| {
        constructor_add(
            n,
            constructor_add(k.len(), v.as_ref().map_or(0, String::len))?,
        )
    })
}
struct ConstructorInputLayout {
    parts: deltalake_core::delta_datafusion::native_layout::ReconciledInputLayout,
    root_bytes: usize,
    log_bytes: usize,
    checkpoint: Option<deltalake_core::delta_datafusion::native_layout::CheckpointRecipeLayout>,
    dv: Option<deltalake_core::delta_datafusion::native_layout::ExecutionDvInputLayout>,
    mapping: Option<deltalake_core::delta_datafusion::native_layout::MappedInputLayout>,
}
impl HeldTableInput {
    // Dimensions are borrowed from this immutable original covered recipe, not
    // a public DTO/bool. Its source/member/NoEvolution checks precede all copies.
    fn checkpoint_recipe_layout(
        &self,
    ) -> Result<
        Option<deltalake_core::delta_datafusion::native_layout::CheckpointRecipeLayout>,
        ConstructorError,
    > {
        Self::checkpoint_recipe_layout_for(&self.session.inspection)
    }
    fn checkpoint_recipe_layout_for(
        i: &prisena_delta::DeltaInspection,
    ) -> Result<
        Option<deltalake_core::delta_datafusion::native_layout::CheckpointRecipeLayout>,
        ConstructorError,
    > {
        use deltalake_core::delta_datafusion::native_layout::CheckpointRecipeLayout;
        use prisena_delta::{DeltaActionOrigin, DeltaCheckpointEncoding, DeltaCheckpointInstance};
        original_input::recipe_shape(i).map_err(ConstructorError::Profile)?;
        let Some(base) = &i.recipe.base else {
            return Ok(None);
        };
        let mut recipe = CheckpointRecipeLayout {
            json_files: i.captured_logs.len(),
            sidecars: base.sidecars.len(),
            json_origin_adds: i
                .active_files
                .iter()
                .filter(|add| match add.origin {
                    DeltaActionOrigin::Json { .. } => true,
                    DeltaActionOrigin::Checkpoint { member, .. } => base
                        .members
                        .get(member)
                        .is_some_and(|source| source.encoding == DeltaCheckpointEncoding::Json),
                })
                .count(),
            ..CheckpointRecipeLayout::default()
        };
        match base.instance {
            DeltaCheckpointInstance::Classic => recipe.classic_parts = base.members.len(),
            DeltaCheckpointInstance::Multipart { .. } => {
                recipe.multipart_parts = base.members.len()
            }
            DeltaCheckpointInstance::Uuid { .. } => match base.members[0].encoding {
                DeltaCheckpointEncoding::Json => recipe.uuid_json_parts = base.members.len(),
                DeltaCheckpointEncoding::Parquet => recipe.uuid_parquet_parts = base.members.len(),
            },
        }
        Ok(Some(recipe))
    }
    /// Reads only the private original covered replay/root. The same borrowed
    /// checks run again in the actual current-Job constructor. Caller-provided
    /// dimensions/booleans cannot manufacture this private source binding.
    fn constructor_layout_input_for(
        &self,
        diagnostics: ConstructorDiagnostics,
    ) -> Result<ConstructorInputLayout, ConstructorError> {
        Self::constructor_layout_input_from(
            &self.session.inspection,
            self.root_label()
                .ok_or(ConstructorError::Profile("original canonical root"))?,
            Some(diagnostics),
        )
    }
    fn constructor_layout_input_from(
        i: &prisena_delta::DeltaInspection,
        root: &Path,
        diagnostics: Option<ConstructorDiagnostics>,
    ) -> Result<ConstructorInputLayout, ConstructorError> {
        original_input::borrowed_profile(i).map_err(ConstructorError::Profile)?;
        let root = original_input::canonical_root_text(root)
            .ok_or(ConstructorError::Profile("original canonical root"))?;
        let checkpoint = Self::checkpoint_recipe_layout_for(i)?;
        let dv = if matches!(
            prisena_delta::classify_local_dv_source_candidate(i, || Ok::<
                _,
                std::convert::Infallible,
            >(())),
            Ok(prisena_delta::DeltaSourceCandidate::FlatScalarStringPartitionDvV1)
        ) {
            dv_source::profile(i).map_err(ConstructorError::Profile)?;
            Some(
                deltalake_core::delta_datafusion::native_layout::ExecutionDvInputLayout {
                    vectors: i
                        .active_files
                        .iter()
                        .filter(|add| add.deletion_vector.is_some())
                        .count(),
                    path_bytes: i
                        .active_files
                        .iter()
                        .filter_map(|add| add.deletion_vector.as_ref())
                        .try_fold(0, |n, dv| {
                            constructor_add(n, dv.identity.path_or_inline.len())
                        })?,
                },
            )
        } else {
            None
        };
        let mapping = mapping_source::layout(i)?;
        let recipe_shape = original_input::recipe_shape(i).map_err(ConstructorError::Profile)?;
        let legacy = i.protocol.min_reader_version == 1
            && i.protocol.min_writer_version == 2
            && i.protocol.reader_features.is_empty()
            && i.protocol.writer_features.is_empty();
        let v2 = checkpoint.is_some()
            && i.protocol.min_reader_version == 3
            && i.protocol.min_writer_version == 7
            && i.protocol.reader_features.as_slice() == ["v2Checkpoint"]
            && i.protocol
                .writer_features
                .iter()
                .any(|feature| feature == "v2Checkpoint")
            && i.protocol
                .writer_features
                .iter()
                .all(|feature| matches!(feature.as_str(), "v2Checkpoint" | "domainMetadata"));
        // Checkpoint properties below are the actual neutral known properties;
        // no unknown-property map or input-dependent diagnostic is constructed.
        let configuration = (checkpoint.is_some() || dv.is_some() || mapping.is_some())
            && i.metadata.configuration.iter().all(|(key, value)| {
                match (key.as_str(), value.as_deref()) {
                    (
                        "delta.appendOnly"
                        | "delta.checkpoint.writeStatsAsStruct"
                        | "delta.checkpoint.writeStatsAsJson",
                        Some("true" | "false"),
                    ) => true,
                    (
                        "delta.enableChangeDataFeed" | "delta.enableDeletionVectors",
                        Some("false"),
                    ) => true,
                    ("delta.enableDeletionVectors", Some("true")) if dv.is_some() => true,
                    ("delta.columnMapping.mode", Some("none")) if mapping.is_none() => true,
                    ("delta.columnMapping.mode", Some("name" | "id")) if mapping.is_some() => true,
                    ("delta.columnMapping.maxColumnId", Some(value)) if mapping.is_some() => {
                        value.parse::<i32>().is_ok_and(|id| id > 0)
                    }
                    ("delta.checkpointPolicy", Some("classic" | "v2")) => true,
                    ("delta.checkpointInterval", Some(value)) => {
                        value.parse::<i64>().is_ok_and(|n| n > 0)
                    }
                    _ => false,
                }
            });
        if !(legacy || v2 || dv.is_some() || mapping.is_some())
            || (!i.metadata.configuration.is_empty() && !configuration)
            || diagnostics.is_some_and(|diagnostics| !diagnostics.admitted())
        {
            return Err(ConstructorError::Profile(diagnostics.map_or(
                "original finite protocol/configuration profile",
                ConstructorDiagnostics::refusal,
            )));
        }
        let partition_key_bytes = i
            .active_files
            .iter()
            .flat_map(|a| a.partition_values.keys())
            .try_fold(0, |n, k| constructor_add(n, k.len()))?;
        let partition_value_bytes = i
            .active_files
            .iter()
            .flat_map(|a| a.partition_values.values())
            .flatten()
            .try_fold(0, |n, v| constructor_add(n, v.len()))?;
        let tag_key_bytes = i
            .active_files
            .iter()
            .flat_map(|a| a.tags.iter().flat_map(|tags| tags.keys()))
            .try_fold(0, |n, k| constructor_add(n, k.len()))?;
        let tag_value_bytes = i
            .active_files
            .iter()
            .flat_map(|a| a.tags.iter().flat_map(|tags| tags.values()))
            .flatten()
            .try_fold(0, |n, v| constructor_add(n, v.len()))?;
        let partition_entries = i
            .active_files
            .iter()
            .try_fold(0, |n, a| constructor_add(n, a.partition_values.len()))?;
        let tag_entries = i.active_files.iter().try_fold(0, |n, a| {
            constructor_add(
                n,
                a.tags.as_ref().map_or(0, std::collections::BTreeMap::len),
            )
        })?;
        let path_bytes = i
            .active_files
            .iter()
            .try_fold(0, |n, a| constructor_add(n, a.relative_path.len()))?;
        let stats_bytes = i.active_files.iter().try_fold(0, |n, a| {
            constructor_add(n, a.stats_raw.as_ref().map_or(0, String::len))
        })?;
        let add_strings = i.active_files.iter().try_fold(0, |n, a| {
            constructor_sum([
                n,
                a.relative_path.len(),
                a.stats_raw.as_ref().map_or(0, String::len),
                map_strings(&a.partition_values)?,
                a.tags.as_ref().map_or(Ok(0), map_strings)?,
            ])
        })?;
        let names = i
            .metadata
            .schema
            .nodes
            .iter()
            .skip(1)
            .try_fold(0, |n, f| constructor_add(n, f.name.len()))?;
        let encoded_root = root
            .len()
            .checked_mul(3)
            .and_then(|n| n.checked_add(8))
            .ok_or(ConstructorError::Profile("root encoding arithmetic"))?;
        let source_strings = constructor_sum([
            i.metadata.id.len(),
            i.metadata.name.as_ref().map_or(0, String::len),
            i.metadata.description.as_ref().map_or(0, String::len),
            i.metadata.schema.raw.len(),
            i.metadata
                .partition_columns
                .iter()
                .try_fold(0, |n, s| constructor_add(n, s.len()))?,
            add_strings,
            dv.map_or(Ok(0), |dv| constructor_add(dv.path_bytes, dv.vectors))?,
            map_strings(&i.metadata.configuration)?,
            i.protocol
                .reader_features
                .iter()
                .chain(&i.protocol.writer_features)
                .try_fold(0, |n, feature| constructor_add(n, feature.len()))?,
            // Recipe URL bodies have their own explicit recipe_and_url term;
            // they are not input String payloads for typed/canonical copies.
        ])?;
        let d = deltalake_core::delta_datafusion::native_layout::ReconciledInputLayout {
            fields: i.metadata.schema.nodes.len() - 1,
            field_name_bytes: names,
            active_adds: i.active_files.len(),
            recipe_members: constructor_add(
                recipe_shape.parsed_members,
                i.recipe.base.as_ref().map_or(0, |base| base.sidecars.len()),
            )?,
            schema_json_bytes: i.metadata.schema.raw.len(),
            source_string_bytes: source_strings,
            map_entries: constructor_sum([
                partition_entries,
                tag_entries,
                i.metadata.configuration.len(),
            ])?,
            partition_entries,
            tag_entries,
            path_bytes,
            stats_bytes,
            partition_key_bytes,
            partition_value_bytes,
            tag_key_bytes,
            tag_value_bytes,
            partition_columns: i.metadata.partition_columns.len(),
            root_url_bytes: encoded_root,
            recipe_path_bytes: i
                .captured_logs
                .iter()
                .map(|log| log.relative_path.as_str())
                .chain(
                    i.recipe
                        .base
                        .iter()
                        .flat_map(|base| base.members.iter().chain(&base.sidecars))
                        .map(|member| member.relative_path.as_str()),
                )
                .try_fold(0, |sum, path| constructor_add(sum, path.len()))?,
        };
        Ok(ConstructorInputLayout {
            parts: d,
            root_bytes: root.len(),
            log_bytes: recipe_shape.json_bytes,
            checkpoint,
            dv,
            mapping,
        })
    }
    /// Derive C from the private original input before every constructor copy.
    /// Source/Job/admission and actual source/backend qualification stay separate.
    #[cfg(feature = "test-support")]
    pub fn constructor_candidate_c(&self) -> Result<DirectConstructorQuote, ConstructorError> {
        self.constructor_candidate_for(ConstructorDiagnostics::Legacy)
    }
    fn constructor_candidate_for(
        &self,
        diagnostics: ConstructorDiagnostics,
    ) -> Result<DirectConstructorQuote, ConstructorError> {
        Self::constructor_candidate_from(
            &self.session.inspection,
            self.constructor_layout_input_for(diagnostics)?,
        )
    }
    fn constructor_candidate_from(
        inspection: &prisena_delta::DeltaInspection,
        input: ConstructorInputLayout,
    ) -> Result<DirectConstructorQuote, ConstructorError> {
        use deltalake_core::delta_datafusion::native_layout as layout;
        let ConstructorInputLayout {
            parts: d,
            root_bytes,
            log_bytes,
            checkpoint,
            dv,
            mapping,
        } = input;
        let old = match dv {
            Some(dv) => d.execution_dv_constructor_components(checkpoint, dv),
            None => match checkpoint {
                None => d.direct_constructor_components(),
                Some(recipe) => d.checkpoint_constructor_components(recipe),
            },
        }
        .map_err(constructor_candidate_refusal)?;
        let dv_parts = dv
            .map(|dv| d.execution_dv_constructor_parts(dv))
            .transpose()
            .map_err(constructor_candidate_refusal)?;
        let extra = match checkpoint {
            None => d.direct_constructor_additions(root_bytes, log_bytes),
            Some(recipe) => d.checkpoint_constructor_additions(root_bytes, log_bytes, recipe),
        }
        .map_err(constructor_candidate_refusal)?;
        let native_controls = constructor_sum([
            layout::arc_bytes::<ConstructorPayment>().map_err(constructor_candidate_refusal)?,
            // Separate original-C value owner; no source Session/FD may cross
            // Query retirement merely to retain a schema/result payment.
            layout::arc_bytes::<ConstructorValuePayment>()
                .map_err(constructor_candidate_refusal)?,
            layout::arc_bytes::<Control>().map_err(constructor_candidate_refusal)?,
            // Same exact rust1.98.1 macOS pthread OnceBox witness as SDK. First
            // Control::reserve initializes this one lock serially before sharing.
            64,
        ])?;
        let required_error_box = std::alloc::Layout::new::<
            prisena_plugin_sdk::local_table::query_reads::TableReadError,
        >()
        .size();
        // A real table root can have an ancestor component named _delta_log.
        // Its genuine FileMeta parses as Unknown, and native LogSegment
        // validation returns this first owning kernel error before Snapshot.
        // Preserve the original cause; do not narrow legitimate source paths.
        let kernel_recipe_error_box = std::alloc::Layout::new::<delta_kernel::Error>().size();
        // Locked kernel0.28.1 also constructs the23-byte Generic String
        // eagerly in validate_end_version's ok_or on SUCCESS: once here and
        // once in core's revalidated LogSegment. A non-commit recipe fails
        // before either call; valid held JSON members reach both calls and
        // cannot enter that earlier branch. This SAME recipe-family bound
        // covers both request histories, without borrowing another component.
        let kernel_recipe_error_string = "ascending_commit_files contains non-commit file"
            .len()
            .max(2 * "No files in log segment".len());
        // Checkpoint roots validate before commits. The original naming and
        // part/version/contiguous-tail checks exclude every formatted failure.
        // An ancestor named _delta_log instead reaches this independent first
        // 45B static root error before either eager23B success diagnostic. Derive
        // its same-family maximum separately; do not borrow JSON's47B branch.
        let kernel_recipe_error_string = if checkpoint.is_some() {
            "checkpoint_parts contains non-checkpoint file"
                .len()
                .max(2 * "No files in log segment".len())
        } else {
            kernel_recipe_error_string
        };
        // A genuine filesystem witness may still overflow its checked mtime
        // conversion. Keep the real first native static-string Err funded;
        // immutable schema provenance does not exclude this branch.
        let native_refusal_string = [
            "opaque fixture lost strict closure",
            "held recipe member missing",
            "held recipe member repeated",
            "held sidecar extent mismatch",
            "held recipe bytes mismatch",
            "fixture mtime overflow",
            "held recipe path",
            "original held semantic inputs mismatch",
            "original held Add binding mismatch",
            "original DV Add index",
            "original DV descriptor binding mismatch",
            "original DV scalar range",
            "original Add census exceeds profile",
            "original Add JSON provenance missing",
            "original Add checkpoint member missing",
            "original Add checkpoint row missing",
            "original Add line missing",
            "original Add path/tags declaration mismatch",
            "fixed file URL path",
            "original mapping mode transition is outside flat profile",
            "constructor reservation unavailable",
            "constructor reservation repeated",
            "constructor reservation absent",
        ]
        .into_iter()
        .map(str::len)
        .fold(0, usize::max);
        let mapped_parts = mapping
            .map(|m| d.mapped_constructor_parts(m))
            .transpose()
            .map_err(constructor_candidate_refusal)?;
        let metadata_mode_checks = mapping_source::history_quote(inspection)?;
        let constructor_bytes = constructor_sum([
            mapped_parts.map_or(0, |m| m.total),
            metadata_mode_checks,
            old.controls,
            old.metadata_scalar,
            old.schema,
            old.typed_inputs,
            old.canonical_scalars,
            old.seed_payload,
            old.seed_controls,
            extra.encoded_path_scalar,
            extra.configuration_partition_sets,
            extra.physical_rewrite_scratch,
            extra.column_default_walk,
            extra.canonical_field_vectors,
            extra.canonical_validation_types,
            extra.constants_scalar_vector,
            extra.seed_field_references,
            extra.nested_array_references,
            extra.map_finish_field_arcs,
            extra.map_finish_name_strings,
            extra.map_finish_fields_slices,
            extra.map_finish_vectors,
            extra.row_value_references,
            extra.metadata_partition_vectors,
            extra.recipe_and_url,
            extra.tags_presence_scratch,
            extra.tags_path_strings,
            extra.provider_schema,
            extra.provider_arc,
            dv_parts.map_or(0, |parts| parts.scalar_vectors),
            dv_parts.map_or(0, |parts| parts.field_vectors),
            dv_parts.map_or(0, |parts| parts.field_names),
            native_controls,
            required_error_box,
            kernel_recipe_error_box,
            kernel_recipe_error_string,
            native_refusal_string,
        ])?;
        Ok(DirectConstructorQuote {
            constructor_bytes,
            #[cfg(feature = "test-support")]
            native_controls,
            #[cfg(feature = "test-support")]
            required_error_box,
            #[cfg(feature = "test-support")]
            kernel_recipe_error_box,
            #[cfg(feature = "test-support")]
            kernel_recipe_error_string,
            #[cfg(feature = "test-support")]
            native_refusal_string,
        })
    }
    /// Actual current-Job test-support positive entry. C is computed from this
    /// held original input and reserved before every original typed/URL copy.
    /// source_headroom is a separate caller-funded SDK P allowance, NOT C; its
    /// temporary lease makes q/q-1 exercise the actual original P subdivision.
    #[cfg(feature = "test-support")]
    pub fn reconciled_no_stats_with_constructor_candidate(
        &self,
        actual: &LocalLiveReadContext<'_>,
        planning: QueryPlanningOwner,
        job: JobExecutionContext,
        current: &AdapterJob,
        source_headroom: usize,
    ) -> Result<ReconciledProvider, ConstructorError> {
        let account = current
            .local_execution
            .as_ref()
            .ok_or(ConstructorError::Profile(
                "current local Job account required",
            ))?;
        if !account.belongs_to(
            &current.job_id,
            &current.worker_group_id,
            &current.process_epoch,
        ) {
            return Err(ConstructorError::Profile("different local Job account"));
        }
        self.reconciled_no_stats_impl(
            actual.task_context,
            planning,
            job,
            Some(account),
            ConstructorAdmission::Direct(ConstructorSource::metadata(source_headroom)),
            ConstructorObservation::default(),
        )
    }
}

impl HeldTableInput {
    /// Identical original constructor/payment path, with allocation observation
    /// only around real SDK P work and the genuine fixed Arrow-handler access.
    /// It never subtracts a total, changes a source check or qualifies C itself.
    #[cfg(feature = "test-support")]
    pub fn reconciled_no_stats_with_constructor_observer(
        &self,
        actual: &LocalLiveReadContext<'_>,
        planning: QueryPlanningOwner,
        job: JobExecutionContext,
        current: &AdapterJob,
        source_headroom: usize,
        observer: Arc<dyn ConstructorAllocationObserver>,
    ) -> Result<ReconciledProvider, ConstructorError> {
        let account = current
            .local_execution
            .as_ref()
            .ok_or(ConstructorError::Profile(
                "current local Job account required",
            ))?;
        if !account.belongs_to(
            &current.job_id,
            &current.worker_group_id,
            &current.process_epoch,
        ) {
            return Err(ConstructorError::Profile("different local Job account"));
        }
        self.reconciled_no_stats_impl(
            actual.task_context,
            planning,
            job,
            Some(account),
            ConstructorAdmission::Direct(ConstructorSource::metadata(source_headroom)),
            ConstructorObservation {
                observer: Some(observer),
            },
        )
    }
}
/// Borrow-only normal Open eligibility before any data descriptor is acquired.
/// This runs the same original source dimensions and checked native getters;
/// it performs no parse, typed seed construction, source read or payment. The
/// current execution-thread diagnostics are checked later by the real Job.
pub(super) fn ordinary_source_profile(
    inspection: &prisena_delta::DeltaInspection,
    root: &Path,
) -> Result<(), &'static str> {
    let check = || -> Result<(), ConstructorError> {
        let input = HeldTableInput::constructor_layout_input_from(inspection, root, None)?;
        match input.checkpoint {
            None => {
                input
                    .parts
                    .native_metadata_kernel_components()
                    .map_err(constructor_candidate_refusal)?;
                input
                    .parts
                    .native_metadata_datafusion_components()
                    .map_err(constructor_candidate_refusal)?;
            }
            Some(recipe) => {
                input
                    .parts
                    .checkpoint_metadata_kernel_components(recipe)
                    .map_err(constructor_candidate_refusal)?;
                input
                    .parts
                    .checkpoint_metadata_datafusion_components(recipe)
                    .map_err(constructor_candidate_refusal)?;
            }
        }
        HeldTableInput::constructor_candidate_from(inspection, input)?;
        Ok(())
    };
    check().map_err(|error| match error {
        ConstructorError::Profile(reason) => reason,
        _ => "original finite constructor source/Layout profile",
    })
}
/// Test-support type reflection; logical lengths are distinct from requests.
#[cfg(feature = "test-support")]
pub struct ConstructorCandidateLayoutWitness {
    pub logical_vectors: [std::alloc::Layout; 5],
    pub constants_requests: [std::alloc::Layout; 2],
    pub pairs: std::alloc::Layout,
    pub global_supported: bool,
}
/// Public test-support reflection, without adding a core edge to the Worker.
#[cfg(feature = "test-support")]
pub fn constructor_candidate_layout_witness()
-> Result<ConstructorCandidateLayoutWitness, ConstructorError> {
    use deltalake_core::delta_datafusion::native_layout as layout;
    let scalar =
        layout::direct_constructor_scalar_layouts(1024).map_err(constructor_candidate_refusal)?;
    Ok(ConstructorCandidateLayoutWitness {
        logical_vectors: scalar.vectors,
        constants_requests: scalar.constants_vec_requests,
        pairs: scalar.pairs,
        global_supported: layout::public_layout_supported(),
    })
}
#[cfg(feature = "test-support")]
pub fn constructor_candidate_diagnostics_off() -> bool {
    deltalake_core::delta_datafusion::native_layout::direct_constructor_diagnostics_off()
}

/// Test-support reflection over the SAME first owning error, without formatting,
/// cloning its cause, serializing it or granting source/constructor authority.
/// The enclosing module is already gated by feature=test-support.
#[cfg(feature = "test-support")]
pub struct ConstructorRecipeErrorWitness {
    pub error_box_layout: std::alloc::Layout,
    pub error_box_address: usize,
    pub string_address: usize,
    pub string_bytes: usize,
    pub payment: std::sync::Weak<ConstructorPayment>,
}
impl ConstructorError {
    #[cfg(feature = "test-support")]
    pub fn constructor_recipe_error_witness(&self) -> Option<ConstructorRecipeErrorWitness> {
        let Self::Paid {
            cause,
            _payment: payment,
        } = self
        else {
            return None;
        };
        let DeltaTableError::GenericError { source } = cause else {
            return None;
        };
        let original = source.as_ref().downcast_ref::<delta_kernel::Error>()?;
        let delta_kernel::Error::Generic(message) = original else {
            return None;
        };
        if message != "ascending_commit_files contains non-commit file" {
            return None;
        }
        Some(ConstructorRecipeErrorWitness {
            error_box_layout: std::alloc::Layout::new::<delta_kernel::Error>(),
            error_box_address: original as *const delta_kernel::Error as usize,
            string_address: message.as_ptr() as usize,
            string_bytes: message.len(),
            payment: Arc::downgrade(payment),
        })
    }
}

/// Requested type witnesses bound to the same private original input. This is
/// reflection for qualification, not a C/Session/authority certificate.
#[cfg(feature = "test-support")]
pub struct ConstructorSourceLayoutWitness {
    pub fields: usize,
    pub partition_columns: usize,
    pub partition_sets: [std::alloc::Layout; 2],
    pub physical_path: [std::alloc::Layout; 2],
    pub physical_cow_fields: std::alloc::Layout,
    pub default_path: std::alloc::Layout,
    pub canonical_fields: [std::alloc::Layout; 3],
    pub fixed_arrow_handler: std::alloc::Layout,
}
impl HeldTableInput {
    #[cfg(feature = "test-support")]
    pub fn constructor_source_layout_witness(
        &self,
    ) -> Result<ConstructorSourceLayoutWitness, ConstructorError> {
        use delta_kernel::schema::StructField;
        use deltalake_core::delta_datafusion::native_layout as layout;
        use std::alloc::Layout;
        use std::collections::HashMap;
        self.constructor_candidate_c()?;
        let fields = self.session.inspection.metadata.schema.nodes.len() - 1;
        let partitions = self.session.inspection.metadata.partition_columns.len();
        let array = |layout: Result<Layout, std::alloc::LayoutError>| {
            layout.map_err(constructor_candidate_refusal)
        };
        let hash = |size, align| -> Result<Layout, ConstructorError> {
            let bytes = layout::hash_bytes(partitions, size, align)
                .map_err(constructor_candidate_refusal)?;
            Layout::from_size_align(bytes, align.max(8)).map_err(constructor_candidate_refusal)
        };
        let handler =
            layout::arc_bytes::<delta_kernel::engine::arrow_expression::ArrowEvaluationHandler>()
                .map_err(constructor_candidate_refusal)?;
        Ok(ConstructorSourceLayoutWitness {
            fields,
            partition_columns: partitions,
            partition_sets: [
                hash(std::mem::size_of::<&str>(), std::mem::align_of::<&str>())?,
                hash(
                    std::mem::size_of::<&String>(),
                    std::mem::align_of::<&String>(),
                )?,
            ],
            physical_path: [
                array(Layout::array::<&str>(4))?,
                array(Layout::array::<HashMap<&str, &str>>(4))?,
            ],
            physical_cow_fields: array(Layout::array::<std::borrow::Cow<'_, StructField>>(fields))?,
            default_path: array(Layout::array::<String>(4))?,
            canonical_fields: [
                array(Layout::array::<StructField>(6))?,
                array(Layout::array::<StructField>(5))?,
                array(Layout::array::<StructField>(5))?,
            ],
            fixed_arrow_handler: Layout::from_size_align(handler, 8)
                .map_err(constructor_candidate_refusal)?,
        })
    }
}

#[cfg(test)]
mod mtime_tests {
    use super::{DeltaTableError, recipe_modified_millis};

    #[test]
    fn held_recipe_millis_preserves_legal_nanosecond_boundaries() {
        // Literal expected results, not a second copy of the conversion.
        for (seconds, nanos, expected) in [
            (0, 0, 0),
            (0, 1, 0),
            (0, 999_999, 0),
            (0, 1_000_000, 1),
            (0, 999_999_999, 999),
            (1, 0, 1000),
            (-1, 0, -1000),
            (-1, 999_999_999, -1),
            (-9_223_372_036_854_775, 0, -9_223_372_036_854_775_000),
            (9_223_372_036_854_775, 806_999_999, i64::MAX - 1),
            (9_223_372_036_854_775, 807_000_000, i64::MAX),
            (9_223_372_036_854_775, 807_999_999, i64::MAX),
        ] {
            assert_eq!(recipe_modified_millis(seconds, nanos).unwrap(), expected);
        }
    }

    #[test]
    fn held_recipe_millis_checked_overflow_keeps_exact_native_owned_error() {
        for (seconds, nanos) in [
            (9_223_372_036_854_776, 0),  // checked multiplication overflows
            (-9_223_372_036_854_776, 0), // checked multiplication underflows
            (i64::MAX, 0),
            (i64::MIN, 999_999_999),
            (9_223_372_036_854_775, 808_000_000), // first addition overflow
            (9_223_372_036_854_775, 999_999_999),
            // Preserve the original multiply-first order: do not widen it
            // even where a later positive nanosecond adjustment could compensate.
            (-9_223_372_036_854_776, 192_000_000),
        ] {
            let error = recipe_modified_millis(seconds, nanos).unwrap_err();
            assert!(std::error::Error::source(&error).is_none());
            let DeltaTableError::Generic(message) = error else {
                panic!("same native Generic mtime error required");
            };
            assert_eq!(message, "fixture mtime overflow");
            assert_eq!(message.len(), 22);
            assert_eq!(message.capacity(), 22);
        }
    }
}
