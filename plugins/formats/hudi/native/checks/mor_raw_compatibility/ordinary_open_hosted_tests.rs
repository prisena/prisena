//! REGISTERED / UNRUN: child of the EXISTING real Worker
//! host_query_tests::hudi_host_tests module. Do not compile under the native
//! crate or substitute synthetic sources/Jobs for those original Host helpers.
use super::*;
use prisena_plugin_hudi::CowCaptureStage;
use std::sync::{Arc, Mutex};

fn actual_observed_factory() -> (HostedPlugin, Arc<Mutex<Vec<CowCaptureStage>>>) {
    let stages = Arc::new(Mutex::new(Vec::new()));
    let factory_stages = Arc::clone(&stages);
    let hosted = HostedPlugin::start_with_adapter("hudi", move |_| {
        let output = Arc::clone(&factory_stages);
        prisena_plugin_hudi::create_with_capture_observer(
            Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
            Arc::new(move |stage| output.lock().unwrap().push(stage)),
        )
    });
    (hosted, stages)
}
fn no_candidate_discovery(stages: &Arc<Mutex<Vec<CowCaptureStage>>>) {
    assert!(stages.lock().unwrap().iter().all(|stage| !matches!(
        stage,
        CowCaptureStage::DiscoveryComplete | CowCaptureStage::BeforeSelected(_)
    )));
}
fn metadata_only_result(open: &OpenDocumentResultV1) {
    no_timeline_row_authority(open);
    hudi_preview_links(open, false);
    assert!(
        !open
            .overview
            .source_revision
            .starts_with("hudi-mor-candidate-sha256:")
    );
    assert!(
        !open
            .overview
            .warnings
            .iter()
            .any(|w| w.contains("Frozen MOR candidate"))
    );
}

#[test]
fn actual_ordinary_open_v8_v9_layout2_mor_preserves_raw_active_metadata_without_candidate() {
    let (hosted, stages) = actual_observed_factory();
    for version in [8, 9] {
        let source = Source::new();
        let mut properties = SOURCE.to_vec();
        properties.extend_from_slice(format!("hoodie.table.version={version}\nhoodie.timeline.layout.version=2\nhoodie.table.type=MERGE_ON_READ\n").as_bytes());
        std::fs::write(source.properties(), &properties).unwrap();
        let directory = source.root.join(".hoodie/timeline");
        std::fs::create_dir_all(&directory).unwrap();
        // Raw metadata need not be valid JSON or a finite candidate profile.
        let payload = b"original opaque active payload\0not snapshot JSON";
        std::fs::write(directory.join("1_2.deltacommit"), payload).unwrap();
        std::fs::write(directory.join("1.deltacommit.requested"), []).unwrap();
        let archive = source.root.join(".hoodie/archived");
        std::fs::create_dir(&archive).unwrap();
        std::fs::write(
            archive.join("raw-history-is-outside-this-scope"),
            b"history",
        )
        .unwrap();
        let (session, captured) = open(&hosted, &source, &format!("raw-mor-v{version}"));
        metadata_only_result(&captured);
        assert!(
            captured
                .overview
                .source_revision
                .starts_with("hudi-metadata-sha256:")
        );
        assert_eq!(
            fact(page(&captured, "overview"), "Evidence scope"),
            &Value::text("Active metadata only")
        );
        assert_eq!(raw_bytes(&captured), properties);
        let rows = timeline_rows(&captured);
        let ordinal = rows
            .iter()
            .position(|r| r[0] == Value::text("1_2.deltacommit"))
            .unwrap();
        assert_eq!(timeline_payload(&captured, ordinal), payload);
        no_candidate_discovery(&stages);
        // The real binder's old metadata-only error distinguishes None from a
        // MOR Some, which would enter the separate full MOR planning path.
        metadata_row_operations_refuse(&hosted, &session);
        release(&hosted, &session);
    }
}

#[test]
fn actual_ordinary_open_mor_missing_or_unsupported_version_layout_keeps_properties_only() {
    let (hosted, stages) = actual_observed_factory();
    for (id, version, layout) in [
        ("missing-version", None, Some("2")),
        ("unsupported-version", Some("7"), Some("2")),
        ("missing-layout", Some("6"), None),
        ("unsupported-layout", Some("6"), Some("3")),
    ] {
        let source = Source::new();
        let mut properties =
            b"hoodie.table.name=raw_compat\nhoodie.table.type=MERGE_ON_READ\n".to_vec();
        if let Some(version) = version {
            properties.extend_from_slice(format!("hoodie.table.version={version}\n").as_bytes());
        }
        if let Some(layout) = layout {
            properties
                .extend_from_slice(format!("hoodie.timeline.layout.version={layout}\n").as_bytes());
        }
        std::fs::write(source.properties(), &properties).unwrap();
        std::fs::create_dir_all(source.root.join(".hoodie/timeline")).unwrap();
        std::fs::write(
            source.root.join(".hoodie/timeline/1_2.deltacommit"),
            b"unread raw declaration",
        )
        .unwrap();
        let (session, captured) = open(&hosted, &source, id);
        metadata_only_result(&captured);
        assert!(
            captured
                .overview
                .source_revision
                .starts_with("hudi-properties-sha256:")
        );
        assert_eq!(
            fact(page(&captured, "overview"), "Evidence scope"),
            &Value::text("Properties only")
        );
        assert_eq!(raw_bytes(&captured), properties);
        assert!(
            !captured
                .document
                .pages
                .iter()
                .any(|p| p.id.starts_with("timeline-"))
        );
        no_candidate_discovery(&stages);
        metadata_row_operations_refuse(&hosted, &session);
        release(&hosted, &session);
    }
}
