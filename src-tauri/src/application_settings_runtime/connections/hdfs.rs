use prisena_core::workspace_root::{HdfsWorkspaceMount, WorkspaceRootSummary};
use tauri::{Runtime, State, WebviewWindow};

use super::{ApplicationSettingsState, ready_settings};

#[tauri::command]
pub(crate) async fn open_hdfs_mounted_root<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    mount_id: String,
    expected_document_revision: u64,
) -> Result<WorkspaceRootSummary, String> {
    let mut startup = state.startup.lock().await;
    let snapshot = ready_settings(&mut startup)?.snapshot();
    if snapshot.document_revision() != expected_document_revision {
        return Err("staleSettingsDocumentRevision".to_owned());
    }
    let mount = HdfsWorkspaceMount::select(snapshot, &mount_id)
        .map_err(|_| "unsupportedConnectionProtocol".to_owned())?;
    host.bind_hdfs_workspace(&owner_window, mount)
}

use prisena_core::{
    hdfs_checks::{
        HdfsCheckFailure, HdfsCheckOutcome, HdfsConnectionCheckRequest,
        HdfsConnectionCheckResponse, HdfsRootCheckRequest, HdfsRootCheckResponse,
    },
    workspace_root::HdfsConnectionBinding,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::sync::oneshot;

const MAX_CHECK_WINDOWS: usize = 64;

#[derive(Clone, Default)]
pub(crate) struct Checks(Arc<Mutex<HashMap<String, PendingCheck>>>);

struct PendingCheck {
    id: String,
    cancel: Option<oneshot::Sender<()>>,
}

struct CheckLease {
    checks: Checks,
    owner: String,
}

impl Checks {
    fn start(&self, owner: &str, id: &str) -> Result<(CheckLease, oneshot::Receiver<()>), String> {
        if id.len() > 96
            || !id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            || id.contains("..")
            || !id.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
            })
        {
            return Err("invalidHdfsCheckId".to_owned());
        }
        let mut entries = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if entries.contains_key(owner) || entries.len() >= MAX_CHECK_WINDOWS {
            return Err("hdfsCheckBusy".to_owned());
        }
        let (send, receive) = oneshot::channel();
        entries.insert(
            owner.to_owned(),
            PendingCheck {
                id: id.to_owned(),
                cancel: Some(send),
            },
        );
        Ok((
            CheckLease {
                checks: self.clone(),
                owner: owner.to_owned(),
            },
            receive,
        ))
    }

    fn cancel(&self, owner: &str, request: Option<&str>) -> bool {
        let mut entries = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(entry) = entries.get_mut(owner) else {
            return false;
        };
        if request.is_some_and(|requested| requested != entry.id) {
            return false;
        }
        entry
            .cancel
            .take()
            .is_some_and(|cancel| cancel.send(()).is_ok())
    }

    pub(crate) fn retire_window(&self, owner: &str) {
        self.cancel(owner, None);
    }
}

impl Drop for CheckLease {
    fn drop(&mut self) {
        self.checks
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.owner);
    }
}

#[tauri::command]
pub(crate) fn cancel_hdfs_check<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    check_id: String,
) -> bool {
    state
        .hdfs_checks
        .cancel(owner_window.label(), Some(&check_id))
}

#[tauri::command]
pub(crate) async fn check_hdfs_connection<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    request: HdfsConnectionCheckRequest,
) -> Result<HdfsConnectionCheckResponse, String> {
    host.source_workbench(&owner_window)?;
    let (_lease, canceled) = state
        .hdfs_checks
        .start(owner_window.label(), &request.check_id)?;
    let probe = async {
        let original = {
            let mut startup = state.startup.lock().await;
            let snapshot = ready_settings(&mut startup)?.snapshot();
            HdfsConnectionBinding::select(snapshot, &request.connection_id)
                .map_err(|_| "unsupportedConnectionProtocol".to_owned())?
        };
        if original.key.connection_revision != request.connection_revision {
            return Ok::<_, String>(HdfsCheckOutcome::refused(HdfsCheckFailure::SettingsChanged));
        }
        let checked = original.check_candidate(host.process()).await;
        let mut startup = state.startup.lock().await;
        let snapshot = ready_settings(&mut startup)?.snapshot();
        if !HdfsConnectionBinding::select(snapshot, &request.connection_id)
            .is_ok_and(|current| current.key == original.key)
        {
            return Ok(HdfsCheckOutcome::refused(HdfsCheckFailure::SettingsChanged));
        }
        let outcome = match checked {
            Ok(checked) => {
                let observed = checked.reply().value.clone();
                match checked.promote() {
                    Ok(_) => HdfsCheckOutcome::verified(observed),
                    Err(error) => HdfsCheckOutcome::from_storage(error.reason),
                }
            }
            Err(refused) => refused,
        };
        Ok(outcome)
    };
    let outcome = tokio::select! {
        biased;
        _ = canceled => HdfsCheckOutcome::refused(HdfsCheckFailure::Canceled),
        outcome = probe => outcome?,
    };
    Ok(HdfsConnectionCheckResponse {
        connection_id: request.connection_id,
        connection_revision: request.connection_revision,
        outcome,
    })
}

#[tauri::command]
pub(crate) async fn check_hdfs_mounted_root<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    request: HdfsRootCheckRequest,
) -> Result<HdfsRootCheckResponse, String> {
    host.source_workbench(&owner_window)?;
    if request.absolute_path.is_empty() || request.absolute_path.len() > 4096 {
        return Err("invalidHdfsMountedPath".to_owned());
    }
    let (_lease, canceled) = state
        .hdfs_checks
        .start(owner_window.label(), &request.check_id)?;
    let mount = {
        let mut startup = state.startup.lock().await;
        let snapshot = ready_settings(&mut startup)?.snapshot();
        HdfsWorkspaceMount::select(snapshot, &request.mount_id)
            .map_err(|_| "unsupportedConnectionProtocol".to_owned())?
    };
    let probe = async {
        if mount.connection.key.connection_revision != request.connection_revision
            || mount.path.as_str() != request.absolute_path
        {
            return Ok::<_, String>(HdfsCheckOutcome::refused(HdfsCheckFailure::SettingsChanged));
        }
        let outcome = mount.check_root(host.process()).await;
        let mut startup = state.startup.lock().await;
        let snapshot = ready_settings(&mut startup)?.snapshot();
        if !HdfsWorkspaceMount::select(snapshot, &request.mount_id).is_ok_and(|current| {
            current.connection.key == mount.connection.key && current.path == mount.path
        }) {
            return Ok(HdfsCheckOutcome::refused(HdfsCheckFailure::SettingsChanged));
        }
        Ok(outcome)
    };
    let outcome = tokio::select! {
        biased;
        _ = canceled => HdfsCheckOutcome::refused(HdfsCheckFailure::Canceled),
        outcome = probe => outcome?,
    };
    Ok(HdfsRootCheckResponse {
        mount_id: request.mount_id,
        connection_id: mount.connection.key.connection_id,
        connection_revision: request.connection_revision,
        absolute_path: request.absolute_path,
        outcome,
    })
}
