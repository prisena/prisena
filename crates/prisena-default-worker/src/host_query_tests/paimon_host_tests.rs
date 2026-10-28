//! Submitted Open Jobs and retained projections over real official-writer metadata.
use super::*;
use prisena_model::document::{
    Block, DocumentPageResultV1, LinkTarget, OpenDocumentResultV1, Page, PageDescriptor, Value,
};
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
fn row<'a>(page: &'a Page, label: &str) -> &'a prisena_model::document::KeyValueRow {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::KeyValues { rows, .. } => rows.iter().find(|row| row.label == label),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {label}"))
}

fn value<'a>(page: &'a Page, label: &str) -> &'a Value {
    &row(page, label).value
}

/// A linked figure's reading: the words its way in draws.
fn figure(page: &Page, label: &str) -> String {
    match value(page, label) {
        Value::Link { label, .. } => label.clone(),
        other => panic!("{label} is a linked figure, not {other:?}"),
    }
}

/// Each held data file's footer link and the physical records its Data file
/// page declares, in the Data files page's order.
fn footers(hosted: &HostedPlugin, session: &str) -> Vec<(PageDescriptor, u64)> {
    let files = projected(hosted, session, json!({"section":"files"}));
    let records = files
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .filter_map(|row| match row.first() {
            Some(Value::Link {
                target: LinkTarget::DeferredPage { page },
                ..
            }) => Some(page.load.request.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    records
        .into_iter()
        .filter_map(|record| {
            let detail = projected(hosted, session, record);
            let footer = detail.actions.iter().find_map(|action| match action {
                Value::Link {
                    label,
                    target: LinkTarget::DeferredPage { page },
                    ..
                } if label == "Parquet footer" => Some((**page).clone()),
                _ => None,
            })?;
            let Value::Number { value: records, .. } =
                value(&detail, "Raw physical-record declaration")
            else {
                panic!("a held data file declares its physical records");
            };
            Some((footer, *records as u64))
        })
        .collect()
}

#[cfg(target_os = "macos")]
pub(super) fn source_fds(root: &Path) -> usize {
    use std::os::unix::ffi::OsStrExt;
    let mut descriptors = [libc::proc_fdinfo {
        proc_fd: -1,
        proc_fdtype: 0,
    }; 512];
    let bytes = unsafe {
        libc::proc_pidinfo(
            std::process::id() as i32,
            libc::PROC_PIDLISTFDS,
            0,
            descriptors.as_mut_ptr().cast(),
            std::mem::size_of_val(&descriptors) as i32,
        )
    };
    assert!(
        bytes > 0 && (bytes as usize) < std::mem::size_of_val(&descriptors),
        "complete bounded descriptor inventory"
    );
    let mut count = 0;
    for descriptor in descriptors
        .iter()
        .take(bytes as usize / std::mem::size_of::<libc::proc_fdinfo>())
    {
        if descriptor.proc_fdtype != libc::PROX_FDTYPE_VNODE as u32 {
            continue;
        }
        let mut path = [0_i8; libc::MAXPATHLEN as usize];
        if unsafe { libc::fcntl(descriptor.proc_fd, libc::F_GETPATH, path.as_mut_ptr()) } != 0 {
            continue;
        }
        let path = unsafe { std::ffi::CStr::from_ptr(path.as_ptr()) }.to_bytes();
        let prefix = root.as_os_str().as_bytes();
        if path.starts_with(prefix)
            && (path.len() == prefix.len() || path.get(prefix.len()) == Some(&b'/'))
        {
            count += 1;
        }
    }
    count
}
#[cfg(not(target_os = "macos"))]
pub(super) fn source_fds(_: &Path) -> usize {
    0
}

fn assert_paimon_preview_functions(hosted: &HostedPlugin) {
    let mut functions = hosted.functions.clone();
    functions.sort();
    let mut expected = vec![
        "paimon.open",
        "paimon.page",
        "paimon.physical",
        "paimon.preview",
        "paimon.recognize",
    ];
    if cfg!(feature = "query") {
        expected.insert(4, "paimon.query");
    }
    assert_eq!(functions, expected);
    assert_eq!(hosted.live_reads, ["paimon.physical", "paimon.preview"]);
}

// The same actual Session Job/claim protocol as HostedPlugin::live_read, with
// Rows validation before acknowledgement. No parent ledger/Task/issuer is made.
fn claimed_child_preview_window(
    hosted: &HostedPlugin,
    session: &str,
    offset: u64,
    limit: u64,
) -> (
    prisena_model::document::DocumentRowsHeaderV1,
    datafusion::arrow::datatypes::SchemaRef,
    Vec<RecordBatch>,
) {
    let job = hosted
        .workbench
        .submit_job(
            "paimon.preview.v1",
            &FormatJobTarget::Session {
                session_handle: session.into(),
            },
            PrivateFormatPayload::new(
                serde_json::to_vec(&json!({"request": {}, "offset": offset, "limit": limit}))
                    .unwrap(),
            )
            .unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    assert!(result.query_run.is_none());
    let (header, schema, batches) = decode_frame(&result.private_result);
    let header: prisena_model::document::DocumentRowsHeaderV1 =
        serde_json::from_value(header).unwrap();
    header.validate().unwrap();
    assert!(header.unavailable.is_none());
    assert!(!header.byte_limited);
    assert_eq!(header.offset, offset);
    assert_eq!(header.limit, limit);
    assert_eq!(header.columns.len(), schema.fields().len());
    assert_eq!(header.captured_columns, schema.fields().len() as u64);
    assert_eq!(header.total_columns, schema.fields().len() as u64);
    assert_eq!(
        header.retained_rows,
        batches.iter().map(RecordBatch::num_rows).sum::<usize>() as u64
    );
    hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap();
    assert_eq!(
        hosted.workbench.ownership_snapshot().fetched_result_bytes,
        0
    );
    (header, schema, batches)
}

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
#[ignore = "needs a built paimon-development Worker; exercises real confined process supervision"]
fn paimon_spawned_confined_metadata_navigation_retention_refusal_and_recovery() {
    let _serialized = super::spawned_worker::one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn("paimon");
    assert_paimon_preview_functions(&hosted);
    for (profile, active) in [("append", 2), ("pk_mor", 4), ("pk_dv", 3)] {
        let source = Source::new(profile);
        let (session, _) = open(&hosted, &source, profile).unwrap();
        let overview = projected(&hosted, &session, json!({}));
        assert_eq!(figure(&overview, "Data files"), active.to_string());
        for section in ["schema", "snapshot", "manifests", "files", "index", "raw"] {
            projected(&hosted, &session, json!({"section":section}));
        }
        let (header, schema, batches) = claimed_child_preview_window(&hosted, &session, 1, 2);
        assert_eq!(header.total, Some(4));
        assert_eq!(header.retained_rows, 2);
        assert_eq!(
            schema
                .fields()
                .iter()
                .map(|field| field.name().as_str())
                .collect::<Vec<_>>(),
            ["id", "value"]
        );
        assert_eq!(
            schema.field(0).data_type(),
            &datafusion::arrow::datatypes::DataType::Int32
        );
        assert_eq!(
            schema.field(1).data_type(),
            &datafusion::arrow::datatypes::DataType::Utf8
        );
        let mut actual = Vec::new();
        for batch in &batches {
            use datafusion::arrow::array::{Array, Int32Array, StringArray};
            let ids = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int32Array>()
                .unwrap();
            let values = batch
                .column(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            for row in 0..batch.num_rows() {
                assert!(!ids.is_null(row) && !values.is_null(row));
                actual.push((ids.value(row), values.value(row).to_owned()));
            }
        }
        // Append emits the two original files in complete-identity filename
        // order: 22188... (2:b,3:c), then 2fc59... (1:a,2:b). Preview is not SQL
        // ORDER BY id. PK/DV logical cache output is ordered by its sole key.
        let expected = if profile == "append" {
            vec![(3, "c".to_owned()), (1, "a".to_owned())]
        } else {
            vec![(2, "b2".to_owned()), (3, "c2".to_owned())]
        };
        assert_eq!(actual, expected);
        // Every held data file's footer, read by the confined Worker.
        let held = footers(&hosted, &session);
        assert_eq!(held.len(), active);
        for (descriptor, records) in &held {
            let bytes = hosted
                .live_read(
                    "paimon.physical.v1",
                    &session,
                    descriptor.load.request.clone(),
                )
                .unwrap();
            super::spawned_worker::table_rows::assert_data_file_page(&bytes, *records);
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

#[path = "paimon_footer_host_tests.rs"]
mod footer_host_tests;

// An append data file's own rows, and every append row's file (S6e).
#[path = "paimon_file_preview_tests.rs"]
mod file_preview_tests;

#[cfg(feature = "query")]
#[path = "paimon_query_tests.rs"]
mod query_tests;
