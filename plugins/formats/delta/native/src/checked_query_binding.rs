//! Native binding over the actual ordinary Query/covered Session resources.
//! The generated adapter calls this one binder after its source-policy gate.
use super::{
    DeltaAdapter, HeldTableInput,
    query_execution::CheckedQuery,
    query_validation::{prepaid_validation, take_validation},
    source_funding::QueryInputFailure,
};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_plugin_sdk::{
    adapter::{GuardFuture, QueryTable, QueryTableGuard, QueryTableRequest, RetainedValueOwner},
    local_table::query_reads::QueryReadLimits,
    metadata_table::combined_value_owner,
    query_funding::QueryPlanningOwner,
};
use std::sync::{Arc, Mutex};

// These are policy ceilings. Actual format requests still reserve their typed
// original-ledger subtotal before allocation and may refuse below the ceiling.
#[derive(Clone, Copy)]
pub(crate) struct CheckedQueryPolicy {
    pub planning_bytes: usize,
    pub native_preparation_bytes: usize,
    pub source_reads: QueryReadLimits,
    pub working_bytes: usize,
}

impl CheckedQueryPolicy {
    pub(crate) const LOCAL_V1: Self = Self {
        planning_bytes: 48 * 1024 * 1024,
        native_preparation_bytes: 8 * 1024 * 1024,
        source_reads: QueryReadLimits {
            metadata_bytes: 4 * 1024 * 1024,
            data_bytes: 8 * 1024 * 1024,
            total_bytes: 12 * 1024 * 1024,
        },
        working_bytes: 96 * 1024 * 1024,
    };
}

pub(crate) fn bind(
    adapter: &DeltaAdapter,
    id: &str,
    request: QueryTableRequest<'_>,
    policy: CheckedQueryPolicy,
    #[cfg(feature = "test-support")] after_checked_batch: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Result<QueryTable, AdapterFailure> {
    let witness = request
        .query_job
        .as_ref()
        .ok_or_else(|| AdapterFailure::new("queryAccountInvalid", "delta-query"))?;
    witness.validate(request.task_context, &request.context)?;
    if witness.session_id() != id || witness.window_id() != request.window_id {
        return Err(AdapterFailure::new("sessionOwnerMismatch", "delta-query"));
    }
    let session = adapter
        .sessions
        .owned(id, Some(&request.window_id), "delta-query")?;
    if let Some(reason) = session.row_sources.refusal() {
        return Err(AdapterFailure::new("deltaRowsUnsupported", reason)
            .with_static_developer_detail(crate::row_source::UNADMITTED_DETAIL));
    }
    let authority = request
        .source
        .as_ref()
        .ok_or_else(|| AdapterFailure::new("sourceUnavailable", "delta-query"))?;
    if authority.is_remote() || authority.source_reference() != session.source_reference {
        return Err(AdapterFailure::new("sessionSourceMismatch", "delta-query"));
    }
    session.source.bind_current_source(authority)?;
    request.context.authorize_read_attempt()?;
    let held = HeldTableInput {
        session,
        #[cfg(feature = "test-support")]
        root: None,
    };
    let planning = QueryPlanningOwner::admit(request.task_context, policy.planning_bytes)
        .map_err(|_| AdapterFailure::new("queryMemoryExhausted", "delta-query-planning"))?;
    // The metadata tables pay from this same original P (ADR-0234); the
    // clone shares its one subdivision.
    let metadata_planning = planning.clone();
    // Only these native QueryTable provenance clones and the guard Arc are
    // priced here; the Worker's later independent Run-fact/envelope copies
    // remain its existing framework bill. QueryTable drops these Strings
    // before its last guard/payment field.
    // Frame provenance clones and the guard Arc are real native requests,
    // separately prepaid before their first allocation. They are not an
    // unexplained subtraction from the fixture subdivision.
    let provenance_bytes = held
        .session
        .source_revision
        .len()
        .checked_add(held.session.query_revision.len())
        .and_then(|n| {
            super::constructor_sum([
                n,
                deltalake_core::delta_datafusion::native_layout::arc_bytes::<Guard>().ok()?,
                // Separate selected Darwin OnceBox request for the NEW guard
                // validation mutex, not Scope's existing three native locks.
                64,
                // The vector of metadata tables QueryTable carries.
                crate::metadata_tables::vector_bytes(),
            ])
            .ok()
        })
        .ok_or_else(|| AdapterFailure::new("queryBudgetOverflow", "delta-query"))?;
    let provenance = planning
        .reserve(provenance_bytes)
        .map_err(|_| AdapterFailure::new("queryMemoryExhausted", "delta-query-provenance"))?;
    let revision_id = held.session.query_revision.clone();
    let source_revision = held.session.source_revision.clone();
    let input = held
        .funded_ordinary_query_input(&request, planning, policy.source_reads)
        .map_err(|error| binding_failure(&error, "original-input"))?;
    let query = input
        .checked_query_for_task(
            request.task_context,
            policy.native_preparation_bytes,
            policy.working_bytes,
            #[cfg(feature = "test-support")]
            after_checked_batch,
        )
        .map_err(|error| binding_failure(&error, "native-preparation"))?;
    // Files, tombstones and history, read from the retained inspection; each
    // scan pays its batch from P. Their schemas stay paid with data's values
    // through Results encoding (ADR-0222).
    let metadata = crate::metadata_tables::bind(&held.session, &metadata_planning)?;
    let [files, tombstones, history] = metadata.values;
    let values = combined_value_owner(
        [query.retained_value_owner(), files, tombstones, history],
        &metadata_planning,
    )
    .map_err(|_| AdapterFailure::new("queryMemoryExhausted", "delta-query-metadata"))?;
    drop(metadata_planning);
    // This is the complete actual future (including all async state), not a
    // guessed capture Layout or unused policy margin. It is created and paid
    // before SQL/provider publication. The slot is private one-use ownership.
    let validation = prepaid_validation(query.validation_planning(), query.validation_future())
        .map_err(|_| AdapterFailure::new("queryMemoryExhausted", "delta-query-validation"))?;
    let validation = Mutex::new(Some(validation));
    // Warm this already-paid cold mutex before publishing the guard.
    drop(
        validation
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    let provider = query.provider();
    let guard = Arc::new(Guard {
        query,
        validation,
        values,
        _provenance: provenance,
    });
    Ok(QueryTable {
        provider,
        metadata: metadata.tables,
        source_revision,
        revision_id,
        binding_profile_id: "target.delta.session.v1",
        guard,
    })
}
struct Guard {
    query: CheckedQuery,
    // Future and slot drop before their original P-backed shell/mutex fee.
    validation: Mutex<Option<GuardFuture<'static>>>,
    // Data's result owner and the metadata tables' schemas, in one paid hold.
    values: RetainedValueOwner,
    _provenance: prisena_plugin_sdk::query_funding::PlanningLease,
}
impl QueryTableGuard for Guard {
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        Some(self.values.clone())
    }
    fn request_stop(&self) {
        self.query.request_stop();
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        // No late allocation/payment or replacement success/error result.
        take_validation(&self.validation)
    }
    fn source_failure(&self) -> Option<AdapterFailure> {
        self.query.source_failure()
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.query.request_stop();
    }
}

// Preserve the original bounded source/Job category while converting to the
// runtime DTO. This walk borrows paid causes; it never renders a path or SQL.
#[track_caller]
pub(super) fn binding_failure(
    error: &(dyn std::error::Error + 'static),
    subject: &'static str,
) -> AdapterFailure {
    if let Some(QueryInputFailure::ReadAdmission(explanation)) =
        error.downcast_ref::<QueryInputFailure>()
    {
        return AdapterFailure::new("deltaCheckedQueryRefused", subject)
            .with_static_developer_detail(explanation);
    }
    let mut cause = error;
    loop {
        if let Some(original) = cause.downcast_ref::<super::SourceFailure>() {
            return original.0.clone();
        }
        if let Some(read) =
            cause.downcast_ref::<prisena_plugin_sdk::local_table::query_reads::TableReadError>()
        {
            if let Some(original) = read.adapter_failure() {
                return original.clone();
            }
            if read.refusal()
                == Some(
                    prisena_plugin_sdk::local_table::query_reads::TableReadRefusal::SourceChanged,
                )
            {
                return AdapterFailure::new("sourceChanged", "delta-query")
                    .with_static_developer_detail(
                        "A held Delta member ended before its captured extent",
                    );
            }
        }
        let Some(next) = cause.source() else { break };
        cause = next;
    }
    AdapterFailure::new("deltaCheckedQueryRefused", subject)
}

#[cfg(test)]
#[test]
fn read_admission_preserves_fixed_detail_under_the_original_query_labels() {
    for (original, explanation) in [
        (
            AdapterFailure::canceled(),
            "The Delta Query was canceled before source binding",
        ),
        (
            AdapterFailure::new("sourceReleased", "source"),
            "The held Delta source was released before Query binding",
        ),
    ] {
        let failure = binding_failure(
            &QueryInputFailure::read_admission(original),
            "original-input",
        );
        let expected = AdapterFailure::new("deltaCheckedQueryRefused", "original-input")
            .with_static_developer_detail(explanation);
        assert_eq!(failure, expected);
        assert_eq!(
            failure.developer_detail().map(|detail| detail.message()),
            expected.developer_detail().map(|detail| detail.message())
        );
        assert!(!failure.owns_developer_detail());
    }
}
