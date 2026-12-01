//! Input-bound original-P subdivision for the direct reconciled constructor.
//! No complete logical/physical/execution/framer budget or row grant lives here.
use super::{
    ConstructorDiagnostics, ConstructorError, HeldTableInput, constructor_add,
    constructor_candidate_refusal, constructor_sum,
};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_plugin_sdk::local_table::query_reads::QueryTableReads;

/// Source-owned SDK requests beside C, all from one original planning owner.
/// This describes a newly created read scope and sequential first-error exit;
/// it is not enough for concurrent scans or independently retained old failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ConstructorSourcePlanning {
    #[cfg(feature = "test-support")]
    pub read_controls: usize,
    #[cfg(feature = "test-support")]
    pub required_attempt: usize,
    pub total: usize,
}
impl HeldTableInput {
    /// Borrow the same original covered input; no supplied source dimensions or
    /// prior observer totals select this amount. C is reserved independently.
    /// Every constructor checkpoint is sequential and returns at its first
    /// error. Thus its fresh QueryTableReads has at most one active listing and
    /// one first-error owner, including the post-provider Required checkpoint.
    #[cfg(feature = "test-support")]
    pub fn constructor_source_planning(
        &self,
    ) -> Result<ConstructorSourcePlanning, ConstructorError> {
        self.constructor_source_planning_for(ConstructorDiagnostics::Legacy)
    }
    fn constructor_source_planning_for(
        &self,
        diagnostics: ConstructorDiagnostics,
    ) -> Result<ConstructorSourcePlanning, ConstructorError> {
        self.constructor_candidate_for(diagnostics)?;
        let read_controls =
            QueryTableReads::control_bytes().map_err(constructor_candidate_refusal)?;
        let required_attempt =
            QueryTableReads::required_verification_attempt_bytes(&self.session.source)
                .map_err(constructor_candidate_refusal)?;
        Ok(ConstructorSourcePlanning {
            #[cfg(feature = "test-support")]
            read_controls,
            #[cfg(feature = "test-support")]
            required_attempt,
            total: constructor_sum([read_controls, required_attempt])?,
        })
    }
}

/// Same original C and SDK read activity shared by planning and checked ranges.
/// This concrete join grants neither an unbudgeted planner nor production rows.
pub struct FundedQueryInput {
    pub(super) fixture: super::ReconciledProvider,
    pub(super) ranges: super::range_reader::HeldRangeScope,
    pub(super) task: std::sync::Weak<deltalake_core::datafusion::execution::TaskContext>,
    pub(super) task_session_id_bytes: usize,
    // Captured from this held original input before C; later metadata producer
    // dispatch may set tracing's process-wide ever flag even for NoSubscriber.
    // This value is not caller-supplied and grants no later diagnostic budget.
    pub(super) layout: deltalake_core::delta_datafusion::native_layout::ReconciledInputLayout,
}
#[derive(Debug)]
pub enum QueryInputFailure {
    Constructor(ConstructorError),
    Ranges(super::range_reader::RangeError),
    ReadAdmission(&'static str),
}
impl QueryInputFailure {
    pub(super) fn read_admission(failure: AdapterFailure) -> Self {
        let explanation = match failure.code.as_str() {
            "canceled" => "The Delta Query was canceled before source binding",
            "sourceUnavailable" => "The Delta Query has no admitted source",
            "sourceReleased" => "The held Delta source was released before Query binding",
            "connectionRevisionRevoked" => "The source's Connection Revision was revoked",
            "sourceOutsideScope" => "The Delta Query source falls outside its admitted scope",
            "sourceChanged" => "The held Delta source changed before Query binding",
            _ => "The Delta Query source refused a read attempt",
        };
        Self::ReadAdmission(explanation)
    }
}
impl std::fmt::Display for QueryInputFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Constructor(error) => std::fmt::Display::fmt(error, f),
            Self::Ranges(error) => std::fmt::Display::fmt(error, f),
            Self::ReadAdmission(explanation) => f.write_str(explanation),
        }
    }
}
impl std::error::Error for QueryInputFailure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Constructor(error) => Some(error),
            Self::Ranges(error) => Some(error),
            Self::ReadAdmission(_) => None,
        }
    }
}
impl HeldTableInput {
    /// Create the real direct Snapshot/provider and range bridge under the same
    /// submitted Job, original P/C, and one original QueryTableReads. The caller
    /// freezes payload quotas; quotas are not an allocation or Row authority.
    /// Full logical/physical/framer/working funding remains separately payable.
    #[cfg(feature = "test-support")]
    pub fn funded_query_input(
        &self,
        actual: &prisena_plugin_sdk::adapter::LocalLiveReadContext<'_>,
        current: &prisena_format_worker_runtime::AdapterJob,
        job: prisena_format_worker_runtime::JobExecutionContext,
        planning: prisena_plugin_sdk::query_funding::QueryPlanningOwner,
        limits: prisena_plugin_sdk::local_table::query_reads::QueryReadLimits,
    ) -> Result<FundedQueryInput, QueryInputFailure> {
        self.funded_query_input_for(
            actual,
            current,
            job,
            planning,
            limits,
            ConstructorDiagnostics::Legacy,
        )
    }
    /// Normal bounded Preview uses the real current LiveRead Task/account,
    /// original Direct C and source controls; it is never a fixture allowance.
    pub(super) fn funded_preview_input(
        &self,
        actual: &prisena_plugin_sdk::adapter::LocalLiveReadContext<'_>,
        current: &prisena_format_worker_runtime::AdapterJob,
        job: prisena_format_worker_runtime::JobExecutionContext,
        planning: prisena_plugin_sdk::query_funding::QueryPlanningOwner,
        limits: prisena_plugin_sdk::local_table::query_reads::QueryReadLimits,
    ) -> Result<FundedQueryInput, QueryInputFailure> {
        self.funded_query_input_for(
            actual,
            current,
            job,
            planning,
            limits,
            ConstructorDiagnostics::CurrentNoSubscriber,
        )
    }
    /// Same original input/Job/P/C path, requiring an actual current NoSubscriber
    /// and tracing/log OFF. It tolerates prior NoSubscriber metadata dispatch,
    /// but rejects foreign/reentrant/unavailable current dispatch. This remains
    /// a finite test-support profile, not complete P/W or native row authority.
    #[cfg(feature = "test-support")]
    pub fn funded_native_query_input(
        &self,
        actual: &prisena_plugin_sdk::adapter::LocalLiveReadContext<'_>,
        current: &prisena_format_worker_runtime::AdapterJob,
        job: prisena_format_worker_runtime::JobExecutionContext,
        planning: prisena_plugin_sdk::query_funding::QueryPlanningOwner,
        limits: prisena_plugin_sdk::local_table::query_reads::QueryReadLimits,
    ) -> Result<FundedQueryInput, QueryInputFailure> {
        self.funded_query_input_for(
            actual,
            current,
            job,
            planning,
            limits,
            ConstructorDiagnostics::CurrentNoSubscriber,
        )
    }
    pub(super) fn funded_query_input_for(
        &self,
        actual: &prisena_plugin_sdk::adapter::LocalLiveReadContext<'_>,
        current: &prisena_format_worker_runtime::AdapterJob,
        job: prisena_format_worker_runtime::JobExecutionContext,
        planning: prisena_plugin_sdk::query_funding::QueryPlanningOwner,
        limits: prisena_plugin_sdk::local_table::query_reads::QueryReadLimits,
        diagnostics: ConstructorDiagnostics,
    ) -> Result<FundedQueryInput, QueryInputFailure> {
        let error = |message| QueryInputFailure::Constructor(ConstructorError::Profile(message));
        if limits.total_bytes == 0
            || limits.metadata_bytes > limits.total_bytes
            || limits.data_bytes > limits.total_bytes
        {
            return Err(error("invalid joined source quotas"));
        }
        let account = current
            .local_execution
            .as_ref()
            .ok_or_else(|| error("current local Job account required"))?;
        if !account.belongs_to(
            &current.job_id,
            &current.worker_group_id,
            &current.process_epoch,
        ) {
            return Err(error("different local Job account"));
        }
        planning
            .validate_resource_context(actual.task_context)
            .map_err(|cause| QueryInputFailure::Constructor(ConstructorError::Funding(cause)))?;
        let task_session_id_bytes = actual
            .task_session_id_bytes()
            .map_err(|_| error("different original Task identifier origin"))?;
        let layout = self
            .constructor_layout_input_for(diagnostics)
            .map_err(QueryInputFailure::Constructor)?
            .parts;
        let source = self
            .constructor_source_planning_for(diagnostics)
            .map_err(QueryInputFailure::Constructor)?;
        // Withhold all future bridge controls before C/source construction;
        // their unused capacity cannot mask a missing original C prepayment.
        let range_admission = super::range_reader::admit_joined_range_controls(&planning)
            .map_err(QueryInputFailure::Ranges)?;
        let fixture = self
            .reconciled_no_stats_impl(
                actual.task_context,
                planning,
                job,
                Some(account),
                super::ConstructorAdmission::Direct(super::ConstructorSource {
                    diagnostics,
                    headroom: source.total,
                    limits,
                }),
                super::ConstructorObservation::default(),
            )
            .map_err(QueryInputFailure::Constructor)?;
        let ranges = fixture.joined_range_scope(range_admission);
        Ok(FundedQueryInput {
            fixture,
            ranges,
            task: std::sync::Arc::downgrade(actual.task_context),
            task_session_id_bytes,
            layout,
        })
    }
}
impl FundedQueryInput {
    // The stored dimensions came from this same original covered input before
    // construction. Borrow its immutable recipe; never retry diagnostic admission
    // after execution/source dispatch has changed process tracing history.
    pub(super) fn metadata_kernel_parts(
        &self,
    ) -> Result<
        deltalake_core::delta_datafusion::native_layout::NativeMetadataKernelParts,
        ConstructorError,
    > {
        let mut parts = match self
            .fixture
            .control
            .payment
            .held
            .checkpoint_recipe_layout()?
        {
            None => self.layout.native_metadata_kernel_components(),
            Some(recipe) => self.layout.checkpoint_metadata_kernel_components(recipe),
        }
        .map_err(constructor_candidate_refusal)?;
        if let Some(mapping) =
            super::mapping_source::layout(&self.fixture._payment.held.session.inspection)?
        {
            parts.kernel[6] = constructor_add(
                parts.kernel[6],
                self.layout
                    .mapped_planning_parts(mapping)
                    .map_err(constructor_candidate_refusal)?
                    .total,
            )?;
        }
        Ok(parts)
    }
    pub(super) fn metadata_datafusion_parts(&self) -> Result<[usize; 6], ConstructorError> {
        match self
            .fixture
            .control
            .payment
            .held
            .checkpoint_recipe_layout()?
        {
            None => self.layout.native_metadata_datafusion_components(),
            Some(recipe) => self
                .layout
                .checkpoint_metadata_datafusion_components(recipe),
        }
        .map_err(constructor_candidate_refusal)
    }
    /// Geometry of the same genuine process-only seed; no Stats/source grant.
    #[cfg(feature = "test-support")]
    pub fn reconciled_seed_file_count(&self) -> Option<usize> {
        self.fixture.snapshot.reconciled_seed_file_count()
    }
    #[cfg(feature = "test-support")]
    pub fn provider(
        &self,
    ) -> std::sync::Arc<dyn deltalake_core::datafusion::catalog::TableProvider> {
        self.fixture.provider()
    }
    pub fn ranges(&self) -> &super::range_reader::HeldRangeScope {
        &self.ranges
    }
    #[cfg(feature = "test-support")]
    pub fn source_snapshot(
        &self,
    ) -> prisena_plugin_sdk::local_table::query_reads::QueryReadSnapshot {
        self.fixture.control.reads.snapshot()
    }
    #[cfg(feature = "test-support")]
    pub fn payment_weak(&self) -> std::sync::Weak<super::ConstructorPayment> {
        self.fixture.payment_weak()
    }
}

/// Only the joined constructor/source/control subdivision, not full Query P/W.
#[cfg(feature = "test-support")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JoinedInputPlanning {
    pub constructor: usize,
    pub source: ConstructorSourcePlanning,
    pub bridge: super::range_reader::RangeScopeControlParts,
    pub total: usize,
}
impl HeldTableInput {
    #[cfg(feature = "test-support")]
    pub fn joined_input_planning(&self) -> Result<JoinedInputPlanning, QueryInputFailure> {
        self.joined_input_planning_for(ConstructorDiagnostics::Legacy)
    }
    /// Pure current-NoSubscriber companion to funded_native_query_input. The
    /// actual constructor rechecks this same profile before any typed copy.
    #[cfg(feature = "test-support")]
    pub fn native_joined_input_planning(&self) -> Result<JoinedInputPlanning, QueryInputFailure> {
        self.joined_input_planning_for(ConstructorDiagnostics::CurrentNoSubscriber)
    }
    #[cfg(feature = "test-support")]
    fn joined_input_planning_for(
        &self,
        diagnostics: ConstructorDiagnostics,
    ) -> Result<JoinedInputPlanning, QueryInputFailure> {
        let constructor = self
            .constructor_candidate_for(diagnostics)
            .map_err(QueryInputFailure::Constructor)?
            .constructor_bytes;
        let source = self
            .constructor_source_planning_for(diagnostics)
            .map_err(QueryInputFailure::Constructor)?;
        let bridge = super::range_reader::range_scope_control_parts().map_err(|reason| {
            QueryInputFailure::Ranges(super::range_reader::RangeError::Invalid(reason))
        })?;
        let total = constructor_sum([constructor, source.total, bridge.total])
            .map_err(QueryInputFailure::Constructor)?;
        Ok(JoinedInputPlanning {
            constructor,
            source,
            bridge,
            total,
        })
    }
}

/// Metadata source families only; the full supported planning bill must also
/// pay native wrappers, the ordinary planner, its errors and all real controls.
#[cfg(feature = "test-support")]
#[derive(Clone, Copy, Debug)]
pub struct MetadataPlanningParts {
    /// Actual inventoried core controls, independently of foreign kernel and
    /// public DF families. Provider is a prior preparation request; the actual
    /// DeltaScanStream is paid per executing partition, not once per scan.
    pub core: MetadataCoreParts,
    pub kernel: deltalake_core::delta_datafusion::native_layout::NativeMetadataKernelParts,
    pub arrow: [usize; 2],
    pub datafusion: [usize; 6],
}
impl HeldTableInput {
    #[cfg(feature = "test-support")]
    pub fn metadata_planning_parts(&self) -> Result<MetadataPlanningParts, ConstructorError> {
        self.metadata_planning_parts_for(ConstructorDiagnostics::Legacy)
    }
    /// Same finite metadata families with current NoSubscriber diagnostics.
    #[cfg(feature = "test-support")]
    pub fn native_metadata_planning_parts(
        &self,
    ) -> Result<MetadataPlanningParts, ConstructorError> {
        self.metadata_planning_parts_for(ConstructorDiagnostics::CurrentNoSubscriber)
    }
    #[cfg(feature = "test-support")]
    fn metadata_planning_parts_for(
        &self,
        diagnostics: ConstructorDiagnostics,
    ) -> Result<MetadataPlanningParts, ConstructorError> {
        let input = self.constructor_layout_input_for(diagnostics)?;
        let mut kernel = match input.checkpoint {
            None => input.parts.native_metadata_kernel_components(),
            Some(recipe) => input.parts.checkpoint_metadata_kernel_components(recipe),
        }
        .map_err(constructor_candidate_refusal)?;
        if let Some(mapping) = input.mapping {
            kernel.kernel[6] = constructor_add(
                kernel.kernel[6],
                input
                    .parts
                    .mapped_planning_parts(mapping)
                    .map_err(constructor_candidate_refusal)?
                    .total,
            )?;
        }
        Ok(MetadataPlanningParts {
            core: metadata_core_parts()?,
            kernel,
            arrow: input
                .parts
                .arrow_components()
                .map_err(constructor_candidate_refusal)?,
            datafusion: match input.checkpoint {
                None => input.parts.native_metadata_datafusion_components(),
                Some(recipe) => input
                    .parts
                    .checkpoint_metadata_datafusion_components(recipe),
            }
            .map_err(constructor_candidate_refusal)?,
        })
    }
}

impl HeldTableInput {
    pub(super) fn funded_ordinary_query_input(
        &self,
        request: &prisena_plugin_sdk::adapter::QueryTableRequest<'_>,
        planning: prisena_plugin_sdk::query_funding::QueryPlanningOwner,
        limits: prisena_plugin_sdk::local_table::query_reads::QueryReadLimits,
    ) -> Result<FundedQueryInput, QueryInputFailure> {
        let error = |message| QueryInputFailure::Constructor(ConstructorError::Profile(message));
        let current = request
            .query_job
            .as_ref()
            .ok_or_else(|| error("ordinary Query Job account required"))?;
        current
            .validate(request.task_context, &request.context)
            .map_err(|_| error("different ordinary Query Job/account/Task/context"))?;
        if current.window_id() != request.window_id
            || limits.total_bytes == 0
            || limits.metadata_bytes > limits.total_bytes
            || limits.data_bytes > limits.total_bytes
        {
            return Err(error("ordinary Query window or source quotas differ"));
        }
        let authority = request
            .source
            .as_ref()
            .ok_or_else(|| error("ordinary Query source required"))?;
        let held_root = self
            .root_label()
            .ok_or_else(|| error("held table root label unavailable"))?;
        if authority.is_remote()
            || authority.source_reference() != self.session.source_reference
            || authority.local_table_root_path() != Some(held_root)
        {
            return Err(error(
                "ordinary Query delegated source differs from held input",
            ));
        }
        request
            .context
            .authorize_read_attempt()
            .map_err(QueryInputFailure::read_admission)?;
        planning
            .validate_resource_context(request.task_context)
            .map_err(|cause| QueryInputFailure::Constructor(ConstructorError::Funding(cause)))?;
        let diagnostics = ConstructorDiagnostics::CurrentNoSubscriber;
        let layout = self
            .constructor_layout_input_for(diagnostics)
            .map_err(QueryInputFailure::Constructor)?
            .parts;
        let source = self
            .constructor_source_planning_for(diagnostics)
            .map_err(QueryInputFailure::Constructor)?;
        let range_admission = super::range_reader::admit_joined_range_controls(&planning)
            .map_err(QueryInputFailure::Ranges)?;
        let fixture = self
            .reconciled_no_stats_impl(
                request.task_context,
                planning,
                request.context.clone(),
                None,
                super::ConstructorAdmission::Direct(super::ConstructorSource {
                    diagnostics,
                    headroom: source.total,
                    limits,
                }),
                super::ConstructorObservation::default(),
            )
            .map_err(QueryInputFailure::Constructor)?;
        let ranges = fixture.joined_range_scope(range_admission);
        Ok(FundedQueryInput {
            fixture,
            ranges,
            task: std::sync::Arc::downgrade(request.task_context),
            task_session_id_bytes: current.task_session_id_bytes(),
            layout,
        })
    }
}

/// Pure reflection and source-owned control sum for one sealed NoDV/NoStats
/// metadata scan. This is neither full P/W nor authority to start a scan.
#[derive(Clone, Copy, Debug)]
pub struct MetadataCoreParts {
    #[cfg(feature = "test-support")]
    pub layout: deltalake_core::delta_datafusion::native_layout::CoreControls,
    pub before_scan: usize,
}
pub(super) fn metadata_core_parts() -> Result<MetadataCoreParts, ConstructorError> {
    let c = deltalake_core::delta_datafusion::native_layout::core_controls()
        .map_err(constructor_candidate_refusal)?;
    // next::scan_impl (named Box) -> read_engine/KernelScanPlan/DeltaScanExec;
    // snapshot stream/reconciled producer creates both metadata and empty-DV
    // channels plus its real stream/adapter/error-slot/first-error wrappers.
    // file-context strides already dimension the separate DF Vec families.
    // provider_arc is paid before cloning the original provider into its
    // contextual facade; exec_stream_box is paid by each actual execute hook.
    let before_scan = constructor_sum([
        c.scan_future_box,
        c.plan_arc,
        c.exec_arc,
        c.scoped_engine_arc,
        c.metadata_stream_box,
        c.dv_stream_box,
        c.metadata_blocking_payload,
        c.seed_iterator_box,
        c.seed_adapter_box,
        c.metadata_error_box,
        c.metadata_map_box,
        c.metadata_refusal_box,
        c.metadata_producer_error_box,
        c.metadata_error_slot_rc,
        c.metadata_transport.total_upper,
        // Fresh count_files_scanned metric Vec, before its first registration.
        deltalake_core::delta_datafusion::native_layout::native_metadata_metric_slots_bytes()
            .map_err(constructor_candidate_refusal)?,
    ])?;
    Ok(MetadataCoreParts {
        #[cfg(feature = "test-support")]
        layout: c,
        before_scan,
    })
}
