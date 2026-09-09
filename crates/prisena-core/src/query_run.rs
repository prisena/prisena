//! Session-owned Query lifecycle: admission, one frozen target binding, one
//! engine run, source validation, and a successful response. Source adapters
//! retain their own revision guards; no query can publish before they finish.

use std::sync::atomic::Ordering;
use std::time::Instant;

use datafusion::dataframe::DataFrame;
use datafusion::error::DataFusionError;
use datafusion::prelude::{SQLOptions, SessionContext};
use prisena_hudi::HudiQueryAvailability;
use prisena_iceberg::IcebergQueryAvailability;
use prisena_model::{elapsed_millis, make_scoped_id};

use crate::connection_registry::AccessLease;
use crate::remote_access::{RemoteReadBudgetPolicy, S3ConnectionClient, S3ObjectScope};
use crate::{
    CommandResult, FileOverview, InspectionSession, QueryResult, QueryScanAccountAvailability,
    RemoteSessionOperation, RunStatus, RunTargetBinding, SessionCommandError, Workbench,
    application_preferences, inspection_session, query_engine_config,
    remote_operation_error_from_access,
};

mod other_targets;
mod parquet;

enum QueryTarget<'a> {
    Parquet(&'a crate::ParquetSession),
    Other(other_targets::Target<'a>),
}

pub async fn run_query(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
) -> CommandResult<QueryResult> {
    run_query_with_typed_error(state, session_id, sql, preview_rows)
        .await
        .map_err(|error| error.to_string())
}

pub async fn run_query_with_typed_error(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
) -> Result<QueryResult, SessionCommandError> {
    run_query_with_settings(
        state,
        session_id,
        sql,
        preview_rows,
        application_preferences::QueryEngineSection::default().effective(),
    )
    .await
}

/// Runs one query with the Query Engine settings in effect. Those settings are
/// read once per Run by the caller that owns the settings document, which is
/// what makes their Effect Timing Class `nextRun`.
pub async fn run_query_with_settings(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
    query_engine: application_preferences::EffectiveQueryEngine,
) -> Result<QueryResult, SessionCommandError> {
    run_query_with_settings_and_remote_table_scope(
        state,
        session_id,
        sql,
        preview_rows,
        query_engine,
        None,
    )
    .await
}

// These names remain part of the existing core API. Each uses the same fresh
// lease-to-scope handoff; the bound Session still chooses its format adapter.
pub use run_remote_table_query_with_settings as run_remote_delta_query_with_settings;
pub use run_remote_table_query_with_settings as run_remote_hudi_query_with_settings;
pub use run_remote_table_query_with_settings as run_remote_iceberg_query_with_settings;

#[cfg(test)]
pub(crate) use self::{
    run_remote_table_query_with_scope as run_remote_delta_query_with_scope,
    run_remote_table_query_with_scope as run_remote_hudi_query_with_scope,
    run_remote_table_query_with_scope as run_remote_iceberg_query_with_scope,
};

pub async fn run_remote_table_query_with_settings(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
    query_engine: application_preferences::EffectiveQueryEngine,
    fresh_lease: AccessLease,
) -> Result<QueryResult, SessionCommandError> {
    let client = S3ConnectionClient::from_lease(fresh_lease, RemoteReadBudgetPolicy::default())
        .map_err(|error| {
            remote_operation_error_from_access(
                RemoteSessionOperation::Query,
                session_id.to_owned(),
                error.code(),
                None,
            )
        })?;
    run_query_with_settings_and_remote_table_scope(
        state,
        session_id,
        sql,
        preview_rows,
        query_engine,
        Some(client.mounted_scope()),
    )
    .await
}

#[cfg(test)]
pub(crate) async fn run_remote_table_query_with_scope(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
    fresh_scope: S3ObjectScope,
) -> Result<QueryResult, SessionCommandError> {
    run_query_with_settings_and_remote_table_scope(
        state,
        session_id,
        sql,
        preview_rows,
        application_preferences::QueryEngineSection::default().effective(),
        Some(fresh_scope),
    )
    .await
}

async fn run_query_with_settings_and_remote_table_scope(
    state: &Workbench,
    session_id: &str,
    sql: String,
    preview_rows: usize,
    query_engine: application_preferences::EffectiveQueryEngine,
    fresh_table_scope: Option<S3ObjectScope>,
) -> Result<QueryResult, SessionCommandError> {
    let sql = sql.trim().to_string();
    if sql.is_empty() {
        return Err(SessionCommandError::Local("SQL is empty".to_string()));
    }

    // The first prototype intentionally allows one complete run at a time.
    let _run_guard = state.process_runtime.run_gate.lock().await;
    let _window_run = state
        .process_runtime
        .open_scheduler
        .query(state.open_window)
        .map_err(SessionCommandError::Local)?;
    let session = inspection_session(state, session_id)
        .await
        .map_err(SessionCommandError::Local)?;
    if let InspectionSession::Iceberg(iceberg) = &session
        && let IcebergQueryAvailability::Disabled { reason, .. } =
            iceberg.format.query_availability()
    {
        return Err(SessionCommandError::Local(reason));
    }
    if let InspectionSession::Hudi(hudi) = &session
        && let HudiQueryAvailability::Disabled { reason, .. } = hudi.format.query_availability()
    {
        return Err(SessionCommandError::Local(reason));
    }
    let run_number = state.run_sequence.fetch_add(1, Ordering::Relaxed) + 1;
    let run_id = make_scoped_id("run", run_number);
    let started = Instant::now();
    let context = query_engine_config::build_session_context(query_engine)
        .map_err(|error| SessionCommandError::Local(error.to_string()))?;
    let target_binding = target_binding(&session)?;
    let query_scan_account_availability = match &target_binding {
        RunTargetBinding::ParquetFile { .. }
        | RunTargetBinding::OrcFile { .. }
        | RunTargetBinding::AvroFile { .. }
        | RunTargetBinding::CsvFile { .. }
        | RunTargetBinding::IcebergTable { .. }
        | RunTargetBinding::DeltaTable { .. }
        | RunTargetBinding::HudiTable { .. } => QueryScanAccountAvailability::no_paimon_scan(),
        RunTargetBinding::PaimonTable { .. } => {
            QueryScanAccountAvailability::dependency_observer_unavailable()
        }
    };
    let query_target = match &session {
        InspectionSession::Parquet(session) => QueryTarget::Parquet(session),
        InspectionSession::Orc(session) => QueryTarget::Other(other_targets::Target::Orc(session)),
        InspectionSession::Avro(session) => {
            QueryTarget::Other(other_targets::Target::Avro(session))
        }
        InspectionSession::Csv(session) => QueryTarget::Other(other_targets::Target::Csv(session)),
        InspectionSession::Paimon(session) => {
            QueryTarget::Other(other_targets::Target::Paimon(session))
        }
        InspectionSession::Iceberg(session) => {
            QueryTarget::Other(other_targets::Target::Iceberg(session))
        }
        InspectionSession::Delta(session) => {
            QueryTarget::Other(other_targets::Target::Delta(session))
        }
        InspectionSession::Hudi(session) => {
            QueryTarget::Other(other_targets::Target::Hudi(session))
        }
    };
    let (output, remote_read_summary) = match query_target {
        QueryTarget::Parquet(session) => {
            parquet::run(&context, session, session_id, &sql, &run_id, preview_rows).await?
        }
        QueryTarget::Other(target) => {
            other_targets::run(
                &context,
                target,
                session_id,
                &sql,
                &run_id,
                preview_rows,
                fresh_table_scope,
            )
            .await?
        }
    };
    Ok(QueryResult {
        run_id,
        status: RunStatus::Completed,
        duration_ms: elapsed_millis(started),
        sql,
        target_binding,
        plan_evidence: output.plan_evidence,
        columns: output.columns,
        rows: output.rows,
        total_rows: output.total_rows,
        total_batches: output.total_batches,
        batches: output.batches,
        query_scan_account_availability,
        remote_read_summary,
    })
}

/// The shared statement policy runs before every target reaches execution.
/// Some registered table-format providers expose `insert_into`; relaxing this
/// policy touches the process-wide read-only boundary in ADR-0027.
async fn plan_read_only_query(
    context: &SessionContext,
    sql: &str,
) -> Result<DataFrame, DataFusionError> {
    let sql_options = SQLOptions::new()
        .with_allow_ddl(false)
        .with_allow_dml(false)
        .with_allow_statements(false);
    context.sql_with_options(sql, sql_options).await
}

fn target_binding(session: &InspectionSession) -> Result<RunTargetBinding, SessionCommandError> {
    Ok(match session.overview() {
        FileOverview::ParquetFile {
            overview,
            source_access,
            ..
        } => RunTargetBinding::ParquetFile {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            source_access,
        },
        FileOverview::OrcFile {
            overview,
            source_access,
            ..
        } => RunTargetBinding::OrcFile {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            source_access,
        },
        FileOverview::AvroFile {
            overview,
            source_access,
            ..
        } => RunTargetBinding::AvroFile {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            source_access,
        },
        FileOverview::CsvFile {
            overview,
            source_access,
            ..
        } => RunTargetBinding::CsvFile {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            source_access,
        },
        FileOverview::PaimonTable {
            overview,
            source_access,
            ..
        } => RunTargetBinding::PaimonTable {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            branch: overview.branch.clone(),
            // A table with no bound snapshot is never queryable, so this holds
            // by the time a Run can exist.
            snapshot_id: overview.snapshot_id.ok_or_else(|| {
                SessionCommandError::Local(
                    "This table has no bound snapshot to run against".to_string(),
                )
            })?,
            schema_id: overview.schema_id,
            source_access,
        },
        FileOverview::IcebergTable {
            overview,
            source_access,
            ..
        } => RunTargetBinding::IcebergTable {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            metadata_sha256: overview.format.bound_snapshot.metadata_sha256.clone(),
            reference: overview.format.bound_snapshot.reference.clone(),
            snapshot_id: overview.format.bound_snapshot.snapshot_id.clone(),
            sequence_number: overview.format.bound_snapshot.sequence_number.clone(),
            schema_id: overview.format.bound_snapshot.schema_id,
            source_access,
        },
        FileOverview::DeltaTable {
            overview,
            source_access,
            ..
        } => RunTargetBinding::DeltaTable {
            source_name: overview.source_name.clone(),
            source_revision: overview.source_revision.clone(),
            version: overview.format.bound_version.version.as_str().to_owned(),
            log_fingerprint: overview.format.bound_version.log_fingerprint.clone(),
            table_id: overview.format.bound_version.table_id.clone(),
            source_access,
        },
        FileOverview::HudiTable {
            overview,
            source_access,
            ..
        } => {
            let HudiQueryAvailability::Available {
                provider_revision, ..
            } = &overview.format.query
            else {
                return Err(SessionCommandError::Local(
                    "This Hudi completed Instant is not queryable".to_owned(),
                ));
            };
            RunTargetBinding::HudiTable {
                source_name: overview.source_name.clone(),
                source_revision: overview.source_revision.clone(),
                requested_time: overview.format.bound_instant.requested_time.clone(),
                completion_time: overview.format.bound_instant.completion_time.clone(),
                action: overview.format.bound_instant.action.clone(),
                table_type: overview.format.table_contract.table_type.clone(),
                table_version: overview.format.table_contract.table_version.clone(),
                timeline_layout_version: overview
                    .format
                    .table_contract
                    .timeline_layout_version
                    .clone(),
                closure_sha256: overview.format.fingerprints.closure_sha256.clone(),
                provider_revision: provider_revision.clone(),
                source_access,
            }
        }
    })
}
