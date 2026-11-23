//! Connections commands share the process's one Application Settings owner.

use super::{
    APPLICATION_SETTINGS_CHANGED_EVENT, ApplicationSettingsState, native_appearance,
    projected_application_settings, ready_settings, settings_unavailable,
};
use prisena_core::application_settings::{
    ConnectionAccess, CredentialSource, NativeSettings, SettingsApplyError, SettingsRecoveryError,
    SettingsStartup,
};
use prisena_core::connection_registry::{
    self, ConnectionMutationError, ConnectionMutationRequest, ConnectionMutationResponse,
    ConnectionRegistryChanged, ConnectionRegistryRuntime, ConnectionRegistrySnapshot,
};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

const CONNECTION_REGISTRY_CHANGED_EVENT: &str = "prisena://connection-registry/changed";

#[cfg(prisena_remote_sources)]
pub(crate) mod ftps;
pub(crate) mod hdfs;
#[cfg(target_os = "macos")]
pub(crate) mod hdfs_configuration;
#[cfg(target_os = "macos")]
pub(crate) mod hdfs_keytab;
#[cfg(target_os = "macos")]
mod native_owner;
pub(crate) mod portable;
#[cfg(target_os = "macos")]
pub(crate) mod s3;
#[cfg(prisena_remote_sources)]
pub(crate) mod sftp;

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
    request: ConnectionMutationRequest,
) -> Result<ConnectionMutationResponse, String> {
    // The native producer finishes retirement and publishes the committed
    // revision even if the invoking WebView is closed during the write.
    tauri::async_runtime::spawn(async move {
        let (response, current_revision) = commit_connection_mutation(&app, request).await?;
        if response.changed {
            let state = app.state::<ApplicationSettingsState>();
            let host = app.state::<crate::SelectedHostState>();
            let formats = app.state::<crate::format_plugin_runtime::FormatPluginRuntime>();
            publish_registry_change(&app, &state, &host, &formats, current_revision).await;
        }
        Ok(response)
    })
    .await
    .map_err(|_| "connectionMutationFailed".to_owned())?
}

async fn commit_connection_mutation<R: Runtime>(
    app: &AppHandle<R>,
    request: ConnectionMutationRequest,
) -> Result<(ConnectionMutationResponse, u64), String> {
    let state = app.state::<ApplicationSettingsState>();
    let host = app.state::<crate::SelectedHostState>();
    let startup = state.startup.clone();
    let effects = host.inner().clone();
    let sftp_observations = app
        .try_state::<crate::credential_vault::sftp::SftpAuthority>()
        .map(|authority| authority.observations.clone());
    let ftps_observations = app
        .try_state::<crate::credential_vault::ftps::FtpsAuthority>()
        .map(|authority| authority.observations.clone());
    let (result, retired) = tauri::async_runtime::spawn_blocking(move || {
        let mut startup = startup.blocking_lock();
        let settings = ready_settings(&mut startup)?;
        let previous = settings.snapshot().clone();
        let outcome = connection_registry::apply_connection_mutation(settings, request)
            .map_err(mutation_error)?;
        let retired = if outcome.changed {
            let current = settings.snapshot();
            effects.reconcile_hdfs_settings(&previous, current);
            effects.reconcile_s3_settings(&previous, current);
            effects.reconcile_sftp_settings(&previous, current);
            if let Some(observations) = &sftp_observations {
                observations.sync_settings(current);
            }
            effects.reconcile_ftps_settings(&previous, current);
            if let Some(observations) = &ftps_observations {
                observations.sync_settings(current);
            }
            previous
                .connections()
                .iter()
                .find(|record| record.connection_id == outcome.connection_id)
                .filter(|record| {
                    matches!(
                        &record.access,
                        ConnectionAccess::Hdfs(_)
                            | ConnectionAccess::S3(_)
                            | ConnectionAccess::Sftp(_)
                            | ConnectionAccess::Ftps(_)
                    ) && matches!(
                        record.credential_binding.source,
                        CredentialSource::VaultStatic {}
                    ) && !current.connections().iter().any(|active| {
                        active.connection_id == record.connection_id
                            && active.credential_binding == record.credential_binding
                    })
                })
                .map(|record| {
                    (
                        record.connection_id.clone(),
                        record.credential_binding.binding_id.clone(),
                    )
                })
        } else {
            None
        };
        Ok::<_, String>((outcome, retired))
    })
    .await
    .map_err(|_| "connectionMutationFailed".to_owned())??;
    // The response echoes the caller's single mutation. Cleanup can own a
    // later Settings revision and announces it through the change event.
    let mut current_revision = result.registry.document_revision;
    if let Some((connection, binding)) = retired {
        let vault = app.state::<crate::credential_vault::CredentialVaultState>();
        if let Ok(Some(revision)) = vault
            .retire_connection_credential(app, connection, binding)
            .await
        {
            current_revision = revision;
        }
    }
    Ok((result, current_revision))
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
    let effects = host.inner().clone();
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
            Ok(mut settings) => {
                effects.attach_remote_settings_fence(&mut settings);
                *startup = Some(SettingsStartup::Ready(settings));
                Ok(())
            }
            Err(error) => {
                if matches!(&error, SettingsRecoveryError::CommitIndeterminate(_)) {
                    effects.revoke_remote_settings_authority();
                }
                *startup = NativeSettings::open(directory).ok();
                if let Ok(settings) = ready_settings(&mut startup) {
                    effects.attach_remote_settings_fence(settings);
                }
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

pub(crate) async fn publish_registry_change<R: Runtime>(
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

pub(crate) fn mutation_error(error: ConnectionMutationError) -> String {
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

#[cfg(test)]
#[test]
fn hdfs_revoke_and_legacy_update_keep_their_own_commit_revision() {
    use crate::credential_vault::CredentialVaultState;
    use prisena_core::application_settings::{
        ConnectionRecord, CredentialBinding, SettingsMutation,
    };
    use prisena_credential_vault::VaultOwner;
    use serde_json::json;
    use std::sync::Arc;
    use tauri::test::{mock_builder, mock_context, noop_assets};
    use tokio::sync::Mutex;

    for mutation in [
        json!({"kind":"deleteConnection","connectionId":"connection.fixture","expectedConnectionRevision":"revision.fixture"}),
        json!({
            "kind":"updateHdfsConnection", "connectionId":"connection.fixture",
            "expectedConnectionRevision":"revision.fixture", "displayName":"Updated fixture",
            "config":{"schemaVersion":2,"authentication":{"kind":"simple","userName":"reader"},
                "nameNodes":[{"endpoint":{"host":"nn.example.test","port":8020}}]},
        }),
    ] {
        let directory = tempfile::tempdir().unwrap();
        let mut startup = Some(NativeSettings::open(directory.path()).unwrap());
        let settings = ready_settings(&mut startup).unwrap();
        let binding = "binding.fixture";
        settings.apply(0, SettingsMutation::CreateConnection {
            connection: ConnectionRecord {
                connection_id: "connection.fixture".to_owned(),
                connection_revision: "revision.fixture".to_owned(),
                display_name: "Fixture".to_owned(),
                presentation_order: 0,
                access: serde_json::from_value(json!({"protocol":"hdfs","config":{
                    "schemaVersion":1,"realm":"EXAMPLE.TEST","clientPrincipal":"reader@EXAMPLE.TEST",
                    "kdcEndpoints":[{"host":"kdc.example.test","port":88}],
                    "nameNode":{"endpoint":{"host":"nn.example.test","port":8020},"servicePrincipal":"hdfs/nn@EXAMPLE.TEST"},
                    "dataNodeMappings":[{"advertisedEndpoint":{"host":"dn.example.test","port":9866},
                        "connectEndpoint":{"host":"127.0.0.1","port":19866},"servicePrincipal":"hdfs/dn@EXAMPLE.TEST"}],
                    "protection":"aes256Sha2GssapiPrivacyV1",
                }})).unwrap(),
                credential_binding: CredentialBinding { binding_id: binding.to_owned(), source: CredentialSource::VaultStatic {} },
                host_key_trust: None,
                certificate_trust: None,
            },
        }).unwrap();
        let revision = settings.snapshot().document_revision();
        let mut vault = VaultOwner::open(&directory.path().join("credential-vault")).unwrap();
        vault.initialize(None).unwrap();
        vault
            .insert(binding, b"disposable legacy HDFS row")
            .unwrap();
        drop(vault);

        let startup = Arc::new(Mutex::new(startup));
        let host = crate::SelectedHostState::default();
        let app = mock_builder()
            .manage(ApplicationSettingsState {
                directory: Some(directory.path().to_path_buf()),
                startup: startup.clone(),
                hdfs_checks: Default::default(),
            })
            .manage(CredentialVaultState::new(
                Some(directory.path()),
                startup.clone(),
                host.clone(),
            ))
            .manage(host)
            .build(mock_context(noop_assets()))
            .unwrap();
        let request = serde_json::from_value(
            json!({"expectedDocumentRevision":revision,"mutation":mutation}),
        )
        .unwrap();
        let (receipt, current_revision) =
            tauri::async_runtime::block_on(commit_connection_mutation(app.handle(), request))
                .unwrap();
        assert_eq!(receipt.registry.document_revision, revision + 1);
        assert!(receipt.changed);
        assert_eq!(current_revision, revision + 2);
        let mut current = startup.blocking_lock();
        let snapshot = ready_settings(&mut current).unwrap().snapshot();
        assert_eq!(snapshot.document_revision(), revision + 2);
        assert_eq!(snapshot.credential_cleanup_tombstone_count(), 0);
    }
}
