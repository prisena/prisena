//! Connections commands share the process's one Application Settings owner.

use super::{
    APPLICATION_SETTINGS_CHANGED_EVENT, ApplicationSettingsState, native_appearance,
    projected_application_settings, ready_settings, settings_unavailable,
};
use prisena_core::application_settings::{
    NativeSettings, SettingsApplyError, SettingsRecoveryError, SettingsStartup,
};
use prisena_core::connection_registry::{
    self, ConnectionMutationError, ConnectionMutationRequest, ConnectionMutationResponse,
    ConnectionRegistryChanged, ConnectionRegistryRuntime, ConnectionRegistrySnapshot,
};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

const CONNECTION_REGISTRY_CHANGED_EVENT: &str = "prisena://connection-registry/changed";

pub(crate) mod hdfs;
pub(crate) mod portable;

#[tauri::command]
pub(crate) async fn get_connection_registry(
    state: State<'_, ApplicationSettingsState>,
) -> Result<ConnectionRegistryRuntime, String> {
    let startup = state.startup.lock().await;
    Ok(match startup.as_ref() {
        Some(SettingsStartup::Ready(settings) | SettingsStartup::FirstRun(settings)) => {
            ConnectionRegistryRuntime::Ready {
                registry: ConnectionRegistrySnapshot::from_settings(settings.snapshot()),
            }
        }
        Some(SettingsStartup::SecondProcessLock) => ConnectionRegistryRuntime::SecondProcessLock,
        Some(SettingsStartup::UnsupportedVersion(settings)) => {
            ConnectionRegistryRuntime::UnsupportedVersion {
                schema_version: settings.schema_version(),
            }
        }
        Some(SettingsStartup::RecoveryRequired(settings)) => {
            ConnectionRegistryRuntime::RecoveryRequired {
                document_revision: settings.snapshot().document_revision(),
            }
        }
        Some(SettingsStartup::Damaged(_)) => ConnectionRegistryRuntime::Damaged,
        _ => ConnectionRegistryRuntime::Unavailable,
    })
}

#[tauri::command]
pub(crate) async fn apply_connection_mutation<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    format_plugins: State<'_, crate::format_plugin_runtime::FormatPluginRuntime>,
    request: ConnectionMutationRequest,
) -> Result<ConnectionMutationResponse, String> {
    let startup = state.startup.clone();
    let effects = host.inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let mut startup = startup.blocking_lock();
        let settings = ready_settings(&mut startup)?;
        let previous = settings.snapshot().clone();
        let outcome = connection_registry::apply_connection_mutation(settings, request)
            .map_err(mutation_error)?;
        if outcome.changed {
            effects.reconcile_hdfs_settings(&previous, settings.snapshot());
        }
        Ok::<_, String>(outcome)
    })
    .await
    .map_err(|_| "connectionMutationFailed".to_owned())??;
    if result.changed {
        publish_registry_change(
            &app,
            &state,
            &host,
            &format_plugins,
            result.registry.document_revision,
        )
        .await;
    }
    Ok(result)
}

#[tauri::command]
pub(crate) async fn recover_connection_registry<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    format_plugins: State<'_, crate::format_plugin_runtime::FormatPluginRuntime>,
    expected_document_revision: u64,
) -> Result<(), String> {
    let startup = state.startup.clone();
    let directory = state.directory.clone().ok_or_else(settings_unavailable)?;
    let vault = app
        .state::<crate::credential_vault::CredentialVaultState>()
        .inner()
        .clone();
    let recover_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut startup = startup.blocking_lock();
        let Some(SettingsStartup::RecoveryRequired(settings)) = startup.as_ref() else {
            return Err("settingsRecoveryNotRequired".to_owned());
        };
        if settings.snapshot().document_revision() != expected_document_revision {
            return Err("staleSettingsDocumentRevision".to_owned());
        }
        let Some(SettingsStartup::RecoveryRequired(settings)) = startup.take() else {
            return Err("settingsRecoveryNotRequired".to_owned());
        };
        match settings.recover() {
            Ok(settings) => {
                *startup = Some(SettingsStartup::Ready(settings));
                Ok(())
            }
            Err(error) => {
                *startup = NativeSettings::open(directory).ok();
                vault.reconcile_settings_owner(&recover_app, &startup)?;
                Err(match error {
                    SettingsRecoveryError::PrimaryChanged => "settingsRecoveryPrimaryChanged",
                    SettingsRecoveryError::CommitIndeterminate(_) => {
                        "settingsRecoveryCommitIndeterminate"
                    }
                    _ => "settingsRecoveryFailed",
                }
                .to_owned())
            }
        }
    })
    .await
    .map_err(|_| "settingsRecoveryFailed".to_owned())??;
    publish_registry_change(
        &app,
        &state,
        &host,
        &format_plugins,
        expected_document_revision,
    )
    .await;
    Ok(())
}

pub(super) fn emit_connection_registry_changed<R: Runtime>(
    app: &AppHandle<R>,
    document_revision: u64,
) {
    let _ = app.emit(
        CONNECTION_REGISTRY_CHANGED_EVENT,
        &ConnectionRegistryChanged { document_revision },
    );
}

async fn publish_registry_change<R: Runtime>(
    app: &AppHandle<R>,
    state: &ApplicationSettingsState,
    host: &crate::SelectedHostState,
    format_plugins: &crate::format_plugin_runtime::FormatPluginRuntime,
    document_revision: u64,
) {
    emit_connection_registry_changed(app, document_revision);
    if let Ok((revision, settings)) = state.worker_job_policy().await {
        let _ = host.apply_worker_job_settings(revision, settings).await;
    }
    if let Ok(view) = projected_application_settings(
        app,
        state,
        host,
        &format_plugins.plugin_default_candidates(),
    )
    .await
    {
        app.set_theme(native_appearance(view.appearance.mode.value));
        let _ = app.emit(APPLICATION_SETTINGS_CHANGED_EVENT, &view);
    }
}

fn mutation_error(error: ConnectionMutationError) -> String {
    match error {
        ConnectionMutationError::Settings(SettingsApplyError::StaleDocumentRevision { .. }) => {
            "staleSettingsDocumentRevision"
        }
        ConnectionMutationError::Settings(SettingsApplyError::InvalidMutation) => {
            "invalidConnectionSettings"
        }
        ConnectionMutationError::Settings(SettingsApplyError::CommitIndeterminate(_)) => {
            "connectionCommitIndeterminate"
        }
        ConnectionMutationError::Settings(_) => "connectionMutationFailed",
        ConnectionMutationError::StaleConnectionRevision => "staleConnectionRevision",
        ConnectionMutationError::UnknownConnection => "unknownConnection",
        ConnectionMutationError::UnknownMountedRoot => "unknownMountedRoot",
        ConnectionMutationError::UnsupportedProtocol => "unsupportedConnectionProtocol",
        ConnectionMutationError::IdentityGeneration(_) => "settingsIdentityFailed",
        ConnectionMutationError::PortableSettings(error) => return portable::portable_error(error),
    }
    .to_owned()
}
