//! Submitted Open Jobs and retained projections over real official-writer metadata.
use super::*;
use prisena_model::document::{Block, DocumentPageResultV1, OpenDocumentResultV1, Page, Value};
use serde_json::json;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);

struct Source(PathBuf);
impl Source {
    fn new(profile: &str) -> Self {
        Self::from_corpus("paimon-standard-v1", profile)
    }
    fn from_corpus(corpus: &str, profile: &str) -> Self {
        let root = std::env::temp_dir().join(format!(
            "prisena-paimon-host-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        fn copy(from: &Path, to: &Path) {
            for entry in std::fs::read_dir(from).unwrap() {
                let entry = entry.unwrap();
                let target = to.join(entry.file_name());
                if entry.file_type().unwrap().is_dir() {
                    std::fs::create_dir(&target).unwrap();
                    copy(&entry.path(), &target);
                } else {
                    assert!(entry.file_type().unwrap().is_file());
                    std::fs::copy(entry.path(), target).unwrap();
                }
            }
        }
        copy(&fixture(&format!("{corpus}/{profile}")), &root);
        Self(root.canonicalize().unwrap())
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn open(
    hosted: &HostedPlugin,
    source: &Source,
    request_id: &str,
) -> Result<(String, OpenDocumentResultV1), Box<JobSnapshot>> {
    hosted
        .workbench
        .accept_local_source(
            "paimon.open.v1",
            request_id,
            LocalSourceSelection::TableRoot(&source.0),
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "paimon.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: request_id.into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let terminal = hosted.wait_terminal(&job);
    if state(&terminal) != JobState::Succeeded {
        return Err(Box::new(terminal));
    }
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let open: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
    open.validate().unwrap();
    let receipt = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap();
    Ok((receipt.attachment.unwrap().session_handle, open))
}
fn projected(hosted: &HostedPlugin, session: &str, request: serde_json::Value) -> Page {
    let result: DocumentPageResultV1 = serde_json::from_value(hosted.project(
        "paimon.page.v1",
        session,
        &serde_json::to_vec(&request).unwrap(),
    ))
    .unwrap();
    result.validate().unwrap();
    result.page
}
fn value<'a>(page: &'a Page, label: &str) -> &'a Value {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues { rows, .. } => rows
                .iter()
                .find(|row| row.label == label)
                .map(|row| &row.value),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {label}"))
}

#[test]
fn paimon_real_jobs_capture_metadata_and_advertise_qualified_append_queries() {
    for (profile, snapshot, active) in [("append", 2, 2), ("pk_mor", 4, 4), ("pk_dv", 8, 3)] {
        let source = Source::new(profile);
        let hosted = HostedPlugin::start("paimon");
        let (session, open) = open(&hosted, &source, profile).unwrap();
        assert_eq!(open.overview.file_size, None);
        assert_eq!(open.overview.modified_at, None);
        assert!(open.overview.query_tables.is_empty());
        if profile == "append" {
            assert_eq!(open.overview.query_columns, ["id", "value"]);
        } else {
            assert!(open.overview.query_columns.is_empty());
        }
        assert!(hosted.describes_function("paimon.query"));
        assert!(!hosted.describes_function("paimon.preview"));
        assert!(hosted.live_reads.is_empty());
        let overview = projected(&hosted, &session, json!({}));
        assert_eq!(
            value(&overview, "Selected Snapshot"),
            &Value::text(snapshot.to_string())
        );
        assert_eq!(
            value(&overview, "Active file identities"),
            &Value::count(active)
        );
        assert!(matches!(
            value(&overview, "Logical table rows"),
            Value::Absent { .. }
        ));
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
    assert_eq!(value(&overview, "Selected Snapshot"), &Value::text("2"));
    assert_eq!(value(&overview, "Selected Schema"), &Value::text("0"));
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
#[ignore = "needs a built paimon-development Worker; exercises real confined process supervision"]
fn paimon_spawned_confined_metadata_navigation_retention_refusal_and_recovery() {
    let _serialized = super::spawned_worker::one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn("paimon");
    assert!(hosted.live_reads.is_empty());
    assert!(hosted.describes_function("paimon.query"));
    assert!(!hosted.describes_function("paimon.preview"));
    for (profile, active) in [("append", 2), ("pk_mor", 4), ("pk_dv", 3)] {
        let source = Source::new(profile);
        let (session, _) = open(&hosted, &source, profile).unwrap();
        let overview = projected(&hosted, &session, json!({}));
        assert_eq!(
            value(&overview, "Active file identities"),
            &Value::count(active)
        );
        for section in ["schema", "snapshot", "manifests", "files", "index", "raw"] {
            projected(&hosted, &session, json!({"section":section}));
        }
        let before = projected(&hosted, &session, json!({"section":"files"}));
        std::fs::remove_dir_all(source.0.join("manifest")).unwrap();
        assert_eq!(
            projected(&hosted, &session, json!({"section":"files"})),
            before
        );
        assert!(
            hosted
                .workbench
                .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
                .unwrap()
        );
        assert!(
            hosted
                .workbench
                .project_retained(
                    "paimon.page.v1",
                    &session,
                    PrivateFormatPayload::new(b"{}".to_vec()).unwrap()
                )
                .is_err()
        );
    }
    let damaged = Source::new("append");
    std::fs::write(damaged.0.join("snapshot/snapshot-999"), b"{").unwrap();
    let failed = open(&hosted, &damaged, "damaged").unwrap_err();
    assert_eq!(
        failure_code(&failed).as_deref(),
        Some("paimonInvalidMetadata")
    );
    assert!(failed.result.is_none());
    let recovered = Source::new("append");
    let (session, _) = open(&hosted, &recovered, "recovered").unwrap();
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
}

#[test]
fn paimon_empty_without_snapshot_is_a_separate_recipe_and_selected_symlinks_refuse() {
    let empty = Source::new("append");
    std::fs::remove_dir_all(empty.0.join("snapshot")).unwrap();
    std::fs::remove_dir_all(empty.0.join("manifest")).unwrap();
    let hosted = HostedPlugin::start("paimon");
    let (session, _) = open(&hosted, &empty, "empty").unwrap();
    let overview = projected(&hosted, &session, json!({}));
    assert!(matches!(
        value(&overview, "Selected Snapshot"),
        Value::Absent { .. }
    ));
    assert_eq!(value(&overview, "Active file identities"), &Value::count(0));

    let linked = Source::new("append");
    let selected = linked.0.join("schema/schema-0");
    let outside = linked.0.join("outside-schema");
    std::fs::rename(&selected, &outside).unwrap();
    std::os::unix::fs::symlink(&outside, &selected).unwrap();
    let failed = open(&hosted, &linked, "linked").unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert!(failed.result.is_none());
}

#[cfg(feature = "query")]
#[path = "paimon_query_tests.rs"]
mod query_tests;
