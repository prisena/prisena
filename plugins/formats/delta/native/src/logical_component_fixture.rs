//! Test-support-only real strict-Open -> reconciled NoDV/NoStats fixture.
//! Fixed V0/single-Add setup is trusted fixture C, never native C/row authority.
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use delta_kernel::log_segment::{LogSegment, LogSegmentFiles};
use delta_kernel::path::ParsedLogPath;
use deltalake_core::datafusion::catalog::TableProvider;
use deltalake_core::delta_datafusion::{DeltaScanConfig, DeltaScanNext};
use deltalake_core::kernel::{
    Action, ReconciledSnapshotControl, ReconciledSnapshotLayout, ReconciledSnapshotReservation,
    Snapshot,
};
use deltalake_core::{DeltaResult, DeltaTableError};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, JobExecutionContext, LocalExecutionError, LocalExecutionHandle,
};
use prisena_plugin_sdk::adapter::{DefaultFormatAdapter, LocalLiveReadContext};
use prisena_plugin_sdk::local_table::query_reads::{QueryReadLimits, QueryTableReads};
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease, QueryPlanningOwner};
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::CoveredSession;

use super::{DeltaAdapter, DeltaSession, declaration, row_source};
const MIB: usize = 1024 * 1024;
const TRUSTED_FIXTURE_C: usize = 96 * MIB;

/// Caller-paid bounded setup cell. Only this strict submitted Open can populate it.
#[derive(Clone)]
pub struct FixtureInbox(Arc<Inbox>);
struct Inbox {
    expected_root: Arc<PathBuf>,
    held: Mutex<Option<HeldFixtureOpen>>,
}
/// Opaque clone of the same original covered native Session; no bool admission.
#[derive(Clone)]
pub struct HeldFixtureOpen {
    session: Arc<CoveredSession<DeltaSession>>,
    root: Arc<PathBuf>,
}
impl FixtureInbox {
    pub fn take(&self) -> Result<HeldFixtureOpen, AdapterFailure> {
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
        *slot = Some(HeldFixtureOpen {
            session,
            root: self.0.expected_root.clone(),
        });
        Ok(())
    }
}
/// The expected canonical root/setup cell is caller-paid before submitted Open.
/// Normal generated factory and existing strict source probes are untouched.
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
pub struct FixturePayment {
    held: HeldFixtureOpen,
    _constructor: PlanningLease,
    _planning: QueryPlanningOwner,
}
impl fmt::Debug for FixturePayment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FixturePayment").finish_non_exhaustive()
    }
}
#[derive(Debug)]
pub enum FixtureError {
    Profile(&'static str),
    Funding(FundingError),
    Escrow(LocalExecutionError),
    Paid {
        cause: DeltaTableError,
        payment: Arc<FixturePayment>,
    },
}
impl fmt::Display for FixtureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Profile(s) => write!(f, "fixture profile: {s}"),
            Self::Funding(e) => fmt::Display::fmt(e, f),
            Self::Escrow(e) => write!(f, "fixture escrow: {e:?}"),
            Self::Paid { cause, .. } => fmt::Display::fmt(cause, f),
        }
    }
}
impl std::error::Error for FixtureError {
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
    payment: &Arc<FixturePayment>,
) -> FixtureError {
    FixtureError::Paid {
        cause: DeltaTableError::GenericError {
            source: Box::new(cause),
        },
        payment: payment.clone(),
    }
}
// AdapterFailure is a bounded domain value, not std::error::Error. Preserve the
// complete original failure in this owned wrapper rather than formatting it away.
#[derive(Debug)]
struct FixtureSourceFailure(AdapterFailure);
impl fmt::Display for FixtureSourceFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.0.code, self.0.subject)
    }
}
impl std::error::Error for FixtureSourceFailure {}
fn source_failure(cause: AdapterFailure) -> DeltaTableError {
    DeltaTableError::GenericError {
        source: Box::new(FixtureSourceFailure(cause)),
    }
}
struct Control {
    reads: QueryTableReads,
    job: JobExecutionContext,
    layouts: Mutex<Option<ReconciledSnapshotLayout>>,
    reserves: AtomicUsize,
    // All source controls/owning failure fields drop before this same C owner.
    payment: Arc<FixturePayment>,
}
impl fmt::Debug for Control {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HeldFixtureControl").finish_non_exhaustive()
    }
}
impl ReconciledSnapshotControl for Control {
    fn checkpoint(&self) -> DeltaResult<()> {
        self.reads
            .verify_required(&self.payment.held.session.source, &self.job)
            .map_err(|cause| DeltaTableError::GenericError {
                source: Box::new(cause),
            })
    }
    fn reserve(
        &self,
        layout: ReconciledSnapshotLayout,
    ) -> DeltaResult<Arc<dyn ReconciledSnapshotReservation>> {
        // The same C lease already exists before all typed copies below.
        *self.layouts.lock().unwrap() = Some(layout);
        self.reserves.fetch_add(1, Ordering::AcqRel);
        Ok(self.payment.clone())
    }
}
/// Keep this owner until EVERY plan/schema/error alias is gone. Naked schema
/// Arcs do not automatically acquire this C owner; this remains a caller duty.
pub struct HeldFixtureProvider {
    provider: Arc<DeltaScanNext>,
    snapshot: Snapshot,
    control: Arc<Control>,
    // Caller keeps this whole fixture until all naked schema/error aliases drop.
    _payment: Arc<FixturePayment>,
}
impl HeldFixtureProvider {
    pub fn provider(&self) -> Arc<dyn TableProvider> {
        self.provider.clone()
    }
    /// The held constructor, not a shape/bool, identifies the fixed config.
    pub fn validate_provider_origin(
        &self,
        provider: &Arc<dyn TableProvider>,
    ) -> Result<(), FixtureError> {
        let original: Arc<dyn TableProvider> = self.provider.clone();
        if !Arc::ptr_eq(provider, &original) {
            return Err(FixtureError::Profile("not original fixed provider"));
        }
        Ok(())
    }
    pub fn original_layout(&self) -> ReconciledSnapshotLayout {
        self.control.layouts.lock().unwrap().unwrap()
    }
    pub fn reserve_calls(&self) -> usize {
        self.control.reserves.load(Ordering::Acquire)
    }
    pub fn payment_weak(&self) -> std::sync::Weak<FixturePayment> {
        Arc::downgrade(&self._payment)
    }
    pub fn final_required(&self) -> Result<(), FixtureError> {
        self.control
            .checkpoint()
            .map_err(|cause| FixtureError::Paid {
                cause,
                payment: self.control.payment.clone(),
            })
    }
    /// Deliberate negative controls over the SAME genuine seed/owner. This is
    /// test-only provider geometry, never a schema/source admission interface.
    pub fn negative_view_provider(&self) -> Result<Arc<dyn TableProvider>, FixtureError> {
        let mut config = config();
        config.schema_force_view_types = true;
        DeltaScanNext::new(self.snapshot.clone(), config)
            .map(|p| Arc::new(p) as Arc<dyn TableProvider>)
            .map_err(|cause| FixtureError::Paid {
                cause: cause.into(),
                payment: self.control.payment.clone(),
            })
    }
    pub fn negative_schema_override_provider(
        &self,
        schema: deltalake_core::arrow::datatypes::SchemaRef,
    ) -> Result<Arc<dyn TableProvider>, FixtureError> {
        let mut config = config();
        config.schema = Some(schema);
        DeltaScanNext::new(self.snapshot.clone(), config)
            .map(|p| Arc::new(p) as Arc<dyn TableProvider>)
            .map_err(|cause| FixtureError::Paid {
                cause: cause.into(),
                payment: self.control.payment.clone(),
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
impl HeldFixtureOpen {
    /// Actual current-task original P must predate this call. It needs C plus
    /// source-verification/control headroom; no second pool/account is made.
    pub fn reconciled_no_stats(
        &self,
        actual: &LocalLiveReadContext<'_>,
        planning: QueryPlanningOwner,
        job: JobExecutionContext,
    ) -> Result<HeldFixtureProvider, FixtureError> {
        self.reconciled_no_stats_impl(actual, planning, job, None)
    }
    /// Explicit mechanism probe: keep the SAME original payment through the
    /// actual Job's outcome/panic cleanup. The old fixture entry remains unchanged.
    /// Caller supplies the current callback's AdapterJob, never another account.
    pub fn reconciled_no_stats_with_unwind_payment(
        &self,
        actual: &LocalLiveReadContext<'_>,
        planning: QueryPlanningOwner,
        job: JobExecutionContext,
        current: &AdapterJob,
    ) -> Result<HeldFixtureProvider, FixtureError> {
        let account = current
            .local_execution
            .as_ref()
            .ok_or(FixtureError::Profile("current local Job account required"))?;
        if !account.belongs_to(
            &current.job_id,
            &current.worker_group_id,
            &current.process_epoch,
        ) {
            return Err(FixtureError::Profile("different local Job account"));
        }
        self.reconciled_no_stats_impl(actual, planning, job, Some(account))
    }
    fn reconciled_no_stats_impl(
        &self,
        actual: &LocalLiveReadContext<'_>,
        planning: QueryPlanningOwner,
        job: JobExecutionContext,
        unwind_payment: Option<&LocalExecutionHandle>,
    ) -> Result<HeldFixtureProvider, FixtureError> {
        planning
            .validate_resource_context(actual.task_context)
            .map_err(FixtureError::Funding)?;
        let inspection = &self.session.inspection;
        if inspection.version != 0
            || inspection.captured_logs.len() != 1
            || inspection.active_files.len() != 1
            || inspection.captured_logs[0].bytes.len() > 32 * 1024
            || inspection.recipe.base.is_some()
            || !(2..=17).contains(&inspection.metadata.schema.nodes.len())
            || inspection.metadata.partition_columns.len() > 1
            || inspection
                .metadata
                .schema
                .nodes
                .iter()
                .skip(1)
                .any(|f| f.name.is_empty() || f.name.len() > 64 || !f.name.is_ascii())
        {
            return Err(FixtureError::Profile(
                "single bounded V0 JSON/one Add/1..16 flat named fields",
            ));
        }
        let constructor = planning
            .reserve(TRUSTED_FIXTURE_C)
            .map_err(FixtureError::Funding)?;
        // C precedes root/Protocol/Metadata/Add/recipe/evaluator/provider copies.
        let payment = Arc::new(FixturePayment {
            held: self.clone(),
            _constructor: constructor,
            _planning: planning.clone(),
        });
        if let Some(account) = unwind_payment {
            // C and this exact Arc precede QueryTableReads and every typed copy.
            account
                .retain_unwind_payment(payment.clone())
                .map_err(FixtureError::Escrow)?;
        }
        let reads = QueryTableReads::new(
            &self.session.source,
            planning,
            actual.task_context,
            QueryReadLimits {
                metadata_bytes: 1024 * 1024,
                data_bytes: 0,
                total_bytes: 1024 * 1024,
            },
        )
        .map_err(|e| paid(e, &payment))?;
        let control = Arc::new(Control {
            payment: payment.clone(),
            reads,
            job,
            layouts: Mutex::new(None),
            reserves: AtomicUsize::new(0),
        });
        control.checkpoint().map_err(|cause| FixtureError::Paid {
            cause,
            payment: payment.clone(),
        })?;
        let build = || -> DeltaResult<HeldFixtureProvider> {
            let root = deltalake_core::ensure_table_uri(
                self.root
                    .to_str()
                    .ok_or_else(|| DeltaTableError::Generic("fixture root UTF8".into()))?,
            )?;
            let row_source::RowSources::Bound(bound) = &self.session.row_sources else {
                return Err(DeltaTableError::Generic(
                    "opaque fixture lost strict closure".into(),
                ));
            };
            let recipe = bound
                .metadata
                .iter()
                .find(|m| matches!(m.binding, row_source::RecipeBinding::Json(0)))
                .ok_or_else(|| DeltaTableError::Generic("held V0 recipe missing".into()))?;
            let log = &inspection.captured_logs[0];
            let bytes = self
                .session
                .source
                .metadata_bytes(recipe.id)
                .map_err(source_failure)?;
            if bytes.as_ref() != log.bytes.as_ref() {
                return Err(DeltaTableError::Generic(
                    "held recipe bytes mismatch".into(),
                ));
            }
            let witness = self
                .session
                .source
                .member_witness(recipe.id)
                .map_err(source_failure)?;
            let modified = witness
                .modified_seconds
                .checked_mul(1000)
                .and_then(|x| x.checked_add(witness.modified_nanoseconds / 1_000_000))
                .ok_or_else(|| DeltaTableError::Generic("fixture mtime overflow".into()))?;
            let part = ParsedLogPath::try_from(delta_kernel::FileMeta {
                location: root.join(&log.relative_path).map_err(|e| {
                    DeltaTableError::GenericError {
                        source: Box::new(e),
                    }
                })?,
                last_modified: modified,
                size: witness.length,
            })
            .map_err(|e| DeltaTableError::GenericError {
                source: Box::new(e),
            })?
            .ok_or_else(|| DeltaTableError::Generic("held recipe path".into()))?;
            let segment = LogSegment::try_new(
                LogSegmentFiles {
                    ascending_commit_files: vec![part.clone()],
                    latest_commit_file: Some(part),
                    max_published_version: Some(0),
                    ..Default::default()
                },
                root.join("_delta_log/")
                    .map_err(|e| DeltaTableError::GenericError {
                        source: Box::new(e),
                    })?,
                Some(0),
                None,
            )
            .map_err(|e| DeltaTableError::GenericError {
                source: Box::new(e),
            })?;
            let mut protocol = None;
            let mut metadata = None;
            let mut adds = Vec::new();
            for action in serde_json::Deserializer::from_slice(bytes).into_iter::<Action>() {
                match action? {
                    Action::Protocol(value) if protocol.is_none() => protocol = Some(value),
                    Action::Metadata(value) if metadata.is_none() => metadata = Some(value),
                    Action::Add(value) => adds.push(value),
                    Action::CommitInfo(_) => {}
                    _ => {
                        return Err(DeltaTableError::Generic(
                            "fixture requires one P/M and Adds only".into(),
                        ));
                    }
                }
            }
            let protocol =
                protocol.ok_or_else(|| DeltaTableError::Generic("fixture protocol".into()))?;
            let metadata =
                metadata.ok_or_else(|| DeltaTableError::Generic("fixture metadata".into()))?;
            if metadata.schema_string() != &inspection.metadata.schema.raw
                || metadata.id() != inspection.metadata.id
                || adds.len() != 1
                || bound.adds.len() != 1
                || adds[0].path != inspection.active_files[0].relative_path
                || u64::try_from(adds[0].size).ok() != Some(inspection.active_files[0].size)
            {
                return Err(DeltaTableError::Generic(
                    "original held semantic inputs mismatch".into(),
                ));
            }
            let data = &bound.adds[0];
            if data.active_index != 0
                || self
                    .session
                    .source
                    .member_size(data.id)
                    .map_err(source_failure)?
                    != inspection.active_files[0].size
            {
                return Err(DeltaTableError::Generic(
                    "original held Add binding mismatch".into(),
                ));
            }
            let snapshot = Snapshot::try_from_reconciled_no_dv(
                &root,
                0,
                &segment,
                &protocol,
                &metadata,
                &adds,
                control.clone(),
            )?;
            let provider = Arc::new(DeltaScanNext::new(snapshot.clone(), config())?);
            Ok(HeldFixtureProvider {
                provider,
                snapshot,
                control: control.clone(),
                _payment: payment.clone(),
            })
        };
        build().map_err(|cause| FixtureError::Paid { cause, payment })
    }
}
