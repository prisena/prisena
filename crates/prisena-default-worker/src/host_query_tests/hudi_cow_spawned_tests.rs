//! One actual post-Seatbelt COW metadata recipe over an original bound ZIP.
//! No observer, row decoder or synthetic source/payment constructor is invoked
//! by this Open/source gate. Declared Preview/Query have separate row gates.
use super::*;
use crate::host_query_tests::spawned_worker;
use prisena_format_plugin_contract::worker_diagnostics::Kind;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

struct OfficialSource {
    source: Source,
    _outer: Source,
    binding: serde_json::Value,
}
fn bounded_snapshot(path: &Path, maximum: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .unwrap()
        .take(u64::try_from(maximum).unwrap().checked_add(1).unwrap())
        .read_to_end(&mut bytes)
        .unwrap();
    assert!(
        bytes.len() <= maximum,
        "fixture snapshot exceeds its hard bound"
    );
    bytes
}
fn official_source() -> OfficialSource {
    let binding: serde_json::Value = serde_json::from_str(include_str!(
        "../../../prisena-hudi/checks/cow_selection/FIXTURE_PROVENANCE.json"
    ))
    .unwrap();
    let table = binding["fixtures"]
        .as_array()
        .unwrap()
        .iter()
        .find(|table| table["table"] == "v6_nonpartitioned")
        .unwrap()
        .clone();
    let upstream = PathBuf::from(
        std::env::var_os("PRISENA_HUDI_UPSTREAM_ROOT")
            .expect("select the exact inventoried hudi-rs archive root"),
    );
    let archive = upstream.join(table["archive"].as_str().unwrap());
    let archive_bytes = bounded_snapshot(&archive, 2 * 1024 * 1024);
    assert_eq!(
        format!("{:x}", Sha256::digest(&archive_bytes)),
        table["archiveSha256"].as_str().unwrap()
    );
    let outer = Source::new();
    std::fs::remove_dir_all(outer.root.join(".hoodie")).unwrap();
    std::fs::set_permissions(&outer.root, std::fs::Permissions::from_mode(0o700)).unwrap();
    let verified_archive = outer.root.join("verified-original.zip");
    let mut copy = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&verified_archive)
        .unwrap();
    copy.write_all(&archive_bytes).unwrap();
    drop(copy);
    assert!(
        std::process::Command::new("/usr/bin/ditto")
            .arg("-xk")
            .arg(&verified_archive)
            .arg(&outer.root)
            .status()
            .unwrap()
            .success()
    );
    let source = Source {
        root: outer.root.join("v6_nonpartitioned").canonicalize().unwrap(),
    };
    let mut expected = BTreeSet::new();
    for entry in table["entries"].as_array().unwrap() {
        let relative = entry["path"].as_str().unwrap().trim_end_matches('/');
        expected.insert(relative.to_owned());
        let path = source.root.join(relative);
        let metadata = std::fs::symlink_metadata(&path).unwrap();
        if entry["kind"] == "directory" {
            assert!(metadata.is_dir() && !metadata.file_type().is_symlink());
        } else {
            assert!(metadata.is_file() && !metadata.file_type().is_symlink());
            assert_eq!(metadata.len(), entry["bytes"].as_u64().unwrap());
            assert_eq!(
                format!(
                    "{:x}",
                    Sha256::digest(bounded_snapshot(
                        &path,
                        usize::try_from(entry["bytes"].as_u64().unwrap()).unwrap()
                    ))
                ),
                entry["sha256"].as_str().unwrap()
            );
        }
    }
    let mut observed = BTreeSet::new();
    let mut queue = vec![source.root.clone()];
    while let Some(directory) = queue.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            let metadata = std::fs::symlink_metadata(&path).unwrap();
            assert!(!metadata.file_type().is_symlink());
            assert!(observed.len() < expected.len(), "extra extracted member");
            observed.insert(
                path.strip_prefix(&source.root)
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .to_owned(),
            );
            if metadata.is_dir() {
                queue.push(path);
            } else {
                assert!(metadata.is_file());
            }
        }
    }
    assert_eq!(
        observed, expected,
        "the original table has no omitted/extra member"
    );
    OfficialSource {
        source,
        _outer: outer,
        binding: table,
    }
}
impl OfficialSource {
    fn selected(&self) -> &str {
        let paths = self.binding["expectedSelected"].as_array().unwrap();
        assert_eq!(paths.len(), 1);
        paths[0].as_str().unwrap()
    }
    fn assert_recipe(&self, open: &OpenDocumentResultV1) {
        let latest = self.binding["expectedLatest"].as_str().unwrap();
        let selected = self.selected();
        let entry = self.binding["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["path"] == selected)
            .unwrap();
        assert!(
            open.overview
                .source_revision
                .starts_with("hudi-cow-recipe-sha256:")
        );
        let recipe = page(open, "cow-recipe");
        assert_eq!(
            fact(recipe, "Completed requested instant"),
            &Value::text(latest)
        );
        assert_eq!(fact(recipe, "Selected held base members"), &Value::count(1));
        assert_eq!(
            fact(recipe, "Complete physical inventory entries"),
            &Value::count(self.binding["entries"].as_array().unwrap().len() as u64)
        );
        assert_eq!(
            fact(recipe, "Archive namespace"),
            &Value::text(".hoodie/archived: observed empty and Required")
        );
        let rows = recipe
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Table { rows, .. } => Some(rows),
                _ => None,
            })
            .unwrap();
        assert_eq!(
            rows,
            &vec![vec![
                Value::text(selected),
                Value::bytes(entry["bytes"].as_u64().unwrap()),
                Value::text(latest),
            ]]
        );
        assert!(open.overview.query_columns.is_empty() && open.overview.query_tables.is_empty());
        hudi_preview_links(open, true);
        assert!(matches!(
            fact(page(open, "overview"), "Snapshot"),
            Value::Absent { .. }
        ));
        assert!(matches!(
            fact(recipe, "Schema and rows"),
            Value::Absent { .. }
        ));
        assert!(
            open.overview
                .warnings
                .iter()
                .any(|warning| warning.contains("Frozen v6 COW")
                    && warning.contains("Open does not read Parquet rows")
                    && warning.contains("Preview and Query validate independently"))
        );
    }
}

#[derive(Debug, Default)]
struct WorkerFd {
    fd: Option<u32>,
    device: Option<u64>,
    inode: Option<u64>,
    length: Option<u64>,
    kind: String,
    path: Option<PathBuf>,
}
/// Darwin's actual live-child FD identities, not path-only matches or an SDK hook.
fn worker_fds(pid: libc::pid_t) -> Vec<WorkerFd> {
    assert_eq!(unsafe { libc::kill(pid, 0) }, 0);
    let output = std::process::Command::new("/usr/sbin/lsof")
        .args(["-n", "-P", "-a", "-p", &pid.to_string(), "-F0fDinst"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut records = Vec::new();
    let mut current = None::<WorkerFd>;
    for field in output.stdout.split(|byte| *byte == 0) {
        let field = field.strip_prefix(b"\n").unwrap_or(field);
        let Some((&tag, value)) = field.split_first() else {
            continue;
        };
        if tag == b'f' {
            if let Some(record) = current.take() {
                records.push(record);
            }
            current = Some(WorkerFd {
                fd: std::str::from_utf8(value).unwrap().parse().ok(),
                ..Default::default()
            });
        } else if let Some(record) = &mut current {
            let text = || std::str::from_utf8(value).unwrap();
            match tag {
                b'D' => {
                    record.device = text()
                        .strip_prefix("0x")
                        .and_then(|value| u64::from_str_radix(value, 16).ok())
                }
                b'i' => record.inode = text().parse().ok(),
                b's' => record.length = text().parse().ok(),
                b't' => record.kind = text().to_owned(),
                b'n' => record.path = Some(PathBuf::from(std::ffi::OsStr::from_bytes(value))),
                _ => {}
            }
        }
    }
    if let Some(record) = current {
        records.push(record);
    }
    records
}
fn held(
    records: &[WorkerFd],
    metadata: &std::fs::Metadata,
    kind: &str,
    path: Option<&Path>,
) -> usize {
    records
        .iter()
        .filter(|record| {
            record.fd.is_some()
                && record.device == Some(metadata.dev())
                && record.inode == Some(metadata.ino())
                && record.kind == kind
                && (kind != "REG" || record.length == Some(metadata.len()))
                && path.is_none_or(|path| record.path.as_deref() == Some(path))
        })
        .count()
}
fn raw(open: &OpenDocumentResultV1, reason: &str) {
    assert!(
        open.overview
            .source_revision
            .starts_with("hudi-metadata-sha256:")
    );
    assert!(
        !open
            .document
            .pages
            .iter()
            .any(|page| page.id == "cow-recipe")
    );
    assert!(
        matches!(fact(page(open, "overview"), "Frozen COW recipe"), Value::Absent { reason: actual } if actual.contains(reason))
    );
    assert!(open.overview.query_columns.is_empty() && open.overview.query_tables.is_empty());
    hudi_preview_links(open, false);
}
fn recover(
    hosted: &HostedPlugin,
    fixture: &OfficialSource,
    pid: libc::pid_t,
    binary: &Path,
    label: &str,
) {
    let (session, captured) = open(hosted, &fixture.source, label);
    fixture.assert_recipe(&captured);
    let selected = fixture.source.root.join(fixture.selected());
    let metadata = std::fs::metadata(&selected).unwrap();
    assert!(held(&worker_fds(pid), &metadata, "REG", Some(&selected)) > 0);
    release(hosted, &session);
    worker_source_released(pid, &fixture.source.root);
    assert_eq!(spawned_worker::worker_children(binary), vec![pid]);
}
struct RestorePermissions(PathBuf, std::fs::Permissions);
impl Drop for RestorePermissions {
    fn drop(&mut self) {
        let _ = std::fs::set_permissions(&self.0, self.1.clone());
    }
}

#[test]
#[ignore = "requires exact hudi-development Worker and PRISENA_HUDI_UPSTREAM_ROOT; actual confined original-ZIP COW Open recipe/source-FDs; row operations verified separately"]
fn hudi_cow_spawned_worker_binds_original_selected_members_refuses_and_recovers() {
    let _serialized = spawned_worker::one_spawned_worker_at_a_time();
    let fixture = official_source();
    let outside = Source::new();
    // This starts the ordinary production factory in the actual Worker process.
    // No create_with_capture_observer, barrier or test-only adapter is invoked.
    let hosted = HostedPlugin::spawn("hudi");
    let binary = spawned_worker::worker_binary();
    let children = spawned_worker::worker_children(&binary);
    assert_eq!(children.len(), 1);
    let pid = children[0];
    let endpoint = hosted.connection.diagnostic_endpoint().unwrap();
    assert!(endpoint.set_generation(1));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if endpoint
            .drain()
            .iter()
            .any(|packet| packet.kind == Kind::Ready)
        {
            break;
        }
        assert!(Instant::now() < deadline, "no post-Seatbelt COW Ready");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(endpoint.set_generation(0));
    hudi_row_operation_catalog(&hosted);

    let selected = fixture.source.root.join(fixture.selected());
    let selected_metadata = std::fs::metadata(&selected).unwrap();
    let archive = fixture.source.root.join(".hoodie/archived");
    let (session, captured) = open(&hosted, &fixture.source, "spawned-cow-original");
    fixture.assert_recipe(&captured);
    let fds = worker_fds(pid);
    assert!(held(&fds, &selected_metadata, "REG", Some(&selected)) > 0);
    for entry in fixture.binding["entries"].as_array().unwrap() {
        let path = entry["path"].as_str().unwrap();
        if path.ends_with(".parquet") && path != fixture.selected() {
            let metadata = std::fs::metadata(fixture.source.root.join(path)).unwrap();
            assert_eq!(
                held(&fds, &metadata, "REG", None),
                0,
                "older unselected base is not held at this observation"
            );
        }
    }
    // A later Open must not fall back to the older physical base. The retained
    // inline document is evidence only; this gate does not invoke the separate row operations.
    let backup = outside.root.join("selected-base-backup");
    std::fs::rename(&selected, &backup).unwrap();
    assert!(held(&worker_fds(pid), &selected_metadata, "REG", None) > 0);
    let (missing, missing_document) = open(&hosted, &fixture.source, "spawned-cow-missing-current");
    raw(&missing_document, "selected current base is missing");
    fixture.assert_recipe(&captured);
    release(&hosted, &missing);
    std::fs::rename(&backup, &selected).unwrap();
    let (restored, restored_document) = open(&hosted, &fixture.source, "spawned-cow-restored");
    fixture.assert_recipe(&restored_document);
    assert_ne!(
        captured.overview.source_revision,
        restored_document.overview.source_revision
    );
    release(&hosted, &session);
    release(&hosted, &restored);
    worker_source_released(pid, &fixture.source.root);
    assert_eq!(held(&worker_fds(pid), &selected_metadata, "REG", None), 0);
    fixture.assert_recipe(&captured);

    for variant in ["absent", "wrong-kind", "nonempty", "rollback"] {
        match variant {
            "absent" => std::fs::remove_dir(&archive).unwrap(),
            "wrong-kind" => {
                std::fs::remove_dir(&archive).unwrap();
                std::fs::write(&archive, b"not a directory").unwrap();
            }
            "nonempty" => {
                std::fs::write(archive.join("unqualified.archive"), b"unadmitted history").unwrap()
            }
            "rollback" => std::fs::write(
                fixture
                    .source
                    .root
                    .join(".hoodie/99999999999999999.rollback"),
                b"{}",
            )
            .unwrap(),
            _ => unreachable!(),
        }
        let (id, document) = open(
            &hosted,
            &fixture.source,
            &format!("spawned-cow-raw-{variant}"),
        );
        raw(
            &document,
            match variant {
                "absent" => "was not observed",
                "wrong-kind" => "not a directory",
                "nonempty" => "Archived records",
                "rollback" => "rollback",
                _ => unreachable!(),
            },
        );
        release(&hosted, &id);
        worker_source_released(pid, &fixture.source.root);
        match variant {
            "absent" => std::fs::create_dir(&archive).unwrap(),
            "wrong-kind" => {
                std::fs::remove_file(&archive).unwrap();
                std::fs::create_dir(&archive).unwrap();
            }
            "nonempty" => std::fs::remove_file(archive.join("unqualified.archive")).unwrap(),
            "rollback" => std::fs::remove_file(
                fixture
                    .source
                    .root
                    .join(".hoodie/99999999999999999.rollback"),
            )
            .unwrap(),
            _ => unreachable!(),
        }
        recover(
            &hosted,
            &fixture,
            pid,
            &binary,
            &format!("spawned-cow-raw-recover-{variant}"),
        );
    }
    let restore_mode = RestorePermissions(
        archive.clone(),
        std::fs::metadata(&archive).unwrap().permissions(),
    );
    std::fs::set_permissions(&archive, std::fs::Permissions::from_mode(0o0)).unwrap();
    let job = submit(
        &hosted,
        LocalSourceSelection::TableRoot(&fixture.source.root),
        "spawned-cow-archive-io",
        b"{}",
    );
    failed(&hosted, &job, "sourceUnavailable");
    worker_source_released(pid, &fixture.source.root);
    drop(restore_mode);
    recover(
        &hosted,
        &fixture,
        pid,
        &binary,
        "spawned-cow-archive-io-recovered",
    );

    let unsafe_entry = fixture.source.root.join("unsafe-data-link");
    symlink(outside.properties(), &unsafe_entry).unwrap();
    let job = submit(
        &hosted,
        LocalSourceSelection::TableRoot(&fixture.source.root),
        "spawned-cow-data-unsafe",
        b"{}",
    );
    failed(&hosted, &job, "sourceChanged");
    worker_source_released(pid, &fixture.source.root);
    std::fs::remove_file(&unsafe_entry).unwrap();
    recover(
        &hosted,
        &fixture,
        pid,
        &binary,
        "spawned-cow-data-recovered",
    );
    assert_eq!(held(&worker_fds(pid), &selected_metadata, "REG", None), 0);
    worker_source_released(pid, &outside.root);
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
    assert_eq!(spawned_worker::worker_children(&binary), vec![pid]);
    eprintln!(
        "Hudi COW post-Seatbelt Worker {pid}: original v6_nonpartitioned ZIP, exact selected path/size/T and dev/inode, Required archive, no older-file fallback, four semantic raw controls, archive/data source refusals and same-PID recovery; source FDs zero while alive; Open does not read rows, separate row gates required"
    );
    hosted.workbench.shutdown().unwrap();
    drop(endpoint);
    drop(hosted);
    // Supervised teardown proves reaping; it does not distinguish protocol
    // Shutdown from the supervisor's termination fallback or prove Job P/W zero.
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );
}

// H3 companions exercise real development cancellation on the matched Worker.
#[cfg(all(feature = "query", feature = "query-test-controls"))]
#[path = "hudi_cow_rows_spawned_tests.rs"]
mod rows_gate;
