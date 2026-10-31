//! WP10b settings, vault-envelope, trust and acquisition scenarios over
//! disposable JSON and an in-memory vault. No network, sheet or real secret.

use super::application_settings::{
    ConnectionAccessV1, ConnectionRecord, CredentialBinding, CredentialSource, NativeSettings,
    SettingsApplyError, SettingsMutation, SettingsStartup,
};
use super::connection_registry::sftp_access::{SftpAcquisitionError, SftpBindingRequest};
use super::connection_registry::{
    ConnectionAuthority, ConnectionAuthorityError, ConnectionAvailability, ConnectionChangeIntent,
    ConnectionMutationOutcome, NativeCredentialPayload, NativeCredentialPresentationError,
    NativeCredentialStore, NativeCredentialStoreError, NativeSftpCredential,
    NativeStaticCredentialPresenter, NativeStaticCredentialPromptOutcome,
};
use super::sftp_host_key::{
    SftpHostKeyObservation, SftpHostKeyObservationKind, SftpHostKeyObservations,
};
use super::sftp_settings::{
    SftpAuthenticationMethodV1, SftpConnectionSettingsV1, SftpHostKeyTrustV1,
    SftpMountedRootSettingsV1,
};
use super::workspace_browser::driver::sftp::{SftpSecret, tests_support::generated_key};
use russh::keys::ssh_key::{Algorithm, Fingerprint};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;
use zeroize::Zeroizing;

fn s3_v6() -> Value {
    json!({
        "format":"prisena.application-settings","schemaVersion":6,"documentRevision":3,
        "connections":[{
            "connectionId":"connection.s3","displayName":"Warehouse","presentationOrder":0,
            "connectionRevision":"revision.s3",
            "access":{"protocol":"s3","config":{
                "endpoint":{"kind":"custom","baseUrl":"https://storage.example","signingRegion":"us-east-1","defaultBucketRegion":"us-east-1"},
                "addressing":"pathStyle","transport":"httpsSystemTrust"}},
            "credentialBinding":{"bindingId":"binding.s3","source":{"kind":"vaultStatic"}}
        }],
        "mountedRoots":[{"mountId":"mount.s3","connectionId":"connection.s3","displayName":"Orders",
            "root":{"protocol":"s3","config":{"bucket":"warehouse","prefix":"orders","regionBinding":{"kind":"connectionDefault"}}}}],
        "connectionDeletionTombstones":[],
        "credentialCleanupTombstones":[{"connectionId":"connection.s3","vaultBindingId":"binding.old"}],
        "appearance":{"mode":"dark"}
    })
}

fn sftp_access(host: &str) -> Value {
    json!({"protocol":"sftp","config":{"schemaVersion":1,"host":host,"port":22,"username":"browse","authentication":"password"}})
}

fn trust(host: &str, epoch: u64) -> Value {
    json!({"host":host,"port":22,"algorithm":"ssh-ed25519",
        "fingerprint":Fingerprint::Sha256([3; 32]).to_string(),"trustEpoch":epoch,"confirmedAtUnixMs":5})
}

fn sftp_v7() -> Value {
    let mut value = s3_v6();
    value["schemaVersion"] = json!(7);
    value["connections"].as_array_mut().unwrap().push(json!({
        "connectionId":"connection.sftp","displayName":"Files","presentationOrder":1,
        "connectionRevision":"revision.sftp","access":sftp_access("sftp.example.com"),
        "credentialBinding":{"bindingId":"binding.sftp","source":{"kind":"vaultStatic"}},
        "hostKeyTrust":trust("sftp.example.com", 2)
    }));
    value["mountedRoots"].as_array_mut().unwrap().push(json!({
        "mountId":"mount.sftp","connectionId":"connection.sftp","displayName":"Raw",
        "root":{"protocol":"sftp","config":{"absolutePath":"/data/raw"}}
    }));
    value
}

fn write_document(value: &Value) -> (TempDir, Vec<u8>) {
    let directory = TempDir::new().unwrap();
    let bytes = serde_json::to_vec_pretty(value).unwrap();
    fs::write(directory.path().join("application-settings.json"), &bytes).unwrap();
    (directory, bytes)
}

fn open(directory: &TempDir) -> SettingsStartup {
    NativeSettings::open(directory.path()).unwrap()
}

fn ready(directory: &TempDir) -> NativeSettings {
    match open(directory) {
        SettingsStartup::Ready(settings) => settings,
        other => panic!("expected ready settings: {other:?}"),
    }
}

fn primary(directory: &TempDir) -> Value {
    serde_json::from_slice(&fs::read(directory.path().join("application-settings.json")).unwrap())
        .unwrap()
}

#[test]
fn a_v6_document_reads_unchanged_and_commits_as_v7() {
    let original = s3_v6();
    let (directory, bytes) = write_document(&original);
    let mut settings = ready(&directory);
    assert_eq!(
        fs::read(directory.path().join("application-settings.json")).unwrap(),
        bytes,
        "reading never rewrites the mirror"
    );
    assert_eq!(settings.snapshot().document_revision(), 3);
    assert!(
        settings.snapshot().connections()[0]
            .host_key_trust
            .is_none()
    );
    settings
        .apply(
            3,
            SettingsMutation::UpdateConnectionPresentation {
                connection_id: "connection.s3".into(),
                display_name: "Renamed".into(),
                presentation_order: 0,
            },
        )
        .unwrap();
    let committed = primary(&directory);
    assert_eq!(committed["schemaVersion"], 7);
    assert_eq!(committed["documentRevision"], 4);
    for key in ["mountedRoots", "credentialCleanupTombstones", "appearance"] {
        assert_eq!(committed[key], original[key], "{key}");
    }
    assert_eq!(
        committed["connections"][0]["access"],
        original["connections"][0]["access"]
    );
    assert!(committed["connections"][0].get("hostKeyTrust").is_none());
}

#[test]
fn a_v6_document_carrying_sftp_or_trust_is_preserved_as_damaged() {
    let mut with_sftp = sftp_v7();
    with_sftp["schemaVersion"] = json!(6);
    let mut trust_only = s3_v6();
    trust_only["connections"][0]["hostKeyTrust"] = trust("storage.example", 1);
    let mut sftp_root = s3_v6();
    sftp_root["mountedRoots"][0]["root"] =
        json!({"protocol":"sftp","config":{"absolutePath":"/data"}});
    for document in [with_sftp, trust_only, sftp_root] {
        let (directory, bytes) = write_document(&document);
        assert!(matches!(open(&directory), SettingsStartup::Damaged(_)));
        assert_eq!(
            fs::read(directory.path().join("application-settings.json")).unwrap(),
            bytes
        );
    }
}

#[test]
fn a_v7_sftp_connection_mount_and_trust_round_trip() {
    let original = sftp_v7();
    let (directory, _) = write_document(&original);
    let mut settings = ready(&directory);
    let snapshot = settings.snapshot();
    let connection = &snapshot.connections()[1];
    let ConnectionAccessV1::Sftp(access) = &connection.access else {
        panic!("an SFTP Connection");
    };
    assert_eq!(access.host(), "sftp.example.com");
    assert_eq!(
        access.authentication(),
        SftpAuthenticationMethodV1::Password
    );
    let trust = connection.host_key_trust.as_ref().unwrap();
    assert_eq!((trust.trust_epoch(), trust.sha256()), (2, Some([3; 32])));
    assert_eq!(
        snapshot.mounted_roots()[1]
            .root
            .sftp()
            .unwrap()
            .absolute_path(),
        "/data/raw"
    );
    settings
        .apply(
            3,
            SettingsMutation::UpdateConnectionPresentation {
                connection_id: "connection.sftp".into(),
                display_name: "Renamed".into(),
                presentation_order: 1,
            },
        )
        .unwrap();
    let committed = primary(&directory);
    assert_eq!(
        committed["connections"][1]["hostKeyTrust"],
        original["connections"][1]["hostKeyTrust"]
    );
    assert_eq!(committed["mountedRoots"][1], original["mountedRoots"][1]);
}

#[test]
fn v7_trust_records_belong_to_their_sftp_endpoint_and_vault_source() {
    let mut other_host = sftp_v7();
    other_host["connections"][1]["hostKeyTrust"] = trust("other.example.com", 1);
    let mut on_s3 = sftp_v7();
    on_s3["connections"][0]["hostKeyTrust"] = trust("storage.example", 1);
    let mut anonymous = sftp_v7();
    anonymous["connections"][1]["credentialBinding"]["source"] = json!({"kind":"anonymous"});
    let mut s3_root_on_sftp = sftp_v7();
    s3_root_on_sftp["mountedRoots"][1]["connectionId"] = json!("connection.s3");
    let mut zero_epoch = sftp_v7();
    zero_epoch["connections"][1]["hostKeyTrust"]["trustEpoch"] = json!(0);
    for document in [other_host, on_s3, anonymous, s3_root_on_sftp, zero_epoch] {
        let (directory, _) = write_document(&document);
        assert!(matches!(open(&directory), SettingsStartup::Damaged(_)));
    }
}

fn sftp_record(trust: Option<SftpHostKeyTrustV1>) -> ConnectionRecord {
    ConnectionRecord {
        connection_id: "connection.new".into(),
        display_name: "New".into(),
        presentation_order: 0,
        connection_revision: "revision.new".into(),
        access: ConnectionAccessV1::Sftp(
            SftpConnectionSettingsV1::new(
                "sftp.example.com",
                22,
                "browse",
                SftpAuthenticationMethodV1::Password,
            )
            .unwrap(),
        ),
        credential_binding: CredentialBinding {
            binding_id: "binding.new".into(),
            source: CredentialSource::VaultStatic {},
        },
        host_key_trust: trust,
    }
}

fn pin(host: &str, port: u16, epoch: u64) -> SftpHostKeyTrustV1 {
    SftpHostKeyTrustV1::new(host, port, "ssh-ed25519", [4; 32], epoch, 0).unwrap()
}

#[test]
fn trust_mutations_follow_epochs_and_the_endpoint() {
    let directory = TempDir::new().unwrap();
    let SettingsStartup::FirstRun(mut settings) = open(&directory) else {
        panic!("first run");
    };
    assert!(matches!(
        settings.apply(
            0,
            SettingsMutation::CreateConnection {
                connection: sftp_record(Some(pin("sftp.example.com", 22, 1))),
            },
        ),
        Err(SettingsApplyError::InvalidMutation)
    ));
    settings
        .apply(
            0,
            SettingsMutation::CreateConnection {
                connection: sftp_record(None),
            },
        )
        .unwrap();
    let set = |expected_trust_epoch, trust| SettingsMutation::SetSftpHostKeyTrust {
        connection_id: "connection.new".into(),
        expected_connection_revision: "revision.new".into(),
        expected_trust_epoch,
        trust,
    };
    for refused in [
        set(0, pin("sftp.example.com", 22, 2)),
        set(1, pin("sftp.example.com", 22, 2)),
        set(0, pin("other.example.com", 22, 1)),
        set(0, pin("sftp.example.com", 2222, 1)),
    ] {
        assert!(settings.apply(1, refused).is_err());
    }
    settings
        .apply(1, set(0, pin("sftp.example.com", 22, 1)))
        .unwrap();
    settings
        .apply(2, set(1, pin("sftp.example.com", 22, 2)))
        .unwrap();
    assert!(
        settings
            .apply(3, set(1, pin("sftp.example.com", 22, 2)))
            .is_err(),
        "a replayed confirmation of an older epoch is refused"
    );
    let replace = |revision: &str, host: &str| SettingsMutation::ReplaceConnectionAccess {
        connection_id: "connection.new".into(),
        expected_connection_revision: revision.into(),
        connection_revision: format!("{revision}.next"),
        access: ConnectionAccessV1::Sftp(
            SftpConnectionSettingsV1::new(host, 22, "other", SftpAuthenticationMethodV1::Password)
                .unwrap(),
        ),
        credential_binding: CredentialBinding {
            binding_id: format!("binding.{revision}"),
            source: CredentialSource::VaultStatic {},
        },
    };
    // The same endpoint keeps its key; another endpoint starts untrusted.
    settings
        .apply(3, replace("revision.new", "sftp.example.com"))
        .unwrap();
    let trust = settings.snapshot().connections()[0].host_key_trust.clone();
    assert_eq!(trust.map(|trust| trust.trust_epoch()), Some(2));
    settings
        .apply(4, replace("revision.new.next", "moved.example.com"))
        .unwrap();
    assert!(
        settings.snapshot().connections()[0]
            .host_key_trust
            .is_none()
    );
    assert!(matches!(
        settings.apply(
            5,
            SettingsMutation::ReplaceDesiredConfiguration {
                connections: vec![sftp_record(Some(pin("sftp.example.com", 22, 1)))],
                mounted_roots: Vec::new(),
                preferences: Box::default(),
            },
        ),
        Err(SettingsApplyError::InvalidMutation)
    ));
}

/// An in-memory vault with the native adapter's lock behavior.
#[derive(Clone, Default)]
pub(crate) struct FakeVault {
    pub(crate) items: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    pub(crate) locked: Arc<AtomicBool>,
}

impl FakeVault {
    pub(crate) fn store(&self) -> NativeCredentialStore {
        let (add, read, delete) = (self.clone(), self.clone(), self.clone());
        NativeCredentialStore::new(
            move |binding, payload: NativeCredentialPayload| {
                let vault = add.clone();
                async move {
                    if vault.locked.load(Ordering::SeqCst) {
                        return Err(NativeCredentialStoreError::Locked);
                    }
                    vault
                        .items
                        .lock()
                        .unwrap()
                        .insert(binding, payload.as_bytes().to_vec());
                    Ok(())
                }
            },
            move |binding| {
                let vault = read.clone();
                async move {
                    if vault.locked.load(Ordering::SeqCst) {
                        return Err(NativeCredentialStoreError::Locked);
                    }
                    let bytes = vault.items.lock().unwrap().get(&binding).cloned();
                    bytes
                        .ok_or(NativeCredentialStoreError::Missing)
                        .and_then(|bytes| {
                            NativeCredentialPayload::new(bytes)
                                .map_err(|_| NativeCredentialStoreError::Misconfigured)
                        })
                }
            },
            move |binding| {
                let vault = delete.clone();
                async move {
                    vault.items.lock().unwrap().remove(&binding);
                    Ok(())
                }
            },
        )
    }
}

pub(crate) fn authority(vault: &FakeVault) -> (TempDir, ConnectionAuthority) {
    let directory = TempDir::new().unwrap();
    let SettingsStartup::FirstRun(settings) = open(&directory) else {
        panic!("first run");
    };
    (
        directory,
        ConnectionAuthority::new_with_native_credential_store(settings, vault.store()),
    )
}

fn presenter(outcome: NativeStaticCredentialPromptOutcome) -> NativeStaticCredentialPresenter {
    NativeStaticCredentialPresenter::new(move || async move { Ok(outcome) })
}

fn config(method: SftpAuthenticationMethodV1) -> SftpConnectionSettingsV1 {
    SftpConnectionSettingsV1::new("sftp.example.com", 22, "browse", method).unwrap()
}

pub(crate) async fn create_sftp(
    authority: &mut ConnectionAuthority,
    method: SftpAuthenticationMethodV1,
) -> String {
    let credential = match method {
        SftpAuthenticationMethodV1::Password => {
            NativeSftpCredential::password(Zeroizing::new("synthetic-password".into())).unwrap()
        }
        SftpAuthenticationMethodV1::OpenSshPrivateKey => NativeSftpCredential::private_key(
            generated_key(Algorithm::Ed25519, Some("pass")),
            Some(Zeroizing::new("pass".into())),
        )
        .unwrap(),
    };
    let outcome = authority
        .apply_with_native_static_handoff(
            ConnectionChangeIntent::CreateSftpConnection {
                expected_document_revision: authority.snapshot().document_revision,
                display_name: "Files".into(),
                presentation_order: 0,
                config: config(method),
            },
            presenter(NativeStaticCredentialPromptOutcome::SubmittedSftp(
                credential,
            )),
        )
        .await
        .unwrap();
    let ConnectionMutationOutcome::Applied(_) = outcome else {
        panic!("applied: {outcome:?}");
    };
    authority.snapshot().connections[0].connection_id.clone()
}

#[tokio::test]
async fn sftp_creation_stages_one_pssh_envelope_of_the_configured_method_only() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let prepared = authority
        .prepare_native_static_change(ConnectionChangeIntent::CreateSftpConnection {
            expected_document_revision: 0,
            display_name: "Files".into(),
            presentation_order: 0,
            config: config(SftpAuthenticationMethodV1::OpenSshPrivateKey),
        })
        .unwrap();
    let prompt = prepared.sftp_prompt().unwrap();
    assert_eq!(
        (prompt.host.as_str(), prompt.port, prompt.username.as_str()),
        ("sftp.example.com", 22, "browse")
    );
    assert!(prepared.hdfs_client_principal().is_none());
    // A password submitted for a key-configured Connection stages nothing.
    let mismatch = authority
        .apply_prepared_native_static(
            prepared,
            presenter(NativeStaticCredentialPromptOutcome::SubmittedSftp(
                NativeSftpCredential::password(Zeroizing::new("pw".into())).unwrap(),
            )),
        )
        .await;
    assert!(matches!(
        mismatch,
        Err(ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::InvalidInput
        })
    ));
    assert!(vault.items.lock().unwrap().is_empty());
    assert!(authority.snapshot().connections.is_empty());

    let id = create_sftp(&mut authority, SftpAuthenticationMethodV1::Password).await;
    let snapshot = authority.snapshot();
    let connection = &snapshot.connections[0];
    assert_eq!(connection.connection_id, id);
    assert!(connection.host_key_trust.is_none());
    let stored = vault
        .items
        .lock()
        .unwrap()
        .get(&connection.credential_binding_id)
        .cloned()
        .unwrap();
    assert_eq!(&stored[..4], b"PSSH");
    let encoded = serde_json::to_string(&snapshot).unwrap();
    assert!(!encoded.contains("synthetic-password"));
    // SFTP Mounts carry absolute paths; S3 bucket intents are refused.
    let root = authority
        .apply(ConnectionChangeIntent::CreateSftpMountedRoot {
            expected_document_revision: snapshot.document_revision,
            connection_id: id.clone(),
            display_name: "Raw".into(),
            root: SftpMountedRootSettingsV1::new("/data/raw").unwrap(),
        })
        .unwrap();
    assert!(matches!(root, ConnectionMutationOutcome::Applied(_)));
    assert!(matches!(
        authority.apply(ConnectionChangeIntent::CreateMountedRoot {
            expected_document_revision: authority.snapshot().document_revision,
            connection_id: id,
            display_name: "Bucket".into(),
            bucket: "bucket".into(),
            prefix: String::new(),
            region_binding: crate::application_settings::RegionBinding::ConnectionDefault,
        }),
        Err(ConnectionAuthorityError::UnsupportedProtocol)
    ));
}

#[tokio::test]
async fn the_local_check_reads_the_exact_envelope_and_reports_lock_or_absence() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_sftp(
        &mut authority,
        SftpAuthenticationMethodV1::OpenSshPrivateKey,
    )
    .await;
    let revision = authority.snapshot().connections[0]
        .connection_revision
        .clone();
    async fn check(
        authority: &ConnectionAuthority,
        id: &str,
        revision: &str,
    ) -> ConnectionAvailability {
        authority
            .check_current(id, revision)
            .await
            .unwrap()
            .availability
    }
    assert_eq!(
        check(&authority, &id, &revision).await,
        ConnectionAvailability::Ready
    );
    vault.locked.store(true, Ordering::SeqCst);
    assert_eq!(
        check(&authority, &id, &revision).await,
        ConnectionAvailability::Locked
    );
    vault.locked.store(false, Ordering::SeqCst);
    let binding = authority.snapshot().connections[0]
        .credential_binding_id
        .clone();
    vault
        .items
        .lock()
        .unwrap()
        .insert(binding.clone(), b"PSKC\x02not-sftp".to_vec());
    assert_eq!(
        check(&authority, &id, &revision).await,
        ConnectionAvailability::Misconfigured
    );
    vault.items.lock().unwrap().remove(&binding);
    assert_eq!(
        check(&authority, &id, &revision).await,
        ConnectionAvailability::Missing
    );
}

fn document_revision(authority: &ConnectionAuthority) -> u64 {
    authority.snapshot().document_revision
}

fn request(authority: &ConnectionAuthority, epoch: u64) -> SftpBindingRequest {
    let connection = &authority.snapshot().connections[0];
    SftpBindingRequest {
        connection_id: connection.connection_id.clone(),
        connection_revision: connection.connection_revision.clone(),
        credential_binding_id: connection.credential_binding_id.clone(),
        trust_epoch: epoch,
    }
}

fn observe(
    authority: &ConnectionAuthority,
    kind: SftpHostKeyObservationKind,
    epoch: u64,
    sha256: [u8; 32],
) -> String {
    let connection = &authority.snapshot().connections[0];
    let id = SftpHostKeyObservations::mint_id().unwrap();
    authority.sftp_host_keys().record(SftpHostKeyObservation {
        id: id.clone(),
        connection_id: connection.connection_id.clone(),
        connection_revision: connection.connection_revision.clone(),
        trust_epoch: epoch,
        host: "sftp.example.com".into(),
        port: 22,
        algorithm: "ssh-ed25519".into(),
        sha256,
        fingerprint: Fingerprint::Sha256(sha256).to_string(),
        kind,
        observed_at_unix_ms: 9,
    });
    id
}

#[tokio::test]
async fn acquisition_is_per_operation_and_refuses_lock_stale_bindings_and_unresolved_trust() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    create_sftp(&mut authority, SftpAuthenticationMethodV1::Password).await;
    let material = authority
        .begin_sftp_acquisition(&request(&authority, 0))
        .unwrap()
        .resolve()
        .await
        .unwrap();
    assert!(material.0.host_key.is_none(), "nothing trusted yet");
    assert_eq!(material.0.endpoint.host, "sftp.example.com");
    assert!(
        matches!(&material.0.secret, SftpSecret::Password(text) if text.as_str() == "synthetic-password")
    );
    // Lock blocks only later acquisition: the issued material is untouched.
    vault.locked.store(true, Ordering::SeqCst);
    assert_eq!(
        authority
            .begin_sftp_acquisition(&request(&authority, 0))
            .unwrap()
            .resolve()
            .await
            .unwrap_err(),
        SftpAcquisitionError::CredentialUnavailable(ConnectionAvailability::Locked)
    );
    assert!(
        matches!(&material.0.secret, SftpSecret::Password(text) if text.as_str() == "synthetic-password")
    );
    vault.locked.store(false, Ordering::SeqCst);
    assert_eq!(
        authority
            .begin_sftp_acquisition(&request(&authority, 1))
            .unwrap_err(),
        SftpAcquisitionError::ConfigurationChanged
    );
    let mut stale = request(&authority, 0);
    stale.connection_revision = "revision.old".into();
    assert_eq!(
        authority.begin_sftp_acquisition(&stale).unwrap_err(),
        SftpAcquisitionError::ConfigurationChanged
    );
    // An unresolved first contact stops new connections until resolved.
    let observation = observe(
        &authority,
        SftpHostKeyObservationKind::FirstContact,
        0,
        [1; 32],
    );
    assert_eq!(
        authority
            .begin_sftp_acquisition(&request(&authority, 0))
            .unwrap_err(),
        SftpAcquisitionError::TrustUnresolved
    );
    let id = authority.snapshot().connections[0].connection_id.clone();
    authority
        .clear_sftp_host_key_observation(&id, &observation)
        .unwrap();
    assert!(
        authority
            .begin_sftp_acquisition(&request(&authority, 0))
            .is_ok()
    );
}

#[tokio::test]
async fn host_key_trust_is_confirmed_only_from_a_current_native_observation() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_sftp(&mut authority, SftpAuthenticationMethodV1::Password).await;

    // First contact: shown with its facts, confirmable once, natively.
    let first = observe(
        &authority,
        SftpHostKeyObservationKind::FirstContact,
        0,
        [1; 32],
    );
    let projected = authority.snapshot().connections[0]
        .host_key_observation
        .clone()
        .unwrap();
    assert_eq!(projected.observation_id, first);
    assert_eq!(projected.kind, SftpHostKeyObservationKind::FirstContact);
    assert_eq!(
        projected.fingerprint,
        Fingerprint::Sha256([1; 32]).to_string()
    );
    // The WebView can name a reference only: a forged one is refused.
    let forged = SftpHostKeyObservations::mint_id().unwrap();
    assert!(matches!(
        authority.prepare_sftp_host_key_confirmation(document_revision(&authority), &id, &forged),
        Err(ConnectionAuthorityError::SftpHostKeyObservationStale)
    ));
    let prepared = authority
        .prepare_sftp_host_key_confirmation(document_revision(&authority), &id, &first)
        .unwrap();
    assert_eq!(prepared.facts().host, "sftp.example.com");
    assert_eq!(prepared.facts().previous_fingerprint, None);
    authority
        .apply_sftp_host_key_confirmation(prepared)
        .unwrap();
    let connection = authority.snapshot().connections[0].clone();
    let trust = connection.host_key_trust.unwrap();
    assert_eq!(trust.trust_epoch(), 1);
    assert_eq!(trust.sha256(), Some([1; 32]));
    assert!(connection.host_key_observation.is_none());
    let material = authority
        .begin_sftp_acquisition(&request(&authority, 1))
        .unwrap()
        .resolve()
        .await
        .unwrap();
    let pin = material.0.host_key.unwrap();
    assert_eq!((pin.algorithm(), pin.sha256()), ("ssh-ed25519", [1; 32]));

    // An observation of the old epoch can no longer be shown or confirmed.
    let old = observe(
        &authority,
        SftpHostKeyObservationKind::FirstContact,
        0,
        [2; 32],
    );
    assert!(
        authority.snapshot().connections[0]
            .host_key_observation
            .is_none()
    );
    assert!(
        authority
            .prepare_sftp_host_key_confirmation(document_revision(&authority), &id, &old)
            .is_err()
    );
    assert!(
        authority
            .begin_sftp_acquisition(&request(&authority, 1))
            .is_ok()
    );

    // Changed: shows both keys, never re-trusts automatically, and a
    // replacement observed between preparation and commit is refused.
    let changed = observe(&authority, SftpHostKeyObservationKind::Changed, 1, [5; 32]);
    assert_eq!(
        authority
            .begin_sftp_acquisition(&request(&authority, 1))
            .unwrap_err(),
        SftpAcquisitionError::TrustUnresolved
    );
    let prepared = authority
        .prepare_sftp_host_key_confirmation(document_revision(&authority), &id, &changed)
        .unwrap();
    assert_eq!(
        prepared.facts().previous_fingerprint.as_deref(),
        Some(Fingerprint::Sha256([1; 32]).to_string().as_str())
    );
    let newer = observe(&authority, SftpHostKeyObservationKind::Changed, 1, [6; 32]);
    assert!(matches!(
        authority.apply_sftp_host_key_confirmation(prepared),
        Err(ConnectionAuthorityError::SftpHostKeyObservationStale)
    ));
    assert_eq!(
        authority.snapshot().connections[0]
            .host_key_trust
            .as_ref()
            .and_then(SftpHostKeyTrustV1::sha256),
        Some([1; 32]),
        "the trusted key is unchanged"
    );
    let prepared = authority
        .prepare_sftp_host_key_confirmation(document_revision(&authority), &id, &newer)
        .unwrap();
    authority
        .apply_sftp_host_key_confirmation(prepared)
        .unwrap();
    let trust = authority.snapshot().connections[0]
        .host_key_trust
        .clone()
        .unwrap();
    assert_eq!((trust.trust_epoch(), trust.sha256()), (2, Some([6; 32])));

    // A certificate never becomes trusted in v1.
    let certificate = observe(
        &authority,
        SftpHostKeyObservationKind::CertificateRefused,
        2,
        [7; 32],
    );
    assert!(matches!(
        authority.prepare_sftp_host_key_confirmation(
            document_revision(&authority),
            &id,
            &certificate
        ),
        Err(ConnectionAuthorityError::SftpHostKeyNotConfirmable)
    ));
    // A stale document revision is refused before any sheet.
    authority
        .clear_sftp_host_key_observation(&id, &certificate)
        .unwrap();
    let again = observe(&authority, SftpHostKeyObservationKind::Changed, 2, [8; 32]);
    assert!(matches!(
        authority.prepare_sftp_host_key_confirmation(
            document_revision(&authority) + 1,
            &id,
            &again
        ),
        Err(ConnectionAuthorityError::StaleDocumentRevision { .. })
    ));
    // An access edit to another endpoint drops trust; the old observation
    // (other Revision and endpoint) is not current any more.
    let current = authority.snapshot().connections[0]
        .connection_revision
        .clone();
    let replaced = authority
        .apply_with_native_static_handoff(
            ConnectionChangeIntent::ReplaceSftpConnectionAccess {
                expected_document_revision: document_revision(&authority),
                connection_id: id.clone(),
                expected_connection_revision: current,
                config: SftpConnectionSettingsV1::new(
                    "moved.example.com",
                    22,
                    "browse",
                    SftpAuthenticationMethodV1::Password,
                )
                .unwrap(),
            },
            presenter(NativeStaticCredentialPromptOutcome::SubmittedSftp(
                NativeSftpCredential::password(Zeroizing::new("next".into())).unwrap(),
            )),
        )
        .await
        .unwrap();
    assert!(matches!(replaced, ConnectionMutationOutcome::Applied(_)));
    let connection = authority.snapshot().connections[0].clone();
    assert!(connection.host_key_trust.is_none());
    assert!(connection.host_key_observation.is_none());
    assert!(
        authority
            .prepare_sftp_host_key_confirmation(document_revision(&authority), &id, &again)
            .is_err()
    );
}

#[test]
fn portable_v5_reads_and_portable_v6_carries_sftp_access_but_never_trust() {
    let original = sftp_v7();
    let (directory, _) = write_document(&original);
    let mut authority = ConnectionAuthority::new(ready(&directory));
    let exported = authority.export_portable_settings().unwrap();
    let portable: Value = serde_json::from_slice(&exported).unwrap();
    assert_eq!(portable["schemaVersion"], 6);
    assert_eq!(
        portable["connections"][1]["access"],
        original["connections"][1]["access"]
    );
    assert_eq!(
        portable["connections"][1]["mountedRoots"][0]["root"],
        original["mountedRoots"][1]["root"]
    );
    let text = String::from_utf8(exported.clone()).unwrap();
    assert!(!text.contains("hostKeyTrust"));
    assert!(!text.contains(&Fingerprint::Sha256([3; 32]).to_string()));
    let snapshot = authority
        .import_portable_settings(authority.snapshot().document_revision, &exported)
        .unwrap();
    let imported = &snapshot.connections[1];
    assert_ne!(imported.connection_id, "connection.sftp");
    assert!(
        imported.host_key_trust.is_none(),
        "a new machine re-confirms"
    );
    assert!(matches!(imported.access, ConnectionAccessV1::Sftp(_)));
    // Portable V5 (no SFTP) still reads; V5 claiming SFTP is refused.
    let mut v5 = portable.clone();
    v5["schemaVersion"] = json!(5);
    v5["connections"].as_array_mut().unwrap().truncate(1);
    authority
        .import_portable_settings(
            authority.snapshot().document_revision,
            &serde_json::to_vec(&v5).unwrap(),
        )
        .unwrap();
    let mut v5_sftp = portable;
    v5_sftp["schemaVersion"] = json!(5);
    assert!(
        authority
            .import_portable_settings(
                authority.snapshot().document_revision,
                &serde_json::to_vec(&v5_sftp).unwrap(),
            )
            .is_err()
    );
}
