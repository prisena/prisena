//! The actual local constructor and borrowed checks of its current identities.
//! Raw Session access remains available. This is not a mutation-history token,
//! allocator budget, account/source admission, or permission to activate rows.

use std::sync::Arc;

use datafusion::execution::TaskContext;
use datafusion::execution::context::{QueryPlanner, SessionState};
use datafusion::execution::disk_manager::{DiskManagerBuilder, DiskManagerMode};
use datafusion::execution::memory_pool::MemoryPool;
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::optimizer::{AnalyzerRule, OptimizerRule};
use datafusion::physical_optimizer::PhysicalOptimizerRule;
use datafusion::prelude::{SessionConfig, SessionContext};
use prisena_format_worker_runtime::AdapterFailure;
use tokio::runtime::Runtime;

use crate::adapter::{LocalExecutionOptions, LocalLiveReadContext};

/// A borrowed origin check fails without constructing an owning engine error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LocalContextOriginError {
    StateBusy,
    NotOriginalResources,
    NotOriginalDefaultRules,
}

/// Resolved before runtime/account locks, preserving the one cached config.
/// No foreign SessionConfig, SessionState, rule list or planner is accepted.
pub struct PreparedLocalContext {
    config: SessionConfig,
}
impl PreparedLocalContext {
    pub fn resolve(options: LocalExecutionOptions) -> Result<Self, AdapterFailure> {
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
        Ok(Self { config })
    }

    /// Construct exactly the one actual Session/task on the supplied actual
    /// runtime/pool. Worker admission still authenticates the Job/account bridge.
    /// The callback's result cannot borrow these stack-owned resources.
    pub fn with_context<R>(
        &self,
        pool: Arc<dyn MemoryPool>,
        runtime: &Runtime,
        run: impl FnOnce(LocalLiveReadContext<'_>) -> R,
    ) -> Result<R, AdapterFailure> {
        let session = runtime.block_on(async {
            let environment = RuntimeEnvBuilder::new()
                .with_memory_pool(pool)
                .with_disk_manager_builder(
                    DiskManagerBuilder::default().with_mode(DiskManagerMode::Disabled),
                )
                .build_arc()
                .map_err(|_| {
                    AdapterFailure::new("localExecutionFailed", "datafusion")
                        .with_static_developer_detail(
                            "DataFusion could not build the local environment with disk spill disabled",
                        )
                })?;
            Ok::<_, AdapterFailure>(SessionContext::new_with_config_rt(
                self.config.clone(),
                environment,
            ))
        })?;
        let task_context = session.task_ctx();
        let origin =
            CentralDefaultOrigin::capture(&session, &task_context, runtime).map_err(|error| {
                let explanation = match error {
                    LocalContextOriginError::StateBusy => {
                        "The original local execution state is busy"
                    }
                    LocalContextOriginError::NotOriginalResources => {
                        "The local execution context does not have its original resources"
                    }
                    LocalContextOriginError::NotOriginalDefaultRules => {
                        "The local execution context did not supply the expected default rules"
                    }
                };
                AdapterFailure::new("localExecutionInvalid", "default-origin")
                    .with_static_developer_detail(explanation)
            })?;
        let result = run(LocalLiveReadContext {
            session: &session,
            task_context: &task_context,
            runtime,
            origin: &origin,
        });
        // Rule witnesses drop first; Session/task drop before Worker joins runtime.
        drop(origin);
        drop(task_context);
        drop(session);
        Ok(result)
    }
}

/// Created only immediately after the SDK's actual default constructor. These
/// fixed arrays retain the original 49 allocations (DataFusion 56: 2 analyzer, 26
/// logical and 21 physical rules), preventing pointer reuse.
/// Capturing clones Arc counters; it creates no alternate rule/config/planner.
pub(crate) struct CentralDefaultOrigin<'a> {
    session: &'a SessionContext,
    task: &'a Arc<TaskContext>,
    runtime: &'a Runtime,
    analyzer: [Arc<dyn AnalyzerRule + Send + Sync>; 2],
    logical: [Arc<dyn OptimizerRule + Send + Sync>; 26],
    physical: [Arc<dyn PhysicalOptimizerRule + Send + Sync>; 21],
    planner: Arc<dyn QueryPlanner + Send + Sync>,
    task_session_id_bytes: usize,
}
impl<'a> CentralDefaultOrigin<'a> {
    fn capture(
        session: &'a SessionContext,
        task: &'a Arc<TaskContext>,
        runtime: &'a Runtime,
    ) -> Result<Self, LocalContextOriginError> {
        let handle = session.state_ref();
        let state = handle
            .try_read()
            .ok_or(LocalContextOriginError::StateBusy)?;
        if state.analyzer().rules.len() != 2
            || !state.analyzer().function_rewrites().is_empty()
            || state.optimizers().len() != 26
            || state.physical_optimizers().len() != 21
        {
            return Err(LocalContextOriginError::NotOriginalDefaultRules);
        }
        Ok(Self {
            session,
            task,
            runtime,
            analyzer: std::array::from_fn(|i| Arc::clone(&state.analyzer().rules[i])),
            logical: std::array::from_fn(|i| Arc::clone(&state.optimizers()[i])),
            physical: std::array::from_fn(|i| Arc::clone(&state.physical_optimizers()[i])),
            planner: Arc::clone(state.query_planner()),
            task_session_id_bytes: state.session_id().len(),
        })
    }

    fn check(
        &self,
        actual: &LocalLiveReadContext<'_>,
        state: &SessionState,
    ) -> Result<(), LocalContextOriginError> {
        if !std::ptr::eq(actual.session, self.session)
            || !Arc::ptr_eq(actual.task_context, self.task)
            || !std::ptr::eq(actual.runtime, self.runtime)
            || !Arc::ptr_eq(state.runtime_env(), &self.task.runtime_env())
            || !Arc::ptr_eq(&state.runtime_env().memory_pool, self.task.memory_pool())
            || !Arc::ptr_eq(state.config_options(), self.task.session_config().options())
            || !Arc::ptr_eq(state.query_planner(), &self.planner)
        {
            return Err(LocalContextOriginError::NotOriginalResources);
        }
        if !state.analyzer().function_rewrites().is_empty()
            || state.analyzer().rules.len() != self.analyzer.len()
            || state.optimizers().len() != self.logical.len()
            || state.physical_optimizers().len() != self.physical.len()
            || !state
                .analyzer()
                .rules
                .iter()
                .zip(&self.analyzer)
                .all(|(a, b)| Arc::ptr_eq(a, b))
            || !state
                .optimizers()
                .iter()
                .zip(&self.logical)
                .all(|(a, b)| Arc::ptr_eq(a, b))
            || !state
                .physical_optimizers()
                .iter()
                .zip(&self.physical)
                .all(|(a, b)| Arc::ptr_eq(a, b))
        {
            return Err(LocalContextOriginError::NotOriginalDefaultRules);
        }
        Ok(())
    }
}

impl LocalLiveReadContext<'_> {
    /// Borrow the current original rule/resource identities under the actual
    /// Session read lock. The closure must not re-enter raw Session methods.
    /// Raw mutations before/after this borrow are not certified absent.
    pub fn with_current_default_state<R>(
        &self,
        inspect: impl FnOnce(&SessionState) -> R,
    ) -> Result<R, LocalContextOriginError> {
        let handle = self.session.state_ref();
        let state = handle
            .try_read()
            .ok_or(LocalContextOriginError::StateBusy)?;
        self.origin.check(self, &state)?;
        Ok(inspect(&state))
    }

    /// Check an owning Snapshot produced by the ordinary read_table path. This
    /// authenticates its original rule/planner/config/runtime allocations, not
    /// all other Session fields, prior map history or future mutation of it.
    pub fn validate_snapshot_origin(
        &self,
        snapshot: &SessionState,
    ) -> Result<(), LocalContextOriginError> {
        self.origin.check(self, snapshot)
    }
}

impl LocalLiveReadContext<'_> {
    /// Actual immutable Task identifier length, captured before the callback
    /// from the original SessionState. Later raw Session mutation cannot change
    /// the quote. No String, Task, account or current-rule authority is created.
    pub fn task_session_id_bytes(&self) -> Result<usize, LocalContextOriginError> {
        if !std::ptr::eq(self.session, self.origin.session)
            || !Arc::ptr_eq(self.task_context, self.origin.task)
            || !std::ptr::eq(self.runtime, self.origin.runtime)
        {
            return Err(LocalContextOriginError::NotOriginalResources);
        }
        Ok(self.origin.task_session_id_bytes)
    }
}

#[cfg(test)]
mod task_identifier_tests {
    use super::*;
    use datafusion::execution::memory_pool::GreedyMemoryPool;
    use datafusion::execution::session_state::SessionStateBuilder;

    #[test]
    fn original_task_identifier_size_is_pure_and_survives_raw_session_replacement() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let prepared = PreparedLocalContext::resolve(LocalExecutionOptions {
            executor_threads: 1,
            target_partitions: 1,
            batch_size: 512,
            enforce_batch_size_in_joins: true,
        })
        .unwrap();
        prepared
            .with_context(
                Arc::new(GreedyMemoryPool::new(64 * 1024)),
                &runtime,
                |actual| {
                    let bytes = actual.task_context.session_id().len();
                    let (observed, calls) =
                        crate::funding_test_alloc::measure(|| actual.task_session_id_bytes());
                    assert_eq!(observed, Ok(bytes));
                    assert_eq!(calls.calls, 0);
                    // A raw mutable Session is deliberately not a mutation-history
                    // authority. Its replacement must not re-dimension the already
                    // immutable original Task's later String allocation.
                    let replacement =
                        SessionStateBuilder::new_from_existing(actual.session.state())
                            .with_session_id(
                                "a deliberately different session identifier length".into(),
                            )
                            .build();
                    *actual.session.state_ref().write() = replacement;
                    assert_eq!(actual.task_session_id_bytes(), Ok(bytes));
                    assert_eq!(actual.task_context.session_id().len(), bytes);
                    let foreign = Arc::new(TaskContext::default());
                    let changed = LocalLiveReadContext {
                        task_context: &foreign,
                        ..actual
                    };
                    assert_eq!(
                        changed.task_session_id_bytes(),
                        Err(LocalContextOriginError::NotOriginalResources)
                    );
                },
            )
            .unwrap();
    }
}
