//! Hudi properties, timeline, source and result lifetimes through the Host.
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, symlink};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use prisena_core::{
    FormatJobTarget, LocalSourceSelection, PrivateFormatPayload, SelectedHostErrorCode,
};
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_model::document::{Block, BlockProvenance, OpenDocumentResultV1, Value};
use prisena_plugin_harness::state;

use crate::host_query_tests::plugin_test_support::HostedPlugin;

use super::fixtures::{
    SOURCE, Source, active_timeline, descriptors, fact, failed, hudi_preview_links,
    matching_properties, metadata_row_operations_refuse, no_timeline_row_authority, open, page,
    properties_fixture_scope, property_rows, raw_bytes, release, released, submit,
    timeline_payload, timeline_profile, timeline_rows,
};

#[test]
fn hudi_host_inline_windows_reconstruct_non_utf8_source_and_all_bounded_property_occurrences() {
    let source = Source::new();
    let mut bytes = SOURCE.to_vec();
    for ordinal in 0..20 {
        bytes.extend_from_slice(format!("extra{ordinal}=value{ordinal}\n").as_bytes());
    }
    bytes.extend_from_slice(b"latin=\xe9\ncontrol=\\u0000\n#");
    bytes.extend(std::iter::repeat_n(b'x', 9000));
    std::fs::write(source.properties(), &bytes).unwrap();
    let hosted = HostedPlugin::start("hudi");
    let (session, captured) = open(&hosted, &source, "properties-windows");
    properties_fixture_scope(&captured);
    assert_eq!(raw_bytes(&captured), bytes);
    assert_eq!(property_rows(&captured).len(), 34);
    assert_eq!(
        matching_properties(&captured, "latin")[0][1],
        Value::text("é")
    );
    assert!(matches!(
        matching_properties(&captured, "control")[0][1],
        Value::Absent { .. }
    ));
    let mut expected_offset = 0;
    for page in captured
        .document
        .pages
        .iter()
        .filter(|page| page.id.starts_with("properties-"))
    {
        for block in &page.blocks {
            if let Block::Table {
                rows,
                offset,
                total,
                provenance,
                ..
            } = block
            {
                assert_eq!(*offset, Some(expected_offset));
                assert_eq!(*total, Some(34));
                assert_eq!(*provenance, Some(BlockProvenance::DecoderNative));
                assert!(rows.len() <= 16);
                expected_offset += rows.len() as u64;
            }
        }
    }
    assert_eq!(expected_offset, 34);
    assert!(captured.document.pages.iter().flat_map(|page| &page.blocks).any(|block| matches!(
        block, Block::Code { title: Some(title), text, provenance: Some(BlockProvenance::DecoderNative), .. }
        if title.contains("Decoded value UTF-8 bytes") && text == "00"
    )));
    release(&hosted, &session);
}

#[test]
fn hudi_host_refuses_missing_symlink_fifo_and_directory_properties_then_recovers_on_the_same_host()
{
    let source = Source::new();
    let outside = Source::new();
    let hosted = HostedPlugin::start("hudi");
    for variant in ["missing", "symlink", "fifo", "directory"] {
        std::fs::remove_file(source.properties()).unwrap();
        match variant {
            "missing" => {}
            "symlink" => symlink(outside.properties(), source.properties()).unwrap(),
            "fifo" => {
                let path = CString::new(source.properties().as_os_str().as_bytes()).unwrap();
                assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
            }
            "directory" => std::fs::create_dir(source.properties()).unwrap(),
            _ => unreachable!(),
        }
        let job = submit(
            &hosted,
            LocalSourceSelection::TableRoot(&source.root),
            variant,
            b"{}",
        );
        failed(
            &hosted,
            &job,
            if variant == "missing" {
                "sourceTreeNotFound"
            } else {
                "sourceChanged"
            },
        );
        source.restore();
        let (session, captured) = open(&hosted, &source, &format!("recover-{variant}"));
        assert_eq!(raw_bytes(&captured), SOURCE);
        let inode = std::fs::metadata(source.properties()).unwrap();
        release(&hosted, &session);
        released(inode.dev(), inode.ino(), 0);
    }
    let metadata_dir = source.root.join(".hoodie");
    let saved = source.root.join("saved-hoodie");
    std::fs::rename(&metadata_dir, &saved).unwrap();
    symlink(outside.root.join(".hoodie"), &metadata_dir).unwrap();
    let job = submit(
        &hosted,
        LocalSourceSelection::TableRoot(&source.root),
        "symlink-parent",
        b"{}",
    );
    failed(&hosted, &job, "sourceChanged");
    std::fs::remove_file(&metadata_dir).unwrap();
    std::fs::rename(saved, metadata_dir).unwrap();
    let (session, captured) = open(&hosted, &source, "recover-parent-symlink");
    assert_eq!(raw_bytes(&captured), SOURCE);
    release(&hosted, &session);
}

#[test]
fn hudi_host_keeps_path_bearing_values_declarative_and_refuses_unadmitted_source_forms_and_payloads()
 {
    let source = Source::new();
    let outside = Source::new();
    let hosted = HostedPlugin::start("hudi");
    let invalid = hosted
        .workbench
        .accept_local_source(
            "hudi.open.v1",
            "outside-selected-member",
            LocalSourceSelection::TableRootWithMetadata {
                root: &source.root,
                metadata: &outside.properties(),
            },
        )
        .unwrap_err();
    assert_eq!(invalid.code, SelectedHostErrorCode::InvalidAuthority);
    let properties = source.properties();
    hosted
        .workbench
        .accept_local_source(
            "hudi.open.v1",
            "standalone-file",
            LocalSourceSelection::StandaloneFile(&properties),
        )
        .unwrap();
    let denied = hosted
        .workbench
        .submit_job(
            "hudi.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: "standalone-file".into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap_err();
    assert_eq!(denied.code, SelectedHostErrorCode::PermissionDenied);
    let job = submit(
        &hosted,
        LocalSourceSelection::TableRootWithMetadata {
            root: &source.root,
            metadata: &properties,
        },
        "selected-member",
        b"{}",
    );
    failed(&hosted, &job, "unsupportedSource");
    for (id, payload) in [
        ("path-payload", br#"{"path":"../../outside"}"#.as_slice()),
        ("query-payload", br#"{"query":true}"#.as_slice()),
        ("null-payload", b"null".as_slice()),
        ("array-payload", b"[]".as_slice()),
    ] {
        let job = submit(
            &hosted,
            LocalSourceSelection::TableRoot(&source.root),
            id,
            payload,
        );
        failed(&hosted, &job, "privateSchemaMismatch");
    }
    let mut bytes = SOURCE.to_vec();
    bytes.extend_from_slice(
        b"hoodie.base.path=file:///outside\nhoodie.table.version=8\nhoodie.timeline.layout.version=2\nhoodie.timeline.path=../../outside\n",
    );
    std::fs::write(source.properties(), &bytes).unwrap();
    // The unsupported layout-two path keeps this properties-only. The fixed
    // timeline FIFO must not be listed, opened or followed as a fallback.
    let timeline =
        CString::new(source.root.join(".hoodie/timeline").as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(timeline.as_ptr(), 0o600) }, 0);
    let (session, captured) = open(&hosted, &source, "declarations-only");
    assert_eq!(raw_bytes(&captured), bytes);
    assert_eq!(
        matching_properties(&captured, "hoodie.timeline.path")[0][1],
        Value::text("../../outside")
    );
    properties_fixture_scope(&captured);
    release(&hosted, &session);
}

#[test]
fn hudi_host_preserves_properties_failure_classes_and_source_budget_refusal_with_recovery() {
    let source = Source::new();
    let hosted = HostedPlugin::start("hudi");
    let population = (0..257)
        .map(|ordinal| format!("k{ordinal}=v\n"))
        .collect::<String>()
        .into_bytes();
    for (id, bytes, code) in [
        (
            "malformed-unicode",
            b"key=\\u12xz\n".to_vec(),
            "hudiInvalidProperties",
        ),
        (
            "unpaired-surrogate",
            b"key=\\uD800\n".to_vec(),
            "hudiUnsupportedProperties",
        ),
        (
            "source-limit",
            vec![b'#'; 64 * 1024 + 1],
            "tableInputMetadataLimit",
        ),
        ("occurrence-limit", population, "hudiBudgetExceeded"),
    ] {
        std::fs::write(source.properties(), bytes).unwrap();
        let inode = std::fs::metadata(source.properties()).unwrap();
        let job = submit(
            &hosted,
            LocalSourceSelection::TableRoot(&source.root),
            id,
            b"{}",
        );
        failed(&hosted, &job, code);
        released(inode.dev(), inode.ino(), 0);
        source.restore();
        let (session, captured) = open(&hosted, &source, &format!("recover-{id}"));
        assert_eq!(raw_bytes(&captured), SOURCE);
        release(&hosted, &session);
        let inode = std::fs::metadata(source.properties()).unwrap();
        released(inode.dev(), inode.ino(), 0);
    }
}

#[test]
fn hudi_host_discard_releases_the_unclaimed_native_session_and_exact_source_descriptor() {
    let source = Source::new();
    let inode = std::fs::metadata(source.properties()).unwrap();
    let baseline = descriptors(inode.dev(), inode.ino());
    let hosted = HostedPlugin::start("hudi");
    let job = submit(
        &hosted,
        LocalSourceSelection::TableRoot(&source.root),
        "discard-properties",
        b"{}",
    );
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    assert!(descriptors(inode.dev(), inode.ino()) > baseline);
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
    hosted
        .workbench
        .discard_result(&job, terminal.result.unwrap())
        .unwrap();
    released(inode.dev(), inode.ino(), baseline);
    let ownership = hosted.workbench.ownership_snapshot();
    assert_eq!(
        (
            ownership.sessions,
            ownership.jobs,
            ownership.fetched_result_count,
            ownership.fetched_result_bytes
        ),
        (0, 0, 0, 0)
    );
    let (session, captured) = open(&hosted, &source, "recover-after-discard");
    assert_eq!(raw_bytes(&captured), SOURCE);
    release(&hosted, &session);
}

#[test]
fn hudi_host_window_shutdown_releases_fetched_unclaimed_result_and_native_source_while_inline_values_survive()
 {
    let source = Source::new();
    let inode = std::fs::metadata(source.properties()).unwrap();
    let root_inode = std::fs::metadata(&source.root).unwrap();
    let baseline = descriptors(inode.dev(), inode.ino());
    let root_baseline = descriptors(root_inode.dev(), root_inode.ino());
    let hosted = HostedPlugin::start("hudi");
    let job = submit(
        &hosted,
        LocalSourceSelection::TableRoot(&source.root),
        "shutdown-properties",
        b"{}",
    );
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let captured: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
    captured.validate().unwrap();
    assert_eq!(
        hosted.workbench.ownership_snapshot().fetched_result_count,
        1
    );
    assert!(descriptors(inode.dev(), inode.ino()) > baseline);
    hosted.workbench.shutdown().unwrap();
    let ownership = hosted.workbench.ownership_snapshot();
    assert!(ownership.closed);
    assert_eq!(
        (
            ownership.jobs,
            ownership.sessions,
            ownership.prepared_submissions,
            ownership.fetched_result_count,
            ownership.fetched_result_bytes
        ),
        (0, 0, 0, 0, 0)
    );
    released(inode.dev(), inode.ino(), baseline);
    released(root_inode.dev(), root_inode.ino(), root_baseline);
    assert_eq!(raw_bytes(&captured), SOURCE);
}

#[test]
fn hudi_host_active_v6_v8_v9_keep_nonempty_names_and_exact_inline_payloads_without_rows() {
    let hosted = HostedPlugin::start("hudi");
    for (version, layout) in [(6, 1), (8, 2), (9, 2)] {
        let source = Source::new();
        let directory = timeline_profile(&source, version, layout);
        let completed = if layout == 1 {
            "1.commit"
        } else {
            "1_2.commit"
        };
        let pending = "1.commit.requested";
        let payload = (0..8193).map(|i| (i % 256) as u8).collect::<Vec<_>>();
        std::fs::write(directory.join(completed), &payload).unwrap();
        std::fs::write(directory.join(pending), []).unwrap();
        std::fs::write(directory.join("2.vendor"), vec![b'x'; 40 * 1024]).unwrap();
        let control = "sidecar\u{1}name";
        std::fs::write(directory.join(control), b"not an instant payload").unwrap();
        let inode = std::fs::metadata(directory.join(completed)).unwrap();
        let (session, captured) = open(&hosted, &source, &format!("active-v{version}"));
        no_timeline_row_authority(&captured);
        assert!(active_timeline(&captured));
        assert_eq!(
            fact(page(&captured, "timeline-0"), "Captured canonical payloads"),
            &Value::count(2)
        );
        assert_eq!(
            fact(page(&captured, "timeline-0"), "Captured payload bytes"),
            &Value::bytes(payload.len() as u64)
        );
        let rows = timeline_rows(&captured);
        let ordinal = rows
            .iter()
            .position(|row| row[0] == Value::text(completed))
            .unwrap();
        let empty = rows
            .iter()
            .position(|row| row[0] == Value::text(pending))
            .unwrap();
        assert_eq!(rows[ordinal][1], Value::text("1"));
        if layout == 1 {
            assert!(matches!(rows[ordinal][2], Value::Absent { .. }));
        } else {
            assert_eq!(rows[ordinal][2], Value::text("2"));
        }
        assert_eq!(rows[ordinal][3], Value::text("commit"));
        assert_eq!(rows[ordinal][4], Value::text("Completed filename"));
        assert_eq!(timeline_payload(&captured, ordinal), payload);
        assert!(timeline_payload(&captured, empty).is_empty());
        assert_eq!(rows[empty][1], Value::text("1"));
        assert_eq!(rows[empty][4], Value::text("Requested filename"));
        let unknown = rows
            .iter()
            .find(|row| row[0] == Value::text("2.vendor"))
            .unwrap();
        assert!(matches!(unknown[7], Value::Absent { .. }));
        assert!(captured.document.pages.iter().flat_map(|page| &page.blocks).any(|block| matches!(block,
            Block::Code { title: Some(title), text, provenance: Some(BlockProvenance::DecoderNative), .. }
            if title.contains("basename UTF-8 bytes") && text == &prisena_model::document::hex_of(control.as_bytes())
        )));
        assert!(descriptors(inode.dev(), inode.ino()) > 0);
        hudi_preview_links(&captured, false);
        metadata_row_operations_refuse(&hosted, &session);
        // Existing inline values do not reread a replaced source. A fresh Open
        // captures the new literal payload and must issue a different Revision.
        std::fs::write(directory.join(completed), b"changed").unwrap();
        assert_eq!(timeline_payload(&captured, ordinal), payload);
        release(&hosted, &session);
        released(inode.dev(), inode.ino(), 0);
        let (next, fresh) = open(&hosted, &source, &format!("active-v{version}-latest"));
        assert_ne!(
            captured.overview.source_revision,
            fresh.overview.source_revision
        );
        let ordinal = timeline_rows(&fresh)
            .iter()
            .position(|row| row[0] == Value::text(completed))
            .unwrap();
        assert_eq!(timeline_payload(&fresh, ordinal), b"changed");
        release(&hosted, &next);
    }
}

#[test]
fn hudi_host_layout_two_absence_is_evidence_and_wrong_kind_unsafe_limits_refuse_with_recovery() {
    let hosted = HostedPlugin::start("hudi");
    let absent = Source::new();
    timeline_profile(&absent, 8, 2);
    std::fs::remove_dir(absent.root.join(".hoodie/timeline")).unwrap();
    let (session, captured) = open(&hosted, &absent, "absent-active");
    assert_eq!(
        fact(page(&captured, "timeline-0"), "Namespace observation"),
        &Value::text("absent from captured metadata directory")
    );
    assert!(timeline_rows(&captured).is_empty());
    no_timeline_row_authority(&captured);
    release(&hosted, &session);
    for variant in [
        "wrong-kind",
        "symlink-directory",
        "symlink-member",
        "special-member",
        "instant-directory",
        "member-limit",
        "aggregate-limit",
        "entry-limit",
        "malformed-name",
    ] {
        let source = Source::new();
        let directory = timeline_profile(&source, 8, 2);
        let outside = Source::new();
        match variant {
            "wrong-kind" => {
                std::fs::remove_dir(&directory).unwrap();
                std::fs::write(&directory, b"file").unwrap();
            }
            "symlink-directory" => {
                std::fs::remove_dir(&directory).unwrap();
                symlink(outside.root.join(".hoodie"), &directory).unwrap();
            }
            "symlink-member" => {
                symlink(outside.properties(), directory.join("1_2.commit")).unwrap()
            }
            "special-member" => {
                let path =
                    CString::new(directory.join("1_2.commit").as_os_str().as_bytes()).unwrap();
                assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
            }
            "instant-directory" => std::fs::create_dir(directory.join("1_2.commit")).unwrap(),
            "member-limit" => {
                std::fs::write(directory.join("1_2.commit"), vec![0; 32 * 1024 + 1]).unwrap()
            }
            "aggregate-limit" => {
                for i in 0..5 {
                    std::fs::write(directory.join(format!("{i}_9.commit")), vec![0; 32 * 1024])
                        .unwrap();
                }
            }
            "entry-limit" => {
                for i in 0..129 {
                    std::fs::write(directory.join(format!("unknown-{i}")), []).unwrap();
                }
            }
            "malformed-name" => std::fs::write(directory.join("1.commit.unknown"), []).unwrap(),
            _ => unreachable!(),
        }
        let job = submit(
            &hosted,
            LocalSourceSelection::TableRoot(&source.root),
            &format!("active-{variant}"),
            b"{}",
        );
        failed(
            &hosted,
            &job,
            if matches!(
                variant,
                "symlink-directory" | "symlink-member" | "special-member"
            ) {
                "sourceChanged"
            } else if variant == "entry-limit" {
                "sourceTreeEntryLimit"
            } else {
                "hudiTimelineCaptureRefused"
            },
        );
        let metadata = std::fs::symlink_metadata(&directory).unwrap();
        if metadata.is_dir() && !metadata.file_type().is_symlink() {
            std::fs::remove_dir_all(&directory).unwrap();
        } else {
            std::fs::remove_file(&directory).unwrap();
        }
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(directory.join("1_2.commit"), b"recovered").unwrap();
        let (session, captured) = open(&hosted, &source, &format!("active-recover-{variant}"));
        assert_eq!(timeline_payload(&captured, 0), b"recovered");
        release(&hosted, &session);
    }
}

/// Deterministically cancel the actual Host Job before delegating to the real
/// generated adapter. This proves cancellation/recovery, not mid-capture drain.
struct BeforeActiveCapture {
    inner: Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter>,
    entered: std::sync::mpsc::SyncSender<()>,
    first: AtomicBool,
}
impl prisena_plugin_sdk::adapter::DefaultFormatAdapter for BeforeActiveCapture {
    fn contribution(
        &self,
        platform: &prisena_format_plugin_contract::PlatformIdentity,
    ) -> prisena_plugin_sdk::catalog::AdapterContribution {
        self.inner.contribution(platform)
    }
    fn execute(
        &self,
        job: prisena_format_worker_runtime::AdapterJob,
        context: prisena_format_worker_runtime::JobExecutionContext,
    ) -> Result<
        prisena_format_worker_runtime::AdapterResult,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        if self.first.swap(false, Ordering::AcqRel) {
            self.entered.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !context.is_cancelled() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(
                context.is_cancelled(),
                "actual Host cancellation must reach the original context"
            );
        }
        self.inner.execute(job, context)
    }
    fn project_retained(
        &self,
        request: prisena_format_worker_runtime::RetainedProjectionRequest,
    ) -> Result<
        prisena_format_worker_runtime::AdapterResult,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        self.inner.project_retained(request)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &prisena_format_plugin_contract::grpc_wire::OwnerReference) {
        self.inner.release_owner(owner);
    }
    fn revoke_connection_revision(
        &self,
        revision: &str,
    ) -> Result<(), prisena_format_worker_runtime::AdapterFailure> {
        self.inner.revoke_connection_revision(revision)
    }
}

#[test]
fn hudi_host_active_open_cancellation_before_capture_preserves_context_and_recovers() {
    let source = Source::new();
    let directory = timeline_profile(&source, 9, 2);
    std::fs::write(directory.join("1_2.commit"), b"actual metadata").unwrap();
    let inode = std::fs::metadata(directory.join("1_2.commit")).unwrap();
    let (entered, receiver) = std::sync::mpsc::sync_channel(1);
    let hosted = HostedPlugin::start_with_adapter("hudi", move |inner| {
        Arc::new(BeforeActiveCapture {
            inner,
            entered,
            first: AtomicBool::new(true),
        })
    });
    let job = submit(
        &hosted,
        LocalSourceSelection::TableRoot(&source.root),
        "cancel-active",
        b"{}",
    );
    receiver.recv_timeout(Duration::from_secs(5)).unwrap();
    hosted.workbench.cancel_job(&job).unwrap();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
    assert!(terminal.result.is_none());
    assert!(hosted.workbench.fetch_result(&job).unwrap().is_none());
    let worker = hosted.workbench.job_worker(&job).unwrap();
    assert_eq!(hosted.workbench.forget_settled_jobs(&worker).unwrap(), 1);
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
    released(inode.dev(), inode.ino(), 0);
    let (session, captured) = open(&hosted, &source, "after-active-cancel");
    assert_eq!(timeline_payload(&captured, 0), b"actual metadata");
    no_timeline_row_authority(&captured);
    release(&hosted, &session);
    released(inode.dev(), inode.ino(), 0);
}

#[test]
fn hudi_host_active_listing_pages_and_empty_payloads_stay_inline_and_cross_reference_exactly() {
    let source = Source::new();
    let directory = timeline_profile(&source, 9, 2);
    let names = (0..17)
        .map(|i| format!("{i:04}_9999.commit"))
        .collect::<Vec<_>>();
    for name in &names {
        std::fs::write(directory.join(name), []).unwrap();
    }
    let hosted = HostedPlugin::start("hudi");
    let (session, captured) = open(&hosted, &source, "active-listing-windows");
    no_timeline_row_authority(&captured);
    assert_eq!(timeline_rows(&captured).len(), names.len());
    for (ordinal, name) in names.iter().enumerate() {
        assert_eq!(timeline_rows(&captured)[ordinal][0], Value::text(name));
        assert!(timeline_payload(&captured, ordinal).is_empty());
    }
    for (id, offset, count) in [("timeline-0", 0, 16), ("timeline-16", 16, 1)] {
        let block = page(&captured, id)
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Table {
                    rows,
                    offset,
                    total,
                    more,
                    previous,
                    ..
                } => Some((rows, offset, total, more, previous)),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            (block.0.len(), *block.1, *block.2),
            (count, Some(offset), Some(17))
        );
        assert!(block.3.is_none() && block.4.is_none());
    }
    // The Outline nests each window family under its section row: every
    // page is reached through it, and every row opens a listed page.
    fn walk<'a>(
        nodes: &'a [prisena_model::document::OutlineNode],
        into: &mut Vec<&'a prisena_model::document::OutlineNode>,
    ) {
        for node in nodes {
            into.push(node);
            walk(&node.children, into);
        }
    }
    let mut nodes = Vec::new();
    walk(&captured.document.outline, &mut nodes);
    assert!(captured.document.pages.len() <= prisena_model::document::MAX_DOCUMENT_PAGES);
    for page in &captured.document.pages {
        assert!(
            nodes
                .iter()
                .any(|node| node.page_id.as_ref() == Some(&page.id)),
            "{} is reached through the Outline",
            page.id
        );
    }
    for node in &nodes {
        if let Some(id) = &node.page_id {
            assert!(captured.document.pages.iter().any(|page| &page.id == id));
        }
    }
    let timeline = captured
        .document
        .outline
        .iter()
        .find(|node| node.id == "timeline")
        .unwrap();
    assert_eq!(timeline.page_id.as_deref(), Some("timeline-0"));
    assert_eq!(
        timeline
            .children
            .iter()
            .take(2)
            .map(|node| node.label.as_str())
            .collect::<Vec<_>>(),
        ["Entries 0–16", "Entries 16–17"]
    );
    release(&hosted, &session);
}
