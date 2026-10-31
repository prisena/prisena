//! Public production-core settings tests over disposable non-secret JSON only.
//! No credential store, secret fixture, auth client or network operation exists.

use super::application_settings::{
    ConnectionAccessV1, NativeSettings, SettingsMutation, SettingsStartup,
};
use super::connection_registry::{
    AccessIntent, ConnectionAuthority, ConnectionAuthorityError, ConnectionAvailability,
    RegistryDerivedTarget,
};
use serde_json::{Value, json};
use std::fs;
use tempfile::TempDir;

fn s3_v5() -> Value {
    json!({
        "format":"prisena.application-settings", "schemaVersion":5,"documentRevision":7,
        "connections":[{
            "connectionId":"connection.keep","displayName":"Warehouse","presentationOrder":11,
            "connectionRevision":"revision.keep",
            "endpoint":{"kind":"custom","baseUrl":"https://storage.example","signingRegion":"us-east-1","defaultBucketRegion":"us-east-1"},
            "addressing":"pathStyle","transport":"httpsSystemTrust",
            "credentialBinding":{"bindingId":"binding.keep","source":{"kind":"vaultStatic"}}
        }],
        "mountedRoots":[{"mountId":"mount.keep","connectionId":"connection.keep","displayName":"Orders","bucket":"warehouse","prefix":"tables/orders","regionBinding":{"kind":"connectionDefault"}}],
        "connectionDeletionTombstones":[{"connectionId":"connection.deleted"}],
        "credentialCleanupTombstones":[{"connectionId":"connection.keep","vaultBindingId":"binding.old"},{"connectionId":"connection.deleted","vaultBindingId":"binding.deleted"}],
        "appearance":{"mode":"dark"},
        "queryEngine":{"executorThreads":2},
        "openBudget":{"openDeadlineSeconds":30},
        "evidence":{"windowRows":123},
        "workerJobs":{"openConcurrency":2},
        "pluginDefaults":{"parquet":"parquet"}
    })
}

fn hdfs_access() -> Value {
    json!({"protocol":"hdfs","config":{
        "schemaVersion":1,"realm":"EXAMPLE.COM","clientPrincipal":"user@EXAMPLE.COM",
        "kdcEndpoints":[{"host":"would-contact.invalid","port":88}],
        "nameNode":{"endpoint":{"host":"nn.invalid","port":8020},"servicePrincipal":"nn/explicit@EXAMPLE.COM"},
        "dataNodeMappings":[{"advertisedEndpoint":{"host":"dn.invalid","port":9866},"connectEndpoint":{"host":"dn.invalid","port":9868},"servicePrincipal":"dn/explicit@EXAMPLE.COM"}],
        "protection":"aes256Sha2GssapiPrivacyV1"
    }})
}

fn hdfs_v6() -> Value {
    let mut value = s3_v5();
    value["schemaVersion"] = json!(6);
    let connection = value["connections"][0].as_object_mut().unwrap();
    connection.remove("endpoint");
    connection.remove("addressing");
    connection.remove("transport");
    connection.insert("access".into(), hdfs_access());
    let root = value["mountedRoots"][0].as_object_mut().unwrap();
    root.remove("bucket");
    root.remove("prefix");
    root.remove("regionBinding");
    root.insert(
        "root".into(),
        json!({"protocol":"hdfs","config":{"absolutePath":"/warehouse/%2e%2e/orders"}}),
    );
    value
}

fn write_document(value: &Value) -> (TempDir, Vec<u8>) {
    let directory = TempDir::new().unwrap();
    let bytes = serde_json::to_vec_pretty(value).unwrap();
    fs::write(directory.path().join("application-settings.json"), &bytes).unwrap();
    (directory, bytes)
}

fn ready(directory: &TempDir) -> NativeSettings {
    match NativeSettings::open(directory.path()).unwrap() {
        SettingsStartup::Ready(settings) => settings,
        other => panic!("expected ready non-secret settings: {other:?}"),
    }
}

#[test]
fn v5_restore_preserves_all_local_authority_and_waits_for_explicit_v7_commit() {
    let original = s3_v5();
    let (directory, bytes) = write_document(&original);
    let mut settings = ready(&directory);
    assert_eq!(
        fs::read(directory.path().join("application-settings.json")).unwrap(),
        bytes
    );
    assert!(
        !directory
            .path()
            .join("application-settings.backup.json")
            .exists()
    );
    let snapshot = settings.snapshot();
    assert_eq!(snapshot.document_revision(), 7);
    assert_eq!(snapshot.connection_deletion_tombstone_count(), 1);
    assert_eq!(snapshot.credential_cleanup_tombstone_count(), 2);
    let connection = &snapshot.connections()[0];
    assert_eq!(connection.connection_id, "connection.keep");
    assert_eq!(connection.connection_revision, "revision.keep");
    assert_eq!(connection.credential_binding.binding_id, "binding.keep");
    assert!(matches!(connection.access, ConnectionAccessV1::S3(_)));
    assert_eq!(snapshot.mounted_roots()[0].mount_id, "mount.keep");
    settings
        .apply(
            7,
            SettingsMutation::UpdateConnectionPresentation {
                connection_id: "connection.keep".into(),
                display_name: "Renamed".into(),
                presentation_order: 11,
            },
        )
        .unwrap();
    let committed: Value = serde_json::from_slice(
        &fs::read(directory.path().join("application-settings.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(committed["schemaVersion"], 7);
    assert_eq!(committed["documentRevision"], 8);
    for key in [
        "connectionDeletionTombstones",
        "credentialCleanupTombstones",
        "appearance",
        "queryEngine",
        "openBudget",
        "evidence",
        "workerJobs",
        "pluginDefaults",
    ] {
        assert_eq!(committed[key], original[key], "{key}");
    }
    assert_eq!(
        committed["connections"][0]["credentialBinding"],
        original["connections"][0]["credentialBinding"]
    );
    for key in ["endpoint", "addressing", "transport"] {
        assert_eq!(
            committed["connections"][0]["access"]["config"][key],
            original["connections"][0][key]
        );
    }
    for key in ["bucket", "prefix", "regionBinding"] {
        assert_eq!(
            committed["mountedRoots"][0]["root"]["config"][key],
            original["mountedRoots"][0][key]
        );
    }
    drop(settings);
    let restored = ready(&directory);
    assert_eq!(
        restored.snapshot().connections()[0]
            .credential_binding
            .binding_id,
        "binding.keep"
    );
    assert_eq!(restored.snapshot().document_revision(), 8);
}

#[test]
fn unsupported_or_unknown_settings_preserve_the_original_file() {
    let mut future = s3_v5();
    future["schemaVersion"] = json!(8);
    let (directory, bytes) = write_document(&future);
    assert!(matches!(
        NativeSettings::open(directory.path()).unwrap(),
        SettingsStartup::UnsupportedVersion(_)
    ));
    assert_eq!(
        fs::read(directory.path().join("application-settings.json")).unwrap(),
        bytes
    );
    let mut unknown = s3_v5();
    unknown["unknownDomain"] = json!({});
    let (directory, bytes) = write_document(&unknown);
    assert!(matches!(
        NativeSettings::open(directory.path()).unwrap(),
        SettingsStartup::Damaged(_)
    ));
    assert_eq!(
        fs::read(directory.path().join("application-settings.json")).unwrap(),
        bytes
    );
    let mut unsupported = hdfs_v6();
    unsupported["connections"][0]["access"]["config"]["schemaVersion"] = json!(2);
    let (directory, bytes) = write_document(&unsupported);
    assert!(matches!(
        NativeSettings::open(directory.path()).unwrap(),
        SettingsStartup::Damaged(_)
    ));
    assert_eq!(
        fs::read(directory.path().join("application-settings.json")).unwrap(),
        bytes
    );
}

#[test]
fn portable_v4_wraps_s3_and_each_import_mints_new_local_identity() {
    let original = s3_v5();
    let old = &original["connections"][0];
    let old_root = &original["mountedRoots"][0];
    let portable = json!({"format":"prisena.portable-connection-settings","schemaVersion":4,
        "connections":[{"displayName":old["displayName"],"presentationOrder":old["presentationOrder"],"endpoint":old["endpoint"],"addressing":old["addressing"],"transport":old["transport"],
            "mountedRoots":[{"displayName":old_root["displayName"],"bucket":old_root["bucket"],"prefix":old_root["prefix"],"regionBinding":old_root["regionBinding"]}]}],
        "appearance":{"mode":"dark"},"pluginDefaults":{"parquet":"parquet"}});
    let directory = TempDir::new().unwrap();
    let settings = match NativeSettings::open(directory.path()).unwrap() {
        SettingsStartup::FirstRun(s) => s,
        _ => panic!("first run"),
    };
    let mut authority = ConnectionAuthority::new(settings);
    let first = authority
        .import_portable_settings(0, &serde_json::to_vec(&portable).unwrap())
        .unwrap();
    let exported: Value =
        serde_json::from_slice(&authority.export_portable_settings().unwrap()).unwrap();
    assert_eq!(exported["schemaVersion"], 6);
    assert_eq!(exported["connections"][0]["access"]["protocol"], "s3");
    assert_eq!(
        exported["connections"][0]["access"]["config"]["endpoint"],
        old["endpoint"]
    );
    for key in [
        "connectionId",
        "connectionRevision",
        "credentialBinding",
        "credentialSource",
        "availability",
    ] {
        assert!(exported["connections"][0].get(key).is_none(), "{key}");
    }
    assert!(
        exported["connections"][0]["mountedRoots"][0]
            .get("mountId")
            .is_none()
    );
    let second = authority
        .import_portable_settings(
            first.document_revision,
            &serde_json::to_vec(&exported).unwrap(),
        )
        .unwrap();
    assert_ne!(
        first.connections[0].connection_id,
        second.connections[0].connection_id
    );
    assert_ne!(
        first.connections[0].connection_revision,
        second.connections[0].connection_revision
    );
    assert_ne!(
        first.connections[0].credential_binding_id,
        second.connections[0].credential_binding_id
    );
    assert_ne!(
        first.mounted_roots[0].mount_id,
        second.mounted_roots[0].mount_id
    );
    assert_eq!(second.connection_deletion_tombstone_count, 1);
    assert_eq!(second.credential_cleanup_tombstone_count, 1);
}

#[test]
fn restored_hdfs_stays_unchecked_and_all_s3_access_entry_points_refuse_it() {
    let (directory, bytes) = write_document(&hdfs_v6());
    let settings = ready(&directory);
    assert_eq!(
        settings.snapshot().connections()[0]
            .credential_binding
            .binding_id,
        "binding.keep"
    );
    let mut authority = ConnectionAuthority::new(settings);
    assert_eq!(
        authority.snapshot().connections[0].availability,
        ConnectionAvailability::Unchecked
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    assert!(matches!(
        runtime.block_on(authority.check_current("connection.keep", "revision.keep")),
        Err(ConnectionAuthorityError::UnsupportedProtocol)
    ));
    let intent = || AccessIntent {
        connection_id: "connection.keep".into(),
        connection_revision: "revision.keep".into(),
        target: RegistryDerivedTarget::MountedRoot {
            mount_id: "mount.keep".into(),
        },
    };
    assert!(matches!(
        authority.bind_session_source(intent()),
        Err(ConnectionAuthorityError::UnsupportedProtocol)
    ));
    assert!(matches!(
        runtime.block_on(authority.acquire(intent())),
        Err(ConnectionAuthorityError::UnsupportedProtocol)
    ));
    assert!(matches!(
        runtime.block_on(authority.acquire_bucket_discovery("connection.keep", "revision.keep")),
        Err(ConnectionAuthorityError::UnsupportedProtocol)
    ));
    assert_eq!(
        fs::read(directory.path().join("application-settings.json")).unwrap(),
        bytes
    );
}

#[test]
fn a_mount_protocol_must_match_its_connection_without_repairing_input() {
    let mut document = hdfs_v6();
    document["mountedRoots"][0]["root"] = json!({"protocol":"s3","config":{"bucket":"warehouse","prefix":"","regionBinding":{"kind":"connectionDefault"}}});
    let (directory, bytes) = write_document(&document);
    assert!(matches!(
        NativeSettings::open(directory.path()).unwrap(),
        SettingsStartup::Damaged(_)
    ));
    assert_eq!(
        fs::read(directory.path().join("application-settings.json")).unwrap(),
        bytes
    );
}

#[test]
fn hdfs_mount_intents_preserve_identity_and_literal_paths_without_access() {
    use super::connection_registry::{
        ConnectionChangeIntent, ConnectionMutationOutcome, ConnectionMutationTarget,
    };
    let (directory, _) = write_document(&hdfs_v6());
    let mut authority = ConnectionAuthority::new(ready(&directory));
    let root = serde_json::from_value(json!({"absolutePath":"/warehouse/%2e%2e/new"})).unwrap();
    let created = authority
        .apply(ConnectionChangeIntent::CreateHdfsMountedRoot {
            expected_document_revision: 7,
            connection_id: "connection.keep".into(),
            display_name: "New path".into(),
            root,
        })
        .unwrap();
    let ConnectionMutationOutcome::Applied(created) = created else {
        panic!("expected settings mutation");
    };
    let ConnectionMutationTarget::MountedRoot {
        mount_id,
        connection_id,
    } = created.target
    else {
        panic!("expected mount identity");
    };
    assert_eq!(connection_id, "connection.keep");
    let updated = authority
        .apply(ConnectionChangeIntent::UpdateHdfsMountedRoot {
            expected_document_revision: created.document_revision,
            mount_id: mount_id.clone(),
            display_name: "Changed path".into(),
            root: serde_json::from_value(json!({"absolutePath":"/warehouse/%2e%2e/other"}))
                .unwrap(),
        })
        .unwrap();
    let ConnectionMutationOutcome::Applied(updated) = updated else {
        panic!("expected settings mutation");
    };
    assert!(
        matches!(updated.target, ConnectionMutationTarget::MountedRoot { mount_id: ref id, .. } if id == &mount_id)
    );
    let snapshot = authority.snapshot();
    let mounted = snapshot
        .mounted_roots
        .iter()
        .find(|item| item.mount_id == mount_id)
        .unwrap();
    let super::application_settings::MountedRootScopeV1::Hdfs(root) = &mounted.root else {
        panic!("expected HDFS root");
    };
    assert_eq!(
        root.root().absolute_path().as_str(),
        "/warehouse/%2e%2e/other"
    );
    assert_eq!(
        snapshot.connections[0].availability,
        ConnectionAvailability::Unchecked
    );
    assert_eq!(
        snapshot.connections[0].credential_binding_id,
        "binding.keep"
    );
}

#[test]
fn hdfs_mount_intents_refuse_s3_and_stale_documents() {
    use super::connection_registry::ConnectionChangeIntent;
    let (directory, bytes) = write_document(&s3_v5());
    let mut authority = ConnectionAuthority::new(ready(&directory));
    assert!(matches!(
        authority.apply(ConnectionChangeIntent::CreateHdfsMountedRoot {
            expected_document_revision: 7,
            connection_id: "connection.keep".into(),
            display_name: "Wrong protocol".into(),
            root: serde_json::from_value(json!({"absolutePath":"/warehouse"})).unwrap(),
        }),
        Err(ConnectionAuthorityError::UnsupportedProtocol)
    ));
    assert!(matches!(
        authority.apply(ConnectionChangeIntent::UpdateHdfsMountedRoot {
            expected_document_revision: 6,
            mount_id: "mount.keep".into(),
            display_name: "Stale path".into(),
            root: serde_json::from_value(json!({"absolutePath":"/warehouse"})).unwrap(),
        }),
        Err(ConnectionAuthorityError::StaleDocumentRevision { .. })
    ));
    assert_eq!(
        fs::read(directory.path().join("application-settings.json")).unwrap(),
        bytes
    );
}
