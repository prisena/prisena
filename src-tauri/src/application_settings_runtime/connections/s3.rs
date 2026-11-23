use std::sync::Arc;

use prisena_core::connection_registry::{
    ConnectionMutationRequest, S3CredentialSaveResponse, prepare_s3_credential_mutation,
};
use prisena_core::workspace_root::{
    OpenS3MountedRootRequest, S3WorkspaceMount, WorkspaceRootSummary,
};
use tauri::{Manager, Runtime, State, WebviewWindow};

use crate::credential_vault::s3::{
    ACCESS_KEY_BYTES, EXPIRY_TEXT_BYTES, NativeS3Credential, SECRET_KEY_BYTES, SESSION_TOKEN_BYTES,
};
use crate::credential_vault::{CredentialVaultReadiness, CredentialVaultState};
use crate::macos_vault_sheet::{VaultAnswer, VaultPrompt, present_for_owner};

use super::native_owner::ConnectionWindow;
use super::{ApplicationSettingsState, mutation_error, publish_registry_change, ready_settings};

#[tauri::command]
pub(crate) async fn open_s3_mounted_root<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    request: OpenS3MountedRootRequest,
) -> Result<WorkspaceRootSummary, String> {
    let mut startup = state.startup.lock().await;
    let settings = ready_settings(&mut startup)?;
    if settings.is_commit_indeterminate() || host.process().remote_settings_authority_revoked() {
        return Err("connectionCommitIndeterminate".to_owned());
    }
    let snapshot = settings.snapshot();
    if snapshot.document_revision() != request.expected_document_revision {
        return Err("staleSettingsDocumentRevision".to_owned());
    }
    let mount = S3WorkspaceMount::select(snapshot, &request.mount_id)
        .map_err(|_| "unsupportedConnectionProtocol".to_owned())?;
    host.bind_s3_workspace(&window, mount)
}

#[tauri::command]
pub(crate) async fn save_s3_credential<R: Runtime>(
    window: WebviewWindow<R>,
    host: State<'_, crate::SelectedHostState>,
    state: State<'_, ApplicationSettingsState>,
    vault: State<'_, CredentialVaultState>,
    request: ConnectionMutationRequest,
) -> Result<S3CredentialSaveResponse, String> {
    let owner = Arc::new(ConnectionWindow::new(window, host.inner())?);
    let app = owner.window().app_handle().clone();
    let vault = vault.inner().clone();
    let presentation = vault.reserve_presentation()?;
    let startup = state.startup.clone();
    tauri::async_runtime::spawn(async move {
        let _presentation = presentation;
        let prepared = {
            let mut startup = startup.lock().await;
            prepare_s3_credential_mutation(ready_settings(&mut startup)?, request)
                .map_err(mutation_error)?
        };
        if !owner.is_live() {
            return Err("connectionOwnerUnavailable".to_owned());
        }
        let retry_cleanup = match vault.unlock_for_credential(owner.window()).await? {
            CredentialVaultReadiness::AlreadyUnlocked => false,
            CredentialVaultReadiness::NewlyUnlocked => true,
            CredentialVaultReadiness::Canceled => return Ok(S3CredentialSaveResponse::Canceled),
        };
        let saved = async {
            {
                let mut startup = startup.lock().await;
                prepared.ensure_current(ready_settings(&mut startup)?).map_err(mutation_error)?;
            }
            let prompt_owner = Arc::clone(&owner);
            let prompt = VaultPrompt {
                title: "Save S3 credentials",
                message: "Enter the keys for this Connection. A session token and RFC 3339 expiry are optional. Prisena stores the credentials in your vault.",
                fields: vec!["Access key ID", "Secret access key", "Session token", "Expiry"],
                accept: "Save credentials",
                alternative: None,
            };
            let answer = present_for_owner(
                owner.window(),
                prompt,
                vec![ACCESS_KEY_BYTES, SECRET_KEY_BYTES, SESSION_TOKEN_BYTES, EXPIRY_TEXT_BYTES],
                move || prompt_owner.is_live(),
            ).await.map_err(|error| if error == "vaultInvalidPassword" {
                "s3CredentialInvalid".to_owned()
            } else {
                error
            })?;
            let VaultAnswer::Accepted(fields) = answer else {
                return Ok(None);
            };
            let credential = NativeS3Credential::from_fields(fields)?;
            vault.commit_s3_credential(&app, prepared, credential, move || owner.is_live())
                .await.map(Some)
        }.await;
        let mut revision = saved.as_ref().ok().and_then(|result| result.as_ref().map(|(_, rev)| *rev));
        if retry_cleanup && let Ok(Some(retried)) = vault.retry_binding_cleanup(&app).await {
            revision = Some(retried);
        }
        if let Some(revision) = revision {
            let state = app.state::<ApplicationSettingsState>();
            let host = app.state::<crate::SelectedHostState>();
            let formats = app.state::<crate::format_plugin_runtime::FormatPluginRuntime>();
            publish_registry_change(&app, &state, &host, &formats, revision).await;
        }
        Ok(match saved? {
            Some((response, _)) => S3CredentialSaveResponse::Saved { response },
            None => S3CredentialSaveResponse::Canceled,
        })
    })
    .await
    .map_err(|_| "connectionMutationFailed".to_owned())?
}
