//! A bounded Live Read into a File Tab's Preview, without a Query Run or Plan.

use datafusion::arrow::util::display::array_value_to_string;
use futures_util::StreamExt;
use prisena_model::{DataTypeFamily, truncate_chars};
use serde::Serialize;
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::OwnedMutexGuard;

use crate::remote_access::RemoteReadPurpose;
use crate::{
    CommandResult, FormatLiveReadResult, InspectionSession, PaimonSessionSource,
    RemoteOperationErrorCode, RemoteSessionOperation, SessionCommandError, Workbench,
    apply_remote_paimon_live_read_failure, inspection_session, remote_operation_error,
    remote_operation_error_from_access,
};
pub use prisena_paimon::PaimonPreviewScope;

const MAX_OFFSET: usize = 500;
const MAX_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaimonRowsPreview {
    evidence_origin: &'static str,
    offset: usize,
    limit: usize,
    total: usize,
    total_is_exact: bool,
    columns: Vec<PaimonPreviewColumn>,
    rows: Vec<Vec<Value>>,
    total_columns: usize,
    byte_limited: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct PaimonPreviewColumn {
    name: String,
    #[serde(rename = "type")]
    data_type: String,
    type_family: DataTypeFamily,
}

pub async fn preview_paimon_rows(
    state: &Workbench,
    session_id: String,
    scope: PaimonPreviewScope,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonRowsPreview> {
    preview_paimon_rows_with_typed_error(state, session_id, scope, offset, limit)
        .await
        .map(|result| result.evidence)
        .map_err(|error| error.to_string())
}

pub async fn preview_paimon_rows_with_typed_error(
    state: &Workbench,
    session_id: String,
    scope: PaimonPreviewScope,
    offset: usize,
    limit: usize,
) -> Result<FormatLiveReadResult<PaimonRowsPreview>, SessionCommandError> {
    if offset > MAX_OFFSET {
        return Err(SessionCommandError::Local(
            "Paimon Preview is limited to offsets through 500; use Query for a larger scan."
                .to_owned(),
        ));
    }
    let limit = if limit == 0 { 50 } else { limit.min(100) };
    let guard = Arc::new(
        state
            .process_runtime
            .run_gate
            .clone()
            .try_lock_owned()
            .map_err(|_| {
                "A Run or Paimon Preview is already executing. Try Preview again when it finishes."
                    .to_owned()
            })
            .map_err(SessionCommandError::Local)?,
    );
    let session = inspection_session(state, &session_id)
        .await
        .map_err(SessionCommandError::Local)?;
    let InspectionSession::Paimon(paimon) = session else {
        return Err(SessionCommandError::Local(
            "Logical Paimon Preview requires a Paimon Session.".to_owned(),
        ));
    };
    if let PaimonSessionSource::Remote {
        closure,
        cancellation,
        live_read_failure,
        ..
    } = &paimon.source
    {
        if let Some(code) = *live_read_failure
            .lock()
            .expect("remote Paimon Preview failure lock poisoned")
        {
            return Err(remote_operation_error_from_access(
                RemoteSessionOperation::Preview,
                session_id,
                code,
                None,
            ));
        }
        let (operator, operation) = closure
            .operator_with_operation(RemoteReadPurpose::LiveRead, Some(cancellation.clone()))
            .map_err(|error| {
                remote_operation_error_from_access(
                    RemoteSessionOperation::Preview,
                    session_id.clone(),
                    error.code(),
                    None,
                )
            })?;
        let failure = |code| {
            if let Some(code) = code {
                apply_remote_paimon_live_read_failure(&paimon.format, live_read_failure, code);
                remote_operation_error_from_access(
                    RemoteSessionOperation::Preview,
                    session_id.clone(),
                    code,
                    Some(operation.failed_summary()),
                )
            } else {
                remote_operation_error(
                    RemoteSessionOperation::Preview,
                    session_id.clone(),
                    RemoteOperationErrorCode::FormatFailure,
                    Some(operation.failed_summary()),
                )
            }
        };
        let result = tokio::time::timeout(std::time::Duration::from_secs(30), async {
            closure
                .validate_all_with_operation(&operation)
                .await
                .map_err(|error| failure(Some(error.code())))?;
            let read = paimon
                .format
                .prepare_remote_preview_read(&scope, operator)
                .await
                .map_err(|_| failure(operation.last_error_code()))?;
            let preview = collect_preview_window(read, offset, limit)
                .await
                .map_err(|_| failure(operation.last_error_code()))?;
            closure
                .validate_all_with_operation(&operation)
                .await
                .map_err(|error| failure(Some(error.code())))?;
            Ok::<_, SessionCommandError>(preview)
        })
        .await
        .map_err(|_| {
            remote_operation_error(
                RemoteSessionOperation::Preview,
                session_id.clone(),
                RemoteOperationErrorCode::Timeout,
                Some(operation.failed_summary()),
            )
        })??;
        let result = FormatLiveReadResult::remote(result, operation.successful_summary());
        // The remote envelope is part of the same response bound, not an
        // unaccounted addition to an already full Preview payload.
        if serde_json::to_vec(&result)
            .map_err(|_| failure(None))?
            .len()
            > MAX_BYTES
        {
            return Err(failure(None));
        }
        return Ok(result);
    }
    tokio::time::timeout(std::time::Duration::from_secs(30), async {
        validate_preview_sources(paimon.format.clone(), guard.clone()).await?;
        let read = paimon.format.prepare_preview_read(&scope).await?;
        let result = collect_preview_window(read, offset, limit).await?;
        validate_preview_sources(paimon.format.clone(), guard.clone()).await?;
        Ok(result)
    })
    .await
    .map_err(|_| {
        "Paimon Preview exceeded its 30-second read window; use Query for a larger scan.".to_owned()
    })
    .map_err(SessionCommandError::Local)?
    .map(FormatLiveReadResult::local)
    .map_err(SessionCommandError::Local)
}

async fn validate_preview_sources(
    format: Arc<prisena_paimon::PaimonSession>,
    guard: Arc<OwnedMutexGuard<()>>,
) -> CommandResult<()> {
    validation_under_gate(guard, move || {
        format.ensure_snapshot_present()?;
        format.ensure_live_sources_unchanged()
    })
    .await
}

async fn validation_under_gate(
    guard: Arc<OwnedMutexGuard<()>>,
    validate: impl FnOnce() -> CommandResult<()> + Send + 'static,
) -> CommandResult<()> {
    // Dropping the caller's future (deadline or cancellation) does not stop a
    // started blocking job. Its own guard reference keeps the shared execution
    // gate closed until the filesystem work actually finishes.
    tokio::task::spawn_blocking(move || {
        let _guard = guard;
        validate()
    })
    .await
    .map_err(|error| format!("Paimon Preview source validation worker failed: {error}"))?
}

async fn collect_preview_window(
    read: prisena_paimon::PaimonPreviewRead,
    offset: usize,
    limit: usize,
) -> CommandResult<PaimonRowsPreview> {
    let columns = read
        .schema
        .fields()
        .iter()
        .map(|field| PaimonPreviewColumn {
            name: field.name().clone(),
            data_type: field.data_type().to_string(),
            type_family: DataTypeFamily::of_arrow(field.data_type()),
        })
        .collect();
    let mut result = PaimonRowsPreview {
        evidence_origin: "native",
        offset,
        limit,
        total: 0,
        total_is_exact: true,
        columns,
        rows: Vec::new(),
        total_columns: read.total_columns,
        byte_limited: false,
    };
    let mut stream = read.stream;
    let mut seen = 0;
    let mut bytes = 0;
    'batches: while let Some(batch) = stream.next().await {
        let batch = batch.map_err(|error| format!("Paimon Preview failed: {error}"))?;
        for index in 0..batch.num_rows() {
            seen += 1;
            if seen <= offset {
                continue;
            }
            if result.rows.len() == limit {
                result.total_is_exact = false;
                break 'batches;
            }
            let row = batch
                .columns()
                .iter()
                .map(|column| {
                    if column.is_null(index) {
                        return Ok(Value::Null);
                    }
                    array_value_to_string(column.as_ref(), index)
                        .map(|value| {
                            Value::String(if value.chars().count() > 4096 {
                                // The shared helper appends one ellipsis character;
                                // the wire bound includes that character too.
                                truncate_chars(value, 4095)
                            } else {
                                value
                            })
                        })
                        .map_err(|error| error.to_string())
                })
                .collect::<Result<Vec<_>, String>>()?;
            bytes += serde_json::to_vec(&row)
                .map_err(|error| error.to_string())?
                .len();
            if bytes > MAX_BYTES - 64 * 1024 {
                result.byte_limited = true;
                result.total_is_exact = false;
                break 'batches;
            }
            result.rows.push(row);
        }
    }
    drop(stream);
    result.total = seen;
    result.offset = offset.min(seen);
    if serde_json::to_vec(&result)
        .map_err(|error| error.to_string())?
        .len()
        > MAX_BYTES
    {
        return Err("Paimon Preview exceeds its 2 MiB response bound.".to_owned());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{open_paimon_table_directory, run_query};
    use prisena_paimon::{PaimonAccountPageKind, PaimonAccountPageRequest};

    fn fixture(name: &str) -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-data/paimon")
            .join(name)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn validation_yields_the_runtime_and_pins_the_gate_until_actual_completion() {
        use std::time::Duration;
        let gate = Arc::new(tokio::sync::Mutex::new(()));
        let guard = Arc::new(gate.clone().try_lock_owned().unwrap());
        let (release, blocked) = std::sync::mpsc::channel();
        let (started, wait_started) = std::sync::mpsc::channel();
        let fallback_release = release.clone();
        // Only a fail-safe for the old inline implementation: it must not
        // deadlock the test's single runtime thread on recv().
        let watchdog = std::thread::spawn(move || {
            if wait_started.recv_timeout(Duration::from_secs(2)).is_ok() {
                std::thread::sleep(Duration::from_millis(100));
                let _ = fallback_release.send(());
            }
        });
        let validation = validation_under_gate(guard, move || {
            started.send(()).unwrap();
            blocked.recv_timeout(Duration::from_secs(2)).unwrap();
            Ok(())
        });
        let result = tokio::time::timeout(Duration::from_millis(10), validation).await;
        assert!(
            result.is_err(),
            "the validation must yield so its deadline can fire"
        );
        assert!(
            gate.try_lock().is_err(),
            "timeout must not release a still-running validation's gate"
        );
        release.send(()).unwrap();
        let released = tokio::time::timeout(Duration::from_secs(2), gate.lock())
            .await
            .expect("the worker releases the gate after its actual completion");
        drop(released);
        watchdog.join().unwrap();
    }

    #[tokio::test]
    async fn paimon_preview_refuses_a_busy_execution_gate_without_waiting() {
        let state = Workbench::default();
        let opened = open_paimon_table_directory(&state, fixture("append_only"))
            .await
            .unwrap();
        let guard = state.process_runtime.run_gate.lock().await;
        let error = tokio::time::timeout(
            std::time::Duration::from_millis(100),
            preview_paimon_rows(
                &state,
                opened.session_id().to_owned(),
                PaimonPreviewScope::Table,
                0,
                1,
            ),
        )
        .await
        .expect("Preview must report a busy gate immediately")
        .unwrap_err();
        assert!(error.contains("already executing"), "{error}");
        drop(guard);
        assert!(
            preview_paimon_rows(
                &state,
                opened.session_id().to_owned(),
                PaimonPreviewScope::Table,
                0,
                1
            )
            .await
            .is_ok()
        );
    }

    #[tokio::test]
    async fn paimon_preview_bounds_cells_bytes_and_stops_after_lookahead() {
        use datafusion::arrow::{
            array::StringArray,
            datatypes::{DataType, Field, Schema},
            record_batch::RecordBatch,
        };
        use std::sync::Arc;
        let schema = Arc::new(Schema::new(
            (0..64)
                .map(|index| Field::new(format!("c{index}"), DataType::Utf8, false))
                .collect::<Vec<_>>(),
        ));
        let value = "界".repeat(5000);
        let batch = RecordBatch::try_new(
            schema.clone(),
            (0..64)
                .map(|_| Arc::new(StringArray::from(vec![value.as_str(); 100])) as _)
                .collect(),
        )
        .unwrap();
        let read = prisena_paimon::PaimonPreviewRead {
            schema,
            total_columns: 64,
            stream: Box::pin(tokio_stream::iter(vec![Ok(batch)])),
        };
        let preview = collect_preview_window(read, 0, 100).await.unwrap();
        assert!(preview.byte_limited);
        assert!(!preview.rows.is_empty());
        assert!(preview.rows.len() < 100);
        assert!(!preview.total_is_exact);
        assert_eq!(preview.total, preview.rows.len() + 1);
        assert!(serde_json::to_vec(&preview).unwrap().len() <= MAX_BYTES);
        assert!(preview.rows[0][0].as_str().unwrap().chars().count() <= 4096);

        let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::Utf8, false)]));
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![Arc::new(StringArray::from(vec!["a", "b", "c"]))],
        )
        .unwrap();
        let read = prisena_paimon::PaimonPreviewRead {
            schema,
            total_columns: 1,
            stream: Box::pin(tokio_stream::iter(vec![Ok(batch)]).chain(
                futures_util::stream::once(async {
                    panic!("Preview must stop before reading the next batch")
                }),
            )),
        };
        let preview = collect_preview_window(read, 0, 1).await.unwrap();
        assert_eq!(preview.rows, vec![vec![Value::String("a".to_owned())]]);
        assert_eq!(preview.total, 2);
        assert!(!preview.total_is_exact);
    }

    #[tokio::test]
    async fn paimon_logical_preview_matches_query_for_all_ten_demo_tables_without_a_run() {
        for (name, count) in [
            ("append_only", 5),
            ("pk_mor", 3),
            ("pk_dv", 3),
            ("showcase_pk_dv", 3),
            ("schema_evo", 3),
            ("orc_append", 3),
            ("avro_append", 4),
            ("partitioned_buckets", 12),
            ("pk_changelog", 2),
            ("dynamic_pk", 8),
        ] {
            let state = Workbench::default();
            let opened = open_paimon_table_directory(&state, fixture(name))
                .await
                .expect(name);
            let id = opened.session_id().to_owned();
            let preview =
                preview_paimon_rows(&state, id.clone(), PaimonPreviewScope::Table, 0, 100)
                    .await
                    .expect(name);
            assert_eq!(preview.rows.len(), count, "{name}");
            assert!(preview.total_is_exact, "{name}");
            assert_eq!(
                state
                    .run_sequence
                    .load(std::sync::atomic::Ordering::Relaxed),
                0
            );
            let run = run_query(&state, &id, "SELECT * FROM data".to_owned(), 100)
                .await
                .expect(name);
            let run = serde_json::to_value(run).unwrap();
            let mut query_rows: Vec<String> = run["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(Value::to_string)
                .collect();
            let mut preview_rows: Vec<String> = preview
                .rows
                .iter()
                .map(|row| serde_json::to_string(row).unwrap())
                .collect();
            query_rows.sort();
            preview_rows.sort();
            assert_eq!(preview_rows, query_rows, "{name}");
            let next = preview_paimon_rows(&state, id.clone(), PaimonPreviewScope::Table, 1, 1)
                .await
                .unwrap();
            assert_eq!(next.rows, preview.rows[1..2], "{name}");
            assert_eq!(next.total_is_exact, count == 2, "{name}");
            assert_eq!(next.total, count.min(3));
            let end = preview_paimon_rows(&state, id, PaimonPreviewScope::Table, 100, 1)
                .await
                .unwrap();
            assert!(end.rows.is_empty());
            assert_eq!(end.offset, count);
            assert!(end.total_is_exact);
        }
    }

    #[tokio::test]
    async fn paimon_logical_preview_filters_exact_partitions_and_buckets_and_rejects_foreign_refs()
    {
        let state = Workbench::default();
        let opened = open_paimon_table_directory(&state, fixture("partitioned_buckets"))
            .await
            .unwrap();
        let id = opened.session_id().to_owned();
        let session = crate::paimon_session(&state, &id).await.unwrap();
        let page = |kind| {
            serde_json::to_value(
                session
                    .current_account_page(PaimonAccountPageRequest {
                        kind,
                        parent: None,
                        offset: 0,
                        limit: 100,
                    })
                    .unwrap(),
            )
            .unwrap()
        };
        let partitions = page(PaimonAccountPageKind::Partitions);
        let buckets = page(PaimonAccountPageKind::BucketCoordinates);
        let mut all_rows = Vec::new();
        for partition in partitions["items"].as_array().unwrap() {
            let reference = partition["partitionReference"].as_str().unwrap();
            let preview = preview_paimon_rows(
                &state,
                id.clone(),
                PaimonPreviewScope::Partition {
                    partition_reference: reference.to_owned(),
                },
                0,
                100,
            )
            .await
            .unwrap();
            assert_eq!(preview.rows.len(), 6);
            let region = preview
                .columns
                .iter()
                .position(|column| column.name == "region")
                .unwrap();
            assert!(
                preview
                    .rows
                    .iter()
                    .all(|row| row[region] == preview.rows[0][region])
            );
            let mut bucket_rows = Vec::new();
            for bucket in buckets["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|bucket| bucket["partitionReference"] == reference)
            {
                let preview = preview_paimon_rows(
                    &state,
                    id.clone(),
                    PaimonPreviewScope::Bucket {
                        bucket_reference: bucket["bucketCoordinateReference"]
                            .as_str()
                            .unwrap()
                            .to_owned(),
                    },
                    0,
                    100,
                )
                .await
                .unwrap();
                assert!(!preview.rows.is_empty());
                bucket_rows.extend(
                    preview
                        .rows
                        .iter()
                        .map(|row| serde_json::to_string(row).unwrap()),
                );
            }
            let mut partition_rows: Vec<_> = preview
                .rows
                .iter()
                .map(|row| serde_json::to_string(row).unwrap())
                .collect();
            bucket_rows.sort();
            partition_rows.sort();
            assert_eq!(bucket_rows, partition_rows);
            all_rows.extend(partition_rows);
        }
        assert_eq!(all_rows.len(), 12);
        assert_eq!(
            preview_paimon_rows(&state, id.clone(), PaimonPreviewScope::Table, 0, 0)
                .await
                .unwrap()
                .limit,
            50
        );
        assert_eq!(
            preview_paimon_rows(&state, id.clone(), PaimonPreviewScope::Table, 0, usize::MAX)
                .await
                .unwrap()
                .limit,
            100
        );
        let other = open_paimon_table_directory(&state, fixture("partitioned_buckets"))
            .await
            .unwrap();
        let error = preview_paimon_rows(
            &state,
            other.session_id().to_owned(),
            PaimonPreviewScope::Partition {
                partition_reference: partitions["items"][0]["partitionReference"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
            },
            0,
            10,
        )
        .await
        .unwrap_err();
        assert!(error.contains("not retained"), "{error}");
        assert!(
            preview_paimon_rows(&state, id, PaimonPreviewScope::Table, 501, 100)
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn paimon_logical_preview_preserves_the_containment_gate() {
        for name in [
            "adversarial_manifest_list",
            "adversarial_manifest_name",
            "adversarial_data_file",
        ] {
            let state = Workbench::default();
            let opened = open_paimon_table_directory(&state, fixture(name))
                .await
                .unwrap();
            assert!(
                preview_paimon_rows(
                    &state,
                    opened.session_id().to_owned(),
                    PaimonPreviewScope::Table,
                    0,
                    50
                )
                .await
                .is_err(),
                "{name}"
            );
        }
    }
}
