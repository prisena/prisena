//! Submitted Paimon Open Jobs and retained projections using real metadata.
use std::sync::Arc;
use std::sync::atomic::Ordering;

use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_model::document::Value;
use prisena_plugin_harness::state;
use serde_json::json;

use crate::host_query_tests::plugin_test_support::{HostedPlugin, failure_code};

use super::fixtures::{
    Source, assert_paimon_preview_functions, figure, open, projected, row, value,
};

#[test]
fn paimon_real_jobs_capture_metadata_and_advertise_finite_append_queries() {
    for (profile, snapshot, active) in [("append", 2, 2), ("pk_mor", 4, 4), ("pk_dv", 8, 3)] {
        let source = Source::new(profile);
        let hosted = HostedPlugin::start("paimon");
        let (session, open) = open(&hosted, &source, profile).unwrap();
        assert_eq!(open.overview.file_size, None);
        assert_eq!(open.overview.modified_at, None);
        assert_eq!(
            open.overview
                .query_tables
                .iter()
                .map(|table| table.name.as_str())
                .collect::<Vec<_>>(),
            ["snapshots", "schemas", "manifests", "files"]
        );
        assert_eq!(open.overview.query_columns, ["id", "value"]);
        assert_paimon_preview_functions(&hosted);
        let overview = projected(&hosted, &session, json!({}));
        assert_eq!(figure(&overview, "Snapshot"), snapshot.to_string());
        assert_eq!(figure(&overview, "Data files"), active.to_string());
        assert_eq!(figure(&overview, "Schema fields"), "2");
        for section in ["schema", "snapshot", "manifests", "files", "index", "raw"] {
            projected(&hosted, &session, json!({"section":section}));
        }
    }
}

#[test]
fn paimon_fixed_snapshot_ignores_stale_hints_and_unreferenced_new_schemas() {
    let source = Source::new("append");
    let hosted = HostedPlugin::start("paimon");
    let (_, first) = open(&hosted, &source, "first").unwrap();
    std::fs::write(source.0.join("snapshot/LATEST"), b"1").unwrap();
    let mut schema: serde_json::Value =
        serde_json::from_slice(&std::fs::read(source.0.join("schema/schema-0")).unwrap()).unwrap();
    schema["id"] = json!(9);
    std::fs::write(
        source.0.join("schema/schema-9"),
        serde_json::to_vec(&schema).unwrap(),
    )
    .unwrap();
    let (session, second) = open(&hosted, &source, "second").unwrap();
    assert_eq!(
        first.overview.source_revision,
        second.overview.source_revision
    );
    let overview = projected(&hosted, &session, json!({}));
    assert_eq!(figure(&overview, "Snapshot"), "2");
    assert_eq!(
        row(&overview, "Schema fields").detail.as_deref(),
        Some("Schema 0")
    );
}

#[test]
fn paimon_retained_pages_need_no_source_and_malformed_selected_latest_never_falls_back() {
    let source = Source::new("append");
    let hosted = HostedPlugin::start("paimon");
    let (session, _) = open(&hosted, &source, "captured").unwrap();
    let before = projected(&hosted, &session, json!({"section":"files"}));
    std::fs::remove_dir_all(source.0.join("manifest")).unwrap();
    assert_eq!(
        projected(&hosted, &session, json!({"section":"files"})),
        before
    );
    std::fs::write(source.0.join("snapshot/snapshot-999"), b"{").unwrap();
    let failed = open(&hosted, &source, "malformed").unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert!(failed.result.is_none());
    assert_eq!(
        failure_code(&failed).as_deref(),
        Some("paimonInvalidMetadata")
    );
}

#[test]
fn paimon_required_member_change_after_covered_preparation_refuses_publication() {
    let source = Source::new("append");
    let path = source.0.join("snapshot/snapshot-2");
    let fired = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let observer_fired = fired.clone();
    let hosted = HostedPlugin::start_with_adapter("paimon", |_| {
        prisena_plugin_paimon::create_with_final_fence_observer(
            Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
            Arc::new(move || {
                assert!(!observer_fired.swap(true, Ordering::SeqCst));
                std::fs::write(&path, b"changed after preparation").unwrap();
            }),
        )
    });
    let failed = open(&hosted, &source, "final-fence").unwrap_err();
    assert!(fired.load(Ordering::SeqCst));
    assert_eq!(state(&failed), JobState::Failed);
    assert_eq!(failure_code(&failed).as_deref(), Some("sourceChanged"));
    assert!(failed.result.is_none());
}

#[test]
fn paimon_empty_without_snapshot_is_a_separate_recipe_and_selected_symlinks_refuse() {
    let empty = Source::new("append");
    std::fs::remove_dir_all(empty.0.join("snapshot")).unwrap();
    std::fs::remove_dir_all(empty.0.join("manifest")).unwrap();
    let hosted = HostedPlugin::start("paimon");
    let (session, _) = open(&hosted, &empty, "empty").unwrap();
    let overview = projected(&hosted, &session, json!({}));
    assert!(matches!(value(&overview, "Snapshot"), Value::Absent { .. }));
    assert_eq!(figure(&overview, "Data files"), "0");

    let linked = Source::new("append");
    let selected = linked.0.join("schema/schema-0");
    let outside = linked.0.join("outside-schema");
    std::fs::rename(&selected, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &selected).unwrap();
    let failed = open(&hosted, &linked, "linked").unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert!(failed.result.is_none());
}
