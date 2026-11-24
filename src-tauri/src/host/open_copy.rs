//! Native confirmation and dispatch for the Host stage of Open Copy.

use prisena_core::host_api::{FormatJobEvent, FormatJobProgressState};
use prisena_core::workspace_root::{
    FtpsFailure, FtpsWorkspaceMount, SftpWorkspaceMount, StorageFailure,
};
use prisena_core::{
    CopyBindingCheck, CopyBindingStatus, CopyMount, OpenCopyJob,
    captured_copy_refusal as copy_error,
};
use prisena_format_plugin_host::{FrozenHostJobPolicy, ValidatedOperationSelection};

use crate::credential_vault::{CredentialVaultReadiness, CredentialVaultState};

use super::*;

pub(super) struct Dispatch<R: Runtime> {
    pub(super) window: WebviewWindow<R>,
    pub(super) host: SelectedHostState,
    pub(super) workbench: Arc<Workbench>,
    pub(super) job: OpenCopyJob,
    pub(super) selection: ValidatedOperationSelection,
    pub(super) availability: format_plugin_runtime::FormatPluginRuntime,
    pub(super) operation_key: String,
    pub(super) target: FormatJobTarget,
    pub(super) payload: PrivateFormatPayload,
    pub(super) policy: FrozenHostJobPolicy,
    pub(super) on_event: JobEventChannel,
}

pub(super) fn dispatch<R: Runtime>(work: Dispatch<R>) -> Result<FormatDispatchResponse, String> {
    let response = FormatDispatchResponse {
        job_id: work.job.job_id().into(),
    };
    if work
        .on_event
        .send(FormatJobEvent::Submitted {
            job_id: response.job_id.clone(),
        })
        .is_err()
    {
        work.workbench.abandon_open_copy(&work.job);
        return Err("formatPluginDispatchFailed".into());
    }
    crate::performance_capture::recorder()
        .job_started(work.workbench.window_id(), &response.job_id);
    tauri::async_runtime::spawn(run(work));
    Ok(response)
}

async fn run<R: Runtime>(work: Dispatch<R>) {
    let Dispatch {
        window,
        host,
        workbench,
        job,
        selection,
        availability,
        operation_key,
        target,
        payload,
        policy,
        on_event,
    } = work;
    let terminal = async {
        let checking = Arc::clone(&workbench);
        let requested = job.clone();
        tauri::async_runtime::spawn_blocking(move || checking.check_open_copy(&requested))
            .await
            .map_err(|_| copy_error("canceled"))??;

        let vault = window.state::<CredentialVaultState>().inner().clone();
        let readiness = {
            let _presentation = vault
                .reserve_presentation()
                .map_err(|_| copy_error("captureBusy"))?;
            vault
                .unlock_for_credential_until(&window, job.canceled())
                .await
                .map_err(|_| copy_error("credentialUnavailable"))?
        };
        match readiness {
            CredentialVaultReadiness::Canceled => return Err(copy_error("vaultCanceled")),
            CredentialVaultReadiness::AlreadyUnlocked => {}
            CredentialVaultReadiness::NewlyUnlocked => {
                retry_cleanup(window.app_handle().clone(), vault)
            }
        }

        let progress_channel = on_event.clone();
        let progress_job = job.clone();
        workbench
            .capture_open_copy(
                &job,
                Arc::new(move |written, expected| {
                    if progress_channel
                        .send(FormatJobEvent::Progress {
                            job_id: progress_job.job_id().into(),
                            state: FormatJobProgressState::CopyingSource,
                            phase: None,
                            completed: Some(written.to_string()),
                            total: expected.map(|bytes| bytes.to_string()),
                            current_table: None,
                            current_format: None,
                            acknowledged_rows: None,
                            completed_outputs: None,
                            total_outputs: None,
                        })
                        .is_err()
                    {
                        progress_job.cancel();
                    }
                }),
            )
            .await?;
        if job.is_canceled() {
            return Err(copy_error("canceled"));
        }

        // The copy owns no Worker Job or Worker concurrency slot.
        let owner = window.label().to_owned();
        let ready = tauri::async_runtime::spawn_blocking(move || {
            availability.acquire_operation(&selection, &owner)
        })
        .await
        .map_err(|_| copy_error("sourceUnavailable"))?
        .map_err(|_| copy_error("sourceUnavailable"))?;
        host.register_worker_connections(vec![(
            ready.worker_group_id,
            ready.entry_reference,
            ready.epoch_reference,
            ready.connection,
        )])
        .await
        .map_err(|_| copy_error("sourceUnavailable"))?;
        let dispatch_workbench = Arc::clone(&workbench);
        let submission = job.clone();
        let response = tauri::async_runtime::spawn_blocking(move || {
            if submission.is_canceled() {
                return Err(copy_error("canceled"));
            }
            let sequence =
                dispatch_workbench.prepare_job(&operation_key, &target, payload, policy)?;
            submit_prepared_job(&dispatch_workbench, sequence)
        })
        .await
        .map_err(|_| copy_error("sourceUnavailable"))??;
        if job.is_canceled() {
            let cancel = Arc::clone(&workbench);
            let id = response.job_id.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || cancel.cancel_job(&id)).await;
            return Err(copy_error("canceled"));
        }
        Ok(response)
    }
    .await;
    match terminal {
        Ok(response) => host
            .inner
            .jobs
            .watch_after_copy(workbench, &response, on_event),
        Err(error) => {
            let event = terminal_failure(&job, &error);
            let abandoned = Arc::clone(&workbench);
            let pending = job.clone();
            let _ =
                tauri::async_runtime::spawn_blocking(move || abandoned.abandon_open_copy(&pending))
                    .await;
            crate::performance_capture::recorder().job_settled(workbench.window_id(), job.job_id());
            let _ = on_event.send(event);
        }
    }
}

fn retry_cleanup<R: Runtime>(app: AppHandle<R>, vault: CredentialVaultState) {
    tauri::async_runtime::spawn(async move {
        if let Ok(Some(revision)) = vault.retry_binding_cleanup(&app).await {
            let settings = app.state::<application_settings_runtime::ApplicationSettingsState>();
            let host = app.state::<SelectedHostState>();
            let plugins = app.state::<format_plugin_runtime::FormatPluginRuntime>();
            application_settings_runtime::connections::publish_registry_change(
                &app, &settings, &host, &plugins, revision,
            )
            .await;
        }
    });
}

fn terminal_failure(job: &OpenCopyJob, error: &SelectedHostError) -> FormatJobEvent {
    if job.is_canceled()
        || error
            .operation_failure
            .as_ref()
            .is_some_and(|failure| failure.code == "canceled")
    {
        return FormatJobEvent::Canceled {
            job_id: job.job_id().into(),
            result_available: false,
        };
    }
    let mut event = crate::job_events::host_failure(job.job_id().into(), error);
    if let FormatJobEvent::Failed { code, subject, .. } = &mut event
        && let Some(failure) = &error.operation_failure
    {
        *code = failure.code.clone();
        *subject = Some(failure.subject.clone());
    }
    event
}

pub(super) fn binding_check<R: Runtime>(window: &WebviewWindow<R>) -> CopyBindingCheck {
    let settings = window.state::<application_settings_runtime::ApplicationSettingsState>();
    let sftp = window.state::<crate::credential_vault::sftp::SftpAuthority>();
    let ftps = window.state::<crate::credential_vault::ftps::FtpsAuthority>();
    let host = window.state::<SelectedHostState>();
    let startup = Arc::downgrade(&settings.startup);
    let sftp_observations = Arc::downgrade(&sftp.observations);
    let ftps_observations = Arc::downgrade(&ftps.observations);
    let process = Arc::downgrade(&host.inner.process);
    Arc::new(move |retained: &CopyMount| {
        let startup = startup.upgrade().ok_or(CopyBindingStatus::Revoked)?;
        let process = process.upgrade().ok_or(CopyBindingStatus::Revoked)?;
        let mut startup = startup.blocking_lock_owned();
        let settings = application_settings_runtime::ready_settings(&mut startup)
            .map_err(|_| CopyBindingStatus::Changed)?;
        if settings.is_commit_indeterminate()
            || process.remote_settings_authority_revoked()
            || !settings
                .snapshot()
                .connections()
                .iter()
                .any(|row| row.connection_id == retained.key().connection_id)
        {
            return Err(CopyBindingStatus::Revoked);
        }
        match retained {
            CopyMount::Sftp(retained) => {
                let current = SftpWorkspaceMount::select(
                    settings.snapshot(),
                    &retained.mount_id,
                    Arc::clone(&retained.binding_source),
                )
                .map_err(|_| CopyBindingStatus::Changed)?;
                if current.connection.key.trust_epoch != retained.connection.key.trust_epoch
                    || current.connection.pin != retained.connection.pin
                {
                    return Err(CopyBindingStatus::TrustChanged);
                }
                if !current.same_source(retained) {
                    return Err(CopyBindingStatus::Changed);
                }
                sftp_observations
                    .upgrade()
                    .ok_or(CopyBindingStatus::Revoked)?
                    .authorize(settings.snapshot(), &retained.connection.key)
                    .map_err(copy_binding_status)?;
            }
            CopyMount::Ftps(retained) => {
                let current = FtpsWorkspaceMount::select(
                    settings.snapshot(),
                    &retained.mount_id,
                    Arc::clone(&retained.binding_source),
                )
                .map_err(|_| CopyBindingStatus::Changed)?;
                if current.connection.key.trust_epoch != retained.connection.key.trust_epoch
                    || current.connection.pin != retained.connection.pin
                {
                    return Err(CopyBindingStatus::TrustChanged);
                }
                if !current.same_source(retained) {
                    return Err(CopyBindingStatus::Changed);
                }
                ftps_observations
                    .upgrade()
                    .ok_or(CopyBindingStatus::Revoked)?
                    .authorize(settings.snapshot(), &retained.connection.key)
                    .map_err(copy_binding_status)?;
            }
        }
        Ok(Box::new(startup) as Box<dyn Send>)
    })
}

fn copy_binding_status(reason: StorageFailure) -> CopyBindingStatus {
    match reason {
        StorageFailure::TrustChanged
        | StorageFailure::Ftps(FtpsFailure::CertificateAwaitingReview) => {
            CopyBindingStatus::TrustChanged
        }
        StorageFailure::Revoked => CopyBindingStatus::Revoked,
        _ => CopyBindingStatus::Changed,
    }
}
