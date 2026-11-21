//! Ordinary finite local row policy and the one native Query binder.
//! These are enforcement ceilings, not a constructor or observed-byte invoice.
//! Existing C/P/W source quoters still reserve every real subtotal beforehand.
use std::alloc::Layout;
use std::path::Path;
use std::sync::Arc;

use iceberg::spec::{DataContentType, DataFileFormat, ManifestContentType, TableMetadata};
use prisena_capture::CaptureReservation;
use prisena_format_worker_runtime::AdapterFailure;
use prisena_plugin_sdk::adapter::{
    GuardFuture, QueryTable, QueryTableGuard, QueryTableRequest, RetainedValueOwner,
};
use prisena_plugin_sdk::local_table::{
    TableInputLimits,
    query_reads::{QueryReadLimits, TableReadError, TableReadRefusal},
};
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner};

use crate::official_quote::layout_math as m;
use crate::row_runtime::{
    bootstrap::{self, PaidProvider},
    query_execution::CheckedQuery,
    ranges::{QuerySource, RangeError},
};
use crate::snapshot_capture::{CapturedSelection, ManifestOccurrence};

const MIB: usize = 1024 * 1024;
pub(crate) const MAX_MEMBERS: usize = 130;
pub(crate) const MAX_DESCRIPTORS: usize = 133;
const MAX_LIVE_REFERENCES: usize = 128;
/// Ordinary source policy: limits constrain independently derived real source
/// requests and source reads; none of these amounts is itself a proof/payment.
#[derive(Clone, Copy)]
pub(crate) struct Policy {
    pub planning: usize,
    pub working: usize,
    pub reads: QueryReadLimits,
}
impl Policy {
    pub const LOCAL_V1: Self = Self {
        planning: 48 * MIB,
        working: 96 * MIB,
        reads: QueryReadLimits {
            metadata_bytes: (4 * MIB) as u64,
            data_bytes: (8 * MIB) as u64,
            total_bytes: (12 * MIB) as u64,
        },
    };
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Unavailable {
    NotCaptured,
    UnknownSnapshot,
    Schema,
    ReferenceLimit,
    FileFormat,
    FileRole,
    LocalReference,
}
impl Unavailable {
    pub fn message(self) -> &'static str {
        match self {
            Self::NotCaptured => {
                "This capture contains metadata without a live row descriptor closure"
            }
            Self::UnknownSnapshot => "Current Snapshot is not explicitly declared",
            Self::Schema => "The selected schema is outside the checked flat local row profile",
            Self::ReferenceLimit => {
                "Live reference closure exceeds the remaining 130-member/133-descriptor local profile"
            }
            Self::FileFormat => "A live data or delete file is not Parquet",
            Self::FileRole => "A live file role disagrees with its actual Manifest Header",
            Self::LocalReference => "A live reference is not an admitted contained local member",
        }
    }
}
/// Borrow the actual selected logical schema. This uses the official captured
/// Snapshot schema ID and never selects a different JSON/history source.
pub(crate) fn selected_schema(
    table: &TableMetadata,
    selection: CapturedSelection,
) -> Option<&iceberg::spec::Schema> {
    match selection {
        CapturedSelection::NotDeclared => None,
        CapturedSelection::Snapshot(id) => {
            let snapshot = table.snapshot_by_id(id)?;
            table
                .schema_by_id(
                    snapshot
                        .schema_id()
                        .unwrap_or_else(|| table.current_schema_id()),
                )
                .map(AsRef::as_ref)
        }
        CapturedSelection::DeclaredNone(_) => Some(table.current_schema().as_ref()),
    }
}
/// This borrowed decision precedes all data/delete descriptor I/O. Metadata
/// selection never changes; an unsupported row family stays inspectable as
/// Complete metadata. Once eligible, any real member/source failure propagates.
/// existing_members is the same original SDK-committed witnessed-subject count;
/// capture's final independent audit later confirms those exact counters.
pub(crate) fn capture_eligible(
    root: &Path,
    table: &TableMetadata,
    selection: CapturedSelection,
    manifests: &[ManifestOccurrence<CaptureReservation>],
    existing_members: u64,
    limits: TableInputLimits,
) -> Result<(), Unavailable> {
    match selection {
        CapturedSelection::Snapshot(id) => {
            bootstrap::quote_borrowed(table, id).map_err(|_| Unavailable::Schema)?;
        }
        CapturedSelection::DeclaredNone(
            prisena_iceberg::CurrentSnapshotDeclaration::ExplicitNull
            | prisena_iceberg::CurrentSnapshotDeclaration::ExplicitNone,
        ) if table.current_snapshot_id().is_none() && manifests.is_empty() => {
            bootstrap::quote_declared_empty_borrowed(table).map_err(|_| Unavailable::Schema)?;
        }
        _ => return Err(Unavailable::UnknownSnapshot),
    }
    let mut references = 0usize;
    for occurrence in manifests {
        for entry in occurrence
            .manifest()
            .entries()
            .iter()
            .filter(|entry| entry.is_alive())
        {
            references = references
                .checked_add(1)
                .filter(|n| *n <= MAX_LIVE_REFERENCES)
                .ok_or(Unavailable::ReferenceLimit)?;
            if entry.file_format() != DataFileFormat::Parquet {
                return Err(Unavailable::FileFormat);
            }
            if !matches!(
                (
                    entry.content_type(),
                    occurrence.manifest().metadata().content
                ),
                (DataContentType::Data, ManifestContentType::Data)
                    | (
                        DataContentType::PositionDeletes | DataContentType::EqualityDeletes,
                        ManifestContentType::Deletes
                    )
            ) {
                return Err(Unavailable::FileRole);
            }
            if !crate::local_reference::local_member_profile(root, entry.file_path()) {
                return Err(Unavailable::LocalReference);
            }
        }
    }
    let members = usize::try_from(existing_members)
        .ok()
        .and_then(|n| n.checked_add(references))
        .ok_or(Unavailable::ReferenceLimit)?;
    // Conservative logical reference count also bounds unique descriptor count.
    // Duplicate occurrences stay distinct facts; no dedup/fake parent is made.
    if members > limits.max_members.min(MAX_MEMBERS)
        || members
            .checked_add(3)
            .is_none_or(|n| n > limits.max_descriptors.min(MAX_DESCRIPTORS))
    {
        return Err(Unavailable::ReferenceLimit);
    }
    Ok(())
}
pub(crate) struct Attempt(Option<QuerySource>);
impl Attempt {
    pub(crate) fn new(source: QuerySource) -> Self {
        Self(Some(source))
    }
    pub(crate) fn transfer(&mut self) {
        drop(self.0.take());
    }
}
#[track_caller]
pub(crate) fn rows_unavailable(reason: Option<Unavailable>) -> AdapterFailure {
    crate::failure(
        "icebergRowsUnavailable",
        reason.unwrap_or(Unavailable::NotCaptured).message(),
    )
}
impl Drop for Attempt {
    fn drop(&mut self) {
        if let Some(source) = &self.0 {
            source.request_close();
        }
    }
}
struct Guard {
    inner: Arc<dyn QueryTableGuard>,
    // QueryTable's native provenance Strings drop before its guard; later Run
    // model/envelope copies have their existing independent framework bill.
    _provenance: PlanningLease,
}
impl QueryTableGuard for Guard {
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        self.inner.retained_value_owner()
    }
    fn request_stop(&self) {
        self.inner.request_stop();
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        self.inner.validate_after_execution()
    }
    fn source_failure(&self) -> Option<AdapterFailure> {
        self.inner.source_failure()
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.inner.request_stop();
    }
}
pub(crate) fn row_session(
    adapter: &crate::IcebergAdapter,
    id: &str,
    window: Option<&str>,
    subject: &'static str,
) -> Result<
    Arc<
        prisena_plugin_sdk::session_store::CoveredSession<
            crate::snapshot_capture::RetainedSnapshot,
        >,
    >,
    AdapterFailure,
> {
    let held = match adapter.complete_sessions.owned(id, window, subject) {
        Ok(held) => held,
        Err(error) if error.code == "unknownSession" => {
            // Actual selected-JSON compatibility is not an unknown Session
            // and must not create a second capture/account for row access.
            adapter.sessions.owned(id, window, subject)?;
            return Err(rows_unavailable(Some(Unavailable::NotCaptured)));
        }
        Err(error) => return Err(error),
    };
    if held.row_members().is_none() {
        return Err(rows_unavailable(held.rows_unavailable()));
    }
    Ok(held)
}
/// Same normal EngineExecution request, original Job/account/Task/source and
/// covered Session. No LocalLiveRead substitute, callback, fixture or new engine.
pub(crate) fn bind(
    adapter: &crate::IcebergAdapter,
    id: &str,
    request: QueryTableRequest<'_>,
    policy: Policy,
) -> Result<QueryTable, AdapterFailure> {
    let witness = request
        .query_job
        .as_ref()
        .ok_or_else(|| AdapterFailure::new("queryAccountInvalid", "iceberg-query"))?;
    witness.validate(request.task_context, &request.context)?;
    if witness.session_id() != id || witness.window_id() != request.window_id {
        return Err(AdapterFailure::new("sessionOwnerMismatch", "iceberg-query"));
    }
    let held = row_session(adapter, id, Some(&request.window_id), "iceberg-query")?;
    let planning =
        QueryPlanningOwner::admit(request.task_context, policy.planning).map_err(|error| {
            let detail = pool_admission_detail(error);
            AdapterFailure::new("queryMemoryExhausted", "iceberg-query-planning")
                .with_static_developer_detail(detail)
        })?;
    // Native strings only. Hex temporary, format request history, exact clone
    // and real wrapper Arc are prepaid. Framework Run copies remain separate.
    let revision_len = "iceberg-captured-sha256:".len() + 64;
    let q = m::sum(&[
        64,
        m::mul(4, revision_len).map_err(|_| failure("provenance"))?,
        revision_len,
        m::arc(Layout::new::<Guard>()).map_err(|_| failure("provenance"))?,
    ])
    .map_err(|_| failure("provenance"))?;
    let provenance = planning.reserve(q).map_err(|error| {
        failure("provenance").with_static_developer_detail(funding_detail(error))
    })?;
    let source_revision = format!(
        "iceberg-captured-sha256:{}",
        prisena_model::document::hex_of(&held.revision())
    );
    let mut revision_id = source_revision.clone();
    revision_id.replace_range(
        "iceberg-captured-sha256".len().."iceberg-captured-sha256:".len(),
        "-",
    );
    drop(held);
    let source = QuerySource::new_ordinary(
        &adapter.complete_sessions,
        id,
        &request,
        planning,
        policy.reads,
    )
    .map_err(|cause| binding_failure(&cause))?;
    let mut attempt = Attempt::new(source.clone());
    let provider =
        PaidProvider::new_ordinary(&source, &request).map_err(|cause| binding_failure(&cause))?;
    let query = CheckedQuery::new(&source, provider, request.task_context, policy.working)
        .map_err(|cause| binding_failure(&cause))?;
    let provider = query.provider();
    let guard = Arc::new(Guard {
        inner: query.into_guard(),
        _provenance: provenance,
    });
    // Transfer the already-admitted stop obligation to the actual guard.
    attempt.transfer();
    Ok(QueryTable {
        provider,
        metadata: Vec::new(),
        source_revision,
        revision_id,
        binding_profile_id: "target.iceberg.session.v1",
        guard,
    })
}
#[track_caller]
fn failure(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("queryMemoryExhausted", subject)
}
pub(crate) fn pool_admission_detail(error: datafusion::error::DataFusionError) -> &'static str {
    match error {
        datafusion::error::DataFusionError::ResourcesExhausted(_) => {
            "The original execution pool refused the Iceberg reservation"
        }
        _ => "Iceberg could not admit the original execution funding",
    }
}
pub(crate) fn funding_detail(
    error: prisena_plugin_sdk::query_funding::FundingError,
) -> &'static str {
    use prisena_plugin_sdk::query_funding::FundingError;
    match error {
        FundingError::ResourceContext => "The operation is outside the original execution context",
        FundingError::Capacity => "The operation exceeds its original funding capacity",
        FundingError::Arithmetic => "The original funding calculation overflowed",
        FundingError::Accounting => "The original funding account could not be reconciled",
        FundingError::ControlStorage => "The original funding could not cover its fixed controls",
        FundingError::Platform => "This platform does not support the checked funding profile",
    }
}
pub(crate) fn binding_failure(error: &(dyn std::error::Error + 'static)) -> AdapterFailure {
    let mut at = Some(error);
    for _ in 0..32 {
        let Some(cause) = at else { break };
        if cause.is::<prisena_plugin_sdk::query_funding::FundingError>()
            || matches!(
                cause.downcast_ref::<RangeError>(),
                Some(RangeError::Funding(_))
            )
        {
            return AdapterFailure::new("queryMemoryExhausted", "iceberg-query");
        }
        if let Some(RangeError::Cancelled) = cause.downcast_ref::<RangeError>() {
            return AdapterFailure::canceled();
        }
        if let Some(RangeError::Binding(original)) = cause.downcast_ref::<RangeError>() {
            return original.original().clone();
        }
        if let Some(read) = cause.downcast_ref::<TableReadError>() {
            if let Some(original) = read.adapter_failure() {
                return original.clone();
            }
            if read.refusal() == Some(TableReadRefusal::SourceChanged) {
                return AdapterFailure::new("sourceChanged", "iceberg-query")
                    .with_static_developer_detail(
                        "A held Iceberg member ended before its captured extent",
                    );
            }
        }
        at = cause.source();
    }
    AdapterFailure::new("icebergCheckedQueryRefused", "local-source-profile")
}

#[cfg(test)]
#[path = "ordinary_rows_tests.rs"]
mod tests;
