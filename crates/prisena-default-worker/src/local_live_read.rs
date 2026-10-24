//! One actual local LiveRead context, owned until native work has joined.
//! Source stop/final validation belong to the native callback; account retirement
//! belongs to the real Job runtime after this blocking caller returns.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::Arc;

use datafusion::execution::disk_manager::{DiskManagerBuilder, DiskManagerMode};
use datafusion::execution::memory_pool::{GreedyMemoryPool, MemoryPool};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::prelude::{SessionConfig, SessionContext};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext,
};
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, LocalLiveReadContext, LocalLiveReadProfile,
};

/// Cached beside the existing declaration, before runtime/account locks exist.
pub(crate) struct PreparedLocalProfile {
    pub(crate) profile: LocalLiveReadProfile,
    config: SessionConfig,
}

impl PreparedLocalProfile {
    pub(crate) fn resolve(profile: LocalLiveReadProfile) -> Result<Self, AdapterFailure> {
        let options = profile.execution;
        if !(1..=16).contains(&options.executor_threads)
            || options.target_partitions == 0
            || options.batch_size == 0
        {
            return Err(AdapterFailure::new("localProfileInvalid", "execution"));
        }
        let mut config = SessionConfig::new()
            .with_batch_size(options.batch_size)
            .with_target_partitions(options.target_partitions)
            .with_enforce_batch_size_in_joins(options.enforce_batch_size_in_joins);
        config.options_mut().execution.enable_recursive_ctes = false;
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
    .map_err(|_| AdapterFailure::new("runtimeUnavailable", "local-live-read"))?;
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
    let session = runtime.block_on(async {
        let environment = RuntimeEnvBuilder::new()
            .with_memory_pool(pool)
            .with_disk_manager_builder(
                DiskManagerBuilder::default().with_mode(DiskManagerMode::Disabled),
            )
            .build_arc()
            .map_err(|_| AdapterFailure::new("localExecutionFailed", "datafusion"))?;
        Ok::<_, AdapterFailure>(SessionContext::new_with_config_rt(
            prepared.config.clone(),
            environment,
        ))
    })?;
    let task_context = session.task_ctx();
    context.check_cancelled()?;
    // Borrow on the Worker's existing blocking caller, outside block_on. Native
    // binding can use this actual runtime for its async metadata work.
    let result = catch_unwind(AssertUnwindSafe(|| {
        adapter.execute_local_live_read(
            job,
            context,
            LocalLiveReadContext {
                session: &session,
                task_context: &task_context,
                runtime: &runtime,
            },
        )
    }));
    // Join the actual runtime, including queued/running blocking work, on every
    // callback outcome. No timeout/background shutdown or plan reconstruction.
    drop(task_context);
    drop(session);
    drop(runtime);
    match result {
        Ok(result) => result,
        Err(panic) => resume_unwind(panic),
    }
}
