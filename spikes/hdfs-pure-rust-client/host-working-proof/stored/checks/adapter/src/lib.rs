//! Compile-only actual owned-vault bridge; no functions are executed.
#![allow(dead_code)]
use prisena_core::connection_registry::{NativeCredentialPayload, NativeCredentialStore, NativeCredentialStoreError};
use prisena_credential_vault::{VaultOwner, VaultError};
use std::sync::{Arc, Mutex};
#[derive(Clone)]
struct CredentialVaultState { owner: Arc<Mutex<Option<VaultOwner>>>, presentation: Arc<tokio::sync::Mutex<()>> }
impl CredentialVaultState {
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

