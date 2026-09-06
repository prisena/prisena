//! Existing sibling-format Query adapters. Their format-native provider and
//! revision checks remain separate from the focused Parquet lifecycle.

use std::sync::Arc;

use datafusion::prelude::SessionContext;
use prisena_delta::DeltaExactObjectStoreOpen;
use prisena_query::ExecutionRunOutput;

use super::plan_read_only_query;
use crate::remote_access::{
    RemoteAccessErrorCode, RemoteReadPurpose, RemoteReadSummary, S3ObjectScope,
};
use crate::{
    AvroSession, CsvSession, DeltaInspectionSession, DeltaSessionFormat, DeltaSessionSource,
    FormatFileSessionSource, HudiInspectionSession, HudiSessionSource, IcebergInspectionSession,
    IcebergSessionSource, OrcSession, PaimonInspectionSession, PaimonSessionSource,
    RemoteOperationErrorCode, RemoteSessionOperation, SessionCommandError, TABLE_NAME,
    apply_remote_delta_live_read_failure, apply_remote_format_failure,
    apply_remote_hudi_live_read_failure, apply_remote_iceberg_live_read_failure,
    apply_remote_paimon_live_read_failure, avro_query, csv_query, ensure_avro_unchanged,
    ensure_csv_unchanged, ensure_orc_unchanged, orc_query, reject_latched_remote_format_failure,
    remote_operation_error, remote_operation_error_from_access, validate_format_query_source,
};

/// A borrowed Session admitted to a sibling-format Query. Parquet cannot be
/// represented here and therefore cannot reach these provider or guard paths.
#[derive(Clone, Copy)]
pub(super) enum Target<'a> {
    Orc(&'a OrcSession),
    Avro(&'a AvroSession),
    Csv(&'a CsvSession),
    Paimon(&'a PaimonInspectionSession),
    Iceberg(&'a IcebergInspectionSession),
    Delta(&'a DeltaInspectionSession),
    Hudi(&'a HudiInspectionSession),
}

pub(super) async fn run(
    context: &SessionContext,
    session: Target<'_>,
    session_id: &str,
    sql: &str,
    run_id: &str,
    preview_rows: usize,
    fresh_table_scope: Option<S3ObjectScope>,
) -> Result<(ExecutionRunOutput, Option<RemoteReadSummary>), SessionCommandError> {
    let operation_kind = RemoteSessionOperation::Query;
    let operation_scope = session_id.to_owned();
    let mut remote_format_query_guard = None;
    let mut remote_paimon_query_guard = None;
    let mut iceberg_query_guard = None;
    let mut iceberg_remote_query_guard = None;
    let mut delta_query_guard = None;
    let mut hudi_query_guard = None;
    match session {
        Target::Orc(orc) => {
            let provider = match &orc.source {
                FormatFileSessionSource::Local { path, .. } => {
                    ensure_orc_unchanged(orc).map_err(SessionCommandError::Local)?;
                    orc_query::table_provider(
                        Arc::clone(&orc.schema),
                        orc.subject.clone(),
                        path.clone(),
                        orc.query_limits.clone(),
                    )
                }
                FormatFileSessionSource::Remote {
                    object,
                    cancellation,
                    live_read_failure,
                    ..
                } => {
                    reject_latched_remote_format_failure(
                        operation_kind,
                        &operation_scope,
                        live_read_failure,
                    )?;
                    let operation = object.begin_read_with_cancellation(
                        RemoteReadPurpose::Query,
                        cancellation.clone(),
                    );
                    let provider = orc_query::remote_table_provider(
                        Arc::clone(&orc.schema),
                        orc.subject.clone(),
                        object.clone(),
                        operation.clone(),
                        orc.query_limits.clone(),
                    );
                    remote_format_query_guard =
                        Some((operation, object.clone(), Arc::clone(live_read_failure)));
                    provider
                }
            }
            .map_err(SessionCommandError::Local)?;
            context
                .register_table(TABLE_NAME, provider)
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register selected ORC file as `{TABLE_NAME}`: {error}"
                    ))
                })?;
        }
        Target::Avro(avro) => {
            let provider = match &avro.source {
                FormatFileSessionSource::Local { path, .. } => {
                    ensure_avro_unchanged(avro).map_err(SessionCommandError::Local)?;
                    avro_query::table_provider(
                        Arc::clone(&avro.schema),
                        path.clone(),
                        avro.policy.clone(),
                    )
                }
                FormatFileSessionSource::Remote {
                    object,
                    cancellation,
                    live_read_failure,
                    ..
                } => {
                    reject_latched_remote_format_failure(
                        operation_kind,
                        &operation_scope,
                        live_read_failure,
                    )?;
                    let operation = object.begin_read_with_cancellation(
                        RemoteReadPurpose::Query,
                        cancellation.clone(),
                    );
                    let provider = avro_query::remote_table_provider(
                        Arc::clone(&avro.schema),
                        object.clone(),
                        operation.clone(),
                        avro.policy.clone(),
                    );
                    remote_format_query_guard =
                        Some((operation, object.clone(), Arc::clone(live_read_failure)));
                    provider
                }
            }
            .map_err(SessionCommandError::Local)?;
            context
                .register_table(TABLE_NAME, provider)
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register selected Avro file as `{TABLE_NAME}`: {error}"
                    ))
                })?;
        }
        Target::Csv(csv) => {
            let provider = match &csv.source {
                FormatFileSessionSource::Local { path, .. } => {
                    ensure_csv_unchanged(csv).map_err(SessionCommandError::Local)?;
                    csv_query::table_provider(csv.subject.clone(), path.clone())
                }
                FormatFileSessionSource::Remote {
                    object,
                    cancellation,
                    live_read_failure,
                    ..
                } => {
                    reject_latched_remote_format_failure(
                        operation_kind,
                        &operation_scope,
                        live_read_failure,
                    )?;
                    let operation = object.begin_read_with_cancellation(
                        RemoteReadPurpose::Query,
                        cancellation.clone(),
                    );
                    let provider = csv_query::remote_table_provider(
                        csv.subject.clone(),
                        object.clone(),
                        operation.clone(),
                    );
                    remote_format_query_guard =
                        Some((operation, object.clone(), Arc::clone(live_read_failure)));
                    provider
                }
            }
            .map_err(SessionCommandError::Local)?;
            context
                .register_table(TABLE_NAME, provider)
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register selected CSV file as `{TABLE_NAME}`: {error}"
                    ))
                })?;
        }
        Target::Paimon(paimon) => {
            let pinned = match &paimon.source {
                PaimonSessionSource::Local => {
                    paimon
                        .format
                        .ensure_snapshot_present()
                        .map_err(SessionCommandError::Local)?;
                    paimon
                        .format
                        .ensure_live_sources_unchanged()
                        .map_err(SessionCommandError::Local)?;
                    paimon
                        .format
                        .queryable()
                        .map_err(SessionCommandError::Local)?
                        .clone()
                }
                PaimonSessionSource::Remote {
                    closure,
                    cancellation,
                    live_read_failure,
                    ..
                } => {
                    if let Some(code) = *live_read_failure
                        .lock()
                        .expect("remote Paimon Query failure lock poisoned")
                    {
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            code,
                            None,
                        ));
                    }
                    let (operator, operation) = closure
                        .operator_with_operation(
                            RemoteReadPurpose::Query,
                            Some(cancellation.clone()),
                        )
                        .map_err(|error| {
                            remote_operation_error_from_access(
                                operation_kind,
                                operation_scope.clone(),
                                error.code(),
                                None,
                            )
                        })?;
                    closure
                        .validate_all_with_operation(&operation)
                        .await
                        .map_err(|error| {
                            apply_remote_paimon_live_read_failure(
                                &paimon.format,
                                live_read_failure,
                                error.code(),
                            );
                            remote_operation_error_from_access(
                                operation_kind,
                                operation_scope.clone(),
                                error.code(),
                                Some(operation.failed_summary()),
                            )
                        })?;
                    let table = paimon
                        .format
                        .remote_queryable_with_operator(operator)
                        .await
                        .map_err(|_| {
                            if let Some(code) = operation.last_error_code() {
                                apply_remote_paimon_live_read_failure(
                                    &paimon.format,
                                    live_read_failure,
                                    code,
                                );
                                remote_operation_error_from_access(
                                    operation_kind,
                                    operation_scope.clone(),
                                    code,
                                    Some(operation.failed_summary()),
                                )
                            } else {
                                remote_operation_error(
                                    operation_kind,
                                    operation_scope.clone(),
                                    RemoteOperationErrorCode::QueryFailed,
                                    Some(operation.failed_summary()),
                                )
                            }
                        })?;
                    remote_paimon_query_guard =
                        Some((closure.clone(), operation, Arc::clone(live_read_failure)));
                    table
                }
            };
            let provider = paimon_datafusion::PaimonTableProvider::try_new(pinned.clone())
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register this Paimon table as `{TABLE_NAME}`: {error}"
                    ))
                })?;
            context
                .register_table(TABLE_NAME, Arc::new(provider))
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register this Paimon table as `{TABLE_NAME}`: {error}"
                    ))
                })?;
        }
        Target::Iceberg(iceberg) => {
            let provider = match &iceberg.source {
                IcebergSessionSource::Local { .. } => {
                    iceberg
                        .ensure_query_sources_unchanged()
                        .map_err(SessionCommandError::Local)?;
                    iceberg
                        .format
                        .query_provider()
                        .await
                        .map_err(|error| SessionCommandError::Local(error.to_string()))?
                }
                IcebergSessionSource::Remote {
                    closure,
                    cancellation,
                    live_read_failure,
                    ..
                } => {
                    reject_latched_remote_format_failure(
                        operation_kind,
                        &operation_scope,
                        live_read_failure,
                    )?;
                    let scope = fresh_table_scope.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::InvalidScope,
                            None,
                        )
                    })?;
                    let (store, operation) = closure
                        .store_with_scope(
                            scope,
                            RemoteReadPurpose::Query,
                            Some(cancellation.clone()),
                        )
                        .await
                        .map_err(|error| {
                            remote_operation_error_from_access(
                                operation_kind,
                                operation_scope.clone(),
                                error.code(),
                                None,
                            )
                        })?;
                    let provider = iceberg
                        .format
                        .query_provider_with_remote_store(store)
                        .await
                        .map_err(|_| {
                            if let Some(code) = operation.last_error_code() {
                                apply_remote_iceberg_live_read_failure(
                                    iceberg,
                                    live_read_failure,
                                    code,
                                );
                                remote_operation_error_from_access(
                                    operation_kind,
                                    operation_scope.clone(),
                                    code,
                                    Some(operation.failed_summary()),
                                )
                            } else {
                                remote_operation_error(
                                    operation_kind,
                                    operation_scope.clone(),
                                    RemoteOperationErrorCode::QueryFailed,
                                    Some(operation.failed_summary()),
                                )
                            }
                        })?;
                    iceberg_remote_query_guard =
                        Some((closure.clone(), operation, Arc::clone(live_read_failure)));
                    provider
                }
            };
            context
                .register_table(TABLE_NAME, provider.table_provider())
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register this Iceberg Snapshot as `{TABLE_NAME}`: {error}"
                    ))
                })?;
            iceberg_query_guard = Some(provider);
        }
        Target::Delta(delta) => {
            let provider = match (&delta.format, &delta.source) {
                (DeltaSessionFormat::Local(format), DeltaSessionSource::Local { .. }) => {
                    delta
                        .ensure_query_sources_unchanged()
                        .await
                        .map_err(SessionCommandError::Local)?;
                    format
                        .provider()
                        .await
                        .map_err(|error| SessionCommandError::Local(error.to_string()))?
                }
                (
                    DeltaSessionFormat::Remote(_),
                    DeltaSessionSource::Remote {
                        closure,
                        cancellation,
                        live_read_failure,
                        ..
                    },
                ) => {
                    reject_latched_remote_format_failure(
                        operation_kind,
                        &operation_scope,
                        live_read_failure,
                    )?;
                    let scope = fresh_table_scope.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::InvalidScope,
                            None,
                        )
                    })?;
                    let (store, operation) = closure
                        .object_store_with_scope(
                            scope,
                            RemoteReadPurpose::Query,
                            Some(cancellation.clone()),
                        )
                        .await
                        .map_err(|error| {
                            remote_operation_error_from_access(
                                operation_kind,
                                operation_scope.clone(),
                                error.code(),
                                None,
                            )
                        })?;
                    let version = delta
                        .overview
                        .format
                        .bound_version
                        .version
                        .as_str()
                        .parse::<u64>()
                        .map_err(|_| {
                            SessionCommandError::Local("Delta Version is not u64".to_owned())
                        })?;
                    let mut open = DeltaExactObjectStoreOpen::new(
                        store,
                        url::Url::parse("memory:///table").expect("static contained Delta URL"),
                        object_store::path::Path::from("table"),
                        version,
                    );
                    open.limits = delta.open_limits;
                    let query_table =
                        prisena_delta::open_exact_object_store(open)
                            .await
                            .map_err(|_| {
                                let code = operation
                                    .last_error_code()
                                    .unwrap_or(RemoteAccessErrorCode::ObjectChanged);
                                apply_remote_delta_live_read_failure(
                                    delta,
                                    live_read_failure,
                                    code,
                                );
                                remote_operation_error_from_access(
                                    operation_kind,
                                    operation_scope.clone(),
                                    code,
                                    Some(operation.failed_summary()),
                                )
                            })?;
                    let query_root = query_table.root();
                    if query_root.bound_version != delta.overview.format.bound_version {
                        apply_remote_delta_live_read_failure(
                            delta,
                            live_read_failure,
                            RemoteAccessErrorCode::ObjectChanged,
                        );
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteAccessErrorCode::ObjectChanged,
                            Some(operation.failed_summary()),
                        ));
                    }
                    let query_table = Arc::new(query_table);
                    let provider = query_table.provider().await.map_err(|_| {
                        let code = operation
                            .last_error_code()
                            .unwrap_or(RemoteAccessErrorCode::ObjectChanged);
                        apply_remote_delta_live_read_failure(delta, live_read_failure, code);
                        remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            code,
                            Some(operation.failed_summary()),
                        )
                    })?;
                    delta_query_guard = Some((
                        closure.clone(),
                        operation,
                        Arc::clone(&query_table),
                        Arc::clone(live_read_failure),
                    ));
                    provider
                }
                _ => {
                    return Err(SessionCommandError::Local(
                        "Delta Session format/source binding is inconsistent".to_owned(),
                    ));
                }
            };
            context
                .register_table(TABLE_NAME, provider)
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register this Delta Log Version as `{TABLE_NAME}`: {error}"
                    ))
                })?;
        }
        Target::Hudi(hudi) => {
            let provider = match &hudi.source {
                HudiSessionSource::Local { .. } => {
                    hudi.ensure_query_sources_unchanged()
                        .await
                        .map_err(SessionCommandError::Local)?;
                    hudi.format
                        .table_provider()
                        .map_err(|error| SessionCommandError::Local(error.to_string()))?
                }
                HudiSessionSource::Remote {
                    closure,
                    cancellation,
                    live_read_failure,
                    ..
                } => {
                    reject_latched_remote_format_failure(
                        operation_kind,
                        &operation_scope,
                        live_read_failure,
                    )?;
                    let scope = fresh_table_scope.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::InvalidScope,
                            None,
                        )
                    })?;
                    let (store, operation) = closure
                        .object_store_with_scope(
                            scope,
                            RemoteReadPurpose::Query,
                            Some(cancellation.clone()),
                        )
                        .await
                        .map_err(|error| {
                            apply_remote_hudi_live_read_failure(
                                hudi,
                                live_read_failure,
                                error.code(),
                            );
                            remote_operation_error_from_access(
                                operation_kind,
                                operation_scope.clone(),
                                error.code(),
                                None,
                            )
                        })?;
                    let provider = hudi
                        .format
                        .table_provider_with_object_store(store)
                        .await
                        .map_err(|_| {
                            if let Some(code) = operation.last_error_code() {
                                apply_remote_hudi_live_read_failure(hudi, live_read_failure, code);
                                remote_operation_error_from_access(
                                    operation_kind,
                                    operation_scope.clone(),
                                    code,
                                    Some(operation.failed_summary()),
                                )
                            } else {
                                remote_operation_error(
                                    operation_kind,
                                    operation_scope.clone(),
                                    RemoteOperationErrorCode::FormatFailure,
                                    Some(operation.failed_summary()),
                                )
                            }
                        })?;
                    hudi_query_guard =
                        Some((closure.clone(), operation, Arc::clone(live_read_failure)));
                    provider
                }
            };
            context
                .register_table(TABLE_NAME, provider)
                .map_err(|error| {
                    SessionCommandError::Local(format!(
                        "Could not register this Hudi completed Instant as `{TABLE_NAME}`: {error}"
                    ))
                })?;
        }
    }

    let dataframe = plan_read_only_query(context, sql).await.map_err(|error| {
        if let Some((operation, _, _)) = &remote_format_query_guard {
            remote_operation_error(
                operation_kind,
                operation_scope.clone(),
                RemoteOperationErrorCode::QueryFailed,
                Some(operation.failed_summary()),
            )
        } else if let Some((_, operation, _)) = &remote_paimon_query_guard {
            remote_operation_error(
                operation_kind,
                operation_scope.clone(),
                RemoteOperationErrorCode::QueryFailed,
                Some(operation.failed_summary()),
            )
        } else {
            SessionCommandError::Local(format!("SQL planning failed: {error}"))
        }
    })?;

    let output =
        match prisena_query::execute_datafusion_run(context, dataframe, run_id, preview_rows).await
        {
            Ok(output) => output,
            Err(error) => {
                if let (Target::Paimon(paimon), Some((_, operation, failure))) =
                    (session, &remote_paimon_query_guard)
                {
                    if let Some(code) = operation.last_error_code() {
                        apply_remote_paimon_live_read_failure(&paimon.format, failure, code);
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            code,
                            Some(operation.failed_summary()),
                        ));
                    }
                    return Err(remote_operation_error(
                        operation_kind,
                        operation_scope.clone(),
                        RemoteOperationErrorCode::QueryFailed,
                        Some(operation.failed_summary()),
                    ));
                }
                if let Some((operation, _, failure)) = &remote_format_query_guard {
                    if let Some(code) = operation.last_error_code() {
                        apply_remote_format_failure(failure, code);
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            code,
                            Some(operation.failed_summary()),
                        ));
                    }
                    return Err(remote_operation_error(
                        operation_kind,
                        operation_scope.clone(),
                        RemoteOperationErrorCode::QueryFailed,
                        Some(operation.failed_summary()),
                    ));
                }
                if let (Target::Iceberg(iceberg), Some((_, operation, failure))) =
                    (session, &iceberg_remote_query_guard)
                {
                    if let Some(code) = operation.last_error_code() {
                        apply_remote_iceberg_live_read_failure(iceberg, failure, code);
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            code,
                            Some(operation.failed_summary()),
                        ));
                    }
                    return Err(remote_operation_error(
                        operation_kind,
                        operation_scope.clone(),
                        RemoteOperationErrorCode::QueryFailed,
                        Some(operation.failed_summary()),
                    ));
                }
                if let (Target::Delta(delta), Some((_, operation, _, failure))) =
                    (session, &delta_query_guard)
                {
                    let code = operation
                        .last_error_code()
                        .unwrap_or(RemoteAccessErrorCode::ObjectChanged);
                    apply_remote_delta_live_read_failure(delta, failure, code);
                    return Err(remote_operation_error_from_access(
                        operation_kind,
                        operation_scope.clone(),
                        code,
                        Some(operation.failed_summary()),
                    ));
                }
                if let (Target::Hudi(hudi), Some((_, operation, live_read_failure))) =
                    (session, &hudi_query_guard)
                {
                    if let Some(code) = operation.last_error_code() {
                        apply_remote_hudi_live_read_failure(hudi, live_read_failure, code);
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            code,
                            Some(operation.failed_summary()),
                        ));
                    }
                    return Err(remote_operation_error(
                        operation_kind,
                        operation_scope.clone(),
                        RemoteOperationErrorCode::QueryFailed,
                        Some(operation.failed_summary()),
                    ));
                }
                return Err(SessionCommandError::Local(error));
            }
        };

    // Discard a completed Run if a path changed while the engine was reading
    // it. FileStamp is still a path observation, not descriptor-bound identity.
    match session {
        Target::Orc(orc) => {
            validate_format_query_source(
                &orc.source,
                &remote_format_query_guard,
                operation_kind,
                &operation_scope,
                || ensure_orc_unchanged(orc),
            )
            .await?;
        }
        Target::Avro(avro) => {
            validate_format_query_source(
                &avro.source,
                &remote_format_query_guard,
                operation_kind,
                &operation_scope,
                || ensure_avro_unchanged(avro),
            )
            .await?;
        }
        Target::Csv(csv) => {
            validate_format_query_source(
                &csv.source,
                &remote_format_query_guard,
                operation_kind,
                &operation_scope,
                || ensure_csv_unchanged(csv),
            )
            .await?;
        }
        Target::Paimon(paimon) => match &paimon.source {
            PaimonSessionSource::Local => {
                paimon
                    .format
                    .ensure_snapshot_present()
                    .map_err(SessionCommandError::Local)?;
                paimon
                    .format
                    .ensure_live_sources_unchanged()
                    .map_err(SessionCommandError::Local)?;
            }
            PaimonSessionSource::Remote { .. } => {
                let (closure, operation, failure) =
                    remote_paimon_query_guard.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::AdmissionFailed,
                            None,
                        )
                    })?;
                if let Err(error) = closure.validate_all_with_operation(operation).await {
                    apply_remote_paimon_live_read_failure(&paimon.format, failure, error.code());
                    return Err(remote_operation_error_from_access(
                        operation_kind,
                        operation_scope.clone(),
                        error.code(),
                        Some(operation.failed_summary()),
                    ));
                }
            }
        },
        Target::Iceberg(iceberg) => {
            let provider = iceberg_query_guard.as_ref().ok_or_else(|| {
                SessionCommandError::Local("Iceberg Query provider guard is missing".to_owned())
            })?;
            match &iceberg.source {
                IcebergSessionSource::Local { .. } => {
                    iceberg
                        .ensure_query_sources_unchanged()
                        .map_err(SessionCommandError::Local)?;
                    provider
                        .validate_after_query()
                        .await
                        .map_err(|error| SessionCommandError::Local(error.to_string()))?;
                }
                IcebergSessionSource::Remote { .. } => {
                    let (closure, operation, failure) =
                        iceberg_remote_query_guard.as_ref().ok_or_else(|| {
                            remote_operation_error(
                                operation_kind,
                                operation_scope.clone(),
                                RemoteOperationErrorCode::AdmissionFailed,
                                None,
                            )
                        })?;
                    if provider.validate_after_query().await.is_err() {
                        let code = operation
                            .last_error_code()
                            .unwrap_or(RemoteAccessErrorCode::ObjectChanged);
                        apply_remote_iceberg_live_read_failure(iceberg, failure, code);
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            code,
                            Some(operation.failed_summary()),
                        ));
                    }
                    if let Err(error) = closure.validate_with_operation(operation).await {
                        apply_remote_iceberg_live_read_failure(iceberg, failure, error.code());
                        return Err(remote_operation_error_from_access(
                            operation_kind,
                            operation_scope.clone(),
                            error.code(),
                            Some(operation.failed_summary()),
                        ));
                    }
                }
            }
        }
        Target::Delta(delta) => match &delta.source {
            DeltaSessionSource::Local { .. } => delta
                .ensure_query_sources_unchanged()
                .await
                .map_err(SessionCommandError::Local)?,
            DeltaSessionSource::Remote { .. } => {
                let (closure, operation, query_table, failure) =
                    delta_query_guard.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::AdmissionFailed,
                            None,
                        )
                    })?;
                if query_table.validate_provider_inventory().await.is_err() {
                    let code = operation
                        .last_error_code()
                        .unwrap_or(RemoteAccessErrorCode::ObjectChanged);
                    apply_remote_delta_live_read_failure(delta, failure, code);
                    return Err(remote_operation_error_from_access(
                        operation_kind,
                        operation_scope.clone(),
                        code,
                        Some(operation.failed_summary()),
                    ));
                }
                if let Err(error) = closure.validate_with_operation(operation).await {
                    apply_remote_delta_live_read_failure(delta, failure, error.code());
                    return Err(remote_operation_error_from_access(
                        operation_kind,
                        operation_scope.clone(),
                        error.code(),
                        Some(operation.failed_summary()),
                    ));
                }
            }
        },
        Target::Hudi(hudi) => match &hudi.source {
            HudiSessionSource::Local { .. } => hudi
                .ensure_query_sources_unchanged()
                .await
                .map_err(SessionCommandError::Local)?,
            HudiSessionSource::Remote { .. } => {
                let (closure, operation, live_read_failure) =
                    hudi_query_guard.as_ref().ok_or_else(|| {
                        remote_operation_error(
                            operation_kind,
                            operation_scope.clone(),
                            RemoteOperationErrorCode::AdmissionFailed,
                            None,
                        )
                    })?;
                if let Err(error) = closure.validate_with_operation(operation).await {
                    apply_remote_hudi_live_read_failure(hudi, live_read_failure, error.code());
                    return Err(remote_operation_error_from_access(
                        operation_kind,
                        operation_scope.clone(),
                        error.code(),
                        Some(operation.failed_summary()),
                    ));
                }
            }
        },
    }

    let remote_read_summary = remote_format_query_guard
        .as_ref()
        .map(|(operation, _, _)| operation.successful_summary())
        .or_else(|| {
            remote_paimon_query_guard
                .as_ref()
                .map(|(_, operation, _)| operation.successful_summary())
        })
        .or_else(|| {
            iceberg_remote_query_guard
                .as_ref()
                .map(|(_, operation, _)| operation.successful_summary())
        });
    let remote_read_summary = remote_read_summary.or_else(|| {
        delta_query_guard
            .as_ref()
            .map(|(_, operation, _, _)| operation.successful_summary())
    });
    let remote_read_summary = remote_read_summary.or_else(|| {
        hudi_query_guard
            .as_ref()
            .map(|(_, operation, _)| operation.successful_summary())
    });
    Ok((output, remote_read_summary))
}
