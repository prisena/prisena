//! Native FTPS connection, trust, and mounted path commands.

use std::sync::Arc;

use prisena_core::connection_registry::{
    ConnectionMutationRequest, FtpsCertificateActionResponse, FtpsCertificateRequest,
    FtpsConnectionCheck, FtpsCredentialSaveResponse, FtpsTrustView,
    prepare_ftps_credential_mutation,
};
use prisena_core::workspace_root::{
    FtpsFailure, FtpsMountedRootRequest, FtpsPathCheck, FtpsPathCheckStatus, FtpsWorkspaceMount,
    StorageFailure, WorkspaceRootSummary,
};
use tauri::{Manager, Runtime, State, WebviewWindow};

use crate::credential_vault::ftps::FtpsAuthority;
use crate::credential_vault::sftp::unix_now_ms;
use crate::credential_vault::{CredentialVaultReadiness, CredentialVaultState};

use super::native_owner::ConnectionWindow;
use super::{ApplicationSettingsState, mutation_error, publish_registry_change, ready_settings};

fn selected_mount(
    settings: &prisena_core::application_settings::NativeSettings,
    host: &crate::SelectedHostState,
    authority: &FtpsAuthority,
    request: &FtpsMountedRootRequest,
) -> Result<FtpsWorkspaceMount, String> {
    if settings.is_commit_indeterminate() || host.process().remote_settings_authority_revoked() {
        return Err("connectionCommitIndeterminate".to_owned());
    }
    if settings.snapshot().document_revision() != request.expected_document_revision {
        return Err("staleSettingsDocumentRevision".to_owned());
    }
    FtpsWorkspaceMount::select(
        settings.snapshot(),
        &request.mount_id,
        Arc::clone(&authority.source),
    )
    .map_err(|_| "unsupportedConnectionProtocol".to_owned())
}

#[tauri::command]
pub(crate) async fn check_ftps_connection<R: Runtime>(
    window: WebviewWindow<R>,
    host: State<'_, crate::SelectedHostState>,
    vault: State<'_, CredentialVaultState>,
    connection_id: String,
    expected_document_revision: u64,
) -> Result<FtpsConnectionCheck, String> {
    let owner = ConnectionWindow::new(window, host.inner())?;
    vault
        .check_saved_ftps(connection_id, expected_document_revision, move || {
            owner.is_live()
        })
        .await
}

#[tauri::command]
pub(crate) async fn open_ftps_mounted_root<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    authority: State<'_, FtpsAuthority>,
    vault: State<'_, CredentialVaultState>,
    request: FtpsMountedRootRequest,
) -> Result<WorkspaceRootSummary, String> {
    let owner = ConnectionWindow::new(window, host.inner())?;
    let settings_owner = state.startup.clone();
    let host = host.inner().clone();
    let authority = authority.inner().clone();
    let vault = vault.inner().clone();
    tauri::async_runtime::spawn(async move {
        let (original, can_unlock) = {
            let mut startup = settings_owner.lock().await;
            let settings = ready_settings(&mut startup)?;
            let mount = selected_mount(settings, &host, &authority, &request)?;
            let can_unlock = mount.connection.pin.is_some()
                && authority
                    .observations
                    .authorize(settings.snapshot(), &mount.connection.key)
                    .is_ok_and(|binding| binding.pin == mount.connection.pin);
            (mount, can_unlock)
        };
        if !owner.is_live() {
            return Err("connectionOwnerUnavailable".to_owned());
        }
        let newly_unlocked = if can_unlock {
            let _presentation = vault.reserve_presentation()?;
            match vault.unlock_for_credential(owner.window()).await? {
                CredentialVaultReadiness::Canceled => return Err("vaultCanceled".to_owned()),
                CredentialVaultReadiness::AlreadyUnlocked => false,
                CredentialVaultReadiness::NewlyUnlocked => true,
            }
        } else {
            false
        };
        let result = {
            let mut startup = settings_owner.lock().await;
            (|| {
                let current =
                    selected_mount(ready_settings(&mut startup)?, &host, &authority, &request)?;
                if !owner.is_live() || !current.same_source(&original) {
                    return Err("connectionOwnerUnavailable".to_owned());
                }
                host.bind_ftps_workspace(owner.window(), current)
            })()
        };
        if newly_unlocked {
            retry_after_unlock(owner.window(), vault);
        }
        result
    })
    .await
    .map_err(|_| "connectionOwnerUnavailable".to_owned())?
}

#[tauri::command]
pub(crate) async fn check_ftps_mounted_root<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    authority: State<'_, FtpsAuthority>,
    vault: State<'_, CredentialVaultState>,
    request: FtpsMountedRootRequest,
) -> Result<FtpsPathCheck, String> {
    let owner = ConnectionWindow::new(window, host.inner())?;
    let settings_owner = state.startup.clone();
    let host = host.inner().clone();
    let authority = authority.inner().clone();
    let vault = vault.inner().clone();
    tauri::async_runtime::spawn(async move {
        let mut retry_cleanup = false;
        let result = async {
            let mount = {
                let mut startup = settings_owner.lock().await;
                selected_mount(ready_settings(&mut startup)?, &host, &authority, &request)?
            };
            let storage = host
                .process()
                .storage_access()
                .map_err(|_| "ftpsPathCheckUnavailable".to_owned())?;
            if !owner.is_live() {
                return Err("connectionOwnerUnavailable".to_owned());
            }
            let verify_current = |settings: &prisena_core::application_settings::NativeSettings| {
                let current = selected_mount(settings, &host, &authority, &request)?;
                if !owner.is_live() || !current.same_source(&mount) {
                    return Err("connectionOwnerUnavailable".to_owned());
                }
                Ok(())
            };
            let run_check = || async {
                tokio::select! {
                    biased;
                    () = owner.closed() => Err("connectionOwnerUnavailable".to_owned()),
                    result = mount.check_path(&storage) => Ok(result),
                }
            };
            let mut result = run_check().await?;
            if result.status == FtpsPathCheckStatus::VaultLocked {
                let admission = {
                    let mut startup = settings_owner.lock().await;
                    let settings = ready_settings(&mut startup)?;
                    verify_current(settings)?;
                    authority
                        .observations
                        .authorize(settings.snapshot(), &mount.connection.key)
                };
                result = match admission {
                    Err(StorageFailure::Ftps(FtpsFailure::CertificateAwaitingReview)) => {
                        mount.refused_check(FtpsPathCheckStatus::CertificateAwaitingReview)
                    }
                    Err(StorageFailure::Ftps(FtpsFailure::CertificateObservationCapacity)) => {
                        mount.refused_check(FtpsPathCheckStatus::CertificateObservationCapacity)
                    }
                    Err(_) => return Err("connectionOwnerUnavailable".to_owned()),
                    Ok(_) => {
                        let _presentation = vault.reserve_presentation()?;
                        let readiness = vault.unlock_for_credential(owner.window()).await?;
                        retry_cleanup =
                            matches!(&readiness, CredentialVaultReadiness::NewlyUnlocked);
                        {
                            let mut startup = settings_owner.lock().await;
                            verify_current(ready_settings(&mut startup)?)?;
                        }
                        match readiness {
                            CredentialVaultReadiness::Canceled => {
                                mount.refused_check(FtpsPathCheckStatus::UnlockCanceled)
                            }
                            CredentialVaultReadiness::AlreadyUnlocked
                            | CredentialVaultReadiness::NewlyUnlocked => run_check().await?,
                        }
                    }
                };
            }
            {
                let mut startup = settings_owner.lock().await;
                verify_current(ready_settings(&mut startup)?)?;
            }
            Ok(result)
        }
        .await;
        if retry_cleanup {
            retry_after_unlock(owner.window(), vault);
        }
        result
    })
    .await
    .map_err(|_| "ftpsPathCheckUnavailable".to_owned())?
}

#[tauri::command]
pub(crate) async fn save_ftps_credential<R: Runtime>(
    window: WebviewWindow<R>,
    host: State<'_, crate::SelectedHostState>,
    state: State<'_, ApplicationSettingsState>,
    vault: State<'_, CredentialVaultState>,
    authority: State<'_, FtpsAuthority>,
    request: ConnectionMutationRequest,
) -> Result<FtpsCredentialSaveResponse, String> {
    let owner = Arc::new(ConnectionWindow::new(window, host.inner())?);
    let app = owner.window().app_handle().clone();
    let vault = vault.inner().clone();
    let observations = Arc::clone(&authority.observations);
    let presentation = vault.reserve_presentation()?;
    let startup = state.startup.clone();
    tauri::async_runtime::spawn(async move {
        let _presentation = presentation;
        let prepared = {
            let mut startup = startup.lock().await;
            prepare_ftps_credential_mutation(ready_settings(&mut startup)?, request)
                .map_err(mutation_error)?
        };
        if !owner.is_live() {
            return Err("connectionOwnerUnavailable".to_owned());
        }
        let retry_cleanup = match vault.unlock_for_credential(owner.window()).await? {
            CredentialVaultReadiness::AlreadyUnlocked => false,
            CredentialVaultReadiness::NewlyUnlocked => true,
            CredentialVaultReadiness::Canceled => return Ok(FtpsCredentialSaveResponse::Canceled),
        };
        let saved = async {
            {
                let mut startup = startup.lock().await;
                prepared
                    .ensure_current(ready_settings(&mut startup)?)
                    .map_err(mutation_error)?;
            }
            if !owner.is_live() {
                return Err("connectionOwnerUnavailable".to_owned());
            }
            let prompt_owner = Arc::clone(&owner);
            let credential = crate::macos_ftps_credential_sheet::present_for_connection(
                owner.window(),
                prepared.configuration(),
                Arc::new(move || prompt_owner.is_live()),
            )
            .await
            .map_err(str::to_owned)?;
            let Some(credential) = credential else {
                return Ok(None);
            };
            vault
                .commit_ftps_credential(&app, prepared, credential, observations, move || {
                    owner.is_live()
                })
                .await
                .map(Some)
        }
        .await;
        let mut revision = saved
            .as_ref()
            .ok()
            .and_then(|result| result.as_ref().map(|(_, rev)| *rev));
        if retry_cleanup && let Ok(Some(retried)) = vault.retry_binding_cleanup(&app).await {
            revision = Some(retried);
        }
        if let Some(revision) = revision {
            publish(&app, revision).await;
        }
        Ok(match saved? {
            Some((response, _)) => FtpsCredentialSaveResponse::Saved { response },
            None => FtpsCredentialSaveResponse::Canceled,
        })
    })
    .await
    .map_err(|_| "connectionMutationFailed".to_owned())?
}

#[tauri::command]
pub(crate) async fn read_ftps_trust(
    state: State<'_, ApplicationSettingsState>,
    authority: State<'_, FtpsAuthority>,
    connection_id: String,
) -> Result<FtpsTrustView, String> {
    let mut startup = state.startup.lock().await;
    let settings = ready_settings(&mut startup)?;
    if settings.is_commit_indeterminate() {
        return Err("connectionCommitIndeterminate".to_owned());
    }
    authority
        .observations
        .view(settings.snapshot(), &connection_id)
        .ok_or_else(|| "unsupportedConnectionProtocol".to_owned())
}

#[tauri::command]
pub(crate) async fn confirm_ftps_certificate<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    authority: State<'_, FtpsAuthority>,
    request: FtpsCertificateRequest,
) -> Result<FtpsCertificateActionResponse, String> {
    let owner = Arc::new(ConnectionWindow::new(window, host.inner())?);
    let app = owner.window().app_handle().clone();
    let frozen = {
        let mut startup = state.startup.lock().await;
        let settings = ready_settings(&mut startup)?;
        if settings.is_commit_indeterminate() || host.process().remote_settings_authority_revoked()
        {
            return Err("connectionCommitIndeterminate".to_owned());
        }
        authority
            .observations
            .review(settings.snapshot(), &request)
            .ok_or_else(|| "ftpsCertificateObservationChanged".to_owned())?
    };
    let prompt_owner = Arc::clone(&owner);
    let accepted = crate::macos_ftps_certificate_sheet::confirm_certificate(
        owner.window(),
        frozen.clone(),
        move || prompt_owner.is_live(),
    )
    .await
    .map_err(str::to_owned)?;
    if !accepted {
        return Ok(FtpsCertificateActionResponse::Canceled);
    }
    let startup = state.startup.clone();
    let effects = host.inner().clone();
    let observations = Arc::clone(&authority.observations);
    let connection_id = request.connection_id.clone();
    tauri::async_runtime::spawn(async move {
        let revision = tauri::async_runtime::spawn_blocking(move || {
            let mut startup = startup.blocking_lock();
            let settings = ready_settings(&mut startup)?;
            if !owner.is_live() {
                return Err("connectionOwnerUnavailable".to_owned());
            }
            if settings.is_commit_indeterminate()
                || effects.process().remote_settings_authority_revoked()
            {
                return Err("connectionCommitIndeterminate".to_owned());
            }
            let timestamp = unix_now_ms().map_err(|_| "connectionMutationFailed".to_owned())?;
            let previous = settings.snapshot().clone();
            let mutation = observations
                .confirmation_mutation(settings.snapshot(), &request, &frozen, timestamp)
                .ok_or_else(|| "ftpsCertificateObservationChanged".to_owned())?;
            let receipt = settings
                .apply(request.expected_document_revision, mutation)
                .map_err(|error| {
                    mutation_error(
                        prisena_core::connection_registry::ConnectionMutationError::Settings(error),
                    )
                })?;
            observations.sync_settings(settings.snapshot());
            effects.reconcile_ftps_settings(&previous, settings.snapshot());
            Ok(receipt.document_revision())
        })
        .await
        .map_err(|_| "connectionMutationFailed".to_owned())??;
        publish(&app, revision).await;
        Ok(FtpsCertificateActionResponse::Applied {
            connection_id,
            document_revision: revision,
        })
    })
    .await
    .map_err(|_| "connectionMutationFailed".to_owned())?
}

#[tauri::command]
pub(crate) async fn dismiss_ftps_certificate<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    authority: State<'_, FtpsAuthority>,
    request: FtpsCertificateRequest,
) -> Result<FtpsCertificateActionResponse, String> {
    let owner = ConnectionWindow::new(window, host.inner())?;
    let mut startup = state.startup.lock().await;
    let settings = ready_settings(&mut startup)?;
    if !owner.is_live() {
        return Err("connectionOwnerUnavailable".to_owned());
    }
    if settings.is_commit_indeterminate() || host.process().remote_settings_authority_revoked() {
        return Err("connectionCommitIndeterminate".to_owned());
    }
    if !authority
        .observations
        .dismiss(settings.snapshot(), &request)
    {
        return Err("ftpsCertificateObservationChanged".to_owned());
    }
    host.refresh_ftps_roots(&request.connection_id);
    Ok(FtpsCertificateActionResponse::Applied {
        connection_id: request.connection_id,
        document_revision: request.expected_document_revision,
    })
}

async fn publish<R: Runtime>(app: &tauri::AppHandle<R>, revision: u64) {
    let state = app.state::<ApplicationSettingsState>();
    let host = app.state::<crate::SelectedHostState>();
    let formats = app.state::<crate::format_plugin_runtime::FormatPluginRuntime>();
    publish_registry_change(app, &state, &host, &formats, revision).await;
}

fn retry_after_unlock<R: Runtime>(window: &WebviewWindow<R>, vault: CredentialVaultState) {
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn(async move {
        if let Ok(Some(revision)) = vault.retry_binding_cleanup(&app).await {
            publish(&app, revision).await;
        }
    });
}
