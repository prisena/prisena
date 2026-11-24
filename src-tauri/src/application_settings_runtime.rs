//! Native owner of the preferences and resource limits for local Workbench work.

use prisena_core::application_preferences::{
    AppearanceMode, ApplicationSettingsView, EffectiveEvidence, EffectiveOpenBudget,
    EffectiveQueryEngine, PluginDefaultCandidate, PluginDefaultsSection,
};
use prisena_core::application_settings::{
    NativeSettings, SettingsApplyError, SettingsSnapshot, SettingsStartup,
};
use prisena_core::host_api::{EngineOptionView, LocalPluginDefaultView, PreferenceMutationRequest};
use prisena_format_plugin_host::FrozenHostJobPolicy;
use prisena_format_plugin_host::contract::WorkerOpenReadPolicyV1;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{App, AppHandle, Emitter, Manager, Runtime, State, WebviewWindow};
use tokio::sync::Mutex;

#[cfg(prisena_remote_sources)]
pub(crate) mod connections;

const APPLICATION_SETTINGS_CHANGED_EVENT: &str = "prisena://application-settings/changed";

#[derive(Clone)]
pub(crate) struct ApplicationSettingsState {
    directory: Option<PathBuf>,
    pub(crate) startup: Arc<Mutex<Option<SettingsStartup>>>,
    #[cfg(prisena_remote_sources)]
    pub(crate) hdfs_checks: connections::hdfs::Checks,
}

fn settings_unavailable() -> String {
    "localSettingsUnavailable".to_owned()
}

pub(crate) fn ready_settings(
    startup: &mut Option<SettingsStartup>,
) -> Result<&mut NativeSettings, String> {
    match startup {
        Some(SettingsStartup::Ready(settings) | SettingsStartup::FirstRun(settings)) => {
            Ok(settings)
        }
        _ => Err(settings_unavailable()),
    }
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

impl LocalExecutionSettings {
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

#[cfg(prisena_remote_sources)]
pub(crate) fn vault_settings_owned(startup: Option<&SettingsStartup>) -> bool {
    matches!(
        startup,
        Some(
            SettingsStartup::Ready(_)
                | SettingsStartup::FirstRun(_)
                | SettingsStartup::RecoveryRequired(_),
        )
    )
}

#[cfg(all(test, prisena_remote_sources))]
#[test]
fn vault_admission_uses_the_existing_settings_owner() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let first = NativeSettings::open(path).unwrap();
    assert!(vault_settings_owned(Some(&first)));
    let second = NativeSettings::open(path).unwrap();
    assert!(matches!(second, SettingsStartup::SecondProcessLock));
    assert!(!vault_settings_owned(Some(&second)));
    drop(first);

    std::fs::write(path.join("application-settings.json"), b"invalid").unwrap();
    let damaged = NativeSettings::open(path).unwrap();
    assert!(matches!(damaged, SettingsStartup::Damaged(_)));
    assert!(!vault_settings_owned(Some(&damaged)));
}

pub(crate) fn install_application_settings<R: Runtime>(app: &mut App<R>) -> Result<(), String> {
    let directory = app.path().app_config_dir().ok();
    let mut startup = directory
        .as_ref()
        .and_then(|path| NativeSettings::open(path).ok());
    #[cfg(prisena_remote_sources)]
    if let Ok(settings) = ready_settings(&mut startup) {
        app.state::<crate::SelectedHostState>()
            .attach_remote_settings_fence(settings);
    }
    #[cfg(target_os = "macos")]
    {
        let high_refresh_rate = ready_settings(&mut startup).is_ok_and(|settings| {
            settings
                .snapshot()
                .application_settings_view(&[])
                .appearance
                .high_refresh_rate
                .value
        });
        crate::webview_frame_policy::initialize(app.handle(), high_refresh_rate);
    }
    let state = ApplicationSettingsState {
        directory,
        startup: Arc::new(Mutex::new(startup)),
        #[cfg(prisena_remote_sources)]
        hdfs_checks: connections::hdfs::Checks::default(),
    };
    #[cfg(prisena_remote_sources)]
    {
        let host = app.state::<crate::SelectedHostState>();
        let vault = crate::credential_vault::CredentialVaultState::new(
            state.directory.as_deref(),
            Arc::clone(&state.startup),
            host.inner().clone(),
        );
        host.process()
            .install_hdfs_keytab_source(vault.hdfs_keytab_source())
            .map_err(|_| "vaultUnavailable".to_owned())?;
        host.process()
            .install_s3_credential_source(vault.s3_credential_source())
            .map_err(|_| "vaultUnavailable".to_owned())?;
        tauri::async_runtime::block_on(vault.initialize_storage_lock())?;
        app.manage(vault.sftp_authority(app.handle().clone()));
        app.manage(vault.ftps_authority(app.handle().clone()));
        app.manage(vault);
    }
    app.manage(state.clone());
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        if let Ok(mut view) = state.application_settings_view(&[]).await {
            handle.set_theme(native_appearance(view.appearance.mode.value));
            apply_native_frame_policy(&handle, &mut view).await;
        }
    });
    Ok(())
}

impl ApplicationSettingsState {
    async fn local_execution_settings(&self) -> Result<LocalExecutionSettings, String> {
        {
            let mut startup = self.startup.lock().await;
            if let Ok(settings) = ready_settings(&mut startup) {
                return Ok(LocalExecutionSettings::from_snapshot(settings.snapshot()));
            }
            if !matches!(*startup, Some(SettingsStartup::SecondProcessLock)) {
                return Err(settings_unavailable());
            }
        }
        let directory = self.directory.clone().ok_or_else(settings_unavailable)?;
        let snapshot = read_secondary_settings_snapshot(directory).await?;
        Ok(LocalExecutionSettings::from_snapshot(&snapshot))
    }

    /// Explicit data-free settings projection under the existing coherent authority lock.
    pub(crate) async fn performance_settings(
        &self,
    ) -> Result<prisena_core::performance_capture::PerformanceSettingsV1, String> {
        let local = self.local_execution_settings().await?;
        Ok(prisena_core::performance_capture::PerformanceSettingsV1 {
            query_memory_limit_mib: local.query_engine.memory_limit_mib,
            query_disk_spill: local.query_engine.disk_spill,
            query_target_partitions: local.query_engine.target_partitions,
            query_executor_threads: local.query_engine.executor_threads,
            query_batch_size: local.query_engine.batch_size,
            session_retained_mib: local.open.session_retained_mib,
            process_retained_mib: local.open.process_retained_mib,
            process_sessions: local.open.process_sessions,
            open_deadline_seconds: local.open.open_deadline_seconds,
            evidence_window_rows: local.evidence.window_rows,
            open_concurrency: local.worker_jobs.open_concurrency,
            query_concurrency: local.worker_jobs.query_concurrency,
            query_memory_mib: local.worker_jobs.query_memory_mib,
            query_execution_units: local.worker_jobs.query_execution_units,
            generate_concurrency: local.worker_jobs.generate_concurrency,
            live_read_concurrency: local.worker_jobs.live_read_concurrency,
            queued_jobs: local.worker_jobs.queued_jobs,
            queued_jobs_per_window: local.worker_jobs.queued_jobs_per_window,
            queued_parameters_mib: local.worker_jobs.queued_parameters_mib,
            control_timeout_seconds: local.worker_jobs.control_timeout_seconds,
            transfer_timeout_seconds: local.worker_jobs.transfer_timeout_seconds,
            credential_wait_seconds: local.worker_jobs.credential_wait_seconds,
            cancel_drain_seconds: local.worker_jobs.cancel_drain_seconds,
            query_execution_seconds: local.worker_jobs.query_execution_seconds,
            generate_execution_seconds: local.worker_jobs.generate_execution_seconds,
            result_rows: local.worker_jobs.result_rows,
            result_batch_summaries: local.worker_jobs.result_batch_summaries,
            result_cell_characters: local.worker_jobs.result_cell_characters,
            result_payload_mib: local.worker_jobs.result_payload_mib,
            unclaimed_result_seconds: local.worker_jobs.unclaimed_result_seconds,
            unclaimed_results: local.worker_jobs.unclaimed_results,
            unclaimed_result_mib: local.worker_jobs.unclaimed_result_mib,
        })
    }

    /// The whole-plugin choices the settings document stores, which new
    /// independent work resolves against the described plugins.
    pub(crate) async fn plugin_defaults(&self) -> Result<PluginDefaultsSection, String> {
        Ok(self.local_execution_settings().await?.plugin_defaults)
    }

    /// Every described format's effective whole-plugin default, readable
    /// from a second application process too.
    pub(crate) async fn local_plugin_default_view(
        &self,
        plugins: &[PluginDefaultCandidate],
    ) -> Result<LocalPluginDefaultView, String> {
        let local = self.local_execution_settings().await?;
        Ok(LocalPluginDefaultView {
            document_revision: local.document_revision,
            plugin_defaults: local.plugin_defaults.effective_by_format(plugins),
        })
    }

    pub(crate) async fn application_settings_view(
        &self,
        plugins: &[PluginDefaultCandidate],
    ) -> Result<ApplicationSettingsView, String> {
        let mut startup = self.startup.lock().await;
        Ok(ready_settings(&mut startup)?
            .snapshot()
            .application_settings_view(plugins))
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
        let query = local.query_engine.clone();
        Ok((query, local.frozen_job_policy()?))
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

/// The settings view every Window receives: plugin defaults projected for the
/// described `plugins`, and the Worker Job policy's application state.
async fn projected_application_settings<R: Runtime>(
    app: &AppHandle<R>,
    state: &ApplicationSettingsState,
    host: &crate::SelectedHostState,
    plugins: &[PluginDefaultCandidate],
) -> Result<ApplicationSettingsView, String> {
    let mut view = state.application_settings_view(plugins).await?;
    view.worker_jobs.application = host.worker_job_application_projection();
    view.worker_jobs.query_resources = host.worker_query_resources_projection();
    apply_native_frame_policy(app, &mut view).await;
    Ok(view)
}

/// Check the frozen startup policy on read/retry, mutation and replacement.
/// A different saved value is pending the next launch. This exact view receives
/// a sequenced reading; it never changes the active process policy.
async fn apply_native_frame_policy<R: Runtime>(
    app: &AppHandle<R>,
    view: &mut ApplicationSettingsView,
) {
    #[cfg(target_os = "macos")]
    {
        let (application, sequence) = crate::webview_frame_policy::check(
            app,
            view.document_revision,
            view.appearance.high_refresh_rate.value,
        )
        .await;
        view.appearance.high_refresh_rate_application = application;
        view.appearance.high_refresh_rate_application_sequence = sequence;
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        view.appearance.high_refresh_rate_application_sequence = 0;
        view.appearance.high_refresh_rate_application =
            prisena_core::application_preferences::HighRefreshRateApplication::Unavailable;
    }
}

#[tauri::command]
pub(crate) async fn read_application_settings<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    format_plugins: State<'_, crate::format_plugin_runtime::FormatPluginRuntime>,
) -> Result<ApplicationSettingsView, String> {
    if let Ok((revision, settings)) = state.worker_job_policy().await {
        let _ = host.apply_worker_job_settings(revision, settings).await;
    }
    projected_application_settings(
        &app,
        &state,
        &host,
        &format_plugins.plugin_default_candidates(),
    )
    .await
}

#[tauri::command]
pub(crate) async fn read_local_plugin_default(
    state: State<'_, ApplicationSettingsState>,
    format_plugins: State<'_, crate::format_plugin_runtime::FormatPluginRuntime>,
) -> Result<LocalPluginDefaultView, String> {
    state
        .local_plugin_default_view(&format_plugins.plugin_default_candidates())
        .await
}

#[tauri::command]
pub(crate) async fn read_engine_options() -> Result<Vec<EngineOptionView>, String> {
    // A complete, producer-qualified inventory has no Settings read path yet.
    // The engine-free Host must not present missing evidence as an empty inventory
    // or start a Query to manufacture it. Run-scoped observations stay on the Run.
    Err("engine-option-inventory-unavailable".to_owned())
}

#[tauri::command]
pub(crate) async fn apply_application_settings_mutation<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationSettingsState>,
    host: State<'_, crate::SelectedHostState>,
    format_plugins: State<'_, crate::format_plugin_runtime::FormatPluginRuntime>,
    expected_document_revision: u64,
    mutation: PreferenceMutationRequest,
) -> Result<ApplicationSettingsView, String> {
    let plugins = format_plugins.plugin_default_candidates();
    let mutation = match mutation {
        PreferenceMutationRequest::SetPluginDefault {
            format_id,
            value: Some(plugin_id),
        } => {
            format_plugins.validate_plugin_default(&format_id, &plugin_id)?;
            PreferenceMutationRequest::SetPluginDefault {
                format_id,
                value: Some(plugin_id),
            }
        }
        // Only a described plugin's declaration knows a switch's default.
        PreferenceMutationRequest::SetPluginQuerySetting { key, value } => {
            let value = format_plugins.plugin_query_setting(&key, value)?;
            PreferenceMutationRequest::SetPluginQuerySetting { key, value }
        }
        mutation => mutation,
    };
    let (committed_revision, worker_settings) = {
        let mut startup = state.startup.lock().await;
        let settings = ready_settings(&mut startup)?;
        settings
            .apply_preference_mutation(expected_document_revision, mutation.into(), &plugins)
            .map_err(|error| match error {
                SettingsApplyError::StaleDocumentRevision { .. } => {
                    "staleSettingsDocumentRevision".to_owned()
                }
                _ => "settingsMutationFailed".to_owned(),
            })?;
        let snapshot = settings.snapshot();
        (
            snapshot.document_revision(),
            snapshot.worker_jobs().effective(),
        )
    };
    let _ = host
        .apply_worker_job_settings(committed_revision, worker_settings)
        .await;
    let view =
        projected_application_settings(owner_window.app_handle(), &state, &host, &plugins).await?;
    owner_window
        .app_handle()
        .set_theme(native_appearance(view.appearance.mode.value));
    let _ = owner_window
        .app_handle()
        .emit(APPLICATION_SETTINGS_CHANGED_EVENT, &view);
    #[cfg(prisena_remote_sources)]
    connections::emit_connection_registry_changed(
        owner_window.app_handle(),
        view.document_revision,
    );
    Ok(view)
}

fn native_appearance(mode: AppearanceMode) -> Option<tauri::Theme> {
    match mode {
        AppearanceMode::System => None,
        AppearanceMode::Light => Some(tauri::Theme::Light),
        AppearanceMode::Dark => Some(tauri::Theme::Dark),
    }
}
