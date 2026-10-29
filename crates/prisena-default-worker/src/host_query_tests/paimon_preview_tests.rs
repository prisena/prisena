//! UNCOMPILED/UNRUN ordinary Preview candidate cohort. Same native Paimon Open/classifier/
//! Fn4/read fences and actual Host Jobs; no fabricated issuer/Task/member IDs.
//! Compiled policy is tested as source configuration, not allocator qualification.
use super::*;
use prisena_format_worker_runtime::LocalExecutionResourceProfile;
use prisena_plugin_paimon::{PrivatePkTestEvent, PrivatePreviewObservation};
use prisena_plugin_sdk::adapter::LocalLiveReadProfile;
use prisena_plugin_sdk::session_admission::SessionAdmission;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize};
use std::sync::{Condvar, Mutex};

type FileObserver = Arc<dyn Fn(PrivatePkTestEvent) + Send + Sync>;
fn ordinary_profile() -> LocalLiveReadProfile {
    prisena_plugin_paimon::create(Arc::new(SessionAdmission::default()))
        .local_live_read_profile("paimon.preview.v1")
        .unwrap()
}
struct Entered(
    Mutex<Vec<PrivatePreviewObservation>>,
    LocalExecutionResourceProfile,
);
impl Entered {
    fn new() -> Arc<Self> {
        Arc::new(Self(
            Mutex::new(Vec::with_capacity(16)),
            ordinary_profile().resources,
        ))
    }
    fn observer(self: &Arc<Self>) -> Arc<dyn Fn(PrivatePreviewObservation) + Send + Sync> {
        let target = self.clone();
        Arc::new(move |entry| {
            assert_eq!(entry.account.profile(), target.1);
            let mut entries = target.0.lock().unwrap();
            assert!(entries.len() < 16, "caller-paid fixed observation capacity");
            entries.push(entry);
        })
    }
    fn retired(&self) {
        let entries = self.0.lock().unwrap();
        assert!(
            !entries.is_empty(),
            "the actual compiled-local callback must run"
        );
        for entry in entries.iter() {
            let usage = entry.account.usage();
            assert_eq!((usage.reserved, usage.registrations), (0, 0), "{usage:?}");
            assert!(!usage.fault && !usage.overcommitted, "{usage:?}");
            assert!(
                entry.task.upgrade().is_none(),
                "actual Task must retire before terminal"
            );
            assert!(
                entry.pool.upgrade().is_none(),
                "actual pool must retire before terminal"
            );
        }
    }
}
fn hosted_preview(
    entered: &Arc<Entered>,
    eofs: Option<FileObserver>,
) -> (HostedPlugin, Arc<QueryMemoryLedger>) {
    let ordinary = prisena_plugin_paimon::create(Arc::new(SessionAdmission::default()));
    assert_eq!(
        ordinary.local_live_read_profile("paimon.preview.v1"),
        Some(ordinary_profile())
    );
    assert!(
        prisena_plugin_paimon::MANIFEST
            .functions
            .iter()
            .any(|f| f.id == "paimon.preview")
    );
    let native = prisena_plugin_paimon::create_with_preview_observer_for_tests(
        Arc::new(SessionAdmission::default()),
        Some(entered.observer()),
        eofs,
    );
    assert_eq!(native.local_live_read_profile("paimon.query.v1"), None);
    let manifest = &prisena_plugin_paimon::MANIFEST;
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), native, Some(manifest)).unwrap();
    let ledger = assembly.runtime_adapter().query_memory_ledger().unwrap();
    let hosted = HostedPlugin::serve("paimon", manifest.provider_id(), assembly, None);
    assert_eq!(hosted.live_reads, ["paimon.physical", "paimon.preview"]);
    assert!(hosted.describes_function("paimon.query"));
    (hosted, ledger)
}
fn submit(hosted: &HostedPlugin, session: &str, offset: u64, limit: u64) -> String {
    hosted
        .workbench
        .submit_job(
            "paimon.preview.v1",
            &FormatJobTarget::Session {
                session_handle: session.into(),
            },
            PrivateFormatPayload::new(
                serde_json::to_vec(&json!({"request":{},"offset":offset,"limit":limit})).unwrap(),
            )
            .unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap()
}
fn payload_usage(hosted: &HostedPlugin) -> (u64, u64) {
    // A real current resource report; reapplying the identical policy is not a
    // synthetic ledger. It changes no frozen dispatched Job policy/profile.
    let reply = hosted
        .connection
        .apply_worker_job_settings(1, WorkerJobSettingsV1::default())
        .unwrap();
    let report = reply.resources.unwrap();
    let used = |name| {
        report
            .usage
            .iter()
            .find(|r| r.scope.as_deref() == Some("worker") && r.resource.as_deref() == Some(name))
            .unwrap()
            .in_use
    };
    (
        used("owned-payload-memory-bytes"),
        used("owned-payload-operations"),
    )
}
fn wait_payload_zero(hosted: &HostedPlugin) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if payload_usage(hosted) == (0, 0) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "actual encoded owner did not retire after claim/ack"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn claimed_preview(
    hosted: &HostedPlugin,
    ledger: &QueryMemoryLedger,
    entered: &Entered,
    session: &str,
    offset: u64,
    limit: u64,
) -> (
    JsonValue,
    Vec<Vec<JsonValue>>,
    Vec<(String, prisena_model::document::ValueKind)>,
) {
    wait_payload_zero(hosted);
    let job = submit(hosted, session, offset, limit);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    entered.retired(); // Before fetching: durable bytes cannot retain source P/W.
    zero(ledger);
    let usage = payload_usage(hosted);
    assert!(
        usage.0 > 0 && usage.1 > 0,
        "current nominal result remains paid until claim/ack"
    );
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    assert!(result.query_run.is_none());
    let (header, schema, batches) = decode_frame(&result.private_result);
    assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
    assert_eq!(schema.fields().len(), 2);
    // Each read column as a Rows hint states it.
    let columns = schema
        .fields()
        .iter()
        .map(|field| {
            (
                field.name().clone(),
                prisena_plugin_sdk::document_support::hint_kind(
                    prisena_model::DataTypeFamily::of_arrow(field.data_type()),
                ),
            )
        })
        .collect();
    assert_eq!(
        header["retainedRows"],
        batches.iter().map(RecordBatch::num_rows).sum::<usize>()
    );
    assert_eq!(header["limit"], limit);
    let actual = rows(&batches);
    hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap();
    wait_payload_zero(hosted);
    assert_eq!(
        hosted.workbench.ownership_snapshot().fetched_result_bytes,
        0
    );
    (header, actual, columns)
}
fn release(hosted: &HostedPlugin, source: &Source, session: &str) {
    let references = hosted
        .workbench
        .session_presentation(session)
        .unwrap()
        .run_references;
    for _ in 0..references {
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::Run)
            .unwrap();
    }
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    #[cfg(target_os = "macos")]
    {
        let deadline = Instant::now() + Duration::from_secs(10);
        while probe::source_fds(&source.0) != 0 {
            assert!(
                Instant::now() < deadline,
                "source FDs must retire asynchronously"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
fn standard_literal(table: &str, snapshot: i64, literal: &[(i32, &str)]) {
    let oracle: JsonValue = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/paimon-standard-v1/METADATA_ORACLE.json"
    )))
    .unwrap();
    let case = oracle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["table"] == table && c["snapshotId"] == snapshot)
        .unwrap();
    assert_eq!(case["literalRowsPassed"], true);
    assert_eq!(case["logicalRows"], json!(want(literal)));
}
fn want(literal: &[(i32, &str)]) -> Vec<Vec<JsonValue>> {
    literal
        .iter()
        .map(|(n, s)| vec![json!(n), json!(s)])
        .collect()
}
fn selected_empty(table: &str, snapshot: i64) -> Source {
    let oracle: JsonValue = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/paimon-p5-empty-rowkind-v1/literal-expectations.json"
    )))
    .unwrap();
    let case = oracle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["actualTable"] == table && c["snapshotId"] == snapshot)
        .unwrap();
    assert_eq!(case["literalRows"], json!([]));
    assert_eq!(case["officialObservation"]["literalPassed"], true);
    let source = Source::from_corpus("paimon-p5-empty-rowkind-v1", &format!("tables/{table}"));
    for child in std::fs::read_dir(source.0.join("snapshot")).unwrap() {
        let child = child.unwrap();
        let name = child.file_name();
        let name = name.to_str().unwrap();
        if let Some(id) = name.strip_prefix("snapshot-")
            && id.parse::<i64>().unwrap() > snapshot
        {
            std::fs::remove_file(child.path()).unwrap();
        }
    }
    source
}
fn no_snapshot(table: &str) -> Source {
    let source = Source::new(table);
    for name in ["manifest", "snapshot", "bucket-0", "index"] {
        let p = source.0.join(name);
        if p.exists() {
            std::fs::remove_dir_all(p).unwrap();
        }
    }
    // Derived absence, not an official Java observation or fake Snapshot0.
    assert_eq!(
        std::fs::read(source.0.join("schema/schema-0")).unwrap(),
        std::fs::read(fixture(&format!(
            "paimon-standard-v1/{table}/schema/schema-0"
        )))
        .unwrap()
    );
    source
}
#[test]
fn private_preview_current_jobs_share_append_mor_dv_and_typed_measured_empty_semantics() {
    let append = [(1, "a"), (2, "b"), (2, "b"), (3, "c")];
    let pk = [(1, "a"), (2, "b2"), (3, "c2"), (4, "d")];
    for (table, snapshot, literal) in [
        ("append", 2, &append),
        ("pk_mor", 4, &pk),
        ("pk_dv", 8, &pk),
    ] {
        standard_literal(table, snapshot, literal);
        let source = Source::new(table);
        let entered = Entered::new();
        let (hosted, ledger) = hosted_preview(&entered, None);
        let (session, opened) = open(&hosted, &source, "preview-standard").unwrap();
        let (header, actual, columns) =
            claimed_preview(&hosted, &ledger, &entered, &session, 0, 100);
        // The landing page's Rows block named these very columns before the
        // read, each of the kind Preview reads it as (D23).
        let hint = opened.document.pages[0]
            .blocks
            .iter()
            .find_map(|block| match block {
                prisena_model::document::Block::Rows { columns_hint, .. } => columns_hint.as_ref(),
                _ => None,
            })
            .expect("the landing Rows block hints its columns");
        assert_eq!(
            hint.iter()
                .map(|column| (column.id.clone(), column.kind))
                .collect::<Vec<_>>(),
            columns
        );
        assert_eq!(header["total"], 4);
        assert_eq!(canonical(actual), canonical(want(literal)));
        assert_eq!(
            result_rows(&claimed(
                &hosted,
                &ledger,
                &session,
                "SELECT COUNT(*) FROM data",
                "off"
            )),
            vec![vec![json!(4)]]
        );
        release(&hosted, &source, &session);
    }
    for (table, snapshot, files, raw_rows) in [
        ("mor_all_delete", 2, 2, 4),
        ("dv_all_delete", 4, 0, 0),
        ("dv_api_compact_fullmask", 3, 1, 2),
    ] {
        let source = selected_empty(table, snapshot);
        let entered = Entered::new();
        let eofs = Arc::new(Eofs::default());
        let (hosted, ledger) = hosted_preview(&entered, Some(eofs.observer()));
        let (session, _) = open(&hosted, &source, "preview-empty-some").unwrap();
        assert_eq!(
            figure(&projected(&hosted, &session, json!({})), "Snapshot"),
            snapshot.to_string()
        );
        let (header, actual, _) = claimed_preview(&hosted, &ledger, &entered, &session, 0, 100);
        assert_eq!(header["total"], 0);
        assert!(actual.is_empty());
        assert_eq!(eofs.files.load(Ordering::SeqCst), files);
        assert_eq!(eofs.rows.load(Ordering::SeqCst), raw_rows);
        for file in 0..16 {
            assert_eq!(
                eofs.per_file[file].load(Ordering::SeqCst),
                usize::from(file < files)
            );
        }
        release(&hosted, &source, &session);
    }
    for table in ["append", "pk_mor", "pk_dv"] {
        let source = no_snapshot(table);
        let entered = Entered::new();
        let (hosted, ledger) = hosted_preview(&entered, None);
        let (session, _) = open(&hosted, &source, "preview-none").unwrap();
        assert!(matches!(
            value(&projected(&hosted, &session, json!({})), "Snapshot"),
            Value::Absent { .. }
        ));
        let (header, actual, _) = claimed_preview(&hosted, &ledger, &entered, &session, 0, 100);
        assert_eq!(header["total"], 0);
        assert!(actual.is_empty());
        release(&hosted, &source, &session);
    }
    // Derived schema-only None, not a new official Java observation. The
    // original typed schema/field IDs stay intact; both logical fields become
    // partition fields. Metadata admission must not imply physical projection.
    let source = no_snapshot("append");
    let path = source.0.join("schema/schema-0");
    let mut schema: JsonValue = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    schema["partitionKeys"] = json!(["id", "value"]);
    std::fs::write(path, serde_json::to_vec(&schema).unwrap()).unwrap();
    let entered = Entered::new();
    let eofs = Arc::new(Eofs::default());
    let (hosted, ledger) = hosted_preview(&entered, Some(eofs.observer()));
    let (session, _) = open(&hosted, &source, "preview-all-partition-none").unwrap();
    let page = projected(&hosted, &session, json!({}));
    assert!(matches!(value(&page, "Snapshot"), Value::Absent { .. }));
    assert!(matches!(value(&page, "Preview"), Value::Absent { .. }));
    assert!(
        !page
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Rows { .. }))
    );
    let job = submit(&hosted, &session, 0, 100);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("unsupported"));
    assert!(terminal.result.is_none());
    entered.retired();
    assert_eq!(
        entered
            .0
            .lock()
            .unwrap()
            .last()
            .unwrap()
            .account
            .usage()
            .peak,
        0,
        "profile refusal must precede original P/W and source producer construction"
    );
    assert_eq!(eofs.files.load(Ordering::SeqCst), 0);
    assert_eq!(eofs.rows.load(Ordering::SeqCst), 0);
    zero(&ledger);
    wait_payload_zero(&hosted);
    release(&hosted, &source, &session);
}
#[derive(Default)]
struct Eofs {
    files: AtomicUsize,
    rows: AtomicU64,
    per_file: [AtomicUsize; 16],
}
impl Eofs {
    fn observer(self: &Arc<Self>) -> FileObserver {
        let target = self.clone();
        Arc::new(move |event| {
            if let PrivatePkTestEvent::FileEof { file, actual_rows } = event {
                assert!(file < 16);
                target.per_file[file].fetch_add(1, Ordering::SeqCst);
                target.files.fetch_add(1, Ordering::SeqCst);
                target.rows.fetch_add(actual_rows, Ordering::SeqCst);
            }
        })
    }
}
#[test]
fn private_preview_window_and_beyond_eof_still_read_all_pk_files_then_unrepresentable_offset_refuses()
 {
    let source = Source::new("pk_mor");
    let entered = Entered::new();
    let eofs = Arc::new(Eofs::default());
    let (hosted, ledger) = hosted_preview(&entered, Some(eofs.observer()));
    let (session, _) = open(&hosted, &source, "preview-window").unwrap();
    for (offset, limit, literal) in [
        (0, 100, vec![(1, "a"), (2, "b2"), (3, "c2"), (4, "d")]),
        (1, 2, vec![(2, "b2"), (3, "c2")]),
        (99, 1, vec![]),
    ] {
        let before = (
            eofs.files.load(Ordering::SeqCst),
            eofs.rows.load(Ordering::SeqCst),
        );
        let files_before = eofs.per_file.each_ref().map(|n| n.load(Ordering::SeqCst));
        let (header, actual, _) =
            claimed_preview(&hosted, &ledger, &entered, &session, offset, limit);
        assert_eq!(header["total"], 4);
        assert_eq!(header["offset"], offset.min(4));
        assert_eq!(actual, want(&literal));
        assert_eq!(eofs.files.load(Ordering::SeqCst) - before.0, 4);
        assert_eq!(eofs.rows.load(Ordering::SeqCst) - before.1, 7);
        for (file, previous) in files_before.into_iter().enumerate() {
            assert_eq!(
                eofs.per_file[file].load(Ordering::SeqCst) - previous,
                usize::from(file < 4)
            );
        }
    }
    let before = eofs.files.load(Ordering::SeqCst);
    let job = submit(&hosted, &session, u64::MAX, 1);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed);
    assert_eq!(failure_code(&terminal).as_deref(), Some("invalidDocument"));
    assert!(terminal.result.is_none());
    assert_eq!(eofs.files.load(Ordering::SeqCst), before);
    entered.retired();
    wait_payload_zero(&hosted);
    release(&hosted, &source, &session);
}
struct Pause {
    armed: AtomicBool,
    measured: AtomicU64,
    state: Mutex<(bool, bool)>,
    changed: Condvar,
}
impl Pause {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            armed: AtomicBool::new(true),
            measured: AtomicU64::new(0),
            state: Mutex::new((false, false)),
            changed: Condvar::new(),
        })
    }
    fn observer(self: &Arc<Self>) -> FileObserver {
        let target = self.clone();
        Arc::new(move |event| {
            let PrivatePkTestEvent::FileEof { actual_rows, .. } = event else {
                return;
            };
            if !target.armed.swap(false, Ordering::SeqCst) {
                return;
            }
            target.measured.store(actual_rows, Ordering::SeqCst);
            let mut s = target.state.lock().unwrap();
            s.0 = true;
            target.changed.notify_all();
            while !s.1 {
                s = target.changed.wait(s).unwrap();
            }
        })
    }
    fn wait(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut s = self.state.lock().unwrap();
        while !s.0 {
            let now = Instant::now();
            assert!(now < deadline, "no actual partial-file EOF");
            s = self.changed.wait_timeout(s, deadline - now).unwrap().0;
        }
    }
    fn release(&self) {
        self.state.lock().unwrap().1 = true;
        self.changed.notify_all();
    }
}
struct Unblock(Arc<Pause>);
impl Drop for Unblock {
    fn drop(&mut self) {
        self.0.release();
    }
}
#[test]
fn private_preview_partial_cancel_discards_then_same_worker_recovers_and_releases_owned_result() {
    let source = Source::new("pk_mor");
    let pause = Pause::new();
    let entered = Entered::new();
    let (hosted, ledger) = hosted_preview(&entered, Some(pause.observer()));
    let _unblock = Unblock(pause.clone());
    let (session, _) = open(&hosted, &source, "preview-cancel").unwrap();
    let job = submit(&hosted, &session, 0, 1);
    pause.wait();
    assert!((1..7).contains(&pause.measured.load(Ordering::SeqCst)));
    assert!(entered.0.lock().unwrap()[0].account.usage().reserved > 0);
    hosted.workbench.cancel_job(&job).unwrap();
    pause.release();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
    assert!(terminal.result.is_none());
    entered.retired();
    zero(&ledger);
    wait_payload_zero(&hosted);
    let (header, actual, _) = claimed_preview(&hosted, &ledger, &entered, &session, 0, 100);
    assert_eq!(header["total"], 4);
    assert_eq!(
        canonical(actual),
        canonical(want(&[(1, "a"), (2, "b2"), (3, "c2"), (4, "d")]))
    );
    release(&hosted, &source, &session);
}
#[test]
fn private_preview_late_required_change_never_mints_rows_and_fresh_open_recovers() {
    let source = Source::new("pk_mor");
    let path = source
        .0
        .join("bucket-0/data-e22d8e90-96bc-4ad5-8f77-68f78c8394af-0.parquet");
    let armed = Arc::new(AtomicBool::new(true));
    let flag = armed.clone();
    let eofs = Arc::new(AtomicUsize::new(0));
    let seen = eofs.clone();
    let observer: FileObserver = Arc::new(move |event| {
        if let PrivatePkTestEvent::FileEof { .. } = event
            && seen.fetch_add(1, Ordering::SeqCst) == 3
            && flag.swap(false, Ordering::SeqCst)
        {
            let mut bytes = std::fs::read(&path).unwrap();
            bytes[0] ^= 1;
            std::fs::write(&path, bytes).unwrap();
        }
    });
    let entered = Entered::new();
    let (hosted, ledger) = hosted_preview(&entered, Some(observer));
    let (session, _) = open(&hosted, &source, "preview-late-change").unwrap();
    let job = submit(&hosted, &session, 0, 1);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(eofs.load(Ordering::SeqCst), 4);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    assert!(terminal.result.is_none());
    entered.retired();
    wait_payload_zero(&hosted);
    release(&hosted, &source, &session);
    let healthy = Source::new("pk_mor");
    let (next, _) = open(&hosted, &healthy, "preview-late-recovery").unwrap();
    let (header, actual, _) = claimed_preview(&hosted, &ledger, &entered, &next, 0, 100);
    assert_eq!(header["total"], 4);
    assert_eq!(
        canonical(actual),
        canonical(want(&[(1, "a"), (2, "b2"), (3, "c2"), (4, "d")]))
    );
    release(&hosted, &healthy, &next);
}
