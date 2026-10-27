//! Observer-backed finite PK tests through normal classifier selection and the
//! same submitted Open/Query Jobs, central Task, Fn4, SDK fences and ledger.
//! In-process tests do not qualify the ordinary closed Worker/native artifact.
use super::*;
use prisena_plugin_paimon::PrivatePkTestEvent;
use prisena_plugin_sdk::session_admission::SessionAdmission;
use serde_json::json;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize};
use std::sync::{Condvar, Mutex};

type PkObserver = Arc<dyn Fn(PrivatePkTestEvent) + Send + Sync>;
const LATER_FILE: &str = "bucket-0/data-e22d8e90-96bc-4ad5-8f77-68f78c8394af-0.parquet";
fn expected() -> Vec<Vec<JsonValue>> {
    vec![
        vec![json!(1), json!("a")],
        vec![json!(2), json!("b2")],
        vec![json!(3), json!("c2")],
        vec![json!(4), json!("d")],
    ]
}
fn reference() {
    let metadata: JsonValue = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/paimon-standard-v1/METADATA_ORACLE.json"
    )))
    .unwrap();
    let case = metadata["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["table"] == "pk_mor" && case["snapshotId"] == 4)
        .unwrap();
    assert_eq!(case["literalRowsPassed"], true);
    assert_eq!(case["logicalRows"], json!(expected()));
    assert_eq!(
        case["officialMetadataActiveFiles"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let physical: JsonValue = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/paimon-pk-oracle-v1/oracle.json"
    )))
    .unwrap();
    let files: Vec<_> = physical["physicalFiles"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|file| file["path"].as_str().unwrap().starts_with("pk_mor/"))
        .collect();
    assert_eq!(files.len(), 4);
    assert_eq!(
        files
            .iter()
            .map(|file| file["rows"].as_array().unwrap().len())
            .sum::<usize>(),
        7
    );
    // Independent Java physical observations, not Rust-derived merge results.
    assert!(
        files
            .iter()
            .flat_map(|file| file["rows"].as_array().unwrap())
            .any(|row| {
                row["values"]["_KEY_id"] == 3
                    && row["values"]["_SEQUENCE_NUMBER"] == 5
                    && row["values"]["_VALUE_KIND"] == 3
            })
    );
}
fn private_hosted(
    observed: &Arc<probe::Probe>,
    after_file: Option<PkObserver>,
) -> (HostedPlugin, Arc<QueryMemoryLedger>) {
    *observed.expected_binding.lock().unwrap() = Some("target.paimon.pk-held.v1");
    let adapter = prisena_plugin_paimon::create_private_pk_for_tests(
        Arc::new(SessionAdmission::default()),
        after_file,
    );
    probe::hosted_with_adapter(observed, adapter)
}
#[derive(Default)]
struct Eofs {
    files: AtomicUsize,
    rows: AtomicU64,
    per_file: [AtomicUsize; 4],
}
impl Eofs {
    fn observer(self: &Arc<Self>) -> PkObserver {
        let target = Arc::clone(self);
        Arc::new(move |event| {
            if let PrivatePkTestEvent::FileEof { file, actual_rows } = event {
                assert!(file < 4);
                target.per_file[file].fetch_add(1, Ordering::SeqCst);
                target.files.fetch_add(1, Ordering::SeqCst);
                target.rows.fetch_add(actual_rows, Ordering::SeqCst);
            }
        })
    }
}
fn assert_query(
    hosted: &HostedPlugin,
    ledger: &QueryMemoryLedger,
    session: &str,
    observations: (&probe::Probe, &Eofs),
    sql: &str,
    metrics: &str,
    expected: (usize, Vec<Vec<JsonValue>>),
) {
    let (observed, eofs) = observations;
    let (expected_source_scans, expected) = expected;
    let before = (
        observed.executions.load(Ordering::SeqCst),
        eofs.files.load(Ordering::SeqCst),
        eofs.rows.load(Ordering::SeqCst),
    );
    let before_per_file = eofs.per_file.each_ref().map(|n| n.load(Ordering::SeqCst));
    let result = claimed(hosted, ledger, session, sql, metrics);
    assert_eq!(
        canonical(result_rows(&result)),
        canonical(expected),
        "{sql} ({metrics})"
    );
    let executions = observed.executions.load(Ordering::SeqCst) - before.0;
    // This counts physical wrapper outputs on the original Task. Optimizer
    // exchanges can fan them out without starting another source producer.
    assert!(
        executions > 0,
        "observed plan must execute on the original Task: {sql} ({metrics})"
    );
    for (file, before) in before_per_file.into_iter().enumerate() {
        assert_eq!(
            eofs.per_file[file].load(Ordering::SeqCst) - before,
            expected_source_scans,
            "complete original file {file}: {sql} ({metrics})"
        );
    }
    assert_eq!(
        eofs.files.load(Ordering::SeqCst) - before.1,
        4 * expected_source_scans,
        "complete original files: {sql} ({metrics})"
    );
    assert_eq!(
        eofs.rows.load(Ordering::SeqCst) - before.2,
        7 * expected_source_scans as u64,
        "measured original physical rows: {sql} ({metrics})"
    );
    observed.retired();
}

#[test]
fn private_pk_current_jobs_merge_all_physical_versions_before_count_filter_projection_and_limit() {
    reference();
    for metrics in ["collect", "off"] {
        let source = Source::new("pk_mor");
        let observed = Arc::new(probe::Probe::default());
        let eofs = Arc::new(Eofs::default());
        let (hosted, ledger) = private_hosted(&observed, Some(eofs.observer()));
        let (session, opened) = open(&hosted, &source, "private-pk-baseline").unwrap();
        assert_eq!(opened.overview.query_columns, ["id", "value"]);
        assert!(
            opened
                .overview
                .source_revision
                .starts_with("rev·paimon-pk-held-v1·")
        );
        // Literal source occurrences in this finite SQL matrix, independent
        // of optimizer output partitioning and the observation wrapper count.
        for (sql, want, expected_source_scans) in [
            ("SELECT * FROM data ORDER BY id", expected(), 1),
            ("SELECT COUNT(*) FROM data", vec![vec![json!(4)]], 1),
            ("SELECT * FROM data WHERE value='b' OR value='c'", vec![], 1),
            (
                "SELECT * FROM data WHERE id=3",
                vec![vec![json!(3), json!("c2")]],
                1,
            ),
            (
                "SELECT * FROM data ORDER BY id LIMIT 2",
                expected()[..2].to_vec(),
                1,
            ),
            ("SELECT * FROM data WHERE value='b' LIMIT 1", vec![], 1),
            (
                "SELECT value FROM data WHERE id=2",
                vec![vec![json!("b2")]],
                1,
            ),
            (
                "SELECT COUNT(*) FROM data a JOIN data b ON a.id=b.id",
                vec![vec![json!(4)]],
                2,
            ),
        ] {
            assert_query(
                &hosted,
                &ledger,
                &session,
                (&observed, &eofs),
                sql,
                metrics,
                (expected_source_scans, want),
            );
        }
        assert_eq!(observed.returned.load(Ordering::SeqCst), 8);
        zero(&ledger);
    }
}

#[test]
fn private_pk_frozen_result_row_bound_slices_after_complete_merge_and_count_still_measures_four() {
    let source = Source::new("pk_mor");
    let observed = Arc::new(probe::Probe::default());
    let eofs = Arc::new(Eofs::default());
    let (hosted, ledger) = private_hosted(&observed, Some(eofs.observer()));
    let (session, _) = open(&hosted, &source, "private-pk-result-bound").unwrap();
    let settings = WorkerJobSettingsV1 {
        result_rows: 1,
        ..Default::default()
    };
    hosted
        .connection
        .apply_worker_job_settings(1, settings)
        .unwrap();
    for (sql, want, total, limited) in [
        (
            "SELECT * FROM data ORDER BY id",
            expected()[..1].to_vec(),
            4,
            true,
        ),
        ("SELECT COUNT(*) FROM data", vec![vec![json!(4)]], 1, false),
    ] {
        let job = hosted
            .workbench
            .submit_session_query(
                "paimon.query",
                &session,
                PrivateFormatPayload::new(
                    serde_json::to_vec(
                        &json!({"sql":sql,"captureProfile":{"runtimeMetrics":"off"}}),
                    )
                    .unwrap(),
                )
                .unwrap(),
                FrozenHostJobPolicy::new(1, settings, WorkerOpenReadPolicyV1::default()).unwrap(),
            )
            .unwrap();
        let result = hosted.claim_succeeded_query(&job);
        assert_eq!(result_rows(&result), want);
        let (header, _, _) = decode_frame(&result.frame);
        assert_eq!(header["coverage"]["totalRows"], total);
        assert_eq!(header["coverage"]["retainedRows"], 1);
        assert_eq!(header["coverage"]["rowLimited"], limited);
        zero(&ledger);
        observed.retired();
    }
    assert_eq!(eofs.rows.load(Ordering::SeqCst), 14);
}

#[test]
fn private_pk_malformed_later_physical_file_cannot_publish_a_limit_prefix_and_valid_open_recovers()
{
    for bad_schema in [false, true] {
        let source = Source::new("pk_mor");
        let path = source.0.join(LATER_FILE);
        let mut bytes = std::fs::read(&path).unwrap();
        let length = bytes.len();
        if bad_schema {
            let needle = b"_VALUE_KIND";
            let positions: Vec<_> = bytes
                .windows(needle.len())
                .enumerate()
                .filter_map(|(i, v)| (v == needle).then_some(i))
                .collect();
            assert_eq!(
                positions.len(),
                2,
                "pinned footer records the same hidden name in schema and column path"
            );
            for position in positions {
                bytes[position + needle.len() - 1] = b'X';
            }
        } else {
            bytes[0] ^= 1;
        }
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), length as u64);
        // Damage predates Open: actual Required witnesses are fresh. The real
        // checked reader/schema binder, including the last selected file, fails.
        let observed = Arc::new(probe::Probe::default());
        let (hosted, ledger) = private_hosted(&observed, None);
        let (session, _) = open(&hosted, &source, "private-pk-malformed").unwrap();
        let page = projected(&hosted, &session, json!({"section":"files"}));
        let job =
            hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data LIMIT 1");
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some(if bad_schema {
                "paimonPhysicalSchemaMismatch"
            } else {
                "paimonPhysicalReadFailed"
            })
        );
        assert_eq!(observed.source_batches.load(Ordering::SeqCst), 0);
        no_results(&hosted, &job, &terminal);
        zero(&ledger);
        observed.retired();
        assert_eq!(
            projected(&hosted, &session, json!({"section":"files"})),
            page
        );
        let valid = Source::new("pk_mor");
        let (next, _) = open(&hosted, &valid, "private-pk-malformed-recovery").unwrap();
        assert_eq!(
            result_rows(&claimed(
                &hosted,
                &ledger,
                &next,
                "SELECT COUNT(*) FROM data",
                "off"
            )),
            vec![vec![json!(4)]]
        );
    }
}

#[test]
fn private_pk_required_member_and_final_fence_refuse_then_fresh_open_recovers() {
    for late in [false, true] {
        let source = Source::new("pk_mor");
        let path = source.0.join(LATER_FILE);
        let observed = if late {
            probe::Probe::mutate_final(path.clone())
        } else {
            Arc::new(probe::Probe::default())
        };
        let (hosted, ledger) = private_hosted(&observed, None);
        let (session, _) = open(&hosted, &source, "private-pk-fence").unwrap();
        if !late {
            let mut bytes = std::fs::read(&path).unwrap();
            bytes[0] ^= 1;
            std::fs::write(&path, bytes).unwrap();
        }
        let job = hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data");
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
        if late {
            assert!(observed.eofs.load(Ordering::SeqCst) > 0);
            assert!(observed.source_batches.load(Ordering::SeqCst) > 0);
            assert_eq!(observed.finals.load(Ordering::SeqCst), 1);
        }
        no_results(&hosted, &job, &terminal);
        zero(&ledger);
        observed.retired();
        // Restoring bytes would not restore the old witness. A fresh ordinary
        // Open establishes a new actual member set in the SAME Worker process.
        let valid = Source::new("pk_mor");
        let (next, _) = open(&hosted, &valid, "private-pk-fence-recovery").unwrap();
        assert_eq!(
            result_rows(&claimed(
                &hosted,
                &ledger,
                &next,
                "SELECT COUNT(*) FROM data",
                "off"
            )),
            vec![vec![json!(4)]]
        );
    }
}

#[test]
fn ordinary_adapter_reads_admitted_mor_and_dv_and_preserves_metadata_and_cleanup() {
    for table in ["pk_mor", "pk_dv"] {
        let source = Source::new(table);
        let observed = Arc::new(probe::Probe::default());
        observed.observe_root(source.0.clone());
        *observed.expected_binding.lock().unwrap() = Some("target.paimon.pk-held.v1");
        let (hosted, ledger) = probe::hosted(&observed);
        let (session, opened) = open(&hosted, &source, "ordinary-pk-admitted-profile").unwrap();
        assert_eq!(opened.overview.query_columns, ["id", "value"]);
        let page = projected(&hosted, &session, json!({"section":"files"}));
        let expected = pk_reference_rows(table);
        for (sql, wanted) in [
            ("SELECT * FROM data ORDER BY id", expected.clone()),
            (
                "SELECT COUNT(*) FROM data",
                vec![vec![json!(expected.len())]],
            ),
            ("SELECT * FROM data WHERE value='b' LIMIT 1", vec![]),
        ] {
            let before = observed.executions.load(Ordering::SeqCst);
            let result = claimed(&hosted, &ledger, &session, sql, "off");
            assert_eq!(result_rows(&result), wanted, "{table}: {sql}");
            assert!(observed.executions.load(Ordering::SeqCst) > before);
            zero(&ledger);
            observed.retired();
        }
        assert_eq!(
            projected(&hosted, &session, json!({"section":"files"})),
            page
        );
        empty_tests::release_empty(&hosted, &ledger, &source, &session);
        observed.retired();
    }
}

struct Partial {
    armed: AtomicBool,
    panic: bool,
    measured: AtomicU64,
    barrier: Mutex<(bool, bool)>,
    changed: Condvar,
}
impl Partial {
    fn observer(self: &Arc<Self>) -> PkObserver {
        let target = Arc::clone(self);
        Arc::new(move |event| {
            let PrivatePkTestEvent::FileEof {
                actual_rows: rows, ..
            } = event
            else {
                return;
            };
            if !target.armed.swap(false, Ordering::SeqCst) {
                return;
            }
            assert!(rows > 0 && rows < 7);
            target.measured.store(rows, Ordering::SeqCst);
            if target.panic {
                panic!("trusted private PK after-complete-file test fault");
            }
            let mut barrier = target.barrier.lock().unwrap();
            barrier.0 = true;
            target.changed.notify_all();
            while !barrier.1 {
                barrier = target.changed.wait(barrier).unwrap();
            }
        })
    }
    fn wait(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut barrier = self.barrier.lock().unwrap();
        while !barrier.0 {
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("no actual partially cached file reached EOF");
            barrier = self.changed.wait_timeout(barrier, left).unwrap().0;
        }
    }
    fn release(&self) {
        self.barrier.lock().unwrap().1 = true;
        self.changed.notify_all();
    }
}
struct ReleasePartial(Arc<Partial>);
impl Drop for ReleasePartial {
    fn drop(&mut self) {
        self.0.release();
    }
}

#[test]
fn private_pk_current_job_partial_cache_cancel_or_unwind_has_no_output_and_same_session_recovers() {
    for panic in [false, true] {
        let source = Source::new("pk_mor");
        let observed = Arc::new(probe::Probe::default());
        let partial = Arc::new(Partial {
            armed: AtomicBool::new(true),
            panic,
            measured: AtomicU64::new(0),
            barrier: Mutex::new((false, false)),
            changed: Condvar::new(),
        });
        let _release = ReleasePartial(Arc::clone(&partial));
        let (hosted, ledger) = private_hosted(&observed, Some(partial.observer()));
        let (session, _) = open(&hosted, &source, "private-pk-partial").unwrap();
        #[cfg(target_os = "macos")]
        let held = probe::source_fds(&source.0);
        let job = hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data");
        if !panic {
            partial.wait();
            assert_eq!(observed.source_batches.load(Ordering::SeqCst), 0);
            hosted.workbench.cancel_job(&job).unwrap();
            partial.release();
        }
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(
            state(&terminal),
            if panic {
                JobState::Failed
            } else {
                JobState::Canceled
            },
            "{terminal:?}"
        );
        assert!(partial.measured.load(Ordering::SeqCst) > 0);
        assert_eq!(observed.source_batches.load(Ordering::SeqCst), 0);
        no_results(&hosted, &job, &terminal);
        zero(&ledger);
        observed.retired();
        #[cfg(target_os = "macos")]
        assert_eq!(probe::source_fds(&source.0), held);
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
        assert_eq!(observed.returned.load(Ordering::SeqCst), 2);
    }
}

#[test]
fn private_pk_cancel_with_real_merged_output_drains_original_w_before_same_session_retry() {
    let source = Source::new("pk_mor");
    let observed = probe::Probe::hold_first();
    let eofs = Arc::new(Eofs::default());
    let (hosted, ledger) = private_hosted(&observed, Some(eofs.observer()));
    let _release = probe::Release(Arc::clone(&observed));
    let (session, _) = open(&hosted, &source, "private-pk-pending-output").unwrap();
    let job = hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !observed.entered.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(eofs.files.load(Ordering::SeqCst), 4);
    assert_eq!(eofs.rows.load(Ordering::SeqCst), 7);
    hosted.workbench.cancel_job(&job).unwrap();
    observed.release();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
    no_results(&hosted, &job, &terminal);
    zero(&ledger);
    observed.retired();
    assert_eq!(
        canonical(result_rows(&claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT * FROM data",
            "off"
        ))),
        canonical(expected())
    );
}

#[test]
fn private_pk_thirteen_original_snapshots_match_the_frozen_literal_oracles() {
    let mut snapshots = 0;
    let mut schema_pairs = 0;
    for table in ["seq_asc", "seq_desc", "pk_evolution", "pk_widening"] {
        let oracle: JsonValue = serde_json::from_slice(
            &std::fs::read(fixture(&format!(
                "paimon-p5-logical-v1/observed/{table}.json"
            )))
            .unwrap(),
        )
        .unwrap();
        for observation in oracle["observations"].as_array().unwrap() {
            assert_eq!(observation["literalRowsPassed"], true);
            assert_eq!(
                observation["officialLogicalRows"],
                observation["literalExpected"]
            );
            let snapshot = observation["snapshotId"].as_u64().unwrap();
            let source = Source::from_corpus("paimon-p5-logical-v1", &format!("tables/{table}"));
            // Select an earlier actual Snapshot only by narrowing the TEMP copy's
            // directory membership. Original Snapshot/Schema/data bytes, IDs,
            // names, paths inside reports and LATEST evidence stay unchanged.
            for entry in std::fs::read_dir(source.0.join("snapshot")).unwrap() {
                let entry = entry.unwrap();
                if entry
                    .file_name()
                    .to_str()
                    .and_then(|s| s.strip_prefix("snapshot-"))
                    .and_then(|s| s.parse::<u64>().ok())
                    .is_some_and(|id| id > snapshot)
                {
                    std::fs::remove_file(entry.path()).unwrap();
                }
            }
            let observed = Arc::new(probe::Probe::default());
            let eofs = Arc::new(Eofs::default());
            let target = Arc::clone(&eofs);
            let callback: PkObserver = Arc::new(move |event| {
                if let PrivatePkTestEvent::FileEof {
                    file,
                    actual_rows: rows,
                } = event
                {
                    assert!(file < 16);
                    target.files.fetch_add(1, Ordering::SeqCst);
                    target.rows.fetch_add(rows, Ordering::SeqCst);
                }
            });
            let (hosted, ledger) = private_hosted(&observed, Some(callback));
            let (session, _) = open(&hosted, &source, "private-pk-logical-corpus").unwrap();
            let names = observation["selectedSchema"]["fields"].as_array().unwrap();
            let want: Vec<Vec<JsonValue>> = observation["literalExpected"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| {
                    names
                        .iter()
                        .map(|field| row[field["name"].as_str().unwrap()].clone())
                        .collect()
                })
                .collect();
            let got = claimed(&hosted, &ledger, &session, "SELECT * FROM data", "off");
            assert_eq!(
                canonical(result_rows(&got)),
                canonical(want),
                "{table} Snapshot{snapshot}"
            );
            let active = observation["officialMetadataActiveFiles"]
                .as_array()
                .unwrap();
            assert_eq!(eofs.files.load(Ordering::SeqCst), active.len());
            assert_eq!(
                eofs.rows.load(Ordering::SeqCst),
                active
                    .iter()
                    .map(|f| f["rowCount"].as_u64().unwrap())
                    .sum::<u64>()
            );
            assert_eq!(observed.returned.load(Ordering::SeqCst), 1);
            observed.retired();
            zero(&ledger);
            snapshots += 1;
            schema_pairs += active.len();
        }
    }
    assert_eq!((snapshots, schema_pairs), (13, 35));
}

fn dv_case(snapshot: u64) -> (Source, Vec<Vec<JsonValue>>, usize, u64) {
    let source = Source::new("pk_dv");
    for entry in std::fs::read_dir(source.0.join("snapshot")).unwrap() {
        let path = entry.unwrap().path();
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("snapshot-"))
            .and_then(|n| n.parse::<u64>().ok())
            .is_some_and(|n| n > snapshot)
        {
            std::fs::remove_file(path).unwrap();
        }
    }
    let rows = match snapshot {
        2 => vec![
            vec![json!(1), json!("a")],
            vec![json!(2), json!("b")],
            vec![json!(3), json!("c")],
        ],
        4 => vec![
            vec![json!(1), json!("a")],
            vec![json!(2), json!("b2")],
            vec![json!(3), json!("c")],
            vec![json!(4), json!("d")],
        ],
        6 => vec![
            vec![json!(1), json!("a")],
            vec![json!(2), json!("b2")],
            vec![json!(4), json!("d")],
        ],
        8 => expected(),
        _ => panic!("closed reference snapshot"),
    };
    let metadata: JsonValue = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/paimon-standard-v1/METADATA_ORACLE.json"
    )))
    .unwrap();
    let case = metadata["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["table"] == "pk_dv" && c["snapshotId"] == snapshot)
        .unwrap();
    assert_eq!(case["literalRowsPassed"], true);
    assert_eq!(case["logicalRows"], json!(rows));
    let files = case["officialMetadataActiveFiles"]
        .as_array()
        .unwrap()
        .len();
    let raw = match snapshot {
        2 => 3,
        4 | 6 => 5,
        8 => 6,
        _ => unreachable!(),
    };
    (source, rows, files, raw)
}
#[test]
fn private_dv_four_actual_current_job_snapshots_mask_before_merge_count_filters_and_limit() {
    for snapshot in [2, 4, 6, 8] {
        for metrics in ["collect", "off"] {
            let (source, want, files, raw) = dv_case(snapshot);
            let observed = Arc::new(probe::Probe::default());
            let eofs = Arc::new(Eofs::default());
            let (hosted, ledger) = private_hosted(&observed, Some(eofs.observer()));
            let (session, opened) = open(&hosted, &source, "private-dv-current").unwrap();
            assert_eq!(opened.overview.query_columns, ["id", "value"]);
            for (sql, expected) in [
                ("SELECT * FROM data ORDER BY id", want.clone()),
                ("SELECT COUNT(*) FROM data", vec![vec![json!(want.len())]]),
                (
                    "SELECT * FROM data WHERE id=3",
                    want.iter().filter(|r| r[0] == json!(3)).cloned().collect(),
                ),
                ("SELECT * FROM data ORDER BY id LIMIT 2", want[..2].to_vec()),
                (
                    "SELECT * FROM data WHERE value='b' LIMIT 1",
                    want.iter()
                        .filter(|r| r[1] == json!("b"))
                        .take(1)
                        .cloned()
                        .collect(),
                ),
            ] {
                let before = (
                    eofs.files.load(Ordering::SeqCst),
                    eofs.rows.load(Ordering::SeqCst),
                );
                assert_eq!(
                    canonical(result_rows(&claimed(
                        &hosted, &ledger, &session, sql, metrics
                    ))),
                    canonical(expected)
                );
                // These SQL shapes contain one data scan. The actual EOF
                // observer measures it; wrapper.execute counts plan wrappers.
                assert_eq!(eofs.files.load(Ordering::SeqCst) - before.0, files);
                assert_eq!(eofs.rows.load(Ordering::SeqCst) - before.1, raw);
                observed.retired();
            }
        }
    }
}
#[test]
fn private_dv_bad_crc_or_prefix_never_publishes_a_limit_prefix_and_fresh_open_recovers() {
    for prefix in [false, true] {
        let (source, _, _, _) = dv_case(4);
        let path = source
            .0
            .join("index/index-cd75974c-6c1b-4895-a39e-72d4b0cfb356-0");
        let original = std::fs::read(&path).unwrap();
        let mut changed = original.clone();
        let offset = if prefix { 5 } else { changed.len() - 1 };
        changed[offset] ^= 1;
        std::fs::write(&path, changed).unwrap();
        let observed = Arc::new(probe::Probe::default());
        let (hosted, ledger) = private_hosted(&observed, None);
        let (session, _) = open(&hosted, &source, "private-dv-bad").unwrap();
        let job =
            hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data LIMIT 1");
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed);
        no_results(&hosted, &job, &terminal);
        zero(&ledger);
        observed.retired();
        std::fs::write(&path, &original).unwrap();
        let fresh = Arc::new(probe::Probe::default());
        let (hosted, ledger) = private_hosted(&fresh, None);
        let (session, _) = open(&hosted, &source, "private-dv-restored").unwrap();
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
        fresh.retired();
    }
}
#[test]
fn private_dv_current_job_cancel_after_real_file_eof_has_no_partial_output_and_retry_recovers() {
    let (source, _, _, _) = dv_case(8);
    let observed = Arc::new(probe::Probe::default());
    let partial = Arc::new(Partial {
        armed: AtomicBool::new(true),
        panic: false,
        measured: AtomicU64::new(0),
        barrier: Mutex::new((false, false)),
        changed: Condvar::new(),
    });
    let _release = ReleasePartial(Arc::clone(&partial));
    let (hosted, ledger) = private_hosted(&observed, Some(partial.observer()));
    let (session, _) = open(&hosted, &source, "private-dv-partial").unwrap();
    let job = hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data");
    partial.wait();
    assert_eq!(observed.source_batches.load(Ordering::SeqCst), 0);
    hosted.workbench.cancel_job(&job).unwrap();
    partial.release();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled);
    no_results(&hosted, &job, &terminal);
    zero(&ledger);
    observed.retired();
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
    observed.retired();
}

#[test]
fn private_dv_payload_mutation_after_raw_eof_is_required_and_publishes_no_partial_rows() {
    let (source, _, _, _) = dv_case(8);
    let path = source
        .0
        .join("index/index-e0880299-52bc-49c2-ac7d-9b7f1ddc2398-0");
    let original = std::fs::read(&path).unwrap();
    let armed = Arc::new(AtomicBool::new(true));
    let changed = Arc::clone(&armed);
    let target = path.clone();
    let observer: PkObserver = Arc::new(move |event| {
        let PrivatePkTestEvent::FileEof {
            actual_rows: rows, ..
        } = event
        else {
            return;
        };
        assert!(rows > 0);
        if changed.swap(false, Ordering::SeqCst) {
            let mut b = std::fs::read(&target).unwrap();
            let last = b.len() - 1;
            b[last] ^= 1;
            std::fs::write(&target, b).unwrap();
        }
    });
    let observed = Arc::new(probe::Probe::default());
    let (hosted, ledger) = private_hosted(&observed, Some(observer));
    let (session, _) = open(&hosted, &source, "private-dv-mutation").unwrap();
    let job = hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data LIMIT 1");
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed);
    assert!(!armed.load(Ordering::SeqCst));
    assert_eq!(observed.source_batches.load(Ordering::SeqCst), 0);
    no_results(&hosted, &job, &terminal);
    zero(&ledger);
    observed.retired();
    std::fs::write(&path, original).unwrap();
    let fresh = Arc::new(probe::Probe::default());
    let (hosted, ledger) = private_hosted(&fresh, None);
    let (session, _) = open(&hosted, &source, "private-dv-mutated-restored").unwrap();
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
    fresh.retired();
}

// Copied-source metadata refusal through actual submitted Open/Query Jobs.
#[path = "paimon_dv_boundary_tests.rs"]
mod dv_boundary_tests;

// Source-only no-Snapshot draft: actual current Job calls, not yet executed.
#[path = "paimon_pk_empty_tests.rs"]
mod empty_tests;

fn assert_value_alias_retirement(observed: &probe::Probe) {
    let readout = observed.value_readout.as_ref().unwrap();
    let observation = readout.observation();
    assert_eq!(
        observation.layout_events, 1,
        "one exact current binding quote"
    );
    let requested = observation
        .requested_layout
        .expect("this current Job emitted its native P/W request");
    assert!(requested.planning_bytes > 0 && requested.working_bytes > 0);
    // Fixed telemetry records actual Task/runtime liveness at each release. It
    // deliberately does not infer that they retired before this value Drop.
    eprintln!("actual PK value-only alias retirement: {observation:?}");
    assert_eq!(readout.getters.load(Ordering::SeqCst), 1);
    assert!(
        !readout.has_witness(),
        "caller weak control cleared before observer P retires"
    );
    assert!(!observation.wrong_shape);
    assert!(observation.inner_owner_present);
    let raw = observation
        .raw
        .expect("the actual first source batch was seen");
    assert_eq!(raw.rows, 4);
    assert_eq!(raw.ids, [1, 2, 3, 4]);
    assert_eq!(raw.offsets, [0, 1, 3, 5, 6]);
    assert_eq!(raw.values, *b"ab2c2d");
    assert!(raw.pointers.into_iter().all(|pointer| pointer != 0));
    let [before, after_ids, after_offsets, after_last] = observation.moments;
    for moment in observation.moments {
        let usage = moment
            .usage
            .expect("the original existing ledger remains readable");
        assert!(!usage.fault && !usage.overcommitted);
        assert_eq!(usage.accounts, 1, "the actual current Job account");
        assert!(
            moment.schema_live,
            "original schema P survives the raw value aliases"
        );
        assert_eq!(moment.pool_reserved.map(|n| n as u64), Some(usage.reserved));
    }
    // Liveness is recorded rather than prescribed at these four points. The
    // actual Runtime.execute checks below still require complete retirement.
    let _actual_liveness = observation.moments.map(|m| (m.task_live, m.runtime_live));
    let usage = before.usage.unwrap();
    for moment in [after_ids, after_offsets] {
        let after = moment.usage.unwrap();
        assert_eq!(
            (after.reserved, after.registrations),
            (usage.reserved, usage.registrations)
        );
    }
    let after = after_last.usage.unwrap();
    assert_eq!(
        usage.registrations.checked_sub(after.registrations),
        Some(1)
    );
    let raw_owner_charge = usage.reserved.checked_sub(after.reserved).unwrap();
    assert!(
        raw_owner_charge > 0,
        "last raw alias retires actual original W"
    );
    // Compare this exact Job's measured one-registration retirement with its
    // native source-derived W request, never another cohort's log/constant or
    // the whole pool total. Original schema P must survive that last raw alias.
    assert_eq!(
        raw_owner_charge,
        u64::try_from(requested.working_bytes).unwrap()
    );
    assert_eq!(
        before
            .pool_reserved
            .unwrap()
            .checked_sub(after_last.pool_reserved.unwrap()),
        Some(requested.working_bytes)
    );
    assert!(after.reserved >= u64::try_from(requested.planning_bytes).unwrap());
    eprintln!(
        "actual PK last-alias W registration delta=1 bytes={raw_owner_charge}; current requested={requested:?}"
    );
    assert!(
        after.registrations >= 2,
        "native schema P and observer P remain live"
    );
    assert!(after.reserved > 0);
    observed.retired();
}

#[test]
fn private_pk_current_job_raw_aliases_retire_after_full_empty_and_bounded_encode() {
    for (sql, row_bound, want) in [
        ("SELECT * FROM data", false, expected()),
        (
            "SELECT * FROM data WHERE value='not-present'",
            false,
            vec![],
        ),
        ("SELECT * FROM data", true, expected()[..1].to_vec()),
    ] {
        let source = Source::new("pk_mor");
        let observed = probe::Probe::value_aliases();
        let readout = Arc::clone(observed.value_readout.as_ref().unwrap());
        let observer: PkObserver = Arc::new(move |event| {
            if let PrivatePkTestEvent::RequestedLayout {
                planning_bytes,
                working_bytes,
            } = event
            {
                readout.record_requested_layout(planning_bytes, working_bytes);
            }
        });
        let (hosted, ledger) = private_hosted(&observed, Some(observer));
        let (session, _) = open(&hosted, &source, "private-pk-value-alias").unwrap();
        let result = if row_bound {
            let settings = WorkerJobSettingsV1 {
                result_rows: 1,
                ..Default::default()
            };
            hosted
                .connection
                .apply_worker_job_settings(1, settings)
                .unwrap();
            let job = hosted
                .workbench
                .submit_session_query(
                    "paimon.query",
                    &session,
                    PrivateFormatPayload::new(
                        serde_json::to_vec(&json!({
                            "sql": sql, "captureProfile": {"runtimeMetrics": "off"}
                        }))
                        .unwrap(),
                    )
                    .unwrap(),
                    FrozenHostJobPolicy::new(1, settings, WorkerOpenReadPolicyV1::default())
                        .unwrap(),
                )
                .unwrap();
            hosted.claim_succeeded_query(&job)
        } else {
            claimed(&hosted, &ledger, &session, sql, "off")
        };
        assert_eq!(canonical(result_rows(&result)), canonical(want));
        assert_value_alias_retirement(&observed);
        assert_eq!(observed.bindings.load(Ordering::SeqCst), 1);
        // Wrapper output partitions can fan out without another native producer.
        assert!(observed.executions.load(Ordering::SeqCst) > 0);
        assert_eq!(observed.returned.load(Ordering::SeqCst), 1);
        assert_eq!(observed.source_batches.load(Ordering::SeqCst), 1);
        zero(&ledger);
    }
}

// Sealed official empty/RowKinds fixtures; source-only regression increment.
#[path = "paimon_pk_logical_boundary_tests.rs"]
mod logical_boundary_tests;
