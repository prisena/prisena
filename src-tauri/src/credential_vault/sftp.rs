//! Exact native SFTP Settings and Vault acquisition for the bounded backend.

use std::sync::{Arc, Mutex, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use prisena_core::application_settings::{NativeSettings, SettingsSnapshot, SettingsStartup};
use prisena_core::connection_registry::{
    ConnectionMutationResponse, PreparedSftpCredentialMutation, SFTP_CREDENTIAL_BINDING_PREFIX,
    SftpConnectionCheck, SftpConnectionCheckScope, SftpTrustChanged,
};
use prisena_core::sftp_host_key::SftpHostKeyObservations;
use prisena_core::workspace_root::{
    HostKeyDecision, ObservedHostKey, SftpBindingSource, SftpConnectionBinding, SftpSecret,
    StorageFailure, StorageSessionKey, inspect_sftp_key,
};
use prisena_credential_vault::VaultOwner;
use tauri::{AppHandle, Emitter, Runtime};
use tokio::sync::Mutex as AsyncMutex;

use crate::application_settings_runtime::{connections::mutation_error, ready_settings};

use super::binding::{complete_cleanup, managed_binding, sweep_staged, try_remove_unreferenced};
use super::sftp_credential::{NativeSftpCredential, decode_sftp_secret};
use super::{CredentialVaultState, VaultAccess, safe_error};

pub(crate) const TRUST_CHANGED_EVENT: &str = "sftp-trust-changed";

pub(crate) struct SftpAuthority {
    pub observations: Arc<SftpHostKeyObservations>,
    pub source: Arc<dyn SftpBindingSource>,
}

struct VaultSftpCredentials {
    settings: Weak<AsyncMutex<Option<SettingsStartup>>>,
    vault: Weak<Mutex<VaultAccess>>,
    observations: Arc<SftpHostKeyObservations>,
}

impl CredentialVaultState {
    pub(crate) async fn check_saved_sftp(
        &self,
        connection_id: String,
        expected_document_revision: u64,
        owner_is_live: impl Fn() -> bool + Send + 'static,
    ) -> Result<SftpConnectionCheck, String> {
        self.with_access(move |access, startup| {
            let settings = ready_settings(startup)?;
            if settings.is_commit_indeterminate()
                || access.host.process().remote_settings_authority_revoked()
            {
                return Err("connectionCommitIndeterminate".to_owned());
            }
            if settings.snapshot().document_revision() != expected_document_revision {
                return Err("staleSettingsDocumentRevision".to_owned());
            }
            if !owner_is_live() {
                return Err("connectionOwnerUnavailable".to_owned());
            }
            let binding = SftpConnectionBinding::select(settings.snapshot(), &connection_id)
                .map_err(|_| "unsupportedConnectionProtocol".to_owned())?;
            let credential_readable = access
                .open()
                .ok()
                .and_then(|vault| vault.read(&binding.key.credential_binding).ok().flatten())
                .and_then(|bytes| {
                    decode_sftp_secret(binding.configuration.authentication(), &bytes).ok()
                })
                .is_some_and(|secret| match secret {
                    SftpSecret::Password(_) => true,
                    SftpSecret::PrivateKey { openssh, .. } => inspect_sftp_key(&openssh).is_ok(),
                });
            if !owner_is_live() {
                return Err("connectionOwnerUnavailable".to_owned());
            }
            Ok(SftpConnectionCheck {
                connection_id,
                connection_revision: binding.key.connection_revision,
                scope: SftpConnectionCheckScope::LocalConstructionOnly,
                credential_readable,
            })
        })
        .await?
        .ok_or_else(|| "vaultUnavailable".to_owned())
    }

    pub(crate) fn sftp_authority<R: Runtime>(&self, app: AppHandle<R>) -> SftpAuthority {
        let observations = SftpHostKeyObservations::new();
        observations.set_notifier(Arc::new(move || {
            let _ = app.emit(TRUST_CHANGED_EVENT, SftpTrustChanged {});
        }));
        let source = Arc::new(VaultSftpCredentials {
            settings: Arc::downgrade(&self.settings),
            vault: Arc::downgrade(&self.access),
            observations: Arc::clone(&observations),
        });
        SftpAuthority {
            observations,
            source,
        }
    }

    pub(crate) async fn commit_sftp_credential<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        prepared: PreparedSftpCredentialMutation,
        credential: NativeSftpCredential,
        observations: Arc<SftpHostKeyObservations>,
        owner_is_live: impl Fn() -> bool + Send + 'static,
    ) -> Result<(ConnectionMutationResponse, u64), String> {
        self.with_binding_mutation(app, move |access, startup| {
            let settings = ready_settings(startup)?;
            let previous = settings.snapshot().clone();
            let host = access.host.clone();
            let response = save(
                settings,
                access.open()?,
                prepared,
                credential,
                owner_is_live,
                |current| {
                    host.reconcile_sftp_settings(&previous, current);
                    observations.sync_settings(current);
                },
            )?;
            Ok((response, settings.snapshot().document_revision()))
        })
        .await?
        .ok_or_else(|| "vaultUnavailable".to_owned())
    }
}

fn save(
    settings: &mut NativeSettings,
    vault: &mut VaultOwner,
    prepared: PreparedSftpCredentialMutation,
    credential: NativeSftpCredential,
    owner_is_live: impl Fn() -> bool,
    committed: impl FnOnce(&SettingsSnapshot),
) -> Result<ConnectionMutationResponse, String> {
    prepared.ensure_current(settings).map_err(mutation_error)?;
    if credential.method() != prepared.configuration().authentication() {
        return Err("sftpCredentialInvalid".to_owned());
    }
    if !owner_is_live() {
        return Err("connectionOwnerUnavailable".to_owned());
    }
    let binding = prepared.binding_id().to_owned();
    let previous = prepared.previous_vault_binding().map(str::to_owned);
    let _ = sweep_staged(settings, vault, SFTP_CREDENTIAL_BINDING_PREFIX);
    if !owner_is_live() {
        return Err("connectionOwnerUnavailable".to_owned());
    }
    vault
        .insert(&binding, credential.payload())
        .map_err(safe_error)?;
    drop(credential);
    if !owner_is_live() {
        try_remove_unreferenced(settings, vault, &binding);
        return Err("connectionOwnerUnavailable".to_owned());
    }
    let outcome = match prepared.commit(settings) {
        Ok(outcome) => outcome,
        Err(error) => {
            try_remove_unreferenced(settings, vault, &binding);
            return Err(mutation_error(error));
        }
    };
    committed(settings.snapshot());
    if let Some(previous) = previous {
        let _ = complete_cleanup(settings, vault, &outcome.connection_id, &previous);
    }
    Ok(outcome)
}

impl SftpBindingSource for VaultSftpCredentials {
    fn authorize_connect(&self, key: &StorageSessionKey) -> Result<(), StorageFailure> {
        let settings = self.settings.upgrade().ok_or(StorageFailure::Revoked)?;
        let mut startup = settings.blocking_lock();
        let settings = ready_settings(&mut startup).map_err(|_| StorageFailure::Revoked)?;
        if settings.is_commit_indeterminate() {
            return Err(StorageFailure::Revoked);
        }
        self.observations.authorize(settings.snapshot(), key)?;
        Ok(())
    }

    fn acquire(&self, key: &StorageSessionKey) -> Result<SftpSecret, StorageFailure> {
        let settings = self
            .settings
            .upgrade()
            .ok_or(StorageFailure::CredentialUnavailable)?;
        let mut startup = settings.blocking_lock();
        let settings =
            ready_settings(&mut startup).map_err(|_| StorageFailure::CredentialUnavailable)?;
        if settings.is_commit_indeterminate() {
            return Err(StorageFailure::Revoked);
        }
        let binding = self.observations.authorize(settings.snapshot(), key)?;
        let vault = self
            .vault
            .upgrade()
            .ok_or(StorageFailure::CredentialUnavailable)?;
        let mut access = vault
            .lock()
            .map_err(|_| StorageFailure::CredentialUnavailable)?;
        if access.host.process().remote_settings_authority_revoked() {
            return Err(StorageFailure::Revoked);
        }
        let payload = access
            .open()
            .map_err(|_| StorageFailure::CredentialUnavailable)?
            .read(&key.credential_binding)
            .map_err(|_| StorageFailure::CredentialUnavailable)?
            .ok_or(StorageFailure::CredentialUnavailable)?;
        decode_sftp_secret(binding.configuration.authentication(), &payload)
            .map_err(|_| StorageFailure::CredentialUnavailable)
    }

    fn observe_host_key(
        &self,
        key: &StorageSessionKey,
        observed: ObservedHostKey,
        decision: HostKeyDecision,
    ) -> Result<(), StorageFailure> {
        let settings = self.settings.upgrade().ok_or(StorageFailure::Revoked)?;
        let mut startup = settings.blocking_lock();
        let settings = ready_settings(&mut startup).map_err(|_| StorageFailure::Revoked)?;
        if settings.is_commit_indeterminate() {
            return Err(StorageFailure::Revoked);
        }
        self.observations
            .report(settings.snapshot(), key, observed, decision, unix_now_ms()?)
    }
}

pub(crate) fn unix_now_ms() -> Result<u64, StorageFailure> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| StorageFailure::Internal)?;
    u64::try_from(duration.as_millis()).map_err(|_| StorageFailure::Internal)
}

pub(super) fn retry_pending(settings: &mut NativeSettings, vault: &mut VaultOwner) {
    let _ = sweep_staged(settings, vault, SFTP_CREDENTIAL_BINDING_PREFIX);
    let obligations: Vec<_> = settings
        .snapshot()
        .credential_cleanup_obligations()
        .filter(|(connection, binding)| {
            cleanup_candidate(settings.snapshot(), vault, connection, binding)
        })
        .map(|(connection, binding)| (connection.to_owned(), binding.to_owned()))
        .collect();
    for (connection, binding) in obligations {
        let _ = complete_cleanup(settings, vault, &connection, &binding);
    }
}

fn cleanup_candidate(
    snapshot: &prisena_core::application_settings::SettingsSnapshot,
    vault: &VaultOwner,
    connection: &str,
    binding: &str,
) -> bool {
    managed_binding(binding, SFTP_CREDENTIAL_BINDING_PREFIX)
        || snapshot
            .connections()
            .iter()
            .any(|record| record.connection_id == connection && record.access.sftp().is_some())
        || vault
            .read(binding)
            .is_ok_and(|payload| payload.is_some_and(|payload| payload.starts_with(b"PSSH")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_core::connection_registry::{
        ConnectionMutation, ConnectionMutationRequest, prepare_sftp_credential_mutation,
    };
    use prisena_core::workspace_root::{SftpAuthenticationMethodV1, SftpConnectionSettingsV1};
    use zeroize::Zeroizing;

    #[test]
    fn native_vault_refuses_locked_and_replaced_sftp_bindings() {
        let directory = tempfile::tempdir().unwrap();
        let initial = NativeSettings::open(directory.path()).unwrap();
        let state = CredentialVaultState::new(
            Some(directory.path()),
            Arc::new(AsyncMutex::new(Some(initial))),
            Default::default(),
        );
        let source = VaultSftpCredentials {
            settings: Arc::downgrade(&state.settings),
            vault: Arc::downgrade(&state.access),
            observations: SftpHostKeyObservations::new(),
        };
        let config = SftpConnectionSettingsV1::new(
            "127.0.0.1",
            22,
            "fixture",
            SftpAuthenticationMethodV1::Password,
        )
        .unwrap();
        let key = {
            let mut startup = state.settings.blocking_lock();
            let settings = ready_settings(&mut startup).unwrap();
            let mut access = state.access.lock().unwrap();
            access
                .open()
                .unwrap()
                .initialize(Some(Zeroizing::new(b"disposable vault password".to_vec())))
                .unwrap();
            let prepared = prepare_sftp_credential_mutation(
                settings,
                ConnectionMutationRequest {
                    expected_document_revision: 0,
                    mutation: ConnectionMutation::CreateSftpConnection {
                        display_name: "SFTP fixture".into(),
                        config: config.clone(),
                    },
                },
            )
            .unwrap();
            let saved = save(
                settings,
                access.open().unwrap(),
                prepared,
                NativeSftpCredential::password(Zeroizing::new("fixture password".into())).unwrap(),
                || true,
                |_| {},
            )
            .unwrap();
            SftpConnectionBinding::select(settings.snapshot(), &saved.connection_id)
                .unwrap()
                .key
        };
        assert!(
            matches!(source.acquire(&key), Ok(SftpSecret::Password(password)) if password.as_str() == "fixture password")
        );
        state.access.lock().unwrap().open().unwrap().lock().unwrap();
        assert!(matches!(
            source.acquire(&key),
            Err(StorageFailure::CredentialUnavailable)
        ));

        let next = {
            let mut startup = state.settings.blocking_lock();
            let settings = ready_settings(&mut startup).unwrap();
            let mut access = state.access.lock().unwrap();
            access
                .open()
                .unwrap()
                .unlock(Zeroizing::new(b"disposable vault password".to_vec()))
                .unwrap();
            let prepared = prepare_sftp_credential_mutation(
                settings,
                ConnectionMutationRequest {
                    expected_document_revision: settings.snapshot().document_revision(),
                    mutation: ConnectionMutation::UpdateSftpConnection {
                        connection_id: key.connection_id.clone(),
                        expected_connection_revision: key.connection_revision.clone(),
                        display_name: "SFTP fixture".into(),
                        config,
                    },
                },
            )
            .unwrap();
            let saved = save(
                settings,
                access.open().unwrap(),
                prepared,
                NativeSftpCredential::password(Zeroizing::new("replacement password".into()))
                    .unwrap(),
                || true,
                |_| {},
            )
            .unwrap();
            assert!(
                access
                    .open()
                    .unwrap()
                    .read(&key.credential_binding)
                    .unwrap()
                    .is_none()
            );
            SftpConnectionBinding::select(settings.snapshot(), &saved.connection_id)
                .unwrap()
                .key
        };
        assert!(matches!(source.acquire(&key), Err(StorageFailure::Revoked)));
        assert!(
            matches!(source.acquire(&next), Ok(SftpSecret::Password(password)) if password.as_str() == "replacement password")
        );
    }
}
