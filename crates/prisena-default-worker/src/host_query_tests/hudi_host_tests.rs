//! Hudi Host probes that need the compiled factory or a supervised process.
use super::*;
use prisena_model::document::{
    Block, BlockProvenance, KeyValuesLayout, OpenDocumentResultV1, Value,
};
use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, symlink};

#[cfg(all(feature = "query", feature = "query-test-controls"))]
use crate::plugin_host_tests::plugin_hudi::fixtures::GateRecording;
use crate::plugin_host_tests::plugin_hudi::fixtures::{
    MEMBER, SOURCE, Source, descriptors, fact, failed, hudi_preview_links, hudi_query_hints,
    matching_properties, metadata_row_operations_refuse, no_timeline_row_authority, open, page,
    properties_fixture_scope, raw_bytes, release, released, submit, timeline_payload,
    timeline_profile, timeline_rows,
};

/// The tracked source of the Browser Mock recording: the timeline metadata of
/// the official hudi-rs v6 non-partitioned COW sample table.
pub(super) const COW_RECORDING_SOURCE: &str = "test-data/hudi-v6-cow";

/// The official hudi-rs v6 non-partitioned COW sample, assembled at the neutral
/// recording location from tracked inputs only: its timeline metadata
/// (`COW_RECORDING_SOURCE`) and its two base-file versions, restored to their
/// original names from their copies in
/// `crates/prisena-parquet-admission/checks/hudi_v6` after each is checked
/// against its recorded SHA-256, beside the empty archive namespace the sample
/// declares.
pub(super) fn cow_recording_root() -> PathBuf {
    use sha2::{Digest, Sha256};
    let repository = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = super::neutral_recording_root("hudi-v6-cow");
    let hoodie = root.join(".hoodie");
    std::fs::create_dir_all(hoodie.join("archived")).unwrap();
    super::copy_recording_tree(
        &repository.join(COW_RECORDING_SOURCE).join(".hoodie"),
        &hoodie,
    );
    let base = repository.join("crates/prisena-parquet-admission/checks/hudi_v6");
    let provenance: serde_json::Value =
        serde_json::from_slice(&std::fs::read(base.join("FIXTURE_PROVENANCE.json")).unwrap())
            .unwrap();
    let mut restored = 0;
    for file in provenance["files"].as_array().unwrap() {
        let Some(name) = file["member"]
            .as_str()
            .unwrap()
            .strip_prefix("v6_nonpartitioned/")
        else {
            continue;
        };
        let copy = base.join("testdata").join(file["copy"].as_str().unwrap());
        let bytes = std::fs::read(&copy).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&bytes)),
            file["sha256"].as_str().unwrap()
        );
        super::copy_recording_file(&copy, &root.join(name));
        restored += 1;
    }
    assert_eq!(restored, 2, "the sample's two base-file versions");
    root.canonicalize().unwrap()
}

// The effective Worker catalog retains Preview in both feature modes, and
// retains Query only when the Worker's real engineExecution feature is enabled.
fn hudi_row_operation_catalog(hosted: &HostedPlugin) {
    let mut functions = hosted.functions.clone();
    functions.sort();
    let mut expected = vec![
        "hudi.open",
        "hudi.physical",
        "hudi.preview",
        "hudi.recognize",
    ];
    if cfg!(feature = "query") {
        expected.push("hudi.query");
        expected.sort();
    }
    assert_eq!(functions, expected);
    assert_eq!(hosted.live_reads, ["hudi.physical", "hudi.preview"]);
    assert!(hosted.describes_function("hudi.preview"));
    assert_eq!(
        hosted.describes_function("hudi.query"),
        cfg!(feature = "query")
    );
    let compiled = crate::plugin_factories::COMPILED
        .iter()
        .find(|compiled| compiled.manifest.id == "hudi")
        .unwrap();
    let adapter = (compiled.create)(Arc::new(
        prisena_plugin_sdk::session_admission::SessionAdmission::default(),
    ));
    assert!(adapter.local_live_read_profile("hudi.preview.v1").is_some());
    // The held footer read uses the same compiled local resource core.
    assert_eq!(
        adapter.local_live_read_profile("hudi.physical.v1"),
        adapter.local_live_read_profile("hudi.preview.v1")
    );
    for operation in ["hudi.open.v1", "hudi.query.v1", "parquet.preview.v1"] {
        assert!(adapter.local_live_read_profile(operation).is_none());
    }
}

/// Read-only inventory of the actual live child, filtered to one disposable
/// canonical source root. This is source FD retirement, not total FDs or P/W.
fn worker_source_descriptors(pid: libc::pid_t, root: &std::path::Path) -> usize {
    assert_eq!(
        unsafe { libc::kill(pid, 0) },
        0,
        "the original Worker must remain live"
    );
    let output = std::process::Command::new("/usr/sbin/lsof")
        .args(["-n", "-P", "-a", "-p", &pid.to_string(), "-F0n"])
        .output()
        .expect("the real child source-FD gate requires read-only Darwin lsof");
    assert!(
        output.status.success(),
        "lsof must return the live process inventory: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let root = root.as_os_str().as_bytes();
    output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|field| {
            let field = field.strip_prefix(b"\n").unwrap_or(field);
            let Some(path) = field.strip_prefix(b"n") else {
                return false;
            };
            path.starts_with(root)
                && (path.len() == root.len() || path.get(root.len()) == Some(&b'/'))
        })
        .count()
}

fn worker_source_released(pid: libc::pid_t, root: &std::path::Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let count = worker_source_descriptors(pid, root);
        if count == 0 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "live Worker retains {count} FDs beneath {}",
            root.display()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "needs the exact built hudi-development Worker; exercises real confined active metadata and source-FD retirement"]
fn hudi_spawned_worker_captures_active_metadata_refuses_unsafe_members_and_recovers() {
    use prisena_format_plugin_contract::worker_diagnostics::Kind;

    let _serialized = super::spawned_worker::one_spawned_worker_at_a_time();
    let source = Source::new();
    let outside = Source::new();
    let hosted = HostedPlugin::spawn("hudi");
    let binary = super::spawned_worker::worker_binary();
    let children = super::spawned_worker::worker_children(&binary);
    assert_eq!(children.len(), 1);
    let pid = children[0];
    let endpoint = hosted.connection.diagnostic_endpoint().unwrap();
    assert!(endpoint.set_generation(1));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        // This receiver emits Ready only after actual confine_process.
        if endpoint
            .drain()
            .iter()
            .any(|packet| packet.kind == Kind::Ready)
        {
            break;
        }
        assert!(Instant::now() < deadline, "no post-Seatbelt Hudi reply");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(endpoint.set_generation(0));
    hudi_row_operation_catalog(&hosted);
    let (session, document) = open(&hosted, &source, "spawned-properties");
    properties_fixture_scope(&document);
    assert_eq!(raw_bytes(&document), SOURCE);
    assert!(worker_source_descriptors(pid, &source.root) > 0);
    // Inline property evidence survives source removal before Session release.
    std::fs::remove_file(source.properties()).unwrap();
    assert_eq!(raw_bytes(&document), SOURCE);
    release(&hosted, &session);
    worker_source_released(pid, &source.root);
    for variant in ["missing", "symlink", "fifo", "directory", "malformed"] {
        match variant {
            "missing" => {}
            "symlink" => symlink(outside.properties(), source.properties()).unwrap(),
            "fifo" => {
                let path = CString::new(source.properties().as_os_str().as_bytes()).unwrap();
                assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
            }
            "directory" => std::fs::create_dir(source.properties()).unwrap(),
            "malformed" => std::fs::write(source.properties(), b"key=\\u12XZ").unwrap(),
            _ => unreachable!(),
        }
        let job = submit(
            &hosted,
            LocalSourceSelection::TableRoot(&source.root),
            &format!("spawned-{variant}"),
            b"{}",
        );
        failed(
            &hosted,
            &job,
            match variant {
                "missing" => "sourceTreeNotFound",
                "malformed" => "hudiInvalidProperties",
                _ => "sourceChanged",
            },
        );
        worker_source_released(pid, &source.root);
        source.restore();
        let (recovered, captured) = open(&hosted, &source, &format!("recover-{variant}"));
        properties_fixture_scope(&captured);
        assert_eq!(raw_bytes(&captured), SOURCE);
        release(&hosted, &recovered);
        worker_source_released(pid, &source.root);
        std::fs::remove_file(source.properties()).unwrap();
        assert_eq!(super::spawned_worker::worker_children(&binary), vec![pid]);
    }
    for (version, layout) in [(6, 1), (8, 2), (9, 2)] {
        let active = Source::new();
        let directory = timeline_profile(&active, version, layout);
        let completed = if layout == 1 {
            "1.commit"
        } else {
            "1_2.commit"
        };
        let pending = "1.commit.requested";
        let unknown = "sidecar\u{1}name";
        let payload = (0..8193).map(|i| (i % 256) as u8).collect::<Vec<_>>();
        std::fs::write(directory.join(completed), &payload).unwrap();
        std::fs::write(directory.join(pending), []).unwrap();
        std::fs::write(directory.join(unknown), b"not selected for payload I/O").unwrap();
        let (session, captured) = open(&hosted, &active, &format!("spawned-active-v{version}"));
        no_timeline_row_authority(&captured);
        assert_eq!(
            fact(page(&captured, "timeline-0"), "Captured canonical payloads"),
            &Value::count(2)
        );
        assert_eq!(
            fact(page(&captured, "timeline-0"), "Captured payload bytes"),
            &Value::bytes(payload.len() as u64)
        );
        let names = if layout == 1 {
            vec![completed, pending, "hoodie.properties", unknown]
        } else {
            vec![pending, completed, unknown]
        };
        let rows = timeline_rows(&captured);
        assert_eq!(rows.len(), names.len());
        // Each name reads once, in its row; only a name the row cannot show
        // reads instead as its bytes (D25).
        for (ordinal, expected) in names.iter().enumerate() {
            let hex = captured.document.pages.iter().flat_map(|page| &page.blocks).any(|block| matches!(block,
                Block::Code { title: Some(title), text, provenance: Some(BlockProvenance::DecoderNative), .. }
                if title == &format!("Original basename UTF-8 bytes (hex) · listing entry {ordinal}")
                    && text == &prisena_model::document::hex_of(expected.as_bytes())
            ));
            if expected.chars().any(char::is_control) {
                assert!(matches!(rows[ordinal][0], Value::Absent { .. }));
                assert!(hex, "{expected:?}");
            } else {
                assert_eq!(rows[ordinal][0], Value::text(*expected));
                assert!(!hex, "{expected:?}");
            }
        }
        let completed_ordinal = names.iter().position(|name| *name == completed).unwrap();
        let pending_ordinal = names.iter().position(|name| *name == pending).unwrap();
        assert_eq!(rows[completed_ordinal][0], Value::text(completed));
        assert_eq!(rows[completed_ordinal][1], Value::text("1"));
        assert_eq!(rows[completed_ordinal][3], Value::text("commit"));
        assert_eq!(
            rows[completed_ordinal][4],
            Value::text("Completed filename")
        );
        if layout == 1 {
            assert!(matches!(rows[completed_ordinal][2], Value::Absent { .. }));
        } else {
            assert_eq!(rows[completed_ordinal][2], Value::text("2"));
        }
        assert_eq!(rows[pending_ordinal][0], Value::text(pending));
        assert_eq!(rows[pending_ordinal][4], Value::text("Requested filename"));
        assert_eq!(timeline_payload(&captured, completed_ordinal), payload);
        assert!(timeline_payload(&captured, pending_ordinal).is_empty());
        assert!(worker_source_descriptors(pid, &active.root) > 0);
        std::fs::remove_file(directory.join(completed)).unwrap();
        std::fs::remove_file(directory.join(pending)).unwrap();
        assert_eq!(timeline_payload(&captured, completed_ordinal), payload);
        assert!(timeline_payload(&captured, pending_ordinal).is_empty());
        release(&hosted, &session);
        worker_source_released(pid, &active.root);
        // A fresh Open sees the new literal namespace on the same live Worker.
        let (session, fresh) = open(
            &hosted,
            &active,
            &format!("spawned-active-v{version}-latest"),
        );
        assert_ne!(
            fresh.overview.source_revision,
            captured.overview.source_revision
        );
        assert_eq!(
            fact(page(&fresh, "timeline-0"), "Captured canonical payloads"),
            &Value::count(0)
        );
        no_timeline_row_authority(&fresh);
        release(&hosted, &session);
        worker_source_released(pid, &active.root);
        assert_eq!(super::spawned_worker::worker_children(&binary), vec![pid]);
    }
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
        let active = Source::new();
        let directory = timeline_profile(&active, 8, 2);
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
            LocalSourceSelection::TableRoot(&active.root),
            &format!("spawned-active-{variant}"),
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
        worker_source_released(pid, &active.root);
        let metadata = std::fs::symlink_metadata(&directory).unwrap();
        if metadata.is_dir() && !metadata.file_type().is_symlink() {
            std::fs::remove_dir_all(&directory).unwrap();
        } else {
            std::fs::remove_file(&directory).unwrap();
        }
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(directory.join("1_2.commit"), b"recovered").unwrap();
        let (session, recovered) = open(
            &hosted,
            &active,
            &format!("spawned-active-recover-{variant}"),
        );
        assert_eq!(timeline_payload(&recovered, 0), b"recovered");
        no_timeline_row_authority(&recovered);
        release(&hosted, &session);
        worker_source_released(pid, &active.root);
        assert_eq!(super::spawned_worker::worker_children(&binary), vec![pid]);
    }
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
    eprintln!(
        "Hudi post-Seatbelt Worker {pid}: nonempty v6/v8/v9 active metadata, exact0/8193-byte windows, original properties and nine active refusals, same-process recovery and source-FD retirement"
    );
    hosted.workbench.shutdown().unwrap();
    drop(endpoint);
    // Invoke ordinary Host supervision teardown. PID absence proves reaping,
    // without distinguishing graceful Shutdown from supervisor fallback.
    drop(hosted);
    assert_eq!(
        unsafe { libc::kill(pid, 0) },
        -1,
        "original Worker is reaped after Host shutdown"
    );
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );
}

#[test]
fn hudi_host_open_preserves_exact_properties_and_settles_then_releases_its_real_session() {
    let source = Source::new();
    let inode = std::fs::metadata(source.properties()).unwrap();
    let baseline = descriptors(inode.dev(), inode.ino());
    let hosted = HostedPlugin::start("hudi");
    let (session, captured) = open(&hosted, &source, "properties-fixture");
    properties_fixture_scope(&captured);
    assert!(
        matches!(
            page(&captured, "overview").blocks[0],
            Block::KeyValues {
                layout: Some(KeyValuesLayout::Metrics),
                tool: None,
                ..
            }
        ),
        "capture metrics remain in the central page"
    );
    assert_eq!(
        captured.overview.source_path,
        source.root.display().to_string()
    );
    assert_eq!(
        fact(page(&captured, "overview"), "Captured member"),
        &Value::text(MEMBER)
    );
    assert!(matches!(
        fact(page(&captured, "overview"), "Table version"),
        Value::Number { .. } | Value::Absent { .. }
    ));
    assert_eq!(
        fact(
            page(&captured, "properties-0"),
            "Total property occurrences"
        ),
        &Value::count(12)
    );
    assert_eq!(
        fact(page(&captured, "overview"), "Declared table type"),
        &Value::text("COPY_ON_WRITE")
    );
    let duplicate = matching_properties(&captured, "prisena.fixture.duplicate");
    assert_eq!(duplicate.len(), 2);
    for (row, original) in duplicate.iter().zip([
        b"prisena.fixture.duplicate=first".as_slice(),
        b"prisena.fixture.duplicate=last".as_slice(),
    ]) {
        let start = SOURCE
            .windows(original.len())
            .position(|window| window == original)
            .unwrap();
        assert_eq!(row[2], Value::count(start as u64));
        assert_eq!(row[3], Value::count((start + original.len()) as u64));
    }
    assert_eq!(
        (&duplicate[0][1], &duplicate[0][4]),
        (&Value::text("first"), &Value::text("Overwritten"))
    );
    assert_eq!(
        (&duplicate[1][1], &duplicate[1][4]),
        (&Value::text("last"), &Value::text("Last occurrence"))
    );
    assert_eq!(
        matching_properties(&captured, "prisena.fixture.continued")[0][1],
        Value::text("onetwo")
    );
    assert_eq!(
        matching_properties(&captured, "prisena.fixture.unicode")[0][1],
        Value::text("数据")
    );
    assert_eq!(raw_bytes(&captured), SOURCE);
    assert!(descriptors(inode.dev(), inode.ino()) > baseline);
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 1);
    hudi_row_operation_catalog(&hosted);
    hudi_preview_links(&captured, false);
    metadata_row_operations_refuse(&hosted, &session);
    release(&hosted, &session);
    released(inode.dev(), inode.ino(), baseline);
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
    assert_eq!(
        raw_bytes(&captured),
        SOURCE,
        "claimed inline evidence remains owned by its result value"
    );
}

#[path = "hudi_cow_process_probes.rs"]
mod cow_recipe;
