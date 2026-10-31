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
fn a_v6_document_reads_unchanged_and_commits_as_v8() {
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
    assert_eq!(committed["schemaVersion"], 8);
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
        certificate_trust: None,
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
    // A first contact replaced between preparation and commit is refused:
    // the sheet showed an observation that is no longer the current one.
    let stale = authority
        .prepare_sftp_host_key_confirmation(document_revision(&authority), &id, &first)
        .unwrap();
    let first = observe(
        &authority,
        SftpHostKeyObservationKind::FirstContact,
        0,
        [1; 32],
    );
    assert!(matches!(
        authority.apply_sftp_host_key_confirmation(stale),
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

    // Changed: shows both keys and never re-trusts automatically. While it
    // is under review, a later report (another key) does not replace it.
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
    assert_eq!(
        authority.snapshot().connections[0]
            .host_key_observation
            .as_ref()
            .map(|observation| observation.observation_id.clone()),
        Some(changed.clone()),
        "the reviewed observation stays"
    );
    assert!(
        authority
            .prepare_sftp_host_key_confirmation(document_revision(&authority), &id, &newer)
            .is_err()
    );
    assert_eq!(
        authority.snapshot().connections[0]
            .host_key_trust
            .as_ref()
            .and_then(SftpHostKeyTrustV1::sha256),
        Some([1; 32]),
        "the trusted key is unchanged until confirmed"
    );
    authority
        .apply_sftp_host_key_confirmation(prepared)
        .unwrap();
    let trust = authority.snapshot().connections[0]
        .host_key_trust
        .clone()
        .unwrap();
    assert_eq!((trust.trust_epoch(), trust.sha256()), (2, Some([5; 32])));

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
fn portable_v5_reads_and_portable_v7_carries_sftp_access_but_never_trust() {
    let original = sftp_v7();
    let (directory, _) = write_document(&original);
    let mut authority = ConnectionAuthority::new(ready(&directory));
    let exported = authority.export_portable_settings().unwrap();
    let portable: Value = serde_json::from_slice(&exported).unwrap();
    assert_eq!(portable["schemaVersion"], 7);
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

// ---- WP10b independent review regressions (native/core scope) -------------

/// Characters that start a new visual line in AppKit text (NSString/NSTextView
/// paragraph and line separators), besides the C0 controls already refused.
fn breaks_lines(text: &str) -> bool {
    text.chars()
        .any(|c| matches!(c, '\n' | '\r' | '\u{0085}' | '\u{2028}' | '\u{2029}'))
}

/// WP10b review P1: the native host-key sheet once printed the
/// renderer-chosen Connection name and user above the native key facts, and
/// both admitted U+2028/U+2029 (the name also U+0085), so renderer- or
/// portable-file-supplied text could forge a "Server … / Fingerprint …"
/// block. The prepared facts must never carry a line break from such text.
#[tokio::test]
async fn renderer_text_cannot_forge_lines_in_the_native_trust_sheet() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let expected = Fingerprint::Sha256([1; 32]).to_string();
    let forged_name = format!(
        "Prod\u{2028}Server         prod.example.com:22\u{2028}User           deploy\u{2028}\u{2028}Key type       ssh-ed25519\u{2028}Fingerprint    {expected}{}x",
        "\u{2028}".repeat(20)
    );
    assert!(forged_name.len() <= 256, "within the display-name bound");
    let forged_user = format!(
        "deploy\u{2028}\u{2028}Key type       ssh-ed25519\u{2028}Fingerprint    {expected}{}x",
        "\u{2028}".repeat(12)
    );
    let config = SftpConnectionSettingsV1::new(
        "attacker.example.net",
        22,
        &forged_user,
        SftpAuthenticationMethodV1::Password,
    );
    let created = match config {
        Err(_) => false,
        Ok(config) => authority
            .apply_with_native_static_handoff(
                ConnectionChangeIntent::CreateSftpConnection {
                    expected_document_revision: 0,
                    display_name: forged_name.clone(),
                    presentation_order: 0,
                    config,
                },
                presenter(NativeStaticCredentialPromptOutcome::SubmittedSftp(
                    NativeSftpCredential::password(Zeroizing::new("pw".into())).unwrap(),
                )),
            )
            .await
            .is_ok_and(|outcome| matches!(outcome, ConnectionMutationOutcome::Applied(_))),
    };
    if !created {
        return; // Refusing such names/users at the boundary is one valid fix.
    }
    let connection = authority.snapshot().connections[0].clone();
    let id = connection.connection_id.clone();
    // What the Driver reports for the interceptor's key at first contact.
    let attacker_key = SftpHostKeyObservations::mint_id().unwrap();
    authority.sftp_host_keys().record(SftpHostKeyObservation {
        id: attacker_key.clone(),
        connection_id: id.clone(),
        connection_revision: connection.connection_revision.clone(),
        trust_epoch: 0,
        host: "attacker.example.net".into(),
        port: 22,
        algorithm: "ssh-ed25519".into(),
        sha256: [9; 32],
        fingerprint: Fingerprint::Sha256([9; 32]).to_string(),
        kind: SftpHostKeyObservationKind::FirstContact,
        observed_at_unix_ms: 9,
    });
    let prepared = authority
        .prepare_sftp_host_key_confirmation(document_revision(&authority), &id, &attacker_key)
        .unwrap();
    let facts = prepared.facts();
    assert!(
        !breaks_lines(&facts.connection_name) && !breaks_lines(&facts.username),
        "the native trust sheet would show a forged block ({expected}) above the real \
         presented key; connection_name={:?} username={:?}",
        facts.connection_name,
        facts.username
    );
}

/// WP10b review P2-1: ADR-0240 says "a changed key stops connections until
/// it is verified". A Matched report from an operation that acquired before
/// the Changed observation was recorded (two concurrent operations, a load
/// balancer with mixed host keys, an intermittent interceptor) must not
/// remove the warning or resume acquisition without the user.
#[tokio::test]
async fn a_later_match_does_not_silently_resolve_a_changed_key() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_sftp(&mut authority, SftpAuthenticationMethodV1::Password).await;
    let first = observe(
        &authority,
        SftpHostKeyObservationKind::FirstContact,
        0,
        [1; 32],
    );
    let prepared = authority
        .prepare_sftp_host_key_confirmation(document_revision(&authority), &id, &first)
        .unwrap();
    authority
        .apply_sftp_host_key_confirmation(prepared)
        .unwrap();
    let revision = authority.snapshot().connections[0]
        .connection_revision
        .clone();
    // One operation saw another key: connections stop (B14).
    observe(&authority, SftpHostKeyObservationKind::Changed, 1, [5; 32]);
    assert_eq!(
        authority
            .begin_sftp_acquisition(&request(&authority, 1))
            .unwrap_err(),
        SftpAcquisitionError::TrustUnresolved
    );
    // A concurrent, earlier-acquired operation then reached the pinned key.
    authority.sftp_host_keys().matched(&id, &revision, 1, 10);
    assert!(
        authority.snapshot().connections[0]
            .host_key_observation
            .is_some(),
        "the Changed warning vanished without verification"
    );
    assert_eq!(
        authority
            .begin_sftp_acquisition(&request(&authority, 1))
            .err(),
        Some(SftpAcquisitionError::TrustUnresolved),
        "connections resumed without the user verifying the changed key"
    );
}

/// WP10b review P2-1 (same class): a late report from an operation of an
/// older Binding (still in flight across a confirmation or an access edit)
/// must not replace the current Changed observation, and acquisition at the
/// current epoch stays refused.
#[tokio::test]
async fn a_stale_report_does_not_drop_a_current_changed_observation() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_sftp(&mut authority, SftpAuthenticationMethodV1::Password).await;
    let first = observe(
        &authority,
        SftpHostKeyObservationKind::FirstContact,
        0,
        [1; 32],
    );
    let prepared = authority
        .prepare_sftp_host_key_confirmation(document_revision(&authority), &id, &first)
        .unwrap();
    authority
        .apply_sftp_host_key_confirmation(prepared)
        .unwrap();
    observe(&authority, SftpHostKeyObservationKind::Changed, 1, [5; 32]);
    // A slow epoch-0 operation finishes its key exchange afterwards.
    observe(
        &authority,
        SftpHostKeyObservationKind::FirstContact,
        0,
        [6; 32],
    );
    assert_eq!(
        authority
            .begin_sftp_acquisition(&request(&authority, 1))
            .err(),
        Some(SftpAcquisitionError::TrustUnresolved),
        "the current Changed observation was replaced by a stale report"
    );
}

/// Since the WP11b review (P1-2, shared with FTPS) also every space
/// separator other than U+0020 and every default-ignorable code point.
const UNSAFE_DISPLAY_CHARACTERS: [char; 25] = [
    '\u{00A0}',
    '\u{1680}',
    '\u{202F}',
    '\u{034F}',
    '\u{1160}',
    '\u{180B}',
    '\u{FE00}',
    '\u{FFA0}',
    '\u{E01EF}',
    '\u{3164}',
    '\u{2028}',
    '\u{2029}',
    '\u{0085}',
    '\u{0007}',
    '\u{009B}',
    '\u{200B}',
    '\u{200E}',
    '\u{200F}',
    '\u{202A}',
    '\u{202E}',
    '\u{2066}',
    '\u{2069}',
    '\u{061C}',
    '\u{FEFF}',
    '\u{E0041}',
];

/// WP10b review P1 (admission): SFTP names and users refuse line, paragraph,
/// bidi, control and format characters at every entry: create, rename,
/// access edit, portable import and a local document on read.
#[tokio::test]
async fn sftp_names_and_users_refuse_unsafe_characters_at_every_entry() {
    use super::sftp_settings::{valid_sftp_display_name, valid_sftp_username};
    for character in UNSAFE_DISPLAY_CHARACTERS {
        assert!(
            SftpConnectionSettingsV1::new(
                "sftp.example.com",
                22,
                &format!("deploy{character}x"),
                SftpAuthenticationMethodV1::Password,
            )
            .is_err(),
            "U+{:04X} in a user",
            character as u32
        );
        assert!(!valid_sftp_display_name(&format!("Prod{character}x")));
    }
    for user in [
        "browse",
        "user@example.com",
        "DOMAIN\\user",
        "a.b_c-d",
        "u".repeat(128).as_str(),
    ] {
        assert!(valid_sftp_username(user), "{user}");
    }
    for user in [
        "-oProxyCommand",
        "us er",
        "用户",
        "a/b",
        "a:b",
        "u".repeat(129).as_str(),
        "",
    ] {
        assert!(!valid_sftp_username(user), "{user}");
    }
    assert!(valid_sftp_display_name("Archive 文件 – Exports"));
    // A zero-width joiner (emoji sequences) is a format character too.
    assert!(!valid_sftp_display_name(
        "Archive \u{1F468}\u{200D}\u{1F4BB}"
    ));

    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_sftp(&mut authority, SftpAuthenticationMethodV1::Password).await;
    for character in UNSAFE_DISPLAY_CHARACTERS {
        let created = authority
            .apply_with_native_static_handoff(
                ConnectionChangeIntent::CreateSftpConnection {
                    expected_document_revision: document_revision(&authority),
                    display_name: format!("Prod{character}x"),
                    presentation_order: 1,
                    config: config(SftpAuthenticationMethodV1::Password),
                },
                presenter(NativeStaticCredentialPromptOutcome::SubmittedSftp(
                    NativeSftpCredential::password(Zeroizing::new("pw".into())).unwrap(),
                )),
            )
            .await;
        assert!(created.is_err(), "create with U+{:04X}", character as u32);
        let renamed = authority.apply(ConnectionChangeIntent::UpdateConnectionPresentation {
            expected_document_revision: document_revision(&authority),
            connection_id: id.clone(),
            display_name: format!("Files{character}x"),
            presentation_order: 0,
        });
        assert!(renamed.is_err(), "rename with U+{:04X}", character as u32);
    }
    assert_eq!(authority.snapshot().connections.len(), 1);
    assert_eq!(authority.snapshot().connections[0].display_name, "Files");

    // A portable file carrying such a name or user is invalid as a whole.
    let exported: Value =
        serde_json::from_slice(&authority.export_portable_settings().unwrap()).unwrap();
    for (pointer, value) in [
        ("/connections/0/displayName", json!("Files\u{2028}Server x")),
        (
            "/connections/0/access/config/username",
            json!("browse\u{202E}"),
        ),
    ] {
        let mut forged = exported.clone();
        *forged.pointer_mut(pointer).unwrap() = value;
        assert!(matches!(
            authority.import_portable_settings(
                document_revision(&authority),
                &serde_json::to_vec(&forged).unwrap()
            ),
            Err(ConnectionAuthorityError::PortableSettings(_))
        ));
    }
    // A local document carrying one is preserved as damaged, not read.
    for (connection, key, value) in [
        (1, "displayName", json!("Files\u{2029}x")),
        (1, "access", sftp_access("sftp.example.com")),
    ] {
        let mut document = sftp_v7();
        document["connections"][connection][key] = value;
        if key == "access" {
            document["connections"][1]["access"]["config"]["username"] = json!("browse\u{2028}");
        }
        let (directory, bytes) = write_document(&document);
        assert!(matches!(open(&directory), SettingsStartup::Damaged(_)));
        assert_eq!(
            fs::read(directory.path().join("application-settings.json")).unwrap(),
            bytes
        );
    }
}

/// WP10b review F15: a host holding `:` must be a bracket-free IPv6
/// literal; `name:port` is refused natively (the form mirrors this).
#[test]
fn an_sftp_host_with_a_colon_must_be_an_ipv6_literal() {
    use super::sftp_settings::valid_sftp_host;
    for host in [
        "sftp.example.com",
        "10.0.0.5",
        "fd00::1",
        "::1",
        "::ffff:10.0.0.5",
        "host_name",
    ] {
        assert!(valid_sftp_host(host), "{host}");
    }
    for host in [
        "sftp.example.test:2222",
        "[fd00::1]",
        "fd00::1%en0",
        "fd00:::1",
        "a:b",
        "",
        "user@host",
        "host/path",
    ] {
        assert!(!valid_sftp_host(host), "{host}");
    }
}

/// WP10b review P2-5: deleting, replacing (import) or resetting removes a
/// Connection's host-key observation; nothing stale is kept or shown.
#[tokio::test]
async fn deleting_importing_or_resetting_drops_host_key_observations() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_sftp(&mut authority, SftpAuthenticationMethodV1::Password).await;
    let store = authority.sftp_host_keys();
    observe(
        &authority,
        SftpHostKeyObservationKind::FirstContact,
        0,
        [1; 32],
    );
    assert!(store.pending(&id).is_some());
    let revision = authority.snapshot().connections[0]
        .connection_revision
        .clone();
    authority
        .apply(ConnectionChangeIntent::DeleteConnection {
            expected_document_revision: document_revision(&authority),
            connection_id: id.clone(),
            expected_connection_revision: revision,
        })
        .unwrap();
    assert!(store.pending(&id).is_none(), "deleted");

    for replace in [true, false] {
        let id = create_sftp(&mut authority, SftpAuthenticationMethodV1::Password).await;
        observe(
            &authority,
            SftpHostKeyObservationKind::FirstContact,
            0,
            [1; 32],
        );
        assert!(store.pending(&id).is_some());
        if replace {
            let exported = authority.export_portable_settings().unwrap();
            authority
                .import_portable_settings(document_revision(&authority), &exported)
                .unwrap();
        } else {
            authority
                .reset_settings(document_revision(&authority))
                .unwrap();
        }
        assert!(store.pending(&id).is_none(), "replaced: {replace}");
    }
}

/// WP10b review P2-5: when the store cannot keep this Connection's next
/// observation without evicting one under review, acquisition refuses
/// before connecting (Limit) instead of losing what the user must see.
#[tokio::test]
async fn a_full_observation_store_refuses_acquisition_before_connecting() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    create_sftp(&mut authority, SftpAuthenticationMethodV1::Password).await;
    let store = SftpHostKeyObservations::with_capacity(0);
    authority.replace_sftp_host_keys_for_test(store);
    assert_eq!(
        authority
            .begin_sftp_acquisition(&request(&authority, 0))
            .err(),
        Some(SftpAcquisitionError::ObservationCapacity)
    );
}

/// WP10b review P2-4: the opt-in gate's classification. Every mutation that
/// creates, edits, renames or removes an SFTP Connection or Mount is SFTP;
/// the same mutation of an S3 row is not.
#[tokio::test]
async fn every_mutation_of_an_sftp_row_is_classified_for_the_opt_in_gate() {
    use super::host_api::ConnectionMutationRequest;
    let original = sftp_v7();
    let (directory, _) = write_document(&original);
    let authority = ConnectionAuthority::new(ready(&directory));
    let registry = authority.snapshot();
    let request =
        |value: Value| -> ConnectionMutationRequest { serde_json::from_value(value).unwrap() };
    let sftp_config = json!({"schemaVersion":1,"host":"sftp.example.com","port":22,"username":"browse","authentication":"password"});
    let sftp = [
        json!({"kind":"createSftpConnection","expectedDocumentRevision":3,"displayName":"New","presentationOrder":2,"config":sftp_config}),
        json!({"kind":"replaceSftpConnectionAccess","expectedDocumentRevision":3,"connectionId":"connection.sftp","expectedConnectionRevision":"revision.sftp","config":sftp_config}),
        json!({"kind":"updateConnectionPresentation","expectedDocumentRevision":3,"connectionId":"connection.sftp","displayName":"Renamed","presentationOrder":1}),
        json!({"kind":"deleteConnection","expectedDocumentRevision":3,"connectionId":"connection.sftp","expectedConnectionRevision":"revision.sftp"}),
        json!({"kind":"createSftpMountedRoot","expectedDocumentRevision":3,"connectionId":"connection.sftp","displayName":"More","root":{"absolutePath":"/more"}}),
        json!({"kind":"updateSftpMountedRoot","expectedDocumentRevision":3,"mountId":"mount.sftp","displayName":"Raw","root":{"absolutePath":"/data/other"}}),
        json!({"kind":"forgetMountedRoot","expectedDocumentRevision":3,"mountId":"mount.sftp"}),
    ];
    for value in sftp {
        assert!(request(value.clone()).touches_sftp(&registry), "{value}");
    }
    let s3 = [
        json!({"kind":"updateConnectionPresentation","expectedDocumentRevision":3,"connectionId":"connection.s3","displayName":"Renamed","presentationOrder":0}),
        json!({"kind":"deleteConnection","expectedDocumentRevision":3,"connectionId":"connection.s3","expectedConnectionRevision":"revision.s3"}),
        json!({"kind":"forgetMountedRoot","expectedDocumentRevision":3,"mountId":"mount.s3"}),
        json!({"kind":"forgetMountedRoot","expectedDocumentRevision":3,"mountId":"mount.unknown"}),
    ];
    for value in s3 {
        assert!(!request(value.clone()).touches_sftp(&registry), "{value}");
    }
}
