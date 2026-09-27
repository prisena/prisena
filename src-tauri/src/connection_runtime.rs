//! Format-neutral ownership of application settings and Connection metadata.
//!
//! Remote transports remain worker-cutover work, but the Selected Worker host
//! must still be the sole durable owner of non-secret settings, credential
//! bindings, revisions, and credential vault handoff. No format or engine type enters
//! this module.

use prisena_core::application_preferences::{
    AppearanceMode, ApplicationSettingsView, CodeTheme, EffectiveEvidence, EffectiveOpenBudget,
    EffectiveQueryEngine, EvidenceSetting, OpenBudgetSetting, QueryEngineSetting, SettingsDomain,
    WorkerJobSetting,
};
use prisena_core::application_settings::{
    Addressing, ConnectionEndpoint, DamagedSettings, NativeSettings, PORTABLE_SETTINGS_MAX_BYTES,
    RecoverableSettings, RegionBinding, SettingsRecoveryError, SettingsSnapshot, SettingsStartup,
    TransportSecurity, UnsupportedSettings,
};
use prisena_core::connection_registry::{
    ConnectionAuthority, ConnectionAuthorityError, ConnectionChangeIntent, ConnectionCheckOutcome,
    ConnectionMutationOutcome, ConnectionRegistrySnapshot, CredentialChangeIntent,
    CredentialSourceIntent, NativeCredentialPresentationError, NativeCredentialStoreError,
    NativeCredentialStoreOperation, PreferenceMutation, RevocationOutcome,
};
use prisena_format_plugin_host::FrozenHostJobPolicy;
use prisena_format_plugin_host::contract::WorkerOpenReadPolicyV1;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{App, Emitter, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::Mutex;

#[cfg(target_os = "macos")]
use crate::macos_credential_sheet::native_static_credential_presenter;

const CONNECTION_REGISTRY_CHANGED_EVENT: &str = "prisena://connection-registry/changed";
const APPLICATION_SETTINGS_CHANGED_EVENT: &str = "prisena://application-settings/changed";

#[derive(Clone)]
pub(crate) struct ApplicationRegistryState {
    runtime: Arc<Mutex<ApplicationRegistryRuntime>>,
}

enum ApplicationRegistryRuntime {
    Ready(ConnectionAuthority),
    SecondProcessLock {
        directory: PathBuf,
    },
    UnsupportedVersion(UnsupportedSettings),
    RecoveryRequired {
        settings: RecoverableSettings,
        #[cfg(target_os = "macos")]
        native_credential_store: prisena_core::connection_registry::NativeCredentialStore,
    },
    Damaged {
        _owner: DamagedSettings,
    },
    Unavailable,
}

/** A read-only, coherent preference snapshot for local Jobs only. */
struct LocalExecutionSettings {
    document_revision: u64,
    plugin_defaults: prisena_core::application_preferences::PluginDefaultsSection,
    worker_jobs: prisena_format_plugin_host::contract::WorkerJobSettingsV1,
    open: EffectiveOpenBudget,
    evidence: EffectiveEvidence,
    query_engine: EffectiveQueryEngine,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LocalPluginDefaultView {
    document_revision: u64,
    plugin_id: String,
}

impl LocalExecutionSettings {
    fn from_authority(authority: &ConnectionAuthority) -> Self {
        Self {
            document_revision: authority.snapshot().document_revision,
            plugin_defaults: authority.plugin_defaults().clone(),
            worker_jobs: authority.worker_job_settings(),
            open: authority.open_budget_settings(),
            evidence: authority.evidence_settings(),
            query_engine: authority.query_engine_settings(),
        }
    }

    fn from_snapshot(snapshot: &SettingsSnapshot) -> Self {
        Self {
            document_revision: snapshot.document_revision(),
            plugin_defaults: snapshot.plugin_defaults().clone(),
            worker_jobs: snapshot.worker_jobs().effective(),
            open: snapshot.open_budget().effective(),
            evidence: snapshot.evidence().effective(),
            query_engine: snapshot.query_engine().effective(),
        }
    }

    fn frozen_job_policy(self) -> Result<FrozenHostJobPolicy, String> {
        FrozenHostJobPolicy::new(
            self.document_revision,
            self.worker_jobs,
            WorkerOpenReadPolicyV1 {
                session_retained_mib: self.open.session_retained_mib,
                process_retained_mib: self.open.process_retained_mib,
                process_sessions: u64::from(self.open.process_sessions),
                open_deadline_seconds: self.open.open_deadline_seconds,
                evidence_window_rows: u64::from(self.evidence.window_rows),
            },
        )
        .map_err(|_| "workerJobPolicyInvalid".to_owned())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(
    tag = "status",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum ConnectionRegistryRuntimeProjection {
    Ready {
        registry: ConnectionRegistrySnapshot,
    },
    SecondProcessLock,
    UnsupportedVersion {
        schema_version: u64,
    },
    RecoveryRequired {
        document_revision: u64,
    },
    Damaged,
    Unavailable,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum ConnectionMutationRequest {
    CreateConnection {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "displayName")]
        display_name: String,
        #[serde(rename = "presentationOrder")]
        presentation_order: u32,
        endpoint: ConnectionEndpoint,
        addressing: Addressing,
        transport: TransportSecurity,
        #[serde(rename = "credentialSource")]
        credential_source: CredentialSourceRequest,
    },
    UpdateConnectionPresentation {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "connectionId")]
        connection_id: String,
        #[serde(rename = "displayName")]
        display_name: String,
        #[serde(rename = "presentationOrder")]
        presentation_order: u32,
    },
    ReplaceConnectionAccess {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "connectionId")]
        connection_id: String,
        #[serde(rename = "expectedConnectionRevision")]
        expected_connection_revision: String,
        endpoint: ConnectionEndpoint,
        addressing: Addressing,
        transport: TransportSecurity,
        credential: CredentialChangeRequest,
    },
    DeleteConnection {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "connectionId")]
        connection_id: String,
        #[serde(rename = "expectedConnectionRevision")]
        expected_connection_revision: String,
    },
    CreateMountedRoot {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "connectionId")]
        connection_id: String,
        #[serde(rename = "displayName")]
        display_name: String,
        bucket: String,
        prefix: String,
        #[serde(rename = "regionBinding")]
        region_binding: RegionBinding,
    },
    UpdateMountedRoot {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "mountId")]
        mount_id: String,
        #[serde(rename = "displayName")]
        display_name: String,
        bucket: String,
        prefix: String,
        #[serde(rename = "regionBinding")]
        region_binding: RegionBinding,
    },
    ForgetMountedRoot {
        #[serde(rename = "expectedDocumentRevision")]
        expected_document_revision: u64,
        #[serde(rename = "mountId")]
        mount_id: String,
    },
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum CredentialSourceRequest {
    VaultStatic {},
    Anonymous {},
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum CredentialChangeRequest {
    KeepCurrent {},
    Replace { source: CredentialSourceRequest },
}

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum PreferenceMutationRequest {
    SetParquetPlugin { value: Option<String> },
    SetAppearanceMode { value: Option<AppearanceMode> },
    SetCodeTheme { value: Option<CodeTheme> },
    SetMemoryLimitMib { value: Option<u64> },
    SetDiskSpill { value: Option<bool> },
    SetTargetPartitions { value: Option<u32> },
    SetBatchSize { value: Option<u32> },
    SetParquetPushdownFilters { value: Option<bool> },
    SetSessionRetainedMib { value: Option<u64> },
    SetProcessRetainedMib { value: Option<u64> },
    SetProcessSessions { value: Option<u32> },
    SetOpenDeadlineSeconds { value: Option<u64> },
    SetEvidenceWindowRows { value: Option<u32> },
    SetWorkerOpenConcurrency { value: Option<u64> },
    SetWorkerQueryConcurrency { value: Option<u64> },
    SetWorkerGenerateConcurrency { value: Option<u64> },
    SetWorkerLiveReadConcurrency { value: Option<u64> },
    SetWorkerQueuedJobs { value: Option<u64> },
    SetWorkerQueuedJobsPerWindow { value: Option<u64> },
    SetWorkerQueuedParametersMib { value: Option<u64> },
    SetWorkerControlTimeoutSeconds { value: Option<u64> },
    SetWorkerTransferTimeoutSeconds { value: Option<u64> },
    SetWorkerCredentialWaitSeconds { value: Option<u64> },
    SetWorkerCancelDrainSeconds { value: Option<u64> },
    SetWorkerQueryExecutionSeconds { value: Option<u64> },
    SetWorkerGenerateExecutionSeconds { value: Option<u64> },
    SetWorkerResultRows { value: Option<u64> },
    SetWorkerResultBatchSummaries { value: Option<u64> },
    SetWorkerResultCellCharacters { value: Option<u64> },
    SetWorkerResultPayloadMib { value: Option<u64> },
    SetWorkerUnclaimedResultSeconds { value: Option<u64> },
    SetWorkerUnclaimedResults { value: Option<u64> },
    SetWorkerUnclaimedResultMib { value: Option<u64> },
    ResetDomain { domain: SettingsDomain },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConnectionCheckResponse {
    request_id: String,
    outcome: ConnectionCheckOutcome,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConnectionRevocationResponse {
    request_id: String,
    outcome: RevocationOutcome,
}

#[derive(Debug, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum PortableSettingsExportResponse {
    Canceled,
    Exported { document_revision: u64 },
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RegistryReplacementResponse {
    changed: bool,
    registry: ConnectionRegistrySnapshot,
}

pub(crate) fn install_application_registry<R: Runtime>(app: &mut App<R>) {
    let mut vault = crate::credential_vault::CredentialVaultState::unavailable();
    let runtime = match app.path().app_config_dir() {
        Ok(directory) => match NativeSettings::open(&directory) {
            Ok(SettingsStartup::FirstRun(settings) | SettingsStartup::Ready(settings)) => {
                #[cfg(target_os = "macos")]
                {
                    vault = crate::credential_vault::CredentialVaultState::open(&directory);
                    ApplicationRegistryRuntime::Ready(
                        ConnectionAuthority::new_with_native_credential_store(
                            settings,
                            vault.store(),
                        ),
                    )
                }
                #[cfg(not(target_os = "macos"))]
                {
                    ApplicationRegistryRuntime::Ready(ConnectionAuthority::new(settings))
                }
            }
            Ok(SettingsStartup::SecondProcessLock) => {
                ApplicationRegistryRuntime::SecondProcessLock { directory }
            }
            Ok(SettingsStartup::UnsupportedVersion(settings)) => {
                ApplicationRegistryRuntime::UnsupportedVersion(settings)
            }
            Ok(SettingsStartup::RecoveryRequired(settings)) => {
                vault = crate::credential_vault::CredentialVaultState::open(&directory);
                ApplicationRegistryRuntime::RecoveryRequired {
                    settings,
                    #[cfg(target_os = "macos")]
                    native_credential_store: vault.store(),
                }
            }
            Ok(SettingsStartup::Damaged(settings)) => {
                ApplicationRegistryRuntime::Damaged { _owner: settings }
            }
            Ok(_) | Err(_) => ApplicationRegistryRuntime::Unavailable,
        },
        Err(_) => ApplicationRegistryRuntime::Unavailable,
    };
    let state = ApplicationRegistryState {
        runtime: Arc::new(Mutex::new(runtime)),
    };
    app.manage(state.clone());
    app.manage(vault);
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        if let Ok(view) = state.application_settings_view().await {
            handle.set_theme(native_appearance(view.appearance.mode.value));
        }
    });
}

impl ApplicationRegistryState {
    /// Explicit user-operation preflight; never prompt from Worker polling.
    pub(crate) async fn ensure_connection_credentials<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        connection_id: &str,
    ) -> Result<(), String> {
        let uses_vault = {
            let runtime = self.runtime.lock().await;
            let snapshot = ready_authority_ref(&runtime)?.snapshot();
            let connection = snapshot
                .connections
                .iter()
                .find(|c| c.connection_id == connection_id)
                .ok_or_else(|| "unknownConnection".to_owned())?;
            matches!(
                connection.credential_source,
                prisena_core::application_settings::CredentialSource::VaultStatic {}
            )
        };
        if uses_vault {
            let vault = window.state::<crate::credential_vault::CredentialVaultState>();
            if !vault.ensure_ready(window).await? {
                return Err("vaultCanceled".to_owned());
            }
        }
        Ok(())
    }

    async fn local_execution_settings(&self) -> Result<LocalExecutionSettings, String> {
        let directory = {
            let runtime = self.runtime.lock().await;
            match &*runtime {
                ApplicationRegistryRuntime::Ready(authority) => {
                    return Ok(LocalExecutionSettings::from_authority(authority));
                }
                ApplicationRegistryRuntime::SecondProcessLock { directory } => directory.clone(),
                _ => return Err("localSettingsUnavailable".to_owned()),
            }
        };
        read_secondary_settings_snapshot(directory)
            .await
            .map(|snapshot| LocalExecutionSettings::from_snapshot(&snapshot))
    }

    /// The effective Settings default for `format_id`, when the document
    /// stores one for that format.
    pub(crate) async fn plugin_default(&self, format_id: &str) -> Result<Option<String>, String> {
        Ok(self
            .local_execution_settings()
            .await?
            .plugin_defaults
            .effective_for(format_id)
            .map(str::to_owned))
    }

    pub(crate) async fn local_plugin_default_view(&self) -> Result<LocalPluginDefaultView, String> {
        let local = self.local_execution_settings().await?;
        Ok(LocalPluginDefaultView {
            document_revision: local.document_revision,
            plugin_id: local.plugin_defaults.effective_parquet().to_owned(),
        })
    }

    pub(crate) async fn application_settings_view(
        &self,
    ) -> Result<ApplicationSettingsView, String> {
        let runtime = self.runtime.lock().await;
        Ok(ready_authority_ref(&runtime)?.application_settings_view())
    }

    pub(crate) async fn worker_job_policy(
        &self,
    ) -> Result<
        (
            u64,
            prisena_format_plugin_host::contract::WorkerJobSettingsV1,
        ),
        String,
    > {
        let local = self.local_execution_settings().await?;
        Ok((local.document_revision, local.worker_jobs))
    }

    pub(crate) async fn frozen_worker_job_policy(&self) -> Result<FrozenHostJobPolicy, String> {
        self.local_execution_settings().await?.frozen_job_policy()
    }

    pub(crate) async fn frozen_query_configuration(
        &self,
    ) -> Result<(EffectiveQueryEngine, FrozenHostJobPolicy), String> {
        let local = self.local_execution_settings().await?;
        let query = local.query_engine;
        Ok((query, local.frozen_job_policy()?))
    }

    /// The durable Mounted Root Specification and its Connection, for one
    /// Window that is about to mount it.
    pub(crate) async fn mounted_root_binding(
        &self,
        mount_id: &str,
    ) -> Result<
        (
            prisena_core::connection_registry::MountedRootProjection,
            prisena_core::connection_registry::ConnectionProjection,
        ),
        String,
    > {
        let runtime = self.runtime.lock().await;
        let snapshot = ready_authority_ref(&runtime)?.snapshot();
        let mounted = snapshot
            .mounted_roots
            .into_iter()
            .find(|root| root.mount_id == mount_id)
            .ok_or_else(|| "unknownMountedRoot".to_owned())?;
        let connection = snapshot
            .connections
            .into_iter()
            .find(|connection| connection.connection_id == mounted.connection_id)
            .ok_or_else(|| "unknownConnection".to_owned())?;
        Ok((mounted, connection))
    }

    /// One exact-Revision credential lease for a Mounted Root's discovery
    /// operations (listing, recognition probes, the Mounted Root check).
    pub(crate) async fn acquire_access_lease(
        &self,
        intent: prisena_core::connection_registry::AccessIntent,
    ) -> Result<prisena_core::connection_registry::AccessLease, ConnectionAuthorityError> {
        let mut runtime = self.runtime.lock().await;
        let authority = ready_authority(&mut runtime).map_err(|_| {
            ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability:
                    prisena_core::connection_registry::ConnectionAvailability::Unavailable,
            }
        })?;
        authority.acquire(intent).await
    }

    /// One exact-Revision credential lease for account-level Bucket Discovery.
    pub(crate) async fn acquire_bucket_discovery(
        &self,
        connection_id: &str,
        connection_revision: &str,
    ) -> Result<prisena_core::connection_registry::ConnectionDiscoveryLease, ConnectionAuthorityError>
    {
        let mut runtime = self.runtime.lock().await;
        let authority = ready_authority(&mut runtime).map_err(|_| {
            ConnectionAuthorityError::CredentialResolutionUnavailable {
                availability:
                    prisena_core::connection_registry::ConnectionAvailability::Unavailable,
            }
        })?;
        authority
            .acquire_bucket_discovery(connection_id, connection_revision)
            .await
    }

    pub(crate) async fn bind_worker_session_source(
        &self,
        intent: prisena_core::connection_registry::AccessIntent,
    ) -> Result<Arc<prisena_core::connection_registry::SessionSourceAuthority>, String> {
        let mut runtime = self.runtime.lock().await;
        ready_authority(&mut runtime)?
            .bind_session_source(intent)
            .map(Arc::new)
            .map_err(|_| "workerSourceBindingUnavailable".to_owned())
    }

    pub(crate) async fn resolve_worker_job_credentials(
        &self,
        intent: prisena_core::connection_registry::SessionAccessIntent,
    ) -> Result<prisena_core::connection_registry::AccessLease, &'static str> {
        let resolution = {
            let mut runtime = self.runtime.lock().await;
            let authority = ready_authority(&mut runtime).map_err(|_| "registry-unavailable")?;
            authority
                .begin_reacquire_session(intent)
                .map_err(|error| worker_credential_resolution_code(&error))?
        };
        resolution
            .resolve()
            .await
            .map_err(|error| worker_credential_resolution_code(&error))
    }

    pub(crate) async fn reconcile_credential_cleanup(
        &self,
    ) -> Result<Option<ConnectionRegistrySnapshot>, String> {
        let mut runtime = self.runtime.lock().await;
        let authority = ready_authority(&mut runtime)?;
        let before = authority.snapshot().document_revision;
        let outcome = authority
            .reconcile_credential_cleanup()
            .await
            .map_err(|_| "credentialCleanupFailed".to_owned())?;
        Ok((outcome.document_revision != before).then(|| authority.snapshot()))
    }
}

fn worker_credential_resolution_code(error: &ConnectionAuthorityError) -> &'static str {
    use prisena_core::connection_registry::ConnectionAvailability;

    match error {
        ConnectionAuthorityError::CredentialResolutionUnavailable { availability } => {
            match availability {
                ConnectionAvailability::Missing => "credential-missing",
                ConnectionAvailability::Locked => "credential-locked",
                ConnectionAvailability::Expired => "credential-expired",
                ConnectionAvailability::Misconfigured => "credential-misconfigured",
                ConnectionAvailability::Revoked => "connection-revoked",
                ConnectionAvailability::Unchecked
                | ConnectionAvailability::Ready
                | ConnectionAvailability::Unavailable => "credential-unavailable",
            }
        }
        _ => "credential-unavailable",
    }
}

async fn read_secondary_settings_snapshot(directory: PathBuf) -> Result<SettingsSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || {
        NativeSettings::read_secondary_local_snapshot(directory)
    })
    .await
    .map_err(|_| "localSettingsUnavailable".to_owned())?
    .map_err(|_| "localSettingsUnavailable".to_owned())
}

async fn projected_application_settings(
    state: &ApplicationRegistryState,
    host: &crate::SelectedHostState,
) -> Result<ApplicationSettingsView, String> {
    let mut view = state.application_settings_view().await?;
    view.worker_jobs.application = host.worker_job_application_projection();
    Ok(view)
}

#[tauri::command]
pub(crate) async fn get_connection_registry(
    state: State<'_, ApplicationRegistryState>,
) -> Result<ConnectionRegistryRuntimeProjection, String> {
    let runtime = state.runtime.lock().await;
    Ok(project_runtime(&runtime))
}

#[tauri::command]
pub(crate) async fn recover_connection_registry<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
) -> Result<ConnectionRegistryRuntimeProjection, String> {
    let settings = {
        let mut runtime = state.runtime.lock().await;
        match std::mem::replace(&mut *runtime, ApplicationRegistryRuntime::Unavailable) {
            ApplicationRegistryRuntime::RecoveryRequired {
                settings,
                #[cfg(target_os = "macos")]
                native_credential_store,
            } => {
                #[cfg(target_os = "macos")]
                let store = Some(native_credential_store);
                #[cfg(not(target_os = "macos"))]
                let store = None;
                (settings, store)
            }
            other => {
                *runtime = other;
                return Err("settingsRecoveryNotRequired".to_owned());
            }
        }
    };
    let recovered = tauri::async_runtime::spawn_blocking(move || settings.0.recover())
        .await
        .map_err(|_| "settingsRecoveryFailed".to_owned())?
        .map_err(safe_settings_recovery_error)?;
    #[cfg(target_os = "macos")]
    let mut authority = ConnectionAuthority::new_with_native_credential_store(
        recovered,
        settings.1.expect("recovery retains its credential store"),
    );
    #[cfg(not(target_os = "macos"))]
    let mut authority = ConnectionAuthority::new(recovered);
    let _ = authority.reconcile_credential_cleanup().await;
    let registry = authority.snapshot();
    *state.runtime.lock().await = ApplicationRegistryRuntime::Ready(authority);
    let (revision, worker_settings) = state.worker_job_policy().await?;
    let _ = host
        .apply_worker_job_settings(revision, worker_settings)
        .await;
    let view = projected_application_settings(&state, &host).await?;
    owner_window
        .app_handle()
        .set_theme(native_appearance(view.appearance.mode.value));
    let _ = owner_window
        .app_handle()
        .emit(APPLICATION_SETTINGS_CHANGED_EVENT, &view);
    emit_connection_registry_changed(&owner_window, registry.document_revision);
    Ok(ConnectionRegistryRuntimeProjection::Ready { registry })
}

#[tauri::command]
pub(crate) async fn read_application_settings(
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
) -> Result<ApplicationSettingsView, String> {
    if let Ok((revision, settings)) = state.worker_job_policy().await {
        let _ = host.apply_worker_job_settings(revision, settings).await;
    }
    projected_application_settings(&state, &host).await
}

#[tauri::command]
pub(crate) async fn read_local_plugin_default(
    state: State<'_, ApplicationRegistryState>,
) -> Result<LocalPluginDefaultView, String> {
    state.local_plugin_default_view().await
}

#[tauri::command]
pub(crate) async fn read_engine_options() -> Result<Vec<serde_json::Value>, String> {
    // A complete, producer-qualified inventory has no Settings read path yet.
    // The engine-free Host must not present missing evidence as an empty inventory
    // or start a Query to manufacture it. Run-scoped observations stay on the Run.
    Err("engine-option-inventory-unavailable".to_owned())
}

#[tauri::command]
pub(crate) async fn apply_application_settings_mutation<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
    format_plugins: State<'_, crate::format_plugin_runtime::FormatPluginRuntime>,
    expected_document_revision: u64,
    mutation: PreferenceMutationRequest,
) -> Result<ApplicationSettingsView, String> {
    if let PreferenceMutationRequest::SetParquetPlugin {
        value: Some(plugin_id),
    } = &mutation
    {
        format_plugins.validate_plugin_default(
            prisena_core::application_preferences::PLUGIN_DEFAULT_FORMAT_ID,
            plugin_id,
        )?;
    }
    let (committed_revision, appearance, worker_settings) = {
        let mut runtime = state.runtime.lock().await;
        let authority = ready_authority(&mut runtime)?;
        let view = authority
            .apply_preference_mutation(expected_document_revision, mutation.into())
            .map_err(safe_registry_mutation_error)?;
        (
            view.document_revision,
            view.appearance.mode.value,
            authority.worker_job_settings(),
        )
    };
    let _ = host
        .apply_worker_job_settings(committed_revision, worker_settings)
        .await;
    let view = projected_application_settings(&state, &host).await?;
    owner_window
        .app_handle()
        .set_theme(native_appearance(appearance));
    let _ = owner_window
        .app_handle()
        .emit(APPLICATION_SETTINGS_CHANGED_EVENT, &view);
    Ok(view)
}

#[tauri::command]
pub(crate) async fn apply_connection_mutation<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
    mutation: ConnectionMutationRequest,
) -> Result<ConnectionMutationOutcome, String> {
    let requires_native_static = mutation.requires_native_static_handoff();
    let intent = ConnectionChangeIntent::from(mutation);
    let (prepared, non_static_intent) = if requires_native_static {
        let runtime = state.runtime.lock().await;
        let prepared = ready_authority_ref(&runtime)?
            .prepare_native_static_change(intent)
            .map_err(safe_registry_mutation_error)?;
        (Some(prepared), None)
    } else {
        (None, Some(intent))
    };
    #[cfg(target_os = "macos")]
    let (presenter, _vault_mutation_guard) = if requires_native_static {
        let vault = owner_window.state::<crate::credential_vault::CredentialVaultState>();
        let Some(guard) = vault.begin_static_entry(&owner_window).await? else {
            return Ok(ConnectionMutationOutcome::NativeStaticCredentialCanceled);
        };
        // Collect outside the registry lock; the authority revalidates OCC and
        // owns the single stage/commit/compensation workflow after submission.
        let outcome = native_static_credential_presenter(owner_window.clone())
            .present()
            .await
            .map_err(|status| {
                safe_registry_mutation_error(
                    ConnectionAuthorityError::NativeCredentialPresentation { status },
                )
            })?;
        if matches!(
            outcome,
            prisena_core::connection_registry::NativeStaticCredentialPromptOutcome::Canceled
        ) {
            return Ok(ConnectionMutationOutcome::NativeStaticCredentialCanceled);
        }
        (
            Some(
                prisena_core::connection_registry::NativeStaticCredentialPresenter::new(
                    move || async move { Ok(outcome) },
                ),
            ),
            Some(guard),
        )
    } else {
        (None, None)
    };
    let mut runtime = state.runtime.lock().await;
    let authority = ready_authority(&mut runtime)?;
    #[cfg(target_os = "macos")]
    let outcome = if requires_native_static {
        authority
            .apply_prepared_native_static(
                prepared.expect("static draft was prevalidated"),
                presenter.expect("static input was collected natively"),
            )
            .await
    } else {
        authority.apply(non_static_intent.expect("non-static intent"))
    };
    #[cfg(not(target_os = "macos"))]
    let outcome = {
        let _ = prepared;
        if requires_native_static {
            return Err("vaultSheetUnavailable".to_owned());
        }
        authority.apply(non_static_intent.expect("non-static intent"))
    };
    let revision_fences = authority.take_worker_revision_fences();
    drop(runtime);
    let fence_result = host.install_worker_revision_fences(&revision_fences);
    let outcome = outcome.map_err(safe_registry_mutation_error)?;
    fence_result?;
    if let ConnectionMutationOutcome::Applied(receipt) = &outcome
        && receipt.changed
    {
        let _ = state.reconcile_credential_cleanup().await;
        let (policy_revision, worker_settings) = state.worker_job_policy().await?;
        emit_connection_registry_changed(&owner_window, policy_revision);
        let _ = host
            .apply_worker_job_settings(policy_revision, worker_settings)
            .await;
        let view = projected_application_settings(&state, &host).await?;
        let _ = owner_window
            .app_handle()
            .emit(APPLICATION_SETTINGS_CHANGED_EVENT, &view);
    }
    Ok(outcome)
}

#[tauri::command]
pub(crate) async fn check_connection<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    connection_id: String,
    connection_revision: String,
    request_id: String,
) -> Result<ConnectionCheckResponse, String> {
    validate_request_id(&request_id)?;
    state
        .ensure_connection_credentials(&owner_window, &connection_id)
        .await?;
    let runtime = state.runtime.lock().await;
    let outcome = ready_authority_ref(&runtime)?
        .check_current(&connection_id, &connection_revision)
        .await
        .map_err(|_| "connectionCheckFailed".to_owned())?;
    Ok(ConnectionCheckResponse {
        request_id,
        outcome,
    })
}

#[tauri::command]
pub(crate) async fn revoke_previous_connection_revisions(
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
    connection_id: String,
    current_connection_revision: String,
    request_id: String,
) -> Result<ConnectionRevocationResponse, String> {
    validate_request_id(&request_id)?;
    let mut runtime = state.runtime.lock().await;
    let authority = ready_authority(&mut runtime)?;
    let outcome = authority
        .revoke_previous(&connection_id, &current_connection_revision)
        .map_err(|_| "connectionRevocationFailed".to_owned())?;
    let revision_fences = authority.take_worker_revision_fences();
    drop(runtime);
    host.install_worker_revision_fences(&revision_fences)?;
    Ok(ConnectionRevocationResponse {
        request_id,
        outcome,
    })
}

#[tauri::command]
pub(crate) async fn export_connection_settings<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
) -> Result<PortableSettingsExportResponse, String> {
    let app = owner_window.app_handle().clone();
    let path = pick_path(move || {
        app.dialog()
            .file()
            .set_parent(&owner_window)
            .set_title("Export application settings")
            .set_file_name("prisena-settings.json")
            .add_filter("Prisena application settings", &["json"])
            .blocking_save_file()
    })
    .await?;
    let Some(path) = path else {
        return Ok(PortableSettingsExportResponse::Canceled);
    };
    let (document_revision, bytes) = {
        let runtime = state.runtime.lock().await;
        let authority = ready_authority_ref(&runtime)?;
        (
            authority.snapshot().document_revision,
            authority
                .export_portable_settings()
                .map_err(safe_registry_mutation_error)?,
        )
    };
    tauri::async_runtime::spawn_blocking(move || write_portable_settings_file(&path, &bytes))
        .await
        .map_err(|_| "portableSettingsWriteFailed".to_owned())??;
    Ok(PortableSettingsExportResponse::Exported { document_revision })
}

#[tauri::command]
pub(crate) async fn import_connection_settings<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
    expected_document_revision: u64,
) -> Result<Option<RegistryReplacementResponse>, String> {
    let app = owner_window.app_handle().clone();
    let parent = owner_window.clone();
    let path = pick_path(move || {
        app.dialog()
            .file()
            .set_parent(&parent)
            .set_title("Import application settings")
            .add_filter("Prisena application settings", &["json"])
            .blocking_pick_file()
    })
    .await?;
    let Some(path) = path else { return Ok(None) };
    let bytes = tauri::async_runtime::spawn_blocking(move || read_portable_settings_file(&path))
        .await
        .map_err(|_| "portableSettingsReadFailed".to_owned())??;
    let (before, registry, revision_fences) = {
        let mut runtime = state.runtime.lock().await;
        let authority = ready_authority(&mut runtime)?;
        let before = authority.snapshot();
        let registry = authority.import_portable_settings(expected_document_revision, &bytes);
        let revision_fences = authority.take_worker_revision_fences();
        (before, registry, revision_fences)
    };
    let fence_result = host.install_worker_revision_fences(&revision_fences);
    let registry = registry.map_err(safe_registry_mutation_error)?;
    fence_result?;
    Ok(Some(
        finalize_registry_replacement(&owner_window, &state, &host, before, registry).await?,
    ))
}

#[tauri::command]
pub(crate) async fn reset_application_settings<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
    expected_document_revision: u64,
) -> Result<RegistryReplacementResponse, String> {
    let (before, registry, revision_fences) = {
        let mut runtime = state.runtime.lock().await;
        let authority = ready_authority(&mut runtime)?;
        let before = authority.snapshot();
        let registry = authority.reset_settings(expected_document_revision);
        let revision_fences = authority.take_worker_revision_fences();
        (before, registry, revision_fences)
    };
    let fence_result = host.install_worker_revision_fences(&revision_fences);
    let registry = registry.map_err(safe_registry_mutation_error)?;
    fence_result?;
    finalize_registry_replacement(&owner_window, &state, &host, before, registry).await
}

async fn finalize_registry_replacement<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    state: &ApplicationRegistryState,
    host: &crate::SelectedHostState,
    before: ConnectionRegistrySnapshot,
    mut registry: ConnectionRegistrySnapshot,
) -> Result<RegistryReplacementResponse, String> {
    let changed = before.document_revision != registry.document_revision;
    if changed {
        if let Ok(Some(reconciled)) = state.reconcile_credential_cleanup().await {
            registry = reconciled;
        }
        let (policy_revision, settings) = state.worker_job_policy().await?;
        emit_connection_registry_changed(owner_window, policy_revision);
        let _ = host
            .apply_worker_job_settings(policy_revision, settings)
            .await;
        let view = projected_application_settings(state, host).await?;
        owner_window
            .app_handle()
            .set_theme(native_appearance(view.appearance.mode.value));
        let _ = owner_window
            .app_handle()
            .emit(APPLICATION_SETTINGS_CHANGED_EVENT, &view);
    }
    Ok(RegistryReplacementResponse { changed, registry })
}

async fn pick_path<F>(pick: F) -> Result<Option<PathBuf>, String>
where
    F: FnOnce() -> Option<tauri_plugin_dialog::FilePath> + Send + 'static,
{
    let selected = tauri::async_runtime::spawn_blocking(pick)
        .await
        .map_err(|_| "portableSettingsPickerFailed".to_owned())?;
    selected
        .map(tauri_plugin_dialog::FilePath::into_path)
        .transpose()
        .map_err(|_| "portableSettingsPathInvalid".to_owned())
}

fn read_portable_settings_file(path: &Path) -> Result<Vec<u8>, String> {
    use rustix::fs::{FileType, Mode, OFlags};

    let descriptor = rustix::fs::open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|_| "portableSettingsReadFailed".to_owned())?;
    let metadata =
        rustix::fs::fstat(&descriptor).map_err(|_| "portableSettingsReadFailed".to_owned())?;
    if !FileType::from_raw_mode(metadata.st_mode).is_file() {
        return Err("portableSettingsNotRegularFile".to_owned());
    }
    let size =
        u64::try_from(metadata.st_size).map_err(|_| "portableSettingsReadFailed".to_owned())?;
    if size > PORTABLE_SETTINGS_MAX_BYTES {
        return Err("portableSettingsTooLarge".to_owned());
    }
    let mut file = File::from(descriptor);
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    Read::by_ref(&mut file)
        .take(PORTABLE_SETTINGS_MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "portableSettingsReadFailed".to_owned())?;
    if bytes.len() as u64 > PORTABLE_SETTINGS_MAX_BYTES {
        return Err("portableSettingsTooLarge".to_owned());
    }
    Ok(bytes)
}

fn write_portable_settings_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use rustix::fs::{Mode, OFlags};

    if bytes.len() as u64 > PORTABLE_SETTINGS_MAX_BYTES {
        return Err("portableSettingsTooLarge".to_owned());
    }
    let descriptor = rustix::fs::open(
        path,
        OFlags::WRONLY | OFlags::CREATE | OFlags::TRUNC | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )
    .map_err(|_| "portableSettingsWriteFailed".to_owned())?;
    rustix::fs::fchmod(&descriptor, Mode::RUSR | Mode::WUSR)
        .map_err(|_| "portableSettingsWriteFailed".to_owned())?;
    let mut file = File::from(descriptor);
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|_| "portableSettingsWriteFailed".to_owned())
}

fn project_runtime(runtime: &ApplicationRegistryRuntime) -> ConnectionRegistryRuntimeProjection {
    match runtime {
        ApplicationRegistryRuntime::Ready(authority) => {
            ConnectionRegistryRuntimeProjection::Ready {
                registry: authority.snapshot(),
            }
        }
        ApplicationRegistryRuntime::SecondProcessLock { .. } => {
            ConnectionRegistryRuntimeProjection::SecondProcessLock
        }
        ApplicationRegistryRuntime::UnsupportedVersion(settings) => {
            ConnectionRegistryRuntimeProjection::UnsupportedVersion {
                schema_version: settings.schema_version(),
            }
        }
        ApplicationRegistryRuntime::RecoveryRequired { settings, .. } => {
            ConnectionRegistryRuntimeProjection::RecoveryRequired {
                document_revision: settings.snapshot().document_revision(),
            }
        }
        ApplicationRegistryRuntime::Damaged { .. } => ConnectionRegistryRuntimeProjection::Damaged,
        ApplicationRegistryRuntime::Unavailable => ConnectionRegistryRuntimeProjection::Unavailable,
    }
}

fn native_appearance(mode: AppearanceMode) -> Option<tauri::Theme> {
    match mode {
        AppearanceMode::System => None,
        AppearanceMode::Light => Some(tauri::Theme::Light),
        AppearanceMode::Dark => Some(tauri::Theme::Dark),
    }
}

fn emit_connection_registry_changed<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    document_revision: u64,
) {
    #[derive(Clone, Copy, Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Change {
        document_revision: u64,
    }
    let _ = owner_window.app_handle().emit(
        CONNECTION_REGISTRY_CHANGED_EVENT,
        Change { document_revision },
    );
}

fn ready_authority(
    runtime: &mut ApplicationRegistryRuntime,
) -> Result<&mut ConnectionAuthority, String> {
    match runtime {
        ApplicationRegistryRuntime::Ready(authority) => Ok(authority),
        _ => Err("Connection registry is unavailable".to_owned()),
    }
}

fn ready_authority_ref(
    runtime: &ApplicationRegistryRuntime,
) -> Result<&ConnectionAuthority, String> {
    match runtime {
        ApplicationRegistryRuntime::Ready(authority) => Ok(authority),
        _ => Err("Connection registry is unavailable".to_owned()),
    }
}

fn safe_settings_recovery_error(error: SettingsRecoveryError) -> String {
    match error {
        SettingsRecoveryError::PrimaryChanged => "settingsRecoveryPrimaryChanged".to_owned(),
        SettingsRecoveryError::CommitIndeterminate(_) => {
            "settingsRecoveryCommitIndeterminate".to_owned()
        }
        _ => "settingsRecoveryFailed".to_owned(),
    }
}

fn safe_registry_mutation_error(error: ConnectionAuthorityError) -> String {
    match error {
        ConnectionAuthorityError::NativeCredentialStore {
            operation: NativeCredentialStoreOperation::Stage,
            status: NativeCredentialStoreError::Locked,
        } => "vaultLocked".to_owned(),
        ConnectionAuthorityError::NativeCredentialStore {
            operation: NativeCredentialStoreOperation::Stage,
            status: NativeCredentialStoreError::Duplicate,
        } => "vaultBindingConflict".to_owned(),
        ConnectionAuthorityError::NativeCredentialStore {
            operation: NativeCredentialStoreOperation::Stage,
            status: NativeCredentialStoreError::Misconfigured,
        } => "vaultInvalidData".to_owned(),
        ConnectionAuthorityError::NativeCredentialStore {
            operation: NativeCredentialStoreOperation::Stage,
            status: NativeCredentialStoreError::Missing | NativeCredentialStoreError::Unavailable,
        } => "vaultUnavailable".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::InvalidInput,
        } => "vaultCredentialInvalid".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation { .. } => {
            "vaultSheetUnavailable".to_owned()
        }
        ConnectionAuthorityError::NativeCredentialCompensationFailed { .. } => {
            "vaultCompensationFailed".to_owned()
        }
        ConnectionAuthorityError::StaleDocumentRevision { .. } => {
            "staleSettingsDocumentRevision".to_owned()
        }
        ConnectionAuthorityError::StaleConnectionRevision { .. } => {
            "staleConnectionRevision".to_owned()
        }
        ConnectionAuthorityError::PortableSettings(
            prisena_core::application_settings::PortableSettingsError::TooLarge,
        ) => "portableSettingsTooLarge".to_owned(),
        ConnectionAuthorityError::PortableSettings(_) => "portableSettingsInvalid".to_owned(),
        ConnectionAuthorityError::IdentityGeneration(_) => {
            "settingsIdentityGenerationFailed".to_owned()
        }
        _ => "connectionMutationFailed".to_owned(),
    }
}

fn validate_request_id(request_id: &str) -> Result<(), String> {
    if request_id.is_empty()
        || request_id.len() > 128
        || !request_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
    {
        Err("invalid request ID".to_owned())
    } else {
        Ok(())
    }
}

impl ConnectionMutationRequest {
    fn requires_native_static_handoff(&self) -> bool {
        matches!(
            self,
            Self::CreateConnection {
                credential_source: CredentialSourceRequest::VaultStatic {},
                ..
            } | Self::ReplaceConnectionAccess {
                credential: CredentialChangeRequest::Replace {
                    source: CredentialSourceRequest::VaultStatic {},
                },
                ..
            }
        )
    }
}

impl From<PreferenceMutationRequest> for PreferenceMutation {
    fn from(request: PreferenceMutationRequest) -> Self {
        match request {
            PreferenceMutationRequest::SetParquetPlugin { value } => {
                Self::SetParquetPlugin { plugin_id: value }
            }
            PreferenceMutationRequest::SetAppearanceMode { value } => {
                Self::SetAppearanceMode { mode: value }
            }
            PreferenceMutationRequest::SetCodeTheme { value } => {
                Self::SetCodeTheme { theme: value }
            }
            PreferenceMutationRequest::SetMemoryLimitMib { value } => Self::SetQueryEngineSetting {
                setting: QueryEngineSetting::MemoryLimitMib(value),
            },
            PreferenceMutationRequest::SetDiskSpill { value } => Self::SetQueryEngineSetting {
                setting: QueryEngineSetting::DiskSpill(value),
            },
            PreferenceMutationRequest::SetTargetPartitions { value } => {
                Self::SetQueryEngineSetting {
                    setting: QueryEngineSetting::TargetPartitions(value),
                }
            }
            PreferenceMutationRequest::SetBatchSize { value } => Self::SetQueryEngineSetting {
                setting: QueryEngineSetting::BatchSize(value),
            },
            PreferenceMutationRequest::SetParquetPushdownFilters { value } => {
                Self::SetQueryEngineSetting {
                    setting: QueryEngineSetting::ParquetPushdownFilters(value),
                }
            }
            PreferenceMutationRequest::SetSessionRetainedMib { value } => {
                Self::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::SessionRetainedMib(value),
                }
            }
            PreferenceMutationRequest::SetProcessRetainedMib { value } => {
                Self::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::ProcessRetainedMib(value),
                }
            }
            PreferenceMutationRequest::SetProcessSessions { value } => Self::SetOpenBudgetSetting {
                setting: OpenBudgetSetting::ProcessSessions(value),
            },
            PreferenceMutationRequest::SetOpenDeadlineSeconds { value } => {
                Self::SetOpenBudgetSetting {
                    setting: OpenBudgetSetting::OpenDeadlineSeconds(value),
                }
            }
            PreferenceMutationRequest::SetEvidenceWindowRows { value } => {
                Self::SetEvidenceSetting {
                    setting: EvidenceSetting::WindowRows(value),
                }
            }
            PreferenceMutationRequest::SetWorkerOpenConcurrency { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::OpenConcurrency(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueryConcurrency { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueryConcurrency(value),
                }
            }
            PreferenceMutationRequest::SetWorkerGenerateConcurrency { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::GenerateConcurrency(value),
                }
            }
            PreferenceMutationRequest::SetWorkerLiveReadConcurrency { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::LiveReadConcurrency(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueuedJobs { value } => Self::SetWorkerJobSetting {
                setting: WorkerJobSetting::QueuedJobs(value),
            },
            PreferenceMutationRequest::SetWorkerQueuedJobsPerWindow { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueuedJobsPerWindow(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueuedParametersMib { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueuedParametersMib(value),
                }
            }
            PreferenceMutationRequest::SetWorkerControlTimeoutSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ControlTimeoutSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerTransferTimeoutSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::TransferTimeoutSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerCredentialWaitSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::CredentialWaitSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerCancelDrainSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::CancelDrainSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerQueryExecutionSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::QueryExecutionSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerGenerateExecutionSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::GenerateExecutionSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerResultRows { value } => Self::SetWorkerJobSetting {
                setting: WorkerJobSetting::ResultRows(value),
            },
            PreferenceMutationRequest::SetWorkerResultBatchSummaries { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ResultBatchSummaries(value),
                }
            }
            PreferenceMutationRequest::SetWorkerResultCellCharacters { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ResultCellCharacters(value),
                }
            }
            PreferenceMutationRequest::SetWorkerResultPayloadMib { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::ResultPayloadMib(value),
                }
            }
            PreferenceMutationRequest::SetWorkerUnclaimedResultSeconds { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::UnclaimedResultSeconds(value),
                }
            }
            PreferenceMutationRequest::SetWorkerUnclaimedResults { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::UnclaimedResults(value),
                }
            }
            PreferenceMutationRequest::SetWorkerUnclaimedResultMib { value } => {
                Self::SetWorkerJobSetting {
                    setting: WorkerJobSetting::UnclaimedResultMib(value),
                }
            }
            PreferenceMutationRequest::ResetDomain { domain } => {
                Self::ResetSettingsDomain { domain }
            }
        }
    }
}

impl From<CredentialSourceRequest> for CredentialSourceIntent {
    fn from(source: CredentialSourceRequest) -> Self {
        match source {
            CredentialSourceRequest::VaultStatic {} => Self::VaultStatic,
            CredentialSourceRequest::Anonymous {} => Self::Anonymous,
        }
    }
}

impl From<CredentialChangeRequest> for CredentialChangeIntent {
    fn from(change: CredentialChangeRequest) -> Self {
        match change {
            CredentialChangeRequest::KeepCurrent {} => Self::KeepCurrent,
            CredentialChangeRequest::Replace { source } => Self::Replace(source.into()),
        }
    }
}

impl From<ConnectionMutationRequest> for ConnectionChangeIntent {
    fn from(request: ConnectionMutationRequest) -> Self {
        match request {
            ConnectionMutationRequest::CreateConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                endpoint,
                addressing,
                transport,
                credential_source,
            } => Self::CreateConnection {
                expected_document_revision,
                display_name,
                presentation_order,
                endpoint,
                addressing,
                transport,
                credential_source: credential_source.into(),
            },
            ConnectionMutationRequest::UpdateConnectionPresentation {
                expected_document_revision,
                connection_id,
                display_name,
                presentation_order,
            } => Self::UpdateConnectionPresentation {
                expected_document_revision,
                connection_id,
                display_name,
                presentation_order,
            },
            ConnectionMutationRequest::ReplaceConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                endpoint,
                addressing,
                transport,
                credential,
            } => Self::ReplaceConnectionAccess {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
                endpoint,
                addressing,
                transport,
                credential: credential.into(),
            },
            ConnectionMutationRequest::DeleteConnection {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
            } => Self::DeleteConnection {
                expected_document_revision,
                connection_id,
                expected_connection_revision,
            },
            ConnectionMutationRequest::CreateMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            } => Self::CreateMountedRoot {
                expected_document_revision,
                connection_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            },
            ConnectionMutationRequest::UpdateMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            } => Self::UpdateMountedRoot {
                expected_document_revision,
                mount_id,
                display_name,
                bucket,
                prefix,
                region_binding,
            },
            ConnectionMutationRequest::ForgetMountedRoot {
                expected_document_revision,
                mount_id,
            } => Self::ForgetMountedRoot {
                expected_document_revision,
                mount_id,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_engine_inventory_is_not_reported_as_empty_engine_evidence() {
        assert_eq!(
            tauri::async_runtime::block_on(read_engine_options()),
            Err("engine-option-inventory-unavailable".to_owned())
        );
    }

    #[test]
    fn second_process_keeps_local_open_selection_and_policy_available() {
        let directory = tempfile::tempdir().expect("isolated settings directory");
        let mut owner = match NativeSettings::open(directory.path()).expect("first owner") {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("first owner must acquire the settings lock"),
        };
        owner
            .apply(
                0,
                prisena_core::application_settings::SettingsMutation::SetParquetPlugin {
                    plugin_id: Some("parquet-second".to_owned()),
                },
            )
            .expect("commit the selected plugin");
        let state = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::SecondProcessLock {
                directory: directory.path().to_path_buf(),
            })),
        };
        let plugin = tauri::async_runtime::block_on(state.plugin_default("parquet"));
        let policy = tauri::async_runtime::block_on(state.frozen_worker_job_policy());
        assert_eq!(plugin, Ok(Some("parquet-second".to_owned())));
        assert_eq!(
            tauri::async_runtime::block_on(state.plugin_default("csvProbe")),
            Ok(None)
        );
        assert!(policy.is_ok(), "local Open needs a Job policy: {policy:?}");
        let (revision, _) = tauri::async_runtime::block_on(state.worker_job_policy())
            .expect("local Job policy follows the committed settings revision");
        assert_eq!(revision, 1);
        assert!(tauri::async_runtime::block_on(state.frozen_query_configuration()).is_ok());
    }

    #[test]
    fn second_process_exposes_only_the_local_plugin_default() {
        let directory = tempfile::tempdir().expect("isolated settings directory");
        let mut owner = match NativeSettings::open(directory.path()).expect("first owner") {
            SettingsStartup::FirstRun(settings) => settings,
            _ => panic!("first owner must acquire the settings lock"),
        };
        owner
            .apply(
                0,
                prisena_core::application_settings::SettingsMutation::SetParquetPlugin {
                    plugin_id: Some("parquet-second".to_owned()),
                },
            )
            .expect("commit the selected plugin");
        let second = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::SecondProcessLock {
                directory: directory.path().to_path_buf(),
            })),
        };
        assert!(tauri::async_runtime::block_on(second.application_settings_view()).is_err());
        let view = tauri::async_runtime::block_on(second.local_plugin_default_view())
            .expect("second process can read its local plugin selection");
        assert_eq!(view.document_revision, 1);
        assert_eq!(view.plugin_id, "parquet-second");
    }

    #[test]
    fn renderer_mutations_are_closed_and_never_accept_secret_fields() {
        let value = serde_json::json!({
            "kind": "createConnection",
            "expectedDocumentRevision": 0,
            "displayName": "Local S3",
            "presentationOrder": 0,
            "endpoint": { "kind": "awsRegional", "region": "us-east-1" },
            "addressing": "virtualHosted",
            "transport": "tlsRequired",
            "credentialSource": { "kind": "anonymous" },
            "secretAccessKey": "must-not-enter-the-webview"
        });
        assert!(serde_json::from_value::<ConnectionMutationRequest>(value).is_err());

        let worker = serde_json::from_value::<PreferenceMutationRequest>(serde_json::json!({
            "kind": "setWorkerQueuedJobs",
            "value": 128
        }))
        .unwrap();
        assert!(matches!(
            PreferenceMutation::from(worker),
            PreferenceMutation::SetWorkerJobSetting {
                setting: WorkerJobSetting::QueuedJobs(Some(128))
            }
        ));
        assert!(
            serde_json::from_value::<PreferenceMutationRequest>(serde_json::json!({
                "kind": "setWorkerQueuedJobs",
                "value": 128,
                "unknown": true
            }))
            .is_err()
        );
    }
}
