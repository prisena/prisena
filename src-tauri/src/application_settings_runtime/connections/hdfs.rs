use prisena_core::{
    application_settings::{SettingsSnapshot, SettingsStartup},
    hdfs_checks::{
        HdfsCheckCancelRequest, HdfsCheckCancelResponse, HdfsCheckFailure, HdfsCheckOutcome,
        HdfsConnectionCheckRequest, HdfsConnectionCheckResponse, HdfsRootCheckRequest,
        HdfsRootCheckResponse, OpenHdfsMountedRootRequest,
    },
    workspace_browser::application::{ApplicationBrowser, BrowserDocument},
    workspace_root::{HdfsConnectionBinding, HdfsWorkspaceMount, WorkspaceRootSummary},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tauri::{Runtime, State, WebviewWindow};
use tokio::sync::oneshot;

use super::{ApplicationSettingsState, ready_settings};
use crate::SelectedHostState;

fn hdfs_settings_snapshot<'a>(
    startup: &'a mut Option<SettingsStartup>,
    host: &SelectedHostState,
) -> Result<Option<&'a SettingsSnapshot>, String> {
    let settings = ready_settings(startup)?;
    Ok(
        (!settings.is_commit_indeterminate()
            && !host.process().remote_settings_authority_revoked())
        .then(|| settings.snapshot()),
    )
}

#[tauri::command]
pub(crate) async fn open_hdfs_mounted_root<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, SelectedHostState>,
    request: OpenHdfsMountedRootRequest,
) -> Result<WorkspaceRootSummary, String> {
    let mut startup = state.startup.lock().await;
    let snapshot = hdfs_settings_snapshot(&mut startup, &host)?
        .ok_or_else(|| "connectionCommitIndeterminate".to_owned())?;
    if snapshot.document_revision() != request.expected_document_revision {
        return Err("staleSettingsDocumentRevision".to_owned());
    }
    let mount = HdfsWorkspaceMount::select(snapshot, &request.mount_id)
        .map_err(|_| "unsupportedConnectionProtocol".to_owned())?;
    host.bind_hdfs_workspace(&owner_window, mount)
}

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
    browser: Arc<ApplicationBrowser>,
    document: BrowserDocument,
}

impl Checks {
    fn start(
        &self,
        owner: &str,
        id: &str,
        browser: &Arc<ApplicationBrowser>,
        document: BrowserDocument,
    ) -> Result<(CheckLease, oneshot::Receiver<()>), String> {
        if id.len() > 96
            || !id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
            || id.contains("..")
            || !id.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte)
            })
        {
            return Err("invalidHdfsCheckId".to_owned());
        }
        browser
            .with_current_document(&document, || {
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
                        browser: Arc::clone(browser),
                        document: document.clone(),
                    },
                    receive,
                ))
            })
            .ok_or_else(|| "sourceOwnerWindowUnavailable".to_owned())?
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

impl CheckLease {
    fn complete(&self, publish: impl FnOnce() -> HdfsCheckOutcome) -> HdfsCheckOutcome {
        self.browser
            .with_current_document(&self.document, || {
                // Claim completion under the same lock as cancellation. Once
                // claimed, a later cancel cannot report that it stopped this Check.
                let sender = self
                    .checks
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .get_mut(&self.owner)
                    .and_then(|entry| entry.cancel.take());
                sender.map_or_else(canceled_check, |_| publish())
            })
            .unwrap_or_else(canceled_check)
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

fn start_check<R: Runtime>(
    state: &ApplicationSettingsState,
    host: &SelectedHostState,
    window: &WebviewWindow<R>,
    id: &str,
) -> Result<(CheckLease, oneshot::Receiver<()>), String> {
    let browser = host
        .source_workbench(window)?
        .storage_browser()
        .map_err(|_| "sourceOwnerWindowUnavailable".to_owned())?;
    let document = browser.document();
    state
        .hdfs_checks
        .start(window.label(), id, &browser, document)
}

fn canceled_check() -> HdfsCheckOutcome {
    HdfsCheckOutcome::refused(HdfsCheckFailure::Canceled)
}

fn changed_settings() -> HdfsCheckOutcome {
    HdfsCheckOutcome::refused(HdfsCheckFailure::SettingsChanged)
}

#[tauri::command]
pub(crate) fn cancel_hdfs_check<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    request: HdfsCheckCancelRequest,
) -> HdfsCheckCancelResponse {
    HdfsCheckCancelResponse {
        canceled: state
            .hdfs_checks
            .cancel(owner_window.label(), Some(&request.check_id)),
    }
}

#[tauri::command]
pub(crate) async fn check_hdfs_connection<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, SelectedHostState>,
    request: HdfsConnectionCheckRequest,
) -> Result<HdfsConnectionCheckResponse, String> {
    let (lease, canceled) = start_check(&state, &host, &owner_window, &request.check_id)?;
    let probe = async {
        let original = {
            let mut startup = state.startup.lock().await;
            let Some(snapshot) = hdfs_settings_snapshot(&mut startup, &host)? else {
                return Ok::<_, String>(lease.complete(changed_settings));
            };
            HdfsConnectionBinding::select(snapshot, &request.connection_id)
                .map_err(|_| "unsupportedConnectionProtocol".to_owned())?
        };
        if original.key.connection_revision != request.connection_revision {
            return Ok::<_, String>(lease.complete(changed_settings));
        }
        let checked = original.check_candidate(host.process()).await;
        let mut startup = state.startup.lock().await;
        let Some(snapshot) = hdfs_settings_snapshot(&mut startup, &host)? else {
            return Ok(lease.complete(changed_settings));
        };
        if !HdfsConnectionBinding::select(snapshot, &request.connection_id)
            .is_ok_and(|current| current.key == original.key)
        {
            return Ok(lease.complete(changed_settings));
        }
        let outcome = lease.complete(|| match checked {
            Ok(checked) => {
                let observed = checked.reply().value.clone();
                match checked.promote() {
                    Ok(_) => HdfsCheckOutcome::verified(observed),
                    Err(error) => HdfsCheckOutcome::from_storage(error.reason),
                }
            }
            Err(mut refused) => {
                if original.uses_kerberos() {
                    refused.confirm_hdfs_authentication_rejection();
                }
                HdfsCheckOutcome::from_storage(refused.reason)
            }
        });
        Ok(outcome)
    };
    let outcome = tokio::select! {
        biased;
        _ = canceled => canceled_check(),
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
    host: State<'_, SelectedHostState>,
    request: HdfsRootCheckRequest,
) -> Result<HdfsRootCheckResponse, String> {
    if request.absolute_path.is_empty() || request.absolute_path.len() > 4096 {
        return Err("invalidHdfsMountedPath".to_owned());
    }
    let (lease, canceled) = start_check(&state, &host, &owner_window, &request.check_id)?;
    let probe = async {
        let mount = {
            let mut startup = state.startup.lock().await;
            let Some(snapshot) = hdfs_settings_snapshot(&mut startup, &host)? else {
                return Ok::<_, String>(lease.complete(changed_settings));
            };
            if snapshot.document_revision() != request.expected_document_revision {
                return Ok::<_, String>(lease.complete(changed_settings));
            }
            HdfsWorkspaceMount::select(snapshot, &request.mount_id)
                .map_err(|_| "unsupportedConnectionProtocol".to_owned())?
        };
        if mount.connection.key.connection_id != request.connection_id
            || mount.connection.key.connection_revision != request.connection_revision
            || mount.path.as_str() != request.absolute_path
        {
            return Ok(lease.complete(changed_settings));
        }
        let outcome = mount.check_root(host.process()).await;
        let mut startup = state.startup.lock().await;
        let snapshot = hdfs_settings_snapshot(&mut startup, &host)?;
        Ok(lease.complete(|| {
            if snapshot.is_some_and(|snapshot| {
                snapshot.document_revision() == request.expected_document_revision
            }) {
                outcome
            } else {
                changed_settings()
            }
        }))
    };
    let outcome = tokio::select! {
        biased;
        _ = canceled => canceled_check(),
        outcome = probe => outcome?,
    };
    Ok(HdfsRootCheckResponse {
        mount_id: request.mount_id,
        connection_id: request.connection_id,
        connection_revision: request.connection_revision,
        absolute_path: request.absolute_path,
        document_revision: request.expected_document_revision,
        outcome,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reopened_writable_owner_cannot_restore_revoked_hdfs_authority() {
        let directory = tempfile::tempdir().unwrap();
        let mut startup = Some(
            prisena_core::application_settings::NativeSettings::open(directory.path()).unwrap(),
        );
        let host = SelectedHostState::default();
        assert!(
            hdfs_settings_snapshot(&mut startup, &host)
                .unwrap()
                .is_some()
        );
        host.revoke_remote_settings_authority();
        assert!(
            !ready_settings(&mut startup)
                .unwrap()
                .is_commit_indeterminate()
        );
        assert!(
            hdfs_settings_snapshot(&mut startup, &host)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn cancel_and_document_retirement_fence_check_publication() {
        let checks = Checks::default();
        let browser = ApplicationBrowser::new().unwrap();
        let old = browser.document();
        let (lease, mut canceled) = checks
            .start("main", "check-1", &browser, old.clone())
            .unwrap();
        assert!(checks.cancel("main", Some("check-1")));
        assert_eq!(canceled.try_recv(), Ok(()));
        assert!(matches!(
            lease.complete(|| panic!("canceled Check published")),
            HdfsCheckOutcome::Refused {
                reason: HdfsCheckFailure::Canceled,
                ..
            }
        ));
        drop(lease);

        let (lease, _canceled) = checks
            .start("main", "check-2", &browser, old.clone())
            .unwrap();
        browser.replace_document();
        assert!(matches!(
            lease.complete(|| panic!("retired Check published")),
            HdfsCheckOutcome::Refused {
                reason: HdfsCheckFailure::Canceled,
                ..
            }
        ));
        drop(lease);
        assert!(checks.start("main", "check-3", &browser, old).is_err());

        let (lease, _canceled) = checks
            .start("main", "check-4", &browser, browser.document())
            .unwrap();
        assert!(matches!(
            lease.complete(changed_settings),
            HdfsCheckOutcome::Refused {
                reason: HdfsCheckFailure::SettingsChanged,
                ..
            }
        ));
        assert!(!checks.cancel("main", Some("check-4")));
    }
}
