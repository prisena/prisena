//! Candidate COW/MOR Snapshot Preview over the real local LiveRead context.
//!
//! The selected helper, source/value P/W, local Some profile, output storage
//! and combined native cohort await qualification before adoption.
//! No new context/Task/runtime,
//! source reopening, private SQL executor or replacement allowance is created.
use crate::HudiAdapter;
use arrow_array::RecordBatch;
use datafusion::physical_plan::{ExecutionPlan, SendableRecordBatchStream, execute_stream};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, LocalExecutionResourceProfile,
};
use prisena_parquet_admission::physical::PhysicalLimits;
use prisena_plugin_sdk::adapter::{
    LocalExecutionOptions, LocalLiveReadContext, LocalLiveReadProfile, QueryTable, QueryTableGuard,
    QueryTableRequest, RetainedValueOwner,
};
use prisena_plugin_sdk::document_support::{
    RowsWindow, decode_rows_request, encode_rows_frame_from_iter,
};
use serde::Deserialize;
use std::future::poll_fn;
use std::sync::Arc;

const OPERATION: &str = "hudi.preview.v1";
const LOCAL_MEMORY_BYTES: u64 = 512 * 1024 * 1024;

/// Explicit first Hudi local profile. This is a compiled source policy, not a
/// user-selected allowance or a claim to account for all global heap/engine
/// constructors. COW and MOR each derive their own original P/W composition;
/// every admission must fit the same actual pool alongside framework/output
/// overlap and pass the real Some cohort. No component maxima imply success.
pub(super) fn profile(operation: &str) -> Option<LocalLiveReadProfile> {
    if operation != OPERATION {
        return None;
    }
    Some(LocalLiveReadProfile {
        resources: LocalExecutionResourceProfile::new(LOCAL_MEMORY_BYTES, 1).ok()?,
        execution: LocalExecutionOptions {
            executor_threads: 1,
            target_partitions: 1,
            batch_size: 1024,
            enforce_batch_size_in_joins: true,
        },
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {}

fn refused(subject: &'static str) -> AdapterFailure {
    AdapterFailure::new("hudiPreviewRefused", subject)
}

/// Bound work from offset as well as retained rows. This is the largest possible
/// physical population under the SAME helper rows/member and captured-member
/// ceilings, not a row count inferred from commit metadata. A narrower actual
/// source/read/work bound may still refuse before reaching this endpoint.
fn checked_window(
    offset: u64,
    limit: u64,
    job_rows: u64,
) -> Result<(usize, usize), AdapterFailure> {
    let population_ceiling = PhysicalLimits::hudi_v6_cow()
        .footer
        .max_rows
        .checked_mul(crate::cow_capture::MAX_SELECTED as u64)
        .ok_or_else(|| refused("window-arithmetic"))?;
    let end = offset
        .checked_add(limit)
        .filter(|end| *end <= population_ceiling)
        .ok_or_else(|| refused("window-end"))?;
    if limit == 0 || limit > prisena_model::document::MAX_ROWS_WINDOW || limit > job_rows {
        return Err(refused("window-limit"));
    }
    let offset = usize::try_from(offset).map_err(|_| refused("window-offset"))?;
    let limit = usize::try_from(end - offset as u64).map_err(|_| refused("window-limit"))?;
    Ok((offset, limit))
}

/// Stream/plan aliases drop before the source guard, and the separately admitted
/// schema/value hold drops last. Drop signals stop on errors and unwind; normal
/// paths additionally perform the real async drain and Required final fence.
struct Attempt {
    stream: Option<SendableRecordBatchStream>,
    plan: Option<Arc<dyn ExecutionPlan>>,
    table: QueryTable,
    _values: RetainedValueOwner,
}
impl Attempt {
    fn new(table: QueryTable) -> Result<Self, AdapterFailure> {
        let Some(values) = table.guard.retained_value_owner() else {
            table.guard.request_stop();
            return Err(refused("value-owner"));
        };
        Ok(Self {
            stream: None,
            plan: None,
            table,
            _values: values,
        })
    }
    fn stop_execution(&mut self) {
        self.table.guard.request_stop();
        drop(self.stream.take());
        drop(self.plan.take());
    }
    fn engine_failure(&self) -> AdapterFailure {
        // Preserve the original SDK/Job/native cause, never format owning engine
        // errors into an unbounded new native message.
        self.table
            .guard
            .explain_failure("hudiPreviewExecutionFailed", "datafusion")
    }
}
impl Drop for Attempt {
    fn drop(&mut self) {
        self.table.guard.request_stop();
    }
}

struct Batches<'a> {
    stream: &'a mut SendableRecordBatchStream,
    guard: &'a dyn QueryTableGuard,
    actual: &'a LocalLiveReadContext<'a>,
    context: &'a JobExecutionContext,
    done: bool,
}
impl Iterator for Batches<'_> {
    type Item = Result<RecordBatch, AdapterFailure>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let next = self.actual.runtime.block_on(async {
            tokio::select! {
                biased;
                _ = self.context.cancelled() => Some(Err(AdapterFailure::canceled())),
                next = poll_fn(|cx| self.stream.as_mut().poll_next(cx)) => {
                    next.map(|result| result.map_err(|error| {
                        drop(error);
                        self.guard.explain_failure("hudiPreviewExecutionFailed", "datafusion")
                    }))
                },
            }
        });
        if next.is_none() || next.as_ref().is_some_and(Result::is_err) {
            self.done = true;
        }
        next
    }
}

/// Called synchronously by the generated local hook on the Worker's blocking
/// caller. The borrowed actual runtime is already outside block_on here.
pub(super) fn execute(
    adapter: &HudiAdapter,
    mut job: AdapterJob,
    context: JobExecutionContext,
    actual: LocalLiveReadContext<'_>,
) -> Result<AdapterResult, AdapterFailure> {
    if job.operation_key != OPERATION {
        return Err(refused("operation"));
    }
    let (_request, window) = decode_rows_request::<Request>(&job.private_request, "hudi-preview")?;
    let (offset, limit) = checked_window(window.offset, window.limit, job.result_policy.rows)?;
    context.check_cancelled()?;
    actual
        .with_current_default_state(|_| ())
        .map_err(|_| refused("actual-context-origin"))?;
    let session_id = job
        .session_id
        .as_deref()
        .ok_or_else(|| refused("session"))?;
    let window_id = job
        .owner
        .window_id
        .as_deref()
        .ok_or_else(|| refused("owner-window"))?;
    // bind derives its private policy from THIS retained Session. No arbitrary
    // QueryLimits are supplied by Preview and no stronger Session is created.
    let local = job
        .local_execution
        .as_ref()
        .ok_or_else(|| refused("actual-local-account"))?;
    let table = crate::row_source::bind_local(
        adapter,
        session_id,
        QueryTableRequest {
            window_id: window_id.to_owned(),
            source: job.source.take(),
            credential: job.credential.take(),
            context: context.clone(),
            query_job: None,
            task_context: actual.task_context,
            query_runtime: actual.runtime,
        },
        local,
    )?;
    let mut attempt = Attempt::new(table)?;
    let frame = (|| {
        let dataframe = actual
            .session
            .read_table(Arc::clone(&attempt.table.provider))
            .and_then(|dataframe| dataframe.limit(offset, Some(limit)))
            .map_err(|error| {
                drop(error);
                attempt.engine_failure()
            })?;
        let (snapshot, logical) = dataframe.into_parts();
        // Authenticate the ordinary owning read_table Snapshot before immutable
        // planning. Do not swap planners/rules/maps or reconstruct its context.
        actual
            .validate_snapshot_origin(&snapshot)
            .map_err(|_| refused("snapshot-origin"))?;
        let plan = actual.runtime.block_on(async {
            tokio::select! {
                biased;
                _ = context.cancelled() => Err(AdapterFailure::canceled()),
                planned = snapshot.create_physical_plan(&logical) => {
                    planned.map_err(|error| {
                        drop(error);
                        attempt.engine_failure()
                    })
                },
            }
        })?;
        attempt.plan = Some(plan);
        // execute_stream uses the original borrowed Task Arc supplied by Worker;
        // DataFrame::collect/task_ctx would construct a different executing Arc.
        let plan = Arc::clone(attempt.plan.as_ref().ok_or_else(|| refused("plan"))?);
        // The source's execute path spawns onto Handle::current. This callback
        // runs outside block_on, so enter the SAME actual runtime for dispatch.
        attempt.stream = Some(
            actual
                .runtime
                .block_on(async { execute_stream(plan, Arc::clone(actual.task_context)) })
                .map_err(|error| {
                    drop(error);
                    attempt.engine_failure()
                })?,
        );
        let stream = attempt.stream.as_mut().ok_or_else(|| refused("stream"))?;
        let schema = stream.schema();
        let columns = schema.fields().len() as u64;
        let batches = Batches {
            stream,
            guard: attempt.table.guard.as_ref(),
            actual: &actual,
            context: &context,
            done: false,
        };
        // The external _values hold keeps the SAME original schema payment
        // through this existing helper's retainer/schema/header/IPC aliases.
        // Buffer aliases independently retain their original physical W bridge.
        // total=None: neither declarations nor footer counts become row evidence.
        encode_rows_frame_from_iter(
            schema,
            batches,
            RowsWindow {
                offset: window.offset,
                limit: window.limit,
                total: None,
                scope: &[],
                unavailable: None,
                total_columns: columns,
                annotations: &[],
                notes: &[],
                warnings: &[],
            },
            job.result_policy.payload_bytes,
        )
    })();
    // This executes on BOTH frame success and ordinary error/cancel. First drop
    // every execution alias, then await producer/activity cleanup and Required
    // verification on the same runtime. Keep source and value grants alive.
    attempt.stop_execution();
    let final_result = actual
        .runtime
        .block_on(attempt.table.guard.validate_after_execution());
    let result = match frame {
        Err(original) => {
            // Keep the original actionable row/frame/source failure; cleanup's
            // error is destroyed while its covering guard still lives.
            drop(final_result);
            Err(original)
        }
        Ok(bytes) => {
            final_result?;
            context.check_cancelled()?;
            Ok(AdapterResult {
                private_result: bytes.into(),
                published_session_id: None,
                query_run: None,
                generation_result: None,
            })
        }
    };
    drop(attempt);
    // Worker owns the actual task/Session/runtime join and then the Job seals
    // account-zero before result preparation. This callback cannot assert that
    // zero while those centrally owned constructors are still alive.
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_explicit_preview_operation_gets_the_finite_profile() {
        let Some(profile) = profile(OPERATION) else {
            panic!("closed profile")
        };
        assert_eq!(profile.resources.memory_bytes(), LOCAL_MEMORY_BYTES);
        assert_eq!(profile.resources.max_active(), 1);
        assert_eq!(profile.execution.executor_threads, 1);
        assert_eq!(profile.execution.target_partitions, 1);
        assert_eq!(profile.execution.batch_size, 1024);
        assert!(profile.execution.enforce_batch_size_in_joins);
        for operation in ["hudi.open.v1", "hudi.query.v1", "parquet.preview.v1", ""] {
            assert!(super::profile(operation).is_none());
        }
    }
    #[test]
    fn window_bounds_include_skip_and_keep_the_requested_limit_exact() {
        let max =
            PhysicalLimits::hudi_v6_cow().footer.max_rows * crate::cow_capture::MAX_SELECTED as u64;
        assert_eq!(checked_window(0, 100, 100).unwrap(), (0, 100));
        assert_eq!(
            checked_window(max - 1, 1, 100).unwrap(),
            ((max - 1) as usize, 1)
        );
        assert!(checked_window(max, 1, 100).is_err());
        assert!(checked_window(u64::MAX, 1, 100).is_err());
        assert!(checked_window(0, 101, 101).is_err());
        assert!(checked_window(0, 0, 100).is_err());
        assert!(checked_window(0, 2, 1).is_err());
    }
    #[test]
    fn private_request_is_closed_and_has_no_sql_or_source_override() {
        assert!(serde_json::from_str::<Request>("{}").is_ok());
        for source in [
            r#"{"sql":"select 1"}"#,
            r#"{"source":"/tmp/table"}"#,
            r#"{"limit":1}"#,
        ] {
            assert!(serde_json::from_str::<Request>(source).is_err());
        }
    }
}
