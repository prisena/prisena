use prisena_core::application_settings::{
    Addressing, ConnectionEndpoint, ConnectionRecord, CredentialBinding, CredentialSource,
    MountedRootRecord, NativeSettings, RegionBinding, SettingsMutation, SettingsStartup,
    TransportSecurity,
};
use prisena_core::connection_registry::{
    AccessIntent, AccessLeaseError, ConnectionAuthority, ConnectionAuthorityError,
    ConnectionAvailability, ConnectionChangeIntent, ConnectionCheckProof,
    ConnectionMutationOutcome, ConnectionMutationTarget, CredentialChangeIntent,
    CredentialSourceIntent, NativeCredentialPayload, NativeCredentialStore,
    NativeCredentialStoreError, NativeStaticCredential, NativeStaticCredentialPresenter,
    NativeStaticCredentialPromptOutcome, RegistryDerivedTarget,
};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

struct FakeNativeCredentialStoreState {
    items: HashMap<String, Vec<u8>>,
    add_count: usize,
    delete_count: usize,
}

fn fake_native_credential_store() -> (
    NativeCredentialStore,
    Arc<Mutex<FakeNativeCredentialStoreState>>,
) {
    let state = Arc::new(Mutex::new(FakeNativeCredentialStoreState {
        items: HashMap::new(),
        add_count: 0,
        delete_count: 0,
    }));
    let add_state = Arc::clone(&state);
    let read_state = Arc::clone(&state);
    let delete_state = Arc::clone(&state);
    let store = NativeCredentialStore::new(
        move |binding_id, payload| {
            let state = Arc::clone(&add_state);
            async move {
                let mut state = state.lock().expect("fake Keychain lock");
                if state.items.contains_key(&binding_id) {
                    return Err(NativeCredentialStoreError::Duplicate);
                }
                state.add_count += 1;
                state.items.insert(binding_id, payload.as_bytes().to_vec());
                Ok(())
            }
        },
        move |binding_id| {
            let state = Arc::clone(&read_state);
            async move {
                let bytes = state
                    .lock()
                    .expect("fake Keychain lock")
                    .items
                    .get(&binding_id)
                    .cloned()
                    .ok_or(NativeCredentialStoreError::Missing)?;
                NativeCredentialPayload::new(bytes)
                    .map_err(|_| NativeCredentialStoreError::Misconfigured)
            }
        },
        move |binding_id| {
            let state = Arc::clone(&delete_state);
            async move {
                let mut state = state.lock().expect("fake Keychain lock");
                state.delete_count += 1;
                state.items.remove(&binding_id);
                Ok(())
            }
        },
    );
    (store, state)
}

fn first_run_authority_with_store(
    app_config_directory: &std::path::Path,
    store: NativeCredentialStore,
) -> ConnectionAuthority {
    match NativeSettings::open(app_config_directory).expect("open isolated application settings") {
        SettingsStartup::FirstRun(settings) => {
            ConnectionAuthority::new_with_native_credential_store(settings, store)
        }
        _ => panic!("isolated application settings must begin as first run"),
    }
}

fn submitted_static_credential(
    access_key_id: &str,
    secret_access_key: &str,
    session_token: Option<&str>,
) -> NativeStaticCredentialPresenter {
    let credential = NativeStaticCredential::new(
        access_key_id.to_owned(),
        secret_access_key.to_owned(),
        session_token.map(str::to_owned),
    )
    .expect("test static credential must be valid");
    NativeStaticCredentialPresenter::new(move || async move {
        Ok(NativeStaticCredentialPromptOutcome::Submitted(credential))
    })
}

fn canceled_static_credential() -> NativeStaticCredentialPresenter {
    NativeStaticCredentialPresenter::new(|| async {
        Ok(NativeStaticCredentialPromptOutcome::Canceled)
    })
}

fn first_run_authority(app_config_directory: &std::path::Path) -> ConnectionAuthority {
    match NativeSettings::open(app_config_directory).expect("open isolated application settings") {
        SettingsStartup::FirstRun(settings) => ConnectionAuthority::new(settings),
        _ => panic!("isolated application settings must begin as first run"),
    }
}

fn custom_endpoint() -> ConnectionEndpoint {
    ConnectionEndpoint::Custom {
        base_url: "http://127.0.0.1:8333".to_owned(),
        signing_region: "us-east-1".to_owned(),
        default_bucket_region: "us-east-1".to_owned(),
    }
}

fn create_anonymous_connection(
    authority: &mut ConnectionAuthority,
    expected_document_revision: u64,
    display_name: &str,
) -> (String, String, String) {
    let outcome = authority
        .apply(ConnectionChangeIntent::CreateConnection {
            expected_document_revision,
            display_name: display_name.to_owned(),
            presentation_order: 7,
            endpoint: custom_endpoint(),
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential_source: CredentialSourceIntent::Anonymous,
        })
        .expect("create anonymous Connection through the authority");
    let ConnectionMutationOutcome::Applied(receipt) = outcome else {
        panic!("anonymous Connection creation cannot require a native credential handoff")
    };
    let ConnectionMutationTarget::Connection {
        connection_id,
        connection_revision,
        credential_binding_id,
    } = receipt.target
    else {
        panic!("Connection creation must return its native identities")
    };
    (connection_id, connection_revision, credential_binding_id)
}

fn assert_native_identity(identity: &str, prefix: &str) {
    let suffix = identity
        .strip_prefix(prefix)
        .expect("native identity has its fixed non-secret kind prefix");
    assert_eq!(suffix.len(), 32, "native identity carries 128 random bits");
    assert!(
        suffix.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "native identity suffix is bounded ASCII hexadecimal"
    );
}

#[test]
fn first_run_projects_an_empty_unchecked_registry_without_side_effects() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let authority = first_run_authority(app_config_directory.path());

    let snapshot = authority.snapshot();

    assert_eq!(snapshot.document_revision, 0);
    assert!(snapshot.connections.is_empty());
    assert!(snapshot.mounted_roots.is_empty());
    assert_eq!(snapshot.connection_deletion_tombstone_count, 0);
    assert_eq!(snapshot.credential_cleanup_tombstone_count, 0);
    assert!(
        !app_config_directory
            .path()
            .join("application-settings.json")
            .exists(),
        "projection alone must not publish settings or resolve credentials"
    );
}

#[test]
fn create_mints_native_identities_and_reopens_as_unchecked() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut authority = first_run_authority(app_config_directory.path());

    let (connection_id, connection_revision, credential_binding_id) =
        create_anonymous_connection(&mut authority, 0, "Analytics");

    assert_native_identity(&connection_id, "connection.");
    assert_native_identity(&connection_revision, "revision.");
    assert_native_identity(&credential_binding_id, "binding.");
    let snapshot = authority.snapshot();
    assert_eq!(snapshot.document_revision, 1);
    assert_eq!(snapshot.connections.len(), 1);
    let projected = &snapshot.connections[0];
    assert_eq!(projected.connection_id, connection_id);
    assert_eq!(projected.connection_revision, connection_revision);
    assert_eq!(projected.credential_binding_id, credential_binding_id);
    assert_eq!(projected.credential_source, CredentialSource::Anonymous {});
    assert_eq!(projected.availability, ConnectionAvailability::Unchecked);
    assert_eq!(projected.transport, TransportSecurity::HttpCleartext);
    let serialized = serde_json::to_string(&snapshot).expect("serialize safe registry projection");
    assert!(serialized.contains("\"credentialSource\":{\"kind\":\"anonymous\"}"));
    assert!(!serialized.contains("accessKey"));
    assert!(!serialized.contains("secret"));
    assert!(!serialized.contains("sessionToken"));

    drop(authority);
    let reopened = match NativeSettings::open(app_config_directory.path())
        .expect("reopen committed application settings")
    {
        SettingsStartup::Ready(settings) => ConnectionAuthority::new(settings),
        _ => panic!("committed registry must reopen ready"),
    };
    let reopened_projection = reopened.snapshot();
    assert_eq!(
        reopened_projection.connections[0].connection_id,
        connection_id
    );
    assert_eq!(
        reopened_projection.connections[0].availability,
        ConnectionAvailability::Unchecked,
        "restart restores configuration without credential or network work"
    );
}

#[test]
fn presentation_change_preserves_revision_and_exact_noop_preserves_document_revision() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut authority = first_run_authority(app_config_directory.path());
    let (connection_id, connection_revision, credential_binding_id) =
        create_anonymous_connection(&mut authority, 0, "Analytics");

    let changed = authority
        .apply(ConnectionChangeIntent::UpdateConnectionPresentation {
            expected_document_revision: 1,
            connection_id: connection_id.clone(),
            display_name: "Archive".to_owned(),
            presentation_order: 3,
        })
        .expect("rename Connection");
    let ConnectionMutationOutcome::Applied(changed) = changed else {
        panic!("presentation change never needs credential handoff")
    };
    assert!(changed.changed);
    assert_eq!(changed.document_revision, 2);

    let current = authority.snapshot().connections.remove(0);
    assert_eq!(current.connection_revision, connection_revision);
    assert_eq!(current.credential_binding_id, credential_binding_id);
    assert_eq!(current.display_name, "Archive");

    let unchanged = authority
        .apply(ConnectionChangeIntent::UpdateConnectionPresentation {
            expected_document_revision: 2,
            connection_id,
            display_name: "Archive".to_owned(),
            presentation_order: 3,
        })
        .expect("repeat exact presentation change");
    let ConnectionMutationOutcome::Applied(unchanged) = unchanged else {
        panic!("presentation no-op never needs credential handoff")
    };
    assert!(!unchanged.changed);
    assert_eq!(unchanged.document_revision, 2);
}

#[test]
fn access_change_mints_revision_and_can_keep_the_exact_credential_binding() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut authority = first_run_authority(app_config_directory.path());
    let (connection_id, old_revision, old_binding) =
        create_anonymous_connection(&mut authority, 0, "Analytics");

    let outcome = authority
        .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: 1,
            connection_id: connection_id.clone(),
            expected_connection_revision: old_revision.clone(),
            endpoint: ConnectionEndpoint::AwsRegional {
                region: "us-west-2".to_owned(),
            },
            addressing: Addressing::VirtualHostedStyle,
            transport: TransportSecurity::HttpsSystemTrust,
            credential: CredentialChangeIntent::KeepCurrent,
        })
        .expect("replace access policy while retaining one exact binding");
    let ConnectionMutationOutcome::Applied(receipt) = outcome else {
        panic!("retaining a binding never needs native credential entry")
    };
    let ConnectionMutationTarget::Connection {
        connection_revision,
        credential_binding_id,
        ..
    } = receipt.target
    else {
        panic!("access change targets one Connection")
    };

    assert_native_identity(&connection_revision, "revision.");
    assert_ne!(connection_revision, old_revision);
    assert_eq!(credential_binding_id, old_binding);
    let projection = authority.snapshot().connections.remove(0);
    assert_eq!(projection.connection_revision, connection_revision);
    assert_eq!(projection.credential_binding_id, old_binding);
    assert_eq!(projection.credential_source, CredentialSource::Anonymous {});
}

#[test]
fn replacing_a_keychain_binding_records_cleanup_without_exposing_secret_material() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open isolated application settings")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("isolated settings must begin at first run"),
    };
    settings
        .apply(
            0,
            SettingsMutation::CreateConnection {
                connection: ConnectionRecord {
                    connection_id: "connection.seed".to_owned(),
                    display_name: "Seed".to_owned(),
                    presentation_order: 0,
                    connection_revision: "revision.seed.1".to_owned(),
                    endpoint: custom_endpoint(),
                    addressing: Addressing::PathStyle,
                    transport: TransportSecurity::HttpCleartext,
                    credential_binding: CredentialBinding {
                        binding_id: "binding.seed.keychain".to_owned(),
                        source: CredentialSource::KeychainStatic {},
                    },
                },
            },
        )
        .expect("seed one already-committed Keychain binding");
    let mut authority = ConnectionAuthority::new(settings);

    let outcome = authority
        .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: 1,
            connection_id: "connection.seed".to_owned(),
            expected_connection_revision: "revision.seed.1".to_owned(),
            endpoint: custom_endpoint(),
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential: CredentialChangeIntent::Replace(CredentialSourceIntent::EnvironmentOnly),
        })
        .expect("replace the static binding with environment-only access");
    let ConnectionMutationOutcome::Applied(receipt) = outcome else {
        panic!("environment-only replacement needs no native credential entry")
    };
    let ConnectionMutationTarget::Connection {
        credential_binding_id,
        ..
    } = receipt.target
    else {
        panic!("access change targets one Connection")
    };

    assert_native_identity(&credential_binding_id, "binding.");
    assert_ne!(credential_binding_id, "binding.seed.keychain");
    let snapshot = authority.snapshot();
    assert_eq!(snapshot.credential_cleanup_tombstone_count, 1);
    assert_eq!(
        snapshot.connections[0].credential_source,
        CredentialSource::EnvironmentOnly {}
    );
    let debug = format!("{snapshot:?}");
    assert!(!debug.contains("accessKey"));
    assert!(!debug.contains("secret"));
    assert!(!debug.contains("sessionToken"));
}

#[test]
fn keychain_static_intent_requires_native_handoff_and_does_not_mutate_settings() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut authority = first_run_authority(app_config_directory.path());

    let outcome = authority
        .apply(ConnectionChangeIntent::CreateConnection {
            expected_document_revision: 0,
            display_name: "Private".to_owned(),
            presentation_order: 0,
            endpoint: custom_endpoint(),
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential_source: CredentialSourceIntent::KeychainStatic,
        })
        .expect("request a native static-credential handoff");

    assert_eq!(
        outcome,
        ConnectionMutationOutcome::NativeStaticCredentialHandoffRequired
    );
    let snapshot = authority.snapshot();
    assert_eq!(snapshot.document_revision, 0);
    assert!(snapshot.connections.is_empty());
    assert!(
        !app_config_directory
            .path()
            .join("application-settings.json")
            .exists(),
        "no settings commit may precede native Sheet and Keychain staging"
    );
}

#[tokio::test]
async fn native_static_handoff_stages_keychain_before_commit_without_leaking_secret_material() {
    const ACCESS_KEY_SENTINEL: &str = "AKIA-PRISENA-NATIVE-HANDOFF-SENTINEL";
    const SECRET_SENTINEL: &str = "prisena-secret-handoff-sentinel-7d39";
    const TOKEN_SENTINEL: &str = "prisena-session-token-handoff-sentinel-62e1";

    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let (store, store_state) = fake_native_credential_store();
    let mut authority = first_run_authority_with_store(app_config_directory.path(), store);

    let outcome = authority
        .apply_with_native_static_handoff(
            ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Private".to_owned(),
                presentation_order: 0,
                endpoint: custom_endpoint(),
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::KeychainStatic,
            },
            submitted_static_credential(ACCESS_KEY_SENTINEL, SECRET_SENTINEL, Some(TOKEN_SENTINEL)),
        )
        .await
        .expect("native handoff should stage then commit");
    let ConnectionMutationOutcome::Applied(receipt) = outcome else {
        panic!("submitted native credential must commit one Connection")
    };
    let ConnectionMutationTarget::Connection {
        connection_id,
        connection_revision,
        credential_binding_id,
    } = receipt.target
    else {
        panic!("native handoff must return only safe Connection identities")
    };

    assert_native_identity(&connection_id, "connection.");
    assert_native_identity(&connection_revision, "revision.");
    assert_native_identity(&credential_binding_id, "binding.");
    {
        let state = store_state.lock().expect("fake Keychain lock");
        assert_eq!(state.add_count, 1);
        assert_eq!(state.delete_count, 0);
        assert!(state.items.contains_key(&credential_binding_id));
    }

    let check = authority
        .check_current(&connection_id, &connection_revision)
        .await
        .expect("committed exact binding should resolve locally");
    assert_eq!(check.availability, ConnectionAvailability::Ready);
    let snapshot = authority.snapshot();
    assert_eq!(snapshot.document_revision, 1);
    assert_eq!(
        snapshot.connections[0].credential_source,
        CredentialSource::KeychainStatic {}
    );

    let safe_surfaces = [
        format!("{authority:?}"),
        format!("{snapshot:?}"),
        serde_json::to_string(&snapshot).expect("serialize safe projection"),
        std::fs::read_to_string(
            app_config_directory
                .path()
                .join("application-settings.json"),
        )
        .expect("read primary settings mirror"),
        std::fs::read_to_string(
            app_config_directory
                .path()
                .join("application-settings.backup.json"),
        )
        .expect("read backup settings mirror"),
    ];
    for surface in safe_surfaces {
        assert!(!surface.contains(ACCESS_KEY_SENTINEL));
        assert!(!surface.contains(SECRET_SENTINEL));
        assert!(!surface.contains(TOKEN_SENTINEL));
    }
}

#[tokio::test]
async fn canceling_native_static_handoff_mutates_neither_keychain_nor_settings() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let (store, store_state) = fake_native_credential_store();
    let mut authority = first_run_authority_with_store(app_config_directory.path(), store);

    let outcome = authority
        .apply_with_native_static_handoff(
            ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Canceled".to_owned(),
                presentation_order: 0,
                endpoint: custom_endpoint(),
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::KeychainStatic,
            },
            canceled_static_credential(),
        )
        .await
        .expect("user cancellation is a safe outcome");

    assert_eq!(
        outcome,
        ConnectionMutationOutcome::NativeStaticCredentialCanceled
    );
    let state = store_state.lock().expect("fake Keychain lock");
    assert_eq!(state.add_count, 0);
    assert_eq!(state.delete_count, 0);
    assert!(state.items.is_empty());
    drop(state);
    assert_eq!(authority.snapshot().document_revision, 0);
    assert!(authority.snapshot().connections.is_empty());
    assert!(
        !app_config_directory
            .path()
            .join("application-settings.json")
            .exists()
    );
}

#[tokio::test]
async fn keychain_cleanup_waits_for_the_final_lease_of_the_superseded_binding() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let (store, store_state) = fake_native_credential_store();
    let mut authority = first_run_authority_with_store(app_config_directory.path(), store);

    let created = authority
        .apply_with_native_static_handoff(
            ConnectionChangeIntent::CreateConnection {
                expected_document_revision: 0,
                display_name: "Private".to_owned(),
                presentation_order: 0,
                endpoint: custom_endpoint(),
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential_source: CredentialSourceIntent::KeychainStatic,
            },
            submitted_static_credential("old-access", "old-secret", None),
        )
        .await
        .expect("create first static binding");
    let ConnectionMutationOutcome::Applied(created) = created else {
        panic!("static create must apply")
    };
    let ConnectionMutationTarget::Connection {
        connection_id,
        connection_revision: old_revision,
        credential_binding_id: old_binding,
    } = created.target
    else {
        panic!("static create returns Connection identities")
    };

    let mounted = authority
        .apply(ConnectionChangeIntent::CreateMountedRoot {
            expected_document_revision: 1,
            connection_id: connection_id.clone(),
            display_name: "Warehouse".to_owned(),
            bucket: "warehouse".to_owned(),
            prefix: "tables".to_owned(),
            region_binding: RegionBinding::ConnectionDefault,
        })
        .expect("create one Mount");
    let ConnectionMutationOutcome::Applied(mounted) = mounted else {
        panic!("Mount creation needs no handoff")
    };
    let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
        panic!("Mount creation returns its identity")
    };
    let old_lease = authority
        .acquire(AccessIntent {
            connection_id: connection_id.clone(),
            connection_revision: old_revision.clone(),
            target: RegistryDerivedTarget::MountedRoot {
                mount_id: mount_id.clone(),
            },
        })
        .await
        .expect("old Revision should acquire a lease");

    let replaced = authority
        .apply_with_native_static_handoff(
            ConnectionChangeIntent::ReplaceConnectionAccess {
                expected_document_revision: 2,
                connection_id: connection_id.clone(),
                expected_connection_revision: old_revision,
                endpoint: custom_endpoint(),
                addressing: Addressing::PathStyle,
                transport: TransportSecurity::HttpCleartext,
                credential: CredentialChangeIntent::Replace(CredentialSourceIntent::KeychainStatic),
            },
            submitted_static_credential("new-access", "new-secret", Some("new-token")),
        )
        .await
        .expect("replace static binding");
    let ConnectionMutationOutcome::Applied(replaced) = replaced else {
        panic!("static replacement must apply")
    };
    let ConnectionMutationTarget::Connection {
        credential_binding_id: new_binding,
        ..
    } = replaced.target
    else {
        panic!("static replacement returns Connection identities")
    };
    assert_ne!(new_binding, old_binding);
    assert_eq!(authority.snapshot().credential_cleanup_tombstone_count, 1);

    let deferred = authority
        .reconcile_credential_cleanup()
        .await
        .expect("cleanup scan should remain safe while old lease is live");
    assert_eq!(deferred.deleted_binding_count, 0);
    assert_eq!(deferred.deferred_active_binding_count, 1);
    assert_eq!(deferred.document_revision, 3);
    {
        let state = store_state.lock().expect("fake Keychain lock");
        assert_eq!(state.items.len(), 2);
        assert!(state.items.contains_key(&old_binding));
        assert!(state.items.contains_key(&new_binding));
    }

    drop(old_lease);
    let completed = authority
        .reconcile_credential_cleanup()
        .await
        .expect("final lease release admits exact binding cleanup");
    assert_eq!(completed.deleted_binding_count, 1);
    assert_eq!(completed.deferred_active_binding_count, 0);
    assert_eq!(completed.document_revision, 4);
    assert_eq!(authority.snapshot().credential_cleanup_tombstone_count, 0);
    let state = store_state.lock().expect("fake Keychain lock");
    assert_eq!(state.items.len(), 1);
    assert!(!state.items.contains_key(&old_binding));
    assert!(state.items.contains_key(&new_binding));
}

#[test]
fn mount_identity_is_native_and_connection_delete_removes_mount_but_retains_tombstone() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut authority = first_run_authority(app_config_directory.path());
    let (connection_id, connection_revision, _) =
        create_anonymous_connection(&mut authority, 0, "Analytics");

    let mounted = authority
        .apply(ConnectionChangeIntent::CreateMountedRoot {
            expected_document_revision: 1,
            connection_id: connection_id.clone(),
            display_name: "Warehouse".to_owned(),
            bucket: "warehouse".to_owned(),
            prefix: "paimon/orders".to_owned(),
            region_binding: RegionBinding::ConnectionDefault,
        })
        .expect("create mounted Root specification");
    let ConnectionMutationOutcome::Applied(mounted) = mounted else {
        panic!("mount creation cannot require credential entry")
    };
    let ConnectionMutationTarget::MountedRoot {
        mount_id,
        connection_id: mounted_connection_id,
    } = mounted.target
    else {
        panic!("mount creation returns its native identity")
    };
    assert_native_identity(&mount_id, "mount.");
    assert_eq!(mounted_connection_id, connection_id);
    assert_eq!(authority.snapshot().mounted_roots.len(), 1);

    let deleted = authority
        .apply(ConnectionChangeIntent::DeleteConnection {
            expected_document_revision: 2,
            connection_id: connection_id.clone(),
            expected_connection_revision: connection_revision,
        })
        .expect("delete Connection through the authority");
    let ConnectionMutationOutcome::Applied(deleted) = deleted else {
        panic!("deletion cannot require credential entry")
    };
    assert_eq!(
        deleted.target,
        ConnectionMutationTarget::DeletedConnection { connection_id }
    );
    let snapshot = authority.snapshot();
    assert!(snapshot.connections.is_empty());
    assert!(snapshot.mounted_roots.is_empty());
    assert_eq!(snapshot.connection_deletion_tombstone_count, 1);
}

#[tokio::test]
async fn reconciliation_completes_a_deletion_with_no_keychain_obligation() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut authority = first_run_authority(app_config_directory.path());
    let (connection_id, connection_revision, _) =
        create_anonymous_connection(&mut authority, 0, "Ephemeral");
    authority
        .apply(ConnectionChangeIntent::DeleteConnection {
            expected_document_revision: 1,
            connection_id,
            expected_connection_revision: connection_revision,
        })
        .expect("durably delete the anonymous Connection");
    assert_eq!(authority.snapshot().connection_deletion_tombstone_count, 1);

    let outcome = authority
        .reconcile_credential_cleanup()
        .await
        .expect("reconcile the deletion with no external-secret work");

    assert_eq!(outcome.completed_deletion_count, 1);
    assert_eq!(outcome.document_revision, 3);
    assert_eq!(authority.snapshot().connection_deletion_tombstone_count, 0);
}

#[test]
fn stale_document_and_connection_revisions_fail_before_any_mutation() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut authority = first_run_authority(app_config_directory.path());
    let (connection_id, current_revision, _) =
        create_anonymous_connection(&mut authority, 0, "Analytics");

    let stale_document = authority
        .apply(ConnectionChangeIntent::UpdateConnectionPresentation {
            expected_document_revision: 0,
            connection_id: connection_id.clone(),
            display_name: "Stale".to_owned(),
            presentation_order: 0,
        })
        .expect_err("stale document revision must fail closed");
    assert!(matches!(
        stale_document,
        ConnectionAuthorityError::StaleDocumentRevision {
            expected: 0,
            actual: 1
        }
    ));

    let stale_connection = authority
        .apply(ConnectionChangeIntent::DeleteConnection {
            expected_document_revision: 1,
            connection_id,
            expected_connection_revision: "revision.stale".to_owned(),
        })
        .expect_err("stale Connection Revision must fail closed");
    assert!(matches!(
        stale_connection,
        ConnectionAuthorityError::StaleConnectionRevision { actual, .. }
            if actual == current_revision
    ));
    assert_eq!(authority.snapshot().document_revision, 1);
    assert_eq!(authority.snapshot().connections.len(), 1);
}

#[test]
fn projection_orders_connections_by_presentation_then_native_identity() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open isolated application settings")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("isolated settings must begin at first run"),
    };
    for connection in [
        ConnectionRecord {
            connection_id: "connection.z".to_owned(),
            display_name: "Z".to_owned(),
            presentation_order: 1,
            connection_revision: "revision.z".to_owned(),
            endpoint: custom_endpoint(),
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential_binding: CredentialBinding {
                binding_id: "binding.z".to_owned(),
                source: CredentialSource::Anonymous {},
            },
        },
        ConnectionRecord {
            connection_id: "connection.b".to_owned(),
            display_name: "B".to_owned(),
            presentation_order: 0,
            connection_revision: "revision.b".to_owned(),
            endpoint: custom_endpoint(),
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential_binding: CredentialBinding {
                binding_id: "binding.b".to_owned(),
                source: CredentialSource::Anonymous {},
            },
        },
        ConnectionRecord {
            connection_id: "connection.a".to_owned(),
            display_name: "A".to_owned(),
            presentation_order: 0,
            connection_revision: "revision.a".to_owned(),
            endpoint: custom_endpoint(),
            addressing: Addressing::PathStyle,
            transport: TransportSecurity::HttpCleartext,
            credential_binding: CredentialBinding {
                binding_id: "binding.a".to_owned(),
                source: CredentialSource::Anonymous {},
            },
        },
    ] {
        let revision = settings.snapshot().document_revision();
        settings
            .apply(revision, SettingsMutation::CreateConnection { connection })
            .expect("seed valid Connection");
    }
    settings
        .apply(
            3,
            SettingsMutation::CreateMountedRoot {
                mounted_root: MountedRootRecord {
                    mount_id: "mount.z".to_owned(),
                    connection_id: "connection.z".to_owned(),
                    display_name: "Z".to_owned(),
                    bucket: "z".to_owned(),
                    prefix: String::new(),
                    region_binding: RegionBinding::ConnectionDefault,
                },
            },
        )
        .expect("seed valid mount");

    let snapshot = ConnectionAuthority::new(settings).snapshot();
    let connection_ids = snapshot
        .connections
        .iter()
        .map(|connection| connection.connection_id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        connection_ids,
        ["connection.a", "connection.b", "connection.z"]
    );
}

#[tokio::test]
async fn anonymous_lease_survives_edit_until_explicit_revocation_and_delete_revokes_every_revision()
{
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut authority = first_run_authority(app_config_directory.path());
    let (connection_id, old_revision, _) =
        create_anonymous_connection(&mut authority, 0, "Analytics");
    let mounted = authority
        .apply(ConnectionChangeIntent::CreateMountedRoot {
            expected_document_revision: 1,
            connection_id: connection_id.clone(),
            display_name: "Warehouse".to_owned(),
            bucket: "warehouse".to_owned(),
            prefix: "paimon/orders".to_owned(),
            region_binding: RegionBinding::ConnectionDefault,
        })
        .expect("create Mounted Root Specification");
    let ConnectionMutationOutcome::Applied(mounted) = mounted else {
        panic!("mount creation cannot require credential handoff")
    };
    let ConnectionMutationTarget::MountedRoot { mount_id, .. } = mounted.target else {
        panic!("mount creation returns its native identity")
    };

    let check = authority
        .check_current(&connection_id, &old_revision)
        .await
        .expect("check exact anonymous Connection Revision locally");
    assert_eq!(check.availability, ConnectionAvailability::Ready);
    assert_eq!(check.proof, ConnectionCheckProof::LocalConstructionOnly);

    let old_lease = authority
        .acquire(AccessIntent {
            connection_id: connection_id.clone(),
            connection_revision: old_revision.clone(),
            target: RegistryDerivedTarget::MountedRoot {
                mount_id: mount_id.clone(),
            },
        })
        .await
        .expect("acquire anonymous lease for one registry-derived target");
    assert!(old_lease.authorize_request().is_ok());
    assert!(old_lease.admit_completion());

    let revised = authority
        .apply(ConnectionChangeIntent::ReplaceConnectionAccess {
            expected_document_revision: 2,
            connection_id: connection_id.clone(),
            expected_connection_revision: old_revision.clone(),
            endpoint: ConnectionEndpoint::AwsRegional {
                region: "us-west-2".to_owned(),
            },
            addressing: Addressing::VirtualHostedStyle,
            transport: TransportSecurity::HttpsSystemTrust,
            credential: CredentialChangeIntent::KeepCurrent,
        })
        .expect("publish a fresh Connection Revision");
    let ConnectionMutationOutcome::Applied(revised) = revised else {
        panic!("retained anonymous binding needs no native handoff")
    };
    let ConnectionMutationTarget::Connection {
        connection_revision: current_revision,
        ..
    } = revised.target
    else {
        panic!("access edit returns the current Connection Revision")
    };

    assert!(
        old_lease.authorize_request().is_ok(),
        "access edit alone does not revoke an already-issued old Revision"
    );
    let current_lease = authority
        .acquire(AccessIntent {
            connection_id: connection_id.clone(),
            connection_revision: current_revision.clone(),
            target: RegistryDerivedTarget::MountedRoot {
                mount_id: mount_id.clone(),
            },
        })
        .await
        .expect("acquire an independent current-Revision lease");

    let revoked = authority
        .revoke_previous(&connection_id, &current_revision)
        .expect("revoke only prior live Connection Revisions");
    assert_eq!(revoked.revoked_revision_count, 1);
    assert_eq!(revoked.affected_active_lease_count, 1);
    assert_eq!(
        old_lease.authorize_request(),
        Err(AccessLeaseError::Revoked)
    );
    assert!(!old_lease.admit_completion());
    assert!(current_lease.authorize_request().is_ok());
    assert!(current_lease.admit_completion());

    authority
        .apply(ConnectionChangeIntent::DeleteConnection {
            expected_document_revision: 3,
            connection_id,
            expected_connection_revision: current_revision,
        })
        .expect("durably delete Connection and revoke all of its Revisions");
    assert_eq!(
        current_lease.authorize_request(),
        Err(AccessLeaseError::Revoked)
    );
    assert!(!current_lease.admit_completion());
}
