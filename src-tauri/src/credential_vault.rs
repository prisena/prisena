//! Process-wide Vault management. Passwords stay in native AppKit sheets.

use crate::application_settings_runtime::vault_settings_owned;
use prisena_core::application_settings::SettingsStartup;
use prisena_core::connection_registry::{ConnectionMutationResponse, PreparedHdfsKeytabMutation};
use prisena_core::host_api::{
    CredentialVaultAction, CredentialVaultMode, CredentialVaultOutcome, CredentialVaultProjection,
    CredentialVaultStateKind,
};
use prisena_credential_vault::{
    MAX_PASSWORD_BYTES, ProtectionMode, VaultError, VaultOwner, VaultState,
};
use prisena_hdfs_auth::NativeHdfsCredential;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WebviewWindow};
use tokio::sync::{Mutex as AsyncMutex, MutexGuard as AsyncMutexGuard};
use zeroize::Zeroizing;

mod binding;
pub(crate) mod ftps;
pub(crate) mod ftps_credential;
mod hdfs;
pub(crate) mod s3;
pub(crate) mod sftp;
pub(crate) mod sftp_credential;

const CHANGED: &str = "prisena://credential-vault/changed";
const DEFAULT_WARNING: &str = "Anyone with a copy of the credential database can decrypt it using Prisena's public default key. Existing tasks keep credentials they already received.";

#[cfg(target_os = "macos")]
pub(crate) enum CredentialVaultReadiness {
    AlreadyUnlocked,
    NewlyUnlocked,
    Canceled,
}

struct VaultAccess {
    directory: Option<PathBuf>,
    owner: Option<VaultOwner>,
    host: crate::SelectedHostState,
}

impl VaultAccess {
    fn open(&mut self) -> Result<&mut VaultOwner, String> {
        if self.owner.is_none() {
            let directory = self
                .directory
                .as_deref()
                .ok_or_else(|| "vaultUnavailable".to_owned())?;
            self.owner = Some(VaultOwner::open(directory).map_err(safe_error)?);
        }
        self.owner
            .as_mut()
            .ok_or_else(|| "vaultUnavailable".to_owned())
    }

    fn projection(&mut self, startup: Option<&SettingsStartup>) -> CredentialVaultProjection {
        self.open()
            .map(|owner| projection_of(owner, startup))
            .unwrap_or(UNAVAILABLE)
    }

    fn set_storage_lock(&self, locked: bool) -> Result<(), String> {
        self.host
            .process()
            .set_storage_vault_locked(locked)
            .map_err(|_| "vaultUnavailable".to_owned())
    }

    fn retire_unowned(&mut self) -> Result<(), String> {
        let fenced = self.set_storage_lock(true);
        self.owner = None;
        fenced
    }
}

#[derive(Clone)]
pub(crate) struct CredentialVaultState {
    access: Arc<Mutex<VaultAccess>>,
    settings: Arc<AsyncMutex<Option<SettingsStartup>>>,
    presentation: Arc<AsyncMutex<()>>,
}

impl CredentialVaultState {
    pub(crate) fn new(
        settings_directory: Option<&Path>,
        settings: Arc<AsyncMutex<Option<SettingsStartup>>>,
        host: crate::SelectedHostState,
    ) -> Self {
        Self {
            access: Arc::new(Mutex::new(VaultAccess {
                directory: settings_directory.map(|path| path.join("credential-vault")),
                owner: None,
                host,
            })),
            settings,
            presentation: Arc::new(AsyncMutex::new(())),
        }
    }

    /// Check an existing Vault before the first Storage Session can start.
    pub(crate) async fn initialize_storage_lock(&self) -> Result<(), String> {
        self.with_access(|access, startup| {
            let missing = access.directory.as_ref().is_some_and(|directory| {
                fs::symlink_metadata(directory)
                    .is_err_and(|error| error.kind() == ErrorKind::NotFound)
            });
            let locked = !missing && blocks_storage_admission(access.projection(startup.as_ref()));
            if !missing
                && !locked
                && let Ok(settings) = crate::application_settings_runtime::ready_settings(startup)
                && let Ok(owner) = access.open()
                && owner.status().state == VaultState::Unlocked
            {
                retry_protocol_binding_cleanup(settings, owner);
            }
            access.set_storage_lock(locked)
        })
        .await
        .map(|_| ())
    }

    /// Retire the cached Vault when Settings recovery loses file ownership.
    /// The caller holds the same Settings guard as all Vault work.
    pub(crate) fn reconcile_settings_owner<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        startup: &AsyncMutexGuard<'_, Option<SettingsStartup>>,
    ) -> Result<(), String> {
        if vault_settings_owned(startup.as_ref()) {
            return Ok(());
        }
        let mut access = self
            .access
            .lock()
            .map_err(|_| "vaultUnavailable".to_owned())?;
        access.retire_unowned()?;
        let _ = app.emit(CHANGED, UNAVAILABLE);
        Ok(())
    }

    pub(crate) fn reserve_presentation(&self) -> Result<tokio::sync::OwnedMutexGuard<()>, String> {
        Arc::clone(&self.presentation)
            .try_lock_owned()
            .map_err(|_| "vaultBusy".to_owned())
    }

    #[cfg(target_os = "macos")]
    pub(crate) async fn unlock_for_credential<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
    ) -> Result<CredentialVaultReadiness, String> {
        self.unlock_for_credential_until(window, std::future::pending())
            .await
    }

    #[cfg(target_os = "macos")]
    pub(crate) async fn unlock_for_credential_until<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        canceled: impl Future<Output = ()> + Send,
    ) -> Result<CredentialVaultReadiness, String> {
        let action = match self.projection().await.state {
            CredentialVaultStateKind::Unlocked => {
                return Ok(CredentialVaultReadiness::AlreadyUnlocked);
            }
            CredentialVaultStateKind::Unavailable => return Err("vaultUnavailable".to_owned()),
            CredentialVaultStateKind::Uninitialized => CredentialVaultAction::Initialize,
            CredentialVaultStateKind::Locked => CredentialVaultAction::Unlock,
        };
        Ok(if self.perform_until(window, action, canceled).await? {
            CredentialVaultReadiness::Canceled
        } else {
            // The caller holds a prepared Settings revision. Retry deferred
            // cleanup after that action settles so this unlock cannot stale it.
            CredentialVaultReadiness::NewlyUnlocked
        })
    }

    pub(crate) async fn commit_hdfs_keytab<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        prepared: PreparedHdfsKeytabMutation,
        credential: NativeHdfsCredential,
        owner_is_live: impl FnMut() -> bool + Send + 'static,
    ) -> Result<(ConnectionMutationResponse, u64), String> {
        self.with_binding_mutation(app, move |access, startup| {
            let settings = crate::application_settings_runtime::ready_settings(startup)?;
            let previous = settings.snapshot().clone();
            let host = access.host.clone();
            let response = hdfs::save(
                settings,
                access.open()?,
                prepared,
                credential,
                owner_is_live,
                |committed| host.reconcile_hdfs_settings(&previous, committed),
            )?;
            Ok((response, settings.snapshot().document_revision()))
        })
        .await?
        .ok_or_else(|| "vaultUnavailable".to_owned())
    }

    pub(crate) async fn retire_connection_credential<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        connection: String,
        binding: String,
    ) -> Result<Option<u64>, String> {
        self.with_binding_mutation(app, move |access, startup| {
            let settings = crate::application_settings_runtime::ready_settings(startup)?;
            binding::complete_cleanup(settings, access.open()?, &connection, &binding)?;
            Ok(settings.snapshot().document_revision())
        })
        .await
    }

    pub(crate) async fn retry_binding_cleanup<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> Result<Option<u64>, String> {
        self.with_binding_mutation(app, |access, startup| {
            let settings = crate::application_settings_runtime::ready_settings(startup)?;
            let owner = access.open()?;
            if owner.status().state != VaultState::Unlocked {
                return Ok(None);
            }
            let before = settings.snapshot().document_revision();
            retry_protocol_binding_cleanup(settings, owner);
            let after = settings.snapshot().document_revision();
            Ok((before != after).then_some(after))
        })
        .await
        .map(Option::flatten)
    }

    async fn with_binding_mutation<R: Runtime, T: Send + 'static>(
        &self,
        app: &AppHandle<R>,
        work: impl FnOnce(&mut VaultAccess, &mut Option<SettingsStartup>) -> Result<T, String>
        + Send
        + 'static,
    ) -> Result<Option<T>, String> {
        let app = app.clone();
        self.with_access(move |access, startup| {
            let outcome = work(access, startup);
            // Publish the settled state under both owner locks, even on error
            // or when the invoking Window no longer awaits the result.
            let _ = app.emit(CHANGED, access.projection(startup.as_ref()));
            outcome
        })
        .await
    }

    async fn with_access<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut VaultAccess, &mut Option<SettingsStartup>) -> Result<T, String>
        + Send
        + 'static,
    ) -> Result<Option<T>, String> {
        let access = Arc::clone(&self.access);
        let settings = Arc::clone(&self.settings);
        tauri::async_runtime::spawn_blocking(move || {
            let mut startup = settings.blocking_lock();
            let mut access = access.lock().map_err(|_| "vaultUnavailable".to_owned())?;
            if !vault_settings_owned(startup.as_ref()) {
                access.retire_unowned()?;
                return Ok(None);
            }
            work(&mut access, &mut startup).map(Some)
        })
        .await
        .map_err(|_| "vaultUnavailable".to_owned())?
    }

    async fn projection(&self) -> CredentialVaultProjection {
        self.with_access(|access, startup| {
            let projection = access.projection(startup.as_ref());
            access.set_storage_lock(blocks_storage_admission(projection))?;
            Ok(projection)
        })
        .await
        .ok()
        .flatten()
        .unwrap_or(UNAVAILABLE)
    }

    async fn with_owner_notified(
        &self,
        work: impl FnOnce(&mut VaultOwner) -> Result<(), VaultError> + Send + 'static,
        notify: impl FnOnce(CredentialVaultProjection) + Send + 'static,
    ) -> Result<(), String> {
        self.with_access(move |access, startup| {
            let owner = access.open()?;
            let result = work(owner).map_err(safe_error);
            let projection = projection_of(owner, startup.as_ref());
            access.set_storage_lock(blocks_storage_admission(projection))?;
            // The blocking producer publishes under its owner lock so a late
            // response or dropped waiter cannot hide or reorder a mutation.
            notify(projection);
            result
        })
        .await?
        .ok_or_else(|| "vaultUnavailable".to_owned())
    }

    async fn update_owner<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        work: impl FnOnce(&mut VaultOwner) -> Result<(), VaultError> + Send + 'static,
    ) -> Result<(), String> {
        let app = window.app_handle().clone();
        self.with_owner_notified(work, move |projection| {
            let _ = app.emit(CHANGED, projection);
        })
        .await
    }

    #[cfg(target_os = "macos")]
    async fn perform<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        action: CredentialVaultAction,
    ) -> Result<bool, String> {
        self.perform_until(window, action, std::future::pending())
            .await
    }

    #[cfg(target_os = "macos")]
    async fn perform_until<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        action: CredentialVaultAction,
        canceled: impl Future<Output = ()> + Send,
    ) -> Result<bool, String> {
        use crate::macos_vault_sheet::{VaultAnswer, VaultPrompt, present};
        tokio::pin!(canceled);
        let status = self.projection().await;
        if status.state == CredentialVaultStateKind::Unavailable {
            return Err("vaultUnavailable".to_owned());
        }
        if matches!(action, CredentialVaultAction::Lock) {
            self.update_owner(window, |v| v.lock()).await?;
            return Ok(false);
        }
        if matches!(action, CredentialVaultAction::RetryCleanup) {
            self.update_owner(window, |v| v.retry_cleanup()).await?;
            return Ok(false);
        }
        if matches!(action, CredentialVaultAction::Reset) {
            let confirm = present(window, VaultPrompt {
                title: "Reset credential storage?",
                message: "Reset archives the old encrypted database. Re-enter saved credentials before using them again. Existing tasks retain credentials they already received. Archived default-key databases remain readable with the public key.",
                fields: vec![], accept: "Archive and reset", alternative: None,
            }).await?;
            if !matches!(confirm, VaultAnswer::Accepted(_)) {
                return Ok(true);
            }
        }
        let creating = matches!(
            action,
            CredentialVaultAction::Initialize | CredentialVaultAction::Reset
        );
        let prompt = match action {
            CredentialVaultAction::Initialize | CredentialVaultAction::Reset => VaultPrompt {
                title: "Protect saved credentials",
                message: "Choose a unique passphrase of at least 12 characters. You will need it after restarting or locking the vault. If you forget it, resetting the vault archives the old database.",
                fields: vec!["Master password", "Confirm password"],
                accept: "Use master password",
                alternative: Some("Use public default key instead"),
            },
            CredentialVaultAction::Unlock => VaultPrompt {
                title: "Unlock credentials",
                message: "Enter the master password to allow new credential use. Local files do not require unlocking.",
                fields: vec!["Master password"],
                accept: "Unlock",
                alternative: None,
            },
            CredentialVaultAction::ChangePassword => VaultPrompt {
                title: "Change master password",
                message: "Verify the current password and enter a new one. Existing tasks are unaffected. Older backups retain their original password.",
                fields: vec!["Current password", "New password", "Confirm password"],
                accept: "Change password",
                alternative: None,
            },
            CredentialVaultAction::EnableMasterPassword => VaultPrompt {
                title: "Enable master password",
                message: "Protect this credential database with a long, unique master password. Already copied default-key databases remain readable.",
                fields: vec!["New password", "Confirm password"],
                accept: "Enable protection",
                alternative: None,
            },
            CredentialVaultAction::UseDefaultKey => VaultPrompt {
                title: "Remove master-password protection",
                message: DEFAULT_WARNING,
                fields: vec!["Current password"],
                accept: "Verify password",
                alternative: None,
            },
            CredentialVaultAction::Lock | CredentialVaultAction::RetryCleanup => unreachable!(),
        };
        let answer = tokio::select! {
            biased;
            () = &mut canceled => return Ok(true),
            answer = present(window, prompt) => answer?,
        };
        match answer {
            VaultAnswer::Canceled => Ok(true),
            VaultAnswer::Alternative if creating => {
                let confirmed = tokio::select! {
                    biased;
                    () = &mut canceled => return Ok(true),
                    confirmed = confirm_default(window) => confirmed?,
                };
                if !confirmed {
                    return Ok(true);
                }
                if matches!(action, CredentialVaultAction::Reset) {
                    self.update_owner(window, |v| v.reset(None)).await?;
                } else {
                    self.update_owner(window, |v| v.initialize(None)).await?;
                }
                Ok(false)
            }
            VaultAnswer::Alternative => Err("vaultInvalidData".to_owned()),
            VaultAnswer::Accepted(mut fields) => {
                match action {
                    CredentialVaultAction::Initialize | CredentialVaultAction::Reset => {
                        let password = confirmed_password(&mut fields, 0, 1)?;
                        if matches!(action, CredentialVaultAction::Reset) {
                            self.update_owner(window, move |v| v.reset(Some(password)))
                                .await?;
                        } else {
                            self.update_owner(window, move |v| v.initialize(Some(password)))
                                .await?;
                        }
                    }
                    CredentialVaultAction::Unlock => {
                        let password = take_password(&mut fields, 0)?;
                        self.update_owner(window, move |v| v.unlock(password))
                            .await?;
                    }
                    CredentialVaultAction::ChangePassword => {
                        let new = confirmed_password(&mut fields, 1, 2)?;
                        let current = take_password(&mut fields, 0)?;
                        self.update_owner(window, move |v| v.change_password(current, new))
                            .await?;
                    }
                    CredentialVaultAction::EnableMasterPassword => {
                        let new = confirmed_password(&mut fields, 0, 1)?;
                        self.update_owner(window, move |v| v.enable_master_password(new))
                            .await?;
                    }
                    CredentialVaultAction::UseDefaultKey => {
                        let current = take_password(&mut fields, 0)?;
                        if !confirm_default(window).await? {
                            return Ok(true);
                        }
                        self.update_owner(window, move |v| v.use_default_key(current))
                            .await?;
                    }
                    CredentialVaultAction::Lock | CredentialVaultAction::RetryCleanup => {
                        unreachable!()
                    }
                }
                Ok(false)
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    async fn perform<R: Runtime>(
        &self,
        _: &WebviewWindow<R>,
        _: CredentialVaultAction,
    ) -> Result<bool, String> {
        Err("vaultSheetUnavailable".to_owned())
    }
}

const UNAVAILABLE: CredentialVaultProjection = CredentialVaultProjection {
    state: CredentialVaultStateKind::Unavailable,
    mode: None,
    cleanup_required: false,
    keytab_cleanup_pending: false,
};

fn blocks_storage_admission(projection: CredentialVaultProjection) -> bool {
    matches!(
        projection.state,
        CredentialVaultStateKind::Locked | CredentialVaultStateKind::Unavailable
    )
}

fn retry_protocol_binding_cleanup(
    settings: &mut prisena_core::application_settings::NativeSettings,
    owner: &mut VaultOwner,
) {
    hdfs::retry_pending(settings, owner);
    s3::retry_pending(settings, owner);
    sftp::retry_pending(settings, owner);
    ftps::retry_pending(settings, owner);
}

fn projection_of(
    owner: &VaultOwner,
    startup: Option<&SettingsStartup>,
) -> CredentialVaultProjection {
    let status = owner.status();
    let keytab_cleanup_pending = match startup {
        Some(SettingsStartup::Ready(settings) | SettingsStartup::FirstRun(settings)) => {
            hdfs::cleanup_pending(settings.snapshot(), owner)
        }
        _ => false,
    };
    CredentialVaultProjection {
        state: match status.state {
            VaultState::Uninitialized => CredentialVaultStateKind::Uninitialized,
            VaultState::Locked if status.mode == Some(ProtectionMode::DefaultKey) => {
                CredentialVaultStateKind::Unavailable
            }
            VaultState::Locked => CredentialVaultStateKind::Locked,
            VaultState::Unlocked => CredentialVaultStateKind::Unlocked,
        },
        mode: status.mode.map(vault_mode),
        cleanup_required: status.cleanup_required,
        keytab_cleanup_pending,
    }
}

#[cfg(target_os = "macos")]
async fn confirm_default<R: Runtime>(window: &WebviewWindow<R>) -> Result<bool, String> {
    use crate::macos_vault_sheet::{VaultAnswer, VaultPrompt, present};
    Ok(matches!(
        present(
            window,
            VaultPrompt {
                title: "Use public default key?",
                message: DEFAULT_WARNING,
                fields: vec![],
                accept: "I understand — use default key",
                alternative: None
            }
        )
        .await?,
        VaultAnswer::Accepted(_)
    ))
}

fn take_password(
    fields: &mut [Zeroizing<String>],
    index: usize,
) -> Result<Zeroizing<Vec<u8>>, String> {
    let value = fields
        .get_mut(index)
        .ok_or_else(|| "vaultInvalidPassword".to_owned())?;
    if value.len() > MAX_PASSWORD_BYTES {
        return Err("vaultInvalidPassword".to_owned());
    }
    let result = Zeroizing::new(value.as_bytes().to_vec());
    use zeroize::Zeroize;
    value.zeroize();
    Ok(result)
}

fn confirmed_password(
    fields: &mut [Zeroizing<String>],
    password: usize,
    confirmation: usize,
) -> Result<Zeroizing<Vec<u8>>, String> {
    if fields.get(password).map(|v| v.as_str()) != fields.get(confirmation).map(|v| v.as_str()) {
        return Err("vaultPasswordMismatch".to_owned());
    }
    if fields
        .get(password)
        .is_none_or(|v| v.len() > MAX_PASSWORD_BYTES || v.chars().count() < 12)
    {
        return Err("vaultInvalidPassword".to_owned());
    }
    take_password(fields, password)
}

fn safe_error(error: VaultError) -> String {
    match error {
        VaultError::InvalidPassword => "vaultInvalidPassword",
        VaultError::Locked => "vaultLocked",
        VaultError::UnlockFailed => "vaultUnlockFailed",
        VaultError::UnsupportedMode => "vaultUnsupportedMode",
        VaultError::AlreadyInitialized => "vaultAlreadyInitialized",
        VaultError::Uninitialized => "vaultUninitialized",
        VaultError::Busy => "vaultBusy",
        VaultError::CleanupRequired => "vaultCleanupRequired",
        VaultError::CommitIndeterminate => "vaultRecoveryRequired",
        VaultError::DuplicateBinding => "vaultBindingConflict",
        VaultError::InvalidBinding
        | VaultError::InvalidPayload
        | VaultError::InvalidSchema
        | VaultError::LimitExceeded => "vaultInvalidData",
        _ => "vaultUnavailable",
    }
    .to_owned()
}

/// The vault crate's protection mode as the engine-free Host names it.
fn vault_mode(mode: ProtectionMode) -> CredentialVaultMode {
    match mode {
        ProtectionMode::MasterPassword => CredentialVaultMode::MasterPassword,
        ProtectionMode::DefaultKey => CredentialVaultMode::DefaultKey,
    }
}

#[tauri::command]
pub(crate) async fn get_credential_vault<R: Runtime>(
    window: WebviewWindow<R>,
    host: State<'_, crate::SelectedHostState>,
    state: State<'_, CredentialVaultState>,
) -> Result<CredentialVaultProjection, String> {
    host.source_workbench(&window)?;
    Ok(state.projection().await)
}

#[tauri::command]
pub(crate) async fn manage_credential_vault<R: Runtime>(
    window: WebviewWindow<R>,
    host: State<'_, crate::SelectedHostState>,
    state: State<'_, CredentialVaultState>,
    action: CredentialVaultAction,
) -> Result<CredentialVaultOutcome, String> {
    host.source_workbench(&window)?;
    let presentation = state.reserve_presentation()?;
    let retries_binding_cleanup = matches!(
        action,
        CredentialVaultAction::Initialize
            | CredentialVaultAction::Unlock
            | CredentialVaultAction::RetryCleanup
    );
    let canceled = state.perform(&window, action).await?;
    if !canceled && retries_binding_cleanup {
        let app = window.app_handle().clone();
        let vault = state.inner().clone();
        tauri::async_runtime::spawn(async move {
            let _presentation = presentation;
            if let Ok(Some(revision)) = vault.retry_binding_cleanup(&app).await {
                let settings =
                    app.state::<crate::application_settings_runtime::ApplicationSettingsState>();
                let host = app.state::<crate::SelectedHostState>();
                let formats = app.state::<crate::format_plugin_runtime::FormatPluginRuntime>();
                crate::application_settings_runtime::connections::publish_registry_change(
                    &app, &settings, &host, &formats, revision,
                )
                .await;
            }
        })
        .await
        .map_err(|_| "vaultUnavailable".to_owned())?;
    }
    Ok(CredentialVaultOutcome {
        canceled,
        vault: state.projection().await,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_core::application_settings::NativeSettings;

    fn fixture_state(directory: &Path) -> CredentialVaultState {
        let settings = Arc::new(AsyncMutex::new(Some(
            NativeSettings::open(directory).unwrap(),
        )));
        CredentialVaultState::new(Some(directory), settings, Default::default())
    }

    async fn own<T: Send + 'static>(
        state: &CredentialVaultState,
        work: impl FnOnce(&mut VaultOwner) -> Result<T, VaultError> + Send + 'static,
    ) -> Result<T, String> {
        state
            .with_access(|access, _| work(access.open()?).map_err(safe_error))
            .await?
            .ok_or_else(|| "vaultUnavailable".to_owned())
    }

    #[tokio::test]
    async fn startup_sweeps_a_staged_ftps_binding_from_an_unlocked_vault() {
        const STAGED: &str = "ftps-static.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        const OTHER: &str = "unmanaged-fixture-record";
        let directory = tempfile::tempdir().unwrap();
        let state = fixture_state(directory.path());
        own(&state, |owner| {
            owner.initialize(None)?;
            let password = ftps_credential::NativeFtpsCredential::password(Zeroizing::new(
                "fixture password".into(),
            ))
            .unwrap();
            owner.insert(STAGED, password.payload())?;
            owner.insert(OTHER, b"unrelated fixture")
        })
        .await
        .unwrap();
        state.initialize_storage_lock().await.unwrap();
        let (removed, retained) = own(&state, |owner| {
            Ok((owner.read(STAGED)?.is_none(), owner.read(OTHER)?.is_some()))
        })
        .await
        .unwrap();
        assert!(removed && retained);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn completed_unlock_notifies_even_when_its_waiter_is_canceled() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let directory = tempfile::tempdir().unwrap();
        let state = fixture_state(directory.path());
        own(&state, |owner| {
            owner.initialize(Some(Zeroizing::new(
                b"synthetic unlock notification password".to_vec(),
            )))
        })
        .await
        .unwrap();
        own(&state, |owner| owner.lock()).await.unwrap();
        let (entered, started) = tokio::sync::oneshot::channel();
        let (release, blocked) = std::sync::mpsc::sync_channel(1);
        let notifications = Arc::new(AtomicUsize::new(0));
        let sent = notifications.clone();
        let unlock_state = state.clone();
        let task = tokio::spawn(async move {
            unlock_state
                .with_owner_notified(
                    move |owner| {
                        let _ = entered.send(());
                        blocked.recv().unwrap();
                        owner.unlock(Zeroizing::new(
                            b"synthetic unlock notification password".to_vec(),
                        ))
                    },
                    move |projection| {
                        assert_eq!(projection.state, CredentialVaultStateKind::Unlocked);
                        sent.fetch_add(1, Ordering::Release);
                    },
                )
                .await
        });
        started.await.unwrap();
        task.abort();
        let _ = task.await;
        release.send(()).unwrap();
        assert_eq!(
            state.projection().await.state,
            CredentialVaultStateKind::Unlocked
        );
        assert_eq!(notifications.load(Ordering::Acquire), 1);
    }

    #[test]
    fn native_password_confirmation_does_not_normalize_or_accept_mismatch() {
        let mut mismatch = vec![
            Zeroizing::new("long password one".into()),
            Zeroizing::new("long password two".into()),
        ];
        assert_eq!(
            confirmed_password(&mut mismatch, 0, 1).unwrap_err(),
            "vaultPasswordMismatch"
        );
        let mut fields = vec![
            Zeroizing::new("  a long password  ".into()),
            Zeroizing::new("  a long password  ".into()),
        ];
        assert_eq!(
            confirmed_password(&mut fields, 0, 1).unwrap().as_slice(),
            b"  a long password  "
        );
        assert!(fields[0].is_empty());
    }

    #[test]
    fn action_wire_rejects_passwords_as_commands() {
        assert!(
            serde_json::from_value::<CredentialVaultAction>(
                serde_json::json!({"action":"unlock","password":"sentinel"})
            )
            .is_err()
        );
        assert!(serde_json::from_str::<CredentialVaultAction>("\"unlock\"").is_ok());
    }

    #[tokio::test]
    async fn opens_lazily_and_refreshes_after_a_second_process_releases_the_owner() {
        let settings = tempfile::tempdir().unwrap();
        let directory = settings.path().join("credential-vault");
        let state = fixture_state(settings.path());
        state.initialize_storage_lock().await.unwrap();
        assert!(!directory.exists());

        let other_owner = VaultOwner::open(&directory).unwrap();
        assert_eq!(
            state.projection().await.state,
            CredentialVaultStateKind::Unavailable
        );
        drop(other_owner);

        let recovered = state.projection().await;
        assert_eq!(recovered.state, CredentialVaultStateKind::Uninitialized);
        assert_eq!(recovered.mode, None);
    }

    #[tokio::test]
    async fn a_cached_vault_cannot_outlive_lost_settings_ownership() {
        let directory = tempfile::tempdir().unwrap();
        let state = fixture_state(directory.path());
        own(&state, |owner| owner.initialize(None)).await.unwrap();
        assert_eq!(
            state.projection().await.state,
            CredentialVaultStateKind::Unlocked
        );

        let mut startup = state.settings.lock().await;
        drop(startup.take());
        let other_settings = NativeSettings::open(directory.path()).unwrap();
        let secondary = NativeSettings::open(directory.path()).unwrap();
        assert!(matches!(secondary, SettingsStartup::SecondProcessLock));
        *startup = Some(secondary);
        drop(startup);

        assert_eq!(
            state
                .with_owner_notified(|_| panic!("lost the Settings owner"), |_| {})
                .await,
            Err("vaultUnavailable".to_owned())
        );
        assert_eq!(state.projection().await, UNAVAILABLE);
        let vault = VaultOwner::open(&directory.path().join("credential-vault")).unwrap();
        assert_eq!(vault.status().state, VaultState::Unlocked);
        drop(other_settings);
    }
}
