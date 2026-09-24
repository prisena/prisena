use prisena_core::application_settings::{
    Addressing, ConnectionEndpoint, ConnectionRecord, CredentialBinding, CredentialSource,
    MountedRootRecord, NativeSettings, RegionBinding, SettingsApplyError, SettingsMutation,
    SettingsRecoveryError, SettingsStartup, TransportSecurity,
};
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;

fn connection_record(
    connection_id: impl Into<String>,
    connection_revision: impl Into<String>,
    binding_id: impl Into<String>,
) -> Value {
    json!({
        "connectionId": connection_id.into(),
        "displayName": "Analytics",
        "presentationOrder": 0,
        "connectionRevision": connection_revision.into(),
        "endpoint": {
            "kind": "custom",
            "baseUrl": "http://127.0.0.1:8333",
            "signingRegion": "us-east-1",
            "defaultBucketRegion": "us-east-1"
        },
        "addressing": "pathStyle",
        "transport": "httpCleartext",
        "credentialBinding": {
            "bindingId": binding_id.into(),
            "source": {"kind": "anonymous"}
        }
    })
}

fn mounted_root_record(mount_id: impl Into<String>, connection_id: impl Into<String>) -> Value {
    json!({
        "mountId": mount_id.into(),
        "connectionId": connection_id.into(),
        "displayName": "Warehouse",
        "bucket": "warehouse",
        "prefix": "paimon/orders",
        "regionBinding": {"kind": "connectionDefault"}
    })
}

fn typed_connection(source: CredentialSource) -> ConnectionRecord {
    ConnectionRecord {
        connection_id: "connection.analytics".to_owned(),
        display_name: "Analytics".to_owned(),
        presentation_order: 0,
        connection_revision: "revision.analytics.1".to_owned(),
        endpoint: ConnectionEndpoint::Custom {
            base_url: "http://127.0.0.1:8333".to_owned(),
            signing_region: "us-east-1".to_owned(),
            default_bucket_region: "us-east-1".to_owned(),
        },
        addressing: Addressing::PathStyle,
        transport: TransportSecurity::HttpCleartext,
        credential_binding: CredentialBinding {
            binding_id: "binding.analytics.1".to_owned(),
            source,
        },
    }
}

fn typed_mounted_root() -> MountedRootRecord {
    MountedRootRecord {
        mount_id: "mount.analytics.warehouse".to_owned(),
        connection_id: "connection.analytics".to_owned(),
        display_name: "Warehouse".to_owned(),
        bucket: "warehouse".to_owned(),
        prefix: "paimon/orders".to_owned(),
        region_binding: RegionBinding::ConnectionDefault,
    }
}

fn settings_document(connections: Vec<Value>, mounted_roots: Vec<Value>) -> Value {
    json!({
        "format": "prisena.application-settings",
        "schemaVersion": 1,
        "documentRevision": 30,
        "connections": connections,
        "mountedRoots": mounted_roots,
        "connectionDeletionTombstones": [],
        "credentialCleanupTombstones": []
    })
}

fn write_settings_document(app_config_directory: &std::path::Path, document: &Value) {
    std::fs::write(
        app_config_directory.join("application-settings.json"),
        serde_json::to_vec(document).expect("serialize V1 settings document"),
    )
    .expect("write V1 settings document");
}

fn assert_document_damaged(case: &str, document: &Value) {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    write_settings_document(app_config_directory.path(), document);

    assert!(
        matches!(
            NativeSettings::open(app_config_directory.path())
                .expect("invalid typed records produce an explicit startup state"),
            SettingsStartup::Damaged(_)
        ),
        "{case} must damage V1 rather than publish a partial snapshot"
    );
}

#[test]
fn opening_without_settings_files_starts_with_an_empty_registry() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");

    let startup = NativeSettings::open(app_config_directory.path())
        .expect("open absent application settings as first run");
    let settings = match startup {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("two absent settings mirrors must be reported as first run"),
    };
    let snapshot = settings.snapshot();

    assert_eq!(
        (
            snapshot.document_revision(),
            snapshot.connection_count(),
            snapshot.mounted_root_count(),
            snapshot.connection_deletion_tombstone_count(),
            snapshot.credential_cleanup_tombstone_count(),
        ),
        (0, 0, 0, 0, 0),
    );
}

#[test]
fn a_second_settings_owner_gets_an_explicit_lock_state() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let first_owner = match NativeSettings::open(app_config_directory.path())
        .expect("first settings owner acquires the lifetime lock")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("the first settings owner must start normally"),
    };

    let second_startup = NativeSettings::open(app_config_directory.path())
        .expect("lock contention is an explicit startup state");

    assert!(matches!(second_startup, SettingsStartup::SecondProcessLock));

    drop(first_owner);
}

#[test]
fn second_process_reads_only_the_committed_local_settings_snapshot() {
    let directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut owner = match NativeSettings::open(directory.path()).expect("first owner") {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("first owner must acquire the settings lock"),
    };
    let initial = NativeSettings::read_secondary_local_snapshot(directory.path())
        .expect("second process reads empty first-run preferences");
    assert_eq!(initial.document_revision(), 0);
    assert_eq!(initial.plugin_defaults().effective_parquet(), "parquet");

    owner
        .apply(
            0,
            SettingsMutation::SetParquetPlugin {
                plugin_id: Some("parquet-basic".to_owned()),
            },
        )
        .expect("commit a non-default plugin choice");
    assert!(matches!(
        NativeSettings::open(directory.path()).expect("lock remains owned"),
        SettingsStartup::SecondProcessLock
    ));
    let primary = directory.path().join("application-settings.json");
    std::fs::set_permissions(&primary, std::fs::Permissions::from_mode(0o400))
        .expect("make the committed mirror read-only");
    let committed = NativeSettings::read_secondary_local_snapshot(directory.path())
        .expect("second process reads the exact committed preference");
    assert_eq!(committed.document_revision(), 1);
    assert_eq!(
        committed.plugin_defaults().effective_parquet(),
        "parquet-basic"
    );
    assert_eq!(owner.snapshot().document_revision(), 1);
    assert_eq!(
        std::fs::metadata(primary)
            .expect("primary remains readable")
            .permissions()
            .mode()
            & 0o777,
        0o400,
        "the secondary reader must not repair permissions or mutate owner state"
    );
}

#[test]
fn second_process_local_reader_refuses_a_symlinked_primary() {
    let directory = tempfile::tempdir().expect("isolated settings directory");
    let outside = tempfile::NamedTempFile::new().expect("outside file");
    std::os::unix::fs::symlink(
        outside.path(),
        directory.path().join("application-settings.json"),
    )
    .expect("symlink primary");
    assert!(NativeSettings::read_secondary_local_snapshot(directory.path()).is_err());
}

#[test]
fn settings_lock_refuses_a_symbolic_link() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let unrelated_file = app_config_directory.path().join("unrelated-file");
    std::fs::write(&unrelated_file, b"not a Prisena lock").expect("create unrelated file");
    std::os::unix::fs::symlink(
        &unrelated_file,
        app_config_directory
            .path()
            .join("application-settings.lock"),
    )
    .expect("create adversarial lock symlink");

    let startup = NativeSettings::open(app_config_directory.path());

    assert!(startup.is_err());
}

#[test]
fn first_run_creates_its_missing_application_config_directory() {
    let parent_directory = tempfile::tempdir().expect("create isolated parent directory");
    let app_config_directory = parent_directory.path().join("prisena-config");

    let startup = NativeSettings::open(&app_config_directory)
        .expect("create and open the missing application config directory");

    assert!(matches!(startup, SettingsStartup::FirstRun(_)));
}

#[test]
fn settings_lock_is_owner_only_after_open() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let lock_path = app_config_directory
        .path()
        .join("application-settings.lock");
    std::fs::write(&lock_path, b"").expect("create pre-existing lock file");
    std::fs::set_permissions(&lock_path, std::fs::Permissions::from_mode(0o644))
        .expect("make pre-existing lock file too broad");

    let settings = match NativeSettings::open(app_config_directory.path())
        .expect("open first run and secure its lock file")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("the first settings owner must start normally"),
    };
    let mode = std::fs::metadata(&lock_path)
        .expect("read secured lock metadata")
        .permissions()
        .mode()
        & 0o777;

    assert_eq!(mode, 0o600);

    drop(settings);
}

#[test]
fn existing_application_config_directory_is_owner_only_after_open() {
    let parent_directory = tempfile::tempdir().expect("create isolated parent directory");
    let app_config_directory = parent_directory.path().join("prisena-config");
    std::fs::create_dir(&app_config_directory).expect("create application config directory");
    std::fs::set_permissions(
        &app_config_directory,
        std::fs::Permissions::from_mode(0o755),
    )
    .expect("make application config directory too broad");

    let settings = match NativeSettings::open(&app_config_directory)
        .expect("open first run and secure its application config directory")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("the first settings owner must start normally"),
    };
    let mode = std::fs::metadata(&app_config_directory)
        .expect("read secured application config directory metadata")
        .permissions()
        .mode()
        & 0o777;

    assert_eq!(mode, 0o700);

    drop(settings);
}

#[test]
fn settings_mirror_refuses_a_symbolic_link() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let unrelated_file = app_config_directory.path().join("unrelated-file");
    std::fs::write(&unrelated_file, b"not Prisena settings").expect("create unrelated file");
    std::os::unix::fs::symlink(
        &unrelated_file,
        app_config_directory
            .path()
            .join("application-settings.json"),
    )
    .expect("create adversarial primary mirror symlink");

    let error = NativeSettings::open(app_config_directory.path())
        .expect_err("a settings mirror symbolic link must be rejected");

    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn oversized_settings_mirror_is_rejected_before_parsing() {
    const MAX_SETTINGS_BYTES: u64 = 8 * 1024 * 1024;

    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let primary_path = app_config_directory
        .path()
        .join("application-settings.json");
    let primary = std::fs::File::create(&primary_path).expect("create oversized primary mirror");
    primary
        .set_len(MAX_SETTINGS_BYTES + 1)
        .expect("size oversized primary mirror without allocating its contents");

    let error = NativeSettings::open(app_config_directory.path())
        .expect_err("an oversized settings mirror must be rejected before JSON parsing");

    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn existing_settings_mirror_is_owner_only_after_open() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let primary_path = app_config_directory
        .path()
        .join("application-settings.json");
    std::fs::write(&primary_path, b"{}").expect("create placeholder primary mirror");
    std::fs::set_permissions(&primary_path, std::fs::Permissions::from_mode(0o644))
        .expect("make placeholder primary mirror too broad");

    let damaged = match NativeSettings::open(app_config_directory.path())
        .expect("the placeholder mirror is an explicit damaged state")
    {
        SettingsStartup::Damaged(damaged) => damaged,
        _ => panic!("an incomplete V1 envelope must be damaged"),
    };
    let mode = std::fs::metadata(&primary_path)
        .expect("read secured primary mirror metadata")
        .permissions()
        .mode()
        & 0o777;

    assert_eq!(mode, 0o600);

    drop(damaged);
}

#[test]
fn future_settings_schema_is_explicit_and_keeps_the_lifetime_lock() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        br#"{
          "format": "prisena.application-settings",
          "schemaVersion": 6,
          "futureField": true
        }"#,
    )
    .expect("create a future settings document");

    let unsupported = match NativeSettings::open(app_config_directory.path())
        .expect("future schema is an explicit startup state")
    {
        SettingsStartup::UnsupportedVersion(unsupported) => unsupported,
        _ => panic!("a future settings schema must not be treated as damaged or first run"),
    };

    assert_eq!(unsupported.schema_version(), 6);
    assert!(matches!(
        NativeSettings::open(app_config_directory.path())
            .expect("the unsupported owner still serializes access"),
        SettingsStartup::SecondProcessLock
    ));

    drop(unsupported);
}

#[test]
fn future_backup_schema_is_explicit_when_primary_is_missing() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.backup.json"),
        br#"{
          "format": "prisena.application-settings",
          "schemaVersion": 7
        }"#,
    )
    .expect("create a future backup document");

    let unsupported = match NativeSettings::open(app_config_directory.path())
        .expect("future backup schema is an explicit startup state")
    {
        SettingsStartup::UnsupportedVersion(unsupported) => unsupported,
        _ => panic!("a future backup schema must not be treated as damaged or first run"),
    };

    assert_eq!(unsupported.schema_version(), 7);
}

#[test]
fn valid_empty_v1_primary_opens_as_ready() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        br#"{
          "format": "prisena.application-settings",
          "schemaVersion": 1,
          "documentRevision": 41,
          "connections": [],
          "mountedRoots": [],
          "connectionDeletionTombstones": [],
          "credentialCleanupTombstones": []
        }"#,
    )
    .expect("create an empty V1 primary document");

    let settings = match NativeSettings::open(app_config_directory.path())
        .expect("a valid supported primary opens normally")
    {
        SettingsStartup::Ready(settings) => settings,
        _ => panic!("a valid V1 primary must be authoritative"),
    };
    let snapshot = settings.snapshot();

    assert_eq!(snapshot.document_revision(), 41);
    assert_eq!(snapshot.connection_count(), 0);
    assert_eq!(snapshot.mounted_root_count(), 0);
    assert_eq!(snapshot.connection_deletion_tombstone_count(), 0);
    assert_eq!(snapshot.credential_cleanup_tombstone_count(), 0);
}

#[test]
fn valid_v1_backup_requires_explicit_recovery_when_primary_is_missing() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.backup.json"),
        br#"{
          "format": "prisena.application-settings",
          "schemaVersion": 1,
          "documentRevision": 12,
          "connections": [],
          "mountedRoots": [],
          "connectionDeletionTombstones": [],
          "credentialCleanupTombstones": []
        }"#,
    )
    .expect("create an empty V1 backup document");

    let recovery = match NativeSettings::open(app_config_directory.path())
        .expect("a valid backup is an explicit recovery state")
    {
        SettingsStartup::RecoveryRequired(recovery) => recovery,
        _ => panic!("a backup must not be silently promoted or treated as first run"),
    };

    assert_eq!(recovery.snapshot().document_revision(), 12);
    assert!(matches!(
        NativeSettings::open(app_config_directory.path())
            .expect("recovery ownership keeps the lifetime lock"),
        SettingsStartup::SecondProcessLock
    ));

    let settings = recovery
        .recover()
        .expect("explicitly restore the committed backup mirrors");
    assert_eq!(settings.snapshot().document_revision(), 12);
    let primary = std::fs::read(
        app_config_directory
            .path()
            .join("application-settings.json"),
    )
    .expect("read recovered primary");
    let backup = std::fs::read(
        app_config_directory
            .path()
            .join("application-settings.backup.json"),
    )
    .expect("read recovered backup");
    assert_eq!(primary, backup);
    drop(settings);

    let reopened = match NativeSettings::open(app_config_directory.path())
        .expect("reopen explicitly recovered settings")
    {
        SettingsStartup::Ready(settings) => settings,
        _ => panic!("recovery must publish a supported primary"),
    };
    assert_eq!(reopened.snapshot().document_revision(), 12);
}

#[test]
fn explicit_recovery_quarantines_the_exact_unreadable_primary() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let unreadable_primary = b"unreadable-primary-bytes";
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        unreadable_primary,
    )
    .expect("create unreadable primary");
    let mut backup = settings_document(vec![], vec![]);
    backup["documentRevision"] = json!(12);
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.backup.json"),
        serde_json::to_vec(&backup).expect("serialize supported backup"),
    )
    .expect("create supported backup");

    let recovery = match NativeSettings::open(app_config_directory.path())
        .expect("classify unreadable primary and supported backup")
    {
        SettingsStartup::RecoveryRequired(recovery) => recovery,
        _ => panic!("the supported backup must require explicit recovery"),
    };
    let settings = recovery
        .recover()
        .expect("quarantine the unreadable primary and restore the mirror");
    assert_eq!(settings.snapshot().document_revision(), 12);

    let quarantines = std::fs::read_dir(app_config_directory.path())
        .expect("enumerate recovered settings directory")
        .filter_map(|entry| {
            let entry = entry.expect("read recovered settings child");
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with("application-settings.unreadable.")
                .then_some((name, entry.path()))
        })
        .collect::<Vec<_>>();
    assert_eq!(quarantines.len(), 1);
    assert!(quarantines[0].0.ends_with(".json"));
    assert_eq!(
        std::fs::read(&quarantines[0].1).expect("read quarantined primary"),
        unreadable_primary
    );
    assert_eq!(
        std::fs::metadata(&quarantines[0].1)
            .expect("read quarantined primary metadata")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    assert_eq!(
        std::fs::read(
            app_config_directory
                .path()
                .join("application-settings.json")
        )
        .expect("read recovered primary"),
        std::fs::read(
            app_config_directory
                .path()
                .join("application-settings.backup.json")
        )
        .expect("read recovered backup")
    );
}

#[test]
fn recovery_refuses_to_quarantine_a_primary_replaced_after_startup() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        b"initial-unreadable-primary",
    )
    .expect("create initial unreadable primary");
    let mut backup = settings_document(vec![], vec![]);
    backup["documentRevision"] = json!(12);
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.backup.json"),
        serde_json::to_vec(&backup).expect("serialize supported backup"),
    )
    .expect("create supported backup");
    let recovery =
        match NativeSettings::open(app_config_directory.path()).expect("classify recovery state") {
            SettingsStartup::RecoveryRequired(recovery) => recovery,
            _ => panic!("the supported backup must require explicit recovery"),
        };
    std::fs::remove_file(
        app_config_directory
            .path()
            .join("application-settings.json"),
    )
    .expect("remove the originally opened primary");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        b"replacement-primary-must-survive",
    )
    .expect("replace primary behind the settings owner");

    let error = recovery
        .recover()
        .expect_err("recovery must bind the primary classified at startup");
    assert!(matches!(error, SettingsRecoveryError::PrimaryChanged));
    assert_eq!(
        std::fs::read(
            app_config_directory
                .path()
                .join("application-settings.json")
        )
        .expect("read replacement primary"),
        b"replacement-primary-must-survive"
    );
    assert!(
        std::fs::read_dir(app_config_directory.path())
            .expect("enumerate unchanged settings directory")
            .all(|entry| {
                !entry
                    .expect("read settings child")
                    .file_name()
                    .to_string_lossy()
                    .starts_with("application-settings.unreadable.")
            })
    );
}

#[test]
fn two_invalid_settings_mirrors_are_explicitly_damaged_and_keep_the_lock() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        b"not-json-primary",
    )
    .expect("create invalid primary mirror");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.backup.json"),
        b"not-json-backup",
    )
    .expect("create invalid backup mirror");

    let damaged = match NativeSettings::open(app_config_directory.path())
        .expect("damaged settings are an explicit startup state")
    {
        SettingsStartup::Damaged(damaged) => damaged,
        _ => panic!("invalid mirrors must not become first run or recovery"),
    };

    assert!(matches!(
        NativeSettings::open(app_config_directory.path())
            .expect("damaged settings ownership keeps the lifetime lock"),
        SettingsStartup::SecondProcessLock
    ));

    drop(damaged);
    assert_eq!(
        std::fs::read(
            app_config_directory
                .path()
                .join("application-settings.json")
        )
        .expect("damaged primary bytes are preserved"),
        b"not-json-primary"
    );
    assert_eq!(
        std::fs::read(
            app_config_directory
                .path()
                .join("application-settings.backup.json")
        )
        .expect("damaged backup bytes are preserved"),
        b"not-json-backup"
    );
}

#[test]
fn incomplete_connection_record_damages_v1() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        br#"{
          "format": "prisena.application-settings",
          "schemaVersion": 1,
          "documentRevision": 1,
          "connections": [{}],
          "mountedRoots": [],
          "connectionDeletionTombstones": [],
          "credentialCleanupTombstones": []
        }"#,
    )
    .expect("create a V1 document with records outside the current tracer");

    assert!(matches!(
        NativeSettings::open(app_config_directory.path())
            .expect("an incomplete typed record is an explicit damaged state"),
        SettingsStartup::Damaged(_)
    ));
}

#[test]
fn v1_deletion_and_keychain_cleanup_tombstones_restore_as_ready() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        br#"{
          "format": "prisena.application-settings",
          "schemaVersion": 1,
          "documentRevision": 18,
          "connections": [],
          "mountedRoots": [],
          "connectionDeletionTombstones": [
            {"connectionId": "connection-deleted-1"}
          ],
          "credentialCleanupTombstones": [
            {
              "connectionId": "connection-deleted-1",
              "keychainBindingId": "binding-static-7"
            }
          ]
        }"#,
    )
    .expect("create a V1 document with cleanup obligations");

    let settings = match NativeSettings::open(app_config_directory.path())
        .expect("valid V1 tombstones restore without performing cleanup")
    {
        SettingsStartup::Ready(settings) => settings,
        _ => panic!("valid V1 tombstones must be part of the ready snapshot"),
    };
    let snapshot = settings.snapshot();

    assert_eq!(snapshot.document_revision(), 18);
    assert_eq!(snapshot.connection_count(), 0);
    assert_eq!(snapshot.mounted_root_count(), 0);
    assert_eq!(snapshot.connection_deletion_tombstone_count(), 0);
    assert_eq!(snapshot.credential_cleanup_tombstone_count(), 0);
}

#[test]
fn dangling_keychain_cleanup_tombstone_damages_v1() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        br#"{
          "format": "prisena.application-settings",
          "schemaVersion": 1,
          "documentRevision": 19,
          "connections": [],
          "mountedRoots": [],
          "connectionDeletionTombstones": [],
          "credentialCleanupTombstones": [
            {
              "connectionId": "connection-missing-1",
              "keychainBindingId": "binding-static-8"
            }
          ]
        }"#,
    )
    .expect("create a V1 document with a dangling cleanup obligation");

    let damaged = match NativeSettings::open(app_config_directory.path())
        .expect("invalid tombstone references are an explicit damaged state")
    {
        SettingsStartup::Damaged(damaged) => damaged,
        _ => panic!("cleanup cannot select an unknown Connection identity"),
    };

    drop(damaged);
}

#[test]
fn duplicate_keychain_cleanup_binding_damages_v1() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        br#"{
          "format": "prisena.application-settings",
          "schemaVersion": 1,
          "documentRevision": 20,
          "connections": [],
          "mountedRoots": [],
          "connectionDeletionTombstones": [
            {"connectionId": "connection-deleted-1"},
            {"connectionId": "connection-deleted-2"}
          ],
          "credentialCleanupTombstones": [
            {
              "connectionId": "connection-deleted-1",
              "keychainBindingId": "binding-static-duplicate"
            },
            {
              "connectionId": "connection-deleted-2",
              "keychainBindingId": "binding-static-duplicate"
            }
          ]
        }"#,
    )
    .expect("create duplicate cleanup identities");

    assert!(matches!(
        NativeSettings::open(app_config_directory.path())
            .expect("duplicate cleanup identity is an explicit damaged state"),
        SettingsStartup::Damaged(_)
    ));
}

#[test]
fn duplicate_connection_deletion_identity_damages_v1() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        br#"{
          "format": "prisena.application-settings",
          "schemaVersion": 1,
          "documentRevision": 21,
          "connections": [],
          "mountedRoots": [],
          "connectionDeletionTombstones": [
            {"connectionId": "connection-deleted-duplicate"},
            {"connectionId": "connection-deleted-duplicate"}
          ],
          "credentialCleanupTombstones": []
        }"#,
    )
    .expect("create duplicate deletion identities");

    assert!(matches!(
        NativeSettings::open(app_config_directory.path())
            .expect("duplicate deletion identity is an explicit damaged state"),
        SettingsStartup::Damaged(_)
    ));
}

#[test]
fn combined_tombstone_limit_is_enforced_before_snapshot_publication() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let deletion_tombstones = (0..257)
        .map(|index| {
            serde_json::json!({
                "connectionId": format!("connection-deleted-{index}")
            })
        })
        .collect::<Vec<_>>();
    let document = serde_json::json!({
        "format": "prisena.application-settings",
        "schemaVersion": 1,
        "documentRevision": 22,
        "connections": [],
        "mountedRoots": [],
        "connectionDeletionTombstones": deletion_tombstones,
        "credentialCleanupTombstones": []
    });
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        serde_json::to_vec(&document).expect("serialize oversized tombstone set"),
    )
    .expect("create a V1 document over the combined tombstone limit");

    assert!(matches!(
        NativeSettings::open(app_config_directory.path())
            .expect("a tombstone count breach is an explicit damaged state"),
        SettingsStartup::Damaged(_)
    ));
}

#[test]
fn empty_tombstone_identity_damages_v1() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        br#"{
          "format": "prisena.application-settings",
          "schemaVersion": 1,
          "documentRevision": 23,
          "connections": [],
          "mountedRoots": [],
          "connectionDeletionTombstones": [
            {"connectionId": "connection-deleted-1"}
          ],
          "credentialCleanupTombstones": [
            {
              "connectionId": "connection-deleted-1",
              "keychainBindingId": ""
            }
          ]
        }"#,
    )
    .expect("create an empty cleanup identity");

    assert!(matches!(
        NativeSettings::open(app_config_directory.path())
            .expect("an invalid durable identity is an explicit damaged state"),
        SettingsStartup::Damaged(_)
    ));
}

#[test]
fn representative_connection_and_mounted_root_restore_as_ready() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    std::fs::write(
        app_config_directory
            .path()
            .join("application-settings.json"),
        br#"{
          "format": "prisena.application-settings",
          "schemaVersion": 1,
          "documentRevision": 30,
          "connections": [
            {
              "connectionId": "connection.analytics",
              "displayName": "Analytics",
              "presentationOrder": 0,
              "connectionRevision": "revision.analytics.1",
              "endpoint": {
                "kind": "custom",
                "baseUrl": "http://127.0.0.1:8333",
                "signingRegion": "us-east-1",
                "defaultBucketRegion": "us-east-1"
              },
              "addressing": "pathStyle",
              "transport": "httpCleartext",
              "credentialBinding": {
                "bindingId": "binding.analytics.1",
                "source": {
                  "kind": "sharedStaticProfile",
                  "profileName": "analytics"
                }
              }
            }
          ],
          "mountedRoots": [
            {
              "mountId": "mount.analytics.warehouse",
              "connectionId": "connection.analytics",
              "displayName": "Warehouse",
              "bucket": "warehouse",
              "prefix": "paimon/orders",
              "regionBinding": {"kind": "connectionDefault"}
            }
          ],
          "connectionDeletionTombstones": [],
          "credentialCleanupTombstones": []
        }"#,
    )
    .expect("create a representative V1 settings document");

    let settings = match NativeSettings::open(app_config_directory.path())
        .expect("typed Connection and Mount records restore")
    {
        SettingsStartup::Ready(settings) => settings,
        _ => panic!("valid typed records must publish one ready snapshot"),
    };

    assert_eq!(settings.snapshot().document_revision(), 30);
    assert_eq!(settings.snapshot().connection_count(), 1);
    assert_eq!(settings.snapshot().mounted_root_count(), 1);
}

#[test]
fn every_v1_union_form_restores_without_an_ambient_credential_fallback() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");

    let mut keychain = connection_record(
        "connection-keychain",
        "revision-keychain",
        "binding-keychain",
    );
    keychain["endpoint"] = json!({"kind": "awsRegional", "region": "us-west-2"});
    keychain["transport"] = json!("httpsSystemTrust");
    keychain["credentialBinding"]["source"] = json!({"kind": "keychainStatic"});

    let mut environment = connection_record(
        "connection-environment",
        "revision-environment",
        "binding-environment",
    );
    environment["endpoint"] = json!({
        "kind": "custom",
        "baseUrl": "https://s3.example.test:9443",
        "signingRegion": "garage-1",
        "defaultBucketRegion": "garage-1"
    });
    environment["addressing"] = json!("virtualHostedStyle");
    environment["transport"] = json!("httpsSystemTrust");
    environment["credentialBinding"]["source"] = json!({"kind": "environmentOnly"});

    let mut profile =
        connection_record("connection-profile", "revision-profile", "binding-profile");
    profile["credentialBinding"]["source"] =
        json!({"kind": "sharedStaticProfile", "profileName": "analytics team"});

    let anonymous = connection_record(
        "connection-anonymous",
        "revision-anonymous",
        "binding-anonymous",
    );

    let mut fixed_region_root = mounted_root_record("mount-environment", "connection-environment");
    fixed_region_root["bucket"] = json!("warehouse.example");
    fixed_region_root["regionBinding"] = json!({"kind": "fixed", "region": "garage-2"});

    let document = settings_document(
        vec![keychain, environment, profile, anonymous],
        vec![
            mounted_root_record("mount-keychain", "connection-keychain"),
            fixed_region_root,
        ],
    );
    write_settings_document(app_config_directory.path(), &document);

    let settings = match NativeSettings::open(app_config_directory.path())
        .expect("all explicit V1 union forms restore")
    {
        SettingsStartup::Ready(settings) => settings,
        _ => panic!("known V1 union forms must publish a ready snapshot"),
    };

    assert_eq!(settings.snapshot().connection_count(), 4);
    assert_eq!(settings.snapshot().mounted_root_count(), 2);
}

#[test]
fn record_shapes_and_discriminators_are_strict() {
    let mut unknown_connection_field = settings_document(
        vec![connection_record("connection-1", "revision-1", "binding-1")],
        vec![],
    );
    unknown_connection_field["connections"][0]["secretAccessKey"] = json!("must-not-parse");

    let mut unknown_endpoint_field = settings_document(
        vec![connection_record("connection-1", "revision-1", "binding-1")],
        vec![],
    );
    unknown_endpoint_field["connections"][0]["endpoint"]["followRedirects"] = json!(true);

    let mut unknown_source = settings_document(
        vec![connection_record("connection-1", "revision-1", "binding-1")],
        vec![],
    );
    unknown_source["connections"][0]["credentialBinding"]["source"] =
        json!({"kind": "defaultProviderChain"});

    let mut secret_field_inside_source = settings_document(
        vec![connection_record("connection-1", "revision-1", "binding-1")],
        vec![],
    );
    secret_field_inside_source["connections"][0]["credentialBinding"]["source"] = json!({
        "kind": "keychainStatic",
        "secretAccessKey": "must-not-parse"
    });

    let mut unknown_region_binding = settings_document(
        vec![connection_record("connection-1", "revision-1", "binding-1")],
        vec![mounted_root_record("mount-1", "connection-1")],
    );
    unknown_region_binding["mountedRoots"][0]["regionBinding"] = json!({"kind": "resolveAws"});

    for (case, document) in [
        ("unknown Connection field", unknown_connection_field),
        ("unknown endpoint field", unknown_endpoint_field),
        ("ambient/default credential source", unknown_source),
        (
            "secret field inside credential source",
            secret_field_inside_source,
        ),
        ("process-local resolveAws state", unknown_region_binding),
    ] {
        assert_document_damaged(case, &document);
    }
}

#[test]
fn registry_identities_and_references_are_validated_together() {
    let connection = connection_record("connection-1", "revision-1", "binding-1");

    let duplicate_connection =
        settings_document(vec![connection.clone(), connection.clone()], vec![]);

    let mut second_same_revision = connection_record("connection-2", "revision-1", "binding-2");
    second_same_revision["presentationOrder"] = json!(1);
    let duplicate_revision =
        settings_document(vec![connection.clone(), second_same_revision], vec![]);

    let second_same_binding = connection_record("connection-2", "revision-2", "binding-1");
    let duplicate_binding =
        settings_document(vec![connection.clone(), second_same_binding], vec![]);

    let duplicate_mount = settings_document(
        vec![connection.clone()],
        vec![
            mounted_root_record("mount-1", "connection-1"),
            mounted_root_record("mount-1", "connection-1"),
        ],
    );

    let dangling_mount = settings_document(
        vec![connection.clone()],
        vec![mounted_root_record("mount-1", "connection-missing")],
    );

    let mut current_deletion = settings_document(vec![connection.clone()], vec![]);
    current_deletion["connectionDeletionTombstones"] = json!([{"connectionId": "connection-1"}]);

    let mut current_binding_cleanup = settings_document(vec![connection], vec![]);
    current_binding_cleanup["credentialCleanupTombstones"] = json!([{
        "connectionId": "connection-1",
        "keychainBindingId": "binding-1"
    }]);

    for (case, document) in [
        ("duplicate Connection ID", duplicate_connection),
        ("duplicate Connection Revision", duplicate_revision),
        ("duplicate current Credential Binding ID", duplicate_binding),
        ("duplicate Mount ID", duplicate_mount),
        ("dangling Mount Connection reference", dangling_mount),
        (
            "deletion tombstone for a current Connection",
            current_deletion,
        ),
        (
            "cleanup tombstone for a current Binding",
            current_binding_cleanup,
        ),
    ] {
        assert_document_damaged(case, &document);
    }
}

#[test]
fn cleanup_tombstone_may_refer_to_a_current_connection_but_not_its_current_binding() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut document = settings_document(
        vec![connection_record(
            "connection-1",
            "revision-1",
            "binding-current",
        )],
        vec![],
    );
    document["credentialCleanupTombstones"] = json!([{
        "connectionId": "connection-1",
        "keychainBindingId": "binding-superseded"
    }]);
    write_settings_document(app_config_directory.path(), &document);

    let settings = match NativeSettings::open(app_config_directory.path())
        .expect("a superseded Binding cleanup is associated with its current Connection")
    {
        SettingsStartup::Ready(settings) => settings,
        _ => panic!("a valid current-Connection cleanup obligation must restore"),
    };

    assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 0);
}

#[test]
fn connection_mount_and_tombstone_collection_limits_are_fail_closed() {
    let too_many_connections = (0..257)
        .map(|index| {
            connection_record(
                format!("connection-{index}"),
                format!("revision-{index}"),
                format!("binding-{index}"),
            )
        })
        .collect();
    assert_document_damaged(
        "257 current Connections",
        &settings_document(too_many_connections, vec![]),
    );

    let too_many_for_one_connection = (0..33)
        .map(|index| mounted_root_record(format!("mount-{index}"), "connection-1"))
        .collect();
    assert_document_damaged(
        "33 Mounts for one Connection",
        &settings_document(
            vec![connection_record("connection-1", "revision-1", "binding-1")],
            too_many_for_one_connection,
        ),
    );

    let connections = (0..256)
        .map(|index| {
            connection_record(
                format!("connection-{index}"),
                format!("revision-{index}"),
                format!("binding-{index}"),
            )
        })
        .collect();
    let too_many_mounts = (0..1_025)
        .map(|index| {
            mounted_root_record(
                format!("mount-{index}"),
                format!("connection-{}", index % 256),
            )
        })
        .collect();
    assert_document_damaged(
        "1,025 total Mounts",
        &settings_document(connections, too_many_mounts),
    );
}

#[test]
fn non_secret_connection_fields_obey_the_frozen_v1_grammars() {
    let base = settings_document(
        vec![connection_record("connection-1", "revision-1", "binding-1")],
        vec![mounted_root_record("mount-1", "connection-1")],
    );
    let mut cases = Vec::new();

    let mut empty_display_name = base.clone();
    empty_display_name["connections"][0]["displayName"] = json!("");
    cases.push(("empty display name", empty_display_name));

    let mut untrimmed_profile = base.clone();
    untrimmed_profile["connections"][0]["credentialBinding"]["source"] =
        json!({"kind": "sharedStaticProfile", "profileName": " analytics"});
    cases.push(("untrimmed profile name", untrimmed_profile));

    let mut invalid_region = base.clone();
    invalid_region["connections"][0]["endpoint"]["signingRegion"] = json!("us/east/1");
    cases.push(("invalid signing region", invalid_region));

    let mut mismatched_transport = base.clone();
    mismatched_transport["connections"][0]["transport"] = json!("httpsSystemTrust");
    cases.push(("endpoint scheme/Transport mismatch", mismatched_transport));

    let mut endpoint_path = base.clone();
    endpoint_path["connections"][0]["endpoint"]["baseUrl"] = json!("http://127.0.0.1:8333/s3");
    cases.push(("custom endpoint path", endpoint_path));

    let mut endpoint_userinfo = base.clone();
    endpoint_userinfo["connections"][0]["endpoint"]["baseUrl"] =
        json!("http://access:secret@127.0.0.1:8333");
    cases.push(("custom endpoint userinfo", endpoint_userinfo));

    let mut endpoint_leading_space = base.clone();
    endpoint_leading_space["connections"][0]["endpoint"]["baseUrl"] =
        json!(" http://127.0.0.1:8333");
    cases.push(("untrimmed custom endpoint", endpoint_leading_space));

    let mut endpoint_backslash_path = base.clone();
    endpoint_backslash_path["connections"][0]["endpoint"]["baseUrl"] =
        json!(r"http://127.0.0.1:8333\escaped");
    cases.push(("custom endpoint backslash path", endpoint_backslash_path));

    let mut invalid_path_bucket = base.clone();
    invalid_path_bucket["mountedRoots"][0]["bucket"] = json!("../warehouse");
    cases.push(("path-style bucket separator", invalid_path_bucket));

    let mut dot_path_bucket = base.clone();
    dot_path_bucket["mountedRoots"][0]["bucket"] = json!("..");
    cases.push(("path-style dot bucket", dot_path_bucket));

    let mut virtual_uppercase = base.clone();
    virtual_uppercase["connections"][0]["addressing"] = json!("virtualHostedStyle");
    virtual_uppercase["mountedRoots"][0]["bucket"] = json!("Warehouse");
    cases.push(("uppercase virtual-hosted bucket", virtual_uppercase));

    let mut virtual_ipv4 = base.clone();
    virtual_ipv4["connections"][0]["addressing"] = json!("virtualHostedStyle");
    virtual_ipv4["mountedRoots"][0]["bucket"] = json!("192.168.0.1");
    cases.push(("IPv4 virtual-hosted bucket", virtual_ipv4));

    for (label, prefix) in [
        ("leading slash prefix", "/paimon/orders"),
        ("trailing slash prefix", "paimon/orders/"),
        ("repeated delimiter prefix", "paimon//orders"),
        ("parent segment prefix", "paimon/../orders"),
        ("percent-bearing prefix", "paimon/%2F/orders"),
        ("query-bearing prefix", "paimon/orders?version=2"),
    ] {
        let mut document = base.clone();
        document["mountedRoots"][0]["prefix"] = json!(prefix);
        cases.push((label, document));
    }

    for (case, document) in cases {
        assert_document_damaged(case, &document);
    }
}

#[test]
fn v1_field_byte_limits_are_enforced_before_snapshot_publication() {
    let base = settings_document(
        vec![connection_record("connection-1", "revision-1", "binding-1")],
        vec![mounted_root_record("mount-1", "connection-1")],
    );
    let mut cases = Vec::new();

    let mut long_identity = base.clone();
    long_identity["connections"][0]["connectionId"] = json!("c".repeat(129));
    cases.push(("129-byte registry identity", long_identity));

    let mut long_display_name = base.clone();
    long_display_name["connections"][0]["displayName"] = json!("d".repeat(257));
    cases.push(("257-byte display name", long_display_name));

    let mut long_profile_name = base.clone();
    long_profile_name["connections"][0]["credentialBinding"]["source"] = json!({
        "kind": "sharedStaticProfile",
        "profileName": "p".repeat(129)
    });
    cases.push(("129-byte profile name", long_profile_name));

    let mut long_region = base.clone();
    long_region["connections"][0]["endpoint"]["signingRegion"] = json!("r".repeat(129));
    cases.push(("129-byte region", long_region));

    let mut long_bucket = base.clone();
    long_bucket["mountedRoots"][0]["bucket"] = json!("b".repeat(256));
    cases.push(("256-byte path-style bucket", long_bucket));

    let mut long_prefix = base.clone();
    long_prefix["mountedRoots"][0]["prefix"] = json!("p".repeat(1_025));
    cases.push(("1,025-byte prefix", long_prefix));

    let mut oversized_presentation_order = base;
    oversized_presentation_order["connections"][0]["presentationOrder"] =
        json!(u64::from(u32::MAX) + 1);
    cases.push((
        "presentation order outside u32",
        oversized_presentation_order,
    ));

    for (case, document) in cases {
        assert_document_damaged(case, &document);
    }
}

#[test]
fn completing_final_credential_cleanup_commits_both_mirrors_at_the_next_revision() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut document = settings_document(vec![], vec![]);
    document["schemaVersion"] = json!(4);
    document["documentRevision"] = json!(18);
    document["connectionDeletionTombstones"] = json!([{"connectionId": "connection-deleted-1"}]);
    document["credentialCleanupTombstones"] = json!([{
        "connectionId": "connection-deleted-1",
        "vaultBindingId": "binding-static-7"
    }]);
    write_settings_document(app_config_directory.path(), &document);

    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open the committed cleanup obligation")
    {
        SettingsStartup::Ready(settings) => settings,
        _ => panic!("the valid V1 primary must be ready"),
    };

    let receipt = settings
        .apply(
            18,
            SettingsMutation::CompleteCredentialCleanup {
                connection_id: "connection-deleted-1".to_owned(),
                vault_binding_id: "binding-static-7".to_owned(),
            },
        )
        .expect("durably commit completed credential cleanup");

    assert!(receipt.changed());
    assert_eq!(receipt.document_revision(), 19);
    assert_eq!(settings.snapshot().document_revision(), 19);
    assert_eq!(settings.snapshot().connection_deletion_tombstone_count(), 0);
    assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 0);
    for mirror_name in [
        "application-settings.json",
        "application-settings.backup.json",
    ] {
        let mode = std::fs::metadata(app_config_directory.path().join(mirror_name))
            .expect("read committed mirror metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
    }
    assert!(
        std::fs::read_dir(app_config_directory.path())
            .expect("enumerate settings directory after commit")
            .all(|entry| {
                !entry
                    .expect("read settings child")
                    .file_name()
                    .to_string_lossy()
                    .contains(".tmp.")
            }),
        "a successful commit must leave no candidate file"
    );

    drop(settings);
    let primary = match NativeSettings::open(app_config_directory.path())
        .expect("reopen the committed primary")
    {
        SettingsStartup::Ready(settings) => settings,
        _ => panic!("the replaced primary must be authoritative"),
    };
    assert_eq!(primary.snapshot().document_revision(), 19);
    drop(primary);

    std::fs::remove_file(
        app_config_directory
            .path()
            .join("application-settings.json"),
    )
    .expect("remove primary to exercise the committed backup");
    let backup = match NativeSettings::open(app_config_directory.path())
        .expect("open the committed backup")
    {
        SettingsStartup::RecoveryRequired(settings) => settings,
        _ => panic!("the backup must carry the same committed revision"),
    };
    assert_eq!(backup.snapshot().document_revision(), 19);
    assert_eq!(backup.snapshot().credential_cleanup_tombstone_count(), 0);
}

#[test]
fn stale_settings_revision_is_rejected_without_changing_or_freezing_the_owner() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut document = settings_document(vec![], vec![]);
    document["schemaVersion"] = json!(4);
    document["documentRevision"] = json!(18);
    document["connectionDeletionTombstones"] = json!([{"connectionId": "connection-deleted-1"}]);
    document["credentialCleanupTombstones"] = json!([{
        "connectionId": "connection-deleted-1",
        "vaultBindingId": "binding-static-7"
    }]);
    write_settings_document(app_config_directory.path(), &document);
    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open the committed cleanup obligation")
    {
        SettingsStartup::Ready(settings) => settings,
        _ => panic!("the valid V1 primary must be ready"),
    };

    let error = settings
        .apply(
            17,
            SettingsMutation::CompleteCredentialCleanup {
                connection_id: "connection-deleted-1".to_owned(),
                vault_binding_id: "binding-static-7".to_owned(),
            },
        )
        .expect_err("a stale caller must not overwrite the committed document");

    assert!(matches!(
        error,
        SettingsApplyError::StaleDocumentRevision {
            expected: 17,
            actual: 18
        }
    ));
    assert_eq!(settings.snapshot().document_revision(), 18);
    assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 1);

    let receipt = settings
        .apply(
            18,
            SettingsMutation::CompleteCredentialCleanup {
                connection_id: "connection-deleted-1".to_owned(),
                vault_binding_id: "binding-static-7".to_owned(),
            },
        )
        .expect("the exact current revision remains writable");
    assert_eq!(receipt.document_revision(), 19);
}

#[test]
fn no_op_settings_mutation_neither_writes_nor_advances_the_revision() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open an empty first-run registry")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("two absent mirrors must be first run"),
    };

    let receipt = settings
        .apply(
            0,
            SettingsMutation::CompleteCredentialCleanup {
                connection_id: "connection-absent".to_owned(),
                vault_binding_id: "binding-absent".to_owned(),
            },
        )
        .expect("completing an absent obligation is a no-op");

    assert!(!receipt.changed());
    assert_eq!(receipt.document_revision(), 0);
    assert_eq!(settings.snapshot().document_revision(), 0);
    drop(settings);

    assert!(matches!(
        NativeSettings::open(app_config_directory.path())
            .expect("a no-op must leave both settings mirrors absent"),
        SettingsStartup::FirstRun(_)
    ));
}

#[test]
fn invalid_settings_mutation_is_not_downgraded_to_a_no_op() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open an empty first-run registry")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("two absent mirrors must be first run"),
    };

    let error = settings
        .apply(
            0,
            SettingsMutation::CompleteCredentialCleanup {
                connection_id: String::new(),
                vault_binding_id: "binding-absent".to_owned(),
            },
        )
        .expect_err("an invalid durable identity must fail closed");

    assert!(matches!(error, SettingsApplyError::InvalidMutation));
    assert_eq!(settings.snapshot().document_revision(), 0);
    drop(settings);
    assert!(matches!(
        NativeSettings::open(app_config_directory.path())
            .expect("an invalid mutation must leave both mirrors absent"),
        SettingsStartup::FirstRun(_)
    ));
}

#[test]
fn exhausted_settings_revision_fails_without_rewriting_the_document() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut document = settings_document(vec![], vec![]);
    document["schemaVersion"] = json!(4);
    document["documentRevision"] = json!(u64::MAX);
    document["connectionDeletionTombstones"] = json!([{"connectionId": "connection-deleted-1"}]);
    document["credentialCleanupTombstones"] = json!([{
        "connectionId": "connection-deleted-1",
        "vaultBindingId": "binding-static-7"
    }]);
    write_settings_document(app_config_directory.path(), &document);
    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open the maximum-revision document")
    {
        SettingsStartup::Ready(settings) => settings,
        _ => panic!("the valid V1 primary must be ready"),
    };

    let error = settings
        .apply(
            u64::MAX,
            SettingsMutation::CompleteCredentialCleanup {
                connection_id: "connection-deleted-1".to_owned(),
                vault_binding_id: "binding-static-7".to_owned(),
            },
        )
        .expect_err("the monotonic revision must never wrap");

    assert!(matches!(
        error,
        SettingsApplyError::DocumentRevisionExhausted
    ));
    assert_eq!(settings.snapshot().document_revision(), u64::MAX);
    assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 1);
    drop(settings);

    let reopened = match NativeSettings::open(app_config_directory.path())
        .expect("reopen the unchanged maximum-revision primary")
    {
        SettingsStartup::Ready(settings) => settings,
        _ => panic!("revision exhaustion must not damage or replace the primary"),
    };
    assert_eq!(reopened.snapshot().document_revision(), u64::MAX);
    assert_eq!(reopened.snapshot().credential_cleanup_tombstone_count(), 1);
}

#[test]
fn typed_connection_create_and_presentation_update_preserve_revision_identity() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open an empty first-run registry")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("two absent mirrors must be first run"),
    };
    let connection = typed_connection(CredentialSource::Anonymous {});

    let created = settings
        .apply(
            0,
            SettingsMutation::CreateConnection {
                connection: connection.clone(),
            },
        )
        .expect("create one typed non-secret Connection");
    assert_eq!(created.document_revision(), 1);
    assert_eq!(settings.snapshot().connections(), &[connection]);

    let renamed = settings
        .apply(
            1,
            SettingsMutation::UpdateConnectionPresentation {
                connection_id: "connection.analytics".to_owned(),
                display_name: "Analytics production".to_owned(),
                presentation_order: 7,
            },
        )
        .expect("update presentation-only Connection fields");
    assert_eq!(renamed.document_revision(), 2);
    let projected = &settings.snapshot().connections()[0];
    assert_eq!(projected.display_name, "Analytics production");
    assert_eq!(projected.presentation_order, 7);
    assert_eq!(projected.connection_revision, "revision.analytics.1");

    let no_op = settings
        .apply(
            2,
            SettingsMutation::UpdateConnectionPresentation {
                connection_id: "connection.analytics".to_owned(),
                display_name: "Analytics production".to_owned(),
                presentation_order: 7,
            },
        )
        .expect("an identical presentation update is a no-op");
    assert!(!no_op.changed());
    assert_eq!(no_op.document_revision(), 2);
}

#[test]
fn typed_access_replacement_creates_a_new_revision_and_static_cleanup_obligation() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open an empty first-run registry")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("two absent mirrors must be first run"),
    };
    settings
        .apply(
            0,
            SettingsMutation::CreateConnection {
                connection: typed_connection(CredentialSource::VaultStatic {}),
            },
        )
        .expect("create a Keychain-backed Connection");

    let stale = settings
        .apply(
            1,
            SettingsMutation::ReplaceConnectionAccess {
                connection_id: "connection.analytics".to_owned(),
                expected_connection_revision: "revision.analytics.stale".to_owned(),
                connection_revision: "revision.analytics.2".to_owned(),
                endpoint: ConnectionEndpoint::AwsRegional {
                    region: "us-west-2".to_owned(),
                },
                addressing: Addressing::VirtualHostedStyle,
                transport: TransportSecurity::HttpsSystemTrust,
                credential_binding: CredentialBinding {
                    binding_id: "binding.analytics.2".to_owned(),
                    source: CredentialSource::Anonymous {},
                },
            },
        )
        .expect_err("an exact document revision cannot authorize a stale Connection Revision");
    assert!(matches!(stale, SettingsApplyError::InvalidMutation));
    assert_eq!(settings.snapshot().document_revision(), 1);

    let replaced = settings
        .apply(
            1,
            SettingsMutation::ReplaceConnectionAccess {
                connection_id: "connection.analytics".to_owned(),
                expected_connection_revision: "revision.analytics.1".to_owned(),
                connection_revision: "revision.analytics.2".to_owned(),
                endpoint: ConnectionEndpoint::AwsRegional {
                    region: "us-west-2".to_owned(),
                },
                addressing: Addressing::VirtualHostedStyle,
                transport: TransportSecurity::HttpsSystemTrust,
                credential_binding: CredentialBinding {
                    binding_id: "binding.analytics.2".to_owned(),
                    source: CredentialSource::Anonymous {},
                },
            },
        )
        .expect("replace access fields at the exact current Revision");
    assert_eq!(replaced.document_revision(), 2);
    let projected = &settings.snapshot().connections()[0];
    assert_eq!(projected.connection_revision, "revision.analytics.2");
    assert_eq!(
        projected.credential_binding.binding_id,
        "binding.analytics.2"
    );
    assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 1);
}

#[test]
fn typed_mounted_root_create_update_and_forget_are_independent_mutations() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open an empty first-run registry")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("two absent mirrors must be first run"),
    };
    settings
        .apply(
            0,
            SettingsMutation::CreateConnection {
                connection: typed_connection(CredentialSource::Anonymous {}),
            },
        )
        .expect("create the Mount's Connection");
    settings
        .apply(
            1,
            SettingsMutation::CreateMountedRoot {
                mounted_root: typed_mounted_root(),
            },
        )
        .expect("create one Mounted Root Specification");
    assert_eq!(settings.snapshot().mounted_roots(), &[typed_mounted_root()]);

    settings
        .apply(
            2,
            SettingsMutation::UpdateMountedRoot {
                mount_id: "mount.analytics.warehouse".to_owned(),
                display_name: "Warehouse archive".to_owned(),
                bucket: "warehouse-archive".to_owned(),
                prefix: "paimon/archive".to_owned(),
                region_binding: RegionBinding::Fixed {
                    region: "us-west-2".to_owned(),
                },
            },
        )
        .expect("update one stable Mount identity");
    let projected = &settings.snapshot().mounted_roots()[0];
    assert_eq!(projected.mount_id, "mount.analytics.warehouse");
    assert_eq!(projected.connection_id, "connection.analytics");
    assert_eq!(projected.bucket, "warehouse-archive");

    let forgotten = settings
        .apply(
            3,
            SettingsMutation::ForgetMountedRoot {
                mount_id: "mount.analytics.warehouse".to_owned(),
            },
        )
        .expect("forget discovery without deleting the Connection");
    assert_eq!(forgotten.document_revision(), 4);
    assert!(settings.snapshot().mounted_roots().is_empty());
    assert_eq!(settings.snapshot().connection_count(), 1);
}

#[test]
fn typed_connection_delete_removes_mounts_and_retains_cleanup_until_completion() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open an empty first-run registry")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("two absent mirrors must be first run"),
    };
    settings
        .apply(
            0,
            SettingsMutation::CreateConnection {
                connection: typed_connection(CredentialSource::VaultStatic {}),
            },
        )
        .expect("create a Keychain-backed Connection");
    settings
        .apply(
            1,
            SettingsMutation::CreateMountedRoot {
                mounted_root: typed_mounted_root(),
            },
        )
        .expect("create its Mounted Root Specification");

    settings
        .apply(
            2,
            SettingsMutation::DeleteConnection {
                connection_id: "connection.analytics".to_owned(),
                expected_connection_revision: "revision.analytics.1".to_owned(),
            },
        )
        .expect("durably delete the Connection before cleanup");
    assert!(settings.snapshot().connections().is_empty());
    assert!(settings.snapshot().mounted_roots().is_empty());
    assert_eq!(settings.snapshot().connection_deletion_tombstone_count(), 1);
    assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 1);

    let cleaned = settings
        .apply(
            3,
            SettingsMutation::CompleteCredentialCleanup {
                connection_id: "connection.analytics".to_owned(),
                vault_binding_id: "binding.analytics.1".to_owned(),
            },
        )
        .expect("complete the exact deferred Keychain cleanup");
    assert_eq!(cleaned.document_revision(), 4);
    assert_eq!(settings.snapshot().connection_deletion_tombstone_count(), 0);
    assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 0);
}

#[test]
fn non_static_connection_deletion_requires_explicit_tombstone_reconciliation() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open an empty first-run registry")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("two absent mirrors must be first run"),
    };
    settings
        .apply(
            0,
            SettingsMutation::CreateConnection {
                connection: typed_connection(CredentialSource::Anonymous {}),
            },
        )
        .expect("create an anonymous Connection");
    settings
        .apply(
            1,
            SettingsMutation::DeleteConnection {
                connection_id: "connection.analytics".to_owned(),
                expected_connection_revision: "revision.analytics.1".to_owned(),
            },
        )
        .expect("retain durable deletion state before reconciliation");
    assert_eq!(settings.snapshot().connection_deletion_tombstone_count(), 1);
    assert_eq!(settings.snapshot().credential_cleanup_tombstone_count(), 0);

    settings
        .apply(
            2,
            SettingsMutation::CompleteConnectionDeletion {
                connection_id: "connection.analytics".to_owned(),
            },
        )
        .expect("complete the non-static deletion tombstone");
    assert_eq!(settings.snapshot().connection_deletion_tombstone_count(), 0);
}

#[test]
fn invalid_typed_mutations_publish_neither_partial_memory_nor_partial_disk_state() {
    let app_config_directory = tempfile::tempdir().expect("create isolated app config directory");
    let mut settings = match NativeSettings::open(app_config_directory.path())
        .expect("open an empty first-run registry")
    {
        SettingsStartup::FirstRun(settings) => settings,
        _ => panic!("two absent mirrors must be first run"),
    };
    let mut invalid_connection = typed_connection(CredentialSource::Anonymous {});
    invalid_connection.display_name.clear();
    let error = settings
        .apply(
            0,
            SettingsMutation::CreateConnection {
                connection: invalid_connection,
            },
        )
        .expect_err("invalid typed input must fail before publication");
    assert!(matches!(error, SettingsApplyError::InvalidMutation));
    assert_eq!(settings.snapshot().document_revision(), 0);
    assert!(settings.snapshot().connections().is_empty());
    assert!(
        !app_config_directory
            .path()
            .join("application-settings.json")
            .exists()
    );

    settings
        .apply(
            0,
            SettingsMutation::CreateConnection {
                connection: typed_connection(CredentialSource::Anonymous {}),
            },
        )
        .expect("create one valid Connection after the rejected candidate");
    let mut dangling_mount = typed_mounted_root();
    dangling_mount.connection_id = "connection.missing".to_owned();
    let error = settings
        .apply(
            1,
            SettingsMutation::CreateMountedRoot {
                mounted_root: dangling_mount,
            },
        )
        .expect_err("a dangling Mount must fail as one atomic candidate");
    assert!(matches!(error, SettingsApplyError::InvalidMutation));
    assert_eq!(settings.snapshot().document_revision(), 1);
    assert!(settings.snapshot().mounted_roots().is_empty());
    drop(settings);

    let reopened = match NativeSettings::open(app_config_directory.path())
        .expect("reopen the last valid committed document")
    {
        SettingsStartup::Ready(settings) => settings,
        _ => panic!("the rejected candidate must not damage the committed primary"),
    };
    assert_eq!(reopened.snapshot().document_revision(), 1);
    assert_eq!(reopened.snapshot().connection_count(), 1);
    assert_eq!(reopened.snapshot().mounted_root_count(), 0);
}
