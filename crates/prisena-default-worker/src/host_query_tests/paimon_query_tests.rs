//! Actual native Paimon provider through Host/Workbench Query Jobs. The same
//! assembled adapter's central runtime, Task and ledger run every statement.
//! These are in-process inherited-stream checks; spawned confinement is separate.
use super::*;
use datafusion::arrow::array::{Array, BooleanArray, Int32Array, Int64Array, StringArray};
use datafusion::arrow::datatypes::DataType;
use prisena_format_worker_runtime::QueryMemoryLedger;
use serde_json::Value as JsonValue;

fn hosted() -> (HostedPlugin, Arc<QueryMemoryLedger>) {
    let plugin = compiled_plugins()
        .into_iter()
        .find(|plugin| plugin.id() == "paimon")
        .unwrap();
    let assembly = plugin.assemble(&native_platform()).unwrap();
    let ledger = assembly.runtime_adapter().query_memory_ledger().unwrap();
    let hosted = HostedPlugin::serve("paimon", plugin.provider_id(), assembly, None);
    (hosted, ledger)
}
fn zero(ledger: &QueryMemoryLedger) {
    let usage = ledger.usage();
    assert_eq!(
        (usage.reserved, usage.registrations, usage.accounts),
        (0, 0, 0),
        "{usage:?}"
    );
    assert!(!usage.fault && !usage.overcommitted, "{usage:?}");
}
fn rows(batches: &[RecordBatch]) -> Vec<Vec<JsonValue>> {
    batches
        .iter()
        .flat_map(|batch| {
            (0..batch.num_rows()).map(|row| {
                batch
                    .columns()
                    .iter()
                    .map(|column| {
                        if column.is_null(row) {
                            return JsonValue::Null;
                        }
                        match column.data_type() {
                            DataType::Int32 => JsonValue::from(
                                column
                                    .as_any()
                                    .downcast_ref::<Int32Array>()
                                    .unwrap()
                                    .value(row),
                            ),
                            DataType::Int64 => JsonValue::from(
                                column
                                    .as_any()
                                    .downcast_ref::<Int64Array>()
                                    .unwrap()
                                    .value(row),
                            ),
                            DataType::Boolean => JsonValue::from(
                                column
                                    .as_any()
                                    .downcast_ref::<BooleanArray>()
                                    .unwrap()
                                    .value(row),
                            ),
                            DataType::Utf8 => JsonValue::from(
                                column
                                    .as_any()
                                    .downcast_ref::<StringArray>()
                                    .unwrap()
                                    .value(row),
                            ),
                            other => panic!("unexpected native Query output {other:?}"),
                        }
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}
fn canonical(mut rows: Vec<Vec<JsonValue>>) -> Vec<Vec<JsonValue>> {
    rows.sort_by_key(|row| serde_json::to_string(row).unwrap());
    rows
}
fn claimed(
    hosted: &HostedPlugin,
    ledger: &QueryMemoryLedger,
    session: &str,
    sql: &str,
    metrics: &str,
) -> ClaimedQuery {
    let result = hosted.claim_function_query_with("paimon.query", session, sql, metrics);
    let (header, schema, batches) = decode_frame(&result.frame);
    assert_eq!(header["schemaVersion"], QUERY_RUN_RESULT_SCHEMA);
    assert_eq!(header["sql"], sql);
    assert_eq!(
        header["columns"].as_array().unwrap().len(),
        schema.fields().len()
    );
    assert_eq!(result.plan_phases().len(), 4);
    assert_eq!(
        header["coverage"]["totalRows"],
        batches.iter().map(RecordBatch::num_rows).sum::<usize>()
    );
    zero(ledger);
    assert_eq!(
        hosted.workbench.ownership_snapshot().fetched_result_bytes,
        0
    );
    result
}
fn result_rows(claimed: &ClaimedQuery) -> Vec<Vec<JsonValue>> {
    let (_, _, batches) = decode_frame(&claimed.frame);
    rows(&batches)
}
fn no_results(hosted: &HostedPlugin, job: &str, terminal: &JobSnapshot) {
    // An executed failure/cancel can keep evidence-only output. It must not
    // publish successful tabular Results, and any evidence is claimed once.
    if let Some(reference) = terminal.result.clone() {
        let result = hosted.workbench.fetch_result(job).unwrap().unwrap();
        assert!(result.private_result.is_empty());
        if let Some(run) = &result.query_run {
            assert!(run.result_coverage.is_none());
        }
        if result.query_run.is_some() {
            let _ = run_evidence_segment(hosted, job);
        }
        hosted
            .workbench
            .accept_decoded_result(job, reference)
            .unwrap();
    }
}
fn failed(hosted: &HostedPlugin, ledger: &QueryMemoryLedger, session: &str, code: &str) {
    let job = hosted.submit_function_query("paimon.query", session, "SELECT * FROM data");
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some(code),
        "{terminal:?}"
    );
    zero(ledger);
    no_results(hosted, &job, &terminal);
}
fn data_files(source: &Source) -> Vec<PathBuf> {
    fn visit(root: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(root).unwrap() {
            let entry = entry.unwrap();
            if entry.file_type().unwrap().is_dir() {
                visit(&entry.path(), out);
            } else if entry
                .path()
                .extension()
                .is_some_and(|value| value == "parquet")
            {
                out.push(entry.path());
            }
        }
    }
    // Test fixture selection only: the native adapter discovers none of these
    // paths from this traversal; its actual IDs come solely from manifests.
    let mut paths = Vec::new();
    visit(&source.0, &mut paths);
    paths.sort();
    paths
}
/// How many active data-file declarations the Data files page lists.
fn listed_files(page: &Page) -> usize {
    page.blocks
        .iter()
        .find_map(|block| match block {
            prisena_model::document::Block::Table { rows, .. } => Some(rows.len()),
            _ => None,
        })
        .unwrap_or(0)
}
fn oracle(table: &str) -> Vec<Vec<JsonValue>> {
    let report: JsonValue = serde_json::from_slice(
        &std::fs::read(fixture("paimon-append-read-v1/oracle.json")).unwrap(),
    )
    .unwrap();
    report["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| {
            case["table"] == table && (case["snapshotId"] == 2 || case["snapshotId"].is_null())
        })
        .unwrap()["officialBatchRows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row.as_array().unwrap().clone())
        .collect()
}
fn poison_stored_partition(source: &Source) {
    let mut changed = 0;
    for path in data_files(source) {
        let mut bytes = std::fs::read(&path).unwrap();
        let mut at = 0;
        while at + 5 <= bytes.len() {
            if &bytes[at..at + 5] == b"x/y%:" {
                bytes[at..at + 5].copy_from_slice(b"wrong");
                changed += 1;
                at += 5;
            } else {
                at += 1;
            }
        }
        std::fs::write(path, bytes).unwrap();
    }
    assert!(
        changed > 0,
        "the disposable source must really contain wrong physical p"
    );
}

#[test]
fn paimon_query_actual_jobs_preserve_append_duplicates_and_fresh_sql_semantics() {
    let source = Source::new("append");
    let (hosted, ledger) = hosted();
    let (session, opened) = open(&hosted, &source, "query-append").unwrap();
    assert_eq!(opened.overview.query_columns, ["id", "value"]);
    let expected = vec![
        vec![json!(1), json!("a")],
        vec![json!(2), json!("b")],
        vec![json!(2), json!("b")],
        vec![json!(3), json!("c")],
    ];
    for metrics in ["collect", "off"] {
        let all = claimed(&hosted, &ledger, &session, "SELECT * FROM data", metrics);
        assert_eq!(canonical(result_rows(&all)), canonical(expected.clone()));
        let count = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT COUNT(*) AS n FROM data",
            metrics,
        );
        assert_eq!(result_rows(&count), vec![vec![json!(4)]]);
        assert!(
            !count
                .plan_phases()
                .iter()
                .any(|plan| plan.to_string().contains("PlaceholderRowExec")),
            "NoStats must not answer COUNT from a metadata total"
        );
        let filtered = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT value, id FROM data WHERE id = 2",
            metrics,
        );
        assert_eq!(
            result_rows(&filtered),
            vec![vec![json!("b"), json!(2)], vec![json!("b"), json!(2)]]
        );
        let limit = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT * FROM data LIMIT 1",
            metrics,
        );
        assert_eq!(result_rows(&limit).len(), 1);
        // A tiny fixture may have decoded fully before LIMIT. This asserts
        // cleanup and a fresh subsequent scan, not reduced source delivery.
        assert_eq!(
            canonical(result_rows(&claimed(
                &hosted,
                &ledger,
                &session,
                "SELECT * FROM data",
                metrics
            ))),
            canonical(expected.clone())
        );
        let join = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT COUNT(*) AS n FROM data a JOIN data b ON a.id=b.id",
            metrics,
        );
        assert_eq!(result_rows(&join), vec![vec![json!(6)]]);
    }
}

#[test]
fn paimon_query_actual_jobs_cover_real_empty_extrema_id_order_and_manifest_partition_values() {
    for (table, reorder, poison) in [
        ("empty", false, false),
        ("empty_commit_attempt", false, false),
        ("append", false, false),
        ("append", true, false),
        ("partitioned", false, false),
        ("partitioned", false, true),
    ] {
        let source = Source::from_corpus("paimon-append-read-v1", table);
        let mut expected = oracle(table);
        if reorder {
            // A disposable selected Schema changes logical order while keeping
            // field IDs and physical files intact. Oracle rows are projected by
            // those same declared IDs; this is not a new official-writer claim.
            let path = source.0.join("schema/schema-0");
            let mut schema: JsonValue =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let fields = schema["fields"].as_array().unwrap().clone();
            let order = [3, 2, 0, 1];
            schema["fields"] = JsonValue::Array(order.iter().map(|&i| fields[i].clone()).collect());
            std::fs::write(path, serde_json::to_vec(&schema).unwrap()).unwrap();
            expected = expected
                .iter()
                .map(|row| order.iter().map(|&i| row[i].clone()).collect())
                .collect();
        }
        if poison {
            poison_stored_partition(&source);
        }
        let (hosted, ledger) = hosted();
        let (session, opened) = open(&hosted, &source, "new-append").unwrap();
        if reorder {
            assert_eq!(opened.overview.query_columns, ["text", "big", "id", "flag"]);
        }
        for metrics in ["collect", "off"] {
            let all = claimed(&hosted, &ledger, &session, "SELECT * FROM data", metrics);
            assert_eq!(
                canonical(result_rows(&all)),
                canonical(expected.clone()),
                "{table};reorder={reorder};poison={poison}"
            );
            let (_, schema, _) = decode_frame(&all.frame);
            assert_eq!(schema.fields().len(), opened.overview.query_columns.len());
            let count = claimed(
                &hosted,
                &ledger,
                &session,
                "SELECT COUNT(*) AS n FROM data",
                metrics,
            );
            assert_eq!(result_rows(&count), vec![vec![json!(expected.len())]]);
        }
    }
}

fn pk_reference_rows(table: &str) -> Vec<Vec<JsonValue>> {
    let oracle: JsonValue = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../test-data/paimon-standard-v1/METADATA_ORACLE.json"
    )))
    .unwrap();
    let case = oracle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|case| case["table"] == table)
        .max_by_key(|case| case["snapshotId"].as_u64().unwrap())
        .unwrap();
    assert_eq!(case["literalRowsPassed"], true);
    serde_json::from_value(case["logicalRows"].clone()).unwrap()
}

#[test]
fn paimon_query_normal_factory_merges_mor_and_applies_dv_before_sql() {
    for table in ["pk_mor", "pk_dv"] {
        let source = Source::new(table);
        let (hosted, ledger) = hosted();
        let (session, opened) = open(&hosted, &source, table).unwrap();
        assert_eq!(opened.overview.query_columns, ["id", "value"]);
        let expected = pk_reference_rows(table);
        let before = projected(&hosted, &session, json!({"section":"files"}));
        let all = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT * FROM data ORDER BY id",
            "off",
        );
        assert_eq!(result_rows(&all), expected);
        let count = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT COUNT(*) FROM data",
            "off",
        );
        assert_eq!(result_rows(&count), vec![vec![json!(expected.len())]]);
        let old = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT * FROM data WHERE value='b' LIMIT 1",
            "off",
        );
        assert!(result_rows(&old).is_empty());
        assert_eq!(
            projected(&hosted, &session, json!({"section":"files"})),
            before
        );
    }
}

#[test]
fn paimon_query_unsupported_pk_profiles_refuse_rows_without_losing_inspection() {
    for table in ["pk_mor", "pk_dv"] {
        let source = Source::new(table);
        let path = source.0.join("schema/schema-0");
        let mut schema: JsonValue = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        schema["options"]["merge-engine"] = json!("partial-update");
        std::fs::write(path, serde_json::to_vec(&schema).unwrap()).unwrap();
        let (hosted, ledger) = hosted();
        let (session, opened) = open(&hosted, &source, table).unwrap();
        assert!(opened.overview.query_columns.is_empty());
        let before = projected(&hosted, &session, json!({"section":"files"}));
        failed(&hosted, &ledger, &session, "paimonRowsUnavailable");
        assert_eq!(
            projected(&hosted, &session, json!({"section":"files"})),
            before
        );
    }
}

#[test]
fn paimon_query_required_data_change_and_replacement_refuse_but_pages_and_worker_recover() {
    for replace in [false, true] {
        let source = Source::new("append");
        let (hosted, ledger) = hosted();
        let (session, _) = open(&hosted, &source, "data-witness").unwrap();
        let before = projected(&hosted, &session, json!({"section":"files"}));
        let path = data_files(&source).remove(0);
        if replace {
            let moved = path.with_extension("old");
            std::fs::rename(&path, &moved).unwrap();
            std::fs::copy(moved, &path).unwrap();
        } else {
            let mut bytes = std::fs::read(&path).unwrap();
            bytes[0] ^= 1;
            std::fs::write(&path, bytes).unwrap();
        }
        failed(&hosted, &ledger, &session, "sourceChanged");
        assert_eq!(
            projected(&hosted, &session, json!({"section":"files"})),
            before
        );
        let recovered = Source::new("append");
        let (next, _) = open(&hosted, &recovered, "recovered").unwrap();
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
fn paimon_query_selected_data_symlink_aborts_open_instead_of_falling_back_to_metadata() {
    let source = Source::new("append");
    let path = data_files(&source).remove(0);
    let actual = path.with_extension("actual");
    std::fs::rename(&path, &actual).unwrap();
    std::os::unix::fs::symlink(&actual, &path).unwrap();
    let (hosted, ledger) = hosted();
    let failure = open(&hosted, &source, "data-link").unwrap_err();
    assert_eq!(state(&failure), JobState::Failed);
    assert!(failure.result.is_none());
    zero(&ledger);
    let recovered = Source::new("append");
    let (session, _) = open(&hosted, &recovered, "no-link").unwrap();
    assert_eq!(
        result_rows(&claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT COUNT(*) FROM data",
            "collect"
        )),
        vec![vec![json!(4)]]
    );
}

#[path = "paimon_query_probe.rs"]
mod probe;

#[test]
fn paimon_query_real_task_encoder_account_lifetime_and_independent_self_join_scans() {
    let source = Source::from_corpus("paimon-append-read-v1", "partitioned");
    let observed = Arc::new(probe::Probe::default());
    observed.observe_root(source.0.clone());
    let (hosted, ledger) = probe::hosted(&observed);
    let (session, _) = open(&hosted, &source, "actual-task").unwrap();
    #[cfg(target_os = "macos")]
    let retained_fds = probe::source_fds(&source.0);
    #[cfg(target_os = "macos")]
    assert!(retained_fds > 0);
    let expected = oracle("partitioned");
    let before = observed.executions.load(Ordering::SeqCst);
    let all = claimed(&hosted, &ledger, &session, "SELECT * FROM data", "collect");
    assert_eq!(canonical(result_rows(&all)), canonical(expected));
    assert!(observed.executions.load(Ordering::SeqCst) > before);
    let before = observed.executions.load(Ordering::SeqCst);
    let join = claimed(
        &hosted,
        &ledger,
        &session,
        "SELECT COUNT(*) FROM data a JOIN data b ON a.id=b.id",
        "off",
    );
    assert_eq!(result_rows(&join), vec![vec![json!(10)]]);
    assert!(
        observed.executions.load(Ordering::SeqCst) >= before + 2,
        "both join sides execute independent real native scans"
    );
    assert_eq!(observed.returned.load(Ordering::SeqCst), 2);
    observed.retired();
    #[cfg(target_os = "macos")]
    assert!(
        observed.source_fds_at_execute.load(Ordering::SeqCst) > 0
            && observed.source_fds_at_execute.load(Ordering::SeqCst) <= retained_fds + 4,
        "execute-entry sample of actual source descriptors stays within existing temporary headroom"
    );
    // Host-side IPC frames remain readable after the actual query account and
    // Task retired; they retain no native source/read capability.
    drop(join);
    drop(all);
    let presentation = hosted.workbench.session_presentation(&session).unwrap();
    for _ in 0..presentation.run_references {
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::Run)
            .unwrap();
    }
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    #[cfg(target_os = "macos")]
    {
        let deadline = Instant::now() + Duration::from_secs(10);
        while probe::source_fds(&source.0) != 0 {
            assert!(
                Instant::now() < deadline,
                "source FDs did not retire after the final actual Session reference"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    zero(&ledger);
}

#[test]
fn paimon_query_actual_final_required_data_fence_refuses_already_collected_rows() {
    let source = Source::new("append");
    let path = data_files(&source).remove(0);
    let observed = probe::Probe::mutate_final(path);
    let (hosted, ledger) = probe::hosted(&observed);
    let (session, _) = open(&hosted, &source, "late-data").unwrap();
    let job = hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data");
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    assert!(
        observed.eofs.load(Ordering::SeqCst) > 0,
        "the real native source reached EOF before final mutation"
    );
    assert_eq!(observed.finals.load(Ordering::SeqCst), 1);
    no_results(&hosted, &job, &terminal);
    zero(&ledger);
    observed.retired();
    let next = Source::new("append");
    let (recovered, _) = open(&hosted, &next, "late-data-recovery").unwrap();
    assert_eq!(
        result_rows(&claimed(
            &hosted,
            &ledger,
            &recovered,
            "SELECT COUNT(*) FROM data",
            "off"
        )),
        vec![vec![json!(4)]]
    );
}

#[test]
fn paimon_query_cancellation_with_a_real_native_batch_drains_before_recovery() {
    let source = Source::from_corpus("paimon-append-read-v1", "append");
    let observed = probe::Probe::hold_first();
    let (hosted, ledger) = probe::hosted(&observed);
    let _release = probe::Release(Arc::clone(&observed));
    let (session, _) = open(&hosted, &source, "cancel-native").unwrap();
    let job = hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !observed.entered.load(Ordering::SeqCst) {
        assert!(
            Instant::now() < deadline,
            "no real native batch reached the observation barrier"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    hosted.workbench.cancel_job(&job).unwrap();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
    observed.release();
    no_results(&hosted, &job, &terminal);
    zero(&ledger);
    observed.retired();
    let all = claimed(&hosted, &ledger, &session, "SELECT * FROM data", "off");
    assert_eq!(canonical(result_rows(&all)), canonical(oracle("append")));
    assert!(observed.returned.load(Ordering::SeqCst) >= 2);
}

#[test]
fn paimon_query_uses_the_shared_read_only_single_statement_guard() {
    let source = Source::new("append");
    let (hosted, ledger) = hosted();
    let (session, _) = open(&hosted, &source, "readonly").unwrap();
    for sql in [
        "DELETE FROM data",
        "CREATE TABLE other AS SELECT * FROM data",
        "SELECT * FROM data; SELECT 1",
    ] {
        let job = hosted.submit_function_query("paimon.query", &session, sql);
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("queryPlanningFailed")
        );
        no_results(&hosted, &job, &terminal);
        zero(&ledger);
    }
    assert_eq!(
        result_rows(&claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT COUNT(*) FROM data",
            "collect"
        )),
        vec![vec![json!(4)]]
    );
}

/// This remains separate from the inherited-stream tests: the runner must bind
/// its exact source/build/Worker hash before opting into the confined process.
#[test]
#[ignore = "needs a source-matched built paimon-development Worker; exercises actual confined Query Jobs"]
fn paimon_spawned_confined_query_rows_required_data_refusal_and_same_process_recovery() {
    let _serial = super::super::spawned_worker::one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn("paimon");
    let binary = super::super::spawned_worker::worker_binary();
    let children = super::super::spawned_worker::worker_children(&binary);
    assert_eq!(children.len(), 1);
    let child = children[0];
    assert_paimon_preview_functions(&hosted);
    for profile in ["empty", "empty_commit_attempt", "append", "partitioned"] {
        let source = Source::from_corpus("paimon-append-read-v1", profile);
        if profile == "partitioned" {
            poison_stored_partition(&source);
        }
        let (session, opened) = open(&hosted, &source, profile).unwrap();
        let expected = oracle(profile);
        let (header, schema, batches) = claimed_child_preview_window(&hosted, &session, 0, 100);
        assert_eq!(header.total, Some(expected.len() as u64));
        assert_eq!(header.retained_rows, expected.len() as u64);
        assert_eq!(canonical(rows(&batches)), canonical(expected.clone()));
        assert_eq!(
            schema
                .fields()
                .iter()
                .map(|field| field.name().as_str())
                .collect::<Vec<_>>(),
            opened
                .overview
                .query_columns
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>()
        );
        let expected_types = if profile == "partitioned" {
            vec![
                DataType::Int32,
                DataType::Utf8,
                DataType::Boolean,
                DataType::Int64,
                DataType::Utf8,
            ]
        } else {
            vec![
                DataType::Int32,
                DataType::Boolean,
                DataType::Int64,
                DataType::Utf8,
            ]
        };
        assert_eq!(
            schema
                .fields()
                .iter()
                .map(|field| field.data_type().clone())
                .collect::<Vec<_>>(),
            expected_types
        );
        // Every row names its data file, and each file's own Preview reads
        // its share of the rows, through the confined child (S6e).
        if expected.is_empty() {
            assert!(header.annotations.is_empty());
        } else {
            let named = &header.annotations[0];
            assert_eq!(named.id, "dataFile");
            let whole = rows(&batches);
            for target in &named.targets {
                let bytes = hosted
                    .live_read(
                        "paimon.preview.v1",
                        &session,
                        json!({"request": {"entry": target.value}, "offset": 0, "limit": 100}),
                    )
                    .unwrap();
                let (_, _, own) = decode_frame(&bytes);
                let share = whole
                    .iter()
                    .zip(&named.values)
                    .filter(|(_, value)| **value == Some(target.value))
                    .map(|(row, _)| row.clone())
                    .collect::<Vec<_>>();
                assert_eq!(rows(&own), share, "{profile} entry {}", target.value);
            }
        }
        // Both official empty variants have no Snapshot; Preview still carries
        // their actual four-column nullable schema and measured total zero.
        if expected.is_empty() {
            assert!(schema.fields().iter().all(|field| field.is_nullable()));
            assert!(matches!(
                value(&projected(&hosted, &session, json!({})), "Snapshot"),
                Value::Absent { .. }
            ));
        }
        for metrics in ["collect", "off"] {
            let all = hosted.claim_function_query_with(
                "paimon.query",
                &session,
                "SELECT * FROM data",
                metrics,
            );
            assert_eq!(canonical(result_rows(&all)), canonical(expected.clone()));
            assert_eq!(all.plan_phases().len(), 4);
            let count = hosted.claim_function_query_with(
                "paimon.query",
                &session,
                "SELECT COUNT(*) FROM data",
                metrics,
            );
            assert_eq!(result_rows(&count), vec![vec![json!(expected.len())]]);
            assert_eq!(
                hosted.workbench.ownership_snapshot().fetched_result_bytes,
                0
            );
        }
        // The retained recipe as SQL tables (ADR-0234), through the child:
        // an empty variant has no Snapshot row.
        let tables = hosted.claim_function_query_with(
            "paimon.query",
            &session,
            "SELECT (SELECT COUNT(*) FROM snapshots) AS snapshots, \
             (SELECT COUNT(*) FROM files) AS files",
            "off",
        );
        let (header, _, _) = decode_frame(&tables.frame);
        assert_eq!(header["tables"], json!(["snapshots", "files"]));
        let files = listed_files(&projected(&hosted, &session, json!({"section":"files"})));
        assert_eq!(
            result_rows(&tables),
            vec![vec![json!(usize::from(!expected.is_empty())), json!(files)]],
            "{profile}"
        );
        let presentation = hosted.workbench.session_presentation(&session).unwrap();
        for _ in 0..presentation.run_references {
            hosted
                .workbench
                .release_session_reference(&session, prisena_core::SessionReferenceKind::Run)
                .unwrap();
        }
        assert!(
            hosted
                .workbench
                .release_session_reference(&session, prisena_core::SessionReferenceKind::File,)
                .unwrap()
        );
        assert_eq!(
            super::super::spawned_worker::worker_children(&binary),
            vec![child]
        );
    }
    for profile in ["pk_mor", "pk_dv"] {
        let source = Source::new(profile);
        let (session, opened) = open(&hosted, &source, profile).unwrap();
        assert_eq!(opened.overview.query_columns, ["id", "value"]);
        let (header, _, batches) = claimed_child_preview_window(&hosted, &session, 0, 100);
        assert_eq!(header.total, Some(4));
        assert_eq!(
            canonical(rows(&batches)),
            canonical(pk_reference_rows(profile))
        );
        let before = projected(&hosted, &session, json!({"section":"files"}));
        // The real child owns its Task/account. Use its terminal/result
        // path, as above, rather than an in-process ledger observer.
        let result = hosted.claim_function_query_with(
            "paimon.query",
            &session,
            "SELECT * FROM data ORDER BY id",
            "off",
        );
        assert_eq!(result_rows(&result), pk_reference_rows(profile));
        assert_eq!(result.plan_phases().len(), 4);
        assert_eq!(
            hosted.workbench.ownership_snapshot().fetched_result_bytes,
            0
        );
        assert_eq!(
            projected(&hosted, &session, json!({"section":"files"})),
            before
        );
    }
    let changed = Source::new("append");
    let (session, _) = open(&hosted, &changed, "child-required").unwrap();
    let path = data_files(&changed).remove(0);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[0] ^= 1;
    std::fs::write(path, bytes).unwrap();
    let job = hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data");
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed);
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    no_results(&hosted, &job, &terminal);
    let linked = Source::new("append");
    let path = data_files(&linked).remove(0);
    let target = linked.0.join("outside-selected-data");
    std::fs::rename(&path, &target).unwrap();
    std::os::unix::fs::symlink(target, path).unwrap();
    assert_eq!(
        state(&open(&hosted, &linked, "child-data-link").unwrap_err()),
        JobState::Failed
    );
    let source = Source::new("append");
    let (session, _) = open(&hosted, &source, "same-child-recovery").unwrap();
    let count = hosted.claim_function_query_with(
        "paimon.query",
        &session,
        "SELECT COUNT(*) FROM data",
        "collect",
    );
    assert_eq!(result_rows(&count), vec![vec![json!(4)]]);
    assert_eq!(
        super::super::spawned_worker::worker_children(&binary),
        vec![child]
    );
}

#[cfg(target_os = "macos")]
#[path = "paimon_fd_tests.rs"]
mod fd_tests;

#[test]
fn paimon_actual_owned_physical_error_retires_original_values_schema_and_account_before_recovery() {
    let source = Source::new("append");
    let path = data_files(&source).remove(0);
    let mut bytes = std::fs::read(&path).unwrap();
    let length = bytes.len();
    bytes[0] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), length as u64);
    // Damage precedes ordinary Open: the real held witnesses are fresh, so
    // Required verification succeeds and the actual checked reader must reject
    // the malformed payload through its native owning-error path.
    let observed = Arc::new(probe::Probe::default());
    let (hosted, ledger) = probe::hosted(&observed);
    let (session, _) = open(&hosted, &source, "physical-owning-error").unwrap();
    let before = projected(&hosted, &session, json!({"section":"files"}));
    let job = hosted.submit_function_query("paimon.query", &session, "SELECT * FROM data");
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("paimonPhysicalReadFailed")
    );
    assert!(
        observed.executions.load(Ordering::SeqCst) > 0,
        "the actual native source executed"
    );
    assert_eq!(observed.returned.load(Ordering::SeqCst), 1);
    no_results(&hosted, &job, &terminal);
    observed.retired();
    zero(&ledger);
    assert_eq!(
        projected(&hosted, &session, json!({"section":"files"})),
        before
    );
    let valid = Source::new("append");
    let (next, _) = open(&hosted, &valid, "physical-error-recovery").unwrap();
    let count = claimed(&hosted, &ledger, &next, "SELECT COUNT(*) FROM data", "off");
    assert_eq!(result_rows(&count), vec![vec![json!(4)]]);
    assert_eq!(observed.returned.load(Ordering::SeqCst), 2);
}

// Observer-backed PK regression uses the same production classifier. Native
// acceptance and the ordinary closed-Worker artifact remain separate gates.
#[path = "paimon_pk_query_tests.rs"]
mod pk_query_tests;

// Actual-Job Preview observations use the ordinary generated factory/profile.
#[path = "paimon_preview_tests.rs"]
mod preview_tests;

// The retained recipe as SQL tables beside `data` (ADR-0234).
#[path = "paimon_metadata_table_tests.rs"]
mod metadata_table_tests;
