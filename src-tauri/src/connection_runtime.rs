//! Format-neutral ownership of application settings and Connection metadata.
//!
//! Remote transports remain worker-cutover work, but the Selected Worker host
//! must still be the sole durable owner of non-secret settings, credential
//! bindings, revisions, and credential vault handoff. No format or engine type enters
//! this module.

use prisena_core::application_preferences::{
    AppearanceMode, ApplicationSettingsView, EffectiveEvidence, EffectiveOpenBudget,
    EffectiveQueryEngine, PluginDefaultCandidate, PluginDefaultsSection,
};
use prisena_core::application_settings::{
    DamagedSettings, NativeSettings, PORTABLE_SETTINGS_MAX_BYTES, RecoverableSettings,
    SettingsRecoveryError, SettingsSnapshot, SettingsStartup, UnsupportedSettings,
};
use prisena_core::connection_registry::hdfs_access::{
    HdfsAccessFailure, HdfsAcquisitionKind, HdfsKdcBudgetSnapshot, HdfsKdcRefusal,
};
use prisena_core::connection_registry::{
    ConnectionAuthority, ConnectionAuthorityError, ConnectionChangeIntent,
    ConnectionMutationOutcome, ConnectionRegistrySnapshot, NativeCredentialPresentationError,
    NativeCredentialStoreError, NativeCredentialStoreOperation,
};
use prisena_core::host_api::{
    ConnectionCheckReply, ConnectionCheckResponse, ConnectionMutationRequest,
    ConnectionRegistryChanged, ConnectionRegistryRuntimeProjection, ConnectionRevocationResponse,
    EngineOptionView, FtpsCertificateConfirmationOutcome, HdfsConnectionCheckFacts,
    HdfsConnectionCheckOutcome, HdfsConnectionCheckResponse, LocalPluginDefaultView,
    PortableSettingsExportResponse, PreferenceMutationRequest, RegistryReplacementResponse,
    SftpHostKeyConfirmationOutcome,
};
use prisena_format_plugin_host::FrozenHostJobPolicy;
use prisena_format_plugin_host::contract::WorkerOpenReadPolicyV1;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{App, AppHandle, Emitter, Manager, Runtime, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::Mutex;

#[cfg(target_os = "macos")]
use crate::macos_credential_sheet::native_static_credential_presenter;

const CONNECTION_REGISTRY_CHANGED_EVENT: &str = "prisena://connection-registry/changed";
const APPLICATION_SETTINGS_CHANGED_EVENT: &str = "prisena://application-settings/changed";

enum HdfsCheckRuntimeState {
    Dormant,
    Running(prisena_core::connection_registry::HdfsConnectionCheckRuntime),
    Failed(HdfsAccessFailure),
    Closed,
}

static HDFS_CHECK_RUNTIME: std::sync::Mutex<HdfsCheckRuntimeState> =
    std::sync::Mutex::new(HdfsCheckRuntimeState::Dormant);

/// Called on a blocking Host thread, serialized against terminal process exit.
fn hdfs_check_submitter()
-> Result<prisena_core::connection_registry::HdfsConnectionCheckSubmitter, HdfsAccessFailure> {
    with_hdfs_runtime(|runtime| runtime.submitter())
}

fn with_hdfs_runtime<T>(
    read: impl FnOnce(
        &prisena_core::connection_registry::HdfsConnectionCheckRuntime,
    ) -> Result<T, HdfsAccessFailure>,
) -> Result<T, HdfsAccessFailure> {
    let mut state = HDFS_CHECK_RUNTIME
        .lock()
        .map_err(|_| HdfsAccessFailure::TaskFailed)?;
    if matches!(*state, HdfsCheckRuntimeState::Dormant) {
        *state = match prisena_core::connection_registry::HdfsConnectionCheckRuntime::start() {
            Ok(runtime) => HdfsCheckRuntimeState::Running(runtime),
            Err(error) => HdfsCheckRuntimeState::Failed(error),
        };
    }
    match &*state {
        HdfsCheckRuntimeState::Running(runtime) => read(runtime),
        HdfsCheckRuntimeState::Failed(error) => Err(*error),
        _ => Err(HdfsAccessFailure::Canceled),
    }
}

/// Close admission, then actually stop/join the dedicated runtime thread. No
/// registry lock is held during vault drain. Never initializes a dormant driver.
pub(crate) fn shutdown_hdfs_checks() {
    let retired = match HDFS_CHECK_RUNTIME.lock() {
        Ok(mut state) => std::mem::replace(&mut *state, HdfsCheckRuntimeState::Closed),
        Err(poison) => std::mem::replace(&mut *poison.into_inner(), HdfsCheckRuntimeState::Closed),
    };
    drop(retired);
}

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
    #[cfg(target_os = "macos")]
    {
        // Freeze before spawning any async task or constructing the first
        // WebView. Recovery/import later in this process takes effect next launch.
        let startup_high_refresh_rate = match &runtime {
            ApplicationRegistryRuntime::Ready(authority) => {
                authority
                    .application_settings_view(&[])
                    .appearance
                    .high_refresh_rate
                    .value
            }
            _ => false,
        };
        crate::webview_frame_policy::initialize(app.handle(), startup_high_refresh_rate);
    }
    if let ApplicationRegistryRuntime::Ready(authority) = &runtime {
        install_sftp_observation_notifier(app.handle(), authority);
        install_ftps_observation_notifier(app.handle(), authority);
    }
    let state = ApplicationRegistryState {
        runtime: Arc::new(Mutex::new(runtime)),
    };
    app.manage(state.clone());
    app.manage(vault);
    let handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        // Only the appearance is read here, so no plugin is projected.
        if let Ok(mut view) = state.application_settings_view(&[]).await {
            handle.set_theme(native_appearance(view.appearance.mode.value));
            apply_native_frame_policy(&handle, &mut view).await;
        }
    });
}

/// Protocol admission is narrower than the Local/S3 browser selection and is
/// frozen for the process. It supplies no source, credentials or funding.
fn require_hdfs_browser_opt_in() -> Result<(), HdfsAccessFailure> {
    if prisena_core::workspace_browser::application::opt_in_enabled() {
        Ok(())
    } else {
        Err(HdfsAccessFailure::Authority)
    }
}

impl ApplicationRegistryState {
    pub(crate) fn activate_hdfs_browser_file(
        &self,
        request:prisena_core::connection_registry::hdfs_access::file_activation::HdfsFileActivationRequest,
    ) -> Result<
        prisena_core::connection_registry::hdfs_access::file_activation::HdfsFileActivationWait,
        HdfsAccessFailure,
    > {
        require_hdfs_browser_opt_in()?;
        let registry = self.clone();
        request.prepare(move |request| async move {
            let submitter = {
                let state = HDFS_CHECK_RUNTIME
                    .lock()
                    .map_err(|_| HdfsAccessFailure::TaskFailed)?;
                match &*state {
                    HdfsCheckRuntimeState::Running(runtime) => runtime.submitter()?,
                    _ => return Err(HdfsAccessFailure::Authority),
                }
            };
            let work = {
                let mut runtime = registry.runtime.lock().await;
                request.begin_native(
                    ready_authority(&mut runtime).map_err(|_| HdfsAccessFailure::Authority)?,
                )?
            };
            let completed = work.run(&submitter).await?;
            let runtime = registry.runtime.lock().await;
            completed
                .publish(ready_authority_ref(&runtime).map_err(|_| HdfsAccessFailure::Authority)?)
        })
    }
    pub(crate) fn hdfs_reader_runners(
        &self,
    ) -> Result<prisena_core::connection_registry::hdfs_access::HdfsReaderRunners, HdfsAccessFailure>
    {
        require_hdfs_browser_opt_in()?;
        let state = HDFS_CHECK_RUNTIME
            .lock()
            .map_err(|_| HdfsAccessFailure::TaskFailed)?;
        match &*state {
            HdfsCheckRuntimeState::Running(runtime) => runtime.reader_runners(),
            _ => Err(HdfsAccessFailure::Authority),
        }
    }
    /// The original action snapshot and paid scope are indivisible. A later
    /// native unlock may only validate this capture, never mint a replacement.
    pub(crate) async fn mounted_root_action(
        &self,
        mount_id: &str,
    ) -> Result<
        (
            prisena_core::connection_registry::MountedRootProjection,
            prisena_core::connection_registry::ConnectionProjection,
            Option<prisena_core::connection_registry::hdfs_access::HdfsMountedRootCapture>,
        ),
        String,
    > {
        let mut runtime = self.runtime.lock().await;
        let authority = ready_authority(&mut runtime)?;
        let snapshot = authority.snapshot();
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
        let capture = if matches!(
            &connection.access,
            prisena_core::application_settings::ConnectionAccessV1::Hdfs(_)
        ) {
            require_hdfs_browser_opt_in()
                .map_err(|_| "unsupportedConnectionProtocol".to_owned())?;
            Some(
                authority
                    .capture_hdfs_mounted_root(mount_id, &connection.connection_revision)
                    .map_err(|_| "hdfsRootCaptureUnavailable".to_owned())?,
            )
        } else {
            None
        };
        Ok((mounted, connection, capture))
    }

    pub(crate) async fn hdfs_mount_scope(
        &self,
        mount: &str,
        revision: &str,
        account: &prisena_core::hdfs_account::RootAccount,
    ) -> Result<prisena_core::connection_registry::hdfs_access::HdfsMountScope, HdfsAccessFailure>
    {
        require_hdfs_browser_opt_in()?;
        let mut runtime = self.runtime.lock().await;
        ready_authority(&mut runtime)
            .map_err(|_| HdfsAccessFailure::Authority)?
            .capture_hdfs_mount_scope(mount, revision, account)
    }
    pub(crate) async fn hdfs_browser_runtime(
        &self,
    ) -> Result<prisena_core::connection_registry::HdfsDiscoveryRuntime, HdfsAccessFailure> {
        require_hdfs_browser_opt_in()?;
        // The same bounded pre-operation queue pays this native startup wait.
        // Startup itself creates only the already-qualified process service.
        prisena_core::connection_registry::HdfsCheckUnlock::reserve(
            async {
                tauri::async_runtime::spawn_blocking(|| {
                    with_hdfs_runtime(|runtime| runtime.discovery_runtime())
                })
                .await
                .map_err(|_| HdfsAccessFailure::TaskFailed)?
            },
            0,
        )?
        .await
    }
    pub(crate) async fn hdfs_browser_budget(
        &self,
        connection: &str,
        revision: &str,
        binding: &str,
        account: &prisena_core::hdfs_account::RootAccount,
    ) -> Result<
        prisena_core::connection_registry::hdfs_access::HdfsDiscoveryBudget,
        HdfsAccessFailure,
    > {
        require_hdfs_browser_opt_in()?;
        let mut runtime = self.runtime.lock().await;
        ready_authority(&mut runtime)
            .map_err(|_| HdfsAccessFailure::Authority)?
            .hdfs_discovery_budget(connection, revision, binding, account)
    }
    pub(crate) fn begin_hdfs_browser_discovery(
        &self,
        request: prisena_core::connection_registry::hdfs_access::HdfsDiscoveryRequest,
    ) -> Result<prisena_core::connection_registry::hdfs_access::HdfsDiscoveryBegin, HdfsAccessFailure>
    {
        require_hdfs_browser_opt_in()?;
        let registry = self.clone();
        request.prepare(move |request| async move {
            require_hdfs_browser_opt_in()?;
            let mut runtime = registry.runtime.lock().await;
            request.begin_native(
                ready_authority(&mut runtime).map_err(|_| HdfsAccessFailure::Authority)?,
            )
        })
    }
    pub(crate) async fn hdfs_browser_preflight(
        &self,
        connection: &str,
        revision: &str,
    ) -> Result<HdfsKdcBudgetSnapshot, HdfsAccessFailure> {
        require_hdfs_browser_opt_in()?;
        let runtime = self.runtime.lock().await;
        ready_authority_ref(&runtime)
            .map_err(|_| HdfsAccessFailure::Authority)?
            .hdfs_kdc_budget(connection, revision, HdfsAcquisitionKind::ForegroundDirect)
    }
    #[cfg(test)]
    pub(crate) fn ready_for_test(authority: ConnectionAuthority) -> Self {
        Self {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::Ready(authority))),
        }
    }

    /// Synchronous delivery fence, called only from a blocking Host thread.
    /// Locking the vault changes availability, not this issued authority.
    pub(crate) fn captured_copy_binding_probe(
        &self,
    ) -> prisena_core::workspace_browser::application::OpenCopyBindingProbe {
        let registry = self.clone();
        Arc::new(move |retained_mount, retained_connection| {
            let runtime = registry.runtime.blocking_lock();
            let snapshot = ready_authority_ref(&runtime)
                .ok()
                .map(ConnectionAuthority::snapshot);
            prisena_core::workspace_browser::application::captured_copy_binding_status(
                snapshot.as_ref(),
                retained_mount,
                retained_connection,
            )
        })
    }

    /// Refuse an SFTP target unless the opt-in Storage Browser runs (WP10b).
    pub(crate) async fn refuse_sftp_without_browser(
        &self,
        target: SftpTarget<'_>,
    ) -> Result<(), String> {
        let enabled = prisena_core::workspace_browser::application::opt_in_enabled();
        if enabled {
            return Ok(());
        }
        let runtime = self.runtime.lock().await;
        let registry = ready_authority_ref(&runtime)?.snapshot();
        sftp_gate(enabled, target.is_sftp(&registry))
    }

    /// Refuse an FTPS target unless the opt-in Storage Browser runs (WP11b).
    pub(crate) async fn refuse_ftps_without_browser(
        &self,
        target: FtpsTarget<'_>,
    ) -> Result<(), String> {
        let enabled = prisena_core::workspace_browser::application::opt_in_enabled();
        if enabled {
            return Ok(());
        }
        let runtime = self.runtime.lock().await;
        let registry = ready_authority_ref(&runtime)?.snapshot();
        ftps_gate(enabled, target.is_ftps(&registry))
    }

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
            // SFTP (opt-in Browser only) is always vault-static (D6).
            let sftp = connection.access.sftp().is_some()
                && prisena_core::workspace_browser::application::opt_in_enabled();
            // So is FTPS (opt-in Browser only, D7).
            let ftps = connection.access.ftps().is_some()
                && prisena_core::workspace_browser::application::opt_in_enabled();
            if connection.access.s3().is_none() && !sftp && !ftps {
                return Err("unsupportedConnectionProtocol".to_owned());
            }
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
        let runtime = self.runtime.lock().await;
        Ok(ready_authority_ref(&runtime)?.application_settings_view(plugins))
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

    /// Coherent initialized settings on the native UI source stack: no async
    /// wait, file read, plugin-default clone or second policy snapshot.
    #[cfg(target_os = "macos")]
    pub(crate) fn native_frozen_worker_job_policy(
        &self,
    ) -> Result<FrozenHostJobPolicy, prisena_core::SelectedHostError> {
        let unavailable = || {
            prisena_core::SelectedHostError::new(
                prisena_core::SelectedHostErrorCode::InvalidState,
                "native-worker-policy",
            )
        };
        let runtime = self.runtime.try_lock().map_err(|_| unavailable())?;
        let ApplicationRegistryRuntime::Ready(authority) = &*runtime else {
            return Err(unavailable());
        };
        let open = authority.open_budget_settings();
        let evidence = authority.evidence_settings();
        FrozenHostJobPolicy::new_native(
            authority.native_worker_job_policy_revision(),
            authority.worker_job_settings(),
            WorkerOpenReadPolicyV1 {
                session_retained_mib: open.session_retained_mib,
                process_retained_mib: open.process_retained_mib,
                process_sessions: u64::from(open.process_sessions),
                open_deadline_seconds: open.open_deadline_seconds,
                evidence_window_rows: u64::from(evidence.window_rows),
            },
        )
        .map_err(|_| unavailable())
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

    /// Refuse foreign protocols before a vault prompt or any S3 operation.
    pub(crate) async fn require_s3_connection(
        &self,
        connection_id: &str,
        connection_revision: &str,
    ) -> Result<(), String> {
        let runtime = self.runtime.lock().await;
        let connection = ready_authority_ref(&runtime)?
            .snapshot()
            .connections
            .into_iter()
            .find(|connection| connection.connection_id == connection_id)
            .ok_or_else(|| "unknownConnection".to_owned())?;
        if connection.connection_revision != connection_revision {
            return Err("staleConnectionRevision".to_owned());
        }
        if connection.access.s3().is_none() {
            return Err("unsupportedConnectionProtocol".to_owned());
        }
        Ok(())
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

    /// The new Browser's first rebind acquisition also resolves outside the
    /// registry mutex; legacy callers keep their existing entry point.
    pub(crate) async fn acquire_browser_access_lease(
        &self,
        intent: prisena_core::connection_registry::AccessIntent,
    ) -> Result<prisena_core::connection_registry::AccessLease, ConnectionAuthorityError> {
        let resolution = {
            let mut runtime = self.runtime.lock().await;
            let authority = ready_authority(&mut runtime).map_err(|_| {
                ConnectionAuthorityError::CredentialResolutionUnavailable {
                    availability:
                        prisena_core::connection_registry::ConnectionAvailability::Unavailable,
                }
            })?;
            let source = authority.bind_session_source(intent)?;
            authority.begin_reacquire_session(source.session_reacquire_intent())?
        };
        resolution.resolve().await
    }

    /// Browser D2 follows the Job's original-Binding acquisition pattern. Only
    /// reservation holds the registry mutex; vault I/O never holds that lock.
    pub(crate) async fn reacquire_access_lease(
        &self,
        intent: prisena_core::connection_registry::SessionAccessIntent,
    ) -> Result<prisena_core::connection_registry::AccessLease, ConnectionAuthorityError> {
        let resolution = {
            let mut runtime = self.runtime.lock().await;
            let authority = ready_authority(&mut runtime).map_err(|_| {
                ConnectionAuthorityError::CredentialResolutionUnavailable {
                    availability:
                        prisena_core::connection_registry::ConnectionAvailability::Unavailable,
                }
            })?;
            authority.begin_reacquire_session(intent)?
        };
        resolution.resolve().await
    }

    /// One SFTP Browser operation's vault material for its exact original
    /// Binding (WP10b): reserved under, and read outside, the registry lock.
    /// It never opens an unlock sheet; a locked vault is a typed refusal.
    pub(crate) async fn acquire_sftp_material(
        &self,
        request: prisena_core::connection_registry::sftp_access::SftpBindingRequest,
    ) -> Result<
        prisena_core::connection_registry::sftp_access::SftpAcquiredMaterial,
        prisena_core::connection_registry::sftp_access::SftpAcquisitionError,
    > {
        use prisena_core::connection_registry::sftp_access::SftpAcquisitionError;
        if !prisena_core::workspace_browser::application::opt_in_enabled() {
            return Err(SftpAcquisitionError::CredentialUnavailable(
                prisena_core::connection_registry::ConnectionAvailability::Unavailable,
            ));
        }
        let resolution = {
            let runtime = self.runtime.lock().await;
            let authority = ready_authority_ref(&runtime).map_err(|_| {
                SftpAcquisitionError::CredentialUnavailable(
                    prisena_core::connection_registry::ConnectionAvailability::Unavailable,
                )
            })?;
            authority.begin_sftp_acquisition(&request)?
        };
        resolution.resolve().await
    }

    /// The process-wide native SFTP host-key observation store.
    pub(crate) async fn sftp_host_keys(
        &self,
    ) -> Option<Arc<prisena_core::sftp_host_key::SftpHostKeyObservations>> {
        let runtime = self.runtime.lock().await;
        ready_authority_ref(&runtime)
            .ok()
            .map(ConnectionAuthority::sftp_host_keys)
    }

    /// One FTPS Browser operation's vault password and pin for its exact
    /// original Binding (WP11b): reserved under, and read outside, the
    /// registry lock. It never opens an unlock sheet.
    pub(crate) async fn acquire_ftps_material(
        &self,
        request: prisena_core::connection_registry::ftps_access::FtpsBindingRequest,
    ) -> Result<
        prisena_core::connection_registry::ftps_access::FtpsAcquiredMaterial,
        prisena_core::connection_registry::ftps_access::FtpsAcquisitionError,
    > {
        use prisena_core::connection_registry::ftps_access::FtpsAcquisitionError;
        if !prisena_core::workspace_browser::application::opt_in_enabled() {
            return Err(FtpsAcquisitionError::CredentialUnavailable(
                prisena_core::connection_registry::ConnectionAvailability::Unavailable,
            ));
        }
        let resolution = {
            let runtime = self.runtime.lock().await;
            let authority = ready_authority_ref(&runtime).map_err(|_| {
                FtpsAcquisitionError::CredentialUnavailable(
                    prisena_core::connection_registry::ConnectionAvailability::Unavailable,
                )
            })?;
            authority.begin_ftps_acquisition(&request)?
        };
        resolution.resolve().await
    }

    /// First contact (no trusted certificate): the registry's Binding and
    /// trust checks without any vault read (WP11b review P2-6).
    pub(crate) async fn admit_ftps_first_contact(
        &self,
        request: prisena_core::connection_registry::ftps_access::FtpsBindingRequest,
    ) -> Result<(), prisena_core::connection_registry::ftps_access::FtpsAcquisitionError> {
        if !prisena_core::workspace_browser::application::opt_in_enabled() {
            return Err(
                prisena_core::connection_registry::ftps_access::FtpsAcquisitionError::CredentialUnavailable(
                    prisena_core::connection_registry::ConnectionAvailability::Unavailable,
                ),
            );
        }
        let runtime = self.runtime.lock().await;
        ready_authority_ref(&runtime)
            .map_err(|_| {
                prisena_core::connection_registry::ftps_access::FtpsAcquisitionError::CredentialUnavailable(
                    prisena_core::connection_registry::ConnectionAvailability::Unavailable,
                )
            })?
            .admit_ftps_first_contact(&request)
    }

    /// The process-wide native FTPS certificate observation store.
    pub(crate) async fn ftps_certificates(
        &self,
    ) -> Option<Arc<prisena_core::ftps_certificate::FtpsCertificateObservations>> {
        let runtime = self.runtime.lock().await;
        ready_authority_ref(&runtime)
            .ok()
            .map(ConnectionAuthority::ftps_certificates)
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

impl prisena_core::connection_registry::hdfs_access::reader_registry::ReaderRegistryAccess
    for ApplicationRegistryState
{
    fn reserve_reader(
        &self,
        request: prisena_core::connection_registry::hdfs_access::reader_registry::ReaderReservationRequest,
    ) -> Result<
        prisena_core::connection_registry::hdfs_access::reader_registry::ReaderReservationWait,
        HdfsAccessFailure,
    > {
        require_hdfs_browser_opt_in()?;
        let registry = self.clone();
        request.prepare(move |request| async move {
            require_hdfs_browser_opt_in()?;
            let mut runtime = registry.runtime.lock().await;
            request.begin_native(
                ready_authority(&mut runtime).map_err(|_| HdfsAccessFailure::Authority)?,
            )
        })
    }
    fn prepare_reader(
        &self,
        request: prisena_core::connection_registry::hdfs_access::reader_registry::ReaderPreparationRequest,
    ) -> Result<
        prisena_core::connection_registry::hdfs_access::reader_registry::ReaderPreparationWait,
        HdfsAccessFailure,
    > {
        require_hdfs_browser_opt_in()?;
        let registry = self.clone();
        request.prepare(move |request| async move {
            require_hdfs_browser_opt_in()?;
            let submitter = {
                let state = HDFS_CHECK_RUNTIME
                    .lock()
                    .map_err(|_| HdfsAccessFailure::TaskFailed)?;
                match &*state {
                    HdfsCheckRuntimeState::Running(runtime) => runtime.submitter()?,
                    _ => return Err(HdfsAccessFailure::Authority),
                }
            };
            let completed = request.run_native(&submitter).await?;
            let runtime = registry.runtime.lock().await;
            completed
                .publish(ready_authority_ref(&runtime).map_err(|_| HdfsAccessFailure::Authority)?)
        })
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

/// The settings view every Window receives: plugin defaults projected for the
/// described `plugins`, and the Worker Job policy's application state.
async fn projected_application_settings<R: Runtime>(
    app: &AppHandle<R>,
    state: &ApplicationRegistryState,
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

/// The plugins whole-plugin defaults are chosen among, from the Window's app.
fn described_plugins<R: Runtime>(window: &WebviewWindow<R>) -> Vec<PluginDefaultCandidate> {
    window
        .try_state::<crate::format_plugin_runtime::FormatPluginRuntime>()
        .map(|runtime| runtime.plugin_default_candidates())
        .unwrap_or_default()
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
    install_sftp_observation_notifier(owner_window.app_handle(), &authority);
    install_ftps_observation_notifier(owner_window.app_handle(), &authority);
    let registry = authority.snapshot();
    *state.runtime.lock().await = ApplicationRegistryRuntime::Ready(authority);
    let (revision, worker_settings) = state.worker_job_policy().await?;
    let _ = host
        .apply_worker_job_settings(revision, worker_settings)
        .await;
    let view = projected_application_settings(
        owner_window.app_handle(),
        &state,
        &host,
        &described_plugins(&owner_window),
    )
    .await?;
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
pub(crate) async fn read_application_settings<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, ApplicationRegistryState>,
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
    state: State<'_, ApplicationRegistryState>,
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
    state: State<'_, ApplicationRegistryState>,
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
        let mut runtime = state.runtime.lock().await;
        let authority = ready_authority(&mut runtime)?;
        let view = authority
            .apply_preference_mutation(expected_document_revision, mutation.into(), &plugins)
            .map_err(safe_registry_mutation_error)?;
        (view.document_revision, authority.worker_job_settings())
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
    Ok(view)
}

#[tauri::command]
pub(crate) async fn apply_connection_mutation<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
    mutation: ConnectionMutationRequest,
) -> Result<ConnectionMutationOutcome, String> {
    // Only the opt-in Storage Browser creates, edits, renames or removes an
    // SFTP Connection or Mount (WP10b).
    state
        .refuse_sftp_without_browser(SftpTarget::Mutation(&mutation))
        .await?;
    // And an FTPS Connection or Mount (WP11b).
    state
        .refuse_ftps_without_browser(FtpsTarget::Mutation(&mutation))
        .await?;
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
        let hdfs_client = prepared
            .as_ref()
            .and_then(|value| value.hdfs_client_principal())
            .map(str::to_owned);
        let sftp_prompt = prepared
            .as_ref()
            .and_then(|value| value.sftp_prompt())
            .cloned();
        let ftps_prompt = prepared
            .as_ref()
            .and_then(|value| value.ftps_prompt())
            .cloned();
        let native_presenter = match (hdfs_client, sftp_prompt, ftps_prompt) {
            (Some(client), _, _) => crate::macos_hdfs_keytab_picker::native_hdfs_keytab_presenter(
                owner_window.clone(),
                client,
            ),
            // The validated endpoint, user and method; never renderer input.
            (None, Some(prompt), _) => {
                crate::macos_sftp_credential_sheet::native_sftp_credential_presenter(
                    owner_window.clone(),
                    prompt,
                )
            }
            // The validated endpoint, TLS mode and user; never renderer input.
            (None, None, Some(prompt)) => {
                crate::macos_ftps_credential_sheet::native_ftps_credential_presenter(
                    owner_window.clone(),
                    prompt,
                )
            }
            (None, None, None) => native_static_credential_presenter(owner_window.clone()),
        };
        let outcome = native_presenter.present().await.map_err(|status| {
            safe_registry_mutation_error(ConnectionAuthorityError::NativeCredentialPresentation {
                status,
            })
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
    let capture_host = host.inner().clone();
    tauri::async_runtime::spawn_blocking(move || capture_host.reconcile_open_copies())
        .await
        .map_err(|_| "connectionRegistryUnavailable".to_owned())?;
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
        let view = projected_application_settings(
            owner_window.app_handle(),
            &state,
            &host,
            &described_plugins(&owner_window),
        )
        .await?;
        let _ = owner_window
            .app_handle()
            .emit(APPLICATION_SETTINGS_CHANGED_EVENT, &view);
    }
    Ok(outcome)
}

/// Trust the server key of one native SFTP host-key observation (WP10b; D6).
/// The WebView names only the opaque reference; the native sheet shows the
/// frozen facts, and the commit rechecks the Connection, Revision, endpoint
/// and trust epoch. The new trust epoch rebinds Browser Roots (D4).
#[tauri::command]
pub(crate) async fn confirm_sftp_host_key<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
    expected_document_revision: u64,
    connection_id: String,
    observation_id: String,
) -> Result<SftpHostKeyConfirmationOutcome, String> {
    sftp_gate(
        prisena_core::workspace_browser::application::opt_in_enabled(),
        true,
    )?;
    let prepared = {
        let runtime = state.runtime.lock().await;
        ready_authority_ref(&runtime)?
            .prepare_sftp_host_key_confirmation(
                expected_document_revision,
                &connection_id,
                &observation_id,
            )
            .map_err(safe_registry_mutation_error)?
    };
    // The sheet runs without the registry lock.
    #[cfg(target_os = "macos")]
    let confirmed =
        crate::macos_sftp_host_key_sheet::confirm_host_key(&owner_window, prepared.facts().clone())
            .await
            .map_err(str::to_owned)?;
    #[cfg(not(target_os = "macos"))]
    let confirmed = {
        let _ = &prepared;
        return Err("sftpHostKeySheetUnavailable".to_owned());
    };
    if !confirmed {
        return Ok(SftpHostKeyConfirmationOutcome::Canceled);
    }
    let outcome = {
        let mut runtime = state.runtime.lock().await;
        ready_authority(&mut runtime)?
            .apply_sftp_host_key_confirmation(prepared)
            .map_err(safe_registry_mutation_error)?
    };
    let ConnectionMutationOutcome::Applied(receipt) = outcome else {
        return Err("connectionMutationFailed".to_owned());
    };
    publish_registry_change(&owner_window, &state, &host).await?;
    Ok(SftpHostKeyConfirmationOutcome::Confirmed(receipt))
}

/// Dismiss one SFTP host-key observation without trusting it. Nothing is
/// trusted or persisted; the Connection's Roots rebind, so the next gesture
/// connects again and is checked against the same (or no) trusted key.
#[tauri::command]
pub(crate) async fn clear_sftp_host_key_observation(
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
    connection_id: String,
    observation_id: String,
) -> Result<(), String> {
    sftp_gate(
        prisena_core::workspace_browser::application::opt_in_enabled(),
        true,
    )?;
    {
        let mut runtime = state.runtime.lock().await;
        ready_authority(&mut runtime)?
            .clear_sftp_host_key_observation(&connection_id, &observation_id)
            .map_err(safe_registry_mutation_error)?;
    }
    // The store's own change hint already asked every Window to reread.
    host.browser_connection_trust_cleared(&connection_id);
    Ok(())
}

/// Trust the end-entity certificate of one native FTPS observation (WP11b;
/// D7). The WebView names only the opaque reference; the native sheet shows
/// the frozen facts, and the commit rechecks the Connection, Revision,
/// endpoint and trust epoch. The new trust epoch rebinds Browser Roots (D4).
#[tauri::command]
pub(crate) async fn confirm_ftps_certificate<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
    expected_document_revision: u64,
    connection_id: String,
    observation_id: String,
) -> Result<FtpsCertificateConfirmationOutcome, String> {
    ftps_gate(
        prisena_core::workspace_browser::application::opt_in_enabled(),
        true,
    )?;
    let prepared = {
        let runtime = state.runtime.lock().await;
        ready_authority_ref(&runtime)?
            .prepare_ftps_certificate_confirmation(
                expected_document_revision,
                &connection_id,
                &observation_id,
            )
            .map_err(safe_registry_mutation_error)?
    };
    // The sheet runs without the registry lock.
    #[cfg(target_os = "macos")]
    let confirmed = crate::macos_ftps_certificate_sheet::confirm_certificate(
        &owner_window,
        prepared.facts().clone(),
    )
    .await
    .map_err(str::to_owned)?;
    #[cfg(not(target_os = "macos"))]
    let confirmed = {
        let _ = &prepared;
        return Err("ftpsCertificateSheetUnavailable".to_owned());
    };
    if !confirmed {
        return Ok(FtpsCertificateConfirmationOutcome::Canceled);
    }
    let outcome = {
        let mut runtime = state.runtime.lock().await;
        ready_authority(&mut runtime)?
            .apply_ftps_certificate_confirmation(prepared)
            .map_err(safe_registry_mutation_error)?
    };
    let ConnectionMutationOutcome::Applied(receipt) = outcome else {
        return Err("connectionMutationFailed".to_owned());
    };
    publish_registry_change(&owner_window, &state, &host).await?;
    Ok(FtpsCertificateConfirmationOutcome::Confirmed(receipt))
}

/// Dismiss one FTPS certificate observation without trusting it. Nothing is
/// trusted or persisted; the Connection's Roots rebind, so the next gesture
/// connects again and is checked against the same (or no) trusted pin.
#[tauri::command]
pub(crate) async fn clear_ftps_certificate_observation(
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
    connection_id: String,
    observation_id: String,
) -> Result<(), String> {
    ftps_gate(
        prisena_core::workspace_browser::application::opt_in_enabled(),
        true,
    )?;
    {
        let mut runtime = state.runtime.lock().await;
        ready_authority(&mut runtime)?
            .clear_ftps_certificate_observation(&connection_id, &observation_id)
            .map_err(safe_registry_mutation_error)?;
    }
    // The store's own change hint already asked every Window to reread.
    host.browser_connection_trust_cleared(&connection_id);
    Ok(())
}

/// The registry document changed outside `apply_connection_mutation`.
async fn publish_registry_change<R: Runtime>(
    owner_window: &WebviewWindow<R>,
    state: &ApplicationRegistryState,
    host: &crate::SelectedHostState,
) -> Result<(), String> {
    let (policy_revision, worker_settings) = state.worker_job_policy().await?;
    emit_connection_registry_changed(owner_window, policy_revision);
    let _ = host
        .apply_worker_job_settings(policy_revision, worker_settings)
        .await;
    let view = projected_application_settings(
        owner_window.app_handle(),
        state,
        host,
        &described_plugins(owner_window),
    )
    .await?;
    let _ = owner_window
        .app_handle()
        .emit(APPLICATION_SETTINGS_CHANGED_EVENT, &view);
    Ok(())
}

/// The SFTP host-key store's change hint (a key exchange observed, an
/// observation confirmed or cleared, a throttled later match). The event
/// carries no document revision (0); every Window rereads. Tauri runs Rust
/// `listen` handlers synchronously inside `emit` (host.rs's registry
/// listener briefly locks the windows map), so the emit itself is moved onto
/// the async runtime: the Driver's operation task and a caller holding the
/// registry lock only spawn.
fn install_sftp_observation_notifier<R: Runtime>(
    app: &AppHandle<R>,
    authority: &ConnectionAuthority,
) {
    let handle = app.clone();
    authority.sftp_host_keys().set_notifier(Arc::new(move || {
        let handle = handle.clone();
        tauri::async_runtime::spawn(async move {
            let _ = handle.emit(
                CONNECTION_REGISTRY_CHANGED_EVENT,
                ConnectionRegistryChanged {
                    document_revision: 0,
                },
            );
        });
    }));
}

/// What an SFTP-gated entry acts on (WP10b review).
pub(crate) enum SftpTarget<'a> {
    Mutation(&'a ConnectionMutationRequest),
    Connection(&'a str),
}

impl SftpTarget<'_> {
    /// Whether the target is an SFTP Connection or Mount in `registry`.
    pub(crate) fn is_sftp(&self, registry: &ConnectionRegistrySnapshot) -> bool {
        match self {
            Self::Mutation(mutation) => mutation.touches_sftp(registry),
            Self::Connection(connection_id) => registry.connections.iter().any(|connection| {
                connection.connection_id == *connection_id && connection.access.sftp().is_some()
            }),
        }
    }
}

/// The opt-in gate, as a pure function of the frozen process mode: without
/// the Storage Browser, saved SFTP rows stay read-only non-secret settings,
/// and every change, credential, trust command or Check of one is refused.
pub(crate) fn sftp_gate(browser_enabled: bool, targets_sftp: bool) -> Result<(), String> {
    if targets_sftp && !browser_enabled {
        Err("unsupportedConnectionProtocol".to_owned())
    } else {
        Ok(())
    }
}

/// The FTPS certificate store's change hint, emitted like the SFTP one: the
/// emit moves onto the async runtime, because the reporter runs inside a
/// TLS handshake and must never wait on a listener.
fn install_ftps_observation_notifier<R: Runtime>(
    app: &AppHandle<R>,
    authority: &ConnectionAuthority,
) {
    let handle = app.clone();
    authority
        .ftps_certificates()
        .set_notifier(Arc::new(move || {
            let handle = handle.clone();
            tauri::async_runtime::spawn(async move {
                let _ = handle.emit(
                    CONNECTION_REGISTRY_CHANGED_EVENT,
                    ConnectionRegistryChanged {
                        document_revision: 0,
                    },
                );
            });
        }));
}

/// What an FTPS-gated entry acts on (WP11b, the SFTP rule).
pub(crate) enum FtpsTarget<'a> {
    Mutation(&'a ConnectionMutationRequest),
    Connection(&'a str),
}

impl FtpsTarget<'_> {
    /// Whether the target is an FTPS Connection or Mount in `registry`.
    pub(crate) fn is_ftps(&self, registry: &ConnectionRegistrySnapshot) -> bool {
        match self {
            Self::Mutation(mutation) => mutation.touches_ftps(registry),
            Self::Connection(connection_id) => registry.connections.iter().any(|connection| {
                connection.connection_id == *connection_id && connection.access.ftps().is_some()
            }),
        }
    }
}

/// The opt-in gate for FTPS, a pure function of the frozen process mode:
/// without the Storage Browser, saved FTPS rows stay read-only non-secret
/// settings, and every change, credential, trust command or Check of one is
/// refused with the one existing code (owner rule of 2026-10-31 for SFTP,
/// applied to FTPS).
pub(crate) fn ftps_gate(browser_enabled: bool, targets_ftps: bool) -> Result<(), String> {
    if targets_ftps && !browser_enabled {
        Err("unsupportedConnectionProtocol".to_owned())
    } else {
        Ok(())
    }
}

#[tauri::command]
pub(crate) async fn check_connection<R: Runtime>(
    owner_window: WebviewWindow<R>,
    state: State<'_, ApplicationRegistryState>,
    host: State<'_, crate::SelectedHostState>,
    connection_id: String,
    connection_revision: String,
    request_id: String,
) -> Result<ConnectionCheckReply, String> {
    validate_request_id(&request_id)?;
    let hdfs = {
        let runtime = state.runtime.lock().await;
        ready_authority_ref(&runtime)?
            .hdfs_connection_check_target(
                &connection_id,
                &connection_revision,
                prisena_core::workspace_browser::application::opt_in_enabled(),
            )
            .map_err(|error| match error {
                ConnectionAuthorityError::UnsupportedProtocol => "unsupportedConnectionProtocol",
                _ => "connectionCheckFailed",
            })?
            .is_some()
    };
    if hdfs {
        let owner = host.source_workbench(&owner_window)?;
        let started = std::time::Instant::now();
        let mut response_payment = None;
        // Refuse a paused/rate-limited Binding before opening an unlock sheet.
        let preflight = {
            let runtime = state.runtime.lock().await;
            ready_authority_ref(&runtime)?.hdfs_kdc_budget(
                &connection_id,
                &connection_revision,
                HdfsAcquisitionKind::ConnectionCheck,
            )
        };
        let preflight = preflight.and_then(|budget| match budget.refusal {
            Some(refusal) => Err(HdfsAccessFailure::KdcBudget(refusal)),
            None => Ok(()),
        });
        let result = async {
            preflight?;
            let vault = owner_window.state::<crate::credential_vault::CredentialVaultState>();
            let request_bytes = [&request_id, &connection_id, &connection_revision]
                .into_iter()
                .try_fold(0_usize, |bytes, value| bytes.checked_add(value.capacity()))
                .ok_or(HdfsAccessFailure::Funding)?;
            let mut unlock = prisena_core::connection_registry::HdfsCheckUnlock::reserve(
                vault.ensure_ready(&owner_window),
                request_bytes,
            )?;
            match (&mut unlock).await {
                Ok(true) => {}
                Ok(false) => return Err(HdfsAccessFailure::Canceled),
                Err(_) => {
                    return Err(HdfsAccessFailure::Credential(
                        prisena_core::connection_registry::ConnectionAvailability::Unavailable,
                    ));
                }
            }
            let current_owner = host
                .source_workbench(&owner_window)
                .map_err(|_| HdfsAccessFailure::Authority)?;
            if !Arc::ptr_eq(&owner, &current_owner) {
                return Err(HdfsAccessFailure::Authority);
            }
            let submitter = tauri::async_runtime::spawn_blocking(hdfs_check_submitter)
                .await
                .map_err(|_| HdfsAccessFailure::TaskFailed)??;
            let (operation, proof_string_bytes) = {
                let mut runtime = state.runtime.lock().await;
                let authority =
                    ready_authority(&mut runtime).map_err(|_| HdfsAccessFailure::Authority)?;
                // Retain the pending slot across runtime startup and registry
                // queueing too. Under this lock there is no await between its
                // actual release and the operation's own queue admission.
                drop(unlock);
                let operation = authority.begin_hdfs_check(&connection_id, &connection_revision)?;
                let config = authority
                    .hdfs_connection_check_target(
                        &connection_id,
                        &connection_revision,
                        prisena_core::workspace_browser::application::opt_in_enabled(),
                    )
                    .map_err(|_| HdfsAccessFailure::Authority)?
                    .ok_or(HdfsAccessFailure::Authority)?
                    .config();
                let bytes = [
                    config.realm().len(),
                    config.client_principal().as_str().len(),
                    config.namenode().principal().as_str().len(),
                ]
                .into_iter()
                .try_fold(0_usize, |total, bytes| total.checked_add(bytes))
                .ok_or(HdfsAccessFailure::Funding)?;
                (operation, bytes)
            };
            // Prepay the one response owner and exact to_owned string requests
            // from already admitted configuration/identities, before copying.
            // This introduces no policy ceiling. The same original operation
            // retains this claim through native result drain and serialization.
            let mut strings = [&request_id, &connection_id, &connection_revision]
                .into_iter()
                .map(String::len)
                .chain([proof_string_bytes]);
            let bytes = strings
                .try_fold(
                    std::mem::size_of::<ConnectionCheckReply>(),
                    |total, size| total.checked_add(size),
                )
                .ok_or(HdfsAccessFailure::Funding)?;
            response_payment = Some(
                operation
                    .account()
                    .reserve_kerberos_owned(bytes)
                    .map_err(|_| HdfsAccessFailure::Funding)?,
            );
            submitter.check(owner, operation).await
        }
        .await;
        let runtime = state.runtime.lock().await;
        let authority = ready_authority_ref(&runtime)?;
        // Failures also describe only their original committed Revision.
        let config = authority
            .hdfs_connection_check_target(
                &connection_id,
                &connection_revision,
                prisena_core::workspace_browser::application::opt_in_enabled(),
            )
            .map_err(|_| "connectionCheckFailed".to_owned())?
            .ok_or_else(|| "connectionCheckFailed".to_owned())?;
        let result = result.and_then(|completion| {
            completion.publish(authority, |published| {
                let facts = HdfsConnectionCheckFacts::from_published(config, published)?;
                Ok(hdfs_check_response(
                    &request_id,
                    &connection_id,
                    &connection_revision,
                    started,
                    HdfsConnectionCheckOutcome::Succeeded { facts },
                    None,
                ))
            })
        });
        let response = match result {
            Ok(response) => response,
            Err(error) => {
                let budget = authority.hdfs_kdc_budget(
                    &connection_id,
                    &connection_revision,
                    HdfsAcquisitionKind::ConnectionCheck,
                );
                let (failure, budget) = match budget {
                    Ok(budget) => (error, Some(budget)),
                    Err(error) => (error, None),
                };
                hdfs_check_failure_response(
                    &request_id,
                    &connection_id,
                    &connection_revision,
                    started,
                    failure,
                    budget,
                )
            }
        };
        return Ok(ConnectionCheckReply::hdfs(response, response_payment));
    }
    state
        .refuse_sftp_without_browser(SftpTarget::Connection(&connection_id))
        .await?;
    state
        .refuse_ftps_without_browser(FtpsTarget::Connection(&connection_id))
        .await?;
    state
        .ensure_connection_credentials(&owner_window, &connection_id)
        .await?;
    let runtime = state.runtime.lock().await;
    let outcome = ready_authority_ref(&runtime)?
        .check_current(&connection_id, &connection_revision)
        .await
        .map_err(|_| "connectionCheckFailed".to_owned())?;
    Ok(ConnectionCheckReply::local(ConnectionCheckResponse {
        request_id,
        outcome,
    }))
}

fn hdfs_check_response(
    request_id: &str,
    connection_id: &str,
    connection_revision: &str,
    started: std::time::Instant,
    outcome: HdfsConnectionCheckOutcome,
    retry_at: Option<std::time::Instant>,
) -> HdfsConnectionCheckResponse {
    let now = std::time::Instant::now();
    let observed_at_unix_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
        .unwrap_or(0);
    let next_check_at_unix_ms = retry_at.and_then(|retry| {
        let remaining = retry.saturating_duration_since(now);
        // Round upward for display; only the original monotonic Host budget
        // admits an attempt. No renderer countdown grants acquisition authority.
        let millis =
            remaining.as_millis() + u128::from(!remaining.subsec_nanos().is_multiple_of(1_000_000));
        observed_at_unix_ms.checked_add(u64::try_from(millis).ok()?)
    });
    HdfsConnectionCheckResponse {
        request_id: request_id.to_owned(),
        connection_id: connection_id.to_owned(),
        connection_revision: connection_revision.to_owned(),
        observed_at_unix_ms,
        elapsed_ms: u64::try_from(now.saturating_duration_since(started).as_millis()).unwrap_or(0),
        next_check_at_unix_ms,
        outcome,
    }
}

fn hdfs_check_failure_response(
    request_id: &str,
    connection_id: &str,
    connection_revision: &str,
    started: std::time::Instant,
    failure: HdfsAccessFailure,
    budget: Option<HdfsKdcBudgetSnapshot>,
) -> HdfsConnectionCheckResponse {
    let paused = budget.is_some_and(|budget| budget.auth_paused);
    let outcome = if paused {
        HdfsConnectionCheckOutcome::AuthPaused {
            failure: (!matches!(
                failure,
                HdfsAccessFailure::KdcBudget(HdfsKdcRefusal::AuthPaused)
            ))
            .then_some(failure.into()),
        }
    } else {
        HdfsConnectionCheckOutcome::Failed {
            failure: failure.into(),
        }
    };
    let retry_at = budget
        .and_then(|budget| budget.retry_at)
        .or_else(|| paused.then(std::time::Instant::now));
    hdfs_check_response(
        request_id,
        connection_id,
        connection_revision,
        started,
        outcome,
        retry_at,
    )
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
    state
        .refuse_sftp_without_browser(SftpTarget::Connection(&connection_id))
        .await?;
    state
        .refuse_ftps_without_browser(FtpsTarget::Connection(&connection_id))
        .await?;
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
        let view = projected_application_settings(
            owner_window.app_handle(),
            state,
            host,
            &described_plugins(owner_window),
        )
        .await?;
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
    let _ = owner_window.app_handle().emit(
        CONNECTION_REGISTRY_CHANGED_EVENT,
        ConnectionRegistryChanged { document_revision },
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
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::HdfsKeytabUnreadable,
        } => "hdfsKeytabUnreadable".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::HdfsKeytabUnsupportedFile,
        } => "hdfsKeytabUnsupportedFile".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::HdfsKeytabChanged,
        } => "hdfsKeytabChanged".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::HdfsKeytabInvalid,
        } => "hdfsKeytabInvalid".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::SftpKeyUnreadable,
        } => "sftpKeyUnreadable".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::SftpKeyUnsupportedFile,
        } => "sftpKeyUnsupportedFile".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::SftpKeyChanged,
        } => "sftpKeyChanged".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::SftpKeyUnsupported,
        } => "sftpKeyUnsupported".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::SftpPassphraseRequired,
        } => "sftpPassphraseRequired".to_owned(),
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::SftpPassphraseIncorrect,
        } => "sftpPassphraseIncorrect".to_owned(),
        ConnectionAuthorityError::SftpHostKeyObservationStale => {
            "sftpHostKeyObservationStale".to_owned()
        }
        ConnectionAuthorityError::SftpHostKeyNotConfirmable => {
            "sftpHostKeyNotConfirmable".to_owned()
        }
        ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::FtpsPasswordUnrepresentable,
        } => "ftpsPasswordUnrepresentable".to_owned(),
        ConnectionAuthorityError::FtpsCertificateObservationStale => {
            "ftpsCertificateObservationStale".to_owned()
        }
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

#[cfg(test)]
#[path = "connection_runtime_hdfs_root_tests.rs"]
mod hdfs_root_unlock_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_core::application_preferences::WorkerJobSetting;
    use prisena_core::connection_registry::PreferenceMutation;

    #[tokio::test]
    async fn native_browser_selection_keeps_protocol_guards_separate() {
        const CASE: &str = "PRISENA_WPF_SELECTION_CASE";
        let Ok(case) = std::env::var(CASE) else {
            // Each child freezes its actual production selection once. This
            // avoids mutating process environment in a concurrent test suite.
            for (case, browser, legacy) in [
                ("default", None, None),
                ("zero", Some("0"), None),
                ("opt-in", Some("1"), None),
                ("legacy-wins", Some("1"), Some("0")),
            ] {
                let mut child = std::process::Command::new(std::env::current_exe().unwrap());
                child
                    .arg("--exact")
                    .arg("connection_runtime::tests::native_browser_selection_keeps_protocol_guards_separate")
                    .arg("--nocapture")
                    .env(CASE, case)
                    .env_remove("PRISENA_STORAGE_BROWSER")
                    .env_remove("PRISENA_STORAGE_BROWSER_LEGACY");
                if let Some(value) = browser {
                    child.env("PRISENA_STORAGE_BROWSER", value);
                }
                if let Some(value) = legacy {
                    child.env("PRISENA_STORAGE_BROWSER_LEGACY", value);
                }
                assert!(child.status().unwrap().success(), "{case}");
            }
            return;
        };
        let expected_opt_in = case == "opt-in";
        assert_eq!(
            prisena_core::workspace_browser::application::opt_in_enabled(),
            expected_opt_in
        );
        assert_eq!(sftp_gate(expected_opt_in, true).is_ok(), expected_opt_in);
        assert_eq!(ftps_gate(expected_opt_in, true).is_ok(), expected_opt_in);

        let (_directory, hdfs_registry, keytab_reads) = super::hdfs_root_unlock_tests::fixture();
        let mount_id = {
            let runtime = hdfs_registry.runtime.lock().await;
            ready_authority_ref(&runtime)
                .unwrap()
                .snapshot()
                .mounted_roots[0]
                .mount_id
                .clone()
        };
        let captured = hdfs_registry.mounted_root_action(&mount_id).await;
        if expected_opt_in {
            assert!(captured.unwrap().2.is_some());
        } else {
            assert!(matches!(captured, Err(error) if error == "unsupportedConnectionProtocol"));
        }
        assert_eq!(keytab_reads.load(std::sync::atomic::Ordering::SeqCst), 0);

        let state = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::Unavailable)),
        };
        // Holding the registry proves the actual production acquisition guard
        // refuses before registry/vault access when protocol opt-in is absent.
        // In opt-in mode it proceeds to the existing lock; timeout cancels it
        // before any authority or credential acquisition can occur.
        let _held = state.runtime.lock().await;
        let wait = std::time::Duration::from_millis(25);
        let sftp = state.acquire_sftp_material(
            prisena_core::connection_registry::sftp_access::SftpBindingRequest {
                connection_id: "connection.fixture".into(),
                connection_revision: "revision.fixture".into(),
                credential_binding_id: "binding.fixture".into(),
                trust_epoch: 1,
            },
        );
        let ftps_request = prisena_core::connection_registry::ftps_access::FtpsBindingRequest {
            connection_id: "connection.fixture".into(),
            connection_revision: "revision.fixture".into(),
            credential_binding_id: "binding.fixture".into(),
            trust_epoch: 1,
        };
        let ftps = state.acquire_ftps_material(ftps_request.clone());
        let first_contact = state.admit_ftps_first_contact(ftps_request);
        let hdfs = state.hdfs_browser_preflight("connection.fixture", "revision.fixture");
        let account = prisena_core::hdfs_account::HdfsAggregate::global()
            .begin_root()
            .unwrap();
        let scope = state.hdfs_mount_scope("mount.fixture", "revision.fixture", &account);
        let budget = state.hdfs_browser_budget(
            "connection.fixture",
            "revision.fixture",
            "binding.fixture",
            &account,
        );
        assert_eq!(require_hdfs_browser_opt_in().is_ok(), expected_opt_in);
        if expected_opt_in {
            assert!(tokio::time::timeout(wait, scope).await.is_err());
            assert!(tokio::time::timeout(wait, budget).await.is_err());
            assert!(tokio::time::timeout(wait, hdfs).await.is_err());
            assert!(tokio::time::timeout(wait, sftp).await.is_err());
            assert!(tokio::time::timeout(wait, ftps).await.is_err());
            assert!(tokio::time::timeout(wait, first_contact).await.is_err());
        } else {
            assert!(matches!(
                tokio::time::timeout(wait, scope).await.unwrap(),
                Err(HdfsAccessFailure::Authority)
            ));
            assert!(matches!(
                tokio::time::timeout(wait, budget).await.unwrap(),
                Err(HdfsAccessFailure::Authority)
            ));
            assert!(matches!(
                tokio::time::timeout(wait, state.hdfs_browser_runtime())
                    .await
                    .unwrap(),
                Err(HdfsAccessFailure::Authority)
            ));
            assert!(matches!(
                *HDFS_CHECK_RUNTIME.lock().unwrap(),
                HdfsCheckRuntimeState::Dormant
            ));
            assert!(matches!(
                tokio::time::timeout(wait, hdfs).await.unwrap(),
                Err(HdfsAccessFailure::Authority)
            ));
            use prisena_core::connection_registry::{
                ConnectionAvailability, ftps_access::FtpsAcquisitionError,
                sftp_access::SftpAcquisitionError,
            };
            assert!(matches!(
                tokio::time::timeout(wait, sftp).await.unwrap(),
                Err(SftpAcquisitionError::CredentialUnavailable(
                    ConnectionAvailability::Unavailable
                ))
            ));
            assert!(matches!(
                tokio::time::timeout(wait, ftps).await.unwrap(),
                Err(FtpsAcquisitionError::CredentialUnavailable(
                    ConnectionAvailability::Unavailable
                ))
            ));
            assert_eq!(
                tokio::time::timeout(wait, first_contact).await.unwrap(),
                Err(FtpsAcquisitionError::CredentialUnavailable(
                    ConnectionAvailability::Unavailable
                ))
            );
        }
    }

    #[test]
    fn hdfs_check_auth_pause_reports_the_host_retry_time_and_fixed_failure_only() {
        let started = std::time::Instant::now();
        let budget = HdfsKdcBudgetSnapshot {
            used: 1,
            automatic_used: 0,
            auth_paused: true,
            automatic_paused: false,
            refusal: Some(HdfsKdcRefusal::AuthPaused),
            retry_at: started.checked_add(std::time::Duration::from_secs(60)),
        };
        let response = hdfs_check_failure_response(
            "check.hdfs",
            "connection.hdfs",
            "revision.hdfs",
            started,
            HdfsAccessFailure::Kdc(
                prisena_core::connection_registry::hdfs_access::HdfsKdcFailure::Preauthentication,
            ),
            Some(budget),
        );
        assert!(matches!(
            response.outcome,
            HdfsConnectionCheckOutcome::AuthPaused { failure: Some(_) }
        ));
        assert!(response.next_check_at_unix_ms.unwrap() > response.observed_at_unix_ms);
        let repeated = hdfs_check_failure_response(
            "check.hdfs",
            "connection.hdfs",
            "revision.hdfs",
            started,
            HdfsAccessFailure::KdcBudget(HdfsKdcRefusal::AuthPaused),
            Some(budget),
        );
        assert!(matches!(
            repeated.outcome,
            HdfsConnectionCheckOutcome::AuthPaused { failure: None }
        ));
        let encoded = serde_json::to_value(repeated).unwrap();
        assert_eq!(encoded.as_object().unwrap().len(), 7);
        assert!(encoded["outcome"]["failure"].is_null());
        for forbidden in [
            "keytab",
            "ticketBytes",
            "sessionKey",
            "credentialBinding",
            "generation",
            "192.0.2",
            "private-peer-detail",
        ] {
            assert!(!encoded.to_string().contains(forbidden));
        }
    }

    #[test]
    fn hdfs_check_environment_refusal_is_not_an_authentication_pause() {
        let response = hdfs_check_failure_response(
            "check.hdfs",
            "connection.hdfs",
            "revision.hdfs",
            std::time::Instant::now(),
            HdfsAccessFailure::DnsNotImplemented,
            None,
        );
        let HdfsConnectionCheckOutcome::Failed { failure } = response.outcome else {
            panic!("a missing DNS implementation must not pause authentication");
        };
        assert_eq!(
            failure.class,
            prisena_core::host_api::HdfsCheckFailureClass::EnvironmentPolicy
        );
        assert_eq!(
            failure.reason,
            prisena_core::host_api::HdfsCheckFailureReason::DnsNotImplemented
        );
        assert_eq!(response.next_check_at_unix_ms, None);
    }

    #[test]
    fn captured_copy_production_probe_classifies_current_registry_facts() {
        use prisena_core::application_settings::{
            ConnectionAccessV1, CredentialSource, MountedRootScopeV1,
        };
        use prisena_core::connection_registry::{
            ConnectionAvailability, ConnectionProjection, MountedRootProjection,
        };
        use prisena_core::sftp_settings::{
            SftpAuthenticationMethodV1, SftpConnectionSettingsV1, SftpHostKeyTrustV1,
            SftpMountedRootSettingsV1,
        };
        use prisena_core::workspace_browser::application::{
            OpenCopyAuthorityStatus as S, captured_copy_binding_status as status,
        };
        let config = |host| {
            SftpConnectionSettingsV1::new(host, 22, "fixture", SftpAuthenticationMethodV1::Password)
                .unwrap()
        };
        let retained = ConnectionProjection {
            connection_id: "connection.fixture".into(),
            display_name: "Fixture".into(),
            presentation_order: 0,
            connection_revision: "revision.fixture".into(),
            access: ConnectionAccessV1::Sftp(config("server.test")),
            credential_binding_id: "binding.fixture".into(),
            credential_source: CredentialSource::VaultStatic {},
            availability: ConnectionAvailability::Ready,
            host_key_trust: Some(
                SftpHostKeyTrustV1::new("server.test", 22, "ssh-ed25519", [1; 32], 1, 1).unwrap(),
            ),
            host_key_observation: None,
            host_key_matched_at_unix_ms: None,
            certificate_trust: None,
            certificate_observation: None,
            certificate_matched_at_unix_ms: None,
        };
        let mount = MountedRootProjection {
            mount_id: "mount.fixture".into(),
            connection_id: retained.connection_id.clone(),
            display_name: "Data".into(),
            root: MountedRootScopeV1::Sftp(SftpMountedRootSettingsV1::new("/data").unwrap()),
        };
        let snapshot = ConnectionRegistrySnapshot {
            document_revision: 1,
            connections: vec![retained.clone()],
            mounted_roots: vec![mount.clone()],
            connection_deletion_tombstone_count: 0,
            credential_cleanup_tombstone_count: 0,
        };
        assert_eq!(status(Some(&snapshot), &mount, &retained), S::Current);
        assert_eq!(status(None, &mount, &retained), S::Changed);
        for (change, expected) in [
            ("delete", S::Revoked),
            ("revoke", S::Revoked),
            ("access", S::Changed),
            ("revision", S::Changed),
            ("binding", S::Changed),
            ("pin", S::Changed),
            ("mount", S::Changed),
            ("host-key-review", S::TrustChanged),
            ("certificate-review", S::TrustChanged),
            ("locked", S::Current),
        ] {
            let mut current = snapshot.clone();
            match change {
                "delete" => current.connections.clear(),
                "revoke" => current.connections[0].availability = ConnectionAvailability::Revoked,
                "access" => current.connections[0].access = ConnectionAccessV1::Sftp(config("moved.test")),
                "revision" => current.connections[0].connection_revision = "revision.next".into(),
                "binding" => current.connections[0].credential_binding_id = "binding.next".into(),
                "pin" => current.connections[0].host_key_trust = Some(SftpHostKeyTrustV1::new("server.test", 22, "ssh-ed25519", [2;32], 2, 2).unwrap()),
                "mount" => current.mounted_roots.clear(),
                "host-key-review" => current.connections[0].host_key_observation = Some(prisena_core::sftp_host_key::SftpHostKeyObservationProjection {
                    observation_id: format!("sftp-host-key-observation-{}", "1".repeat(32)), kind: prisena_core::sftp_host_key::SftpHostKeyObservationKind::Changed,
                    host: "server.test".into(), port:22, algorithm:"ssh-ed25519".into(), fingerprint:format!("SHA256:{}", "A".repeat(43)), trust_epoch:1, observed_at_unix_ms:1,
                }),
                "certificate-review" => current.connections[0].certificate_observation = Some(prisena_core::ftps_certificate::FtpsCertificateObservationProjection {
                    observation_id: format!("ftps-certificate-observation-{}", "1".repeat(32)), kind: prisena_core::ftps_certificate::FtpsCertificateObservationKind::Changed,
                    host: "server.test".into(), port:21, fingerprint: vec!["AA";32].join(":"), trust_epoch:1, observed_at_unix_ms:1,
                    facts: serde_json::from_value(serde_json::json!({"subjectAlternativeNames":[], "unshownAlternativeNames":0})).unwrap(),
                }),
                "locked" => current.connections[0].availability = ConnectionAvailability::Locked,
                _ => unreachable!(),
            }
            assert_eq!(
                status(Some(&current), &mount, &retained),
                expected,
                "{change}"
            );
        }
        let state = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::Unavailable)),
        };
        assert_eq!(
            (state.captured_copy_binding_probe())(&mount, &retained),
            S::Changed
        );
    }

    /// WP10b review P2-4: without the opt-in Storage Browser, every entry
    /// that changes, checks, trusts or uses an SFTP row is refused with
    /// `unsupportedConnectionProtocol`; the same entries of an S3 row, and
    /// every entry with the Storage Browser, pass the gate.
    #[test]
    fn without_the_storage_browser_every_sftp_entry_is_refused() {
        let directory = tempfile::tempdir().unwrap();
        let document = serde_json::json!({
            "format":"prisena.application-settings","schemaVersion":7,"documentRevision":3,
            "connections":[{
                "connectionId":"connection.s3","displayName":"Warehouse","presentationOrder":0,
                "connectionRevision":"revision.s3",
                "access":{"protocol":"s3","config":{
                    "endpoint":{"kind":"custom","baseUrl":"https://storage.example","signingRegion":"us-east-1","defaultBucketRegion":"us-east-1"},
                    "addressing":"pathStyle","transport":"httpsSystemTrust"}},
                "credentialBinding":{"bindingId":"binding.s3","source":{"kind":"vaultStatic"}}
            },{
                "connectionId":"connection.sftp","displayName":"Files","presentationOrder":1,
                "connectionRevision":"revision.sftp",
                "access":{"protocol":"sftp","config":{"schemaVersion":1,"host":"sftp.example.com","port":22,"username":"browse","authentication":"password"}},
                "credentialBinding":{"bindingId":"binding.sftp","source":{"kind":"vaultStatic"}}
            }],
            "mountedRoots":[
                {"mountId":"mount.s3","connectionId":"connection.s3","displayName":"Orders",
                 "root":{"protocol":"s3","config":{"bucket":"warehouse","prefix":"orders","regionBinding":{"kind":"connectionDefault"}}}},
                {"mountId":"mount.sftp","connectionId":"connection.sftp","displayName":"Raw",
                 "root":{"protocol":"sftp","config":{"absolutePath":"/data/raw"}}}
            ],
            "connectionDeletionTombstones":[],"credentialCleanupTombstones":[]
        });
        std::fs::write(
            directory.path().join("application-settings.json"),
            serde_json::to_vec(&document).unwrap(),
        )
        .unwrap();
        let prisena_core::application_settings::SettingsStartup::Ready(settings) =
            NativeSettings::open(directory.path()).unwrap()
        else {
            panic!("ready settings");
        };
        let registry = ConnectionAuthority::new(settings).snapshot();
        let mutation = |value: serde_json::Value| -> ConnectionMutationRequest {
            serde_json::from_value(value).unwrap()
        };
        let config = serde_json::json!({"schemaVersion":1,"host":"sftp.example.com","port":22,"username":"browse","authentication":"password"});
        let refused = |target: SftpTarget<'_>| {
            let sftp = target.is_sftp(&registry);
            assert!(sftp_gate(true, sftp).is_ok());
            sftp_gate(false, sftp) == Err("unsupportedConnectionProtocol".to_owned())
        };
        // apply_connection_mutation: create, edit, rename, delete, mounts.
        for value in [
            serde_json::json!({"kind":"createSftpConnection","expectedDocumentRevision":3,"displayName":"New","presentationOrder":2,"config":config}),
            serde_json::json!({"kind":"replaceSftpConnectionAccess","expectedDocumentRevision":3,"connectionId":"connection.sftp","expectedConnectionRevision":"revision.sftp","config":config}),
            serde_json::json!({"kind":"updateConnectionPresentation","expectedDocumentRevision":3,"connectionId":"connection.sftp","displayName":"Renamed","presentationOrder":1}),
            serde_json::json!({"kind":"deleteConnection","expectedDocumentRevision":3,"connectionId":"connection.sftp","expectedConnectionRevision":"revision.sftp"}),
            serde_json::json!({"kind":"createSftpMountedRoot","expectedDocumentRevision":3,"connectionId":"connection.sftp","displayName":"More","root":{"absolutePath":"/more"}}),
            serde_json::json!({"kind":"updateSftpMountedRoot","expectedDocumentRevision":3,"mountId":"mount.sftp","displayName":"Raw","root":{"absolutePath":"/other"}}),
            serde_json::json!({"kind":"forgetMountedRoot","expectedDocumentRevision":3,"mountId":"mount.sftp"}),
        ] {
            let request = mutation(value.clone());
            assert!(refused(SftpTarget::Mutation(&request)), "{value}");
        }
        // check_connection and revoke_previous_connection_revisions.
        assert!(refused(SftpTarget::Connection("connection.sftp")));
        // The SFTP-only commands (credentials, confirm/clear trust, Check
        // Path, mounting) always target SFTP.
        assert_eq!(
            sftp_gate(false, true),
            Err("unsupportedConnectionProtocol".to_owned())
        );
        // S3 rows are unaffected.
        for value in [
            serde_json::json!({"kind":"updateConnectionPresentation","expectedDocumentRevision":3,"connectionId":"connection.s3","displayName":"Renamed","presentationOrder":0}),
            serde_json::json!({"kind":"forgetMountedRoot","expectedDocumentRevision":3,"mountId":"mount.s3"}),
        ] {
            let request = mutation(value.clone());
            assert!(!refused(SftpTarget::Mutation(&request)), "{value}");
        }
        assert!(!refused(SftpTarget::Connection("connection.s3")));
    }

    /// WP11b (the WP10b review rule): without the opt-in Storage Browser,
    /// every entry that changes, checks, trusts or uses an FTPS row is
    /// refused with `unsupportedConnectionProtocol`; S3 and SFTP rows are
    /// unaffected by the FTPS gate, and every entry passes with the Storage
    /// Browser. Mounting and Check Path refuse in `remote_roots.rs` through
    /// the same gate (or `unsupportedProtocol` for opening, as for HDFS).
    #[test]
    fn without_the_storage_browser_every_ftps_entry_is_refused() {
        let directory = tempfile::tempdir().unwrap();
        let document = serde_json::json!({
            "format":"prisena.application-settings","schemaVersion":8,"documentRevision":3,
            "connections":[{
                "connectionId":"connection.s3","displayName":"Warehouse","presentationOrder":0,
                "connectionRevision":"revision.s3",
                "access":{"protocol":"s3","config":{
                    "endpoint":{"kind":"custom","baseUrl":"https://storage.example","signingRegion":"us-east-1","defaultBucketRegion":"us-east-1"},
                    "addressing":"pathStyle","transport":"httpsSystemTrust"}},
                "credentialBinding":{"bindingId":"binding.s3","source":{"kind":"vaultStatic"}}
            },{
                "connectionId":"connection.sftp","displayName":"Files","presentationOrder":1,
                "connectionRevision":"revision.sftp",
                "access":{"protocol":"sftp","config":{"schemaVersion":1,"host":"sftp.example.com","port":22,"username":"browse","authentication":"password"}},
                "credentialBinding":{"bindingId":"binding.sftp","source":{"kind":"vaultStatic"}}
            },{
                "connectionId":"connection.ftps","displayName":"Exports","presentationOrder":2,
                "connectionRevision":"revision.ftps",
                "access":{"protocol":"ftps","config":{"schemaVersion":1,"host":"ftp.example.com","port":21,"mode":"explicit","username":"browse"}},
                "credentialBinding":{"bindingId":"binding.ftps","source":{"kind":"vaultStatic"}}
            }],
            "mountedRoots":[
                {"mountId":"mount.s3","connectionId":"connection.s3","displayName":"Orders",
                 "root":{"protocol":"s3","config":{"bucket":"warehouse","prefix":"orders","regionBinding":{"kind":"connectionDefault"}}}},
                {"mountId":"mount.sftp","connectionId":"connection.sftp","displayName":"Raw",
                 "root":{"protocol":"sftp","config":{"absolutePath":"/data/raw"}}},
                {"mountId":"mount.ftps","connectionId":"connection.ftps","displayName":"Out",
                 "root":{"protocol":"ftps","config":{"absolutePath":"/out"}}}
            ],
            "connectionDeletionTombstones":[],"credentialCleanupTombstones":[]
        });
        std::fs::write(
            directory.path().join("application-settings.json"),
            serde_json::to_vec(&document).unwrap(),
        )
        .unwrap();
        let prisena_core::application_settings::SettingsStartup::Ready(settings) =
            NativeSettings::open(directory.path()).unwrap()
        else {
            panic!("ready settings");
        };
        let registry = ConnectionAuthority::new(settings).snapshot();
        let mutation = |value: serde_json::Value| -> ConnectionMutationRequest {
            serde_json::from_value(value).unwrap()
        };
        let config = serde_json::json!({"schemaVersion":1,"host":"ftp.example.com","port":990,"mode":"implicit","username":"browse"});
        let refused = |target: FtpsTarget<'_>| {
            let ftps = target.is_ftps(&registry);
            assert!(ftps_gate(true, ftps).is_ok());
            ftps_gate(false, ftps) == Err("unsupportedConnectionProtocol".to_owned())
        };
        // apply_connection_mutation: create, edit, rename/reorder, delete, mounts.
        for value in [
            serde_json::json!({"kind":"createFtpsConnection","expectedDocumentRevision":3,"displayName":"New","presentationOrder":3,"config":config}),
            serde_json::json!({"kind":"replaceFtpsConnectionAccess","expectedDocumentRevision":3,"connectionId":"connection.ftps","expectedConnectionRevision":"revision.ftps","config":config}),
            serde_json::json!({"kind":"updateConnectionPresentation","expectedDocumentRevision":3,"connectionId":"connection.ftps","displayName":"Renamed","presentationOrder":0}),
            serde_json::json!({"kind":"deleteConnection","expectedDocumentRevision":3,"connectionId":"connection.ftps","expectedConnectionRevision":"revision.ftps"}),
            serde_json::json!({"kind":"createFtpsMountedRoot","expectedDocumentRevision":3,"connectionId":"connection.ftps","displayName":"More","root":{"absolutePath":"/more"}}),
            serde_json::json!({"kind":"updateFtpsMountedRoot","expectedDocumentRevision":3,"mountId":"mount.ftps","displayName":"Out","root":{"absolutePath":"/other"}}),
            serde_json::json!({"kind":"forgetMountedRoot","expectedDocumentRevision":3,"mountId":"mount.ftps"}),
            // An FTPS mutation naming another protocol's row is still gated.
            serde_json::json!({"kind":"replaceFtpsConnectionAccess","expectedDocumentRevision":3,"connectionId":"connection.sftp","expectedConnectionRevision":"revision.sftp","config":config}),
        ] {
            let request = mutation(value.clone());
            assert!(refused(FtpsTarget::Mutation(&request)), "{value}");
        }
        // check_connection and revoke_previous_connection_revisions.
        assert!(refused(FtpsTarget::Connection("connection.ftps")));
        // The FTPS-only commands (credentials, confirm/clear trust, Check
        // Path, mounting) always target FTPS.
        assert_eq!(
            ftps_gate(false, true),
            Err("unsupportedConnectionProtocol".to_owned())
        );
        // S3 and SFTP rows are not FTPS targets (SFTP has its own gate).
        for value in [
            serde_json::json!({"kind":"updateConnectionPresentation","expectedDocumentRevision":3,"connectionId":"connection.s3","displayName":"Renamed","presentationOrder":0}),
            serde_json::json!({"kind":"forgetMountedRoot","expectedDocumentRevision":3,"mountId":"mount.sftp"}),
        ] {
            let request = mutation(value.clone());
            assert!(!refused(FtpsTarget::Mutation(&request)), "{value}");
        }
        assert!(!refused(FtpsTarget::Connection("connection.s3")));
        assert!(!refused(FtpsTarget::Connection("connection.sftp")));
        // The SFTP gate does not claim FTPS rows either.
        assert!(!SftpTarget::Connection("connection.ftps").is_sftp(&registry));
    }

    #[test]
    fn ftps_credential_and_trust_failures_use_fixed_safe_codes() {
        assert_eq!(
            safe_registry_mutation_error(ConnectionAuthorityError::NativeCredentialPresentation {
                status: NativeCredentialPresentationError::FtpsPasswordUnrepresentable
            }),
            "ftpsPasswordUnrepresentable"
        );
        assert_eq!(
            safe_registry_mutation_error(ConnectionAuthorityError::FtpsCertificateObservationStale),
            "ftpsCertificateObservationStale"
        );
    }

    #[test]
    fn sftp_credential_and_trust_failures_use_fixed_safe_codes() {
        for (status, code) in [
            (
                NativeCredentialPresentationError::SftpKeyUnreadable,
                "sftpKeyUnreadable",
            ),
            (
                NativeCredentialPresentationError::SftpKeyUnsupportedFile,
                "sftpKeyUnsupportedFile",
            ),
            (
                NativeCredentialPresentationError::SftpKeyChanged,
                "sftpKeyChanged",
            ),
            (
                NativeCredentialPresentationError::SftpKeyUnsupported,
                "sftpKeyUnsupported",
            ),
            (
                NativeCredentialPresentationError::SftpPassphraseRequired,
                "sftpPassphraseRequired",
            ),
            (
                NativeCredentialPresentationError::SftpPassphraseIncorrect,
                "sftpPassphraseIncorrect",
            ),
        ] {
            assert_eq!(
                safe_registry_mutation_error(
                    ConnectionAuthorityError::NativeCredentialPresentation { status }
                ),
                code
            );
        }
        assert_eq!(
            safe_registry_mutation_error(ConnectionAuthorityError::SftpHostKeyObservationStale),
            "sftpHostKeyObservationStale"
        );
        assert_eq!(
            safe_registry_mutation_error(ConnectionAuthorityError::SftpHostKeyNotConfirmable),
            "sftpHostKeyNotConfirmable"
        );
    }

    #[test]
    fn hdfs_keytab_import_failures_use_fixed_safe_codes() {
        for (status, code) in [
            (
                NativeCredentialPresentationError::HdfsKeytabUnreadable,
                "hdfsKeytabUnreadable",
            ),
            (
                NativeCredentialPresentationError::HdfsKeytabUnsupportedFile,
                "hdfsKeytabUnsupportedFile",
            ),
            (
                NativeCredentialPresentationError::HdfsKeytabChanged,
                "hdfsKeytabChanged",
            ),
            (
                NativeCredentialPresentationError::HdfsKeytabInvalid,
                "hdfsKeytabInvalid",
            ),
            (
                NativeCredentialPresentationError::InvalidInput,
                "vaultCredentialInvalid",
            ),
        ] {
            assert_eq!(
                safe_registry_mutation_error(
                    ConnectionAuthorityError::NativeCredentialPresentation { status }
                ),
                code
            );
        }
    }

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
                prisena_core::application_settings::SettingsMutation::SetPluginDefault {
                    format_id: "parquet".to_owned(),
                    plugin_id: Some("parquet-second".to_owned()),
                    plugins: described(),
                },
            )
            .expect("commit the selected plugin");
        let state = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::SecondProcessLock {
                directory: directory.path().to_path_buf(),
            })),
        };
        let defaults = tauri::async_runtime::block_on(state.plugin_defaults())
            .expect("a second process reads the stored choices");
        let policy = tauri::async_runtime::block_on(state.frozen_worker_job_policy());
        assert_eq!(defaults.stored("parquet"), Some("parquet-second"));
        assert_eq!(
            defaults.effective("parquet", &described()).as_deref(),
            Some("parquet-second")
        );
        assert_eq!(defaults.effective("csvProbe", &described()), None);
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
                prisena_core::application_settings::SettingsMutation::SetPluginDefault {
                    format_id: "parquet".to_owned(),
                    plugin_id: Some("parquet-second".to_owned()),
                    plugins: described(),
                },
            )
            .expect("commit the selected plugin");
        let second = ApplicationRegistryState {
            runtime: Arc::new(Mutex::new(ApplicationRegistryRuntime::SecondProcessLock {
                directory: directory.path().to_path_buf(),
            })),
        };
        assert!(
            tauri::async_runtime::block_on(second.application_settings_view(&described())).is_err()
        );
        let view = tauri::async_runtime::block_on(second.local_plugin_default_view(&described()))
            .expect("second process can read its local plugin selection");
        assert_eq!(view.document_revision, 1);
        // Every described format's effective default, keyed by format.
        assert_eq!(
            view.plugin_defaults,
            std::collections::BTreeMap::from([
                ("csv".to_owned(), "csv".to_owned()),
                ("parquet".to_owned(), "parquet-second".to_owned()),
            ])
        );
    }

    /// Two plugins of one format and one of another, as a Worker describes them.
    fn described() -> Vec<PluginDefaultCandidate> {
        [
            ("parquet", "parquet", 10),
            ("parquet-second", "parquet", 40),
            ("csv", "csv", 20),
        ]
        .into_iter()
        .map(
            |(plugin_id, format_id, open_order)| PluginDefaultCandidate {
                plugin_id: plugin_id.into(),
                format_id: format_id.into(),
                open_order,
            },
        )
        .collect()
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
