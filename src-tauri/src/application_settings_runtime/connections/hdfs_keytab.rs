use std::sync::Arc;

use prisena_core::connection_registry::{
    ConnectionMutationRequest, HdfsKeytabSaveResponse, prepare_hdfs_keytab_mutation,
};
use tauri::{Manager, Runtime, State, WebviewWindow};

use super::native_owner::ConnectionWindow;
use super::{ApplicationSettingsState, mutation_error, publish_registry_change, ready_settings};
use crate::credential_vault::{CredentialVaultReadiness, CredentialVaultState};

/// Save a Kerberos Connection using the invoking Window's native keytab selection.
#[tauri::command]
pub(crate) async fn save_hdfs_keytab<R: Runtime>(
    window: WebviewWindow<R>,
    host: State<'_, crate::SelectedHostState>,
    state: State<'_, ApplicationSettingsState>,
    vault: State<'_, CredentialVaultState>,
    request: ConnectionMutationRequest,
) -> Result<HdfsKeytabSaveResponse, String> {
    let owner = ConnectionWindow::new(window, host.inner())?;
    let app = owner.window().app_handle().clone();
    let picker_window = owner.window().clone();
    let owner_is_live = move || owner.is_live();
    let vault = vault.inner().clone();
    let presentation = vault.reserve_presentation()?;
    let startup = state.startup.clone();
    // The same producer owns presentation, the prepared action and its
    // publication. Closing the WebView cannot strand a committed update.
    tauri::async_runtime::spawn(async move {
        let _presentation = presentation;
        let prepare_startup = Arc::clone(&startup);
        let prepared = tauri::async_runtime::spawn_blocking(move || {
            let mut startup = prepare_startup.blocking_lock();
            prepare_hdfs_keytab_mutation(ready_settings(&mut startup)?, request)
                .map_err(mutation_error)
        })
        .await
        .map_err(|_| "connectionMutationFailed".to_owned())??;
        if !owner_is_live() {
            return Err("connectionOwnerUnavailable".to_owned());
        }
        let retry_after_save = match vault.unlock_for_credential(&picker_window).await? {
            CredentialVaultReadiness::AlreadyUnlocked => false,
            CredentialVaultReadiness::NewlyUnlocked => true,
            CredentialVaultReadiness::Canceled => return Ok(HdfsKeytabSaveResponse::Canceled),
        };
        let saved = async {
            let prepared = tauri::async_runtime::spawn_blocking(move || {
                let mut startup = startup.blocking_lock();
                prepared
                    .ensure_current(ready_settings(&mut startup)?)
                    .map_err(mutation_error)?;
                Ok::<_, String>(prepared)
            })
            .await
            .map_err(|_| "connectionMutationFailed".to_owned())??;
            if !owner_is_live() {
                return Err("connectionOwnerUnavailable".to_owned());
            }
            let Some(credential) =
                crate::macos_hdfs_keytab_picker::pick_hdfs_keytab(&picker_window, &prepared)
                    .await?
            else {
                return Ok(None);
            };
            vault
                .commit_hdfs_keytab(&app, prepared, credential, owner_is_live)
                .await
                .map(Some)
        }
        .await;
        let mut revision = match &saved {
            Ok(Some((_, revision))) => Some(*revision),
            _ => None,
        };
        if retry_after_save && let Ok(Some(retried)) = vault.retry_binding_cleanup(&app).await {
            revision = Some(retried);
        }
        if let Some(revision) = revision {
            let state = app.state::<ApplicationSettingsState>();
            let host = app.state::<crate::SelectedHostState>();
            let formats = app.state::<crate::format_plugin_runtime::FormatPluginRuntime>();
            publish_registry_change(&app, &state, &host, &formats, revision).await;
        }
        Ok(match saved? {
            Some((response, _)) => HdfsKeytabSaveResponse::Saved { response },
            None => HdfsKeytabSaveResponse::Canceled,
        })
    })
    .await
    .map_err(|_| "connectionMutationFailed".to_owned())?
}
