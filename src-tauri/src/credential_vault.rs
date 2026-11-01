//! Native application-wide vault owner and non-secret command surface.
use prisena_core::connection_registry::{
    NativeCredentialPayload, NativeCredentialStore, NativeCredentialStoreError,
};
use prisena_core::host_api::{
    ConnectionRegistryChanged, CredentialVaultAction, CredentialVaultChanged, CredentialVaultMode,
    CredentialVaultOutcome, CredentialVaultProjection, CredentialVaultStateKind,
};
use prisena_credential_vault::{ProtectionMode, VaultError, VaultOwner, VaultState};
use std::path::Path;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, Runtime, State, WebviewWindow};
use zeroize::Zeroizing;

const CHANGED: &str = "prisena://credential-vault/changed";
const DEFAULT_WARNING: &str = "Anyone who obtains the credential database can decrypt it using the public default key in Prisena's source code. This mode does not protect credentials against theft of the database. Existing tasks will continue using credentials they already received.";

#[derive(Clone)]
pub(crate) struct CredentialVaultState {
    owner: Arc<Mutex<Option<VaultOwner>>>,
    presentation: Arc<tokio::sync::Mutex<()>>,
}

impl CredentialVaultState {
    pub(crate) fn open(directory: &Path) -> Self {
        Self {
            owner: Arc::new(Mutex::new(
                VaultOwner::open(&directory.join("credential-vault")).ok(),
            )),
            presentation: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    #[cfg(test)]
    pub(crate) async fn unlocked_for_test(directory: &Path) -> Self {
        let state = Self::open(directory);
        state
            .with_owner(|owner| {
                owner.initialize(Some(Zeroizing::new(
                    b"synthetic command fixture password".to_vec(),
                )))
            })
            .await
            .unwrap();
        state
    }

    pub(crate) fn unavailable() -> Self {
        Self {
            owner: Arc::new(Mutex::new(None)),
            presentation: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    async fn with_owner<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut VaultOwner) -> Result<T, VaultError> + Send + 'static,
    ) -> Result<T, String> {
        let owner = Arc::clone(&self.owner);
        tauri::async_runtime::spawn_blocking(move || {
            let mut guard = owner.lock().map_err(|_| "vaultUnavailable".to_owned())?;
            let owner = guard
                .as_mut()
                .ok_or_else(|| "vaultUnavailable".to_owned())?;
            f(owner).map_err(safe_error)
        })
        .await
        .map_err(|_| "vaultUnavailable".to_owned())?
    }

    async fn with_owner_notified<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut VaultOwner) -> Result<T, VaultError> + Send + 'static,
        notify: impl FnOnce(CredentialVaultChanged) + Send + 'static,
    ) -> Result<T, String> {
        let owner = self.owner.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let mut guard = owner.lock().map_err(|_| "vaultUnavailable".to_owned())?;
            let owner = guard
                .as_mut()
                .ok_or_else(|| "vaultUnavailable".to_owned())?;
            let result = work(owner).map_err(safe_error);
            let projection = projection_of(owner);
            // The actual producer owns notification, including after its
            // waiter is dropped. Emitting under ownership preserves mutation
            // order; native listeners schedule their vault reads asynchronously.
            notify(CredentialVaultChanged {
                state: projection.state,
                mode: projection.mode,
                cleanup_required: projection.cleanup_required,
                invalidate_checks: false,
            });
            result
        })
        .await
        .map_err(|_| "vaultUnavailable".to_owned())?
    }

    async fn update_owner<R: Runtime, T: Send + 'static>(
        &self,
        window: &WebviewWindow<R>,
        work: impl FnOnce(&mut VaultOwner) -> Result<T, VaultError> + Send + 'static,
    ) -> Result<T, String> {
        let app = window.app_handle().clone();
        self.with_owner_notified(work, move |changed| {
            let _ = app.emit(CHANGED, changed);
        })
        .await
    }

    pub(crate) async fn projection(&self) -> CredentialVaultProjection {
        self.with_owner(|owner| Ok(projection_of(owner)))
            .await
            .unwrap_or(CredentialVaultProjection {
                state: CredentialVaultStateKind::Unavailable,
                mode: None,
                cleanup_required: false,
            })
    }

    pub(crate) fn store(&self) -> NativeCredentialStore {
        let add = self.clone();
        let read = self.clone();
        let delete = self.clone();
        let hdfs_read = Arc::clone(&self.owner);
        NativeCredentialStore::new(
            move |binding, payload| {
                let state = add.clone();
                async move {
                    state
                        .with_owner(move |v| v.insert(&binding, payload.as_bytes()))
                        .await
                        .map_err(store_error)
                }
            },
            move |binding| {
                let state = read.clone();
                async move {
                    let payload = state
                        .with_owner(move |v| v.read(&binding))
                        .await
                        .map_err(store_error)?
                        .ok_or(NativeCredentialStoreError::Missing)?;
                    NativeCredentialPayload::from_zeroizing(payload)
                        .map_err(|_| NativeCredentialStoreError::Misconfigured)
                }
            },
            move |binding| {
                let state = delete.clone();
                async move {
                    state
                        .with_owner(move |v| v.delete(&binding).map(|_| ()))
                        .await
                        .map_err(store_error)
                }
            },
        )
        .with_hdfs_read(move |hold| {
            let owner = Arc::clone(&hdfs_read);
            async move {
                // The real blocking producer, not its awaiting Future, owns the
                // original Binding and payment until its payload is retired.
                tauri::async_runtime::spawn_blocking(move || {
                    let result = (|| {
                        let mut guard = owner
                            .lock()
                            .map_err(|_| NativeCredentialStoreError::Unavailable)?;
                        if !hold.may_read() {
                            return Err(NativeCredentialStoreError::Unavailable);
                        }
                        let vault = guard
                            .as_mut()
                            .ok_or(NativeCredentialStoreError::Unavailable)?;
                        let payload = vault
                            .read(hold.binding_id())
                            .map_err(|error| store_error(safe_error(error)))?
                            .ok_or(NativeCredentialStoreError::Missing)?;
                        NativeCredentialPayload::from_zeroizing(payload)
                            .map_err(|_| NativeCredentialStoreError::Misconfigured)
                    })();
                    hold.complete(result)
                })
                .await
                .map_err(|_| NativeCredentialStoreError::Unavailable)
            }
        })
    }

    pub(crate) async fn ensure_ready<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
    ) -> Result<bool, String> {
        let _guard = self.presentation.lock().await;
        self.ensure_ready_under_guard(window).await
    }

    pub(crate) async fn ensure_ready_for_copy<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        cancellation: &prisena_core::workspace_browser::application::OpenCopyCancellation,
    ) -> Result<(), prisena_core::SelectedHostError> {
        await_copy_unlock(cancellation, self.ensure_ready(window)).await
    }

    /// Serialize a static credential sheet and its stage/settings commit with
    /// resets and protection changes, without holding the registry mutex in UI.
    pub(crate) async fn begin_static_entry<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
    ) -> Result<Option<tokio::sync::OwnedMutexGuard<()>>, String> {
        let guard = Arc::clone(&self.presentation).lock_owned().await;
        if self.ensure_ready_under_guard(window).await? {
            Ok(Some(guard))
        } else {
            Ok(None)
        }
    }

    async fn ensure_ready_under_guard<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
    ) -> Result<bool, String> {
        let status = self.projection().await;
        let action = match status.state {
            CredentialVaultStateKind::Uninitialized => CredentialVaultAction::Initialize,
            CredentialVaultStateKind::Locked => CredentialVaultAction::Unlock,
            CredentialVaultStateKind::Unlocked => return Ok(true),
            CredentialVaultStateKind::Unavailable => return Err("vaultUnavailable".to_owned()),
        };
        let outcome = self.perform(window, action).await;
        outcome.map(|canceled| !canceled)
    }

    async fn emit<R: Runtime>(&self, window: &WebviewWindow<R>, invalidate_checks: bool) {
        let projection = self.projection().await;
        let _ = window.app_handle().emit(
            CHANGED,
            CredentialVaultChanged {
                state: projection.state,
                mode: projection.mode,
                cleanup_required: projection.cleanup_required,
                invalidate_checks,
            },
        );
    }

    #[cfg(target_os = "macos")]
    async fn perform<R: Runtime>(
        &self,
        window: &WebviewWindow<R>,
        action: CredentialVaultAction,
    ) -> Result<bool, String> {
        use crate::macos_vault_sheet::{VaultAnswer, VaultPrompt, present};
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
                message: "The old database will be archived, not decrypted. All saved credentials must be entered again. Connection addresses remain. Existing tasks retain credentials they already received. Archived default-key databases remain decryptable with the public key.",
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
                message: "Choose a master password. It is required after restart or manual lock. A forgotten password cannot recover saved credentials. Use a long, unique passphrase (at least 12 characters).",
                fields: vec!["Master password", "Confirm password"],
                accept: "Use master password",
                alternative: Some("Skip: use default key"),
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
        match present(window, prompt).await? {
            VaultAnswer::Canceled => Ok(true),
            VaultAnswer::Alternative if creating => {
                if !confirm_default(window).await? {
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

fn projection_of(owner: &VaultOwner) -> CredentialVaultProjection {
    let status = owner.status();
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
    }
}

async fn await_copy_unlock(
    cancellation: &prisena_core::workspace_browser::application::OpenCopyCancellation,
    ready: impl std::future::Future<Output = Result<bool, String>>,
) -> Result<(), prisena_core::SelectedHostError> {
    tokio::pin!(ready);
    tokio::select! {
        biased;
        _ = cancellation.stopped() => Err(cancellation.failure().unwrap_or_else(|| copy_unlock_error("canceled"))),
        ready = &mut ready => match ready {
            Ok(true) => Ok(()), Ok(false) => Err(copy_unlock_error("vaultCanceled")),
            Err(_) => Err(copy_unlock_error("credentialUnavailable")),
        },
    }
}

pub(crate) fn copy_unlock_error(code: &str) -> prisena_core::SelectedHostError {
    prisena_core::SelectedHostError {
        code: prisena_core::SelectedHostErrorCode::InvalidAuthority,
        subject: "capturedCopy".into(),
        operation_failure: Some(prisena_format_plugin_host::contract::OperationFailureV1 {
            code: code.into(),
            subject: "capturedCopy".into(),
            diagnostic: None,
            detail_omitted: false,
        }),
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
        .is_none_or(|v| v.chars().count() < 12 || v.len() > 1024)
    {
        return Err("vaultInvalidPassword".to_owned());
    }
    take_password(fields, password)
}

fn store_error(code: String) -> NativeCredentialStoreError {
    match code.as_str() {
        "vaultLocked" | "vaultUninitialized" => NativeCredentialStoreError::Locked,
        "vaultBindingConflict" => NativeCredentialStoreError::Duplicate,
        "vaultInvalidData" => NativeCredentialStoreError::Misconfigured,
        _ => NativeCredentialStoreError::Unavailable,
    }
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
pub(crate) async fn get_credential_vault(
    state: State<'_, CredentialVaultState>,
) -> Result<CredentialVaultProjection, String> {
    Ok(state.projection().await)
}

#[tauri::command]
pub(crate) async fn manage_credential_vault<R: Runtime>(
    window: WebviewWindow<R>,
    state: State<'_, CredentialVaultState>,
    action: CredentialVaultAction,
) -> Result<CredentialVaultOutcome, String> {
    let _guard = state
        .presentation
        .try_lock()
        .map_err(|_| "vaultBusy".to_owned())?;
    let result = state.perform(&window, action).await;
    state.emit(&window, true).await;
    // Also refresh per-Connection availability without exposing any credential.
    let registry = window.state::<crate::connection_runtime::ApplicationRegistryState>();
    if let Ok((revision, _)) = registry.worker_job_policy().await {
        let _ = window.app_handle().emit(
            "prisena://connection-registry/changed",
            ConnectionRegistryChanged {
                document_revision: revision,
            },
        );
    }
    Ok(CredentialVaultOutcome {
        canceled: result?,
        vault: state.projection().await,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn completed_unlock_notifies_even_when_its_waiter_is_canceled() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let directory = tempfile::tempdir().unwrap();
        let state = CredentialVaultState::open(directory.path());
        state
            .with_owner(|owner| {
                owner.initialize(Some(Zeroizing::new(
                    b"synthetic unlock notification password".to_vec(),
                )))
            })
            .await
            .unwrap();
        state.with_owner(|owner| owner.lock()).await.unwrap();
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
    async fn native_adapter_stops_new_reads_without_changing_issued_payloads() {
        use prisena_core::application_settings::{
            Addressing, ConnectionEndpoint, NativeSettings, SettingsStartup, TransportSecurity,
        };
        use prisena_core::connection_registry::{
            ConnectionAuthority, ConnectionAvailability, ConnectionChangeIntent,
            CredentialSourceIntent, NativeStaticCredential, NativeStaticCredentialPresenter,
            NativeStaticCredentialPromptOutcome,
        };
        let directory = tempfile::tempdir().unwrap();
        let state = CredentialVaultState::open(directory.path());
        state
            .with_owner(|v| {
                v.initialize(Some(Zeroizing::new(
                    b"synthetic native adapter password".to_vec(),
                )))
            })
            .await
            .unwrap();
        let settings_dir = directory.path().join("settings");
        let SettingsStartup::FirstRun(settings) = NativeSettings::open(&settings_dir).unwrap()
        else {
            panic!("expected empty test settings")
        };
        let mut authority =
            ConnectionAuthority::new_with_native_credential_store(settings, state.store());
        authority
            .apply_with_native_static_handoff(
                ConnectionChangeIntent::CreateConnection {
                    expected_document_revision: authority.snapshot().document_revision,
                    display_name: "Synthetic native integration".into(),
                    presentation_order: 0,
                    endpoint: ConnectionEndpoint::AwsRegional {
                        region: "us-east-1".into(),
                    },
                    addressing: Addressing::PathStyle,
                    transport: TransportSecurity::HttpsSystemTrust,
                    credential_source: CredentialSourceIntent::VaultStatic,
                },
                NativeStaticCredentialPresenter::new(|| async {
                    Ok(NativeStaticCredentialPromptOutcome::Submitted(
                        NativeStaticCredential::new(
                            "SYNTHETIC_ACCESS".into(),
                            "SYNTHETIC_NATIVE_ONLY".into(),
                            None,
                        )
                        .unwrap(),
                    ))
                }),
            )
            .await
            .unwrap();
        let connection = authority.snapshot().connections.remove(0);
        assert_eq!(
            authority
                .check_current(&connection.connection_id, &connection.connection_revision)
                .await
                .unwrap()
                .availability,
            ConnectionAvailability::Ready
        );
        let binding = connection.credential_binding_id.clone();
        let issued = state
            .with_owner(move |v| v.read(&binding))
            .await
            .unwrap()
            .unwrap();
        state.with_owner(|v| v.lock()).await.unwrap();
        assert_eq!(
            state.projection().await.state,
            CredentialVaultStateKind::Locked
        );
        assert_eq!(
            authority
                .check_current(&connection.connection_id, &connection.connection_revision)
                .await
                .unwrap()
                .availability,
            ConnectionAvailability::Locked
        );
        assert!(
            issued
                .windows(b"SYNTHETIC_NATIVE_ONLY".len())
                .any(|w| w == b"SYNTHETIC_NATIVE_ONLY")
        );
        state
            .with_owner(|v| {
                v.unlock(Zeroizing::new(
                    b"synthetic native adapter password".to_vec(),
                ))
            })
            .await
            .unwrap();
        assert_eq!(
            authority
                .check_current(&connection.connection_id, &connection.connection_revision)
                .await
                .unwrap()
                .availability,
            ConnectionAvailability::Ready
        );
        let encoded = serde_json::to_string(&state.projection().await).unwrap();
        assert!(!encoded.contains("synthetic"));
        assert!(!encoded.contains("SYNTHETIC_NATIVE_ONLY"));
    }

    #[tokio::test]
    async fn credential_entry_guard_excludes_reset_until_settings_commit_finishes() {
        let directory = tempfile::tempdir().unwrap();
        let state = CredentialVaultState::open(directory.path());
        let guard = Arc::clone(&state.presentation).lock_owned().await;
        let other_window = state.clone();
        assert!(other_window.presentation.try_lock().is_err());
        drop(guard);
        assert!(other_window.presentation.try_lock().is_ok());
    }
    #[tokio::test]
    async fn copy_unlock_cancellation_drops_the_prompt_and_returns_presentation_ownership() {
        use prisena_core::workspace_browser::application::OpenCopyCancellation;
        use std::sync::atomic::{AtomicBool, Ordering};
        struct Prompt(Arc<AtomicBool>);
        impl Drop for Prompt {
            fn drop(&mut self) {
                self.0.store(true, Ordering::Release);
            }
        }
        let presentation = Arc::new(tokio::sync::Mutex::new(()));
        let dropped = Arc::new(AtomicBool::new(false));
        let cancellation = OpenCopyCancellation::default();
        let stop = cancellation.clone();
        let observed = dropped.clone();
        let owned = presentation.clone();
        let (shown, shown_rx) = tokio::sync::oneshot::channel();
        let unlock = tokio::spawn(async move {
            await_copy_unlock(&stop, async move {
                let _ownership = owned.lock().await;
                let _prompt = Prompt(observed);
                let _ = shown.send(());
                std::future::pending::<Result<bool, String>>().await
            })
            .await
        });
        shown_rx.await.unwrap();
        assert!(presentation.try_lock().is_err());
        cancellation.cancel();
        let failure = unlock
            .await
            .unwrap()
            .unwrap_err()
            .operation_failure
            .unwrap();
        assert_eq!(failure.code, "canceled");
        assert_eq!(failure.subject, "capturedCopy");
        assert!(dropped.load(Ordering::Acquire));
        assert!(presentation.try_lock().is_ok());
    }

    #[tokio::test]
    async fn copy_unlock_user_cancel_has_the_specific_failure_code() {
        let failure = await_copy_unlock(&Default::default(), async { Ok(false) })
            .await
            .unwrap_err()
            .operation_failure
            .unwrap();
        assert_eq!(failure.code, "vaultCanceled");
        assert_eq!(failure.subject, "capturedCopy");
        assert!(failure.diagnostic.is_none());
        assert!(
            await_copy_unlock(&Default::default(), async { Ok(true) })
                .await
                .is_ok()
        );
    }
}
