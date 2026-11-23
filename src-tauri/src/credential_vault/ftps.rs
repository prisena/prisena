//! Exact native FTPS Settings and Vault acquisition for the bounded backend.

use std::sync::{Arc, Mutex, Weak};

use prisena_core::application_settings::{NativeSettings, SettingsSnapshot, SettingsStartup};
use prisena_core::connection_registry::{
    ConnectionMutationResponse, FTPS_CREDENTIAL_BINDING_PREFIX, FtpsConnectionCheck,
    FtpsConnectionCheckScope, FtpsTrustChanged, PreparedFtpsCredentialMutation,
};
use prisena_core::ftps_certificate::FtpsCertificateObservations;
use prisena_core::workspace_root::{
    CertificateDecision, FtpsBindingSource, FtpsConnectionBinding, FtpsPassword,
    ObservedCertificate, StorageFailure, StorageSessionKey,
};
use prisena_credential_vault::{VaultError, VaultOwner};
use tauri::{AppHandle, Emitter, Runtime};
use tokio::sync::Mutex as AsyncMutex;

use crate::application_settings_runtime::{connections::mutation_error, ready_settings};

use super::binding::{complete_cleanup, managed_binding, sweep_staged, try_remove_unreferenced};
use super::ftps_credential::{NativeFtpsCredential, decode_ftps_password};
use super::sftp::unix_now_ms;
use super::{CredentialVaultState, VaultAccess, safe_error};

pub(crate) const TRUST_CHANGED_EVENT: &str = "ftps-trust-changed";

#[derive(Clone)]
pub(crate) struct FtpsAuthority {
    pub observations: Arc<FtpsCertificateObservations>,
    pub source: Arc<dyn FtpsBindingSource>,
}

struct VaultFtpsCredentials {
    settings: Weak<AsyncMutex<Option<SettingsStartup>>>,
    vault: Weak<Mutex<VaultAccess>>,
    observations: Arc<FtpsCertificateObservations>,
}

impl CredentialVaultState {
    pub(crate) async fn check_saved_ftps(
        &self,
        connection_id: String,
        expected_document_revision: u64,
        owner_is_live: impl Fn() -> bool + Send + 'static,
    ) -> Result<FtpsConnectionCheck, String> {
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
            let binding = FtpsConnectionBinding::select(settings.snapshot(), &connection_id)
                .map_err(|_| "unsupportedConnectionProtocol".to_owned())?;
            let credential_readable = access
                .open()
                .ok()
                .and_then(|vault| vault.read(&binding.key.credential_binding).ok().flatten())
                .is_some_and(|bytes| decode_ftps_password(&bytes).is_ok());
            if !owner_is_live() {
                return Err("connectionOwnerUnavailable".to_owned());
            }
            Ok(FtpsConnectionCheck {
                connection_id,
                connection_revision: binding.key.connection_revision,
                scope: FtpsConnectionCheckScope::LocalConstructionOnly,
                credential_readable,
            })
        })
        .await?
        .ok_or_else(|| "vaultUnavailable".to_owned())
    }

    pub(crate) fn ftps_authority<R: Runtime>(&self, app: AppHandle<R>) -> FtpsAuthority {
        let observations = FtpsCertificateObservations::new();
        observations.set_notifier(Arc::new(move || {
            let _ = app.emit(TRUST_CHANGED_EVENT, FtpsTrustChanged {});
        }));
        let source = Arc::new(VaultFtpsCredentials {
            settings: Arc::downgrade(&self.settings),
            vault: Arc::downgrade(&self.access),
            observations: Arc::clone(&observations),
        });
        FtpsAuthority {
            observations,
            source,
        }
    }

    pub(crate) async fn commit_ftps_credential<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        prepared: PreparedFtpsCredentialMutation,
        credential: NativeFtpsCredential,
        observations: Arc<FtpsCertificateObservations>,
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
                    host.reconcile_ftps_settings(&previous, current);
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
    prepared: PreparedFtpsCredentialMutation,
    credential: NativeFtpsCredential,
    owner_is_live: impl Fn() -> bool,
    committed: impl FnOnce(&SettingsSnapshot),
) -> Result<ConnectionMutationResponse, String> {
    prepared.ensure_current(settings).map_err(mutation_error)?;
    if !owner_is_live() {
        return Err("connectionOwnerUnavailable".to_owned());
    }
    let binding = prepared.binding_id().to_owned();
    let previous = prepared.previous_vault_binding().map(str::to_owned);
    let _ = sweep_staged(settings, vault, FTPS_CREDENTIAL_BINDING_PREFIX);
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

impl FtpsBindingSource for VaultFtpsCredentials {
    fn authorize_connect(
        &self,
        key: &StorageSessionKey,
        expected_pin: Option<[u8; 32]>,
    ) -> Result<(), StorageFailure> {
        let settings = self.settings.upgrade().ok_or(StorageFailure::Revoked)?;
        let mut startup = settings.blocking_lock();
        let settings = ready_settings(&mut startup).map_err(|_| StorageFailure::Revoked)?;
        if settings.is_commit_indeterminate() {
            return Err(StorageFailure::Revoked);
        }
        let binding = self.observations.authorize(settings.snapshot(), key)?;
        if binding.pin != expected_pin {
            return Err(StorageFailure::Revoked);
        }
        Ok(())
    }

    fn acquire(&self, key: &StorageSessionKey) -> Result<FtpsPassword, StorageFailure> {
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
        let pin = binding.pin.ok_or(StorageFailure::Revoked)?;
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
            .map_err(|error| match error {
                VaultError::Locked => {
                    StorageFailure::Ftps(prisena_core::workspace_root::FtpsFailure::VaultLocked)
                }
                _ => StorageFailure::CredentialUnavailable,
            })?
            .ok_or(StorageFailure::CredentialUnavailable)?;
        let password =
            decode_ftps_password(&payload).map_err(|_| StorageFailure::CredentialUnavailable)?;
        FtpsPassword::new(password, pin)
    }

    fn observe_certificate(
        &self,
        key: &StorageSessionKey,
        observed: ObservedCertificate,
        decision: CertificateDecision,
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

pub(super) fn retry_pending(settings: &mut NativeSettings, vault: &mut VaultOwner) {
    let _ = sweep_staged(settings, vault, FTPS_CREDENTIAL_BINDING_PREFIX);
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
    managed_binding(binding, FTPS_CREDENTIAL_BINDING_PREFIX)
        || snapshot
            .connections()
            .iter()
            .any(|record| record.connection_id == connection && record.access.ftps().is_some())
        || vault
            .read(binding)
            .is_ok_and(|payload| payload.is_some_and(|payload| payload.starts_with(b"PFTP")))
}
