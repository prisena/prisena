use super::*;
use crate::connection_registry::{
    ConnectionAvailability, ConnectionMutationError, ConnectionMutationRequest,
    ConnectionMutationResponse, ConnectionRegistrySnapshot, PortableSettingsTransferResponse,
    apply_connection_mutation, import_portable_settings, prepare_hdfs_keytab_mutation,
};
use crate::ftps_settings::FtpsCertificateFactsV1;
use serde_json::{Value, json};

fn simple() -> Value {
    json!({
        "schemaVersion": 2,
        "authentication": {"kind":"simple", "userName":"reader"},
        "nameNodes": [{"endpoint":{"host":"nn.example.test", "port":8020}}]
    })
}

fn kerberos() -> Value {
    json!({
        "schemaVersion": 2,
        "authentication": {
            "kind": "kerberos", "realm": "EXAMPLE.TEST", "clientPrincipal": "reader@EXAMPLE.TEST",
            "kdcEndpoints": [{"host":"kdc.example.test", "port":88}]
        },
        "nameNodes": [{"endpoint":{"host":"nn.example.test", "port":8020}, "servicePrincipal":"hdfs/nn@EXAMPLE.TEST"}]
    })
}

fn document_v8() -> Value {
    let configurations = [
        (
            "s3",
            json!({
                "endpoint":{"kind":"awsRegional","region":"us-east-1"},
                "addressing":"pathStyle", "transport":"httpsSystemTrust"
            }),
        ),
        (
            "hdfs",
            json!({
                "schemaVersion":1,"realm":"EXAMPLE.TEST","clientPrincipal":"reader@EXAMPLE.TEST",
                "kdcEndpoints":[{"host":"kdc.example.test","port":88}],
                "nameNode":{"endpoint":{"host":"nn.example.test","port":8020},"servicePrincipal":"hdfs/nn@EXAMPLE.TEST"},
                "dataNodeMappings":[{
                    "advertisedEndpoint":{"host":"dn.example.test","port":9866},
                    "connectEndpoint":{"host":"127.0.0.1","port":19866},"servicePrincipal":"hdfs/dn@EXAMPLE.TEST"
                }],
                "protection":"aes256Sha2GssapiPrivacyV1"
            }),
        ),
        (
            "sftp",
            json!({
                "schemaVersion":1,"host":"sftp.example.test","port":22,"username":"browse","authentication":"password"
            }),
        ),
        (
            "ftps",
            json!({
                "schemaVersion":1,"host":"ftp.example.test","port":21,"username":"browse","mode":"explicit"
            }),
        ),
    ];
    let mut connections = Vec::new();
    let mut mounted_roots = Vec::new();
    for (order, (protocol, config)) in configurations.into_iter().enumerate() {
        let connection_id = format!("connection.{protocol}");
        connections.push(json!({
            "connectionId": connection_id, "connectionRevision": format!("revision.{protocol}"),
            "credentialBinding":{"bindingId":format!("binding.{protocol}"), "source":{"kind":"vaultStatic"}},
            "displayName": protocol, "presentationOrder": order,
            "access":{"protocol":protocol, "config":config}
        }));
        let root = if protocol == "s3" {
            json!({"bucket":"samples", "prefix":"data", "regionBinding":{"kind":"connectionDefault"}})
        } else {
            json!({"absolutePath":"/data/%20"})
        };
        mounted_roots.push(json!({
            "mountId":format!("mount.{protocol}"), "connectionId":connection_id,
            "displayName":protocol, "root":{"protocol":protocol, "config":root}
        }));
    }
    connections[2]["hostKeyTrust"] = json!(
        SftpHostKeyTrustV1::new("sftp.example.test", 22, "ssh-ed25519", [7; 32], 1, 0).unwrap()
    );
    let certificate_facts: FtpsCertificateFactsV1 = serde_json::from_value(json!({
        "subject": "CN=ftp.example.test", "subjectAlternativeNames": ["ftp.example.test"],
        "unshownAlternativeNames": 0
    }))
    .unwrap();
    connections[3]["certificateTrust"] = json!(
        FtpsCertificateTrustV1::new("ftp.example.test", 21, [7; 32], certificate_facts, 1, 0)
            .unwrap()
    );
    json!({
        "format": SETTINGS_FORMAT, "schemaVersion": 8, "documentRevision": 20,
        "connections": connections, "mountedRoots": mounted_roots,
        "connectionDeletionTombstones": [{"connectionId":"connection.expired"}],
        "credentialCleanupTombstones": [{"connectionId":"connection.expired","vaultBindingId":"binding.expired"}]
    })
}

fn seed(path: &Path, source: &Value) {
    std::fs::write(
        path.join(PRIMARY_FILE_NAME),
        serde_json::to_vec(source).unwrap(),
    )
    .unwrap();
}

fn open(path: &Path) -> NativeSettings {
    match NativeSettings::open(path).unwrap() {
        SettingsStartup::Ready(settings) | SettingsStartup::FirstRun(settings) => settings,
        other => panic!("expected an available Settings owner, got {other:?}"),
    }
}

fn committed(path: &Path) -> Value {
    let primary = std::fs::read(path.join(PRIMARY_FILE_NAME)).unwrap();
    assert_eq!(primary, std::fs::read(path.join(BACKUP_FILE_NAME)).unwrap());
    serde_json::from_slice(&primary).unwrap()
}

fn change(
    settings: &mut NativeSettings,
    revision: u64,
    mutation: Value,
) -> Result<ConnectionMutationResponse, ConnectionMutationError> {
    let request: ConnectionMutationRequest = serde_json::from_value(json!({
        "expectedDocumentRevision": revision,
        "mutation": mutation
    }))
    .unwrap();
    apply_connection_mutation(settings, request)
}

fn keytab_request(revision: u64, mutation: Value) -> ConnectionMutationRequest {
    serde_json::from_value(json!({
        "expectedDocumentRevision": revision,
        "mutation": mutation
    }))
    .unwrap()
}

#[cfg(feature = "hdfs-kerberos")]
#[test]
fn kerberos_mount_advertises_protected_file_open() {
    use crate::workspace_root::{
        HdfsWorkspaceMount, RemoteRootFileOpen, RemoteRootTransport, SelectedWorkspaceRegistry,
    };

    let directory = tempfile::tempdir().unwrap();
    let mut settings = open(directory.path());
    let mut configuration = kerberos();
    configuration["nameNodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "endpoint":{"host":"standby.example.test","port":8020},
            "servicePrincipal":"hdfs/standby.example.test@EXAMPLE.TEST",
        }));
    let plan = prepare_hdfs_keytab_mutation(
        &settings,
        keytab_request(
            0,
            json!({
                "kind":"createHdfsConnection", "displayName":"Kerberos", "config":configuration,
            }),
        ),
    )
    .unwrap();
    let created = plan.commit(&mut settings).unwrap();
    let saved = settings.snapshot().connections()[0]
        .access
        .hdfs_v2()
        .unwrap()
        .config();
    assert_eq!(saved.name_nodes().len(), 2);
    assert_eq!(
        saved.name_nodes()[1].service_principal().unwrap().as_str(),
        "hdfs/standby.example.test@EXAMPLE.TEST"
    );
    let mounted = change(&mut settings, created.registry.document_revision, json!({
        "kind":"createHdfsMountedRoot", "connectionId":created.connection_id, "displayName":"Browse", "root":{"absolutePath":"/browse"},
    })).unwrap();
    let selected = HdfsWorkspaceMount::select(
        settings.snapshot(),
        &mounted.registry.mounted_roots[0].mount_id,
    )
    .unwrap();
    let summary = SelectedWorkspaceRegistry::default()
        .bind_hdfs(selected)
        .unwrap();
    let facts = summary.remote.unwrap();
    assert_eq!(facts.transport, RemoteRootTransport::HdfsKerberos);
    assert_eq!(facts.file_open, RemoteRootFileOpen::Direct);
    assert_eq!(
        facts.connection_revision,
        created.registry.connections[0].connection_revision
    );
}

#[test]
fn native_keytab_settings_plan_replaces_the_binding_only_after_commit() {
    let directory = tempfile::tempdir().unwrap();
    let mut settings = open(directory.path());
    let prepared = prepare_hdfs_keytab_mutation(
        &settings,
        keytab_request(
            0,
            json!({
                "kind":"createHdfsConnection", "displayName":"Kerberos", "config":kerberos(),
            }),
        ),
    )
    .unwrap();
    let first_binding = prepared.binding_id().to_owned();
    assert_eq!(prepared.client().as_str(), "reader@EXAMPLE.TEST");
    assert!(settings.snapshot().connections().is_empty());
    let created = prepared.commit(&mut settings).unwrap();
    let first = &created.registry.connections[0];
    assert_eq!(first.credential_binding_id, first_binding);
    assert_eq!(first.credential_source, CredentialSource::VaultStatic {});
    let baseline = committed(directory.path());

    let replacement = || {
        keytab_request(
            created.registry.document_revision,
            json!({
                "kind":"updateHdfsConnection", "displayName":"Replaced", "config":kerberos(),
                "connectionId":first.connection_id, "expectedConnectionRevision":first.connection_revision,
            }),
        )
    };
    let candidate = prepare_hdfs_keytab_mutation(&settings, replacement()).unwrap();
    assert_ne!(candidate.binding_id(), first_binding);
    assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 0);
    settings.commit_failpoint = SettingsCommitFailpoint::AfterBackupSync;
    assert!(matches!(
        candidate.commit(&mut settings),
        Err(ConnectionMutationError::Settings(SettingsApplyError::Io(_)))
    ));
    let primary = std::fs::read(directory.path().join(PRIMARY_FILE_NAME)).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&primary).unwrap(), baseline);
    assert_eq!(
        ConnectionRegistrySnapshot::from_settings(settings.snapshot()),
        created.registry
    );

    let candidate = prepare_hdfs_keytab_mutation(&settings, replacement()).unwrap();
    let staged_binding = candidate.binding_id().to_owned();
    let committed_replacement = candidate.commit(&mut settings).unwrap();
    let second = &committed_replacement.registry.connections[0];
    assert_eq!(second.connection_id, first.connection_id);
    assert_ne!(second.connection_revision, first.connection_revision);
    assert_eq!(second.credential_binding_id, staged_binding);
    assert_eq!(second.credential_source, CredentialSource::VaultStatic {});
    assert_eq!(
        committed(directory.path())["credentialCleanupTombstones"],
        json!([{
            "connectionId":first.connection_id, "vaultBindingId":first_binding,
        }])
    );
}

#[test]
fn native_keytab_plan_rejects_simple_and_a_changed_settings_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let mut settings = open(directory.path());
    let simple_request =
        || json!({"kind":"createHdfsConnection", "displayName":"Simple", "config":simple()});
    assert!(matches!(
        prepare_hdfs_keytab_mutation(&settings, keytab_request(0, simple_request())),
        Err(ConnectionMutationError::UnsupportedProtocol)
    ));
    assert!(matches!(
        prepare_hdfs_keytab_mutation(
            &settings,
            keytab_request(
                0,
                json!({
                    "kind":"createHdfsConnection", "displayName":"", "config":kerberos(),
                })
            )
        ),
        Err(ConnectionMutationError::Settings(
            SettingsApplyError::InvalidMutation
        ))
    ));
    let prepared = prepare_hdfs_keytab_mutation(
        &settings,
        keytab_request(
            0,
            json!({
                "kind":"createHdfsConnection", "displayName":"Kerberos", "config":kerberos(),
            }),
        ),
    )
    .unwrap();
    change(&mut settings, 0, simple_request()).unwrap();
    assert!(matches!(
        prepared.ensure_current(&settings),
        Err(ConnectionMutationError::Settings(
            SettingsApplyError::StaleDocumentRevision { .. }
        ))
    ));
    assert!(matches!(
        prepared.commit(&mut settings),
        Err(ConnectionMutationError::Settings(
            SettingsApplyError::StaleDocumentRevision { .. }
        ))
    ));
    assert_eq!(settings.snapshot().connections().len(), 1);
}

#[test]
fn indeterminate_native_keytab_commit_keeps_a_recoverable_binding_reference() {
    let directory = tempfile::tempdir().unwrap();
    let mut settings = open(directory.path());
    let prepared = prepare_hdfs_keytab_mutation(
        &settings,
        keytab_request(
            0,
            json!({
                "kind":"createHdfsConnection", "displayName":"Kerberos", "config":kerberos(),
            }),
        ),
    )
    .unwrap();
    let second = prepare_hdfs_keytab_mutation(
        &settings,
        keytab_request(
            0,
            json!({
                "kind":"createHdfsConnection", "displayName":"Second", "config":kerberos(),
            }),
        ),
    )
    .unwrap();
    let binding = prepared.binding_id().to_owned();
    settings.commit_failpoint = SettingsCommitFailpoint::AfterPrimaryReplace;
    assert!(matches!(
        prepared.commit(&mut settings),
        Err(ConnectionMutationError::Settings(
            SettingsApplyError::CommitIndeterminate(_)
        ))
    ));
    assert!(settings.snapshot().connections().is_empty());
    assert!(matches!(
        second.ensure_current(&settings),
        Err(ConnectionMutationError::Settings(
            SettingsApplyError::CommitIndeterminate(_)
        ))
    ));
    assert_eq!(
        committed(directory.path())["connections"][0]["credentialBinding"]["bindingId"],
        binding
    );
    drop(settings);
    let reloaded = open(directory.path());
    assert_eq!(
        reloaded.snapshot().connections()[0]
            .credential_binding
            .binding_id,
        binding
    );
}

#[test]
fn hdfs_connection_and_mount_crud_survives_restart_and_returns_to_schema_eight() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let legacy = document_v8();
    seed(path, &legacy);
    let mut settings = open(path);
    let created = change(
        &mut settings,
        20,
        json!({
            "kind":"createHdfsConnection", "displayName":"Cluster", "config":simple()
        }),
    )
    .unwrap();
    assert!(created.changed);
    let connection_id = created.connection_id;
    let original = created.registry.connections.last().unwrap();
    assert_eq!(original.connection_id, connection_id);
    assert_eq!(original.credential_source, CredentialSource::Anonymous {});
    assert_eq!(original.availability, ConnectionAvailability::Unchecked);
    let original_revision = original.connection_revision.clone();
    let binding = original.credential_binding_id.clone();
    let created_document = committed(path);
    assert_eq!(created_document["schemaVersion"], 9);
    assert_eq!(
        created_document["connections"].as_array().unwrap()[..4],
        legacy["connections"].as_array().unwrap()[..]
    );
    assert_eq!(
        settings.export_portable_settings().unwrap_err(),
        PortableSettingsError::UnsupportedHdfsV2
    );

    let renamed = change(&mut settings, 21, json!({
        "kind":"updateHdfsConnection", "connectionId":connection_id,
        "expectedConnectionRevision":original_revision, "displayName":"Renamed", "config":simple()
    })).unwrap();
    let renamed = renamed.registry.connections.last().unwrap();
    assert_eq!(renamed.connection_revision, original_revision);
    assert_eq!(renamed.credential_binding_id, binding);

    let mut edited_config = simple();
    edited_config["nameNodes"][0]["endpoint"]["port"] = 9820.into();
    let edited = change(&mut settings, 22, json!({
        "kind":"updateHdfsConnection", "connectionId":connection_id,
        "expectedConnectionRevision":original_revision, "displayName":"Edited", "config":edited_config
    })).unwrap();
    let edited = edited.registry.connections.last().unwrap();
    let revised = edited.connection_revision.clone();
    assert_ne!(revised, original_revision);
    assert_eq!(edited.credential_binding_id, binding);
    assert_eq!(edited.display_name, "Edited");

    let created_mount = change(
        &mut settings,
        23,
        json!({
            "kind":"createHdfsMountedRoot", "connectionId":connection_id,
            "displayName":"Samples", "root":{"absolutePath":"/data/first"}
        }),
    )
    .unwrap();
    let mount_id = created_mount
        .registry
        .mounted_roots
        .iter()
        .find(|mount| mount.connection_id == connection_id)
        .unwrap()
        .mount_id
        .clone();
    change(
        &mut settings,
        24,
        json!({
            "kind":"updateHdfsMountedRoot", "mountId":mount_id, "displayName":"Latest",
            "root":{"absolutePath":"/data/%20/latest"}
        }),
    )
    .unwrap();
    drop(settings);

    let mut settings = open(path);
    let reloaded = ConnectionRegistrySnapshot::from_settings(settings.snapshot());
    assert_eq!(reloaded.document_revision, 25);
    let connection = reloaded.connections.last().unwrap();
    assert_eq!(connection.connection_id, connection_id);
    assert_eq!(connection.display_name, "Edited");
    assert_eq!(connection.connection_revision, revised);
    assert_eq!(connection.credential_binding_id, binding);
    let mount = reloaded
        .mounted_roots
        .iter()
        .find(|mount| mount.mount_id == mount_id)
        .unwrap();
    assert_eq!(mount.display_name, "Latest");
    assert_eq!(
        json!(mount.root)["config"]["absolutePath"],
        "/data/%20/latest"
    );

    change(
        &mut settings,
        25,
        json!({"kind":"forgetMountedRoot","mountId":mount_id}),
    )
    .unwrap();
    assert_eq!(committed(path)["schemaVersion"], 9);
    change(&mut settings, 26, json!({
        "kind":"deleteConnection", "connectionId":connection_id,"expectedConnectionRevision":revised
    })).unwrap();
    let deleted = committed(path);
    assert_eq!(deleted["schemaVersion"], 8);
    for key in ["connections", "mountedRoots", "credentialCleanupTombstones"] {
        assert_eq!(deleted[key], legacy[key]);
    }
    assert_eq!(
        deleted["connectionDeletionTombstones"],
        legacy["connectionDeletionTombstones"]
    );
    drop(settings);
    assert_eq!(open(path).snapshot().document_revision(), 27);
}

#[test]
fn legacy_upgrade_publishes_only_a_durable_revision_and_reuses_the_mount_identity() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    let legacy = document_v8();
    seed(path, &legacy);
    let saved_bytes = std::fs::read(path.join(PRIMARY_FILE_NAME)).unwrap();
    let mut settings = open(path);
    let snapshot = ConnectionRegistrySnapshot::from_settings(settings.snapshot());
    assert_eq!(
        snapshot.connections[1].availability,
        ConnectionAvailability::UpdateRequired
    );
    assert_eq!(
        snapshot.connections[2].availability,
        if cfg!(feature = "sftp") {
            ConnectionAvailability::Unchecked
        } else {
            ConnectionAvailability::Unsupported
        }
    );
    assert_eq!(
        std::fs::read(path.join(PRIMARY_FILE_NAME)).unwrap(),
        saved_bytes
    );
    let mount = json!({"kind":"updateHdfsMountedRoot", "mountId":"mount.hdfs","displayName":"New path","root":{"absolutePath":"/east"}});
    assert!(matches!(
        change(&mut settings, 20, mount.clone()),
        Err(ConnectionMutationError::UnsupportedProtocol)
    ));

    let upgrade = json!({
        "kind":"updateHdfsConnection", "connectionId":"connection.hdfs",
        "expectedConnectionRevision":"revision.hdfs","displayName":"Upgraded","config":simple()
    });
    assert!(matches!(
        change(&mut settings, 19, upgrade.clone()),
        Err(ConnectionMutationError::Settings(
            SettingsApplyError::StaleDocumentRevision { .. }
        ))
    ));
    settings.commit_failpoint = SettingsCommitFailpoint::AfterBackupSync;
    assert!(matches!(
        change(&mut settings, 20, upgrade.clone()),
        Err(ConnectionMutationError::Settings(SettingsApplyError::Io(_)))
    ));
    assert_eq!(
        ConnectionRegistrySnapshot::from_settings(settings.snapshot()),
        snapshot
    );
    assert_eq!(
        std::fs::read(path.join(PRIMARY_FILE_NAME)).unwrap(),
        saved_bytes
    );

    let accepted = change(&mut settings, 20, upgrade).unwrap();
    let revised = &accepted.registry.connections[1];
    assert_eq!(revised.connection_id, "connection.hdfs");
    assert_ne!(revised.connection_revision, "revision.hdfs");
    assert_ne!(revised.credential_binding_id, "binding.hdfs");
    assert_eq!(revised.credential_source, CredentialSource::Anonymous {});
    assert!(
        !json!(revised.access)["config"]
            .as_object()
            .unwrap()
            .contains_key("dataNodeMappings")
    );
    let stored = committed(path);
    assert_eq!(stored["mountedRoots"], legacy["mountedRoots"]);
    assert_eq!(
        stored["credentialCleanupTombstones"][1],
        json!({"connectionId":"connection.hdfs","vaultBindingId":"binding.hdfs"})
    );
    let edited = change(&mut settings, 21, mount).unwrap();
    let original_mount = edited
        .registry
        .mounted_roots
        .iter()
        .find(|mount| mount.mount_id == "mount.hdfs")
        .unwrap();
    assert_eq!(original_mount.connection_id, "connection.hdfs");
    assert_eq!(
        json!(original_mount.root)["config"]["absolutePath"],
        "/east"
    );
    change(&mut settings, 22, json!({
        "kind":"deleteConnection", "connectionId":"connection.hdfs", "expectedConnectionRevision":revised.connection_revision,
    })).unwrap();
    let deleted = committed(path);
    assert_eq!(deleted["schemaVersion"], 8);
    assert_eq!(
        deleted["connectionDeletionTombstones"][1],
        json!({"connectionId":"connection.hdfs"})
    );
    assert_eq!(
        deleted["credentialCleanupTombstones"],
        stored["credentialCleanupTombstones"]
    );
}

#[test]
fn older_schemas_and_wrong_bindings_cannot_carry_v2() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path();
    for (schema, config, source, allowed) in [
        (6, simple(), "anonymous", false),
        (7, simple(), "anonymous", false),
        (8, simple(), "anonymous", false),
        (9, simple(), "vaultStatic", false),
        (9, kerberos(), "anonymous", false),
        (9, simple(), "anonymous", true),
        (9, kerberos(), "vaultStatic", true),
    ] {
        let mut document = document_v8();
        let mut record = document["connections"][1].take();
        record["access"]["config"] = config;
        record["credentialBinding"]["source"]["kind"] = source.into();
        document["connections"] = json!([record]);
        document["mountedRoots"] = json!([document["mountedRoots"][1].take()]);
        document["schemaVersion"] = schema.into();
        seed(path, &document);
        let original = std::fs::read(path.join(PRIMARY_FILE_NAME)).unwrap();
        let startup = NativeSettings::open(path).unwrap();
        assert_eq!(
            matches!(startup, SettingsStartup::Ready(_)),
            allowed,
            "{schema}/{source}"
        );
        assert_eq!(
            std::fs::read(path.join(PRIMARY_FILE_NAME)).unwrap(),
            original
        );
    }
    let mut multiple = simple();
    multiple["nameNodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"endpoint":{"host":"standby.example.test","port":8020}}));
    let mut settings = open(path);
    assert!(matches!(
        change(
            &mut settings,
            20,
            json!({"kind":"createHdfsConnection","displayName":"Needs keytab","config":kerberos()})
        ),
        Err(ConnectionMutationError::UnsupportedProtocol)
    ));
    change(
        &mut settings,
        20,
        json!({"kind":"createHdfsConnection","displayName":"HA fixture","config":multiple}),
    )
    .unwrap();
    let connection = settings
        .snapshot()
        .connections()
        .iter()
        .find(|connection| connection.display_name == "HA fixture")
        .unwrap();
    let names = connection.access.hdfs_v2().unwrap().config().name_nodes();
    assert_eq!(names.len(), 2);
    assert_eq!(names[1].endpoint().host(), "standby.example.test");
}

#[test]
fn portable_v7_round_trips_legacy_configuration_and_refuses_v2() {
    let source = tempfile::tempdir().unwrap();
    seed(source.path(), &document_v8());
    let settings = open(source.path());
    let bytes = settings.export_portable_settings().unwrap();
    let mut portable: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(portable["schemaVersion"], 7);
    let records = portable["connections"].as_array().unwrap();
    assert_eq!(records.len(), 4);
    assert!(
        records
            .iter()
            .all(|record| !record.as_object().unwrap().keys().any(|name| {
                matches!(
                    name.as_str(),
                    "connectionId"
                        | "connectionRevision"
                        | "credentialBinding"
                        | "hostKeyTrust"
                        | "certificateTrust"
                )
            }))
    );
    assert_eq!(records[1]["access"]["config"]["schemaVersion"], 1);

    let target = tempfile::tempdir().unwrap();
    let mut imported = open(target.path());
    let response = import_portable_settings(&mut imported, 0, &bytes).unwrap();
    assert!(matches!(
        response,
        PortableSettingsTransferResponse::Imported {
            document_revision: 1,
            connection_count: 4
        }
    ));
    assert_eq!(committed(target.path())["schemaVersion"], 8);
    assert_ne!(
        imported.snapshot().connections()[1].connection_id,
        "connection.hdfs"
    );
    assert_eq!(imported.export_portable_settings().unwrap(), bytes);
    portable["connections"][1]["access"]["config"] = simple();
    assert!(matches!(
        import_portable_settings(&mut imported, 1, &serde_json::to_vec(&portable).unwrap()),
        Err(ConnectionMutationError::PortableSettings(
            PortableSettingsError::Invalid
        ))
    ));
    assert_eq!(imported.snapshot().document_revision(), 1);
}
