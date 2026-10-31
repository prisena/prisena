//! WP11b settings, vault-envelope, certificate-trust and acquisition
//! scenarios over disposable JSON and an in-memory vault. No network, sheet
//! or real secret.

use super::application_settings::{
    ConnectionAccessV1, ConnectionRecord, CredentialBinding, CredentialSource, NativeSettings,
    SettingsApplyError, SettingsMutation, SettingsStartup,
};
use super::connection_registry::ftps_access::{FtpsAcquisitionError, FtpsBindingRequest};
use super::connection_registry::{
    ConnectionAuthority, ConnectionAuthorityError, ConnectionAvailability, ConnectionChangeIntent,
    ConnectionMutationOutcome, NativeCredentialPresentationError, NativeFtpsCredential,
    NativeSftpCredential, NativeStaticCredentialPresenter, NativeStaticCredentialPromptOutcome,
};
use super::ftps_certificate::{
    FtpsCertificateObservation, FtpsCertificateObservationKind, FtpsCertificateObservations,
};
use super::ftps_settings::{
    FtpsCertificateTrustV1, FtpsConnectionSettingsV1, FtpsModeV1, FtpsMountedRootSettingsV1,
    certificate_fingerprint, sample_certificate_facts,
};
use super::sftp_settings_migration_tests::{FakeVault, authority};
use serde_json::{Value, json};
use std::fs;
use std::sync::atomic::Ordering;
use tempfile::TempDir;
use zeroize::Zeroizing;

const HOST: &str = "ftp.example.com";

fn s3_and_sftp_v7() -> Value {
    json!({
        "format":"prisena.application-settings","schemaVersion":7,"documentRevision":3,
        "connections":[{
            "connectionId":"connection.s3","displayName":"Warehouse","presentationOrder":0,
            "connectionRevision":"revision.s3",
            "access":{"protocol":"s3","config":{
                "endpoint":{"kind":"custom","baseUrl":"https://storage.example","signingRegion":"us-east-1","defaultBucketRegion":"us-east-1"},
                "addressing":"pathStyle","transport":"httpsSystemTrust"}},
            "credentialBinding":{"bindingId":"binding.s3","source":{"kind":"vaultStatic"}}
        },{
            "connectionId":"connection.sftp","displayName":"Files","presentationOrder":1,
            "connectionRevision":"revision.sftp",
            "access":{"protocol":"sftp","config":{"schemaVersion":1,"host":"sftp.example.com","port":22,"username":"browse","authentication":"password"}},
            "credentialBinding":{"bindingId":"binding.sftp","source":{"kind":"vaultStatic"}},
            "hostKeyTrust":{"host":"sftp.example.com","port":22,"algorithm":"ssh-ed25519",
                "fingerprint":russh::keys::ssh_key::Fingerprint::Sha256([3; 32]).to_string(),
                "trustEpoch":2,"confirmedAtUnixMs":5}
        }],
        "mountedRoots":[
            {"mountId":"mount.s3","connectionId":"connection.s3","displayName":"Orders",
             "root":{"protocol":"s3","config":{"bucket":"warehouse","prefix":"orders","regionBinding":{"kind":"connectionDefault"}}}},
            {"mountId":"mount.sftp","connectionId":"connection.sftp","displayName":"Raw",
             "root":{"protocol":"sftp","config":{"absolutePath":"/data/raw"}}}
        ],
        "connectionDeletionTombstones":[],
        "credentialCleanupTombstones":[{"connectionId":"connection.s3","vaultBindingId":"binding.old"}],
        "appearance":{"mode":"dark"}
    })
}

fn ftps_access(host: &str, port: u16) -> Value {
    json!({"protocol":"ftps","config":{"schemaVersion":1,"host":host,"port":port,"mode":"explicit","username":"browse"}})
}

fn certificate_trust(host: &str, port: u16, epoch: u64) -> Value {
    serde_json::to_value(
        FtpsCertificateTrustV1::new(
            host,
            port,
            [4; 32],
            sample_certificate_facts(host),
            epoch,
            7,
        )
        .unwrap(),
    )
    .unwrap()
}

fn ftps_v8() -> Value {
    let mut value = s3_and_sftp_v7();
    value["schemaVersion"] = json!(8);
    value["connections"].as_array_mut().unwrap().push(json!({
        "connectionId":"connection.ftps","displayName":"Exports","presentationOrder":2,
        "connectionRevision":"revision.ftps","access":ftps_access(HOST, 21),
        "credentialBinding":{"bindingId":"binding.ftps","source":{"kind":"vaultStatic"}},
        "certificateTrust":certificate_trust(HOST, 21, 3)
    }));
    value["mountedRoots"].as_array_mut().unwrap().push(json!({
        "mountId":"mount.ftps","connectionId":"connection.ftps","displayName":"Out",
        "root":{"protocol":"ftps","config":{"absolutePath":"/pub/out"}}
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

fn assert_damaged_and_preserved(document: &Value) {
    let (directory, bytes) = write_document(document);
    assert!(
        matches!(open(&directory), SettingsStartup::Damaged(_)),
        "{document}"
    );
    assert_eq!(
        fs::read(directory.path().join("application-settings.json")).unwrap(),
        bytes,
        "a damaged mirror is preserved byte for byte"
    );
}

#[test]
fn a_v7_document_reads_unchanged_and_commits_as_v8() {
    let original = s3_and_sftp_v7();
    let (directory, bytes) = write_document(&original);
    let mut settings = ready(&directory);
    // Reading never rewrites the mirror.
    assert_eq!(
        fs::read(directory.path().join("application-settings.json")).unwrap(),
        bytes
    );
    let snapshot = settings.snapshot();
    assert_eq!(snapshot.document_revision(), 3);
    assert_eq!(snapshot.connections().len(), 2);
    assert!(snapshot.connections()[1].host_key_trust.is_some());
    assert!(
        snapshot
            .connections()
            .iter()
            .all(|connection| connection.certificate_trust.is_none())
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
    // Everything V7 carried is kept: SFTP access, Mount and host-key trust.
    assert_eq!(
        committed["connections"][1]["access"],
        original["connections"][1]["access"]
    );
    assert_eq!(
        committed["connections"][1]["hostKeyTrust"],
        original["connections"][1]["hostKeyTrust"]
    );
    assert_eq!(committed["mountedRoots"], original["mountedRoots"]);
    assert_eq!(committed["appearance"], original["appearance"]);
}

#[test]
fn an_older_document_carrying_ftps_or_certificate_trust_is_preserved_as_damaged() {
    // A V7 (or V6) mirror cannot carry what V8 added: no released build wrote one.
    for version in [7, 6] {
        let mut ftps_connection = ftps_v8();
        ftps_connection["schemaVersion"] = json!(version);
        if version == 6 {
            // V6 cannot carry SFTP either; keep only the FTPS shapes.
            ftps_connection["connections"]
                .as_array_mut()
                .unwrap()
                .remove(1);
            ftps_connection["mountedRoots"]
                .as_array_mut()
                .unwrap()
                .remove(1);
        }
        assert_damaged_and_preserved(&ftps_connection);
        let mut only_trust = s3_and_sftp_v7();
        only_trust["schemaVersion"] = json!(version);
        if version == 6 {
            only_trust["connections"].as_array_mut().unwrap().remove(1);
            only_trust["mountedRoots"].as_array_mut().unwrap().remove(1);
        }
        only_trust["connections"][0]["certificateTrust"] = certificate_trust(HOST, 21, 1);
        assert_damaged_and_preserved(&only_trust);
    }
    // A V6 document without SFTP or FTPS still reads and upgrades.
    let mut v6 = s3_and_sftp_v7();
    v6["schemaVersion"] = json!(6);
    v6["connections"].as_array_mut().unwrap().remove(1);
    v6["mountedRoots"].as_array_mut().unwrap().remove(1);
    let (directory, _) = write_document(&v6);
    assert_eq!(ready(&directory).snapshot().connections().len(), 1);
}

#[test]
fn a_v8_ftps_connection_mount_and_trust_round_trip() {
    let original = ftps_v8();
    let (directory, _) = write_document(&original);
    let mut settings = ready(&directory);
    let snapshot = settings.snapshot();
    let connection = &snapshot.connections()[2];
    let access = connection.access.ftps().unwrap();
    assert_eq!(
        (
            access.host(),
            access.port(),
            access.mode(),
            access.username()
        ),
        (HOST, 21, FtpsModeV1::Explicit, "browse")
    );
    let trust = connection.certificate_trust.as_ref().unwrap();
    assert_eq!(trust.sha256(), Some([4; 32]));
    assert_eq!(trust.trust_epoch(), 3);
    assert_eq!(trust.facts().subject(), Some("CN=ftp.example.com"));
    assert_eq!(
        snapshot.mounted_roots()[2]
            .root
            .ftps()
            .unwrap()
            .absolute_path(),
        "/pub/out"
    );
    settings
        .apply(
            3,
            SettingsMutation::UpdateConnectionPresentation {
                connection_id: "connection.ftps".into(),
                display_name: "Partner".into(),
                presentation_order: 2,
            },
        )
        .unwrap();
    let committed = primary(&directory);
    assert_eq!(committed["schemaVersion"], 8);
    assert_eq!(
        committed["connections"][2]["certificateTrust"],
        original["connections"][2]["certificateTrust"]
    );
    assert_eq!(
        committed["connections"][2]["access"],
        original["connections"][2]["access"]
    );
}

#[test]
fn v8_certificate_trust_belongs_to_its_ftps_endpoint_and_vault_source() {
    let mut other_host = ftps_v8();
    other_host["connections"][2]["certificateTrust"] =
        certificate_trust("other.example.com", 21, 1);
    let mut other_port = ftps_v8();
    other_port["connections"][2]["certificateTrust"] = certificate_trust(HOST, 990, 1);
    let mut on_sftp = ftps_v8();
    on_sftp["connections"][1]["certificateTrust"] = certificate_trust("sftp.example.com", 22, 1);
    let mut anonymous = ftps_v8();
    anonymous["connections"][2]["credentialBinding"]["source"] = json!({"kind":"anonymous"});
    let mut anonymous_user = ftps_v8();
    anonymous_user["connections"][2]["access"]["config"]["username"] = json!("anonymous");
    let mut plain_mode = ftps_v8();
    plain_mode["connections"][2]["access"]["config"]["mode"] = json!("plain");
    let mut sftp_root_on_ftps = ftps_v8();
    sftp_root_on_ftps["mountedRoots"][2]["root"]["protocol"] = json!("sftp");
    let mut zero_epoch = ftps_v8();
    zero_epoch["connections"][2]["certificateTrust"]["trustEpoch"] = json!(0);
    let mut forged_fact = ftps_v8();
    forged_fact["connections"][2]["certificateTrust"]["facts"]["subject"] =
        json!("CN=a\u{2028}Fingerprint 00");
    let mut line_break_path = ftps_v8();
    line_break_path["mountedRoots"][2]["root"]["config"]["absolutePath"] = json!("/pub\r\nDELE x");
    for document in [
        other_host,
        other_port,
        on_sftp,
        anonymous,
        anonymous_user,
        plain_mode,
        sftp_root_on_ftps,
        zero_epoch,
        forged_fact,
        line_break_path,
    ] {
        assert_damaged_and_preserved(&document);
    }
}

fn ftps_record(trust: Option<FtpsCertificateTrustV1>) -> ConnectionRecord {
    ConnectionRecord {
        connection_id: "connection.new".into(),
        display_name: "New".into(),
        presentation_order: 0,
        connection_revision: "revision.new".into(),
        access: ConnectionAccessV1::Ftps(
            FtpsConnectionSettingsV1::new(HOST, 21, FtpsModeV1::Explicit, "browse").unwrap(),
        ),
        credential_binding: CredentialBinding {
            binding_id: "binding.new".into(),
            source: CredentialSource::VaultStatic {},
        },
        host_key_trust: None,
        certificate_trust: trust.map(Box::new),
    }
}

fn pin(host: &str, port: u16, epoch: u64) -> FtpsCertificateTrustV1 {
    FtpsCertificateTrustV1::new(
        host,
        port,
        [5; 32],
        sample_certificate_facts(host),
        epoch,
        1,
    )
    .unwrap()
}

#[test]
fn certificate_trust_mutations_follow_epochs_and_the_endpoint() {
    let directory = TempDir::new().unwrap();
    let SettingsStartup::FirstRun(mut settings) = open(&directory) else {
        panic!("first run");
    };
    // A record never arrives with trust: only native confirmation sets it.
    assert!(matches!(
        settings.apply(
            0,
            SettingsMutation::CreateConnection {
                connection: ftps_record(Some(pin(HOST, 21, 1))),
            },
        ),
        Err(SettingsApplyError::InvalidMutation)
    ));
    settings
        .apply(
            0,
            SettingsMutation::CreateConnection {
                connection: ftps_record(None),
            },
        )
        .unwrap();
    let set = |expected_trust_epoch, trust| SettingsMutation::SetFtpsCertificateTrust {
        connection_id: "connection.new".into(),
        expected_connection_revision: "revision.new".into(),
        expected_trust_epoch,
        trust,
    };
    // Epochs advance by exactly one; another endpoint is never pinned.
    for refused in [
        set(0, pin(HOST, 21, 2)),
        set(1, pin(HOST, 21, 2)),
        set(0, pin("other.example.com", 21, 1)),
        set(0, pin(HOST, 990, 1)),
    ] {
        assert!(settings.apply(1, refused).is_err());
    }
    settings.apply(1, set(0, pin(HOST, 21, 1))).unwrap();
    settings.apply(2, set(1, pin(HOST, 21, 2))).unwrap();
    assert!(
        settings.apply(3, set(1, pin(HOST, 21, 2))).is_err(),
        "a replayed confirmation of an older epoch is refused"
    );
    let replace = |revision: &str, port: u16, mode| SettingsMutation::ReplaceConnectionAccess {
        connection_id: "connection.new".into(),
        expected_connection_revision: revision.into(),
        connection_revision: format!("{revision}.next"),
        access: ConnectionAccessV1::Ftps(
            FtpsConnectionSettingsV1::new(HOST, port, mode, "other").unwrap(),
        ),
        credential_binding: CredentialBinding {
            binding_id: format!("binding.{revision}"),
            source: CredentialSource::VaultStatic {},
        },
    };
    // The same host and port keep the certificate across an access edit
    // (new Revision and Binding); the TLS mode is not part of the endpoint.
    settings
        .apply(3, replace("revision.new", 21, FtpsModeV1::Implicit))
        .unwrap();
    let trust = settings.snapshot().connections()[0]
        .certificate_trust
        .clone();
    assert_eq!(trust.map(|trust| trust.trust_epoch()), Some(2));
    // Another port starts untrusted.
    settings
        .apply(4, replace("revision.new.next", 990, FtpsModeV1::Implicit))
        .unwrap();
    assert!(
        settings.snapshot().connections()[0]
            .certificate_trust
            .is_none()
    );
    // Desired configuration (import, reset) never carries trust.
    assert!(matches!(
        settings.apply(
            5,
            SettingsMutation::ReplaceDesiredConfiguration {
                connections: vec![ftps_record(Some(pin(HOST, 21, 1)))],
                mounted_roots: Vec::new(),
                preferences: Box::default(),
            },
        ),
        Err(SettingsApplyError::InvalidMutation)
    ));
    // An S3 Connection cannot receive an FTPS pin.
    let s3 = ConnectionRecord {
        connection_id: "connection.s3".into(),
        access: serde_json::from_value(json!({"protocol":"s3","config":{
            "endpoint":{"kind":"custom","baseUrl":"https://storage.example","signingRegion":"us-east-1","defaultBucketRegion":"us-east-1"},
            "addressing":"pathStyle","transport":"httpsSystemTrust"}}))
        .unwrap(),
        connection_revision: "revision.s3".into(),
        credential_binding: CredentialBinding {
            binding_id: "binding.s3".into(),
            source: CredentialSource::VaultStatic {},
        },
        ..ftps_record(None)
    };
    settings
        .apply(5, SettingsMutation::CreateConnection { connection: s3 })
        .unwrap();
    assert!(
        settings
            .apply(
                6,
                SettingsMutation::SetFtpsCertificateTrust {
                    connection_id: "connection.s3".into(),
                    expected_connection_revision: "revision.s3".into(),
                    expected_trust_epoch: 0,
                    trust: pin(HOST, 21, 1),
                },
            )
            .is_err()
    );
}

#[test]
fn portable_v6_reads_and_portable_v7_carries_ftps_access_but_never_trust() {
    let original = ftps_v8();
    let (directory, _) = write_document(&original);
    let authority = ConnectionAuthority::new(ready(&directory));
    let exported: Value =
        serde_json::from_slice(&authority.export_portable_settings().unwrap()).unwrap();
    assert_eq!(exported["schemaVersion"], 7);
    let ftps = exported["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|connection| connection["access"]["protocol"] == "ftps")
        .unwrap();
    assert_eq!(ftps["access"], original["connections"][2]["access"]);
    assert!(
        ftps.get("certificateTrust").is_none(),
        "trust stays on this Mac"
    );
    assert_eq!(
        ftps["mountedRoots"][0]["root"]["config"]["absolutePath"],
        "/pub/out"
    );
    // Portable V7 imports FTPS untrusted, under fresh local identities.
    let directory = TempDir::new().unwrap();
    let SettingsStartup::FirstRun(settings) = open(&directory) else {
        panic!("first run");
    };
    let mut importer = ConnectionAuthority::new(settings);
    let snapshot = importer
        .import_portable_settings(0, &serde_json::to_vec(&exported).unwrap())
        .unwrap();
    let imported = snapshot
        .connections
        .iter()
        .find(|connection| connection.access.ftps().is_some())
        .unwrap();
    assert!(imported.certificate_trust.is_none());
    assert_ne!(imported.connection_id, "connection.ftps");
    // A portable trust field is refused as an unknown field.
    let mut with_trust = exported.clone();
    with_trust["connections"][2]["certificateTrust"] = certificate_trust(HOST, 21, 1);
    assert!(matches!(
        importer.import_portable_settings(
            snapshot.document_revision,
            &serde_json::to_vec(&with_trust).unwrap()
        ),
        Err(ConnectionAuthorityError::PortableSettings(_))
    ));
    // Portable V6 (no FTPS) upgrades; portable V6 or V5 carrying FTPS is invalid.
    let mut v6 = exported.clone();
    v6["schemaVersion"] = json!(6);
    assert!(matches!(
        importer.import_portable_settings(
            snapshot.document_revision,
            &serde_json::to_vec(&v6).unwrap()
        ),
        Err(ConnectionAuthorityError::PortableSettings(_))
    ));
    let mut v5 = v6.clone();
    v5["schemaVersion"] = json!(5);
    assert!(matches!(
        importer.import_portable_settings(
            snapshot.document_revision,
            &serde_json::to_vec(&v5).unwrap()
        ),
        Err(ConnectionAuthorityError::PortableSettings(_))
    ));
    v6["connections"]
        .as_array_mut()
        .unwrap()
        .retain(|connection| connection["access"]["protocol"] != "ftps");
    let upgraded = importer
        .import_portable_settings(
            snapshot.document_revision,
            &serde_json::to_vec(&v6).unwrap(),
        )
        .unwrap();
    assert!(
        upgraded
            .connections
            .iter()
            .any(|connection| connection.access.sftp().is_some())
    );
    assert!(
        upgraded
            .connections
            .iter()
            .all(|connection| connection.access.ftps().is_none())
    );
}

fn presenter(outcome: NativeStaticCredentialPromptOutcome) -> NativeStaticCredentialPresenter {
    NativeStaticCredentialPresenter::new(move || async move { Ok(outcome) })
}

pub(crate) fn ftps_config(host: &str, port: u16) -> FtpsConnectionSettingsV1 {
    FtpsConnectionSettingsV1::new(host, port, FtpsModeV1::Explicit, "spike").unwrap()
}

/// Create one FTPS Connection through the native-static handoff, with the
/// password a test server expects.
pub(crate) async fn create_ftps(
    authority: &mut ConnectionAuthority,
    config: FtpsConnectionSettingsV1,
    password: &str,
) -> String {
    let before = authority.snapshot().connections.len();
    let outcome = authority
        .apply_with_native_static_handoff(
            ConnectionChangeIntent::CreateFtpsConnection {
                expected_document_revision: authority.snapshot().document_revision,
                display_name: "Exports".into(),
                presentation_order: u32::try_from(before).unwrap(),
                config,
            },
            presenter(NativeStaticCredentialPromptOutcome::SubmittedFtps(
                NativeFtpsCredential::password(Zeroizing::new(password.into())).unwrap(),
            )),
        )
        .await
        .unwrap();
    let ConnectionMutationOutcome::Applied(_) = outcome else {
        panic!("applied: {outcome:?}");
    };
    let snapshot = authority.snapshot();
    snapshot
        .connections
        .iter()
        .find(|connection| {
            connection.access.ftps().is_some() && connection.presentation_order as usize == before
        })
        .unwrap()
        .connection_id
        .clone()
}

#[tokio::test]
async fn ftps_creation_stages_one_pftp_envelope_and_refuses_another_protocols_secret() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_ftps(&mut authority, ftps_config(HOST, 21), "synthetic-password").await;
    let snapshot = authority.snapshot();
    let connection = &snapshot.connections[0];
    assert_eq!(connection.connection_id, id);
    assert_eq!(
        connection.credential_source,
        CredentialSource::VaultStatic {}
    );
    let stored = vault
        .items
        .lock()
        .unwrap()
        .get(&connection.credential_binding_id)
        .cloned()
        .unwrap();
    assert_eq!(&stored[..4], b"PFTP");
    assert!(
        !String::from_utf8_lossy(&stored).contains("ftp.example.com"),
        "only the secret is in the vault"
    );
    // An SFTP secret submitted for an FTPS prompt is refused, never staged.
    let before = vault.items.lock().unwrap().len();
    let refused = authority
        .apply_with_native_static_handoff(
            ConnectionChangeIntent::CreateFtpsConnection {
                expected_document_revision: authority.snapshot().document_revision,
                display_name: "Other".into(),
                presentation_order: 1,
                config: ftps_config(HOST, 990),
            },
            presenter(NativeStaticCredentialPromptOutcome::SubmittedSftp(
                NativeSftpCredential::password(Zeroizing::new("pw".into())).unwrap(),
            )),
        )
        .await;
    assert!(refused.is_err());
    assert_eq!(vault.items.lock().unwrap().len(), before);
    // A password a control line cannot carry never reaches the vault.
    assert!(NativeFtpsCredential::password(Zeroizing::new("a\r\nPASS b".into())).is_err());
    // The sheet's own refusal is a typed presentation failure.
    let canceled = authority
        .apply_with_native_static_handoff(
            ConnectionChangeIntent::CreateFtpsConnection {
                expected_document_revision: authority.snapshot().document_revision,
                display_name: "Other".into(),
                presentation_order: 1,
                config: ftps_config(HOST, 990),
            },
            NativeStaticCredentialPresenter::new(|| async {
                Err(NativeCredentialPresentationError::FtpsPasswordUnrepresentable)
            }),
        )
        .await;
    assert!(matches!(
        canceled,
        Err(ConnectionAuthorityError::NativeCredentialPresentation {
            status: NativeCredentialPresentationError::FtpsPasswordUnrepresentable
        })
    ));
}

#[tokio::test]
async fn the_local_check_reads_the_exact_envelope_and_reports_lock_or_absence() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_ftps(&mut authority, ftps_config(HOST, 21), "synthetic-password").await;
    let revision = authority.snapshot().connections[0]
        .connection_revision
        .clone();
    let binding = authority.snapshot().connections[0]
        .credential_binding_id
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
    vault
        .items
        .lock()
        .unwrap()
        .insert(binding.clone(), b"PSSH\x01not-ftps".to_vec());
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

fn request(authority: &ConnectionAuthority, epoch: u64) -> FtpsBindingRequest {
    let connection = &authority.snapshot().connections[0];
    FtpsBindingRequest {
        connection_id: connection.connection_id.clone(),
        connection_revision: connection.connection_revision.clone(),
        credential_binding_id: connection.credential_binding_id.clone(),
        trust_epoch: epoch,
    }
}

fn observe(
    authority: &ConnectionAuthority,
    kind: FtpsCertificateObservationKind,
    epoch: u64,
    sha256: [u8; 32],
) -> String {
    let id = authority.snapshot().connections[0].connection_id.clone();
    observe_on(authority, &id, kind, epoch, sha256)
}

/// A native report about one Connection's current Binding.
fn observe_on(
    authority: &ConnectionAuthority,
    connection_id: &str,
    kind: FtpsCertificateObservationKind,
    epoch: u64,
    sha256: [u8; 32],
) -> String {
    let snapshot = authority.snapshot();
    let connection = snapshot
        .connections
        .iter()
        .find(|connection| connection.connection_id == connection_id)
        .unwrap();
    let access = connection.access.ftps().unwrap();
    let id = FtpsCertificateObservations::mint_id().unwrap();
    authority
        .ftps_certificates()
        .record(FtpsCertificateObservation {
            id: id.clone(),
            connection_id: connection.connection_id.clone(),
            connection_revision: connection.connection_revision.clone(),
            trust_epoch: epoch,
            host: access.host().into(),
            port: access.port(),
            sha256,
            fingerprint: certificate_fingerprint(sha256),
            facts: sample_certificate_facts(access.host()),
            kind,
            observed_at_unix_ms: 9,
        });
    id
}

#[tokio::test]
async fn acquisition_is_per_operation_and_refuses_lock_stale_bindings_and_unresolved_trust() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_ftps(&mut authority, ftps_config(HOST, 21), "synthetic-password").await;
    let material = authority
        .begin_ftps_acquisition(&request(&authority, 0))
        .unwrap()
        .resolve()
        .await
        .unwrap();
    assert_eq!(material.pin, None, "nothing trusted yet");
    assert_eq!(
        format!("{material:?}"),
        "FtpsAcquiredMaterial([REDACTED])",
        "no secret in Debug output"
    );
    // Lock blocks only later acquisition: the issued material is untouched.
    vault.locked.store(true, Ordering::SeqCst);
    assert_eq!(
        authority
            .begin_ftps_acquisition(&request(&authority, 0))
            .unwrap()
            .resolve()
            .await
            .unwrap_err(),
        FtpsAcquisitionError::CredentialUnavailable(ConnectionAvailability::Locked)
    );
    drop(material);
    vault.locked.store(false, Ordering::SeqCst);
    assert_eq!(
        authority
            .begin_ftps_acquisition(&request(&authority, 1))
            .unwrap_err(),
        FtpsAcquisitionError::ConfigurationChanged
    );
    let mut stale = request(&authority, 0);
    stale.credential_binding_id = "binding.old".into();
    assert_eq!(
        authority.begin_ftps_acquisition(&stale).unwrap_err(),
        FtpsAcquisitionError::ConfigurationChanged
    );
    // An unresolved first contact stops new connections until resolved.
    let observation = observe(
        &authority,
        FtpsCertificateObservationKind::FirstContact,
        0,
        [1; 32],
    );
    assert_eq!(
        authority
            .begin_ftps_acquisition(&request(&authority, 0))
            .unwrap_err(),
        FtpsAcquisitionError::TrustUnresolved
    );
    authority
        .clear_ftps_certificate_observation(&id, &observation)
        .unwrap();
    // Confirming a first contact returns that pin with the next acquisition.
    let first = observe(
        &authority,
        FtpsCertificateObservationKind::FirstContact,
        0,
        [8; 32],
    );
    let prepared = authority
        .prepare_ftps_certificate_confirmation(document_revision(&authority), &id, &first)
        .unwrap();
    authority
        .apply_ftps_certificate_confirmation(prepared)
        .unwrap();
    let material = authority
        .begin_ftps_acquisition(&request(&authority, 1))
        .unwrap()
        .resolve()
        .await
        .unwrap();
    assert_eq!(material.pin, Some([8; 32]));
}

#[tokio::test]
async fn certificate_trust_is_confirmed_only_from_a_current_native_observation() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_ftps(&mut authority, ftps_config(HOST, 21), "synthetic-password").await;

    let first = observe(
        &authority,
        FtpsCertificateObservationKind::FirstContact,
        0,
        [1; 32],
    );
    let projected = authority.snapshot().connections[0]
        .certificate_observation
        .clone()
        .unwrap();
    assert_eq!(projected.observation_id, first);
    assert_eq!(projected.fingerprint, certificate_fingerprint([1; 32]));
    assert_eq!(projected.facts.subject(), Some("CN=ftp.example.com"));
    // The WebView can name a reference only: a forged one is refused.
    let forged = FtpsCertificateObservations::mint_id().unwrap();
    assert!(matches!(
        authority.prepare_ftps_certificate_confirmation(
            document_revision(&authority),
            &id,
            &forged
        ),
        Err(ConnectionAuthorityError::FtpsCertificateObservationStale)
    ));
    // A stale document revision is refused before anything is frozen.
    assert!(
        authority
            .prepare_ftps_certificate_confirmation(document_revision(&authority) + 1, &id, &first)
            .is_err()
    );
    // A first contact replaced between preparation and commit is refused.
    let prepared = authority
        .prepare_ftps_certificate_confirmation(document_revision(&authority), &id, &first)
        .unwrap();
    assert_eq!(
        prepared.facts().kind,
        FtpsCertificateObservationKind::FirstContact
    );
    assert_eq!(prepared.facts().mode, FtpsModeV1::Explicit);
    assert_eq!(prepared.facts().username, "spike");
    assert!(prepared.facts().previous_fingerprint.is_none());
    let replaced = observe(
        &authority,
        FtpsCertificateObservationKind::FirstContact,
        0,
        [2; 32],
    );
    assert!(matches!(
        authority.apply_ftps_certificate_confirmation(prepared),
        Err(ConnectionAuthorityError::FtpsCertificateObservationStale)
    ));
    // The current one commits epoch 1 with the observed pin and facts.
    let prepared = authority
        .prepare_ftps_certificate_confirmation(document_revision(&authority), &id, &replaced)
        .unwrap();
    authority
        .apply_ftps_certificate_confirmation(prepared)
        .unwrap();
    let connection = authority.snapshot().connections[0].clone();
    let trust = connection.certificate_trust.clone().unwrap();
    assert_eq!((trust.trust_epoch(), trust.sha256()), (1, Some([2; 32])));
    assert_eq!(trust.facts().subject(), Some("CN=ftp.example.com"));
    assert!(connection.certificate_observation.is_none());
    // A report of the previous epoch (a late first contact) is stale: it is
    // neither kept nor shown.
    observe(
        &authority,
        FtpsCertificateObservationKind::FirstContact,
        0,
        [3; 32],
    );
    assert!(
        authority.snapshot().connections[0]
            .certificate_observation
            .is_none()
    );

    // A change shows the trusted and the presented certificate.
    let changed = observe(
        &authority,
        FtpsCertificateObservationKind::Changed,
        1,
        [4; 32],
    );
    let prepared = authority
        .prepare_ftps_certificate_confirmation(document_revision(&authority), &id, &changed)
        .unwrap();
    assert_eq!(
        prepared.facts().previous_fingerprint.as_deref(),
        Some(certificate_fingerprint([2; 32]).as_str())
    );
    assert!(prepared.facts().previous_facts.is_some());
    // An access edit between preparation and commit invalidates it.
    let revision = connection.connection_revision.clone();
    authority
        .apply_with_native_static_handoff(
            ConnectionChangeIntent::ReplaceFtpsConnectionAccess {
                expected_document_revision: document_revision(&authority),
                connection_id: id.clone(),
                expected_connection_revision: revision,
                config: ftps_config(HOST, 21),
            },
            presenter(NativeStaticCredentialPromptOutcome::SubmittedFtps(
                NativeFtpsCredential::password(Zeroizing::new("again".into())).unwrap(),
            )),
        )
        .await
        .unwrap();
    assert!(
        authority
            .apply_ftps_certificate_confirmation(prepared)
            .is_err()
    );
    // The same endpoint kept epoch 1; the old Revision's observation left.
    let connection = authority.snapshot().connections[0].clone();
    assert_eq!(
        connection.certificate_trust.as_ref().unwrap().trust_epoch(),
        1
    );
    assert!(connection.certificate_observation.is_none());
    let changed = observe(
        &authority,
        FtpsCertificateObservationKind::Changed,
        1,
        [4; 32],
    );
    let prepared = authority
        .prepare_ftps_certificate_confirmation(document_revision(&authority), &id, &changed)
        .unwrap();
    authority
        .apply_ftps_certificate_confirmation(prepared)
        .unwrap();
    let trust = authority.snapshot().connections[0]
        .certificate_trust
        .clone()
        .unwrap();
    assert_eq!((trust.trust_epoch(), trust.sha256()), (2, Some([4; 32])));
}

#[tokio::test]
async fn a_later_match_or_a_stale_report_never_resolves_a_changed_certificate() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_ftps(&mut authority, ftps_config(HOST, 21), "synthetic-password").await;
    let first = observe(
        &authority,
        FtpsCertificateObservationKind::FirstContact,
        0,
        [1; 32],
    );
    let prepared = authority
        .prepare_ftps_certificate_confirmation(document_revision(&authority), &id, &first)
        .unwrap();
    authority
        .apply_ftps_certificate_confirmation(prepared)
        .unwrap();
    let changed = observe(
        &authority,
        FtpsCertificateObservationKind::Changed,
        1,
        [9; 32],
    );
    let revision = authority.snapshot().connections[0]
        .connection_revision
        .clone();
    // An operation that acquired before the change now matches the old pin.
    authority
        .ftps_certificates()
        .matched(&id, &revision, 1, 100);
    let projected = authority.snapshot().connections[0].clone();
    assert_eq!(
        projected
            .certificate_observation
            .map(|observation| observation.observation_id),
        Some(changed.clone())
    );
    assert_eq!(projected.certificate_matched_at_unix_ms, Some(100));
    // A late report of the previous epoch does not drop or replace it.
    observe(
        &authority,
        FtpsCertificateObservationKind::FirstContact,
        0,
        [7; 32],
    );
    observe(
        &authority,
        FtpsCertificateObservationKind::Changed,
        1,
        [6; 32],
    );
    assert_eq!(
        authority.snapshot().connections[0]
            .certificate_observation
            .clone()
            .map(|observation| observation.observation_id),
        Some(changed)
    );
    assert_eq!(
        authority
            .begin_ftps_acquisition(&request(&authority, 1))
            .unwrap_err(),
        FtpsAcquisitionError::TrustUnresolved
    );
}

/// Line, paragraph, control and format characters (WP10b review), and
/// since the WP11b review (P1-2) every space separator other than U+0020 and
/// every default-ignorable code point.
const UNSAFE_DISPLAY_CHARACTERS: [char; 18] = [
    '\u{2028}',
    '\u{2029}',
    '\u{0085}',
    '\u{0007}',
    '\u{009B}',
    '\u{200B}',
    '\u{202E}',
    '\u{FEFF}',
    '\u{00A0}',
    '\u{2007}',
    '\u{3000}',
    '\u{034F}',
    '\u{115F}',
    '\u{3164}',
    '\u{FE0F}',
    '\u{FFA0}',
    '\u{17B4}',
    '\u{E0100}',
];

/// The WP10b review rule for FTPS: names and users refuse line, paragraph,
/// bidi, control and format characters at every entry (create, rename,
/// access edit, portable import, a local document on read).
#[tokio::test]
async fn ftps_names_and_users_refuse_unsafe_characters_at_every_entry() {
    use super::ftps_settings::valid_ftps_display_name;
    for character in UNSAFE_DISPLAY_CHARACTERS {
        assert!(
            FtpsConnectionSettingsV1::new(
                HOST,
                21,
                FtpsModeV1::Explicit,
                &format!("deploy{character}x")
            )
            .is_err(),
            "U+{:04X} in a user",
            character as u32
        );
        assert!(!valid_ftps_display_name(&format!("Prod{character}x")));
    }
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_ftps(&mut authority, ftps_config(HOST, 21), "synthetic-password").await;
    for character in UNSAFE_DISPLAY_CHARACTERS {
        let created = authority
            .apply_with_native_static_handoff(
                ConnectionChangeIntent::CreateFtpsConnection {
                    expected_document_revision: document_revision(&authority),
                    display_name: format!("Prod{character}x"),
                    presentation_order: 1,
                    config: ftps_config(HOST, 990),
                },
                presenter(NativeStaticCredentialPromptOutcome::SubmittedFtps(
                    NativeFtpsCredential::password(Zeroizing::new("pw".into())).unwrap(),
                )),
            )
            .await;
        assert!(created.is_err(), "create with U+{:04X}", character as u32);
        let renamed = authority.apply(ConnectionChangeIntent::UpdateConnectionPresentation {
            expected_document_revision: document_revision(&authority),
            connection_id: id.clone(),
            display_name: format!("Exports{character}x"),
            presentation_order: 0,
        });
        assert!(renamed.is_err(), "rename with U+{:04X}", character as u32);
    }
    assert_eq!(authority.snapshot().connections.len(), 1);
    assert_eq!(authority.snapshot().connections[0].display_name, "Exports");
    // Edit Access carries the user: its settings type refuses it first.
    let edited: Result<FtpsConnectionSettingsV1, _> = serde_json::from_value(
        json!({"schemaVersion":1,"host":HOST,"port":21,"mode":"explicit","username":"spike\u{202E}"}),
    );
    assert!(edited.is_err());
    // A portable file carrying such a name or user is invalid as a whole.
    let exported: Value =
        serde_json::from_slice(&authority.export_portable_settings().unwrap()).unwrap();
    for (pointer, value) in [
        (
            "/connections/0/displayName",
            json!("Exports\u{2028}Server x"),
        ),
        (
            "/connections/0/access/config/username",
            json!("spike\u{202E}"),
        ),
        ("/connections/0/access/config/username", json!("anonymous")),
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
    let mut document = ftps_v8();
    document["connections"][2]["displayName"] = json!("Exports\u{2029}x");
    assert_damaged_and_preserved(&document);
}

/// Deleting, replacing (import) or resetting removes a Connection's
/// certificate observation; nothing stale is kept or shown.
#[tokio::test]
async fn deleting_importing_or_resetting_drops_certificate_observations() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    let id = create_ftps(&mut authority, ftps_config(HOST, 21), "synthetic-password").await;
    let store = authority.ftps_certificates();
    observe(
        &authority,
        FtpsCertificateObservationKind::FirstContact,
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
        let id = create_ftps(&mut authority, ftps_config(HOST, 21), "synthetic-password").await;
        observe_on(
            &authority,
            &id,
            FtpsCertificateObservationKind::FirstContact,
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

#[tokio::test]
async fn a_full_observation_store_refuses_acquisition_before_connecting() {
    let vault = FakeVault::default();
    let (_directory, mut authority) = authority(&vault);
    create_ftps(&mut authority, ftps_config(HOST, 21), "synthetic-password").await;
    authority.replace_ftps_certificates_for_test(FtpsCertificateObservations::with_capacity(0));
    assert_eq!(
        authority
            .begin_ftps_acquisition(&request(&authority, 0))
            .err(),
        Some(FtpsAcquisitionError::ObservationCapacity)
    );
}

/// The opt-in gate's classification: every mutation that creates, edits,
/// renames or removes an FTPS Connection or Mount is FTPS; the same
/// mutation of an S3 or SFTP row is not FTPS (SFTP has its own gate).
#[test]
fn every_mutation_of_an_ftps_row_is_classified_for_the_opt_in_gate() {
    use super::host_api::ConnectionMutationRequest;
    let (directory, _) = write_document(&ftps_v8());
    let registry = ConnectionAuthority::new(ready(&directory)).snapshot();
    let mutation =
        |value: Value| -> ConnectionMutationRequest { serde_json::from_value(value).unwrap() };
    let config =
        json!({"schemaVersion":1,"host":HOST,"port":990,"mode":"implicit","username":"browse"});
    for value in [
        json!({"kind":"createFtpsConnection","expectedDocumentRevision":3,"displayName":"New","presentationOrder":3,"config":config}),
        json!({"kind":"replaceFtpsConnectionAccess","expectedDocumentRevision":3,"connectionId":"connection.ftps","expectedConnectionRevision":"revision.ftps","config":config}),
        json!({"kind":"updateConnectionPresentation","expectedDocumentRevision":3,"connectionId":"connection.ftps","displayName":"Renamed","presentationOrder":0}),
        json!({"kind":"deleteConnection","expectedDocumentRevision":3,"connectionId":"connection.ftps","expectedConnectionRevision":"revision.ftps"}),
        json!({"kind":"createFtpsMountedRoot","expectedDocumentRevision":3,"connectionId":"connection.ftps","displayName":"More","root":{"absolutePath":"/more"}}),
        json!({"kind":"updateFtpsMountedRoot","expectedDocumentRevision":3,"mountId":"mount.ftps","displayName":"Out","root":{"absolutePath":"/other"}}),
        json!({"kind":"forgetMountedRoot","expectedDocumentRevision":3,"mountId":"mount.ftps"}),
    ] {
        let request = mutation(value.clone());
        assert!(request.touches_ftps(&registry), "{value}");
        assert!(!request.touches_sftp(&registry), "{value}");
    }
    for value in [
        json!({"kind":"updateConnectionPresentation","expectedDocumentRevision":3,"connectionId":"connection.sftp","displayName":"Renamed","presentationOrder":1}),
        json!({"kind":"forgetMountedRoot","expectedDocumentRevision":3,"mountId":"mount.s3"}),
        json!({"kind":"deleteConnection","expectedDocumentRevision":3,"connectionId":"unknown","expectedConnectionRevision":"r"}),
    ] {
        assert!(!mutation(value.clone()).touches_ftps(&registry), "{value}");
    }
    // FTPS mutations require the native password handoff.
    assert!(
        mutation(json!({"kind":"createFtpsConnection","expectedDocumentRevision":3,"displayName":"New","presentationOrder":3,"config":config}))
            .requires_native_static_handoff()
    );
    // A Mount of the wrong protocol is refused natively.
    let mut authority = ConnectionAuthority::new(ready(&directory));
    assert!(matches!(
        authority.apply(ConnectionChangeIntent::CreateFtpsMountedRoot {
            expected_document_revision: 3,
            connection_id: "connection.sftp".into(),
            display_name: "Wrong".into(),
            root: FtpsMountedRootSettingsV1::new("/x").unwrap(),
        }),
        Err(ConnectionAuthorityError::UnsupportedProtocol)
    ));
}

/// WP11b review F11 (measurement rewritten to lock the fix, was
/// `review_a_name_the_form_admits_is_refused_natively_as_a_generic_failure`):
/// native stays the authority for the whole name rule and refuses, before
/// any password sheet, every name the SFTP and FTPS forms now refuse first
/// with their own sentence (Bun covers the forms): a leading or trailing
/// space, and since the P1-2 ruling a space other than U+0020 or a
/// default-ignorable code point. A name with a combining mark stays valid.
#[test]
fn native_refuses_before_the_sheet_every_name_the_form_now_refuses_first() {
    let vault = FakeVault::default();
    let (_directory, authority) = authority(&vault);
    let prepare = |name: &str| {
        authority.prepare_native_static_change(ConnectionChangeIntent::CreateFtpsConnection {
            expected_document_revision: authority.snapshot().document_revision,
            display_name: name.into(),
            presentation_order: 0,
            config: ftps_config(HOST, 21),
        })
    };
    for name in [
        "Exports ",
        " Exports",
        "Ex\u{00A0}ports",
        "Ex\u{3164}ports",
        "Ex\u{FE0F}ports",
    ] {
        assert!(
            matches!(prepare(name), Err(ConnectionAuthorityError::Settings(_))),
            "native refuses {name:?} before the sheet"
        );
    }
    assert!(
        prepare("Cafe\u{0301} exports").is_ok(),
        "a combining mark of a real script is a valid name"
    );
}
