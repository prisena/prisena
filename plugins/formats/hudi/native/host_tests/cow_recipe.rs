//! Actual generated adapter/Host/runtime membership and publication tests.
//! Open retains the recipe and lazy row operation; it does not decode rows.
//! Physical Preview/Query correctness is qualified by separate row gates.
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use prisena_core::LocalSourceSelection;
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_model::document::{Block, OpenDocumentResultV1, Value};
use prisena_plugin_harness::state;
use prisena_plugin_hudi::CowCaptureStage;

use crate::host_query_tests::plugin_test_support::HostedPlugin;

use super::fixtures::{
    Source, descriptors, fact, failed, hudi_preview_links, hudi_query_hints, open, page, raw_bytes,
    release, released, submit, timeline_payload,
};

const P:&[u8]=b"hoodie.table.version=6\nhoodie.timeline.layout.version=1\nhoodie.table.type=COPY_ON_WRITE\nhoodie.archivelog.folder=archived\n";
const C1:&[u8]=br#"{"operationType":"UPSERT","compacted":false,"partitionToWriteStats":{"p":[{"fileId":"f","path":"p/f_t_1.parquet","prevCommit":"null","fileSizeInBytes":4}]}}"#;
const C2:&[u8]=br#"{"operationType":"UPSERT","compacted":false,"partitionToWriteStats":{"p":[{"fileId":"f","path":"p/f_t_2.parquet","prevCommit":"1","fileSizeInBytes":4}]}}"#;
fn source(archive: bool) -> Source {
    let s = Source::new();
    std::fs::write(s.properties(), P).unwrap();
    std::fs::create_dir_all(s.root.join("p")).unwrap();
    std::fs::write(s.root.join("p/f_t_1.parquet"), b"base").unwrap();
    std::fs::write(s.root.join(".hoodie/1.commit"), C1).unwrap();
    if archive {
        std::fs::create_dir(s.root.join(".hoodie/archived")).unwrap();
    }
    s
}
fn observed(observer: impl Fn(CowCaptureStage) + Send + Sync + 'static) -> HostedPlugin {
    HostedPlugin::start_with_adapter("hudi", move |_| {
        prisena_plugin_hudi::create_with_capture_observer(
            Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
            Arc::new(observer),
        )
    })
}
fn recipe(open: &OpenDocumentResultV1, instant: &str, path: &str) {
    assert!(
        open.overview
            .source_revision
            .starts_with("hudi-cow-recipe-sha256:")
    );
    assert_eq!(
        fact(page(open, "cow-recipe"), "Completed requested instant"),
        &Value::text(instant)
    );
    assert_eq!(
        fact(page(open, "cow-recipe"), "Selected held base members"),
        &Value::count(1)
    );
    let rows = page(open, "cow-recipe")
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        rows[0][..3],
        [Value::text(path), Value::bytes(4), Value::text(instant)]
    );
    // The held base file opens its Parquet footer under this Open's Revision.
    assert!(matches!(
        &rows[0][3],
        Value::Link {
            label,
            target: prisena_model::document::LinkTarget::DeferredPage { page },
            ..
        } if label == "Parquet footer"
            && page.load.function_id == "hudi.physical"
            && page.load.request["revision"] == open.overview.source_revision
    ));
    hudi_query_hints(open, true);
    hudi_preview_links(open, true);
    assert!(matches!(
        fact(page(open, "overview"), "Snapshot"),
        Value::Absent { .. }
    ));
    assert_eq!(
        open.overview.warnings,
        [
            "Frozen at the captured instant; later commits need a new Open.",
            "Preview and Query check the schema and data files when they read, and refuse what they do not support.",
        ]
    );
}
#[test]
fn actual_factory_missing_or_wrong_kind_archive_keeps_raw_without_a_poisoned_attempt() {
    let s = source(false);
    let h = HostedPlugin::start("hudi");
    for wrong in [false, true] {
        if wrong {
            std::fs::write(s.root.join(".hoodie/archived"), b"not a directory").unwrap();
        }
        let (id, captured) = open(
            &h,
            &s,
            if wrong {
                "archive-file"
            } else {
                "archive-absent"
            },
        );
        assert!(
            captured
                .overview
                .source_revision
                .starts_with("hudi-metadata-sha256:")
        );
        // The Rows card says why the recipe offers no rows (D19).
        assert!(matches!(
            fact(page(&captured, "overview"), "Preview and Query"),
            Value::Absent { .. }
        ));
        assert!(!captured.document.pages.iter().any(|p| p.id == "cow-recipe"));
        hudi_preview_links(&captured, false);
        assert!(captured.overview.query_tables.is_empty());
        release(&h, &id);
    }
}
#[test]
fn actual_factory_binds_selected_fd_releases_it_and_reports_real_recipe() {
    let s = source(true);
    let inode = std::fs::metadata(s.root.join("p/f_t_1.parquet")).unwrap();
    let baseline = descriptors(inode.dev(), inode.ino());
    let h = HostedPlugin::start("hudi");
    let (id, captured) = open(&h, &s, "cow-held");
    recipe(&captured, "1", "p/f_t_1.parquet");
    assert!(descriptors(inode.dev(), inode.ino()) > baseline);
    release(&h, &id);
    released(inode.dev(), inode.ino(), baseline);
    recipe(&captured, "1", "p/f_t_1.parquet");
}
#[test]
fn actual_factory_unsupported_action_and_missing_current_stay_labelled_raw_not_empty_recipe() {
    let s = source(true);
    let h = HostedPlugin::start("hudi");
    std::fs::write(s.root.join(".hoodie/2.rollback"), b"{}").unwrap();
    let (id, captured) = open(&h, &s, "cow-unsupported");
    assert!(
        matches!(fact(page(&captured,"overview"),"Preview and Query"),Value::Absent{reason,..}if reason.contains("rollback"))
    );
    release(&h, &id);
    std::fs::remove_file(s.root.join(".hoodie/2.rollback")).unwrap();
    std::fs::remove_file(s.root.join("p/f_t_1.parquet")).unwrap();
    let (id, captured) = open(&h, &s, "cow-missing-current");
    assert!(!captured.document.pages.iter().any(|p| p.id == "cow-recipe"));
    hudi_preview_links(&captured, false);
    assert!(captured.overview.query_tables.is_empty());
    release(&h, &id);
}
#[test]
fn actual_factory_real_archive_directory_io_failure_is_hard_and_recovers() {
    let s = source(true);
    let archive = s.root.join(".hoodie/archived");
    std::fs::set_permissions(&archive, std::fs::Permissions::from_mode(0o0)).unwrap();
    let h = HostedPlugin::start("hudi");
    let job = submit(
        &h,
        LocalSourceSelection::TableRoot(&s.root),
        "archive-io-failure",
        b"{}",
    );
    failed(&h, &job, "sourceUnavailable");
    std::fs::set_permissions(&archive, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (id, captured) = open(&h, &s, "archive-io-recovery");
    recipe(&captured, "1", "p/f_t_1.parquet");
    release(&h, &id);
}
#[test]
fn actual_factory_missing_selected_after_discovery_is_hard_not_semantic_fallback() {
    let s = source(true);
    let path = s.root.join("p/f_t_1.parquet");
    let once = AtomicBool::new(true);
    let h = observed(move |stage| {
        if stage == CowCaptureStage::BeforeSelected(0) && once.swap(false, Ordering::AcqRel) {
            std::fs::remove_file(&path).unwrap();
        }
    });
    let job = submit(
        &h,
        LocalSourceSelection::TableRoot(&s.root),
        "selected-raced",
        b"{}",
    );
    failed(&h, &job, "sourceTreeNotFound");
    std::fs::write(s.root.join("p/f_t_1.parquet"), b"base").unwrap();
    let (id, captured) = open(&h, &s, "selected-race-recovery");
    recipe(&captured, "1", "p/f_t_1.parquet");
    release(&h, &id);
}
#[test]
fn actual_factory_finish_fences_discovery_and_final_verify_fences_required_archive_and_data() {
    for (label, stage, relative) in [
        ("discovery", CowCaptureStage::BeforeFinish, "p/new.parquet"),
        (
            "archive",
            CowCaptureStage::AfterFinish,
            ".hoodie/archived/new",
        ),
        ("selected", CowCaptureStage::AfterFinish, "p/f_t_1.parquet"),
    ] {
        let s = source(true);
        let path = s.root.join(relative);
        let once = AtomicBool::new(true);
        let h = observed(move |at| {
            if at == stage && once.swap(false, Ordering::AcqRel) {
                std::fs::write(&path, b"changed").unwrap();
            }
        });
        let job = submit(&h, LocalSourceSelection::TableRoot(&s.root), label, b"{}");
        failed(&h, &job, "sourceChanged");
    }
}
#[test]
fn actual_factory_post_finish_later_commit_keeps_t_and_open_latest_builds_new_recipe() {
    let s = source(true);
    let root = s.root.clone();
    let once = AtomicBool::new(true);
    let h = observed(move |stage| {
        if stage == CowCaptureStage::AfterFinish && once.swap(false, Ordering::AcqRel) {
            std::fs::write(root.join(".hoodie/2.commit"), C2).unwrap();
            std::fs::write(root.join("p/f_t_2.parquet"), b"next").unwrap();
        }
    });
    let (id, old) = open(&h, &s, "cow-frozen-one");
    recipe(&old, "1", "p/f_t_1.parquet");
    let (next, new) = open(&h, &s, "cow-latest-two");
    recipe(&new, "2", "p/f_t_2.parquet");
    assert_ne!(old.overview.source_revision, new.overview.source_revision);
    recipe(&old, "1", "p/f_t_1.parquet");
    release(&h, &id);
    release(&h, &next);
}
/// Full source fixture gate uses the seven exact original ZIPs without tracking
/// Parquet datasets or reading any Parquet page. Caller selects an inventoried tree.
#[test]
#[ignore = "requires PRISENA_HUDI_UPSTREAM_ROOT; exact original ZIPs and real held-member source recipe only"]
fn hudi_cow_official_archive_held_recipes() {
    use sha2::{Digest, Sha256};
    let upstream = PathBuf::from(
        std::env::var_os("PRISENA_HUDI_UPSTREAM_ROOT")
            .expect("select exact inventoried hudi-rs root"),
    );
    let binding: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../crates/prisena-hudi/checks/cow_selection/FIXTURE_PROVENANCE.json"
    ))
    .unwrap();
    let h = HostedPlugin::start("hudi");
    for table in binding["fixtures"].as_array().unwrap() {
        let archive = upstream.join(table["archive"].as_str().unwrap());
        let digest = format!("{:x}", Sha256::digest(std::fs::read(&archive).unwrap()));
        assert_eq!(digest, table["archiveSha256"].as_str().unwrap());
        let outer = Source::new();
        std::fs::remove_dir_all(outer.root.join(".hoodie")).unwrap();
        assert!(
            std::process::Command::new("/usr/bin/ditto")
                .arg("-xk")
                .arg(&archive)
                .arg(&outer.root)
                .status()
                .unwrap()
                .success()
        );
        let source = Source {
            root: outer
                .root
                .join(table["table"].as_str().unwrap())
                .canonicalize()
                .unwrap(),
        };
        let (id, captured) = open(&h, &source, table["table"].as_str().unwrap());
        assert!(
            captured
                .overview
                .source_revision
                .starts_with("hudi-cow-recipe-sha256:")
        );
        let recipe = page(&captured, "cow-recipe");
        let expected = table["expectedSelected"].as_array().unwrap();
        assert_eq!(
            fact(recipe, "Selected held base members"),
            &Value::count(expected.len() as u64)
        );
        let actual = recipe
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Table { rows, .. } => Some(
                    rows.iter()
                        .map(|row| match &row[0] {
                            Value::Text { value, .. } => value.as_str(),
                            _ => panic!("exact original relative path"),
                        })
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            actual,
            expected
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect::<Vec<_>>()
        );
        hudi_query_hints(&captured, !expected.is_empty());
        hudi_preview_links(&captured, !expected.is_empty());
        release(&h, &id);
    }
}
#[test]
fn actual_factory_cancellation_uses_original_context_before_selected_and_after_finish_with_recovery()
 {
    for target in [
        CowCaptureStage::BeforeSelected(0),
        CowCaptureStage::AfterFinish,
    ] {
        let s = source(true);
        let inode = std::fs::metadata(s.root.join("p/f_t_1.parquet")).unwrap();
        let baseline = descriptors(inode.dev(), inode.ino());
        let (entered, receiver) = std::sync::mpsc::sync_channel(1);
        let (resume, wait) = std::sync::mpsc::sync_channel(1);
        let wait = std::sync::Mutex::new(wait);
        let once = AtomicBool::new(true);
        let h = observed(move |stage| {
            if stage == target && once.swap(false, Ordering::AcqRel) {
                entered.send(()).unwrap();
                wait.lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap();
            }
        });
        let job = submit(
            &h,
            LocalSourceSelection::TableRoot(&s.root),
            "cow-original-cancel",
            b"{}",
        );
        receiver.recv_timeout(Duration::from_secs(5)).unwrap();
        h.workbench.cancel_job(&job).unwrap();
        resume.send(()).unwrap();
        let terminal = h.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
        assert!(terminal.result.is_none());
        assert!(h.workbench.fetch_result(&job).unwrap().is_none());
        let worker = h.workbench.job_worker(&job).unwrap();
        assert_eq!(h.workbench.forget_settled_jobs(&worker).unwrap(), 1);
        assert_eq!(h.workbench.ownership_snapshot().sessions, 0);
        released(inode.dev(), inode.ino(), baseline);
        let (id, captured) = open(&h, &s, "cow-cancel-recovered");
        recipe(&captured, "1", "p/f_t_1.parquet");
        release(&h, &id);
        released(inode.dev(), inode.ino(), baseline);
    }
}
#[test]
fn actual_factory_complete_data_walk_refuses_unsafe_entry_count_and_depth_with_recovery() {
    let h = HostedPlugin::start("hudi");
    for variant in ["symlink", "fifo", "entries", "depth"] {
        let s = source(true);
        let outside = Source::new();
        let bad = s.root.join("p/bad");
        match variant {
            "symlink" => symlink(outside.properties(), &bad).unwrap(),
            "fifo" => {
                let path = CString::new(bad.as_os_str().as_bytes()).unwrap();
                assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
            }
            "entries" => {
                for i in 0..128 {
                    std::fs::write(s.root.join(format!("p/extra-{i}")), []).unwrap();
                }
            }
            "depth" => {
                let nested = s.root.join("p/a/b/c/d/e/f/g/h");
                std::fs::create_dir_all(&nested).unwrap();
                std::fs::write(nested.join("too-deep"), []).unwrap();
            }
            _ => unreachable!(),
        }
        let job = submit(&h, LocalSourceSelection::TableRoot(&s.root), variant, b"{}");
        failed(
            &h,
            &job,
            match variant {
                "entries" => "sourceTreeEntryLimit",
                "depth" => "sourceTreeDepthLimit",
                _ => "sourceChanged",
            },
        );
        std::fs::remove_dir_all(s.root.join("p")).unwrap();
        std::fs::create_dir(s.root.join("p")).unwrap();
        std::fs::write(s.root.join("p/f_t_1.parquet"), b"base").unwrap();
        let (id, captured) = open(&h, &s, "cow-tree-recovery");
        recipe(&captured, "1", "p/f_t_1.parquet");
        release(&h, &id);
    }
}
#[test]
fn actual_factory_unqualified_extra_discovery_still_binds_original_witnesses_into_revision() {
    let s = source(true);
    std::fs::write(s.root.join(".hoodie/2.rollback"), b"{}").unwrap();
    let h = HostedPlugin::start("hudi");
    let (first, old) = open(&h, &s, "raw-extra-before");
    assert!(
        old.overview
            .source_revision
            .starts_with("hudi-metadata-sha256:")
    );
    std::fs::write(s.root.join("p/f_t_1.parquet"), b"BASE").unwrap();
    let (second, new) = open(&h, &s, "raw-extra-after");
    assert_eq!(raw_bytes(&old), raw_bytes(&new));
    assert_eq!(timeline_payload(&old, 0), timeline_payload(&new, 0));
    assert_ne!(
        old.overview.source_revision, new.overview.source_revision,
        "additional physical observation changed without active metadata changes"
    );
    assert!(!new.document.pages.iter().any(|p| p.id == "cow-recipe"));
    hudi_preview_links(&new, false);
    release(&h, &first);
    release(&h, &second);
}
