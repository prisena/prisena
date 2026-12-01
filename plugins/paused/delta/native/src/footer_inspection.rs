//! Current local Job -> the already held active Add's checked physical footer.
//! No Delta provider, row/source executor, path reopen or Open-C reuse occurs.
use super::{DeltaAdapter, HeldTableInput, range_reader};
#[path = "footer_document.rs"]
mod document;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext,
};
use prisena_parquet_footer_document::{FooterPage, Model, Section};
use prisena_plugin_sdk::{
    adapter::LocalLiveReadContext,
    local_table::query_reads::{QueryReadLimits, TableReadError, TableReadRefusal},
    query_funding::QueryPlanningOwner,
};
use serde::Deserialize;
use std::mem::size_of;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Request {
    active_file: u32,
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
#[track_caller]
fn refused(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("deltaPhysicalFooterRefused", subject)
}
fn source_failure(error: &(dyn std::error::Error + 'static)) -> AdapterFailure {
    if let Some(original) = range_reader::original_job_failure(error) {
        return original.clone();
    }
    let mut cause = error;
    loop {
        if let Some(prisena_parquet_admission::physical::PhysicalError::Interrupted(inner)
            | prisena_parquet_admission::physical::PhysicalError::Footer(prisena_parquet_admission::FooterError::Interrupted(inner)))
            = cause.downcast_ref::<prisena_parquet_admission::physical::PhysicalError<range_reader::RangeError>>()
        {
            cause = inner;
            continue;
        }
        if let Some(read) = cause.downcast_ref::<TableReadError>()
            && read.refusal() == Some(TableReadRefusal::SourceChanged)
        {
            return AdapterFailure::new("sourceChanged", "delta-physical-footer")
                .with_static_developer_detail(
                    "The held Delta member ended before its captured extent",
                );
        }
        if let Some(funding) =
            cause.downcast_ref::<prisena_plugin_sdk::query_funding::FundingError>()
        {
            return match funding {
                prisena_plugin_sdk::query_funding::FundingError::Capacity => {
                    AdapterFailure::new("queryMemoryExhausted", "delta-physical-footer")
                }
                prisena_plugin_sdk::query_funding::FundingError::ResourceContext => {
                    AdapterFailure::new("queryAccountInvalid", "delta-physical-footer")
                }
                _ => AdapterFailure::new("deltaBudgetExceeded", "delta-physical-footer"),
            };
        }
        if matches!(
            cause.downcast_ref::<deltalake_core::datafusion::error::DataFusionError>(),
            Some(deltalake_core::datafusion::error::DataFusionError::ResourcesExhausted(_))
        ) {
            return AdapterFailure::new("queryMemoryExhausted", "delta-physical-footer");
        }
        let Some(next) = cause.source() else { break };
        cause = next;
    }
    refused("checked-footer")
}

fn plus(a: usize, b: usize) -> Result<usize, AdapterFailure> {
    a.checked_add(b)
        .filter(|n| *n <= isize::MAX as usize)
        .ok_or_else(|| refused("arithmetic"))
}
fn decode_bytes(n: usize) -> Result<usize, AdapterFailure> {
    // Three source request families: serde_json escaped-string scratch (sum
    // <=4n), the retained revision String (<=n), and one serde error message.
    // Serde's Unexpected::Str may debug-escape to<=6n; geometric formatting
    // plus into_boxed_str shrinking is<=5*(6n+static). Thus36n covers the
    // three named dynamic families, rather than a free1024B scratch allowance.
    let keys = [
        "activeFile",
        "section",
        "offset",
        "rowGroup",
        "column",
        "revision",
    ];
    let static_error = "unknown field ``, expected one of ".len()
        + keys.iter().map(|key| key.len() + 4).sum::<usize>();
    // ErrorImpl: max Message fat pointer/IO payload, tag,line,column and four
    // alignment gaps. Same locked serde_json source upper as existing P5.
    let error_impl =
        size_of::<Box<str>>() + size_of::<std::io::Error>() + 3 * size_of::<usize>() + 4 * 15;
    plus(
        plus(
            error_impl,
            5 * static_error + "privateSchemaMismatch".len() + "delta-physical-footer".len(),
        )?,
        n.checked_mul(36)
            .ok_or_else(|| refused("decode-arithmetic"))?,
    )
}

struct Close<'a>(&'a range_reader::HeldRangeScope);
impl Drop for Close<'_> {
    fn drop(&mut self) {
        self.0.request_close();
    }
}
pub(crate) fn execute(
    adapter: &DeltaAdapter,
    job: AdapterJob,
    context: JobExecutionContext,
    actual: LocalLiveReadContext<'_>,
) -> Result<AdapterResult, AdapterFailure> {
    if job.operation_key != "delta.physical.v1" || !adapter.row_source_policy.requested() {
        return Err(refused("operation"));
    }
    // Framework request bytes already belong to the current operation. Reject
    // outside the existing Document OperationRef contract before decoding.
    if job.private_request.len() > prisena_model::document::MAX_REQUEST_BYTES {
        return Err(refused("request-size"));
    }
    let id = job
        .session_id
        .as_deref()
        .ok_or_else(|| refused("session"))?;
    let window = job
        .owner
        .window_id
        .as_deref()
        .ok_or_else(|| refused("window"))?;
    let session = adapter
        .sessions
        .owned(id, Some(window), "delta-physical-footer")?;
    let crate::row_source::RowSources::Bound(bound) = &session.row_sources else {
        return Err(refused("held-active-source"));
    };
    let authority = job.source.as_ref().ok_or_else(|| refused("source"))?;
    if authority.is_remote()
        || authority.source_reference() != session.source_reference
        || authority.local_table_root_path() != session.source.native_table_root_label()
    {
        return Err(AdapterFailure::new(
            "sessionSourceMismatch",
            "delta-physical-footer",
        ));
    }
    session.source.bind_current_source(authority)?;
    context.authorize_read_attempt()?;
    let receiver = context
        .live_read_result_receiver()
        .ok_or_else(|| refused("result-receiver"))?;
    if receiver.frozen_bounds().payload_bytes != job.result_policy.payload_bytes {
        return Err(refused("frozen-result-bounds"));
    }
    actual.with_current_default_state(|_| ()).map_err(|error| {
        refused("actual-origin").with_static_developer_detail(super::local_context_detail(error))
    })?;
    // Ceiling derived from the inherited helper joint bound, current exact
    // source-control/Required quote, the shared footer page's finite model
    // upper (ADR-0233) and raw request. This number is an actual P admission,
    // not the invoice for a constructor. Every following original-P request
    // reserves its separate concrete subtotal.
    let held = HeldTableInput {
        session: session.clone(),
        #[cfg(feature = "test-support")]
        root: None,
    };
    let upper = document::upper()?;
    let total = plus(
        plus(
            plus(
                held.footer_source_planning()
                    .map_err(|e| source_failure(&e))?,
                QueryPlanningOwner::control_bytes().map_err(|e| source_failure(&e))?,
            )?,
            prisena_parquet_admission::physical::PhysicalLimits::default().max_working_bytes
                as usize,
        )?,
        plus(upper, decode_bytes(job.private_request.len())?)?,
    )?;
    let funding = held
        .footer_funding(&actual, &job, &context, total)
        .map_err(|e| source_failure(&e))?;
    // Decode after the SAME original P already exists. Its exact P is borrowed
    // from the nominal token; no alternate P or issuer can be supplied.
    let decode_payment = funding
        .reserve_model(decode_bytes(job.private_request.len())?)
        .map_err(|e| source_failure(&e))?;
    let request: Request = crate::request(&job.private_request, "delta-physical-footer")?;
    if request.revision != session.source_revision || request.revision.len() > 128 {
        return Err(
            AdapterFailure::new("sourceChanged", "delta-physical-revision")
                .with_static_developer_detail(
                    "The requested footer revision differs from the Delta Session revision",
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
    let active = request.active_file as usize;
    let member = bound
        .adds
        .iter()
        .find(|m| m.active_index == active)
        .ok_or_else(|| refused("unknown-held-active-add"))?;
    let add = session
        .inspection
        .active_files
        .get(active)
        .ok_or_else(|| refused("active-index"))?;
    if session.source.member_size(member.id)? != add.size {
        return Err(AdapterFailure::new(
            "sourceChanged",
            "delta-physical-extent",
        ));
    }
    let position = bound
        .adds
        .iter()
        .position(|entry| entry.active_index == active)
        .ok_or_else(|| refused("held-navigation"))?;
    let members = [
        position.checked_sub(1).and_then(|n| bound.adds.get(n)),
        bound.adds.get(position + 1),
    ]
    .map(|entry| entry.and_then(|entry| u32::try_from(entry.active_index).ok()));
    // All nominal selectors have now passed, with no Required or member I/O.
    let metadata = prisena_parquet_admission::FooterLimits::default().max_input_bytes as u64 + 12;
    let scope = held
        .footer_range_scope(
            &actual,
            funding,
            QueryReadLimits {
                metadata_bytes: metadata,
                data_bytes: 0,
                total_bytes: metadata,
            },
        )
        .map_err(|e| source_failure(&e))?;
    let close = Close(&scope);
    let outcome = (|| {
        let prepared = scope
            .prepare_metadata(active)
            .map_err(|e| source_failure(&e))?;
        let reads = scope.reads().snapshot();
        #[cfg(feature = "test-support")]
        if let Some(observer) = &adapter.footer_observer {
            observer(reads)?;
        }
        context.check_cancelled()?;
        let delivered = [reads.metadata_delivered, reads.data_delivered];
        // Every request of the page pays its own bytes from this read's
        // original planning P before it is made (ADR-0233).
        let funding = document::Funding(scope.footer_planning());
        let mut model = Model::new(
            &funding,
            document::REQUESTS,
            document::largest(),
            document::error_bytes(),
        )?;
        let value = document::page(
            &mut model,
            prepared.footer_evidence(),
            &request,
            selected,
            &add.relative_path,
            members,
            delivered,
        )?;
        // No Arrow/schema/FD/source alias enters this owned model. Its source
        // input owner is still alive independently until the final fence.
        drop(prepared);
        context.check_cancelled()?;
        model.validate(&value)?;
        let length = document::encoded_len(&value)?;
        if length as u64 > receiver.frozen_bounds().payload_bytes {
            return Err(refused("result-bound"));
        }
        let encoded = receiver
            .encoded_bytes_quote(length)
            .map_err(crate::document_rows::receiver_failure)?;
        let permit = receiver
            .reserve(encoded)
            .map_err(crate::document_rows::receiver_failure)?;
        let mut writer = receiver
            .writer(&context, permit, length)
            .map_err(|e| crate::document_rows::receiver_failure(e.error()))?;
        serde_json::to_writer(&mut writer, &value).map_err(|_| match writer.failure() {
            Some(prisena_format_worker_runtime::PayloadMemoryError::Canceled) => {
                AdapterFailure::canceled()
            }
            _ => refused("encode"),
        })?;
        // The model's leases outlive every value they paid for.
        drop(value);
        drop(model);
        Ok::<_, AdapterFailure>(writer)
    })();
    scope.request_close();
    let validation = actual.runtime.block_on(scope.finish());
    let snapshot = scope.reads().snapshot();
    // First real construction/encoding cause wins. Even that path has already
    // attempted stop/drain; only a successful body can require final success.
    let writer = outcome?;
    validation.map_err(|e| source_failure(&e))?;
    if snapshot.data_delivered != 0
        || snapshot.metadata_in_flight != 0
        || snapshot.data_in_flight != 0
    {
        return Err(refused("source-account"));
    }
    drop(close);
    drop(scope);
    drop(request);
    drop(decode_payment);
    drop(held);
    drop(session);
    context.admit_read_completion()?;
    let payload = writer
        .mint(&context)
        .map_err(|e| crate::document_rows::receiver_failure(e.error()))?;
    Ok(AdapterResult {
        private_result: payload,
        published_session_id: None,
        query_run: None,
        generation_result: None,
    })
}

pub(crate) fn navigation_bytes(
    revision: &str,
    actions: &[prisena_model::document::Value],
    capacity: usize,
) -> Result<usize, AdapterFailure> {
    // The temporary owned Request revision is separately priced before clone.
    plus(
        document::navigation_bytes(revision, actions, capacity)?,
        revision.len(),
    )
}
pub(crate) fn navigation(
    active: u32,
    revision: &str,
) -> Result<prisena_model::document::Value, AdapterFailure> {
    document::navigation(active, revision)
}
