//! One Parquet Query's source binding. Local path checks and guarded remote
//! reads share the execution lifecycle while keeping their witnesses distinct.

use std::sync::{Arc, Mutex};

use datafusion::error::DataFusionError;
use datafusion::prelude::{ParquetReadOptions, SessionContext};
use prisena_parquet::{ParquetSubject, ensure_unchanged};
use prisena_query::ExecutionRunOutput;

use super::plan_read_only_query;
use crate::remote_access::{
    BoundS3Object, RemoteAccessErrorCode, RemoteReadOperation, RemoteReadPurpose, RemoteReadSummary,
};
use crate::{
    ParquetSession, ParquetSessionSource, RemoteOperationErrorCode, RemoteSessionOperation,
    SessionCommandError, TABLE_NAME, apply_remote_live_read_failure, remote_operation_error,
    remote_operation_error_from_access, remote_parquet_query,
};

pub(super) async fn run(
    context: &SessionContext,
    session: &ParquetSession,
    session_id: &str,
    sql: &str,
    run_id: &str,
    preview_rows: usize,
) -> Result<(ExecutionRunOutput, Option<RemoteReadSummary>), SessionCommandError> {
    let prepared = PreparedParquetQuery::prepare(context, session, session_id).await?;
    let dataframe = plan_read_only_query(context, sql)
        .await
        .map_err(|error| prepared.planning_error(error))?;
    let output = prisena_query::execute_datafusion_run(context, dataframe, run_id, preview_rows)
        .await
        .map_err(|error| prepared.execution_error(error))?;
    let summary = prepared.validate_after_run().await?;
    Ok((output, summary))
}

struct PreparedParquetQuery<'a> {
    session_id: &'a str,
    source: PreparedSource<'a>,
}

enum PreparedSource<'a> {
    Local {
        subject: &'a ParquetSubject,
    },
    Remote {
        subject: &'a ParquetSubject,
        object: &'a BoundS3Object,
        operation: RemoteReadOperation,
        live_read_failure: &'a Arc<Mutex<Option<RemoteAccessErrorCode>>>,
    },
}

impl<'a> PreparedParquetQuery<'a> {
    async fn prepare(
        context: &SessionContext,
        session: &'a ParquetSession,
        session_id: &'a str,
    ) -> Result<Self, SessionCommandError> {
        let subject = &session.subject;
        let source = match &session.source {
            ParquetSessionSource::Local => {
                ensure_unchanged(subject).map_err(SessionCommandError::Local)?;
                let path = subject
                    .local_path()
                    .map_err(SessionCommandError::Local)?
                    .to_str()
                    .ok_or_else(|| {
                        SessionCommandError::Local(
                            "The selected file path is not valid UTF-8".to_string(),
                        )
                    })?;
                context
                    .register_parquet(TABLE_NAME, path, ParquetReadOptions::default())
                    .await
                    .map_err(|error| {
                        SessionCommandError::Local(format!(
                            "Could not register selected Parquet file as `{TABLE_NAME}`: {error}"
                        ))
                    })?;
                PreparedSource::Local { subject }
            }
            ParquetSessionSource::Remote {
                object,
                cancellation,
                live_read_failure,
                ..
            } => {
                if subject.ensure_live_reads_available().is_err() {
                    let code = live_read_failure
                        .lock()
                        .expect("remote Live Read failure lock poisoned")
                        .unwrap_or(RemoteAccessErrorCode::RevisionGuardUnavailable);
                    return Err(remote_operation_error_from_access(
                        RemoteSessionOperation::Query,
                        session_id.to_owned(),
                        code,
                        None,
                    ));
                }
                let operation = object
                    .begin_read_with_cancellation(RemoteReadPurpose::Query, cancellation.clone());
                let provider = remote_parquet_query::table_provider(
                    subject.clone(),
                    object.clone(),
                    operation.clone(),
                )
                .map_err(|_| query_failure(session_id, &operation))?;
                context
                    .register_table(TABLE_NAME, provider)
                    .map_err(|_| query_failure(session_id, &operation))?;
                PreparedSource::Remote {
                    subject,
                    object,
                    operation,
                    live_read_failure,
                }
            }
        };
        Ok(Self { session_id, source })
    }

    fn planning_error(&self, error: DataFusionError) -> SessionCommandError {
        match &self.source {
            PreparedSource::Local { .. } => {
                SessionCommandError::Local(format!("SQL planning failed: {error}"))
            }
            PreparedSource::Remote { operation, .. } => query_failure(self.session_id, operation),
        }
    }

    fn execution_error(&self, error: String) -> SessionCommandError {
        match &self.source {
            PreparedSource::Local { .. } => SessionCommandError::Local(error),
            PreparedSource::Remote {
                subject,
                operation,
                live_read_failure,
                ..
            } => {
                if let Some(code) = operation.last_error_code() {
                    apply_remote_live_read_failure(subject, live_read_failure, code);
                    return remote_operation_error_from_access(
                        RemoteSessionOperation::Query,
                        self.session_id.to_owned(),
                        code,
                        Some(operation.failed_summary()),
                    );
                }
                query_failure(self.session_id, operation)
            }
        }
    }

    /// Consume the prepared binding only after full execution. A changed source
    /// discards the completed output; a successful response gets a read summary
    /// only after the final witness check. Local stamps remain path observations.
    async fn validate_after_run(self) -> Result<Option<RemoteReadSummary>, SessionCommandError> {
        match self.source {
            PreparedSource::Local { subject } => {
                ensure_unchanged(subject).map_err(SessionCommandError::Local)?;
                Ok(None)
            }
            PreparedSource::Remote {
                subject,
                object,
                operation,
                live_read_failure,
            } => {
                if let Err(error) = operation.validate_current_revision(object).await {
                    apply_remote_live_read_failure(subject, live_read_failure, error.code());
                    return Err(remote_operation_error_from_access(
                        RemoteSessionOperation::Query,
                        self.session_id.to_owned(),
                        error.code(),
                        Some(operation.failed_summary()),
                    ));
                }
                Ok(Some(operation.successful_summary()))
            }
        }
    }
}

fn query_failure(session_id: &str, operation: &RemoteReadOperation) -> SessionCommandError {
    remote_operation_error(
        RemoteSessionOperation::Query,
        session_id.to_owned(),
        RemoteOperationErrorCode::QueryFailed,
        Some(operation.failed_summary()),
    )
}
