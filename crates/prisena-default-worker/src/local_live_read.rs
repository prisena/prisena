//! One actual local LiveRead context, owned until native work has joined.
//! Source stop/final validation belong to the native callback; account retirement
//! belongs to the real Job runtime after this blocking caller returns.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

use datafusion::execution::memory_pool::{GreedyMemoryPool, MemoryPool};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext,
};
use prisena_plugin_sdk::adapter::{DefaultFormatAdapter, LocalLiveReadProfile};
use prisena_plugin_sdk::local_context::PreparedLocalContext;

/// Cached beside the existing declaration, before runtime/account locks exist.
pub(crate) struct PreparedLocalProfile {
    pub(crate) profile: LocalLiveReadProfile,
    config: PreparedLocalContext,
}

impl PreparedLocalProfile {
    pub(crate) fn resolve(profile: LocalLiveReadProfile) -> Result<Self, AdapterFailure> {
        let config = PreparedLocalContext::resolve(profile.execution)?;
        Ok(Self { profile, config })
    }
}

fn actual_account(
    prepared: &PreparedLocalProfile,
    job: &AdapterJob,
) -> Result<prisena_format_worker_runtime::LocalExecutionHandle, AdapterFailure> {
    let account = job
        .local_execution
        .as_ref()
        .ok_or_else(|| AdapterFailure::new("localExecutionUnavailable", "account"))?;
    let usage = account.usage();
    if !account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch)
        || account.profile() != prepared.profile.resources
        || usage.fault
        || usage.overcommitted
        || job.query_memory.is_some()
        || job.query_settings.is_some()
        || job.query_resources.is_some()
    {
        account.poison();
        return Err(AdapterFailure::new("localExecutionInvalid", "account"));
    }
    Ok(account.clone())
}

pub(crate) fn execute(
    adapter: &dyn DefaultFormatAdapter,
    prepared: &PreparedLocalProfile,
    job: AdapterJob,
    context: JobExecutionContext,
) -> Result<AdapterResult, AdapterFailure> {
    let account = actual_account(prepared, &job)?;
    context.check_cancelled()?;
    let runtime = prisena_plugin_sdk::plugin_support::query_runtime(
        prepared.profile.execution.executor_threads,
    )
    .map_err(|mut failure| {
        // Keep the actual runtime constructor's origin and bounded detail.
        "runtimeUnavailable".clone_into(&mut failure.code);
        "local-live-read".clone_into(&mut failure.subject);
        failure
    })?;
    run_with_actual_runtime(adapter, prepared, job, context, account, runtime)
}

/// Test-only configured one-slot runtime proof. Normal HostedPlugin cases use
/// the production builder; both paths use the same actual ownership below.
#[cfg(all(
    test,
    feature = "plugin-parquet",
    feature = "query",
    target_os = "macos"
))]
pub(crate) fn execute_with_runtime(
    adapter: &dyn DefaultFormatAdapter,
    prepared: &PreparedLocalProfile,
    job: AdapterJob,
    context: JobExecutionContext,
    runtime: tokio::runtime::Runtime,
) -> Result<AdapterResult, AdapterFailure> {
    let account = actual_account(prepared, &job)?;
    context.check_cancelled()?;
    run_with_actual_runtime(adapter, prepared, job, context, account, runtime)
}

fn run_with_actual_runtime(
    adapter: &dyn DefaultFormatAdapter,
    prepared: &PreparedLocalProfile,
    job: AdapterJob,
    context: JobExecutionContext,
    account: prisena_format_worker_runtime::LocalExecutionHandle,
    runtime: tokio::runtime::Runtime,
) -> Result<AdapterResult, AdapterFailure> {
    let capacity = usize::try_from(account.profile().memory_bytes())
        .map_err(|_| AdapterFailure::new("localProfileInvalid", "memory"))?;
    let local: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(capacity));
    let pool: Arc<dyn MemoryPool> = Arc::new(crate::query_memory::QueryMemoryPool::for_local(
        local,
        account.clone(),
    ));
    let result = prepared.config.with_context(pool, &runtime, |actual| {
        context.check_cancelled()?;
        // Constructor placement, runtime nesting and original callback semantics
        // are unchanged; SDK owns the original rule identities beside the borrow.
        Ok::<_, AdapterFailure>(catch_unwind(AssertUnwindSafe(|| {
            adapter.execute_local_live_read(job, context, actual)
        })))
    })??;
    // SDK has dropped the borrowed origin, original task and Session before
    // this actual runtime is joined. No timeout or reconstructed context.
    drop(runtime);
    match result {
        Ok(result) => result,
        Err(panic) => resume_unwind(panic),
    }
}
