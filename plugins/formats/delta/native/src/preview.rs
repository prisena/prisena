//! Ordinary bounded Preview on the runtime's actual LocalLiveRead resources.
//! No fixture callback, reconstructed Task, source executor or reusable Open
//! control enters this path. SQL continues through the ordinary Query binder.
use super::{DeltaAdapter, HeldTableInput, checked_query_binding, query_execution::CheckedQuery};
use deltalake_core::datafusion::{dataframe::DataFrame, physical_plan::execute_stream};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, LocalExecutionResourceProfile,
};
use prisena_plugin_sdk::{
    adapter::{LocalExecutionOptions, LocalLiveReadContext, LocalLiveReadProfile},
    document_support::{MAX_ROWS_RESPONSE_BYTES, RowsWindow, decode_rows_request},
    query_funding::{QueryEncodingScope, QueryPlanningOwner},
    rows_frame_funding::{encode_rows_frame_with_source_funding, flat_rows_frame_quote},
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewRequest {}

pub(crate) fn profile() -> Option<LocalLiveReadProfile> {
    Some(LocalLiveReadProfile {
        // Operational concurrency/capacity only. Each actual C/P/W request is
        // still independently reserved; retained file batches can overlap.
        resources: LocalExecutionResourceProfile::new(2 * 1024 * 1024 * 1024, 1).ok()?,
        execution: LocalExecutionOptions {
            executor_threads: 1,
            target_partitions: 1,
            batch_size: 8192,
            enforce_batch_size_in_joins: true,
        },
    })
}
#[track_caller]
fn refused(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("deltaPreviewRefused", subject)
}
struct Stop(CheckedQuery);
impl Drop for Stop {
    fn drop(&mut self) {
        self.0.request_stop();
    }
}
pub(crate) fn execute(
    adapter: &DeltaAdapter,
    job: AdapterJob,
    context: JobExecutionContext,
    actual: LocalLiveReadContext<'_>,
) -> Result<AdapterResult, AdapterFailure> {
    if job.operation_key != "delta.preview.v1" || !adapter.row_source_policy.requested() {
        return Err(refused("operation"));
    }
    let (_, window) = decode_rows_request::<PreviewRequest>(&job.private_request, "delta-preview")?;
    let id = job
        .session_id
        .as_deref()
        .ok_or_else(|| refused("session"))?;
    let owner = job
        .owner
        .window_id
        .as_deref()
        .ok_or_else(|| refused("window"))?;
    let session = adapter.sessions.owned(id, Some(owner), "delta-preview")?;
    if let Some(reason) = session.row_sources.refusal() {
        return Err(AdapterFailure::new("deltaRowsUnsupported", reason)
            .with_static_developer_detail(crate::row_source::UNADMITTED_DETAIL));
    }
    let authority = job.source.as_ref().ok_or_else(|| refused("source"))?;
    if authority.is_remote()
        || authority.source_reference() != session.source_reference
        || authority.local_table_root_path() != session.source.native_table_root_label()
    {
        return Err(AdapterFailure::new(
            "sessionSourceMismatch",
            "delta-preview",
        ));
    }
    session.source.bind_current_source(authority)?;
    context.authorize_read_attempt()?;
    actual.with_current_default_state(|_| ()).map_err(|error| {
        refused("central-origin").with_static_developer_detail(super::local_context_detail(error))
    })?;
    let receiver = context
        .live_read_result_receiver()
        .ok_or_else(|| refused("result-receiver"))?;
    let maximum = receiver
        .frozen_bounds()
        .payload_bytes
        .min(MAX_ROWS_RESPONSE_BYTES);
    if maximum != job.result_policy.payload_bytes.min(MAX_ROWS_RESPONSE_BYTES) {
        return Err(refused("frozen-result-bounds"));
    }
    let capacity = usize::try_from(maximum).map_err(|_| refused("result-capacity"))?;
    let quote = receiver
        .encoded_bytes_quote(capacity)
        .map_err(crate::document_rows::receiver_failure)?;
    let result_permit = receiver
        .reserve(quote)
        .map_err(crate::document_rows::receiver_failure)?;
    let mut writer = receiver
        .writer(&context, result_permit, capacity)
        .map_err(|error| crate::document_rows::receiver_failure(error.error()))?;
    let policy = checked_query_binding::CheckedQueryPolicy::LOCAL_V1;
    let planning = QueryPlanningOwner::admit(actual.task_context, policy.planning_bytes)
        .map_err(|_| refused("original-planning"))?;
    let held = HeldTableInput {
        session,
        #[cfg(feature = "test-support")]
        root: None,
    };
    let input = held
        .funded_preview_input(
            &actual,
            &job,
            context.clone(),
            planning.clone(),
            policy.source_reads,
        )
        .map_err(|error| {
            checked_query_binding::binding_failure(&error, "preview-original-input")
        })?;
    let query = input
        .checked_query_for_task(
            actual.task_context,
            policy.native_preparation_bytes,
            policy.working_bytes,
            #[cfg(feature = "test-support")]
            None,
        )
        .map_err(|error| {
            checked_query_binding::binding_failure(&error, "preview-native-preparation")
        })?;
    let query = Stop(query);
    let outcome = (|| -> Result<(), AdapterFailure> {
        let frame = actual
            .session
            .read_table(query.0.provider())
            .map_err(|cause| {
                query.0.preview_failure(
                    &cause,
                    "read-table",
                    "DataFusion could not bind the checked Delta table for Preview",
                )
            })?;
        // Preserve the actual ordinary frame Snapshot and authenticate the same
        // original rules/config/runtime before planning. No Session rebuild.
        let (snapshot, logical) = frame.into_parts();
        actual
            .validate_snapshot_origin(&snapshot)
            .map_err(|error| {
                refused("frame-origin")
                    .with_static_developer_detail(super::local_context_detail(error))
            })?;
        let frame = DataFrame::new(snapshot, logical)
            .limit(
                usize::try_from(window.offset).map_err(|_| refused("offset"))?,
                Some(window.limit as usize),
            )
            .map_err(|_| refused("window"))?;
        let plan = actual
            .runtime
            .block_on(frame.create_physical_plan())
            .map_err(|cause| {
                query
                    .0
                    .preview_failure(&cause, "plan", "DataFusion could not plan Delta Preview")
            })?;
        let schema = plan.schema();
        let total_columns = schema.fields().len() as u64;
        let rows_window = RowsWindow {
            offset: window.offset,
            limit: window.limit,
            total: None,
            scope: &[],
            unavailable: None,
            total_columns,
            annotations: &[],
            notes: &[],
            warnings: &[],
        };
        // Derive the complete temporary encoding invoice from this actual
        // source-paid schema/window. The separate physical-source W96 ceiling
        // pays none of it; this same original Task must also admit the new W.
        let encoding_quote =
            flat_rows_frame_quote(&schema, &rows_window).map_err(|_| refused("encoding-quote"))?;
        let mut encoding = QueryEncodingScope::bind(
            &planning,
            actual.task_context,
            encoding_quote.working_bytes(),
        )
        .map_err(|_| refused("encoding-scope"))?;
        let encoding_working = encoding
            .enter(&planning, actual.task_context)
            .map_err(|_| refused("encoding-working"))?;
        let mut stream =
            execute_stream(plan.clone(), actual.task_context.clone()).map_err(|cause| {
                query.0.preview_failure(
                    &cause,
                    "stream",
                    "The Delta Preview batch stream could not start",
                )
            })?;
        let batches = std::iter::from_fn(|| {
            actual
                .runtime
                .block_on(std::future::poll_fn(|cx| stream.as_mut().poll_next(cx)))
                .map(|batch| {
                    batch.map_err(|cause| {
                        query.0.preview_failure(
                            &cause,
                            "batch",
                            "The Delta Preview stream failed while producing a batch",
                        )
                    })
                })
        });
        encode_rows_frame_with_source_funding(
            &encoding_working,
            schema,
            batches,
            rows_window,
            maximum,
            &mut writer,
        )?;
        // All encoder scratch/retained Arrow, source stream, plan and frame
        // aliases drop on this stack before the source's final join below.
        Ok(())
    })();
    let outcome = outcome.map_err(|error| {
        if writer.failure() == Some(prisena_format_worker_runtime::PayloadMemoryError::Canceled) {
            AdapterFailure::canceled()
        } else {
            error
        }
    });
    query.0.request_stop();
    let validation = actual.runtime.block_on(query.0.validation_future());
    // Preserve the first real execution failure; a successful encoding must
    // additionally pass stop/drain/final Required. Neither returns partial rows.
    outcome?;
    validation?;
    drop(query);
    drop(held);
    drop(planning);
    context.admit_read_completion()?;
    let payload = writer
        .mint(&context)
        .map_err(|error| crate::document_rows::receiver_failure(error.error()))?;
    Ok(AdapterResult {
        private_result: payload,
        published_session_id: None,
        query_run: None,
        generation_result: None,
    })
}
