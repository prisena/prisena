//! Ordinary Paimon Query Jobs through the real adapter and Host.
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_plugin_harness::{decode_frame, state};
use serde_json::{Value as JsonValue, json};

use super::fixtures::{Source, open, projected};
use super::query_fixtures::{
    canonical, claimed, data_files, failed, hosted, oracle, pk_reference_rows,
    poison_stored_partition, result_rows, zero,
};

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
