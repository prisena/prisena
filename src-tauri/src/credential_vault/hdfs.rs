//! The Settings-owned transaction for native keytab storage.

use std::sync::{Arc, Mutex, Weak};

use prisena_core::application_settings::{
    ConnectionAccess, NativeSettings, SettingsMutation, SettingsSnapshot, SettingsStartup,
};
use prisena_core::connection_registry::{
    ConnectionMutationResponse, HDFS_KEYTAB_BINDING_PREFIX, PreparedHdfsKeytabMutation,
};
use prisena_core::hdfs_settings::HdfsConnectionConfigV2;
use prisena_core::workspace_root::{
    HdfsConnectionBinding, HdfsKeytabSource, HdfsVaultKeytab, StorageFailure, StorageSessionKey,
};
use prisena_credential_vault::VaultOwner;
use prisena_hdfs_auth::NativeHdfsCredential;
use tokio::sync::Mutex as AsyncMutex;

use crate::application_settings_runtime::connections::mutation_error;
use crate::application_settings_runtime::ready_settings;

use super::{CredentialVaultState, VaultAccess, safe_error};

struct VaultHdfsKeytabs {
    settings: Weak<AsyncMutex<Option<SettingsStartup>>>,
    vault: Weak<Mutex<VaultAccess>>,
}

impl CredentialVaultState {
    pub(crate) fn hdfs_keytab_source(&self) -> Arc<dyn HdfsKeytabSource> {
        Arc::new(VaultHdfsKeytabs {
            settings: Arc::downgrade(&self.settings),
            vault: Arc::downgrade(&self.access),
        })
    }
}

impl HdfsKeytabSource for VaultHdfsKeytabs {
    fn read_keytab(
        &self,
        key: &StorageSessionKey,
        configuration: &HdfsConnectionConfigV2,
    ) -> Result<HdfsVaultKeytab, StorageFailure> {
        let settings = self
            .settings
            .upgrade()
            .ok_or(StorageFailure::CredentialUnavailable)?;
        let vault = self
            .vault
            .upgrade()
            .ok_or(StorageFailure::CredentialUnavailable)?;
        let mut startup = settings.blocking_lock();
        let settings =
            ready_settings(&mut startup).map_err(|_| StorageFailure::CredentialUnavailable)?;
        if settings.is_commit_indeterminate() {
            return Err(StorageFailure::Revoked);
        }
        let snapshot = settings.snapshot();
        let current = HdfsConnectionBinding::select(snapshot, &key.connection_id)
            .map_err(|_| StorageFailure::Revoked)?;
        if current.key != *key
            || current.configuration.as_ref() != configuration
            || !current.uses_kerberos()
        {
            return Err(StorageFailure::Revoked);
        }
        let mut access = vault
            .lock()
            .map_err(|_| StorageFailure::CredentialUnavailable)?;
        if access.host.process().remote_settings_authority_revoked() {
            return Err(StorageFailure::Revoked);
        }
        let owner = access
            .open()
            .map_err(|_| StorageFailure::CredentialUnavailable)?;
        let payload = owner
            .read(&key.credential_binding)
            .map_err(|_| StorageFailure::CredentialUnavailable)?
            .ok_or(StorageFailure::CredentialUnavailable)?;
        Ok(HdfsVaultKeytab {
            binding_id: key.credential_binding.clone(),
            payload,
        })
    }
}

/// Commit one exact prepared action while the original Window and both
/// native owners are held. A failed mirror write can still reference the new row.
pub(super) fn save(
    settings: &mut NativeSettings,
    vault: &mut VaultOwner,
    prepared: PreparedHdfsKeytabMutation,
    credential: NativeHdfsCredential,
    mut owner_is_live: impl FnMut() -> bool,
    on_committed: impl FnOnce(&SettingsSnapshot),
) -> Result<ConnectionMutationResponse, String> {
    prepared.ensure_current(settings).map_err(mutation_error)?;
    if credential.client() != prepared.client() {
        return Err("hdfsKeytabInvalid".to_owned());
    }
    if !owner_is_live() {
        return Err("connectionOwnerUnavailable".to_owned());
    }
    let binding = prepared.binding_id().to_owned();
    let previous = prepared.previous_vault_binding().map(str::to_owned);
    let payload = credential
        .into_vault_payload()
        .map_err(|_| "hdfsKeytabInvalid".to_owned())?;
    // A prior crash can leave an unreferenced row in the managed HDFS namespace.
    // Sweeping it does not modify the prepared Settings revision.
    let _ = sweep_staged(settings, vault);
    if !owner_is_live() {
        return Err("connectionOwnerUnavailable".to_owned());
    }
    vault.insert(&binding, &payload).map_err(safe_error)?;
    drop(payload);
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
    on_committed(settings.snapshot());
    if let Some(previous) = previous {
        let _ = complete_cleanup(settings, vault, &outcome.connection_id, &previous);
    }
    let _ = sweep_staged(settings, vault);
    Ok(outcome)
}

/// Retry exact HDFS cleanup obligations once the Vault is available again.
pub(super) fn retry_pending(settings: &mut NativeSettings, vault: &mut VaultOwner) {
    let _ = sweep_staged(settings, vault);
    let obligations: Vec<_> = settings
        .snapshot()
        .credential_cleanup_obligations()
        .map(|(connection, binding)| (connection.to_owned(), binding.to_owned()))
        .collect();
    for (connection, binding) in obligations {
        if hdfs_cleanup_candidate(settings.snapshot(), vault, &connection, &binding) {
            let _ = complete_cleanup(settings, vault, &connection, &binding);
        }
    }
}

pub(super) fn cleanup_pending(snapshot: &SettingsSnapshot, vault: &VaultOwner) -> bool {
    snapshot
        .credential_cleanup_obligations()
        .any(|(connection, binding)| hdfs_cleanup_candidate(snapshot, vault, connection, binding))
}

fn hdfs_cleanup_candidate(
    snapshot: &SettingsSnapshot,
    vault: &VaultOwner,
    connection: &str,
    binding: &str,
) -> bool {
    managed_keytab_binding(binding)
        || snapshot.connections().iter().any(|record| {
            record.connection_id == connection
                && matches!(&record.access, ConnectionAccess::Hdfs(_))
        })
        || vault.read(binding).is_ok_and(|payload| {
            // A missing row is already retired, including after an interruption
            // between deletion and acknowledgement.
            payload.is_none_or(|payload| payload.starts_with(b"PSHK\x01"))
        })
}

/// Reclaim exact managed orphan bindings. References in either mirror protect a row.
fn sweep_staged(settings: &NativeSettings, vault: &mut VaultOwner) -> Result<(), String> {
    let retained = settings
        .retained_vault_bindings()
        .map_err(|_| "connectionCleanupPending".to_owned())?;
    for binding in vault
        .bindings_with_prefix(HDFS_KEYTAB_BINDING_PREFIX)
        .map_err(safe_error)?
    {
        if managed_keytab_binding(&binding) && !retained.contains(&binding) {
            vault.delete(&binding).map_err(safe_error)?;
        }
    }
    Ok(())
}

fn managed_keytab_binding(binding: &str) -> bool {
    binding
        .strip_prefix(HDFS_KEYTAB_BINDING_PREFIX)
        .is_some_and(|suffix| {
            suffix.len() == 32
                && suffix
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
}

fn try_remove_unreferenced(settings: &NativeSettings, vault: &mut VaultOwner, binding: &str) {
    if settings
        .retained_vault_bindings()
        .is_ok_and(|retained| !retained.contains(binding))
    {
        let _ = vault.delete(binding);
    }
}

pub(super) fn complete_cleanup(
    settings: &mut NativeSettings,
    vault: &mut VaultOwner,
    connection: &str,
    binding: &str,
) -> Result<(), String> {
    let pending = settings
        .snapshot()
        .credential_cleanup_obligations()
        .any(|row| row == (connection, binding));
    if !pending {
        return Ok(());
    }
    let retained = settings
        .retained_vault_bindings()
        .map_err(|_| "connectionCleanupPending".to_owned())?;
    if retained.contains(binding) {
        return Ok(());
    }
    vault.delete(binding).map_err(safe_error)?;
    settings
        .apply(
            settings.snapshot().document_revision(),
            SettingsMutation::CompleteCredentialCleanup {
                connection_id: connection.to_owned(),
                vault_binding_id: binding.to_owned(),
            },
        )
        .map_err(|_| "connectionCleanupPending".to_owned())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use prisena_core::application_settings::{
        ConnectionRecord, CredentialBinding, CredentialSource, SettingsStartup,
    };
    use prisena_core::connection_registry::{
        ConnectionMutationRequest, prepare_hdfs_keytab_mutation,
    };
    use prisena_hdfs_auth::borrow_vault_keytab;
    use serde_json::{Value, json};
    use std::path::Path;
    use zeroize::Zeroizing;

    fn owners(path: &Path) -> (NativeSettings, VaultOwner) {
        let Some(settings) = (match NativeSettings::open(path).unwrap() {
            SettingsStartup::FirstRun(settings) | SettingsStartup::Ready(settings) => {
                Some(settings)
            }
            _ => None,
        }) else {
            panic!("expected writable test Settings")
        };
        let mut vault = VaultOwner::open(&path.join("credential-vault")).unwrap();
        vault.initialize(None).unwrap();
        (settings, vault)
    }

    fn config() -> Value {
        json!({
            "schemaVersion": 2,
            "authentication":{"kind":"kerberos","realm":"EXAMPLE.TEST","clientPrincipal":"reader@EXAMPLE.TEST","kdcEndpoints":[{"host":"localhost","port":88}]},
            "nameNodes":[{"endpoint":{"host":"localhost","port":8020},"servicePrincipal":"hdfs/localhost@EXAMPLE.TEST"}],
        })
    }

    fn plan(
        settings: &NativeSettings,
        existing: Option<(&str, &str)>,
    ) -> PreparedHdfsKeytabMutation {
        let config = config();
        let mutation = match existing {
            Some((connection, revision)) => json!({
                "kind":"updateHdfsConnection","connectionId":connection,"expectedConnectionRevision":revision,"displayName":"Fixture", "config":config,
            }),
            None => json!({"kind":"createHdfsConnection","displayName":"Fixture","config":config}),
        };
        let request: ConnectionMutationRequest = serde_json::from_value(json!({
            "expectedDocumentRevision":settings.snapshot().document_revision(), "mutation":mutation,
        }))
        .unwrap();
        prepare_hdfs_keytab_mutation(settings, request).unwrap()
    }

    fn credential(plan: &PreparedHdfsKeytabMutation, marker: u8) -> NativeHdfsCredential {
        let mut record = Vec::new();
        record.extend_from_slice(&1u16.to_be_bytes());
        for text in [b"EXAMPLE.TEST".as_slice(), b"reader"] {
            record.extend_from_slice(&(text.len() as u16).to_be_bytes());
            record.extend_from_slice(text);
        }
        record.extend_from_slice(&1u32.to_be_bytes());
        record.extend_from_slice(&0u32.to_be_bytes());
        record.push(7);
        record.extend_from_slice(&18u16.to_be_bytes());
        record.extend_from_slice(&32u16.to_be_bytes());
        record.extend_from_slice(&[marker; 32]);
        let mut raw = Zeroizing::new(vec![5, 2]);
        raw.extend_from_slice(&(record.len() as i32).to_be_bytes());
        raw.extend_from_slice(&record);
        NativeHdfsCredential::new(plan.client(), raw).unwrap()
    }

    #[test]
    fn native_resolver_reads_only_the_current_unlocked_kerberos_binding() {
        const PASSWORD: &[u8] = b"disposable-native-resolver-password";
        let directory = tempfile::tempdir().unwrap();
        let (mut settings, mut vault) = owners(directory.path());
        let request = plan(&settings, None);
        let client = request.client().clone();
        let prepared = credential(&request, 0x51);
        let created = save(
            &mut settings,
            &mut vault,
            request,
            prepared,
            || true,
            |_| {},
        )
        .unwrap();
        let binding =
            HdfsConnectionBinding::select(settings.snapshot(), &created.connection_id).unwrap();
        vault
            .enable_master_password(Zeroizing::new(PASSWORD.to_vec()))
            .unwrap();
        drop(vault);
        drop(settings);

        let startup = NativeSettings::open(directory.path()).unwrap();
        let state = CredentialVaultState::new(
            Some(directory.path()),
            Arc::new(AsyncMutex::new(Some(startup))),
            Default::default(),
        );
        let source = state.hdfs_keytab_source();
        assert_eq!(
            source
                .read_keytab(&binding.key, &binding.configuration)
                .err(),
            Some(StorageFailure::CredentialUnavailable)
        );
        state
            .access
            .lock()
            .unwrap()
            .open()
            .unwrap()
            .unlock(Zeroizing::new(PASSWORD.to_vec()))
            .unwrap();
        let exact = source
            .read_keytab(&binding.key, &binding.configuration)
            .unwrap();
        assert_eq!(exact.binding_id, binding.key.credential_binding);
        assert_eq!(
            borrow_vault_keytab(&client, &exact.payload)
                .unwrap()
                .keytab()
                .last(),
            Some(&0x51)
        );

        let mut wrong_trust = binding.key.clone();
        wrong_trust.trust_epoch += 1;
        assert_eq!(
            source
                .read_keytab(&wrong_trust, &binding.configuration)
                .err(),
            Some(StorageFailure::Revoked)
        );
        let mut changed = config();
        changed["nameNodes"][0]["endpoint"]["port"] = json!(8021);
        let changed: prisena_core::hdfs_settings::HdfsConnectionSettingsV2 =
            serde_json::from_value(changed).unwrap();
        assert_eq!(
            source.read_keytab(&binding.key, changed.config()).err(),
            Some(StorageFailure::Revoked)
        );

        {
            let mut startup = state.settings.blocking_lock();
            let settings = ready_settings(&mut startup).unwrap();
            settings
                .apply(
                    settings.snapshot().document_revision(),
                    SettingsMutation::DeleteConnection {
                        connection_id: binding.key.connection_id.clone(),
                        expected_connection_revision: binding.key.connection_revision.clone(),
                    },
                )
                .unwrap();
        }
        assert_eq!(
            source
                .read_keytab(&binding.key, &binding.configuration)
                .err(),
            Some(StorageFailure::Revoked)
        );
        drop(state);
        assert_eq!(
            source
                .read_keytab(&binding.key, &binding.configuration)
                .err(),
            Some(StorageFailure::CredentialUnavailable)
        );
    }

    #[test]
    fn replaces_and_revokes_exact_sqlcipher_items_after_settings_commit() {
        let directory = tempfile::tempdir().unwrap();
        let (mut settings, mut vault) = owners(directory.path());
        let first = plan(&settings, None);
        let first_binding = first.binding_id().to_owned();
        let first_credential = credential(&first, 0x51);
        let created = save(
            &mut settings,
            &mut vault,
            first,
            first_credential,
            || true,
            |_| {},
        )
        .unwrap();
        let connection = &created.registry.connections[0];
        assert_eq!(connection.credential_binding_id, first_binding);
        assert!(vault.read(&first_binding).unwrap().is_some());

        let second = plan(
            &settings,
            Some((&connection.connection_id, &connection.connection_revision)),
        );
        let second_binding = second.binding_id().to_owned();
        let client = second.client().clone();
        let replacement = credential(&second, 0x52);
        let previous_document_revision = settings.snapshot().document_revision();
        let changed = save(
            &mut settings,
            &mut vault,
            second,
            replacement,
            || true,
            |_| {},
        )
        .unwrap();
        let active = &changed.registry.connections[0];
        assert_eq!(
            changed.registry.document_revision,
            previous_document_revision + 1
        );
        assert_eq!(
            settings.snapshot().document_revision(),
            previous_document_revision + 2
        );
        assert_eq!(active.credential_binding_id, second_binding);
        assert_ne!(active.connection_revision, connection.connection_revision);
        assert!(vault.read(&first_binding).unwrap().is_none());
        assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 0);
        let raw = vault.read(&second_binding).unwrap().unwrap();
        assert_eq!(
            borrow_vault_keytab(&client, &raw).unwrap().keytab().last(),
            Some(&0x52)
        );

        settings
            .apply(
                settings.snapshot().document_revision(),
                SettingsMutation::DeleteConnection {
                    connection_id: active.connection_id.clone(),
                    expected_connection_revision: active.connection_revision.clone(),
                },
            )
            .unwrap();
        complete_cleanup(
            &mut settings,
            &mut vault,
            &active.connection_id,
            &second_binding,
        )
        .unwrap();
        assert!(vault.read(&second_binding).unwrap().is_none());
        assert!(settings.snapshot().connections().is_empty());
    }

    #[test]
    fn window_retirement_rolls_back_staged_vault_row() {
        let directory = tempfile::tempdir().unwrap();
        let (mut settings, mut vault) = owners(directory.path());
        let candidate = plan(&settings, None);
        let binding = candidate.binding_id().to_owned();
        let prepared = credential(&candidate, 0x51);
        let mut checks = 0;
        let error = save(
            &mut settings,
            &mut vault,
            candidate,
            prepared,
            || {
                checks += 1;
                checks <= 2
            },
            |_| panic!("retired Window must not publish"),
        )
        .unwrap_err();
        assert_eq!(checks, 3);
        assert_eq!(error, "connectionOwnerUnavailable");
        assert!(settings.snapshot().connections().is_empty());
        assert!(vault.read(&binding).unwrap().is_none());
    }

    #[test]
    fn sweep_keeps_a_staged_item_referenced_by_the_backup() {
        let directory = tempfile::tempdir().unwrap();
        let (mut settings, mut vault) = owners(directory.path());
        let initial = plan(&settings, None);
        let active_binding = initial.binding_id().to_owned();
        let prepared = credential(&initial, 0x51);
        let created = save(
            &mut settings,
            &mut vault,
            initial,
            prepared,
            || true,
            |_| {},
        )
        .unwrap();
        let active = &created.registry.connections[0];
        let candidate = plan(
            &settings,
            Some((&active.connection_id, &active.connection_revision)),
        );
        let staged_binding = candidate.binding_id().to_owned();
        let raw = credential(&candidate, 0x52).into_vault_payload().unwrap();
        vault.insert(&staged_binding, &raw).unwrap();
        let orphan = "hdfs-keytab.aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        vault.insert(orphan, &raw).unwrap();
        let backup = directory.path().join("application-settings.backup.json");
        let mut document: Value = serde_json::from_slice(&std::fs::read(&backup).unwrap()).unwrap();
        document["connections"][0]["credentialBinding"]["bindingId"] = json!(staged_binding);
        std::fs::write(backup, serde_json::to_vec(&document).unwrap()).unwrap();

        sweep_staged(&settings, &mut vault).unwrap();
        assert!(vault.read(&active_binding).unwrap().is_some());
        assert!(vault.read(&staged_binding).unwrap().is_some());
        assert!(vault.read(orphan).unwrap().is_none());
    }

    #[test]
    fn locked_revocation_completes_on_the_next_unlocked_owner() {
        const PASSWORD: &[u8] = b"disposable-fixture-password";
        let directory = tempfile::tempdir().unwrap();
        let (mut settings, mut vault) = owners(directory.path());
        let request = plan(&settings, None);
        let binding = request.binding_id().to_owned();
        let prepared = credential(&request, 0x51);
        let created = save(
            &mut settings,
            &mut vault,
            request,
            prepared,
            || true,
            |_| {},
        )
        .unwrap();
        let active = &created.registry.connections[0];
        vault
            .enable_master_password(Zeroizing::new(PASSWORD.to_vec()))
            .unwrap();
        vault.lock().unwrap();
        settings
            .apply(
                settings.snapshot().document_revision(),
                SettingsMutation::DeleteConnection {
                    connection_id: active.connection_id.clone(),
                    expected_connection_revision: active.connection_revision.clone(),
                },
            )
            .unwrap();
        assert_eq!(
            complete_cleanup(&mut settings, &mut vault, &active.connection_id, &binding)
                .unwrap_err(),
            "vaultLocked"
        );
        assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 1);
        assert!(cleanup_pending(settings.snapshot(), &vault));
        drop(vault);

        // An import that opens this Vault must be able to commit its original
        // revision before the older revocation is acknowledged.
        let next = plan(&settings, None);
        let next_binding = next.binding_id().to_owned();
        let next_credential = credential(&next, 0x52);
        let before = settings.snapshot().document_revision();
        let mut vault = VaultOwner::open(&directory.path().join("credential-vault")).unwrap();
        vault.unlock(Zeroizing::new(PASSWORD.to_vec())).unwrap();
        let saved = save(
            &mut settings,
            &mut vault,
            next,
            next_credential,
            || true,
            |_| {},
        )
        .unwrap();
        assert_eq!(saved.registry.document_revision, before + 1);
        retry_pending(&mut settings, &mut vault);
        assert!(vault.read(&binding).unwrap().is_none());
        assert!(vault.read(&next_binding).unwrap().is_some());
        assert_eq!(settings.snapshot().document_revision(), before + 2);
        assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 0);
        assert!(!cleanup_pending(settings.snapshot(), &vault));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn locked_revocation_and_retry_publish_the_settled_vault_status() {
        use super::super::{CHANGED, CredentialVaultState};
        use std::sync::{Arc, mpsc};
        use tauri::Listener;
        use tauri::test::{mock_builder, mock_context, noop_assets};
        use tokio::sync::Mutex;

        const PASSWORD: &[u8] = b"disposable-event-fixture-password";
        let directory = tempfile::tempdir().unwrap();
        let startup = NativeSettings::open(directory.path()).unwrap();
        let state = CredentialVaultState::new(
            Some(directory.path()),
            Arc::new(Mutex::new(Some(startup))),
            Default::default(),
        );
        let (connection, binding) = state
            .with_access(|access, startup| {
                let settings = crate::application_settings_runtime::ready_settings(startup)?;
                let vault = access.open()?;
                vault
                    .initialize(Some(Zeroizing::new(PASSWORD.to_vec())))
                    .unwrap();
                let request = plan(settings, None);
                let prepared = credential(&request, 0x51);
                let created = save(settings, vault, request, prepared, || true, |_| {})?;
                let active = &created.registry.connections[0];
                vault.lock().unwrap();
                settings
                    .apply(
                        settings.snapshot().document_revision(),
                        SettingsMutation::DeleteConnection {
                            connection_id: active.connection_id.clone(),
                            expected_connection_revision: active.connection_revision.clone(),
                        },
                    )
                    .unwrap();
                Ok((
                    active.connection_id.clone(),
                    active.credential_binding_id.clone(),
                ))
            })
            .await
            .unwrap()
            .unwrap();
        let app = mock_builder().build(mock_context(noop_assets())).unwrap();
        let (send, events) = mpsc::channel();
        app.listen(CHANGED, move |event| {
            send.send(serde_json::from_str::<Value>(event.payload()).unwrap())
                .unwrap();
        });
        assert_eq!(
            state
                .retire_hdfs_keytab(app.handle(), connection, binding)
                .await
                .unwrap_err(),
            "vaultLocked"
        );
        assert_eq!(
            events.try_recv().unwrap(),
            json!({
                "state": "locked", "mode": "masterPassword", "cleanupRequired": false,
                "keytabCleanupPending": true,
            })
        );
        state
            .with_access(|access, _| {
                access
                    .open()?
                    .unlock(Zeroizing::new(PASSWORD.to_vec()))
                    .unwrap();
                Ok(())
            })
            .await
            .unwrap();
        assert!(
            state
                .retry_hdfs_cleanup(app.handle())
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(
            events.try_recv().unwrap(),
            json!({
                "state": "unlocked", "mode": "masterPassword", "cleanupRequired": false,
                "keytabCleanupPending": false,
            })
        );
    }

    #[test]
    fn retry_acknowledges_a_missing_legacy_row_and_preserves_a_present_foreign_row() {
        let directory = tempfile::tempdir().unwrap();
        let (mut settings, mut vault) = owners(directory.path());
        for (name, access) in [
            ("hdfs", json!({"protocol":"hdfs","config":config()})),
            (
                "s3",
                json!({"protocol":"s3","config":{
                    "endpoint":{"kind":"awsRegional","region":"us-east-1"},
                    "addressing":"pathStyle","transport":"httpsSystemTrust",
                }}),
            ),
        ] {
            let connection = format!("connection.{name}");
            let revision = format!("revision.{name}");
            let binding = format!("binding.{name}");
            settings
                .apply(
                    settings.snapshot().document_revision(),
                    SettingsMutation::CreateConnection {
                        connection: ConnectionRecord {
                            connection_id: connection.clone(),
                            connection_revision: revision.clone(),
                            display_name: name.to_owned(),
                            presentation_order: 0,
                            access: serde_json::from_value(access).unwrap(),
                            credential_binding: CredentialBinding {
                                binding_id: binding.clone(),
                                source: CredentialSource::VaultStatic {},
                            },
                            host_key_trust: None,
                            certificate_trust: None,
                        },
                    },
                )
                .unwrap();
            if name == "s3" {
                vault
                    .insert(&binding, b"disposable non-HDFS payload")
                    .unwrap();
            }
            settings
                .apply(
                    settings.snapshot().document_revision(),
                    SettingsMutation::DeleteConnection {
                        connection_id: connection,
                        expected_connection_revision: revision,
                    },
                )
                .unwrap();
        }
        assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 2);
        assert!(cleanup_pending(settings.snapshot(), &vault));
        retry_pending(&mut settings, &mut vault);
        assert_eq!(
            settings
                .snapshot()
                .credential_cleanup_obligations()
                .collect::<Vec<_>>(),
            [("connection.s3", "binding.s3")]
        );
        assert!(vault.read("binding.s3").unwrap().is_some());
        assert!(!cleanup_pending(settings.snapshot(), &vault));
    }
}
