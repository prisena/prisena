//! Migration contract against a document with the shape a shipped build wrote.
//!
//! The fixture is a scrubbed copy of a real V1 `application-settings.json`
//! produced by the released Connections slice: same field set, same nested
//! endpoint and credential-source shapes, same tombstone arrays, with
//! identifying endpoint, bucket and display values replaced. Synthetic
//! fixtures cannot prove a migration reads what earlier builds actually wrote.

use prisena_core::application_preferences::{AppearanceMode, SettingsDomain};
use prisena_core::application_settings::{
    NativeSettings, SettingsMutation, SettingsSnapshot, SettingsStartup,
};
use std::path::Path;

const REAL_V1_DOCUMENT: &str = include_str!("fixtures/real-v1-settings.json");
const PRIMARY: &str = "application-settings.json";
const BACKUP: &str = "application-settings.backup.json";

fn commit_v1_document(directory: &Path) {
    std::fs::write(directory.join(PRIMARY), REAL_V1_DOCUMENT).expect("commit the V1 primary");
    std::fs::write(directory.join(BACKUP), REAL_V1_DOCUMENT).expect("commit the V1 backup");
}

fn open_ready(directory: &Path) -> NativeSettings {
    match NativeSettings::open(directory).expect("open the settings directory") {
        SettingsStartup::Ready(settings) => settings,
        other => panic!("a shipped V1 document must be readable, got {other:?}"),
    }
}

fn describe(snapshot: &SettingsSnapshot) -> (usize, usize, u64) {
    (
        snapshot.connections().len(),
        snapshot.mounted_roots().len(),
        snapshot.document_revision(),
    )
}

#[test]
fn plugin_defaults_survive_restart_and_optimistic_conflicts_without_rewriting_connections() {
    let directory = tempfile::tempdir().unwrap();
    let mut original: serde_json::Value = serde_json::from_str(REAL_V1_DOCUMENT).unwrap();
    original["schemaVersion"] = 3.into();
    std::fs::write(
        directory.path().join(PRIMARY),
        serde_json::to_vec(&original).unwrap(),
    )
    .unwrap();
    let mut settings = open_ready(directory.path());
    let before_connections = settings.snapshot().connections().to_vec();
    let before_mounts = settings.snapshot().mounted_roots().to_vec();
    assert_eq!(
        settings.snapshot().plugin_defaults().effective_parquet(),
        "parquet"
    );
    settings
        .apply(
            16,
            SettingsMutation::SetParquetPlugin {
                plugin_id: Some("parquet-basic".into()),
            },
        )
        .unwrap();
    assert!(
        settings
            .apply(16, SettingsMutation::SetParquetPlugin { plugin_id: None })
            .is_err()
    );
    let committed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.path().join(PRIMARY)).unwrap()).unwrap();
    assert_eq!(committed["schemaVersion"], 5);
    assert_eq!(committed["pluginDefaults"]["parquet"], "parquet-basic");
    assert_eq!(
        committed["connections"],
        serde_json::to_value(&before_connections).unwrap()
    );
    assert_eq!(
        committed["mountedRoots"],
        serde_json::to_value(&before_mounts).unwrap()
    );
    drop(settings);
    let mut settings = open_ready(directory.path());
    assert_eq!(
        settings.snapshot().plugin_defaults().effective_parquet(),
        "parquet-basic"
    );
    assert!(
        settings
            .apply(
                17,
                SettingsMutation::SetParquetPlugin {
                    plugin_id: Some("../unsafe".into())
                }
            )
            .is_err()
    );
    assert_eq!(settings.snapshot().document_revision(), 17);
    settings
        .apply(17, SettingsMutation::SetParquetPlugin { plugin_id: None })
        .unwrap();
    assert_eq!(
        settings.snapshot().plugin_defaults().effective_parquet(),
        "parquet"
    );
}

#[test]
fn a_legacy_v4_default_missing_from_a_later_build_is_preserved_for_explicit_repair() {
    let directory = tempfile::tempdir().unwrap();
    let mut document: serde_json::Value = serde_json::from_str(REAL_V1_DOCUMENT).unwrap();
    document["schemaVersion"] = 4.into();
    document["pluginDefaults"] = serde_json::json!({"parquet":"retired-parquet-plugin"});
    std::fs::write(
        directory.path().join(PRIMARY),
        serde_json::to_vec(&document).unwrap(),
    )
    .unwrap();
    let settings = open_ready(directory.path());
    assert_eq!(
        settings.snapshot().plugin_defaults().effective_parquet(),
        "retired-parquet-plugin"
    );
    assert_eq!(
        settings
            .snapshot()
            .application_settings_view()
            .plugin_defaults
            .parquet
            .value,
        "retired-parquet-plugin"
    );
}

#[test]
fn a_vault_v4_document_migrates_to_v5_without_rekeying_or_losing_connections() {
    let directory = tempfile::tempdir().unwrap();
    commit_v1_document(directory.path());
    let mut settings = open_ready(directory.path());
    settings
        .apply(
            16,
            SettingsMutation::SetAppearanceMode {
                mode: Some(AppearanceMode::Dark),
            },
        )
        .unwrap();
    let before_connections = settings.snapshot().connections().to_vec();
    let before_mounts = settings.snapshot().mounted_roots().to_vec();
    drop(settings);

    // The merged vault release wrote V4 with the same safe Connection shape.
    let mut prior: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.path().join(PRIMARY)).unwrap()).unwrap();
    prior["schemaVersion"] = 4.into();
    std::fs::write(
        directory.path().join(PRIMARY),
        serde_json::to_vec(&prior).unwrap(),
    )
    .unwrap();

    let mut settings = open_ready(directory.path());
    assert_eq!(
        settings.snapshot().connections(),
        before_connections.as_slice()
    );
    assert_eq!(
        settings.snapshot().mounted_roots(),
        before_mounts.as_slice()
    );
    assert_eq!(
        settings.snapshot().plugin_defaults().effective_parquet(),
        "parquet"
    );
    settings
        .apply(
            17,
            SettingsMutation::SetParquetPlugin {
                plugin_id: Some("parquet-basic".into()),
            },
        )
        .unwrap();
    let committed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.path().join(PRIMARY)).unwrap()).unwrap();
    assert_eq!(committed["schemaVersion"], 5);
    assert_eq!(
        committed["connections"],
        serde_json::to_value(&before_connections).unwrap()
    );
    assert_eq!(
        committed["mountedRoots"],
        serde_json::to_value(&before_mounts).unwrap()
    );
    assert_eq!(committed["pluginDefaults"]["parquet"], "parquet-basic");
}

#[test]
fn a_shipped_v1_document_migrates_without_losing_any_record() {
    let directory = tempfile::tempdir().expect("create isolated app config directory");
    commit_v1_document(directory.path());

    let settings = open_ready(directory.path());
    let snapshot = settings.snapshot();
    let (connections, mounts, revision) = describe(snapshot);

    assert_eq!(connections, 1, "the migrated document keeps its Connection");
    assert_eq!(mounts, 1, "the migrated document keeps its Mounted Root");
    assert_eq!(revision, 16, "migration preserves the document revision");
    assert!(snapshot.appearance().is_default());
    assert!(snapshot.query_engine().is_default());
    assert!(snapshot.open_budget().is_default());
    assert!(snapshot.worker_jobs().is_default());

    let original: serde_json::Value =
        serde_json::from_str(REAL_V1_DOCUMENT).expect("the fixture parses");
    let committed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.path().join(PRIMARY)).expect("read"))
            .expect("the primary parses");
    assert_eq!(
        committed, original,
        "reading alone must not rewrite a committed mirror"
    );
}

#[test]
fn the_first_preference_commit_writes_v5_and_preserves_the_connection() {
    let directory = tempfile::tempdir().expect("create isolated app config directory");
    commit_v1_document(directory.path());
    let mut settings = open_ready(directory.path());

    let before = settings.snapshot().connections().to_vec();
    let receipt = settings
        .apply(
            16,
            SettingsMutation::SetAppearanceMode {
                mode: Some(AppearanceMode::Dark),
            },
        )
        .expect("commit one appearance change onto a migrated document");
    assert_eq!(receipt.document_revision(), 17);

    let committed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.path().join(PRIMARY)).expect("read"))
            .expect("the primary parses");
    assert_eq!(committed["schemaVersion"], 5);
    assert_eq!(committed["documentRevision"], 17);
    assert_eq!(committed["appearance"]["mode"], "dark");
    assert_eq!(
        committed["connections"],
        serde_json::to_value(&before).unwrap(),
        "commit preserves the migrated binding"
    );
    let mut expected = serde_json::from_str::<serde_json::Value>(REAL_V1_DOCUMENT)
        .expect("fixture parses")["connections"]
        .clone();
    assert_ne!(
        committed["connections"][0]["credentialBinding"]["bindingId"],
        expected[0]["credentialBinding"]["bindingId"]
    );
    assert_eq!(
        committed["connections"][0]["credentialBinding"]["source"]["kind"],
        "vaultStatic"
    );
    expected[0]["credentialBinding"] = committed["connections"][0]["credentialBinding"].clone();
    assert_eq!(
        committed["connections"], expected,
        "all non-credential Connection fields survive"
    );
    assert!(
        committed.get("queryEngine").is_none() && committed.get("openBudget").is_none(),
        "untouched domains must not materialize as empty sections"
    );
    assert_eq!(settings.snapshot().connections(), before.as_slice());
}

#[test]
fn a_migrated_document_reopens_as_v5_with_its_preferences_intact() {
    let directory = tempfile::tempdir().expect("create isolated app config directory");
    commit_v1_document(directory.path());
    let mut settings = open_ready(directory.path());
    settings
        .apply(
            16,
            SettingsMutation::SetAppearanceMode {
                mode: Some(AppearanceMode::Light),
            },
        )
        .expect("commit an appearance change");
    drop(settings);

    let reopened = open_ready(directory.path());
    let snapshot = reopened.snapshot();
    assert_eq!(describe(snapshot), (1, 1, 17));
    assert_eq!(
        snapshot.appearance().effective().mode,
        AppearanceMode::Light
    );
}

#[test]
fn resetting_appearance_returns_the_document_to_a_v5_shape_without_the_section() {
    let directory = tempfile::tempdir().expect("create isolated app config directory");
    commit_v1_document(directory.path());
    let mut settings = open_ready(directory.path());
    let receipt = settings
        .apply(
            16,
            SettingsMutation::SetAppearanceMode {
                mode: Some(AppearanceMode::Dark),
            },
        )
        .expect("commit an appearance change");

    settings
        .apply(
            receipt.document_revision(),
            SettingsMutation::ResetSettingsDomain {
                domain: SettingsDomain::Appearance,
            },
        )
        .expect("reset the appearance domain");

    let committed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(directory.path().join(PRIMARY)).expect("read"))
            .expect("the primary parses");
    assert_eq!(committed["schemaVersion"], 5);
    assert!(committed.get("appearance").is_none());
    assert_eq!(committed["connections"].as_array().map(Vec::len), Some(1));
}
