//! The Worker runtime's Query service (ADR-0155 decision 4).
//!
//! Every `EngineExecution` operation of every plugin runs here: decode the
//! `{sql}` request, validate the Job's frozen DataFusion settings against the
//! operation's Query declaration, register the plugin's Session table as
//! `data` in a fresh `SessionContext`, and its metadata tables beside it,
//! admit only read-only single statements, execute under the Job's
//! row/batch/cell/payload bounds with cooperative cancellation, let the
//! plugin validate its source Revision after the plan drained, and encode one
//! tabular frame plus the common Run envelope. A plugin supplies only
//! [`DefaultFormatAdapter::table_provider`]; it never sees SQL. The Host sees
//! only the engine-neutral catalog and Run envelope.

use std::collections::BTreeSet;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Instant;

use datafusion::catalog::TableProvider;
use datafusion::common::tree_node::TreeNodeRecursion;
use datafusion::execution::context::SessionContext;
use datafusion::execution::disk_manager::{DiskManagerBuilder, DiskManagerMode};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::logical_expr::LogicalPlan;
use datafusion::prelude::{SQLOptions, SessionConfig};
use futures_util::FutureExt;
use prisena_format_plugin_contract::{
    OperationDeclarationV1, QUERY_RUN_ENVELOPE_SCHEMA_V1, QueryEngineBindingV1,
    QueryEngineVersionV1, QueryEvidenceAvailabilityV1, QueryEvidenceOutcomeV1,
    QueryImplementationDeclarationV1, QueryResultCoverageV1, QueryRunEnvelopeV1,
    QuerySettingValueV1, QuerySettingsSnapshotV1, QueryTargetBindingV1, QueryWorkerBindingV1,
    validate_query_settings_v1,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, QueryMemoryAccount,
};
use prisena_model::document::{MAX_QUERY_TABLES, valid_query_table_name};
use prisena_model::query_result::{
    ObservedEngineOption, QUERY_RUN_RESULT_SCHEMA_V2, QueryRequestV1, QueryRunCoverage,
    QueryRunResultHeaderV2, RuntimeMetricsCapture,
};
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, MetadataTable, QueryTable, QueryTableRequest, WorkerTimingStage,
};
use prisena_plugin_sdk::plugin::DeclaredQuerySetting;
#[cfg(test)]
use prisena_plugin_sdk::plugin_support::current_thread_runtime;
use prisena_plugin_sdk::plugin_support::{decode, query_profile_identity, query_runtime};
use prisena_plugin_sdk::tabular_frame::{body_allowance, encode_frame, encode_header};
use prisena_query::{
    ExecutionCooperation, ExecutionRetentionLimits, ExecutionRunOutput, ExecutionTimingObserver,
    ExecutionTimingStage, PlannedRun,
};

#[cfg(all(test, feature = "plugin-parquet", feature = "query"))]
#[path = "query_runtime_probes.rs"]
pub(crate) mod runtime_probes;

const BYTES_PER_MEBIBYTE: usize = 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DataFusionSettings {
    pub memory_limit_mib: Option<u64>,
    pub disk_spill: bool,
    pub target_partitions: u64,
    pub executor_threads: u64,
    pub batch_size: u64,
    /// The plugin's declared Query settings, as the DataFusion configuration
    /// assignments they make, in declaration order.
    pub engine_options: Vec<(&'static str, bool)>,
    /// Internal execution bound; the public settings snapshot remains unchanged.
    pub enforce_batch_size_in_joins: bool,
}

pub(crate) struct DataFusionQueryOutput {
    pub execution: ExecutionRunOutput,
    pub observed_engine_options: Vec<ObservedEngineOption>,
    /// The Session tables the statement's plan reads, in registration order.
    pub tables: Vec<String>,
}

impl DataFusionSettings {
    /// The engine's own settings and the `declared` settings of the plugin
    /// whose Query this is; every one must be in the snapshot, and nothing else.
    pub(crate) fn decode(
        snapshot: &QuerySettingsSnapshotV1,
        declared: &[DeclaredQuerySetting],
    ) -> Result<Self, &'static str> {
        let mut memory_limit_mib = None;
        let mut disk_spill = None;
        let mut target_partitions = None;
        let mut executor_threads = None;
        let mut batch_size = None;
        let mut plugin_values = vec![None; declared.len()];
        for value in &snapshot.values {
            match value {
                QuerySettingValueV1::NullableInteger { key, value }
                    if key == "queryEngine.memoryLimitMib" =>
                {
                    memory_limit_mib = Some(value.map(|value| value as u64));
                }
                QuerySettingValueV1::Boolean { key, value } if key == "queryEngine.diskSpill" => {
                    disk_spill = Some(*value);
                }
                QuerySettingValueV1::Integer { key, value }
                    if key == "queryEngine.targetPartitions" =>
                {
                    target_partitions = Some(*value as u64);
                }
                QuerySettingValueV1::Integer { key, value }
                    if key == "queryEngine.executorThreads" =>
                {
                    if !(1..=16).contains(value) {
                        return Err("invalid-executor-threads");
                    }
                    executor_threads = Some(*value as u64);
                }
                QuerySettingValueV1::Integer { key, value } if key == "queryEngine.batchSize" => {
                    batch_size = Some(*value as u64);
                }
                QuerySettingValueV1::Boolean { key, value } => {
                    let index = declared
                        .iter()
                        .position(|setting| setting.snapshot_key() == *key)
                        .ok_or("unsupported-query-setting")?;
                    plugin_values[index] = Some(*value);
                }
                _ => return Err("unsupported-query-setting"),
            }
        }
        let mut engine_options = Vec::new();
        for (setting, value) in declared.iter().zip(plugin_values) {
            let value = value.ok_or("missing-plugin-setting")?;
            engine_options.extend(setting.engine_keys.iter().map(|key| (*key, value)));
        }
        Ok(Self {
            memory_limit_mib: memory_limit_mib.ok_or("missing-memory-limit")?,
            disk_spill: disk_spill.ok_or("missing-disk-spill")?,
            target_partitions: target_partitions.ok_or("missing-target-partitions")?,
            executor_threads: executor_threads.ok_or("missing-executor-threads")?,
            batch_size: batch_size.ok_or("missing-batch-size")?,
            engine_options,
            enforce_batch_size_in_joins: false,
        })
    }
}

/// Why a statement never reached execution, or why execution failed.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum QueryFailure {
    /// Parsing, analysis, planning or the read-only admission guard refused it.
    Planning(Option<prisena_format_plugin_contract::OperationDiagnosticV1>),
    Execution(String),
    ResourceExhaustion,
}

/// Run one Query Job of `adapter`'s `declaration`.
pub(crate) fn execute_query_job(
    adapter: &dyn DefaultFormatAdapter,
    declaration: &OperationDeclarationV1,
    query_settings: &[DeclaredQuerySetting],
    mut job: AdapterJob,
    context: JobExecutionContext,
) -> Result<AdapterResult, AdapterFailure> {
    context.check_cancelled()?;
    let query = declaration
        .query
        .as_ref()
        .ok_or_else(|| AdapterFailure::new("queryDeclarationMissing", "query"))?;
    let request = decode::<QueryRequestV1>(&job.private_request, "query")?;
    let session_id = job
        .session_id
        .clone()
        .ok_or_else(|| AdapterFailure::new("missingSession", "query"))?;
    let window_id = job
        .owner
        .window_id
        .clone()
        .ok_or_else(|| AdapterFailure::new("missingOwner", "window"))?;
    let target_kind = job
        .target_kind
        .clone()
        .ok_or_else(|| AdapterFailure::new("missingQueryTarget", "query"))?;
    let engine_settings = job
        .query_settings
        .clone()
        .ok_or_else(|| AdapterFailure::new("querySettingsMissing", "settings"))?;
    validate_query_settings_v1(query, &engine_settings)
        .map_err(|_| AdapterFailure::new("querySettingsInvalid", "settings"))?;
    let mut settings = DataFusionSettings::decode(&engine_settings, query_settings)
        .map_err(|_| AdapterFailure::new("querySettingsInvalid", "settings"))?;
    job.query_resources.get_or_insert_with(|| {
        prisena_format_plugin_contract::QueryResourceSnapshotV1 {
            execution_weight: settings.executor_threads,
            ..Default::default()
        }
    });
    if job
        .query_resources
        .as_ref()
        .is_some_and(|resources| resources.execution_weight != settings.executor_threads)
    {
        return Err(AdapterFailure::new("querySettingsInvalid", "settings"));
    }
    // A Cartesian join may otherwise emit one enormous intermediate batch,
    // keeping the executor from observing this Job's cancellation token.
    settings.enforce_batch_size_in_joins = true;
    let table = adapter.table_provider(
        &session_id,
        QueryTableRequest {
            window_id,
            source: job.source.clone(),
            credential: job.credential.take(),
            context: context.clone(),
        },
    )?;
    check_metadata_tables(&table.metadata)?;
    let runtime = query_runtime(settings.executor_threads)?;
    #[cfg(feature = "query-test-controls")]
    if let Some(control) = test_controls::TestControl::of(&request.sql) {
        let output = test_controls::run(control, &context, &runtime);
        drop(table);
        drop(runtime);
        return output;
    }

    let facts = QueryTableFacts {
        source_revision: table.source_revision.clone(),
        revision_id: table.revision_id.clone(),
        binding_profile_id: table.binding_profile_id,
    };
    let policy = job.result_policy;
    let retention = ExecutionRetentionLimits {
        rows: usize::try_from(policy.rows).unwrap_or(usize::MAX),
        batch_summaries: usize::try_from(policy.batch_summaries).unwrap_or(usize::MAX),
        cell_characters: usize::try_from(policy.cell_characters).unwrap_or(usize::MAX),
        result_bytes: policy.payload_bytes,
    };
    context.report_progress("execute", 0, Some(2));
    let (planned, output) = runtime.block_on(execute_table_query_with_lifecycle(
        &table,
        &request.sql,
        &job.job_id,
        settings,
        retention,
        QueryExecutionResources {
            memory: job.query_memory.clone(),
            timing: Some(&context),
            runtime_metrics: request.capture_profile.runtime_metrics,
        },
        Some(&context),
    ));
    // Canceling the drain drops its stream future, not its prepared owner.
    // The same root survives that boundary, including execution errors and
    // panics. Retire every plan/context/provider owner before joining nested
    // runtime tasks and the scheduler's authoritative memory/permit check.
    drop(planned);
    drop(table);
    drop(runtime);
    let output = output?;
    context.check_cancelled()?;
    context.report_progress("validate", 1, Some(2));
    let encoding_scope =
        context.diagnostic_scope(prisena_format_worker_runtime::DiagnosticStage::QueryEncode);
    let encoding_started = Instant::now();
    let frame = encode_query_frame(
        output,
        QueryFrameFacts {
            run_id: &job.job_id,
            sql: &request.sql,
            target_revision: &facts.source_revision,
            row_limit: policy.rows,
            cell_character_limit: policy.cell_characters,
            payload_limit_bytes: policy.payload_bytes,
        },
    );
    context.report_timing(WorkerTimingStage::QueryEncode, encoding_started.elapsed());
    if let Some(scope) = encoding_scope {
        scope.finish(frame.is_err());
    }
    let frame = frame?;
    let query_run = run_envelope(&job, query, target_kind, &facts, &frame);
    context.report_progress("complete", 2, Some(2));
    Ok(AdapterResult {
        private_result: frame.bytes,
        published_session_id: None,
        query_run: Some(query_run),
        generation_result: None,
    })
}

/// The tables a plugin registers beside `data` have lowercase SQL names of
/// their own, each named once.
fn check_metadata_tables(tables: &[MetadataTable]) -> Result<(), AdapterFailure> {
    let mut names = BTreeSet::new();
    if tables.len() <= MAX_QUERY_TABLES
        && tables
            .iter()
            .all(|table| valid_query_table_name(table.name) && names.insert(table.name))
    {
        Ok(())
    } else {
        Err(AdapterFailure::new("queryTableInvalid", "query"))
    }
}

#[derive(Default)]
struct QueryExecutionResources<'a> {
    memory: Option<QueryMemoryAccount>,
    timing: Option<&'a JobExecutionContext>,
    /// The Run Input's capture choice; `Collect` unless the request turned it off.
    runtime_metrics: RuntimeMetricsCapture,
}

/// Planning and drain have separate cancellation boundaries. Once planning
/// succeeds, the prepared owner leaves this future even when drain is canceled
/// or panics; the synchronous Job owner retires it before runtime shutdown.
#[allow(clippy::too_many_arguments)]
async fn execute_table_query_with_lifecycle<'a>(
    table: &QueryTable,
    sql: &str,
    run_id: &str,
    settings: DataFusionSettings,
    retention: ExecutionRetentionLimits,
    resources: QueryExecutionResources<'a>,
    cancellation: Option<&JobExecutionContext>,
) -> (
    Option<PlannedTableQuery<'a>>,
    Result<DataFusionQueryOutput, AdapterFailure>,
) {
    let runtime_metrics = resources.runtime_metrics;
    let prepare = AssertUnwindSafe(prepare_query_with_resources_async(
        Arc::clone(&table.provider),
        &table.metadata,
        sql,
        run_id,
        settings,
        retention,
        resources,
    ))
    .catch_unwind();
    let prepared = tokio::select! {
        biased;
        _ = query_cancelled(cancellation) => return (None, Err(AdapterFailure::canceled())),
        prepared = prepare => prepared,
    };
    let mut planned = match unwrap_engine_panic(prepared) {
        Ok(planned) => planned,
        Err(error) => return (None, Err(table_query_failure(table, error))),
    };
    let execution = {
        let drain = AssertUnwindSafe(planned.drain(runtime_metrics)).catch_unwind();
        tokio::select! {
            biased;
            _ = query_cancelled(cancellation) => None,
            execution = drain => Some(unwrap_engine_panic(execution)),
        }
    };
    let output = match execution {
        None => Err(AdapterFailure::canceled()),
        Some(Err(error)) => Err(table_query_failure(table, error)),
        Some(Ok(output)) => {
            // Revision validation remains part of the cancelable execution
            // path, after complete result drainage and stream-future drop.
            tokio::select! {
                biased;
                _ = query_cancelled(cancellation) => Err(AdapterFailure::canceled()),
                revision = table.guard.validate_after_execution() => revision.map(|()| output),
            }
        }
    };
    (Some(planned), output)
}

fn unwrap_engine_panic<T>(
    execution: std::thread::Result<Result<T, QueryFailure>>,
) -> Result<T, QueryFailure> {
    execution.unwrap_or_else(|_| Err(QueryFailure::Execution("the engine panicked".into())))
}

async fn query_cancelled(context: Option<&JobExecutionContext>) {
    if let Some(context) = context {
        context.cancelled().await;
    } else {
        std::future::pending::<()>().await;
    }
}

fn table_query_failure(table: &QueryTable, error: QueryFailure) -> AdapterFailure {
    match error {
        QueryFailure::Planning(diagnostic) => {
            AdapterFailure::new("queryPlanningFailed", "sql").with_diagnostic(diagnostic)
        }
        QueryFailure::ResourceExhaustion => table
            .guard
            .explain_failure("queryMemoryExhausted", "query-memory"),
        QueryFailure::Execution(_) => table
            .guard
            .explain_failure("queryExecutionFailed", "datafusion"),
    }
}

/// Unit-level callers use the same preparation/drain path as production,
/// without a Job cancellation token. No prepared engine owner escapes it.
#[cfg(test)]
async fn execute_table_query(
    table: &QueryTable,
    sql: &str,
    run_id: &str,
    settings: DataFusionSettings,
    retention: ExecutionRetentionLimits,
    resources: QueryExecutionResources<'_>,
) -> Result<DataFusionQueryOutput, AdapterFailure> {
    let (planned, output) = execute_table_query_with_lifecycle(
        table, sql, run_id, settings, retention, resources, None,
    )
    .await;
    drop(planned);
    output
}

#[cfg(test)]
pub(crate) async fn execute_query_async(
    provider: Arc<dyn TableProvider>,
    metadata: &[MetadataTable],
    sql: &str,
    run_id: &str,
    settings: DataFusionSettings,
    retention: ExecutionRetentionLimits,
) -> Result<DataFusionQueryOutput, QueryFailure> {
    let runtime_metrics = RuntimeMetricsCapture::Collect;
    let mut planned = prepare_query_with_resources_async(
        provider,
        metadata,
        sql,
        run_id,
        settings,
        retention,
        QueryExecutionResources::default(),
    )
    .await?;
    planned.drain(runtime_metrics).await
}

/// All engine owners remain beside the exact executed root. The successful
/// V2 capture is still performed inside `drain`; this owner makes no terminal
/// quiescence or complete Run Evidence claim.
struct PlannedTableQuery<'a> {
    planned: PlannedRun,
    context: SessionContext,
    diagnostics: QueryExecutionDiagnostics<'a>,
    observed_engine_options: Vec<ObservedEngineOption>,
    tables: Vec<String>,
}

impl PlannedTableQuery<'_> {
    async fn drain(
        &mut self,
        runtime_metrics: RuntimeMetricsCapture,
    ) -> Result<DataFusionQueryOutput, QueryFailure> {
        let observer = |stage, elapsed| self.diagnostics.observe(stage, elapsed);
        let observer: Option<&ExecutionTimingObserver<'_>> =
            self.diagnostics.timing.map(|_| &observer as _);
        let boundary = |event| self.diagnostics.boundary(event);
        let boundaries: Option<&prisena_query::ExecutionBoundaryObserver> =
            self.diagnostics.timing.map(|_| &boundary as _);
        let execution = self
            .planned
            .drain(
                self.context.task_ctx(),
                runtime_metrics,
                observer,
                boundaries,
            )
            .await
            .map_err(query_execution_failure)?;
        if let (Some(timing), Some(spill)) = (self.diagnostics.timing, execution.spill) {
            timing.diagnostic_summary(
                prisena_format_worker_runtime::DiagnosticStage::Spill,
                spill.count,
                spill.bytes,
                !spill.complete,
            );
            timing.diagnostic_summary(
                prisena_format_worker_runtime::DiagnosticStage::SpillRows,
                spill.rows,
                0,
                !spill.complete,
            );
        }
        Ok(DataFusionQueryOutput {
            execution,
            observed_engine_options: std::mem::take(&mut self.observed_engine_options),
            tables: std::mem::take(&mut self.tables),
        })
    }
}

fn query_execution_failure(error: prisena_query::ExecutionRunError) -> QueryFailure {
    // Preserve the current public diagnostic classification. The leaf's
    // typed stage remains available on its retained owner for later capture.
    if error.resources_exhausted {
        QueryFailure::ResourceExhaustion
    } else {
        QueryFailure::Execution(error.to_string())
    }
}

struct QueryExecutionDiagnostics<'a> {
    timing: Option<&'a JobExecutionContext>,
    sql_elapsed: Option<std::time::Duration>,
    boundary_scopes: std::sync::Mutex<[Option<prisena_worker_diagnostics::Scope>; 3]>,
}

impl QueryExecutionDiagnostics<'_> {
    fn observe(&self, stage: ExecutionTimingStage, elapsed: std::time::Duration) {
        if let Some(timing) = self.timing {
            let (stage, elapsed) = match stage {
                // Report once with the two actual planning call durations;
                // retained logical snapshots and evidence are not planning.
                ExecutionTimingStage::Planning => (
                    WorkerTimingStage::QueryPlan,
                    self.sql_elapsed.unwrap_or_default().saturating_add(elapsed),
                ),
                ExecutionTimingStage::Execution => (WorkerTimingStage::QueryExecute, elapsed),
                ExecutionTimingStage::Metrics => (WorkerTimingStage::QueryMetrics, elapsed),
            };
            timing.report_timing(stage, elapsed);
        }
    }

    fn boundary(&self, event: prisena_query::ExecutionBoundary) -> bool {
        use prisena_query::{ExecutionBoundary as B, ExecutionTimingStage as T};
        if matches!(event, B::Enabled) {
            return self.timing.is_some_and(|t| t.diagnostics_enabled());
        }
        let (stage, complete) = match event {
            B::Enabled => unreachable!("handled gate"),
            B::Begin(s) => (s, None),
            B::End(s, c) => (s, Some(c)),
        };
        let (index, stage) = match stage {
            T::Planning => (0, prisena_format_worker_runtime::DiagnosticStage::QueryPlan),
            T::Execution => (
                1,
                prisena_format_worker_runtime::DiagnosticStage::QueryExecute,
            ),
            T::Metrics => (
                2,
                prisena_format_worker_runtime::DiagnosticStage::QueryMetrics,
            ),
        };
        let Some(timing) = self.timing else {
            return false;
        };
        if let Some(complete) = complete {
            let scope = self
                .boundary_scopes
                .lock()
                .ok()
                .and_then(|mut s| s[index].take());
            if let Some(scope) = scope {
                let current = scope.is_current();
                scope.finish(!complete);
                if !current && timing.diagnostics_enabled() {
                    timing.diagnostic_missing_begin(stage);
                }
            } else if timing.diagnostics_enabled() {
                timing.diagnostic_missing_begin(stage);
            }
        } else {
            if !timing.diagnostics_enabled() {
                return false;
            }
            let scope = timing.diagnostic_scope(stage);
            if let Ok(mut s) = self.boundary_scopes.lock() {
                s[index] = scope;
            }
        }
        true
    }
}

async fn prepare_query_with_resources_async<'a>(
    provider: Arc<dyn TableProvider>,
    metadata: &[MetadataTable],
    sql: &str,
    run_id: &str,
    settings: DataFusionSettings,
    retention: ExecutionRetentionLimits,
    resources: QueryExecutionResources<'a>,
) -> Result<PlannedTableQuery<'a>, QueryFailure> {
    let QueryExecutionResources { memory, timing, .. } = resources;
    let context = build_context_with_resources(&settings, memory).map_err(|error| {
        QueryFailure::Execution(format!("Could not configure DataFusion: {error}"))
    })?;
    let registered = std::iter::once(("data", provider))
        .chain(
            metadata
                .iter()
                .map(|table| (table.name, Arc::clone(&table.provider))),
        )
        .map(|(name, provider)| {
            context.register_table(name, provider).map_err(|error| {
                QueryFailure::Execution(format!("Could not register the table {name}: {error}"))
            })?;
            Ok(name)
        })
        .collect::<Result<Vec<_>, QueryFailure>>()?;
    // DDL, DML and statements (SET, transactions) are refused before
    // planning completes; DataFusion also accepts only one statement.
    let options = SQLOptions::new()
        .with_allow_ddl(false)
        .with_allow_dml(false)
        .with_allow_statements(false);
    let sql_scope = timing.and_then(|t| {
        t.diagnostic_scope(prisena_format_worker_runtime::DiagnosticStage::QueryPlan)
    });
    let sql_started = timing.map(|_| Instant::now());
    let planned = context.sql_with_options(sql, options).await;
    let sql_elapsed = sql_started.map(|started| started.elapsed());
    let dataframe = planned.map_err(|error| {
        if let (Some(timing), Some(elapsed)) = (timing, sql_elapsed) {
            timing.report_timing(WorkerTimingStage::QueryPlan, elapsed);
        }
        QueryFailure::Planning(public_planning_diagnostic(&error))
    })?;
    if let Some(scope) = sql_scope {
        scope.finish(false);
    }
    let tables = tables_read(&context, dataframe.logical_plan(), &registered);
    let observed_engine_options = observe_engine_options(&context);
    let cooperation = if settings.enforce_batch_size_in_joins {
        ExecutionCooperation::CrossJoins
    } else {
        ExecutionCooperation::EngineDefault
    };
    let diagnostics = QueryExecutionDiagnostics {
        timing,
        sql_elapsed,
        boundary_scopes: std::sync::Mutex::new(std::array::from_fn(|_| None)),
    };
    let planned = {
        let observer = |stage, elapsed| diagnostics.observe(stage, elapsed);
        let observer: Option<&ExecutionTimingObserver<'_>> = timing.map(|_| &observer as _);
        let boundary = |event| diagnostics.boundary(event);
        let boundaries: Option<&prisena_query::ExecutionBoundaryObserver> =
            timing.map(|_| &boundary as _);
        prisena_query::prepare_datafusion_run(
            dataframe,
            run_id,
            retention,
            cooperation,
            observer,
            boundaries,
        )
        .await
        .map_err(query_execution_failure)?
    };
    Ok(PlannedTableQuery {
        context,
        planned,
        diagnostics,
        observed_engine_options,
        tables,
    })
}

/// The `registered` Session tables `plan` scans, subqueries included, in
/// registration order. A scan of another catalog's or schema's table, such
/// as `information_schema.tables`, is not one of them.
fn tables_read(context: &SessionContext, plan: &LogicalPlan, registered: &[&str]) -> Vec<String> {
    let state = context.state();
    let catalog = &state.config_options().catalog;
    let mut read = BTreeSet::new();
    let _ = plan.apply_with_subqueries(|node| {
        if let LogicalPlan::TableScan(scan) = node {
            let table = scan
                .table_name
                .clone()
                .resolve(&catalog.default_catalog, &catalog.default_schema);
            if *table.catalog == *catalog.default_catalog
                && *table.schema == *catalog.default_schema
            {
                read.insert(table.table.to_string());
            }
        }
        Ok(TreeNodeRecursion::Continue)
    });
    registered
        .iter()
        .filter(|name| read.contains(**name))
        .map(|name| (*name).to_owned())
        .collect()
}

/// Only parser/schema leaves describe SQL and schema already visible to the
/// caller. Never forward arbitrary Plan strings, Context text, backtraces,
/// IO, object-store or External errors. In particular a diagnostic wrapper's
/// prose is not an authorization to expose its underlying failure.
fn public_planning_diagnostic(
    error: &datafusion::common::DataFusionError,
) -> Option<prisena_format_plugin_contract::OperationDiagnosticV1> {
    use datafusion::common::DataFusionError;
    use prisena_format_plugin_contract::{OperationDiagnosticV1, OperationFailureStage};
    let mut error = error;
    for _ in 0..16 {
        let message = match error {
            DataFusionError::SQL(source, _) => source.to_string(),
            DataFusionError::SchemaError(source, _) => source.to_string(),
            DataFusionError::Context(_, source) | DataFusionError::Diagnostic(_, source) => {
                error = source;
                continue;
            }
            DataFusionError::Shared(source) => {
                error = source;
                continue;
            }
            DataFusionError::Collection(sources) if sources.len() == 1 => {
                error = &sources[0];
                continue;
            }
            _ => return None,
        };
        return OperationDiagnosticV1::public_message(OperationFailureStage::Planning, &message);
    }
    None
}

/// The facts one Query frame restates besides the execution itself.
struct QueryFrameFacts<'a> {
    run_id: &'a str,
    sql: &'a str,
    target_revision: &'a str,
    row_limit: u64,
    cell_character_limit: u64,
    payload_limit_bytes: u64,
}

/// One encoded Query frame and the retained counts its envelope restates.
pub(crate) struct QueryFrame {
    pub bytes: Vec<u8>,
    total_rows: u64,
    retained_rows: u64,
    total_batches: u64,
    retained_batch_summaries: u64,
    columns: u64,
    plan_artifacts: u64,
}

/// Build the header, trim trailing rows until header and rows fit the Job's
/// payload allowance together, and assemble the frame.
fn encode_query_frame(
    mut output: DataFusionQueryOutput,
    facts: QueryFrameFacts<'_>,
) -> Result<QueryFrame, AdapterFailure> {
    let header = |output: &DataFusionQueryOutput| {
        let execution = &output.execution;
        encode_header(&QueryRunResultHeaderV2 {
            schema_version: QUERY_RUN_RESULT_SCHEMA_V2,
            run_id: facts.run_id,
            sql: facts.sql,
            target_revision: facts.target_revision,
            tables: &output.tables,
            engine_version: datafusion::DATAFUSION_VERSION,
            plan_evidence: &execution.plan_evidence,
            columns: &execution.columns,
            batches: &execution.batches,
            observed_engine_options: &output.observed_engine_options,
            coverage: QueryRunCoverage {
                total_rows: execution.total_rows,
                retained_rows: execution.retained.rows,
                total_batches: execution.total_batches as u64,
                retained_batch_summaries: execution.batches.len() as u64,
                row_limit: facts.row_limit,
                cell_character_limit: facts.cell_character_limit,
                truncated_cells: execution.retained.truncated_cells,
                payload_limit_bytes: facts.payload_limit_bytes,
                row_limited: execution.retained.row_limited,
                byte_limited: execution.retained.byte_limited,
            },
        })
    };
    // The header only shrinks when rows are trimmed (fewer digits, `true` is
    // shorter than `false`), so its first encoding bounds the final one.
    let first = header(&output)?;
    let allowance = body_allowance(&first, facts.payload_limit_bytes)
        .ok_or_else(|| AdapterFailure::new("resultTooLarge", "result"))?;
    let fits = output
        .execution
        .retained
        .trim_to(allowance)
        .map_err(|_| AdapterFailure::new("privateResult", "arrow"))?;
    if !fits {
        return Err(AdapterFailure::new("resultTooLarge", "result"));
    }
    let header = header(&output)?;
    let stream = output
        .execution
        .retained
        .encode()
        .map_err(|_| AdapterFailure::new("privateResult", "arrow"))?;
    let bytes = encode_frame(&header, &stream, facts.payload_limit_bytes)?;
    let execution = &output.execution;
    Ok(QueryFrame {
        bytes,
        total_rows: execution.total_rows,
        retained_rows: execution.retained.rows,
        total_batches: execution.total_batches as u64,
        retained_batch_summaries: execution.batches.len() as u64,
        columns: execution.columns.len() as u64,
        plan_artifacts: execution.retained_plan_artifacts() as u64,
    })
}

struct QueryTableFacts {
    source_revision: String,
    revision_id: String,
    binding_profile_id: &'static str,
}

fn run_envelope(
    job: &AdapterJob,
    query: &QueryImplementationDeclarationV1,
    target_kind: prisena_format_plugin_contract::InspectionTargetKindV1,
    table: &QueryTableFacts,
    frame: &QueryFrame,
) -> QueryRunEnvelopeV1 {
    QueryRunEnvelopeV1 {
        schema_version: QUERY_RUN_ENVELOPE_SCHEMA_V1.into(),
        run_id: job.job_id.clone(),
        function_id: job.function_id.clone(),
        worker: QueryWorkerBindingV1 {
            worker_group_id: job.worker_group_id.clone(),
            process_epoch: job.process_epoch.clone(),
            operation_key: job.operation_key.clone(),
        },
        target: QueryTargetBindingV1 {
            target_kind,
            private_binding_schema: query_profile_identity(table.binding_profile_id),
            revision: table.revision_id.clone(),
        },
        engine: QueryEngineBindingV1 {
            engine_id: query.engine_id.clone(),
            version: QueryEngineVersionV1::Available {
                version: datafusion::DATAFUSION_VERSION.into(),
            },
            execution_locus: query.execution_locus,
        },
        job_policy_revision: job.policy_revision.clone(),
        job_policy: job.job_policy,
        admission_policy_revision: job.admission_policy_revision.clone(),
        resources: job.query_resources.clone().unwrap_or_default(),
        settings: job
            .query_settings
            .clone()
            .expect("validated before execution"),
        result_coverage: QueryResultCoverageV1 {
            total_rows: frame.total_rows,
            retained_rows: frame.retained_rows,
            total_batches: frame.total_batches,
            retained_batch_summaries: frame.retained_batch_summaries,
            total_cells: frame.total_rows.saturating_mul(frame.columns),
            retained_cells: frame.retained_rows.saturating_mul(frame.columns),
            total_plan_artifacts: frame.plan_artifacts,
            retained_plan_artifacts: frame.plan_artifacts,
            cell_character_limit: job.result_policy.cell_characters,
            result_payload_bytes: frame.bytes.len() as u64,
            result_payload_limit_bytes: job.result_policy.payload_bytes,
            complete_execution: true,
        },
        evidence: query
            .evidence
            .iter()
            .map(|item| QueryEvidenceOutcomeV1 {
                kind: item.kind,
                profile: item.profile.clone(),
                execution_binding: item.execution_binding,
                availability: QueryEvidenceAvailabilityV1::Available,
                reason: None,
            })
            .collect(),
    }
}

#[cfg(test)]
fn build_context(settings: &DataFusionSettings) -> datafusion::error::Result<SessionContext> {
    build_context_with_resources(settings, None)
}

fn build_context_with_resources(
    settings: &DataFusionSettings,
    memory: Option<QueryMemoryAccount>,
) -> datafusion::error::Result<SessionContext> {
    let mut config = SessionConfig::new()
        .with_batch_size(settings.batch_size as usize)
        .with_enforce_batch_size_in_joins(settings.enforce_batch_size_in_joins)
        .with_information_schema(true);
    if settings.target_partitions > 0 {
        config = config.with_target_partitions(settings.target_partitions as usize);
    }
    let options = config.options_mut();
    for (key, value) in &settings.engine_options {
        options.set(key, if *value { "true" } else { "false" })?;
    }
    options.execution.enable_recursive_ctes = false;

    let mut runtime = RuntimeEnvBuilder::new();
    if let Some(memory_limit_mib) = settings.memory_limit_mib {
        let bytes = usize::try_from(memory_limit_mib)
            .unwrap_or(usize::MAX)
            .saturating_mul(BYTES_PER_MEBIBYTE);
        runtime = runtime.with_memory_limit(bytes, 1.0);
    }
    if let Some(account) = memory {
        let local = runtime.memory_pool.take().unwrap_or_else(|| {
            Arc::new(datafusion::execution::memory_pool::UnboundedMemoryPool::default())
        });
        runtime = runtime.with_memory_pool(Arc::new(crate::query_memory::QueryMemoryPool::new(
            local, account,
        )));
    }
    if !settings.disk_spill {
        runtime = runtime.with_disk_manager_builder(
            DiskManagerBuilder::default().with_mode(DiskManagerMode::Disabled),
        );
    } else if let Some(scratch) = prisena_format_worker_runtime::scratch_directory() {
        // A confined Worker spills only into its own scratch directory
        // (ADR-0167).
        runtime = runtime.with_disk_manager_builder(
            DiskManagerBuilder::default()
                .with_mode(DiskManagerMode::Directories(vec![scratch.to_owned()])),
        );
    }
    Ok(SessionContext::new_with_config_rt(
        config,
        Arc::new(runtime.build()?),
    ))
}

fn observe_engine_options(context: &SessionContext) -> Vec<ObservedEngineOption> {
    let state = context.state();
    let mut options = state
        .config()
        .options()
        .entries()
        .into_iter()
        .map(|entry| ObservedEngineOption {
            key: entry.key,
            value: entry.value,
            description: entry.description.to_owned(),
        })
        .collect::<Vec<_>>();
    options.sort_by(|left, right| left.key.cmp(&right.key));
    options
}

/// Deterministic Query controls for cancellation and failure acceptance.
/// They exist only in a Worker built with `query-test-controls`, which only
/// development build configurations (`testControls: true`) enable; the
/// shipping default never compiles them. A control is honoured only as the
/// leading comment of an accepted statement, after the plugin bound its
/// Session table and before any row is read; neither publishes a Run.
#[cfg(feature = "query-test-controls")]
mod test_controls {
    use std::time::Duration;

    use prisena_format_worker_runtime::{AdapterFailure, AdapterResult, JobExecutionContext};

    pub(crate) const HOLD_DIRECTIVE: &str = "/* prisena-test:hold */";
    pub(crate) const FAIL_DIRECTIVE: &str = "/* prisena-test:fail */";
    /// A forgotten hold ends on its own instead of pinning an execution slot.
    const MAXIMUM_HOLD: Duration = Duration::from_secs(120);

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(crate) enum TestControl {
        HoldUntilCanceled,
        Fail,
    }

    impl TestControl {
        pub(crate) fn of(sql: &str) -> Option<Self> {
            let sql = sql.trim_start();
            if sql.starts_with(HOLD_DIRECTIVE) {
                Some(Self::HoldUntilCanceled)
            } else if sql.starts_with(FAIL_DIRECTIVE) {
                Some(Self::Fail)
            } else {
                None
            }
        }
    }

    pub(crate) fn run(
        control: TestControl,
        context: &JobExecutionContext,
        runtime: &tokio::runtime::Runtime,
    ) -> Result<AdapterResult, AdapterFailure> {
        match control {
            TestControl::HoldUntilCanceled => {
                // Acknowledge the phase first so a test observes a running
                // Job before it cancels.
                context.report_progress("hold", 0, None);
                runtime.block_on(async {
                    tokio::select! {
                        biased;
                        _ = context.cancelled() => Err(AdapterFailure::canceled()),
                        _ = tokio::time::sleep(MAXIMUM_HOLD) => {
                            Err(AdapterFailure::new("queryHoldExpired", "query"))
                        }
                    }
                })
            }
            TestControl::Fail => {
                context.report_progress("fail", 0, None);
                Err(AdapterFailure::new("queryInjectedFailure", "query"))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datafusion::arrow::array::{StringArray, UInt64Array};
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::arrow::record_batch::RecordBatch;
    use datafusion::datasource::MemTable;
    use prisena_format_plugin_contract::{QueryProfileIdentityV1, Sha256Digest};
    use prisena_plugin_sdk::adapter::RetainedTable;

    fn settings() -> QuerySettingsSnapshotV1 {
        QuerySettingsSnapshotV1 {
            schema: QueryProfileIdentityV1 {
                profile_id: "settings.datafusion.lifecycle.v1".into(),
                sha256: Sha256Digest("1".repeat(64)),
            },
            values: vec![
                QuerySettingValueV1::NullableInteger {
                    key: "queryEngine.memoryLimitMib".into(),
                    value: None,
                },
                QuerySettingValueV1::Boolean {
                    key: "queryEngine.diskSpill".into(),
                    value: true,
                },
                QuerySettingValueV1::Integer {
                    key: "queryEngine.targetPartitions".into(),
                    value: 1,
                },
                QuerySettingValueV1::Integer {
                    key: "queryEngine.executorThreads".into(),
                    value: 1,
                },
                QuerySettingValueV1::Integer {
                    key: "queryEngine.batchSize".into(),
                    value: 512,
                },
                QuerySettingValueV1::Boolean {
                    key: "queryEngine.parquetPushdownFilters".into(),
                    value: false,
                },
            ],
        }
    }

    #[test]
    fn executor_threads_are_required_bounded_and_frozen() {
        let old = settings();
        let frozen = DataFusionSettings::decode(&old, &[PUSHDOWN]).unwrap();
        assert_eq!(frozen.executor_threads, 1);
        let mut next = old.clone();
        let change = |snapshot: &mut QuerySettingsSnapshotV1, k| {
            for value in &mut snapshot.values {
                if let QuerySettingValueV1::Integer { key, value } = value
                    && key == "queryEngine.executorThreads"
                {
                    *value = k;
                }
            }
        };
        for k in [2, 4, 16] {
            change(&mut next, k);
            assert_eq!(
                DataFusionSettings::decode(&next, &[PUSHDOWN])
                    .unwrap()
                    .executor_threads,
                k as u64
            );
            assert_eq!(frozen.executor_threads, 1);
            assert_eq!(old, settings());
        }
        for k in [-1, 0, 17] {
            change(&mut next, k);
            assert_eq!(
                DataFusionSettings::decode(&next, &[PUSHDOWN]),
                Err("invalid-executor-threads")
            );
        }
        next.values
            .retain(|value| value.key() != "queryEngine.executorThreads");
        assert_eq!(
            DataFusionSettings::decode(&next, &[PUSHDOWN]),
            Err("missing-executor-threads")
        );
    }

    /// A plugin-declared setting as the Parquet plugin declares its filter
    /// pushdown.
    const PUSHDOWN: DeclaredQuerySetting = DeclaredQuerySetting {
        key: "parquetPushdownFilters",
        display_name: "Parquet filter pushdown",
        default: false,
        engine_keys: &[
            "datafusion.execution.parquet.pushdown_filters",
            "datafusion.execution.parquet.reorder_filters",
        ],
    };

    fn execute(
        provider: Arc<dyn TableProvider>,
        sql: &str,
        retention: ExecutionRetentionLimits,
    ) -> Result<DataFusionQueryOutput, QueryFailure> {
        execute_beside(provider, &[], sql, retention)
    }

    fn execute_beside(
        provider: Arc<dyn TableProvider>,
        metadata: &[MetadataTable],
        sql: &str,
        retention: ExecutionRetentionLimits,
    ) -> Result<DataFusionQueryOutput, QueryFailure> {
        current_thread_runtime("test")
            .unwrap()
            .block_on(execute_query_async(
                provider,
                metadata,
                sql,
                "run-test",
                DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap(),
                retention,
            ))
    }

    /// A metadata table `facts` of `rows` rows, counting the times a plan
    /// built it.
    fn facts(rows: u64) -> (MetadataTable, Arc<std::sync::atomic::AtomicUsize>) {
        let builds = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::UInt64, false)]));
        let table = {
            let builds = Arc::clone(&builds);
            let schema = Arc::clone(&schema);
            RetainedTable::new(Arc::clone(&schema), move || {
                builds.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                RecordBatch::try_new(
                    Arc::clone(&schema),
                    vec![Arc::new(UInt64Array::from((0..rows).collect::<Vec<_>>()))],
                )
            })
        };
        (
            MetadataTable {
                name: "facts",
                provider: Arc::new(table),
            },
            builds,
        )
    }

    #[test]
    fn metadata_tables_are_read_beside_data_and_named_by_the_run() {
        let (table, builds) = facts(4);
        let tables = [table];
        let run = |sql: &str| {
            execute_beside(
                numbers(3),
                &tables,
                sql,
                ExecutionRetentionLimits::managed_defaults(8),
            )
            .unwrap()
        };
        let output = run("select count(*) from data");
        assert_eq!(output.tables, ["data"]);
        assert_eq!(builds.load(std::sync::atomic::Ordering::SeqCst), 0);

        let output =
            run("select count(*) as matched from facts f where f.id in (select id from data)");
        assert_eq!(output.tables, ["data", "facts"]);
        assert_eq!(builds.load(std::sync::atomic::Ordering::SeqCst), 1);
        let matched = output.execution.retained.batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int64Array>()
            .unwrap()
            .value(0);
        assert_eq!(matched, 3);

        assert_eq!(
            run("with t as (select * from facts) select * from t").tables,
            ["facts"]
        );
        assert!(run("select 1").tables.is_empty());
        let catalog = run(
            "select table_name from information_schema.tables where table_schema = 'public' order by table_name",
        );
        assert!(catalog.tables.is_empty());
        assert_eq!(catalog.execution.total_rows, 2);
    }

    /// A decoder that panics on malformed bytes, as parquet-rs does on some,
    /// fails the Query as an engine failure instead of unwinding the Job.
    #[test]
    fn real_resource_exhaustion_preserves_recorded_source_failure_priority_and_zero_cleanup() {
        struct Guard(bool);
        impl prisena_plugin_sdk::adapter::QueryTableGuard for Guard {
            fn validate_after_execution(&self) -> prisena_plugin_sdk::adapter::GuardFuture<'_> {
                Box::pin(async { Ok(()) })
            }
            fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
                if self.0 {
                    AdapterFailure::new("sourceChanged", "source")
                } else {
                    AdapterFailure::new(code, subject)
                }
            }
        }
        for source_changed in [false, true] {
            let ledger = Arc::new(prisena_format_worker_runtime::QueryMemoryLedger::default());
            ledger.activate(Some(32)).unwrap();
            let memory = ledger.open("resource-failure").unwrap();
            let table = QueryTable {
                provider: numbers(1024),
                metadata: vec![],
                source_revision: "revision-1".into(),
                revision_id: "revision-1".into(),
                binding_profile_id: "target.test.v1",
                guard: Arc::new(Guard(source_changed)),
            };
            let mut engine = DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap();
            engine.disk_spill = false;
            let outcome = current_thread_runtime("test")
                .unwrap()
                .block_on(execute_table_query(
                    &table,
                    "SELECT * FROM data ORDER BY label DESC",
                    "run-memory",
                    engine,
                    ExecutionRetentionLimits::managed_defaults(8),
                    QueryExecutionResources {
                        memory: Some(memory.clone()),
                        timing: None,
                        ..Default::default()
                    },
                ));
            let failure = outcome
                .err()
                .expect("the actual Sort cannot reserve 32 bytes");
            assert_eq!(
                failure,
                if source_changed {
                    AdapterFailure::new("sourceChanged", "source")
                } else {
                    AdapterFailure::new("queryMemoryExhausted", "query-memory")
                }
            );
            memory.verify_zero().unwrap();
            memory.close().unwrap();
        }
    }

    #[test]
    fn prepared_query_owner_survives_success_or_execution_error_until_explicit_retirement() {
        for succeeds in [true, false] {
            let ledger = Arc::new(prisena_format_worker_runtime::QueryMemoryLedger::default());
            ledger.activate((!succeeds).then_some(32)).unwrap();
            let memory = ledger.open("retained-query-owner").unwrap();
            let table = QueryTable {
                provider: numbers(1024),
                metadata: vec![],
                source_revision: "revision-1".into(),
                revision_id: "revision-1".into(),
                binding_profile_id: "target.test.v1",
                guard: Arc::new(prisena_plugin_sdk::adapter::UnguardedTable),
            };
            let mut engine = DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap();
            engine.disk_spill = false;
            let runtime = query_runtime(engine.executor_threads).unwrap();
            let (owner, outcome) = runtime.block_on(execute_table_query_with_lifecycle(
                &table,
                if succeeds {
                    "SELECT COUNT(*) FROM data a JOIN data b ON a.id = b.id"
                } else {
                    "SELECT * FROM data ORDER BY label DESC"
                },
                "run-owner",
                engine,
                ExecutionRetentionLimits::managed_defaults(8),
                QueryExecutionResources {
                    memory: Some(memory.clone()),
                    ..Default::default()
                },
                None,
            ));
            let owner = owner.expect("a prepared owner survives either drain outcome");
            assert!(owner.planned.started());
            assert_eq!(
                owner.planned.stage(),
                if succeeds {
                    prisena_query::ExecutionRunStage::Succeeded
                } else {
                    prisena_query::ExecutionRunStage::Failed
                }
            );
            if succeeds {
                assert_eq!(outcome.unwrap().execution.total_rows, 1);
                assert!(
                    ledger.usage().reserved > 0,
                    "the retained HashJoin root still owns its build-side reservation"
                );
                assert!(ledger.usage().registrations > 0);
            } else {
                assert_eq!(
                    outcome.err().unwrap(),
                    AdapterFailure::new("queryMemoryExhausted", "query-memory")
                );
            }
            drop(owner);
            drop(table);
            drop(runtime);
            memory.verify_zero().unwrap();
            memory.close().unwrap();
            assert_eq!(ledger.usage().accounts, 0);
            assert_eq!(ledger.usage().registrations, 0);
            assert!(!ledger.usage().fault);
        }
    }

    #[test]
    fn a_panicking_table_fails_the_query_like_any_engine_failure() {
        let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::UInt64, false)]));
        let table = QueryTable {
            provider: numbers(1),
            metadata: vec![MetadataTable {
                name: "broken",
                provider: Arc::new(RetainedTable::new(schema, || {
                    panic!("a decoder invariant broke")
                })),
            }],
            source_revision: "revision-1".into(),
            revision_id: "revision-1".into(),
            binding_profile_id: "target.test.v1",
            guard: Arc::new(prisena_plugin_sdk::adapter::UnguardedTable),
        };
        let failure = current_thread_runtime("test")
            .unwrap()
            .block_on(execute_table_query(
                &table,
                "select count(*) from broken",
                "run-test",
                DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap(),
                ExecutionRetentionLimits::managed_defaults(8),
                QueryExecutionResources::default(),
            ))
            .err()
            .expect("the panic fails the Query");
        assert_eq!(
            failure,
            AdapterFailure::new("queryExecutionFailed", "datafusion")
        );
    }

    #[test]
    fn metadata_tables_have_names_of_their_own() {
        let named = |names: &[&'static str]| {
            names
                .iter()
                .map(|name| MetadataTable {
                    name,
                    provider: numbers(1),
                })
                .collect::<Vec<_>>()
        };
        assert!(check_metadata_tables(&named(&["row_groups", "pages"])).is_ok());
        for names in [
            &["data"][..],
            &["Row_Groups"],
            &["row-groups"],
            &["pages", "pages"],
        ] {
            assert_eq!(
                check_metadata_tables(&named(names)).unwrap_err(),
                AdapterFailure::new("queryTableInvalid", "query"),
                "{names:?}"
            );
        }
    }

    #[test]
    fn a_plugin_setting_assigns_its_declared_engine_keys() {
        let mut snapshot = settings();
        let Some(QuerySettingValueV1::Boolean { value, .. }) = snapshot.values.last_mut() else {
            panic!("the snapshot ends with the plugin's switch");
        };
        *value = true;
        let decoded = DataFusionSettings::decode(&snapshot, &[PUSHDOWN]).unwrap();
        assert_eq!(
            decoded.engine_options,
            [
                ("datafusion.execution.parquet.pushdown_filters", true),
                ("datafusion.execution.parquet.reorder_filters", true),
            ]
        );
        let context = build_context(&decoded).unwrap();
        let options = context.state().config().options().clone();
        assert!(options.execution.parquet.pushdown_filters);
        assert!(options.execution.parquet.reorder_filters);

        // A switch the plugin did not declare, or a declared one the snapshot
        // lacks, is not a settings snapshot of this plugin's Query.
        assert_eq!(
            DataFusionSettings::decode(&snapshot, &[]),
            Err("unsupported-query-setting")
        );
        snapshot.values.pop();
        assert_eq!(
            DataFusionSettings::decode(&snapshot, &[PUSHDOWN]),
            Err("missing-plugin-setting")
        );
    }

    /// The generator checks a key's shape; DataFusion decides whether it is
    /// one of its configuration keys.
    #[test]
    fn every_compiled_plugin_setting_names_datafusion_configuration_keys() {
        for plugin in crate::plugin_factories::COMPILED {
            for setting in plugin.manifest.query_settings {
                for key in setting.engine_keys {
                    let mut config = SessionConfig::new();
                    assert!(
                        config.options_mut().set(key, "true").is_ok(),
                        "{} declares {key}, which DataFusion does not configure",
                        plugin.manifest.id
                    );
                }
            }
        }
    }

    fn numbers(rows: u64) -> Arc<dyn TableProvider> {
        let schema = Arc::new(Schema::new(vec![
            Field::new("id", DataType::UInt64, false),
            Field::new("label", DataType::Utf8, false),
        ]));
        let batch = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![
                Arc::new(UInt64Array::from((0..rows).collect::<Vec<_>>())),
                Arc::new(StringArray::from(
                    (0..rows)
                        .map(|row| format!("label-{row:0>40}"))
                        .collect::<Vec<_>>(),
                )),
            ],
        )
        .unwrap();
        Arc::new(MemTable::try_new(schema, vec![vec![batch]]).unwrap())
    }

    #[test]
    fn planning_diagnostics_never_expose_external_io_context_or_backtraces() {
        use datafusion::common::{Column, DataFusionError, SchemaError};
        let secret = "https://user:password@private.example/key";
        for error in [
            DataFusionError::External(Box::new(std::io::Error::other(secret))),
            DataFusionError::IoError(std::io::Error::other(secret)),
            DataFusionError::Plan(secret.into()),
            DataFusionError::Execution(secret.into()),
            DataFusionError::Internal(secret.into()),
        ] {
            assert!(
                public_planning_diagnostic(&DataFusionError::Context(
                    secret.into(),
                    Box::new(error)
                ))
                .is_none()
            );
        }
        let safe = DataFusionError::SchemaError(
            Box::new(SchemaError::FieldNotFound {
                field: Box::new(Column::from_name("missing")),
                valid_fields: vec![],
            }),
            Box::new(Some(secret.into())),
        );
        let wrapped = DataFusionError::Context(secret.into(), Box::new(safe));
        let detail = public_planning_diagnostic(&wrapped).unwrap();
        assert!(detail.message.contains("missing"));
        assert!(!detail.message.contains(secret));
    }

    #[test]
    fn executes_one_physical_plan_and_observes_the_complete_engine_configuration() {
        let output = execute(
            numbers(3),
            "select sum(id) as total from data",
            ExecutionRetentionLimits::managed_defaults(8),
        )
        .unwrap();
        assert_eq!(output.execution.total_rows, 1);
        let retained = &output.execution.retained;
        assert_eq!(retained.rows, 1);
        let total = retained.batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::UInt64Array>()
            .unwrap();
        assert_eq!(total.value(0), 3);
        assert!(output.observed_engine_options.len() > 100);
        assert!(
            output
                .observed_engine_options
                .iter()
                .all(|option| option.key.starts_with("datafusion."))
        );
    }

    #[test]
    fn read_only_admission_rejects_ddl_dml_statements_and_multiple_statements() {
        let (table, builds) = facts(1);
        let tables = [table];
        for sql in [
            "create table forbidden(x int)",
            "insert into data values (1, 'x')",
            "drop table data",
            "set datafusion.execution.batch_size = 1",
            "select 1; select 2",
            "explain analyze create table forbidden(x int)",
            "insert into facts values (1)",
            "delete from facts",
            "drop table facts",
            "create view forbidden as select * from facts",
        ] {
            let failure = match execute_beside(
                numbers(1),
                &tables,
                sql,
                ExecutionRetentionLimits::managed_defaults(8),
            ) {
                Ok(_) => panic!("{sql} must be refused"),
                Err(failure) => failure,
            };
            assert!(
                matches!(failure, QueryFailure::Planning(_)),
                "{sql}: {failure:?}"
            );
        }
        // A refused statement never built the table it named.
        assert_eq!(builds.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn row_and_byte_bounds_keep_totals_and_trim_the_frame_to_its_allowance() {
        let rows = execute(
            numbers(5_000),
            "select * from data",
            ExecutionRetentionLimits {
                rows: 25,
                batch_summaries: 8,
                cell_characters: 12,
                result_bytes: 1 << 20,
            },
        )
        .unwrap();
        assert_eq!(rows.execution.total_rows, 5_000);
        assert_eq!(rows.execution.retained.rows, 25);
        assert!(rows.execution.retained.row_limited);
        assert_eq!(rows.execution.retained.truncated_cells, 25);

        let bytes = execute(
            numbers(5_000),
            "select * from data",
            ExecutionRetentionLimits {
                rows: 100_000,
                batch_summaries: 8,
                cell_characters: 4_096,
                result_bytes: 1 << 20,
            },
        )
        .unwrap();
        let limit = 96 * 1024;
        let frame = encode_query_frame(
            bytes,
            QueryFrameFacts {
                run_id: "run-test",
                sql: "select * from data",
                target_revision: "revision-1",
                row_limit: 100_000,
                cell_character_limit: 4_096,
                payload_limit_bytes: limit,
            },
        )
        .unwrap();
        assert!(frame.bytes.len() as u64 <= limit);
        let (header, schema, batches) =
            prisena_plugin_sdk::tabular_frame::decode_frame(&frame.bytes);
        assert_eq!(header["schemaVersion"], QUERY_RUN_RESULT_SCHEMA_V2);
        assert_eq!(header["coverage"]["totalRows"], 5_000);
        assert_eq!(header["coverage"]["byteLimited"], true);
        let retained = batches.iter().map(RecordBatch::num_rows).sum::<usize>() as u64;
        assert_eq!(header["coverage"]["retainedRows"], retained);
        assert_eq!(frame.retained_rows, retained);
        assert!(retained > 0 && retained < 5_000);
        assert_eq!(schema.fields().len(), 2);
        assert_eq!(header["columns"][1]["name"], "label");
        assert_eq!(header["tables"], serde_json::json!(["data"]));

        let too_small = execute(
            numbers(1),
            "select * from data",
            ExecutionRetentionLimits::managed_defaults(8),
        )
        .unwrap();
        assert_eq!(
            encode_query_frame(
                too_small,
                QueryFrameFacts {
                    run_id: "run-test",
                    sql: "select * from data",
                    target_revision: "revision-1",
                    row_limit: 8,
                    cell_character_limit: 4_096,
                    payload_limit_bytes: 512,
                },
            )
            .err()
            .unwrap(),
            AdapterFailure::new("resultTooLarge", "result")
        );
    }

    #[test]
    fn execution_failures_are_distinct_from_planning_refusals() {
        let failure = match execute(
            numbers(3),
            "select cast(label as int) from data",
            ExecutionRetentionLimits::managed_defaults(8),
        ) {
            Ok(_) => panic!("an invalid cast of every row must fail"),
            Err(failure) => failure,
        };
        assert!(matches!(failure, QueryFailure::Execution(_)), "{failure:?}");
        let refused = match execute(
            numbers(3),
            "select missing_column from data",
            ExecutionRetentionLimits::managed_defaults(8),
        ) {
            Ok(_) => panic!("an unknown column must be refused"),
            Err(failure) => failure,
        };
        assert!(matches!(refused, QueryFailure::Planning(_)), "{refused:?}");
    }

    #[cfg(feature = "query-test-controls")]
    #[test]
    fn only_a_leading_test_control_changes_query_behaviour() {
        use test_controls::TestControl;
        assert_eq!(
            TestControl::of("  /* prisena-test:hold */ select 1"),
            Some(TestControl::HoldUntilCanceled)
        );
        assert_eq!(
            TestControl::of("/* prisena-test:fail */select 1"),
            Some(TestControl::Fail)
        );
        assert_eq!(TestControl::of("select 1 /* prisena-test:hold */"), None);
        assert_eq!(TestControl::of("select count(*) from data"), None);
    }
}
