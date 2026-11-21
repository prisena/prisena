//! The Worker runtime's Query service (ADR-0155 decision 4).
//!
//! Every `EngineExecution` operation of every plugin runs here: decode the
//! `{sql}` request, validate the Job's frozen DataFusion settings against the
//! operation's Query declaration, register the plugin's admitted Session
//! binding in its declared layout in a fresh `SessionContext`,
//! admit only read-only single statements, execute under the Job's
//! row/batch/cell/payload bounds with cooperative cancellation, let the
//! plugin validate its source Revision after the plan drained, and encode one
//! tabular frame of the Results, one Run Evidence segment of the plan phases
//! and metrics, and the common Run envelope. A plugin supplies only
//! [`DefaultFormatAdapter::query_binding`]; it never sees SQL. The Host sees
//! only the engine-neutral catalog and Run envelope.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::query_planning::plan_read_only_query;
#[cfg(test)]
use crate::query_planning::public_planning_diagnostic;
use crate::query_registration::{BoundQueryBinding, RegisteredTables};
#[cfg(test)]
use crate::query_registration::{check_metadata_tables, register_legacy};
use crate::query_values::{StopQuerySource, with_query_value_owner};
#[cfg(test)]
use datafusion::catalog::TableProvider;
use datafusion::execution::TaskContext;
use datafusion::execution::context::SessionContext;
use datafusion::execution::disk_manager::{DiskManagerBuilder, DiskManagerMode};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use datafusion::prelude::SessionConfig;
use futures_util::FutureExt;
use prisena_format_plugin_contract::DeveloperDetailV1;
use prisena_format_plugin_contract::QueryTableLayoutV1;
use prisena_format_plugin_contract::{
    MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES, MAX_QUERY_EVIDENCE_PLAN_SECTION_MIB,
    OperationDeclarationV1, QUERY_EVIDENCE_CHUNK_BYTES, QUERY_RUN_ENVELOPE_SCHEMA_V1,
    QueryCaptureIncompleteReasonV1, QueryCaptureNotKeptReasonV1, QueryCaptureOutcomeV1,
    QueryEngineBindingV1, QueryEngineVersionV1, QueryEvidenceBudgetV1, QueryEvidenceKindV1,
    QueryEvidenceOutcomeV1, QueryEvidenceSegmentV1, QueryImplementationDeclarationV1,
    QueryPlanPhaseBudgetV1, QueryPlanPhaseNotKeptV1, QueryResultCoverageV1, QueryRunEnvelopeV1,
    QuerySettingValueV1, QuerySettingsSnapshotV1, QueryTargetBindingV1, QueryWorkerBindingV1,
    plan_evidence_availability_v1, runtime_evidence_availability_v1, validate_query_settings_v1,
};
use prisena_format_worker_runtime::UnclassifiedDetailScope;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, EvidenceSegmentParts, EvidenceSegmentWriter,
    EvidenceWriteError, JobExecutionContext, QueryMemoryAccount, QueryRunEvidence,
    SealedEvidenceSegment,
};
use prisena_model::query_result::{
    ObservedEngineOption, QUERY_RUN_RESULT_SCHEMA_V3, QueryCaptureProfileV1, QueryRequestV1,
    QueryRunCoverage, QueryRunResultHeaderV3, RuntimeMetricsCapture,
};
use prisena_model::run_evidence::{
    PlanEvidenceHeadV1, RUN_EVIDENCE_SCHEMA_V1, RUN_PLAN_PHASE_COUNT_V1, RunEvidenceRecordV1,
    RunPlanArtifactV1,
};
use prisena_plugin_sdk::adapter::{DefaultFormatAdapter, QueryTableRequest, WorkerTimingStage};
#[cfg(test)]
use prisena_plugin_sdk::adapter::{MetadataTable, QueryBinding, QueryTable};
use prisena_plugin_sdk::plugin::DeclaredQuerySetting;
#[cfg(test)]
use prisena_plugin_sdk::plugin_support::current_thread_runtime;
use prisena_plugin_sdk::plugin_support::{decode, query_profile_identity, query_runtime};
use prisena_plugin_sdk::tabular_frame::{body_allowance, encode_frame, encode_header};
use prisena_query::ExecutionErrorFormatting;
use prisena_query::run_evidence::FrozenEvidenceCounts;
use prisena_query::segment_plan::{RUN_PLAN_LIMITS, RUN_PLAN_PRODUCER, run_plan_phases};
use prisena_query::terminal_capture::{
    CaptureOutcome, IncompleteReason, NotKeptCause, Quiescence, RunEnd, RuntimeStop,
    TerminalCapture, stop_runtime_within, terminal_barrier_bound,
};
use prisena_query::{
    DrainTotals, ExecutedCaptureRequest, ExecutionBoundary, ExecutionCooperation,
    ExecutionRetentionLimits, ExecutionRunOutput, ExecutionTimingObserver, ExecutionTimingStage,
    PlannedRun, RunOutput,
};

#[cfg(test)]
#[path = "query_catalog_tests.rs"]
mod catalog_tests;

#[cfg(all(test, feature = "plugin-parquet", feature = "query"))]
#[path = "query_runtime_probes.rs"]
pub(crate) mod runtime_probes;

const BYTES_PER_MEBIBYTE: usize = 1024 * 1024;
/// The per-Run budget of unit-level callers that settle without a Job: the
/// default of the Worker Job setting `runMetricsMib` (ADR-0181 decision 4).
#[cfg(test)]
const DEFAULT_RUN_METRICS_BYTES: u64 =
    prisena_format_plugin_contract::DEFAULT_RUN_METRICS_MIB * prisena_format_plugin_contract::MIB;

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
    pub(crate) fn validate_and_decode(
        query: &QueryImplementationDeclarationV1,
        snapshot: &QuerySettingsSnapshotV1,
        declared: &[DeclaredQuerySetting],
    ) -> Result<Self, AdapterFailure> {
        validate_query_settings_v1(query, snapshot).map_err(|error| {
            let explanation = match error.subject {
                "query-settings-json" => "The Query settings could not be encoded",
                "query-setting-value" => "A Query setting violates its declared type or bounds",
                _ => "The Query settings do not match the operation's declaration",
            };
            AdapterFailure::new("querySettingsInvalid", "settings")
                .with_static_developer_detail(explanation)
        })?;
        Self::decode(snapshot, declared).map_err(|reason| {
            AdapterFailure::new("querySettingsInvalid", "settings")
                .with_static_developer_detail(reason)
        })
    }

    /// The engine's own settings and the `declared` settings of the plugin
    /// whose Query this is; every one must be in the snapshot, and nothing else.
    pub(crate) fn decode(
        snapshot: &QuerySettingsSnapshotV1,
        declared: &[DeclaredQuerySetting],
    ) -> Result<Self, &'static str> {
        if declared
            .iter()
            .any(DeclaredQuerySetting::assigns_table_layout_policy)
        {
            return Err("reserved-layout-setting");
        }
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
    UnclassifiedPlanning(DeveloperDetailV1),
    Execution(String),
    UnclassifiedExecution(DeveloperDetailV1),
    ClassifiedExecution(&'static str),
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
    let mut settings =
        DataFusionSettings::validate_and_decode(query, &engine_settings, query_settings)?;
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
    // Binding may perform asynchronous metadata work, so its one actual Query
    // runtime/context/pool must already exist. This synchronous caller is the
    // Worker's blocking adapter thread, outside Runtime::block_on.
    let runtime = query_runtime(settings.executor_threads)?;
    let prepared = runtime
        .block_on(async {
            prepare_query_context_for_layout(
                &settings,
                job.query_memory.clone(),
                query.table_layout,
            )
        })
        .map_err(|error| {
            use datafusion::error::DataFusionError;

            let explanation = match error {
                DataFusionError::Configuration(_) => {
                    "DataFusion could not apply the Query settings"
                }
                DataFusionError::IoError(_) => "A required I/O operation failed during Query setup",
                _ => "DataFusion could not create the Query execution context",
            };
            AdapterFailure::new("queryExecutionFailed", "datafusion")
                .with_static_developer_detail(explanation)
        })?;
    context.check_cancelled()?;
    // Verify the real prepared Task's typed bridge before lending the original
    // Job/account. No new account/Task or replacement runtime is constructed.
    if let Some(account) = &job.query_memory {
        let pool: &dyn std::any::Any = prepared.task_context.memory_pool().as_ref();
        if !pool
            .downcast_ref::<crate::query_memory::QueryMemoryPool>()
            .is_some_and(|pool| pool.is_query_account(account))
        {
            return Err(AdapterFailure::new("queryAccountInvalid", "binding"));
        }
    }
    let credential = job.credential.take();
    let query_job = job
        .query_memory
        .as_ref()
        .map(|_| {
            prisena_plugin_sdk::adapter::OrdinaryQueryJob::borrow(
                &job,
                &context,
                &prepared.task_context,
                &prepared.context.state_ref().read(),
            )
        })
        .transpose()?;
    let binding = adapter.query_binding(
        &session_id,
        QueryTableRequest {
            window_id,
            source: job.source.clone(),
            credential,
            context: context.clone(),
            query_job,
            task_context: &prepared.task_context,
            query_runtime: &runtime,
        },
    )?;
    let source_stop = StopQuerySource::new(&binding);
    let value_owner = source_stop.value_owner();
    let planning_values = value_owner.clone();
    let work = move || {
        // This local drops before the closure's owned runtime/prepared captures on
        // unwind. The independent canonical owner retains values, not this source hold.
        let stop_guard = source_stop;
        let table = BoundQueryBinding::admit(binding, query.table_layout)?;
        #[cfg(all(feature = "query-test-controls", feature = "worker-memory-ceiling"))]
        crate::memory_limit_probe::pressure(&request.sql, &context)?;
        #[cfg(feature = "query-test-controls")]
        test_controls::report_observations(&request.sql);
        #[cfg(feature = "query-test-controls")]
        if let Some(control) = test_controls::TestControl::of(&request.sql) {
            table.guard.request_stop();
            let output = test_controls::run(control, &context, &runtime);
            drop(table);
            drop(prepared);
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
        let attempt = runtime.block_on(execute_table_query_with_lifecycle_owned(
            planning_values,
            prepared,
            &table,
            &request.sql,
            &job.job_id,
            settings,
            retention,
            QueryExecutionResources {
                timing: Some(&context),
                runtime_metrics: request.capture_profile.runtime_metrics,
            },
            Some(&context),
        ));
        let (planned, verdict) = match attempt {
            Ok(attempt) => attempt,
            Err(failure) => {
                // Planning failed or was canceled: nothing executed, so there is
                // no plan owner and no Capture Outcome.
                table.guard.request_stop();
                drop(table);
                drop(runtime);
                return Err(failure);
            }
        };
        // Canceling the drain dropped its stream future, not its prepared owner.
        // Settle that owner outside the runtime: stop the producers within the
        // bound, draw the Executed phase, release every plan, context and
        // provider owner, then freeze. The runtime has stopped completely before
        // the scheduler's memory and permit checks. From here on a cancel stops
        // only the capture of a succeeded Run (ADR-0180 decision 11).
        let run_budget_bytes = job
            .job_policy
            .run_metrics_mib
            .saturating_mul(BYTES_PER_MEBIBYTE as u64);
        // The per-Run budget also counts the segment's head and end (ADR-0181
        // decision 4), so the freeze keeps room for them.
        let head = RunEvidenceHead {
            run_id: &job.job_id,
            sql: &request.sql,
            target_revision: &facts.source_revision,
            capture_profile: request.capture_profile,
        };
        let settled = settle_query_attempt(
            planned,
            verdict,
            table,
            runtime,
            &CaptureSettings {
                budget_bytes: run_budget_bytes.saturating_sub(head.reserved_bytes()),
                cancel_drain: Duration::from_secs(job.job_policy.cancel_drain_seconds),
                cancellation: Some(&context),
            },
        )?;
        // Settlement has stopped and dropped the active provider/runtime. The
        // fallback guard must release its last source hold before IPC encoding;
        // the independent canonical value owner still covers retained arrays.
        drop(stop_guard);
        // Every started Run leaves its Run Evidence segment: its plan phases,
        // and its operator, observation and summary records when its capture
        // kept them (ADR-0181 decision 3). The segment is staged beside the
        // Results of a succeeded Run, and alone for a failed or canceled one.
        // Evidence never decides the Run: plan phases its bounds cannot hold
        // are named not kept, and a segment the staged evidence admits nothing
        // of is stated absent (ADR-0180 decision 11, ADR-0183).
        let writer = context
            .evidence_writer()
            .ok_or_else(|| AdapterFailure::new("runEvidenceUnavailable", "query"))?;
        let SettledQuery {
            verdict,
            execution,
            segment_phases,
            plan_warnings,
            capture,
            observed_engine_options,
            tables,
        } = settled;
        let evidence = |keep: &dyn Fn() -> bool| {
            write_run_evidence(
                &writer,
                &head,
                &RunPlanEvidence {
                    phases: &segment_phases,
                    warnings: &plan_warnings,
                },
                &capture,
                job.job_policy.run_metrics_mib,
                keep,
            )
        };
        let ended = match verdict {
            DrainVerdict::Succeeded => None,
            DrainVerdict::Failed(failure) => Some(failure),
            DrainVerdict::Canceled => Some(AdapterFailure::canceled()),
        };
        if let Some(failure) = ended {
            // A failed or canceled Run keeps its plan phases and any partial
            // metrics as an evidence-only result; it still ends as it ended,
            // with or without them.
            if let Ok(WrittenRunEvidence {
                segment: Some(segment),
                capture,
                counts,
            }) = evidence(&|| true)
            {
                let envelope =
                    run_envelope(&job, query, target_kind, &facts, None, capture, counts);
                let _ = context.stage_run_evidence(QueryRunEvidence {
                    segment,
                    interrupted_run: Some(envelope),
                });
            }
            return Err(failure);
        }
        // The Results come first: what follows them only ever reports what
        // became of the Run's evidence.
        let output = DataFusionQueryOutput {
            execution: execution
                .ok_or_else(|| AdapterFailure::new("queryExecutionFailed", "datafusion"))?,
            observed_engine_options,
            tables,
        };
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
        // A succeeded Run keeps its runtime metrics only at its capture claim,
        // which the reader's cancel races (ADR-0180 decision 11).
        let evidence = evidence(&|| context.keep_run_capture()).map_err(|error| {
            let explanation = match error {
                EvidenceWriteError::RunBudget { .. } => "The Run Evidence metrics budget is spent",
                EvidenceWriteError::StagingFull { .. } => {
                    "The Worker Run Evidence staging limit is full"
                }
                EvidenceWriteError::PlanTooLarge => "The Run Evidence plan phases are too large",
                EvidenceWriteError::HeadAlreadyWritten => {
                    "The Run Evidence segment already has its head"
                }
                EvidenceWriteError::HeadMissing => "The Run Evidence segment has no head",
                EvidenceWriteError::Allocation => {
                    "A complete Run Evidence record could not be staged"
                }
            };
            AdapterFailure::new("runEvidenceUnavailable", "query")
                .with_static_developer_detail(explanation)
        })?;
        drop(capture);
        let query_run = run_envelope(
            &job,
            query,
            target_kind,
            &facts,
            Some(&frame),
            evidence.capture,
            evidence.counts,
        );
        if let Some(segment) = evidence.segment {
            context.stage_run_evidence(QueryRunEvidence {
                segment,
                interrupted_run: None,
            })?;
        }
        context.report_progress("complete", 2, Some(2));
        Ok(AdapterResult {
            private_result: frame.bytes.into(),
            published_session_id: None,
            query_run: Some(query_run),
            generation_result: None,
        })
    };
    with_query_value_owner(value_owner, work)
}

/// What a Run Evidence segment's head restates of its Run (ADR-0181).
struct RunEvidenceHead<'a> {
    run_id: &'a str,
    sql: &'a str,
    target_revision: &'a str,
    capture_profile: QueryCaptureProfileV1,
}

impl RunEvidenceHead<'_> {
    fn record<'a>(&'a self, warnings: &'a [String]) -> RunEvidenceRecordV1<'a> {
        RunEvidenceRecordV1::Head {
            schema_version: RUN_EVIDENCE_SCHEMA_V1,
            run_id: self.run_id,
            sql: self.sql,
            target_revision: self.target_revision,
            engine_version: datafusion::DATAFUSION_VERSION,
            capture_profile: self.capture_profile,
            plan: PlanEvidenceHeadV1 {
                schema_version: 1,
                producer: RUN_PLAN_PRODUCER,
                limits: RUN_PLAN_LIMITS,
                warnings,
            },
        }
    }

    /// The most the head and the end records take of the per-Run budget,
    /// line feeds included: the head with the plan's one possible warning,
    /// and an end record of the widest counts.
    fn reserved_bytes(&self) -> u64 {
        let warnings = [prisena_query::PLAN_INCOMPLETE_WARNING.to_owned()];
        let head =
            serde_json::to_vec(&self.record(&warnings)).map_or(u64::MAX, |head| head.len() as u64);
        let end = serde_json::to_vec(&RunEvidenceRecordV1::End {
            plan_phases: RUN_PLAN_PHASE_COUNT_V1,
            operator_instances: u32::MAX,
            observations: u64::MAX,
            summaries: u64::MAX,
        })
        .map_or(u64::MAX, |end| end.len() as u64);
        head.saturating_add(end).saturating_add(2)
    }
}

/// A settled Run's plan phases, in the executor's order, and the plan
/// evidence's own warnings, which the segment's head restates.
struct RunPlanEvidence<'a> {
    phases: &'a [RunPlanArtifactV1],
    warnings: &'a [String],
}

/// One Run's evidence as its Worker keeps it: the segment the staged
/// evidence admitted (none when it admitted not even the head), and what
/// the Run's envelope states of it and of the capture.
struct WrittenRunEvidence {
    segment: Option<SealedEvidenceSegment>,
    capture: QueryCaptureOutcomeV1,
    counts: QueryEvidenceSegmentV1,
}

/// How many times a segment of the plan phases alone is composed against
/// what the staged evidence admits when other Runs keep taking it first;
/// past this the segment is stated absent.
const MAX_STAGED_EVIDENCE_ATTEMPTS: usize = 8;

/// One composition of a segment: the plan phases it keeps, by position,
/// and why each other phase is not kept.
struct PhaseSelection {
    kept: Vec<usize>,
    not_kept: Vec<QueryPlanPhaseNotKeptV1>,
}

/// Keep the phases of `bytes` (each with its line feed) in order while they
/// fit: the plan phases' own bound (ADR-0183 decision 3) and `room`, what
/// the staged evidence admits besides the rest of the segment. A phase that
/// does not fit is skipped and a later, smaller one may still be kept.
fn select_phases(bytes: &[u64], room: u64, staged_limit_mib: u64) -> PhaseSelection {
    let mut selection = PhaseSelection {
        kept: Vec::new(),
        not_kept: Vec::new(),
    };
    let (mut section, mut staged) = (0_u64, 0_u64);
    for (position, phase) in bytes.iter().enumerate() {
        let budget = if section.saturating_add(*phase) > MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES {
            Some((
                QueryPlanPhaseBudgetV1::PlanPhases,
                MAX_QUERY_EVIDENCE_PLAN_SECTION_MIB,
            ))
        } else if staged.saturating_add(*phase) > room {
            Some((QueryPlanPhaseBudgetV1::StagedEvidence, staged_limit_mib))
        } else {
            None
        };
        match budget {
            Some((budget, budget_mib)) => selection.not_kept.push(QueryPlanPhaseNotKeptV1 {
                phase: position as u32,
                budget,
                budget_mib,
            }),
            None => {
                section += phase;
                staged += phase;
                selection.kept.push(position);
            }
        }
    }
    selection
}

/// Write a settled Run's Run Evidence segment (ADR-0181 decision 3, ADR-0183):
/// its head, the plan phases it keeps, its operator, observation and
/// summary records when its capture kept them, then its end, sealed whole
/// within the per-Run budget, the plan phases' bound and the Worker's
/// staged evidence. Nothing here fails the Run:
///
/// 1. With the metrics its capture kept, every plan phase the plan phases'
///    bound holds, the Executed one naming its operator instances. A
///    succeeded Run then keeps its capture at its claim (`keep`); a cancel
///    that came first leaves it `notKept` (canceled while keeping).
/// 2. Otherwise — staged evidence too full for the metrics, or the cancel —
///    the plan phases alone, no node naming an instance, each kept in order
///    while the plan phases' bound and what the staged evidence admits hold
///    it; a metric section the staged evidence refused is `notKept`
///    (exceeds budget, `stagedEvidence`), never a subset.
/// 3. When the staged evidence admits not even the head and the end, no
///    segment: every phase is stated not kept for it.
///
/// Each phase not kept is named in the envelope's `planPhasesNotKept`. A
/// succeeded Run takes its capture claim (`keep`) exactly once, on every
/// path, once its segment is sealed or found absent: whether it kept
/// metrics, kept none or collected none, a cancel after that claim is
/// answered alike — too late — and one before it stops only the capture.
fn write_run_evidence(
    writer: &EvidenceSegmentWriter,
    head: &RunEvidenceHead<'_>,
    plan: &RunPlanEvidence<'_>,
    capture: &TerminalCapture,
    run_metrics_mib: u64,
    keep: &dyn Fn() -> bool,
) -> Result<WrittenRunEvidence, EvidenceWriteError> {
    let line = |record: &RunEvidenceRecordV1<'_>| {
        serde_json::to_vec(record).map_err(|_| EvidenceWriteError::Allocation)
    };
    let head_line = line(&head.record(plan.warnings))?;
    let staged_mib = || writer.staged_limit_bytes() / BYTES_PER_MEBIBYTE as u64;
    let mut outcome = query_capture_outcome(capture.outcome, run_metrics_mib);
    // The claim, taken once whichever way the segment ends.
    let claim = std::cell::Cell::new(None::<bool>);
    let keep = || match claim.get() {
        Some(kept) => kept,
        None => {
            let kept = keep();
            claim.set(Some(kept));
            kept
        }
    };
    // Each phase as it is written beside the metric section: the Executed
    // one's nodes name their operator instances.
    let linked = plan
        .phases
        .iter()
        .map(|artifact| line(&RunEvidenceRecordV1::PlanPhase { artifact }))
        .collect::<Result<Vec<_>, _>>()?;
    let sizes = |lines: &[Vec<u8>]| {
        lines
            .iter()
            .map(|line| line.len() as u64 + 1)
            .collect::<Vec<_>>()
    };
    let end = |plan_phases: usize, counts: FrozenEvidenceCounts| {
        line(&RunEvidenceRecordV1::End {
            plan_phases: plan_phases as u32,
            operator_instances: counts.operator_instances,
            observations: counts.observations,
            summaries: counts.summaries,
        })
    };
    let written = |segment: Option<SealedEvidenceSegment>,
                   capture: QueryCaptureOutcomeV1,
                   selection: PhaseSelection,
                   counts: FrozenEvidenceCounts| WrittenRunEvidence {
        counts: QueryEvidenceSegmentV1 {
            bytes: segment
                .as_ref()
                .map_or(0, SealedEvidenceSegment::encoded_bytes),
            chunk_bytes: QUERY_EVIDENCE_CHUNK_BYTES,
            chunks: segment
                .as_ref()
                .map_or(0, SealedEvidenceSegment::chunk_count),
            plan_phases: selection.kept.len() as u32,
            operator_instances: counts.operator_instances,
            observations: counts.observations,
            summaries: counts.summaries,
            plan_phases_not_kept: selection.not_kept,
        },
        segment,
        capture,
    };

    // 1. The metric section beside every phase the plan phases' bound holds.
    if let Some(runtime) = capture
        .runtime
        .as_ref()
        .filter(|_| outcome.keeps_runtime_metrics())
    {
        let counts = runtime.counts();
        let selection = select_phases(&sizes(&linked), u64::MAX, staged_mib());
        let end_line = end(selection.kept.len(), counts)?;
        let phases = selection
            .kept
            .iter()
            .map(|position| linked[*position].as_slice())
            .collect::<Vec<_>>();
        let sealed = writer.seal(&EvidenceSegmentParts {
            head: &head_line,
            plan_phases: &phases,
            metrics: runtime.encoded_records(),
            end: &end_line,
        });
        outcome = match sealed {
            Ok(segment) if keep() => return Ok(written(Some(segment), outcome, selection, counts)),
            Ok(segment) => {
                drop(segment);
                QueryCaptureOutcomeV1::NotKept {
                    reason: QueryCaptureNotKeptReasonV1::CanceledWhileKeeping,
                    budget: None,
                    budget_mib: None,
                    at_least_observations: None,
                }
            }
            Err(EvidenceWriteError::StagingFull { limit_bytes }) => not_kept_over_budget(
                QueryEvidenceBudgetV1::StagedEvidence,
                limit_bytes / BYTES_PER_MEBIBYTE as u64,
                counts.observations,
            ),
            Err(EvidenceWriteError::RunBudget { .. }) => not_kept_over_budget(
                QueryEvidenceBudgetV1::RunMetrics,
                run_metrics_mib,
                counts.observations,
            ),
            Err(
                EvidenceWriteError::PlanTooLarge
                | EvidenceWriteError::HeadAlreadyWritten
                | EvidenceWriteError::HeadMissing
                | EvidenceWriteError::Allocation,
            ) => QueryCaptureOutcomeV1::NotKept {
                reason: QueryCaptureNotKeptReasonV1::FreezeFailed,
                budget: None,
                budget_mib: None,
                at_least_observations: None,
            },
        };
    }

    // A capture that kept observations has them to write; one that did
    // not reach step 1 kept nothing after all.
    if outcome.keeps_runtime_metrics() {
        outcome = QueryCaptureOutcomeV1::NotKept {
            reason: QueryCaptureNotKeptReasonV1::FreezeFailed,
            budget: None,
            budget_mib: None,
            at_least_observations: None,
        };
    }

    // 2. The plan phases alone, in what the staged evidence admits. A
    // capture not kept leaves no operator for a node to name.
    let unlinked = plan
        .phases
        .iter()
        .zip(linked)
        .map(|(artifact, linked)| {
            let links = artifact.projections.iter().any(|projection| {
                projection
                    .nodes
                    .iter()
                    .any(|node| node.operator_instance_id.is_some())
            });
            if !links {
                return Ok(linked);
            }
            let mut artifact = artifact.clone();
            for projection in &mut artifact.projections {
                for node in &mut projection.nodes {
                    node.operator_instance_id = None;
                }
            }
            line(&RunEvidenceRecordV1::PlanPhase {
                artifact: &artifact,
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let none = FrozenEvidenceCounts::default();
    let end_line = end(0, none)?;
    let base = head_line.len() as u64 + 1 + end_line.len() as u64 + 1;
    let sizes = sizes(&unlinked);
    for _ in 0..MAX_STAGED_EVIDENCE_ATTEMPTS {
        let Some(room) = writer.staged_room_bytes().checked_sub(base) else {
            break;
        };
        let selection = select_phases(&sizes, room, staged_mib());
        // Every end of 0 to 4 phases is as long as the one budgeted.
        let end_line = end(selection.kept.len(), none)?;
        let phases = selection
            .kept
            .iter()
            .map(|position| unlinked[*position].as_slice())
            .collect::<Vec<_>>();
        match writer.seal(&EvidenceSegmentParts {
            head: &head_line,
            plan_phases: &phases,
            metrics: &[],
            end: &end_line,
        }) {
            Ok(segment) => {
                // Nothing kept is left to stop: the claim only answers a
                // later cancel as it answers one for a Run with metrics.
                keep();
                return Ok(written(Some(segment), outcome, selection, none));
            }
            // Another Run took the room first: compose again in what is left.
            Err(EvidenceWriteError::StagingFull { .. }) => continue,
            Err(error) => return Err(error),
        }
    }

    // 3. Nothing admitted: no segment, every phase not kept for it.
    keep();
    let staged = staged_mib();
    let selection = PhaseSelection {
        kept: Vec::new(),
        not_kept: (0..plan.phases.len())
            .map(|position| QueryPlanPhaseNotKeptV1 {
                phase: position as u32,
                budget: QueryPlanPhaseBudgetV1::StagedEvidence,
                budget_mib: staged,
            })
            .collect(),
    };
    Ok(written(None, outcome, selection, none))
}

fn not_kept_over_budget(
    budget: QueryEvidenceBudgetV1,
    budget_mib: u64,
    at_least_observations: u64,
) -> QueryCaptureOutcomeV1 {
    QueryCaptureOutcomeV1::NotKept {
        reason: QueryCaptureNotKeptReasonV1::ExceedsBudget,
        budget: Some(budget),
        budget_mib: Some(budget_mib),
        at_least_observations: Some(at_least_observations),
    }
}

/// The wire Capture Outcome of the terminal capture (ADR-0180 decision 10).
fn query_capture_outcome(outcome: CaptureOutcome, run_metrics_mib: u64) -> QueryCaptureOutcomeV1 {
    match outcome {
        CaptureOutcome::NotCollected => QueryCaptureOutcomeV1::NotCollected,
        CaptureOutcome::Complete => QueryCaptureOutcomeV1::Complete,
        CaptureOutcome::Incomplete(IncompleteReason::ProducersStillRunning) => {
            QueryCaptureOutcomeV1::Incomplete {
                reason: QueryCaptureIncompleteReasonV1::ProducersStillRunning,
            }
        }
        CaptureOutcome::Partial => QueryCaptureOutcomeV1::Partial,
        CaptureOutcome::NotKept(NotKeptCause::ExceedsBudget {
            at_least_observations,
            ..
        }) => not_kept_over_budget(
            QueryEvidenceBudgetV1::RunMetrics,
            run_metrics_mib,
            at_least_observations,
        ),
        CaptureOutcome::NotKept(NotKeptCause::FreezeFailed) => QueryCaptureOutcomeV1::NotKept {
            reason: QueryCaptureNotKeptReasonV1::FreezeFailed,
            budget: None,
            budget_mib: None,
            at_least_observations: None,
        },
        CaptureOutcome::NotKept(NotKeptCause::CanceledWhileKeeping) => {
            QueryCaptureOutcomeV1::NotKept {
                reason: QueryCaptureNotKeptReasonV1::CanceledWhileKeeping,
                budget: None,
                budget_mib: None,
                at_least_observations: None,
            }
        }
    }
}

/// Created once, before native binding; both planning and execution use it.
struct PreparedQueryContext {
    context: SessionContext,
    task_context: Arc<TaskContext>,
}

#[cfg(test)]
fn prepare_query_context(
    settings: &DataFusionSettings,
    memory: Option<QueryMemoryAccount>,
) -> Result<PreparedQueryContext, QueryFailure> {
    prepare_query_context_for_layout(settings, memory, QueryTableLayoutV1::DataWithMetadata)
        .map_err(|error| {
            QueryFailure::Execution(format!("Could not configure DataFusion: {error}"))
        })
}

fn prepare_query_context_for_layout(
    settings: &DataFusionSettings,
    memory: Option<QueryMemoryAccount>,
    layout: QueryTableLayoutV1,
) -> datafusion::error::Result<PreparedQueryContext> {
    let context = build_context_with_resources(settings, memory, layout)?;
    let task_context = context.task_ctx();
    Ok(PreparedQueryContext {
        context,
        task_context,
    })
}

#[derive(Default)]
struct QueryExecutionResources<'a> {
    timing: Option<&'a JobExecutionContext>,
    /// The Run Input's capture choice; `Collect` unless the request turned it off.
    runtime_metrics: RuntimeMetricsCapture,
}

/// How one drain attempt ended, decided before its capture.
enum DrainVerdict {
    Succeeded,
    Failed(AdapterFailure),
    Canceled,
}

impl DrainVerdict {
    fn end(&self) -> RunEnd {
        match self {
            Self::Succeeded => RunEnd::Succeeded,
            Self::Failed(_) => RunEnd::Failed,
            Self::Canceled => RunEnd::Canceled,
        }
    }
}

/// Planning and drain have separate cancellation boundaries. Planning that
/// fails or is canceled leaves no owner. Once planning succeeds, the
/// prepared owner leaves this future however the drain ended — success,
/// failure, cancel or panic — for the synchronous Job owner to settle.
#[allow(clippy::too_many_arguments)]
async fn execute_table_query_with_lifecycle_owned<'a>(
    value_owner: Option<prisena_query::RetainedValueOwner>,
    prepared: PreparedQueryContext,
    table: &BoundQueryBinding,
    sql: &str,
    run_id: &str,
    settings: DataFusionSettings,
    retention: ExecutionRetentionLimits,
    resources: QueryExecutionResources<'a>,
    cancellation: Option<&JobExecutionContext>,
) -> Result<(PlannedTableQuery<'a>, DrainVerdict), AdapterFailure> {
    // The single early guard getter was captured by the caller. Its independent
    // outer hold spans this future plus complete source/runtime/encoding cleanup;
    // the retainer receives a clone before schema measurement.
    let developer_detail = cancellation.and_then(|context| {
        context.unclassified_detail_scope(table.guard.developer_detail_storage())
    });
    let formatter = |error: &datafusion::error::DataFusionError| {
        execution_developer_text(error, developer_detail)
    };
    let error_formatting = if developer_detail.is_some() {
        ExecutionErrorFormatting::Developer(&formatter)
    } else {
        ExecutionErrorFormatting::Omit
    };
    let prepare = AssertUnwindSafe(prepare_query_with_resources_async(
        value_owner.clone(),
        prepared,
        |context| table.register(context),
        sql,
        run_id,
        settings,
        retention,
        resources,
        developer_detail,
        error_formatting,
    ))
    .catch_unwind();
    let prepared = tokio::select! {
        biased;
        _ = query_cancelled(cancellation) => {
            table.guard.request_stop();
            return Err(AdapterFailure::canceled());
        },
        prepared = prepare => prepared,
    };
    let mut planned = match unwrap_engine_panic(prepared) {
        Ok(planned) => planned,
        Err(error) => {
            table.guard.request_stop();
            return Err(table_query_failure(table, error, developer_detail));
        }
    };
    let execution = {
        let drain = AssertUnwindSafe(planned.drain(error_formatting)).catch_unwind();
        tokio::select! {
            biased;
            _ = query_cancelled(cancellation) => None,
            execution = drain => Some(unwrap_engine_panic(execution)),
        }
    };
    let verdict = match execution {
        None => DrainVerdict::Canceled,
        Some(Err(error)) => {
            // Source diagnostics may need a gate held by another live producer.
            // Deliver its stop/interrupt before waiting for those diagnostics.
            table.guard.request_stop();
            DrainVerdict::Failed(table_query_failure(table, error, developer_detail))
        }
        Some(Ok(_)) => {
            // The Results stand only once the source Revision is confirmed
            // after the drain; a cancel before that cancels the Run.
            tokio::select! {
                biased;
                _ = query_cancelled(cancellation) => DrainVerdict::Canceled,
                revision = table.guard.validate_after_execution() => match revision {
                    Ok(()) => DrainVerdict::Succeeded,
                    Err(failure) => DrainVerdict::Failed(failure),
                },
            }
        }
    };
    table.guard.request_stop();
    Ok((planned, verdict))
}

/// Existing focused executor tests use the same one-getter route. Production
/// keeps its outer original hold through the complete synchronous continuation.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
async fn execute_table_query_with_lifecycle<'a>(
    prepared: PreparedQueryContext,
    table: &BoundQueryBinding,
    sql: &str,
    run_id: &str,
    settings: DataFusionSettings,
    retention: ExecutionRetentionLimits,
    resources: QueryExecutionResources<'a>,
    cancellation: Option<&JobExecutionContext>,
) -> Result<(PlannedTableQuery<'a>, DrainVerdict), AdapterFailure> {
    execute_table_query_with_lifecycle_owned(
        table.guard.retained_value_owner(),
        prepared,
        table,
        sql,
        run_id,
        settings,
        retention,
        resources,
        cancellation,
    )
    .await
}

/// What the terminal capture of one attempt may spend.
struct CaptureSettings<'a> {
    /// The per-Run budget for operator, observation and summary records.
    budget_bytes: u64,
    /// The Job's cancel drain: a canceled Run must return within it.
    cancel_drain: Duration,
    /// The Job's cancellation, which stops a succeeded Run's capture.
    cancellation: Option<&'a JobExecutionContext>,
}

/// Settle a drained attempt in the order ADR-0180 decisions 10–12 require:
/// stop every producer on its runtime within the bound, draw the Executed
/// phase and take the metric inventory with the plan alive, release the
/// plan, its context and its providers, then freeze the values. The runtime
/// has always stopped completely when this returns.
fn settle_query_attempt(
    planned: PlannedTableQuery<'_>,
    verdict: DrainVerdict,
    table: BoundQueryBinding,
    runtime: tokio::runtime::Runtime,
    settings: &CaptureSettings<'_>,
) -> Result<SettledQuery, AdapterFailure> {
    // Body locals drop before parameters on unwind. Retire the attempt's
    // payload/context before the source guard's payment, even if its first stop
    // panics. The canonical value hold was already acquired before planning.
    let source_hold = table;
    let attempt = planned;
    source_hold.guard.request_stop();
    if !attempt.planned.started() {
        // The cancel won before the drain was first polled: nothing ran.
        drop(attempt);
        drop(source_hold);
        drop(runtime);
        return Err(match verdict {
            DrainVerdict::Failed(failure) => failure,
            DrainVerdict::Succeeded | DrainVerdict::Canceled => AdapterFailure::canceled(),
        });
    }
    let end = verdict.end();
    let collect = attempt.runtime_metrics == RuntimeMetricsCapture::Collect;
    let metrics_started = Instant::now();
    attempt
        .diagnostics
        .boundary(ExecutionBoundary::Begin(ExecutionTimingStage::Metrics));
    let stopped_at = attempt.planned.stopped_at().unwrap_or(metrics_started);
    // Off traverses nothing, so its runtime keeps the old order: it is
    // dropped after the plan and providers, below.
    let (runtime, runtime_stop) = if collect {
        let bound = terminal_barrier_bound(settings.cancel_drain);
        (None, Some(stop_runtime_within(runtime, stopped_at + bound)))
    } else {
        (Some(runtime), None)
    };
    let quiescence = runtime_stop
        .as_ref()
        .map_or(Quiescence::Unproven, RuntimeStop::quiescence);
    // A succeeded Run's capture stops when the reader cancels it; an ended
    // Run's capture must finish well inside the Job's cancel drain.
    let capture_deadline = stopped_at + settings.cancel_drain / 4 * 3;
    let late_cancel = || {
        settings
            .cancellation
            .is_some_and(|context| context.check_cancelled().is_err())
    };
    let out_of_time = || Instant::now() >= capture_deadline;
    let stop: &dyn Fn() -> bool = if end == RunEnd::Succeeded {
        &late_cancel
    } else {
        &out_of_time
    };
    let spill = collect && attempt.diagnostics.boundary(ExecutionBoundary::Enabled);
    let captured = attempt.planned.capture_executed(ExecutedCaptureRequest {
        runtime_metrics: attempt.runtime_metrics,
        budget_bytes: settings.budget_bytes,
        stop,
        spill,
    });
    let PlannedTableQuery {
        planned: run,
        prepared,
        diagnostics,
        observed_engine_options,
        tables,
        ..
    } = attempt;
    let spill = captured.spill;
    let output = run.into_output(captured.artifact, spill);
    drop(prepared);
    drop(source_hold);
    drop(runtime);
    let mut capture = captured
        .pending
        .finish(end, quiescence, settings.budget_bytes, stop);
    if let Some(runtime_stop) = runtime_stop {
        runtime_stop.finish();
    }
    // The wait for the runtime's last cleanup can outlast the barrier's
    // bound. A succeeded Run's capture is not kept yet, so a reader's cancel
    // during that wait still stops it (ADR-0180 decision 11, acceptance
    // finding 3); the Run's state stays as decided.
    if end == RunEnd::Succeeded && capture.outcome.keeps_observations() && stop() {
        capture = TerminalCapture::not_kept(NotKeptCause::CanceledWhileKeeping);
    }
    diagnostics.observe(ExecutionTimingStage::Metrics, metrics_started.elapsed());
    diagnostics.boundary(ExecutionBoundary::End(ExecutionTimingStage::Metrics, true));
    if let (Some(timing), Some(spill)) = (diagnostics.timing, spill) {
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
    drop(diagnostics);
    SettledQuery::new(verdict, output, capture, observed_engine_options, tables)
}

/// One settled attempt: how it ended, the Results of a succeeded one, the
/// four plan phases its Run Evidence segment keeps while their bounds hold
/// them, and its terminal capture.
struct SettledQuery {
    verdict: DrainVerdict,
    execution: Option<ExecutionRunOutput>,
    segment_phases: Vec<RunPlanArtifactV1>,
    /// The plan evidence's own warnings, which the segment's head restates.
    plan_warnings: Vec<String>,
    capture: TerminalCapture,
    observed_engine_options: Vec<ObservedEngineOption>,
    tables: Vec<String>,
}

impl SettledQuery {
    fn new(
        verdict: DrainVerdict,
        output: Result<RunOutput, prisena_query::ExecutionRunError>,
        capture: TerminalCapture,
        observed_engine_options: Vec<ObservedEngineOption>,
        tables: Vec<String>,
    ) -> Result<Self, AdapterFailure> {
        let defect = || AdapterFailure::new("queryExecutionFailed", "datafusion");
        let output = output.map_err(|_| {
            AdapterFailure::new("queryExecutionFailed", "datafusion").with_static_developer_detail(
                "The Query Results retainer was unavailable during settlement",
            )
        })?;
        let plan = match &output {
            RunOutput::Succeeded(execution) => &execution.plan_evidence,
            RunOutput::Ended(plan) => plan,
        };
        let phases = plan.artifacts.iter().collect::<Vec<_>>();
        let segment_phases =
            run_plan_phases(&phases, &capture.executed_instances).ok_or_else(defect)?;
        let plan_warnings = plan.warnings.clone();
        let execution = match output {
            RunOutput::Succeeded(execution) => Some(execution),
            RunOutput::Ended(_) => None,
        };
        if matches!(verdict, DrainVerdict::Succeeded) && execution.is_none() {
            return Err(defect());
        }
        Ok(Self {
            verdict,
            execution,
            segment_phases,
            plan_warnings,
            capture,
            observed_engine_options,
            tables,
        })
    }

    /// The Results of a succeeded attempt, or how it ended.
    #[cfg(test)]
    fn into_output(self) -> Result<DataFusionQueryOutput, AdapterFailure> {
        match self.verdict {
            DrainVerdict::Succeeded => Ok(DataFusionQueryOutput {
                execution: self
                    .execution
                    .ok_or_else(|| AdapterFailure::new("queryExecutionFailed", "datafusion"))?,
                observed_engine_options: self.observed_engine_options,
                tables: self.tables,
            }),
            DrainVerdict::Failed(failure) => Err(failure),
            DrainVerdict::Canceled => Err(AdapterFailure::canceled()),
        }
    }
}

/// Unit-level callers settle inside the runtime they run on, so no barrier
/// can be proven: their capture is at best incomplete. Production settles
/// with [`settle_query_attempt`].
#[cfg(test)]
fn settle_in_place(
    planned: PlannedTableQuery<'_>,
    verdict: DrainVerdict,
) -> Result<DataFusionQueryOutput, AdapterFailure> {
    let end = verdict.end();
    let never = || false;
    let captured = planned.planned.capture_executed(ExecutedCaptureRequest {
        runtime_metrics: planned.runtime_metrics,
        budget_bytes: DEFAULT_RUN_METRICS_BYTES,
        stop: &never,
        spill: false,
    });
    let PlannedTableQuery {
        planned: run,
        observed_engine_options,
        tables,
        ..
    } = planned;
    let output = run.into_output(captured.artifact, captured.spill);
    let capture =
        captured
            .pending
            .finish(end, Quiescence::Unproven, DEFAULT_RUN_METRICS_BYTES, &never);
    SettledQuery::new(verdict, output, capture, observed_engine_options, tables)?.into_output()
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

#[track_caller]
fn table_query_failure(
    table: &BoundQueryBinding,
    error: QueryFailure,
    developer_detail: Option<UnclassifiedDetailScope<'_>>,
) -> AdapterFailure {
    let (code, subject, detail, unclassified) = match error {
        QueryFailure::Planning(diagnostic) => {
            return AdapterFailure::new("queryPlanningFailed", "sql").with_diagnostic(diagnostic);
        }
        QueryFailure::UnclassifiedPlanning(detail) => {
            let failure = AdapterFailure::new("queryPlanningFailed", "sql");
            return if let Some(scope) = developer_detail {
                scope.attach(failure, detail)
            } else {
                failure
            };
        }
        QueryFailure::ResourceExhaustion => ("queryMemoryExhausted", "query-memory", None, None),
        QueryFailure::Execution(unclassified) => {
            // Arbitrary provider and engine prose stays private.
            drop(unclassified);
            ("queryExecutionFailed", "datafusion", None, None)
        }
        QueryFailure::UnclassifiedExecution(detail) => {
            ("queryExecutionFailed", "datafusion", None, Some(detail))
        }
        QueryFailure::ClassifiedExecution(explanation) => (
            "queryExecutionFailed",
            "datafusion",
            Some(explanation),
            None,
        ),
    };
    if let Some(failure) = table.guard.source_failure() {
        return failure;
    }
    let subject = table.guard.engine_failure_subject().unwrap_or(subject);
    let failure = AdapterFailure::new(code, subject);
    if let (Some(scope), Some(detail)) = (developer_detail, unclassified) {
        scope.attach(failure, detail)
    } else if let Some(explanation) = detail {
        failure.with_static_developer_detail(explanation)
    } else {
        failure
    }
}

/// Unit-level callers use the same preparation/drain path as production,
/// without a Job cancellation token. No prepared engine owner escapes it.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
async fn execute_table_query(
    prepared: PreparedQueryContext,
    table: &BoundQueryBinding,
    sql: &str,
    run_id: &str,
    settings: DataFusionSettings,
    retention: ExecutionRetentionLimits,
    resources: QueryExecutionResources<'_>,
) -> Result<DataFusionQueryOutput, AdapterFailure> {
    let (planned, verdict) = execute_table_query_with_lifecycle(
        prepared, table, sql, run_id, settings, retention, resources, None,
    )
    .await?;
    settle_in_place(planned, verdict)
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
    let prepared = prepare_query_context(&settings, None)?;
    let mut planned = prepare_query_with_resources_async(
        None,
        prepared,
        |context| register_legacy(context, provider, metadata),
        sql,
        run_id,
        settings,
        retention,
        QueryExecutionResources::default(),
        None,
        ExecutionErrorFormatting::Omit,
    )
    .await?;
    let verdict = match planned.drain(ExecutionErrorFormatting::Omit).await {
        Ok(_) => DrainVerdict::Succeeded,
        Err(error) => {
            return Err(error);
        }
    };
    settle_in_place(planned, verdict)
        .map_err(|_| QueryFailure::Execution("the drained Run could not be settled".into()))
}

/// All engine owners remain beside the exact executed root until the Job
/// owner settles the attempt ([`settle_query_attempt`]).
struct PlannedTableQuery<'a> {
    planned: PlannedRun,
    prepared: PreparedQueryContext,
    diagnostics: QueryExecutionDiagnostics<'a>,
    observed_engine_options: Vec<ObservedEngineOption>,
    tables: Vec<String>,
    /// The Run Input's capture choice.
    runtime_metrics: RuntimeMetricsCapture,
}

impl PlannedTableQuery<'_> {
    async fn drain(
        &mut self,
        formatting: ExecutionErrorFormatting<'_>,
    ) -> Result<DrainTotals, QueryFailure> {
        let observer = |stage, elapsed| self.diagnostics.observe(stage, elapsed);
        let observer: Option<&ExecutionTimingObserver<'_>> =
            self.diagnostics.timing.map(|_| &observer as _);
        let boundary = |event| self.diagnostics.boundary(event);
        let boundaries: Option<&prisena_query::ExecutionBoundaryObserver> =
            self.diagnostics.timing.map(|_| &boundary as _);
        self.planned
            .drain_with_error_formatting(
                Arc::clone(&self.prepared.task_context),
                observer,
                boundaries,
                formatting,
            )
            .await
            .map_err(query_execution_failure)
    }
}

fn query_execution_failure(error: prisena_query::ExecutionRunError) -> QueryFailure {
    // Preserve the current public diagnostic classification. A planning
    // failure leaves no owner; an execution failure's owner is settled.
    if error.resources_exhausted {
        return QueryFailure::ResourceExhaustion;
    }
    let explanation = error.developer_explanation();
    if let Some((message, truncated)) = error.into_unclassified_detail() {
        QueryFailure::UnclassifiedExecution(DeveloperDetailV1 {
            message,
            truncated,
            unclassified: true,
        })
    } else if let Some(explanation) = explanation {
        QueryFailure::ClassifiedExecution(explanation)
    } else {
        QueryFailure::Execution(String::new())
    }
}

fn execution_developer_text(
    error: &datafusion::error::DataFusionError,
    scope: Option<UnclassifiedDetailScope<'_>>,
) -> Option<(String, bool)> {
    let scope = scope?;
    let detail = match eligible_engine_developer_cause(error)? {
        EngineDeveloperCause::Message(message) => scope.format_message(format_args!("{message}")),
        // The parser's full Display builds spans for the entire pattern. Its
        // typed reason and borrowed pattern can stream into the bounded writer.
        #[cfg(feature = "developer-detail")]
        EngineDeveloperCause::Regex(error) => match error {
            regex_syntax::Error::Parse(error) => scope.format_message(format_args!(
                "{} in pattern {}",
                error.kind(),
                error.pattern()
            )),
            regex_syntax::Error::Translate(error) => scope.format_message(format_args!(
                "{} in pattern {}",
                error.kind(),
                error.pattern()
            )),
            _ => None,
        },
    }?;
    Some((detail.message, detail.truncated))
}

enum EngineDeveloperCause<'a> {
    Message(&'a str),
    #[cfg(feature = "developer-detail")]
    Regex(&'a regex_syntax::Error),
}

fn eligible_engine_developer_cause(
    error: &datafusion::error::DataFusionError,
) -> Option<EngineDeveloperCause<'_>> {
    use datafusion::arrow::error::ArrowError;
    use datafusion::error::DataFusionError;

    let message = match crate::query_planning::engine_error_leaf(error)? {
        DataFusionError::Execution(message) | DataFusionError::Plan(message) => {
            crate::query_planning::engine_error_message(message)
        }
        // DataFusion's optimizer wraps regex syntax errors as External. Match
        // the exact pinned parser type without formatting other providers.
        #[cfg(feature = "developer-detail")]
        DataFusionError::External(error) => {
            return error.downcast_ref().map(EngineDeveloperCause::Regex);
        }
        DataFusionError::ArrowError(arrow, _) => match arrow.as_ref() {
            ArrowError::CastError(message)
            | ArrowError::ArithmeticOverflow(message)
            | ArrowError::ComputeError(message)
            | ArrowError::InvalidArgumentError(message) => message,
            ArrowError::DivideByZero => "Divide by zero error",
            _ => return None,
        },
        _ => return None,
    };
    Some(EngineDeveloperCause::Message(message))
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

#[allow(clippy::too_many_arguments)]
async fn prepare_query_with_resources_async<'a>(
    value_owner: Option<prisena_query::RetainedValueOwner>,
    prepared: PreparedQueryContext,
    register: impl FnOnce(&SessionContext) -> Result<RegisteredTables, QueryFailure>,
    sql: &str,
    run_id: &str,
    settings: DataFusionSettings,
    retention: ExecutionRetentionLimits,
    resources: QueryExecutionResources<'a>,
    developer_detail: Option<UnclassifiedDetailScope<'_>>,
    error_formatting: ExecutionErrorFormatting<'_>,
) -> Result<PlannedTableQuery<'a>, QueryFailure> {
    let QueryExecutionResources {
        timing,
        runtime_metrics,
    } = resources;
    let context = &prepared.context;
    let registered = register(context)?;
    let sql_scope = timing.and_then(|t| {
        t.diagnostic_scope(prisena_format_worker_runtime::DiagnosticStage::QueryPlan)
    });
    let sql_started = timing.map(|_| Instant::now());
    let planned = plan_read_only_query(context, &registered, sql, developer_detail).await;
    let sql_elapsed = sql_started.map(|started| started.elapsed());
    let dataframe = planned.inspect_err(|_| {
        if let (Some(timing), Some(elapsed)) = (timing, sql_elapsed) {
            timing.report_timing(WorkerTimingStage::QueryPlan, elapsed);
        }
    })?;
    if let Some(scope) = sql_scope {
        scope.finish(false);
    }
    let tables = registered.tables_read(context, dataframe.logical_plan());
    let observed_engine_options = observe_engine_options(context);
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
        prisena_query::prepare_datafusion_run_with_error_formatting(
            value_owner.clone(),
            dataframe,
            run_id,
            retention,
            cooperation,
            observer,
            boundaries,
            error_formatting,
        )
        .await
        .map_err(query_execution_failure)?
    };
    Ok(PlannedTableQuery {
        prepared,
        planned,
        diagnostics,
        observed_engine_options,
        tables,
        runtime_metrics,
    })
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
}

// Observe the actual encoder entry on an existing Hosted adapter thread.
// Test-only scoped state neither changes encoding nor crosses Worker threads.
#[cfg(all(
    test,
    feature = "plugin-parquet",
    feature = "query",
    target_os = "macos",
    target_pointer_width = "64"
))]
std::thread_local! {
    static QUERY_ENCODER_OBSERVER: std::cell::RefCell<Option<std::rc::Rc<dyn Fn()>>> =
        const { std::cell::RefCell::new(None) };
}
#[cfg(all(
    test,
    feature = "plugin-parquet",
    feature = "query",
    target_os = "macos",
    target_pointer_width = "64"
))]
pub(crate) fn with_query_encoder_observer<T>(
    observer: impl Fn() + 'static,
    work: impl FnOnce() -> T,
) -> T {
    struct Restore(Option<std::rc::Rc<dyn Fn()>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            QUERY_ENCODER_OBSERVER.with(|slot| *slot.borrow_mut() = self.0.take());
        }
    }
    let previous =
        QUERY_ENCODER_OBSERVER.with(|slot| slot.borrow_mut().replace(std::rc::Rc::new(observer)));
    let _restore = Restore(previous);
    work()
}

/// Build the header, trim trailing rows until header and rows fit the Job's
/// payload allowance together, and assemble the frame. The header describes
/// the Results alone (`prisena-query-run-result-v3`): the plan phases travel
/// in the Run Evidence segment, so the allowance serves the rows.
fn encode_query_frame(
    mut output: DataFusionQueryOutput,
    facts: QueryFrameFacts<'_>,
) -> Result<QueryFrame, AdapterFailure> {
    #[cfg(all(
        test,
        feature = "plugin-parquet",
        feature = "query",
        target_os = "macos",
        target_pointer_width = "64"
    ))]
    QUERY_ENCODER_OBSERVER.with(|slot| {
        let observer = slot.borrow().clone();
        if let Some(observer) = observer {
            observer();
        }
    });
    let header = |output: &DataFusionQueryOutput| {
        let execution = &output.execution;
        encode_header(&QueryRunResultHeaderV3 {
            schema_version: QUERY_RUN_RESULT_SCHEMA_V3,
            run_id: facts.run_id,
            sql: facts.sql,
            target_revision: facts.target_revision,
            tables: &output.tables,
            engine_version: datafusion::DATAFUSION_VERSION,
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
    let fits = output.execution.retained.trim_to(allowance).map_err(|_| {
        AdapterFailure::new("privateResult", "arrow").with_static_developer_detail(
            "Arrow could not trim the Query Results to their byte allowance",
        )
    })?;
    if !fits {
        return Err(AdapterFailure::new("resultTooLarge", "result"));
    }
    let header = header(&output)?;
    let stream = output.execution.retained.encode().map_err(|_| {
        AdapterFailure::new("privateResult", "arrow")
            .with_static_developer_detail("Arrow could not encode the retained Query Results")
    })?;
    let bytes = encode_frame(&header, &stream, facts.payload_limit_bytes)?;
    let execution = &output.execution;
    Ok(QueryFrame {
        bytes,
        total_rows: execution.total_rows,
        retained_rows: execution.retained.rows,
        total_batches: execution.total_batches as u64,
        retained_batch_summaries: execution.batches.len() as u64,
        columns: execution.columns.len() as u64,
    })
}

struct QueryTableFacts {
    source_revision: String,
    revision_id: String,
    binding_profile_id: &'static str,
}

/// The Run's terminal envelope (`prisena-query-run-envelope-v3`): the
/// Results coverage of a succeeded Run's `frame`, none for a failed or
/// canceled one, and its Capture Outcome and evidence segment. The
/// coverage's plan counts are the segment's plan phases, which the Run
/// retains whole.
fn run_envelope(
    job: &AdapterJob,
    query: &QueryImplementationDeclarationV1,
    target_kind: prisena_format_plugin_contract::InspectionTargetKindV1,
    table: &QueryTableFacts,
    frame: Option<&QueryFrame>,
    capture: QueryCaptureOutcomeV1,
    evidence_segment: QueryEvidenceSegmentV1,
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
        result_coverage: frame.map(|frame| QueryResultCoverageV1 {
            total_rows: frame.total_rows,
            retained_rows: frame.retained_rows,
            total_batches: frame.total_batches,
            retained_batch_summaries: frame.retained_batch_summaries,
            total_cells: frame.total_rows.saturating_mul(frame.columns),
            retained_cells: frame.retained_rows.saturating_mul(frame.columns),
            // The Run's phases, and those its segment kept.
            total_plan_artifacts: u64::from(evidence_segment.plan_phases)
                + evidence_segment.plan_phases_not_kept.len() as u64,
            retained_plan_artifacts: u64::from(evidence_segment.plan_phases),
            cell_character_limit: job.result_policy.cell_characters,
            result_payload_bytes: frame.bytes.len() as u64,
            result_payload_limit_bytes: job.result_policy.payload_bytes,
            complete_execution: true,
        }),
        evidence: query
            .evidence
            .iter()
            .map(|item| {
                // Metrics and Profile are as available as the capture that
                // feeds them, the plan evidence as the phases the segment
                // kept.
                let (availability, reason) = match item.kind {
                    QueryEvidenceKindV1::Metrics | QueryEvidenceKindV1::Profile => {
                        runtime_evidence_availability_v1(&capture)
                    }
                    _ => plan_evidence_availability_v1(&evidence_segment),
                };
                QueryEvidenceOutcomeV1 {
                    kind: item.kind,
                    profile: item.profile.clone(),
                    execution_binding: item.execution_binding,
                    availability,
                    reason: reason.map(Into::into),
                }
            })
            .collect(),
        capture,
        evidence_segment,
    }
}

#[cfg(test)]
fn build_context(settings: &DataFusionSettings) -> datafusion::error::Result<SessionContext> {
    build_context_with_resources(settings, None, QueryTableLayoutV1::DataWithMetadata)
}

fn build_context_with_resources(
    settings: &DataFusionSettings,
    memory: Option<QueryMemoryAccount>,
    layout: QueryTableLayoutV1,
) -> datafusion::error::Result<SessionContext> {
    let mut config = SessionConfig::new()
        .with_batch_size(settings.batch_size as usize)
        .with_enforce_batch_size_in_joins(settings.enforce_batch_size_in_joins);
    if settings.target_partitions > 0 {
        config = config.with_target_partitions(settings.target_partitions as usize);
    }
    let options = config.options_mut();
    for (key, value) in &settings.engine_options {
        options.set(key, if *value { "true" } else { "false" })?;
    }
    // Apply the closed native layout after every plugin assignment, before
    // creating the SessionContext and its one actual retained TaskContext.
    options.catalog.information_schema = layout == QueryTableLayoutV1::DataWithMetadata;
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

/// Deterministic Query controls for cancellation, failure and log acceptance.
/// They exist only in a Worker built with `query-test-controls`, which only
/// development build configurations (`testControls: true`) enable; the
/// shipping default never compiles them. A control is honoured only as the
/// leading comment of an accepted statement, after the plugin bound its
/// Session table and before any row is read. Observation controls let the
/// ordinary Query continue and the hold, failure and panic controls end it.
#[cfg(feature = "query-test-controls")]
mod test_controls {
    use std::time::Duration;

    use prisena_format_worker_runtime::{AdapterFailure, AdapterResult, JobExecutionContext};

    pub(crate) const HOLD_DIRECTIVE: &str = "/* prisena-test:hold */";
    pub(crate) const FAIL_DIRECTIVE: &str = "/* prisena-test:fail */";
    const PANIC_DIRECTIVE: &str = "/* prisena-test:panic */";
    const NOTE_DIRECTIVE: &str = "/* prisena-test:note */";
    const NOTE_BURST_DIRECTIVE: &str = "/* prisena-test:note-burst */";
    /// A forgotten hold ends on its own instead of pinning an execution slot.
    const MAXIMUM_HOLD: Duration = Duration::from_secs(120);

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(crate) enum TestControl {
        HoldUntilCanceled,
        Fail,
        Panic,
    }

    impl TestControl {
        pub(crate) fn of(sql: &str) -> Option<Self> {
            let sql = sql.trim_start();
            if sql.starts_with(HOLD_DIRECTIVE) {
                Some(Self::HoldUntilCanceled)
            } else if sql.starts_with(FAIL_DIRECTIVE) {
                Some(Self::Fail)
            } else if sql.starts_with(PANIC_DIRECTIVE) {
                Some(Self::Panic)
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
            TestControl::Panic => panic!("Controlled Query panic (index 5, length 3)"),
        }
    }

    pub(crate) fn report_observations(sql: &str) {
        let sql = sql.trim_start();
        if sql.starts_with(NOTE_DIRECTIVE) {
            prisena_plugin_sdk::development_note!("Controlled Query note");
        } else if sql.starts_with(NOTE_BURST_DIRECTIVE) {
            for _ in 0..4096 {
                prisena_plugin_sdk::development_note!("Controlled Query burst");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    fn bind_legacy(table: prisena_plugin_sdk::adapter::QueryTable) -> BoundQueryBinding {
        BoundQueryBinding::admit(
            QueryBinding::Data(table),
            QueryTableLayoutV1::DataWithMetadata,
        )
        .unwrap()
    }
    #[test]
    fn declared_options_cannot_override_the_layout_of_the_actual_task_context() {
        for layout in [
            QueryTableLayoutV1::DataWithMetadata,
            QueryTableLayoutV1::SchemaQualified,
        ] {
            let expected = layout == QueryTableLayoutV1::DataWithMetadata;
            let mut options = DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap();
            options.engine_options = vec![("datafusion.catalog.information_schema", !expected)];
            let actual = prepare_query_context_for_layout(&options, None, layout).unwrap();
            assert_eq!(
                actual
                    .task_context
                    .session_config()
                    .options()
                    .catalog
                    .information_schema,
                expected
            );
            assert_eq!(
                actual
                    .context
                    .state()
                    .config_options()
                    .catalog
                    .information_schema,
                expected
            );
        }
        let bypass = DeclaredQuerySetting {
            engine_keys: &["datafusion.catalog.information_schema"],
            ..PUSHDOWN
        };
        assert_eq!(
            DataFusionSettings::decode(&settings(), &[bypass]),
            Err("reserved-layout-setting")
        );
    }
    use super::*;
    use datafusion::arrow::array::{StringArray, UInt64Array};
    use datafusion::arrow::datatypes::{DataType, Field, Schema};
    use datafusion::arrow::record_batch::RecordBatch;
    use datafusion::datasource::MemTable;
    use prisena_format_plugin_contract::{QueryProfileIdentityV1, Sha256Digest};
    use prisena_plugin_sdk::adapter::RetainedTable;
    use prisena_query::terminal_capture::CaptureOutcome;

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

    #[cfg(feature = "lifecycle-test-adapter")]
    #[test]
    fn settings_refusals_keep_the_validation_stage_and_public_labels() {
        let adapter = crate::test_adapter::LifecycleTestAdapter::default();
        let contribution = adapter.contribution(&crate::native_platform());
        let query = contribution
            .operations
            .iter()
            .find_map(|operation| operation.operation.query.as_ref())
            .unwrap();
        let snapshot = prisena_format_plugin_contract::default_query_settings_v1(query);
        let mut invalid = snapshot.clone();
        let threads = invalid
            .values
            .iter_mut()
            .find(|setting| setting.key() == "queryEngine.executorThreads")
            .unwrap();
        *threads = QuerySettingValueV1::Integer {
            key: "queryEngine.executorThreads".into(),
            value: 0,
        };
        let reserved_layout = DeclaredQuerySetting {
            engine_keys: &["datafusion.catalog.information_schema"],
            ..PUSHDOWN
        };
        for (snapshot, declared, reason) in [
            (
                &invalid,
                &[][..],
                "A Query setting violates its declared type or bounds",
            ),
            (&snapshot, &[reserved_layout][..], "reserved-layout-setting"),
        ] {
            let failure =
                DataFusionSettings::validate_and_decode(query, snapshot, declared).unwrap_err();
            let expected = AdapterFailure::new("querySettingsInvalid", "settings")
                .with_static_developer_detail(reason);
            assert_eq!(failure, expected);
            assert_eq!(
                failure.developer_detail().map(|detail| detail.message()),
                expected.developer_detail().map(|detail| detail.message()),
            );
            assert!(!failure.owns_developer_detail());
        }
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
            fn source_failure(&self) -> Option<AdapterFailure> {
                self.0
                    .then(|| AdapterFailure::new("sourceChanged", "source"))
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
            let table = BoundQueryBinding::admit(
                QueryBinding::Data(table),
                QueryTableLayoutV1::DataWithMetadata,
            )
            .unwrap();
            let mut engine = DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap();
            engine.disk_spill = false;
            let outcome = current_thread_runtime("test")
                .unwrap()
                .block_on(execute_table_query(
                    prepare_query_context(&engine, Some(memory.clone())).unwrap(),
                    &table,
                    "SELECT * FROM data ORDER BY label DESC",
                    "run-memory",
                    engine,
                    ExecutionRetentionLimits::managed_defaults(8),
                    QueryExecutionResources {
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
    fn original_value_payment_survives_source_settlement_until_results_encoding() {
        use prisena_plugin_sdk::adapter::{GuardFuture, QueryTableGuard};
        use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner};
        use prisena_query::RetainedValueOwner;
        use std::sync::Mutex;

        struct PaidValues {
            events: Arc<Mutex<Vec<&'static str>>>,
            _lease: PlanningLease,
        }
        impl Drop for PaidValues {
            fn drop(&mut self) {
                self.events.lock().unwrap().push("values");
            }
        }
        struct Guard {
            values: RetainedValueOwner,
            events: Arc<Mutex<Vec<&'static str>>>,
            fail_final: bool,
        }
        impl QueryTableGuard for Guard {
            fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
                self.events.lock().unwrap().push("get-values");
                Some(self.values.clone())
            }
            fn request_stop(&self) {
                self.events.lock().unwrap().push("stop");
            }
            fn validate_after_execution(&self) -> GuardFuture<'_> {
                Box::pin(async {
                    // This mock guard records its final fence; the separate SDK
                    // source tests establish actual close/wait/Required behavior.
                    self.events.lock().unwrap().push("final-fence");
                    if self.fail_final {
                        Err(AdapterFailure::new("sourceChanged", "source"))
                    } else {
                        Ok(())
                    }
                })
            }
        }
        impl Drop for Guard {
            fn drop(&mut self) {
                self.events.lock().unwrap().push("guard");
            }
        }

        for (sql, fail_final, payload_limit) in [
            ("SELECT * FROM data", false, 1 << 20),
            ("SELECT * FROM data WHERE false", false, 1 << 20),
            ("SELECT * FROM data", false, 1),
            ("SELECT * FROM data", true, 1 << 20),
            ("SELECT absent FROM data", false, 1 << 20),
        ] {
            let ledger = Arc::new(prisena_format_worker_runtime::QueryMemoryLedger::default());
            ledger.activate(None).unwrap();
            let memory = ledger.open("value-owner").unwrap();
            let settings = DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap();
            let runtime = query_runtime(settings.executor_threads).unwrap();
            let prepared = prepare_query_context(&settings, Some(memory.clone())).unwrap();
            let planning = QueryPlanningOwner::admit(&prepared.task_context, 64 * 1024).unwrap();
            let events = Arc::new(Mutex::new(Vec::new()));
            // This test subdivision covers its small value hold. It is no
            // production metadata/provider budget or allocator qualification.
            let lease = planning.reserve(1024).unwrap();
            let values = Arc::new(PaidValues {
                events: Arc::clone(&events),
                _lease: lease,
            });
            let weak_values = Arc::downgrade(&values);
            let table = bind_legacy(QueryTable {
                provider: numbers(8),
                metadata: vec![],
                source_revision: "revision-1".into(),
                revision_id: "revision-1".into(),
                binding_profile_id: "target.test.v1",
                guard: Arc::new(Guard {
                    values: RetainedValueOwner::from_arc(values),
                    events: Arc::clone(&events),
                    fail_final,
                }),
            });
            drop(planning);
            let attempt = runtime.block_on(execute_table_query_with_lifecycle(
                prepared,
                &table,
                sql,
                "run-value-owner",
                settings,
                ExecutionRetentionLimits::managed_defaults(8),
                QueryExecutionResources::default(),
                None,
            ));
            match attempt {
                Err(failure) => {
                    assert_eq!(failure.code, "queryPlanningFailed");
                    assert!(!events.lock().unwrap().contains(&"final-fence"));
                    drop(table);
                    drop(runtime);
                }
                Ok((planned, verdict)) => {
                    assert!(events.lock().unwrap().contains(&"final-fence"));
                    let settled = settle_query_attempt(
                        planned,
                        verdict,
                        table,
                        runtime,
                        &CaptureSettings {
                            budget_bytes: DEFAULT_RUN_METRICS_BYTES,
                            cancel_drain: Duration::from_secs(30),
                            cancellation: None,
                        },
                    )
                    .unwrap();
                    assert!(events.lock().unwrap().contains(&"guard"));
                    assert!(
                        weak_values.upgrade().is_some(),
                        "value hold survives actual source/context/runtime retirement"
                    );
                    assert_eq!(ledger.usage().reserved, 64 * 1024);
                    if fail_final {
                        assert_eq!(settled.into_output().err().unwrap().code, "sourceChanged");
                    } else {
                        let output = settled.into_output().unwrap();
                        assert_eq!(
                            output.execution.total_rows,
                            if sql.contains("false") { 0 } else { 8 }
                        );
                        let frame = encode_query_frame(
                            output,
                            QueryFrameFacts {
                                run_id: "run-value-owner",
                                sql,
                                target_revision: "revision-1",
                                row_limit: 8,
                                cell_character_limit: 64,
                                payload_limit_bytes: payload_limit,
                            },
                        );
                        if payload_limit == 1 {
                            assert_eq!(frame.err().unwrap().code, "resultTooLarge");
                        } else {
                            assert!(!frame.unwrap().bytes.is_empty());
                        }
                    }
                }
            }
            assert!(weak_values.upgrade().is_none());
            let events = events.lock().unwrap();
            assert_eq!(events[0], "get-values");
            assert!(
                events.iter().position(|e| *e == "stop").unwrap()
                    < events.iter().position(|e| *e == "guard").unwrap()
            );
            assert!(
                events.iter().position(|e| *e == "guard").unwrap()
                    < events.iter().position(|e| *e == "values").unwrap()
            );
            memory.verify_zero().unwrap();
            memory.close().unwrap();
            assert_eq!(ledger.usage().accounts, 0);
            assert_eq!(ledger.usage().registrations, 0);
            assert!(!ledger.usage().fault);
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
            let table = BoundQueryBinding::admit(
                QueryBinding::Data(table),
                QueryTableLayoutV1::DataWithMetadata,
            )
            .unwrap();
            let mut engine = DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap();
            engine.disk_spill = false;
            let runtime = query_runtime(engine.executor_threads).unwrap();
            let (owner, verdict) = runtime
                .block_on(execute_table_query_with_lifecycle(
                    prepare_query_context(&engine, Some(memory.clone())).unwrap(),
                    &table,
                    if succeeds {
                        "SELECT COUNT(*) FROM data a JOIN data b ON a.id = b.id"
                    } else {
                        "SELECT * FROM data ORDER BY label DESC"
                    },
                    "run-owner",
                    engine,
                    ExecutionRetentionLimits::managed_defaults(8),
                    QueryExecutionResources::default(),
                    None,
                ))
                .unwrap_or_else(|_| panic!("a prepared owner survives either drain outcome"));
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
                assert!(matches!(verdict, DrainVerdict::Succeeded));
                assert!(
                    ledger.usage().reserved > 0,
                    "the retained HashJoin root still owns its build-side reservation"
                );
                assert!(ledger.usage().registrations > 0);
            } else {
                let DrainVerdict::Failed(failure) = &verdict else {
                    panic!("the sort runs out of memory");
                };
                assert_eq!(
                    failure,
                    &AdapterFailure::new("queryMemoryExhausted", "query-memory")
                );
            }
            // Settling stops the runtime, draws the Executed phase, releases
            // every owner and freezes; nothing it held stays reserved.
            let settled = settle_query_attempt(
                owner,
                verdict,
                table,
                runtime,
                &CaptureSettings {
                    budget_bytes: DEFAULT_RUN_METRICS_BYTES,
                    cancel_drain: Duration::from_secs(30),
                    cancellation: None,
                },
            );
            let settled = settled.unwrap_or_else(|_| panic!("a started Run settles"));
            assert_eq!(settled.segment_phases.len(), 4);
            if succeeds {
                assert_eq!(
                    settled.execution.as_ref().map(|output| output.total_rows),
                    Some(1)
                );
                assert_eq!(settled.capture.outcome, CaptureOutcome::Complete);
                assert!(settled.capture.runtime.is_some());
            } else {
                // The failed Run keeps its running totals for its evidence.
                assert!(settled.execution.is_none());
                assert_eq!(settled.capture.outcome, CaptureOutcome::Partial);
                assert!(matches!(settled.verdict, DrainVerdict::Failed(_)));
            }
            memory.verify_zero().unwrap();
            memory.close().unwrap();
            assert_eq!(ledger.usage().accounts, 0);
            assert_eq!(ledger.usage().registrations, 0);
            assert!(!ledger.usage().fault);
        }
    }

    /// A Run of `sql` over 64 numbers, settled as a Query Job settles it,
    /// with runtime metrics collected: its four plan phases and its capture.
    fn settled_run(sql: &str) -> SettledQuery {
        settled_run_with(sql, RuntimeMetricsCapture::Collect)
    }

    /// [`settled_run`] with the Run Input's `runtime_metrics`.
    fn settled_run_with(sql: &str, runtime_metrics: RuntimeMetricsCapture) -> SettledQuery {
        let table = QueryTable {
            provider: numbers(64),
            metadata: vec![],
            source_revision: "revision-1".into(),
            revision_id: "revision-1".into(),
            binding_profile_id: "target.test.v1",
            guard: Arc::new(prisena_plugin_sdk::adapter::UnguardedTable),
        };
        let table = BoundQueryBinding::admit(
            QueryBinding::Data(table),
            QueryTableLayoutV1::DataWithMetadata,
        )
        .unwrap();
        let engine = DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap();
        let runtime = query_runtime(engine.executor_threads).unwrap();
        let (owner, verdict) = runtime
            .block_on(execute_table_query_with_lifecycle(
                prepare_query_context(&engine, None).unwrap(),
                &table,
                sql,
                "run-evidence",
                engine,
                ExecutionRetentionLimits::managed_defaults(8),
                QueryExecutionResources {
                    runtime_metrics,
                    ..QueryExecutionResources::default()
                },
                None,
            ))
            .unwrap_or_else(|_| panic!("{sql} plans"));
        settle_query_attempt(
            owner,
            verdict,
            table,
            runtime,
            &CaptureSettings {
                budget_bytes: DEFAULT_RUN_METRICS_BYTES,
                cancel_drain: Duration::from_secs(30),
                cancellation: None,
            },
        )
        .unwrap_or_else(|_| panic!("{sql} settles"))
    }

    const EVIDENCE_HEAD: RunEvidenceHead<'static> = RunEvidenceHead {
        run_id: "run-evidence",
        sql: "select id, label from data where id > 3",
        target_revision: "revision-1",
        capture_profile: QueryCaptureProfileV1 {
            runtime_metrics: RuntimeMetricsCapture::Collect,
        },
    };

    /// Write `settled`'s segment with `phases` on `writer`, keeping the
    /// capture as `keep` answers.
    fn written(
        writer: &EvidenceSegmentWriter,
        settled: &SettledQuery,
        phases: &[RunPlanArtifactV1],
        keep: bool,
    ) -> WrittenRunEvidence {
        write_run_evidence(
            writer,
            &EVIDENCE_HEAD,
            &RunPlanEvidence {
                phases,
                warnings: &settled.plan_warnings,
            },
            &settled.capture,
            prisena_format_plugin_contract::DEFAULT_RUN_METRICS_MIB,
            &|| keep,
        )
        .unwrap()
    }

    /// A sealed segment's records, its chunks joined and decoded.
    fn records(segment: &SealedEvidenceSegment) -> Vec<serde_json::Value> {
        let bytes = (0..segment.chunk_count())
            .flat_map(|ordinal| segment.chunk(ordinal).unwrap().as_ref().clone())
            .collect::<Vec<_>>();
        bytes
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty())
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect()
    }

    /// The records of one kind, in segment order.
    fn of_kind<'a>(records: &'a [serde_json::Value], kind: &str) -> Vec<&'a serde_json::Value> {
        records
            .iter()
            .filter(|record| record["record"] == kind)
            .collect()
    }

    fn not_kept(
        phase: u32,
        budget: QueryPlanPhaseBudgetV1,
        budget_mib: u64,
    ) -> QueryPlanPhaseNotKeptV1 {
        QueryPlanPhaseNotKeptV1 {
            phase,
            budget,
            budget_mib,
        }
    }

    /// `artifact` with Raw text of `characters` control characters, each
    /// six bytes once JSON-escaped, as a folded literal of them draws.
    fn inflated(artifact: &RunPlanArtifactV1, characters: usize) -> RunPlanArtifactV1 {
        let mut artifact = artifact.clone();
        artifact.raw.text = "\u{1}".repeat(characters);
        artifact.raw.captured_bytes = characters;
        artifact.raw.original_bytes = characters;
        artifact
    }

    /// Acceptance finding 1: plan phases that together pass the 16 MiB the
    /// plan phases of one segment are held to never fail the Run. Each phase
    /// is kept in order while it fits; one that does not is named not kept
    /// (the plan phases' bound, 16 MiB) and a later one that fits is still
    /// kept, Executed nodes naming their instances beside the kept metrics.
    #[test]
    fn plan_phases_past_their_bound_are_named_not_kept_and_the_rest_are_kept() {
        let settled = settled_run("select id, label from data where id > 3");
        assert_eq!(settled.capture.outcome, CaptureOutcome::Complete);
        let mut phases = settled.segment_phases.clone();
        // About 6 MiB and 12 MiB once escaped: the second pushes the plan
        // phases past their bound; the small Executed phase still fits.
        phases[1] = inflated(&phases[1], 1 << 20);
        phases[2] = inflated(&phases[2], 2 << 20);
        let writer = EvidenceSegmentWriter::standalone(DEFAULT_RUN_METRICS_BYTES, 256 << 20);
        let evidence = written(&writer, &settled, &phases, true);
        assert_eq!(evidence.capture, QueryCaptureOutcomeV1::Complete);
        assert_eq!(
            evidence.counts.plan_phases_not_kept,
            [not_kept(
                2,
                QueryPlanPhaseBudgetV1::PlanPhases,
                MAX_QUERY_EVIDENCE_PLAN_SECTION_MIB
            )]
        );
        assert_eq!(evidence.counts.plan_phases, 3);
        let counts = settled.capture.runtime.as_ref().unwrap().counts();
        assert_eq!(evidence.counts.observations, counts.observations);
        let segment = evidence.segment.as_ref().unwrap();
        assert_eq!(evidence.counts.bytes, segment.encoded_bytes());
        let records = records(segment);
        let kept = of_kind(&records, "planPhase");
        assert_eq!(
            kept.iter()
                .map(|phase| phase["artifact"]["phase"]["order"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            [0, 1, 3]
        );
        let plan_bytes = kept
            .iter()
            .map(|phase| serde_json::to_vec(phase).unwrap().len() as u64 + 1)
            .sum::<u64>();
        assert!(plan_bytes <= MAX_QUERY_EVIDENCE_PLAN_SECTION_BYTES);
        assert_eq!(
            kept[2]["artifact"]["projections"][0]["nodes"][0]["operatorInstanceId"],
            0
        );
        assert_eq!(
            of_kind(&records, "observation").len() as u64,
            counts.observations
        );
        assert_eq!(records.last().unwrap()["planPhases"], 3);
        // A phase past the bound alone is not kept either; a Run of four
        // such phases keeps its metrics and no phase.
        let all = settled
            .segment_phases
            .iter()
            .map(|phase| inflated(phase, 3 << 20))
            .collect::<Vec<_>>();
        let evidence = written(&writer, &settled, &all, true);
        assert_eq!(evidence.counts.plan_phases, 0);
        assert_eq!(evidence.counts.plan_phases_not_kept.len(), 4);
        assert_eq!(evidence.capture, QueryCaptureOutcomeV1::Complete);
        assert!(evidence.segment.is_some());
    }

    /// Acceptance finding 2: what the Worker's staged evidence admits decides
    /// what a Run keeps, never whether it succeeds. With several segments
    /// pending, a Run whose metrics do not fit keeps its plan phases alone
    /// (`notKept`, staged evidence, at least its observations); one that
    /// fits only some phases keeps those in order and names the others not
    /// kept for staged evidence; one that fits not even its head and end
    /// has no segment and names every phase. The ledger is never passed.
    #[test]
    fn staged_evidence_decides_what_a_run_keeps_and_is_never_passed() {
        let settled = settled_run("select id, label from data where id > 3");
        let limit = 4 << 20;
        let writer = EvidenceSegmentWriter::standalone(DEFAULT_RUN_METRICS_BYTES, limit);
        let phases = &settled.segment_phases;
        // What the whole segment and its plan phases alone take.
        let probe = EvidenceSegmentWriter::standalone(DEFAULT_RUN_METRICS_BYTES, limit);
        let full = written(&probe, &settled, phases, true);
        let full_bytes = full.counts.bytes;
        drop(full);
        let plan_only = written(&probe, &settled, phases, false);
        let plan_bytes = plan_only.counts.bytes;
        drop(plan_only);
        assert!(plan_bytes < full_bytes);
        // Other Runs' segments pending: a filler takes all but `room` (its
        // head, phase and end with their line feeds are `fill` bytes).
        let filler = |room: u64| {
            let fill = writer.staged_room_bytes() - room;
            let plan = vec![b'p'; fill as usize - 5];
            writer
                .seal(&EvidenceSegmentParts {
                    head: b"h",
                    plan_phases: &[&plan],
                    metrics: &[],
                    end: b"e",
                })
                .unwrap()
        };
        let observations = settled
            .capture
            .runtime
            .as_ref()
            .unwrap()
            .counts()
            .observations;
        let staged_not_kept = QueryCaptureOutcomeV1::NotKept {
            reason: QueryCaptureNotKeptReasonV1::ExceedsBudget,
            budget: Some(QueryEvidenceBudgetV1::StagedEvidence),
            budget_mib: Some(4),
            at_least_observations: Some(observations),
        };

        // Room for the plan phases but not the metrics.
        let first = filler(full_bytes - 1);
        let evidence = written(&writer, &settled, phases, true);
        assert_eq!(evidence.capture, staged_not_kept);
        assert_eq!(evidence.counts.plan_phases, 4);
        assert!(evidence.counts.plan_phases_not_kept.is_empty());
        assert_eq!(
            (
                evidence.counts.operator_instances,
                evidence.counts.observations,
                evidence.counts.summaries
            ),
            (0, 0, 0)
        );
        let segment = evidence.segment.unwrap();
        assert_eq!(segment.encoded_bytes(), plan_bytes);
        let plan_records = records(&segment);
        assert!(of_kind(&plan_records, "observation").is_empty());
        assert!(
            of_kind(&plan_records, "planPhase")[3]["artifact"]["projections"][0]["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .all(|node| node.get("operatorInstanceId").is_none())
        );
        assert_eq!(writer.staged_room_bytes(), full_bytes - 1 - plan_bytes);
        drop((first, segment));

        // Room for some of the phases: the rest are named not kept. Each
        // phase as a segment without metrics holds it: no node naming an
        // instance.
        let sizes = phases
            .iter()
            .map(|artifact| {
                let mut artifact = artifact.clone();
                for node in &mut artifact.projections[0].nodes {
                    node.operator_instance_id = None;
                }
                serde_json::to_vec(&RunEvidenceRecordV1::PlanPhase {
                    artifact: &artifact,
                })
                .unwrap()
                .len() as u64
                    + 1
            })
            .collect::<Vec<_>>();
        let head_and_end = plan_bytes - sizes.iter().sum::<u64>();
        let second = filler(head_and_end + sizes[0] + sizes[1]);
        let evidence = written(&writer, &settled, phases, true);
        assert_eq!(evidence.capture, staged_not_kept);
        assert_eq!(evidence.counts.plan_phases, 2);
        assert_eq!(
            evidence.counts.plan_phases_not_kept,
            [
                not_kept(2, QueryPlanPhaseBudgetV1::StagedEvidence, 4),
                not_kept(3, QueryPlanPhaseBudgetV1::StagedEvidence, 4),
            ]
        );
        assert_eq!(writer.staged_room_bytes(), 0);
        let segment = evidence.segment.unwrap();
        assert_eq!(records(&segment).last().unwrap()["planPhases"], 2);
        drop((second, segment));

        // Room for not even the head and the end: no segment.
        let third = filler(head_and_end - 1);
        let evidence = written(&writer, &settled, phases, true);
        assert!(evidence.segment.is_none());
        assert_eq!(evidence.capture, staged_not_kept);
        assert_eq!(
            evidence.counts,
            QueryEvidenceSegmentV1 {
                bytes: 0,
                chunk_bytes: QUERY_EVIDENCE_CHUNK_BYTES,
                chunks: 0,
                plan_phases: 0,
                operator_instances: 0,
                observations: 0,
                summaries: 0,
                plan_phases_not_kept: (0..4)
                    .map(|phase| not_kept(phase, QueryPlanPhaseBudgetV1::StagedEvidence, 4))
                    .collect(),
            }
        );
        assert_eq!(writer.staged_room_bytes(), head_and_end - 1);
        drop(third);
        assert_eq!(writer.staged_room_bytes(), limit);
    }

    /// Acceptance finding 3 at the capture claim: a succeeded Run whose
    /// reader canceled before it kept its capture keeps its plan phases
    /// alone, no node naming an instance, and states its capture `notKept`
    /// (canceled while keeping); the segment it let go is released.
    #[test]
    fn a_cancel_before_the_capture_claim_keeps_the_plan_phases_alone() {
        let settled = settled_run("select id, label from data where id > 3");
        let writer = EvidenceSegmentWriter::standalone(DEFAULT_RUN_METRICS_BYTES, 256 << 20);
        let evidence = written(&writer, &settled, &settled.segment_phases, false);
        assert_eq!(
            evidence.capture,
            QueryCaptureOutcomeV1::NotKept {
                reason: QueryCaptureNotKeptReasonV1::CanceledWhileKeeping,
                budget: None,
                budget_mib: None,
                at_least_observations: None,
            }
        );
        assert_eq!(evidence.counts.plan_phases, 4);
        assert_eq!(evidence.counts.observations, 0);
        let segment = evidence.segment.unwrap();
        assert_eq!(
            writer.staged_room_bytes(),
            (256 << 20) - segment.encoded_bytes()
        );
        let records = records(&segment);
        assert!(of_kind(&records, "operator").is_empty());
        assert!(
            of_kind(&records, "planPhase")
                .iter()
                .flat_map(|phase| phase["artifact"]["projections"][0]["nodes"]
                    .as_array()
                    .unwrap())
                .all(|node| node.get("operatorInstanceId").is_none())
        );
    }

    /// The capture claim is taken exactly once on every path a succeeded
    /// Run's evidence takes — metrics kept, metrics the reader canceled
    /// first, metrics off, metrics the staged evidence refused, no segment —
    /// so the answer to a late cancel never depends on what was kept.
    #[test]
    fn a_succeeded_run_takes_its_capture_claim_once_whatever_it_kept() {
        let collected = settled_run("select id, label from data where id > 3");
        let off = settled_run_with(
            "select id, label from data where id > 3",
            RuntimeMetricsCapture::Off,
        );
        assert_eq!(off.capture.outcome, CaptureOutcome::NotCollected);
        let claims = |writer: &EvidenceSegmentWriter, settled: &SettledQuery, answer: bool| {
            let calls = std::cell::Cell::new(0);
            let evidence = write_run_evidence(
                writer,
                &EVIDENCE_HEAD,
                &RunPlanEvidence {
                    phases: &settled.segment_phases,
                    warnings: &settled.plan_warnings,
                },
                &settled.capture,
                prisena_format_plugin_contract::DEFAULT_RUN_METRICS_MIB,
                &|| {
                    calls.set(calls.get() + 1);
                    answer
                },
            )
            .unwrap();
            (calls.get(), evidence.capture, evidence.segment.is_some())
        };
        let roomy = || EvidenceSegmentWriter::standalone(DEFAULT_RUN_METRICS_BYTES, 256 << 20);
        assert_eq!(
            claims(&roomy(), &collected, true),
            (1, QueryCaptureOutcomeV1::Complete, true)
        );
        let (calls, canceled, kept) = claims(&roomy(), &collected, false);
        assert_eq!((calls, kept), (1, true));
        assert!(matches!(
            canceled,
            QueryCaptureOutcomeV1::NotKept {
                reason: QueryCaptureNotKeptReasonV1::CanceledWhileKeeping,
                ..
            }
        ));
        for answer in [true, false] {
            assert_eq!(
                claims(&roomy(), &off, answer),
                (1, QueryCaptureOutcomeV1::NotCollected, true)
            );
        }
        // Too little staged evidence for the metrics: the plan phases alone,
        // and the claim still taken once.
        let probe = roomy();
        let plan_only = written(&probe, &collected, &collected.segment_phases, false)
            .counts
            .bytes;
        let narrow = EvidenceSegmentWriter::standalone(DEFAULT_RUN_METRICS_BYTES, plan_only);
        let (calls, staged, kept) = claims(&narrow, &collected, true);
        assert_eq!((calls, kept), (1, true));
        assert!(matches!(
            staged,
            QueryCaptureOutcomeV1::NotKept {
                reason: QueryCaptureNotKeptReasonV1::ExceedsBudget,
                ..
            }
        ));
        // No room at all: no segment, and the claim still taken once.
        let none = EvidenceSegmentWriter::standalone(DEFAULT_RUN_METRICS_BYTES, 1);
        assert_eq!(
            claims(&none, &off, true),
            (1, QueryCaptureOutcomeV1::NotCollected, false)
        );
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
        let table = BoundQueryBinding::admit(
            QueryBinding::Data(table),
            QueryTableLayoutV1::DataWithMetadata,
        )
        .unwrap();
        let failure = current_thread_runtime("test")
            .unwrap()
            .block_on(execute_table_query(
                prepare_query_context(
                    &DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap(),
                    None,
                )
                .unwrap(),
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
    fn eligible_developer_causes_exclude_provider_errors_and_wrapper_prose() {
        use datafusion::arrow::error::ArrowError;
        use datafusion::error::DataFusionError;

        let private = "provider credential";
        for error in [
            DataFusionError::IoError(std::io::Error::other(private)),
            DataFusionError::External(Box::new(std::io::Error::other(private))),
        ] {
            assert!(eligible_engine_developer_cause(&error).is_none());
        }
        let wrapped = DataFusionError::Context(
            private.to_owned(),
            Box::new(DataFusionError::ArrowError(
                Box::new(ArrowError::CastError("value could not be cast".into())),
                Some(private.to_owned()),
            )),
        );
        assert!(matches!(
            eligible_engine_developer_cause(&wrapped),
            Some(EngineDeveloperCause::Message("value could not be cast")),
        ));
        let traced = DataFusionError::Execution(format!(
            "engine reason{}{private}",
            DataFusionError::BACK_TRACE_SEP
        ));
        assert!(matches!(
            eligible_engine_developer_cause(&traced),
            Some(EngineDeveloperCause::Message("engine reason")),
        ));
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
    fn planning_classifies_unknown_tables_and_read_only_refusals() {
        use prisena_format_plugin_contract::QueryPlanningCategory;

        let (table, builds) = facts(1);
        let tables = [table];
        for (sql, category, expected) in [
            (
                "WITH accepted AS (SELECT * FROM data) SELECT * FROM accepted JOIN public.missing ON true",
                QueryPlanningCategory::UnknownTable,
                "Unknown table \"public\".\"missing\". Tables in this Session: data, facts",
            ),
            (
                "DELETE FROM facts",
                QueryPlanningCategory::ReadOnlyRequired,
                "Prisena accepts only read-only queries.",
            ),
        ] {
            let failure = execute_beside(
                numbers(1),
                &tables,
                sql,
                ExecutionRetentionLimits::managed_defaults(8),
            );
            let Err(QueryFailure::Planning(Some(detail))) = failure else {
                panic!("{sql} must have a public planning diagnostic");
            };
            assert_eq!(detail.planning_category, Some(category));
            assert_eq!(detail.message, expected);
            assert!(!detail.truncated);
        }
        assert_eq!(builds.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn a_table_function_error_is_not_an_unknown_table() {
        let outcome = execute(
            numbers(1),
            "SELECT * FROM range()",
            ExecutionRetentionLimits::managed_defaults(8),
        );
        assert!(matches!(outcome, Err(QueryFailure::Planning(None))));
    }

    #[test]
    fn a_long_unknown_identifier_leaves_room_for_the_registered_tables() {
        use prisena_format_plugin_contract::{
            MAX_OPERATION_DIAGNOSTIC_BYTES, QueryPlanningCategory,
        };

        let sql = format!(
            "SELECT * FROM \"{}\"",
            "é".repeat(MAX_OPERATION_DIAGNOSTIC_BYTES)
        );
        let failure = execute(
            numbers(1),
            &sql,
            ExecutionRetentionLimits::managed_defaults(8),
        );
        let Err(QueryFailure::Planning(Some(detail))) = failure else {
            panic!("the missing identifier must have a public planning diagnostic");
        };
        assert_eq!(
            detail.planning_category,
            Some(QueryPlanningCategory::UnknownTable)
        );
        assert!(detail.truncated);
        assert!(detail.message.ends_with("Tables in this Session: data"));
        assert!(detail.message.len() <= MAX_OPERATION_DIAGNOSTIC_BYTES);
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
        assert_eq!(header["schemaVersion"], QUERY_RUN_RESULT_SCHEMA_V3);
        // The header describes the Results alone (scenario 30): the plan
        // phases are the Run Evidence segment's, so the rows get the whole
        // allowance after a header of columns, batches and coverage.
        assert!(header.get("planEvidence").is_none());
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
        assert!(
            matches!(
                failure,
                QueryFailure::Execution(_) | QueryFailure::ClassifiedExecution(_)
            ),
            "{failure:?}"
        );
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

    #[test]
    fn real_execution_error_stops_the_source_before_explaining_its_failure() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        struct Guard {
            stops: Arc<AtomicUsize>,
            explanations: Arc<AtomicUsize>,
            explained_after_stop: Arc<AtomicBool>,
        }
        impl prisena_plugin_sdk::adapter::QueryTableGuard for Guard {
            fn request_stop(&self) {
                self.stops.fetch_add(1, Ordering::SeqCst);
            }
            fn validate_after_execution(&self) -> prisena_plugin_sdk::adapter::GuardFuture<'_> {
                Box::pin(async { Ok(()) })
            }
            fn source_failure(&self) -> Option<AdapterFailure> {
                self.explained_after_stop
                    .store(self.stops.load(Ordering::SeqCst) > 0, Ordering::SeqCst);
                self.explanations.fetch_add(1, Ordering::SeqCst);
                None
            }
        }
        let stops = Arc::new(AtomicUsize::new(0));
        let explanations = Arc::new(AtomicUsize::new(0));
        let explained_after_stop = Arc::new(AtomicBool::new(false));
        let table = BoundQueryBinding::admit(
            QueryBinding::Data(QueryTable {
                provider: numbers(3),
                metadata: vec![],
                source_revision: "revision-1".into(),
                revision_id: "revision-1".into(),
                binding_profile_id: "target.test.v1",
                guard: Arc::new(Guard {
                    stops: Arc::clone(&stops),
                    explanations: Arc::clone(&explanations),
                    explained_after_stop: Arc::clone(&explained_after_stop),
                }),
            }),
            QueryTableLayoutV1::DataWithMetadata,
        )
        .unwrap();
        let engine = DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap();
        // The real MemTable yields nonnumeric labels. This cast plans, then
        // fails in DataFusion execution; no blocking or simulated native hang.
        let failure = current_thread_runtime("test")
            .unwrap()
            .block_on(execute_table_query(
                prepare_query_context(&engine, None).unwrap(),
                &table,
                "SELECT CAST(label AS INT) FROM data",
                "run-stop-before-explain",
                engine,
                ExecutionRetentionLimits::managed_defaults(8),
                QueryExecutionResources::default(),
            ))
            .err()
            .expect("the real label cast must fail during execution");
        assert_eq!(
            failure,
            AdapterFailure::new("queryExecutionFailed", "datafusion")
        );
        assert_eq!(explanations.load(Ordering::SeqCst), 1);
        assert!(stops.load(Ordering::SeqCst) > 0);
        assert!(
            explained_after_stop.load(Ordering::SeqCst),
            "interrupt/stop must precede potentially waiting source diagnostics"
        );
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
        assert_eq!(
            TestControl::of("/* prisena-test:panic */ select 1"),
            Some(TestControl::Panic)
        );
        assert_eq!(TestControl::of("select 1 /* prisena-test:hold */"), None);
        assert_eq!(TestControl::of("select count(*) from data"), None);
    }
    // Adapted from Paimon66ed/a332/a0cf trusted transport regressions. All
    // ownership uses the sole early RetainedValueOwner hook. Fixture P/W values
    // and attached buffers prove their own lifetime only, not native admission.
    struct EncodingOwner {
        schema: datafusion::arrow::datatypes::SchemaRef,
        dropped: Arc<std::sync::atomic::AtomicBool>,
        working: std::sync::OnceLock<prisena_plugin_sdk::query_funding::QueryWorkingOwner>,
        _payment: prisena_plugin_sdk::query_funding::PlanningLease,
    }
    impl Drop for EncodingOwner {
        fn drop(&mut self) {
            // Record the order without panicking in Drop during the explicit
            // unwind case; the caller asserts the witness after catch_unwind.
            self.dropped.store(
                Arc::strong_count(&self.schema) == 1,
                std::sync::atomic::Ordering::SeqCst,
            );
        }
    }
    struct EncodingProbeGuard {
        owner: Arc<EncodingOwner>,
        calls: Arc<std::sync::atomic::AtomicUsize>,
        dropped: Arc<std::sync::atomic::AtomicBool>,
        drain: Option<prisena_plugin_sdk::blocking_source::SourceDrain>,
    }
    impl Drop for EncodingProbeGuard {
        fn drop(&mut self) {
            self.dropped
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    impl prisena_plugin_sdk::adapter::QueryTableGuard for EncodingProbeGuard {
        fn retained_value_owner(&self) -> Option<prisena_query::RetainedValueOwner> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some(prisena_query::RetainedValueOwner::from_arc(
                self.owner.clone(),
            ))
        }
        fn request_stop(&self) {
            if let Some(drain) = &self.drain {
                let _ = drain.request_close();
            }
        }
        fn validate_after_execution(&self) -> prisena_plugin_sdk::adapter::GuardFuture<'_> {
            Box::pin(async {
                if let Some(drain) = &self.drain {
                    drain
                        .close_and_wait()
                        .await
                        .map_err(|_| AdapterFailure::new("queryDrainFailed", "test-source"))?;
                }
                Ok(())
            })
        }
    }
    fn encoding_owned_output(
        mut execution: ExecutionRunOutput,
        zero_columns: bool,
    ) -> (
        ExecutionRunOutput,
        prisena_plugin_sdk::query_funding::QueryPlanningOwner,
        usize,
        Arc<std::sync::atomic::AtomicBool>,
    ) {
        let schema = if zero_columns {
            Arc::new(Schema::empty())
        } else {
            execution.retained.schema.clone()
        };
        let task = TaskContext::default();
        let fee = encoding_arc_bytes::<EncodingOwner>();
        let planning = prisena_plugin_sdk::query_funding::QueryPlanningOwner::admit(
            &task,
            prisena_plugin_sdk::query_funding::QueryPlanningOwner::control_bytes().unwrap() + fee,
        )
        .unwrap();
        let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let owner = Arc::new(EncodingOwner {
            schema: schema.clone(),
            dropped: dropped.clone(),
            working: std::sync::OnceLock::new(),
            _payment: planning.reserve(fee).unwrap(),
        });
        let mut retainer = prisena_query::RowRetainer::with_value_owner(
            Some(prisena_query::RetainedValueOwner::from_arc(owner)),
            schema,
            prisena_query::TabularRetention {
                rows: 8,
                cell_characters: 32,
                bytes: 1_048_576,
            },
        )
        .unwrap();
        assert_eq!(
            execution.retained.rows, 0,
            "trusted empty transport fixture"
        );
        for batch in &execution.retained.batches {
            retainer.offer(batch).unwrap();
        }
        execution.retained = retainer.finish();
        (execution, planning, fee, dropped)
    }
    #[test]
    fn canonical_owner_empty_and_zero_column_schema_drop_before_payment_on_unwind() {
        for zero_columns in [false, true] {
            for unwind in [false, true] {
                let execution = settled_run("select id from data where false")
                    .into_output()
                    .unwrap()
                    .execution;
                let (execution, planning, fee, dropped) =
                    encoding_owned_output(execution, zero_columns);
                assert!(planning.reserve(fee).is_err());
                if unwind {
                    let outcome =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                            let _execution = execution;
                            panic!("deliberate transport unwind");
                        }));
                    assert!(outcome.is_err());
                } else {
                    drop(execution);
                }
                assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));
                assert!(planning.reserve(fee).is_ok());
            }
        }
    }
    #[test]
    fn canonical_owner_frame_success_and_refusal_release_after_schema() {
        for payload_limit in [1, 1_048_576] {
            let execution = settled_run("select id from data where false")
                .into_output()
                .unwrap()
                .execution;
            let (execution, planning, fee, dropped) = encoding_owned_output(execution, false);
            assert!(planning.reserve(fee).is_err());
            let framed = encode_query_frame(
                DataFusionQueryOutput {
                    execution,
                    observed_engine_options: Vec::new(),
                    tables: Vec::new(),
                },
                QueryFrameFacts {
                    run_id: "canonical-owner",
                    sql: "select id from data where false",
                    target_revision: "revision-1",
                    row_limit: 8,
                    cell_character_limit: 32,
                    payload_limit_bytes: payload_limit,
                },
            );
            assert_eq!(framed.is_ok(), payload_limit > 1);
            assert!(dropped.load(std::sync::atomic::Ordering::SeqCst));
            assert!(planning.reserve(fee).is_ok());
        }
    }
    #[test]
    fn canonical_value_hold_outlives_active_guard_actual_task_and_runtime() {
        use prisena_plugin_sdk::adapter::QueryTableGuard;
        for (case, runtime_metrics) in ["empty", "count-zero-columns", "execution-error"]
            .into_iter()
            .flat_map(|case| {
                [RuntimeMetricsCapture::Collect, RuntimeMetricsCapture::Off]
                    .map(|metrics| (case, metrics))
            })
        {
            let engine = DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap();
            let runtime = query_runtime(engine.executor_threads).unwrap();
            let prepared = runtime
                .block_on(async { prepare_query_context(&engine, None) })
                .unwrap();
            let task = Arc::downgrade(&prepared.task_context);
            let environment = Arc::downgrade(&prepared.task_context.runtime_env());
            let provider: Arc<dyn TableProvider> = if case == "count-zero-columns" {
                // Trusted memory table with REAL Arrow zero-column row count.
                // This proves the generic consumer path, not native admission.
                let schema = Arc::new(Schema::empty());
                let batch = RecordBatch::try_new_with_options(
                    schema.clone(),
                    Vec::new(),
                    &datafusion::arrow::record_batch::RecordBatchOptions::new()
                        .with_row_count(Some(3)),
                )
                .unwrap();
                Arc::new(MemTable::try_new(schema, vec![vec![batch]]).unwrap())
            } else {
                numbers(3)
            };
            let fee = std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
                .extend(std::alloc::Layout::new::<EncodingOwner>())
                .unwrap()
                .0
                .pad_to_align()
                .size();
            let planning = prisena_plugin_sdk::query_funding::QueryPlanningOwner::admit(
                &prepared.task_context,
                prisena_plugin_sdk::query_funding::QueryPlanningOwner::control_bytes().unwrap()
                    + fee,
            )
            .unwrap();
            let payment = planning.reserve(fee).unwrap();
            let consumed = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let active_dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let owner = Arc::new(EncodingOwner {
                schema: provider.schema(),
                dropped: consumed.clone(),
                working: std::sync::OnceLock::new(),
                _payment: payment,
            });
            let weak_owner = Arc::downgrade(&owner);
            let guard = Arc::new(EncodingProbeGuard {
                owner,
                calls: calls.clone(),
                dropped: active_dropped.clone(),
                drain: None,
            });
            let table = QueryTable {
                provider,
                metadata: Vec::new(),
                source_revision: "revision-1".into(),
                revision_id: "revision-1".into(),
                binding_profile_id: "target.test.v1",
                guard,
            };
            let table = bind_legacy(table);
            let sql = match case {
                "empty" => "select id from data where false",
                "count-zero-columns" => "select count(*) as n from data",
                _ => "select cast(label as bigint) from data",
            };
            let (planned, verdict) = runtime
                .block_on(execute_table_query_with_lifecycle(
                    prepared,
                    &table,
                    sql,
                    "result-owner-production",
                    engine,
                    ExecutionRetentionLimits::managed_defaults(8),
                    QueryExecutionResources {
                        runtime_metrics,
                        ..Default::default()
                    },
                    None,
                ))
                .unwrap();
            let succeeded = matches!(verdict, DrainVerdict::Succeeded);
            assert_eq!(succeeded, case != "execution-error");
            let settled = settle_query_attempt(
                planned,
                verdict,
                table,
                runtime,
                &CaptureSettings {
                    budget_bytes: DEFAULT_RUN_METRICS_BYTES,
                    cancel_drain: Duration::from_secs(30),
                    cancellation: None,
                },
            )
            .unwrap();
            assert_eq!(
                calls.load(std::sync::atomic::Ordering::SeqCst),
                1,
                "production getter must transfer the exact existing owner"
            );
            assert!(
                active_dropped.load(std::sync::atomic::Ordering::SeqCst),
                "active guard is not retained as result owner"
            );
            assert!(task.upgrade().is_none(), "actual original Task has retired");
            assert!(
                environment.upgrade().is_none(),
                "actual original engine runtime resources have retired"
            );
            if succeeded {
                assert!(weak_owner.upgrade().is_some());
                assert!(planning.reserve(fee).is_err());
                let output = settled.into_output().unwrap();
                let execution = &output.execution;
                if case == "empty" {
                    assert_eq!(execution.retained.rows, 0);
                } else {
                    assert_eq!(execution.retained.rows, 1);
                }
                let encoded = encode_query_frame(
                    output,
                    QueryFrameFacts {
                        run_id: "result-owner-production",
                        sql,
                        target_revision: "revision-1",
                        row_limit: 8,
                        cell_character_limit: 32,
                        payload_limit_bytes: 1_048_576,
                    },
                );
                assert!(encoded.is_ok());
            } else {
                assert!(settled.execution.is_none());
                assert_eq!(
                    settled.into_output().err().unwrap().code,
                    "queryExecutionFailed"
                );
            }
            assert!(weak_owner.upgrade().is_none());
            assert!(
                consumed.load(std::sync::atomic::Ordering::SeqCst),
                "all input schema aliases die before original P refund"
            );
            assert!(planning.reserve(fee).is_ok());
        }
        assert!(
            prisena_plugin_sdk::adapter::UnguardedTable
                .retained_value_owner()
                .is_none(),
            "ordinary guards preserve their old retirement route"
        );
    }

    // Adapted from66ed/a0cf: even the first settlement stop can unwind. The
    // canonical value getter has already run before planning; it is not delayed.
    struct SettlementStopFault {
        armed: Arc<std::sync::atomic::AtomicBool>,
        inner: EncodingProbeGuard,
    }
    impl prisena_plugin_sdk::adapter::QueryTableGuard for SettlementStopFault {
        fn retained_value_owner(&self) -> Option<prisena_query::RetainedValueOwner> {
            self.inner.retained_value_owner()
        }
        fn request_stop(&self) {
            if self.armed.swap(false, std::sync::atomic::Ordering::SeqCst) {
                panic!("deliberate settlement stop fault");
            }
            self.inner.request_stop();
        }
        fn validate_after_execution(&self) -> prisena_plugin_sdk::adapter::GuardFuture<'_> {
            self.inner.validate_after_execution()
        }
        fn source_failure(&self) -> Option<AdapterFailure> {
            self.inner.source_failure()
        }
        fn engine_failure_subject(&self) -> Option<&'static str> {
            self.inner.engine_failure_subject()
        }
    }
    fn check_settlement_first_stop_unwind(runtime_metrics: RuntimeMetricsCapture) {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let engine = DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap();
        let runtime = query_runtime(engine.executor_threads).unwrap();
        let prepared = runtime
            .block_on(async { prepare_query_context(&engine, None) })
            .unwrap();
        let task = Arc::downgrade(&prepared.task_context);
        let environment = Arc::downgrade(&prepared.task_context.runtime_env());
        let provider = numbers(3);
        let fee = encoding_arc_bytes::<EncodingOwner>();
        let planning = prisena_plugin_sdk::query_funding::QueryPlanningOwner::admit(
            &prepared.task_context,
            prisena_plugin_sdk::query_funding::QueryPlanningOwner::control_bytes().unwrap() + fee,
        )
        .unwrap();
        let consumed = Arc::new(AtomicBool::new(false));
        let active_dropped = Arc::new(AtomicBool::new(false));
        let calls = Arc::new(AtomicUsize::new(0));
        let armed = Arc::new(AtomicBool::new(false));
        let table = QueryTable {
            guard: Arc::new(SettlementStopFault {
                armed: armed.clone(),
                inner: EncodingProbeGuard {
                    owner: Arc::new(EncodingOwner {
                        schema: provider.schema(),
                        dropped: consumed.clone(),
                        working: std::sync::OnceLock::new(),
                        _payment: planning.reserve(fee).unwrap(),
                    }),
                    calls: calls.clone(),
                    dropped: active_dropped.clone(),
                    drain: None,
                },
            }),
            provider,
            metadata: Vec::new(),
            source_revision: "revision-1".into(),
            revision_id: "revision-1".into(),
            binding_profile_id: "target.test.v1",
        };
        let table = bind_legacy(table);
        let (planned, verdict) = runtime
            .block_on(execute_table_query_with_lifecycle(
                prepared,
                &table,
                "select * from data",
                "settlement-unwind",
                engine,
                ExecutionRetentionLimits::managed_defaults(8),
                QueryExecutionResources {
                    runtime_metrics,
                    ..Default::default()
                },
                None,
            ))
            .unwrap();
        assert!(matches!(verdict, DrainVerdict::Succeeded));
        armed.store(true, Ordering::SeqCst);
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            settle_query_attempt(
                planned,
                verdict,
                table,
                runtime,
                &CaptureSettings {
                    budget_bytes: DEFAULT_RUN_METRICS_BYTES,
                    cancel_drain: Duration::from_secs(30),
                    cancellation: None,
                },
            )
        }));
        assert!(failure.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(active_dropped.load(Ordering::SeqCst));
        assert!(task.upgrade().is_none());
        assert!(environment.upgrade().is_none());
        assert!(
            consumed.load(Ordering::SeqCst),
            "planned schema aliases must drop before the guard refunds original P"
        );
        assert!(planning.reserve(fee).is_ok());
    }

    #[test]
    fn settlement_first_stop_unwind_collect_drops_payload_before_source_payment() {
        check_settlement_first_stop_unwind(RuntimeMetricsCapture::Collect);
    }
    #[test]
    fn settlement_first_stop_unwind_off_drops_payload_before_source_payment() {
        check_settlement_first_stop_unwind(RuntimeMetricsCapture::Off);
    }
    // This trusted producer composes the real SDK W handoff, retained Results
    // and consuming encoder. Its finite fixture quotes do not qualify a native
    // decoder, table source, whole constructor envelope or production ceiling.
    struct FundedEncodingPartition {
        schema: datafusion::arrow::datatypes::SchemaRef,
        source: prisena_plugin_sdk::blocking_source::BlockingBatchSource,
        expected_task: std::sync::Weak<TaskContext>,
    }
    impl std::fmt::Debug for FundedEncodingPartition {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("FundedEncodingPartition")
        }
    }
    impl datafusion::physical_plan::streaming::PartitionStream for FundedEncodingPartition {
        fn schema(&self) -> &datafusion::arrow::datatypes::SchemaRef {
            &self.schema
        }
        fn execute(
            &self,
            actual: Arc<TaskContext>,
        ) -> datafusion::physical_plan::SendableRecordBatchStream {
            assert!(std::sync::Weak::ptr_eq(
                &self.expected_task,
                &Arc::downgrade(&actual)
            ));
            self.source.execute(actual)
        }
    }
    struct EncodingValues {
        aligned: datafusion::arrow::buffer::Buffer,
        dropped: Arc<std::sync::atomic::AtomicBool>,
        _payment: prisena_plugin_sdk::query_funding::WorkingLease,
    }
    impl AsRef<[u8]> for EncodingValues {
        fn as_ref(&self) -> &[u8] {
            self.aligned.as_slice()
        }
    }
    impl Drop for EncodingValues {
        fn drop(&mut self) {
            self.dropped
                .store(true, std::sync::atomic::Ordering::SeqCst);
        }
    }
    fn encoding_arc_bytes<T>() -> usize {
        std::alloc::Layout::new::<[std::sync::atomic::AtomicUsize; 2]>()
            .extend(std::alloc::Layout::new::<T>())
            .unwrap()
            .0
            .pad_to_align()
            .size()
    }

    #[test]
    fn funded_nonempty_buffers_keep_original_p_w_through_settle_encoding_and_last_slice() {
        use datafusion::arrow::array::{ArrayRef, Int64Array};
        use datafusion::arrow::buffer::{Buffer, ScalarBuffer};
        use datafusion::catalog::streaming::StreamingTable;
        use datafusion::execution::memory_pool::MemoryPool;
        use prisena_plugin_sdk::blocking_source::funded_blocking_batch_source;
        use prisena_plugin_sdk::query_funding::QueryPlanningOwner;
        use prisena_plugin_sdk::table_source_test_support::Bytes;
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        const P: usize = 4 * 1024 * 1024;
        const W: usize = 8 * 1024 * 1024;
        for (runtime_metrics, payload_limit) in
            [RuntimeMetricsCapture::Collect, RuntimeMetricsCapture::Off]
                .into_iter()
                .flat_map(|metrics| [1, 1_048_576].map(|limit| (metrics, limit)))
        {
            let ledger = Arc::new(prisena_format_worker_runtime::QueryMemoryLedger::default());
            ledger.activate(Some(16 * 1024 * 1024)).unwrap();
            let memory = ledger.open("funded-encoding").unwrap();
            let engine = DataFusionSettings::decode(&settings(), &[PUSHDOWN]).unwrap();
            let runtime = query_runtime(engine.executor_threads).unwrap();
            let prepared = runtime
                .block_on(async { prepare_query_context(&engine, Some(memory.clone())) })
                .unwrap();
            let task = Arc::downgrade(&prepared.task_context);
            let environment = Arc::downgrade(&prepared.task_context.runtime_env());
            let pool = Arc::clone(prepared.task_context.memory_pool());
            let planning = QueryPlanningOwner::admit(&prepared.task_context, P).unwrap();
            let fee = encoding_arc_bytes::<EncodingOwner>();
            // Existing caller-owned schema fixture; this case measures lifetime,
            // not a schema constructor/allocator upper bound.
            let schema = Arc::new(Schema::new(vec![Field::new(
                "value",
                DataType::Int64,
                false,
            )]));
            let consumed = Arc::new(AtomicBool::new(false));
            let owner = Arc::new(EncodingOwner {
                schema: schema.clone(),
                dropped: consumed.clone(),
                working: std::sync::OnceLock::new(),
                _payment: planning.reserve(fee).unwrap(),
            });
            let weak_owner = Arc::downgrade(&owner);
            let values_dropped = Arc::new(AtomicBool::new(false));
            let factory_owner = weak_owner.clone();
            let factory_dropped = values_dropped.clone();
            let fields = schema.clone();
            let source = funded_blocking_batch_source(
                schema.clone(),
                W,
                planning.clone(),
                move |_, checkpoint, working| {
                    checkpoint()?;
                    factory_owner
                        .upgrade()
                        .unwrap()
                        .working
                        .set(working.clone())
                        .unwrap();
                    // Cover aligned values, custom Bytes/Arrow controls, array
                    // and slice wrappers, the column slot and one iterator.
                    // Arrow's internal Bytes Layout allowance matches the
                    // independent SDK buffer-lifetime probe, not a native quote.
                    let arrow_bytes = encoding_arc_bytes::<(
                        [usize; 6],
                        std::sync::Mutex<Option<Arc<dyn MemoryPool>>>,
                    )>();
                    let owned_bytes = std::alloc::Layout::new::<AtomicUsize>()
                        .extend(std::alloc::Layout::new::<EncodingValues>())
                        .unwrap()
                        .0
                        .pad_to_align()
                        .size();
                    let bytes = 2 * std::mem::size_of::<i64>()
                        + 2 * arrow_bytes
                        + owned_bytes
                        + encoding_arc_bytes::<Bytes>()
                        + 2 * encoding_arc_bytes::<Int64Array>()
                        + std::mem::size_of::<ArrayRef>()
                        + std::mem::size_of::<
                            std::iter::Once<datafusion::error::Result<RecordBatch>>,
                        >();
                    let payment = working.reserve(bytes).unwrap();
                    let aligned = Buffer::from_vec(vec![11_i64, 22_i64]);
                    let address = aligned.as_ptr();
                    let buffer = Buffer::from(Bytes::from_owner(EncodingValues {
                        aligned,
                        dropped: factory_dropped.clone(),
                        _payment: payment,
                    }));
                    assert_eq!(
                        buffer.as_ptr(),
                        address,
                        "handoff keeps the original values"
                    );
                    let column: ArrayRef =
                        Arc::new(Int64Array::new(ScalarBuffer::new(buffer, 0, 2), None));
                    let batch = RecordBatch::try_new(fields.clone(), vec![column])?;
                    Ok(Box::new(std::iter::once(Ok(batch))))
                },
            )
            .unwrap();
            let drain = source.drain.clone();
            let partition = Arc::new(FundedEncodingPartition {
                schema,
                source,
                expected_task: task.clone(),
            });
            let provider = Arc::new(
                StreamingTable::try_new(partition.schema.clone(), vec![partition]).unwrap(),
            );
            let active_dropped = Arc::new(AtomicBool::new(false));
            let calls = Arc::new(AtomicUsize::new(0));
            let table = QueryTable {
                provider,
                metadata: Vec::new(),
                source_revision: "funded-revision".into(),
                revision_id: "funded-revision".into(),
                binding_profile_id: "target.test.funded.v1",
                guard: Arc::new(EncodingProbeGuard {
                    owner,
                    calls: calls.clone(),
                    dropped: active_dropped.clone(),
                    drain: Some(drain),
                }),
            };
            let table = bind_legacy(table);
            let (planned, verdict) = runtime
                .block_on(execute_table_query_with_lifecycle(
                    prepared,
                    &table,
                    "select value from data",
                    "funded-encoding",
                    engine,
                    ExecutionRetentionLimits::managed_defaults(8),
                    QueryExecutionResources {
                        runtime_metrics,
                        ..Default::default()
                    },
                    None,
                ))
                .unwrap();
            assert!(matches!(verdict, DrainVerdict::Succeeded));
            let settled = settle_query_attempt(
                planned,
                verdict,
                table,
                runtime,
                &CaptureSettings {
                    budget_bytes: DEFAULT_RUN_METRICS_BYTES,
                    cancel_drain: Duration::from_secs(30),
                    cancellation: None,
                },
            )
            .unwrap();
            assert!(active_dropped.load(Ordering::SeqCst));
            assert!(task.upgrade().is_none());
            assert!(environment.upgrade().is_none());
            assert_eq!(calls.load(Ordering::SeqCst), 1);
            assert_eq!(pool.reserved(), P + W);
            assert_eq!(ledger.usage().registrations, 2);
            // Source declarations have retired. Occupy the rest of this same
            // original P subdivision so the owner's exact fee cannot be paid
            // a second time while live. This is no additional pool charge.
            let ballast = planning
                .reserve(P - QueryPlanningOwner::control_bytes().unwrap() - fee)
                .unwrap();
            assert!(planning.reserve(1).is_err());
            assert!(!values_dropped.load(Ordering::SeqCst));
            let output = settled.into_output().unwrap();
            let execution = &output.execution;
            assert_eq!(execution.total_rows, 2);
            let original = execution.retained.batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            assert_eq!(original.values().as_ref(), &[11, 22]);
            let alias = execution.retained.batches[0].column(0).slice(1, 1);
            let frame = encode_query_frame(
                output,
                QueryFrameFacts {
                    run_id: "funded-encoding",
                    sql: "select value from data",
                    target_revision: "funded-revision",
                    row_limit: 8,
                    cell_character_limit: 32,
                    payload_limit_bytes: payload_limit,
                },
            );
            if payload_limit == 1 {
                assert_eq!(frame.err().unwrap().code, "resultTooLarge");
            } else {
                let frame = frame.unwrap();
                let (_, _, decoded) = prisena_plugin_sdk::tabular_frame::decode_frame(&frame.bytes);
                let values = decoded[0]
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap();
                assert_eq!(values.values().as_ref(), &[11, 22]);
            }
            // The canonical owner drops with consumed RetainedRows, including
            // frame refusal; only the fixture's buffer-attached W follows alias.
            assert!(consumed.load(Ordering::SeqCst));
            assert!(weak_owner.upgrade().is_none());
            assert!(planning.reserve(fee).is_ok());
            // The escaped Arrow slice has no schema/guard/Task owner, but keeps
            // its own original W lease and therefore the same P alive.
            assert_eq!(
                alias
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .values()
                    .as_ref(),
                &[22]
            );
            assert!(!values_dropped.load(Ordering::SeqCst));
            assert_eq!(pool.reserved(), P + W);
            drop(alias);
            assert!(values_dropped.load(Ordering::SeqCst));
            assert_eq!(pool.reserved(), P);
            assert_eq!(ledger.usage().registrations, 1);
            drop(ballast);
            drop(planning);
            assert_eq!(pool.reserved(), 0);
            assert_eq!(ledger.usage().registrations, 0);
            memory.verify_zero().unwrap();
            memory.close().unwrap();
            assert_eq!(ledger.usage().accounts, 0);
            assert!(!ledger.usage().fault);
        }
    }
}
