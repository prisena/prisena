//! Native log projection and export from the invoking Window's authority.

use std::sync::atomic::{AtomicBool, Ordering};

use prisena_core::Workbench;
use prisena_core::host_api::{
    WorkerLogExportOutcomeV1, WorkerLogKindV1, WorkerLogReadRequest, WorkerLogRowV1,
    WorkerLogWindowV1,
};
use prisena_format_plugin_host::{
    WorkerExit, WorkerFailureScope, WorkerLogEvent, WorkerLogRecord, WorkerLogSnapshot,
};
use tauri::{Manager, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;

use crate::format_plugin_runtime::{FormatPluginRuntime, developer_detail_enabled};
use crate::host::SelectedHostState;

const MAX_PAGE_RECORDS: usize = 64;
const MAX_PAGE_BYTES: usize = 64 * 1024;
const MAX_EXPORT_BYTES: usize = 1024 * 1024;
static EXPORTING: AtomicBool = AtomicBool::new(false);

fn cursor(value: Option<&str>) -> Result<Option<u64>, String> {
    value
        .map(|value| {
            if value.len() <= 20
                && value.bytes().all(|byte| byte.is_ascii_digit())
                && (value == "0" || !value.starts_with('0'))
            {
                return value.parse().map_err(|_| "workerLogInvalidCursor".into());
            }
            Err("workerLogInvalidCursor".into())
        })
        .transpose()
}

fn log_target(request: &WorkerLogReadRequest) -> Result<(&str, Option<u64>, u64), String> {
    let reference = &request.entry_reference;
    let attempt = cursor(request.attempt.as_deref())?;
    let after = cursor(request.after_sequence.as_deref())?;
    if reference.len() > 160
        || !reference.starts_with("worker-entry-")
        || !reference
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        || (after.is_some() && attempt.is_none())
    {
        return Err("workerLogInvalidTarget".into());
    }
    Ok((reference, attempt, after.unwrap_or(0)))
}

#[tauri::command]
pub(crate) fn read_worker_log<R: Runtime>(
    window: WebviewWindow<R>,
    host: State<'_, SelectedHostState>,
    runtime: State<'_, FormatPluginRuntime>,
    request: WorkerLogReadRequest,
) -> Result<WorkerLogWindowV1, String> {
    let owner = host.source_workbench(&window)?;
    let (entry, attempt, after) = log_target(&request)?;
    let snapshot = runtime
        .worker_log_snapshot(entry, attempt)?
        .ok_or_else(|| "workerLogUnavailable".to_owned())?;
    page(&owner, entry, &snapshot, after)
}

fn page(
    owner: &Workbench,
    entry: &str,
    snapshot: &WorkerLogSnapshot,
    after: u64,
) -> Result<WorkerLogWindowV1, String> {
    let mut page = WorkerLogWindowV1 {
        attempt: snapshot.attempt.to_string(),
        epoch_reference: snapshot.epoch_reference.clone(),
        next_sequence: after.to_string(),
        lost_records: snapshot.lost_records.to_string(),
        coverage_gap: snapshot.lost_records != 0
            || snapshot
                .records
                .first()
                .is_some_and(|row| row.sequence > after.saturating_add(1)),
        transport_unavailable: snapshot.transport_unavailable,
        has_more: false,
        records: Vec::new(),
    };
    // Include space for the cursor to grow to a full u64 and for separators.
    let mut bytes = json_bytes(&page)?.len() + 20;
    for record in snapshot
        .records
        .iter()
        .filter(|record| record.sequence > after)
    {
        if let Some(row) = visible_record(owner, entry, snapshot.epoch_reference.as_deref(), record)
        {
            let row_bytes = json_bytes(&row)?.len() + 1;
            if page.records.len() == MAX_PAGE_RECORDS || bytes + row_bytes > MAX_PAGE_BYTES {
                page.has_more = true;
                break;
            }
            bytes += row_bytes;
            page.records.push(row);
        }
        page.next_sequence = record.sequence.to_string();
    }
    if json_bytes(&page)?.len() > MAX_PAGE_BYTES {
        return Err("workerLogResponseTooLarge".into());
    }
    Ok(page)
}

fn json_bytes(value: &impl serde::Serialize) -> Result<Vec<u8>, String> {
    serde_json::to_vec(value).map_err(|_| "workerLogEncodingFailed".into())
}

fn visible_record(
    owner: &Workbench,
    entry: &str,
    epoch: Option<&str>,
    record: &WorkerLogRecord,
) -> Option<WorkerLogRowV1> {
    use WorkerLogKindV1 as Kind;
    let mut row = WorkerLogRowV1 {
        sequence: record.sequence.to_string(),
        kind: Kind::Failure,
        job_id: None,
        operation: None,
        code: None,
        subject: None,
        origin: None,
        developer_detail: None,
        host_kill_requested: None,
    };
    row.kind = match &record.event {
        WorkerLogEvent::Confined => Kind::Confined,
        WorkerLogEvent::Started => Kind::Started,
        WorkerLogEvent::StartFailed(code) => {
            row.code = serde_json::to_value(code).ok()?.as_str().map(str::to_owned);
            Kind::StartFailed
        }
        WorkerLogEvent::ConnectionLost => Kind::ConnectionLost,
        WorkerLogEvent::Exited {
            exit,
            host_kill_requested,
        } => {
            row.subject = Some(match exit {
                WorkerExit::Status(status) => format!("status-{status}"),
                WorkerExit::Signal(signal) => format!("signal-{signal}"),
            });
            row.host_kill_requested = Some(*host_kill_requested);
            Kind::Exited
        }
        WorkerLogEvent::Failure(failure) => {
            match &failure.scope {
                WorkerFailureScope::Job(private_job) => {
                    let job = owner.owned_worker_log_job(entry, epoch?, private_job)?;
                    row.job_id = Some(job.job_id);
                    if !failure.panic && developer_detail_enabled() {
                        row.developer_detail = job.developer_detail;
                    }
                }
                WorkerFailureScope::Projection(session) => {
                    if !owner.owns_worker_log_session(entry, epoch?, session) {
                        return None;
                    }
                }
                WorkerFailureScope::Worker => {}
            }
            if !failure.operation.is_empty() {
                row.operation = Some(failure.operation.clone());
            }
            row.code = Some(failure.code.clone());
            row.subject = Some(failure.subject.clone());
            row.origin = failure.origin.clone();
            if failure.panic {
                Kind::Panic
            } else {
                Kind::Failure
            }
        }
    };
    Some(row)
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct WorkerLogExport<'a> {
    schema_version: &'static str,
    attempt: String,
    epoch_reference: Option<&'a str>,
    lost_records: String,
    transport_unavailable: bool,
    records: Vec<WorkerLogRowV1>,
}

#[tauri::command]
pub(crate) async fn export_worker_log<R: Runtime>(
    window: WebviewWindow<R>,
    host: State<'_, SelectedHostState>,
    runtime: State<'_, FormatPluginRuntime>,
    request: WorkerLogReadRequest,
) -> Result<WorkerLogExportOutcomeV1, String> {
    use WorkerLogExportOutcomeV1 as Outcome;
    let owner = host.source_workbench(&window)?;
    let (entry, attempt, _) = log_target(&request)?;
    if request.after_sequence.is_some() {
        return Err("workerLogInvalidTarget".into());
    }
    let Some(snapshot) = runtime.worker_log_snapshot(entry, attempt)? else {
        return Ok(Outcome::Unavailable);
    };
    let file = WorkerLogExport {
        schema_version: "prisena-worker-log-v1",
        attempt: snapshot.attempt.to_string(),
        epoch_reference: snapshot.epoch_reference.as_deref(),
        lost_records: snapshot.lost_records.to_string(),
        transport_unavailable: snapshot.transport_unavailable,
        records: snapshot
            .records
            .iter()
            .filter_map(|record| {
                visible_record(&owner, entry, snapshot.epoch_reference.as_deref(), record)
            })
            .collect(),
    };
    let bytes = json_bytes(&file)?;
    if bytes.len() > MAX_EXPORT_BYTES || EXPORTING.swap(true, Ordering::AcqRel) {
        return Ok(Outcome::Failed);
    }
    struct ExportGuard;
    impl Drop for ExportGuard {
        fn drop(&mut self) {
            EXPORTING.store(false, Ordering::Release);
        }
    }
    let _guard = ExportGuard;
    let app = window.app_handle().clone();
    let parent = window.clone();
    let selected = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_parent(&parent)
            .set_title(crate::native_shell_copy::WORKER_LOG_EXPORT)
            .set_file_name("prisena-worker-log.json")
            .add_filter(crate::native_shell_copy::WORKER_LOG, &["json"])
            .blocking_save_file()
    })
    .await;
    let path = match selected {
        Ok(Some(path)) => match path.into_path() {
            Ok(path) => path,
            Err(_) => return Ok(Outcome::Failed),
        },
        Ok(None) => return Ok(Outcome::Canceled),
        Err(_) => return Ok(Outcome::Failed),
    };
    if host.source_workbench(&window).is_err()
        || runtime
            .worker_log_snapshot(entry, Some(snapshot.attempt))?
            .is_none()
    {
        return Ok(Outcome::Unavailable);
    }
    let written = tauri::async_runtime::spawn_blocking(move || {
        crate::performance_capture::atomic_write(&path, &bytes)
    })
    .await;
    Ok(if written.is_ok_and(|result| result.is_ok()) {
        Outcome::Saved
    } else {
        Outcome::Failed
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn cursor_requires_a_pinned_attempt_and_page_continues_in_order() {
        assert!(
            log_target(&WorkerLogReadRequest {
                entry_reference: "worker-entry-test".into(),
                attempt: None,
                after_sequence: Some("8".into()),
            })
            .is_err()
        );
        let process = Arc::new(prisena_core::ProcessWorkbenchRuntime::new(Arc::new(
            prisena_core::FormatWorkerRegistry::default(),
        )));
        let owner = process.create_workbench("window-log").unwrap();
        let snapshot = WorkerLogSnapshot {
            attempt: 2,
            epoch_reference: Some("worker-entry-test:epoch".into()),
            lost_records: 1,
            transport_unavailable: false,
            records: (2..=90)
                .map(|sequence| WorkerLogRecord {
                    sequence,
                    event: WorkerLogEvent::Started,
                })
                .collect(),
        };
        let first = page(&owner, "worker-entry-test", &snapshot, 0).unwrap();
        assert_eq!(first.records.len(), 64);
        assert!(first.has_more && first.coverage_gap);
        let second = page(
            &owner,
            "worker-entry-test",
            &snapshot,
            first.next_sequence.parse().unwrap(),
        )
        .unwrap();
        assert_eq!(second.records.first().unwrap().sequence, "66");
        assert!(!second.has_more);
        assert_eq!(second.next_sequence, "90");
    }
}
