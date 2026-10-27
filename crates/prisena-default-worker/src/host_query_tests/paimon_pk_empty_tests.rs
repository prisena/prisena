//! UNCOMPILED / UNRUN source-only no-Snapshot Job test drafts.
//!
//! Each test derives an exclusive Source from the official schema bytes; the
//! zero-row expectation is literal absence of Snapshot/data, not a claim that
//! the official Java reader was run against this derived schema-only source.
//! No tracked corpus is changed. The normal finite PK route is exercised below.
use super::*;

fn schema_only(profile: &str, stale_hint: bool) -> Source {
    let source = Source::new(profile);
    for directory in ["manifest", "bucket-0", "index"] {
        let path = source.0.join(directory);
        if path.exists() {
            std::fs::remove_dir_all(path).unwrap();
        }
    }
    let snapshots = source.0.join("snapshot");
    if stale_hint {
        // The official LATEST bytes remain a hint pointing to an absent ID.
        for child in std::fs::read_dir(&snapshots).unwrap() {
            let child = child.unwrap();
            assert!(child.file_type().unwrap().is_file());
            if child.file_name() != "LATEST" {
                std::fs::remove_file(child.path()).unwrap();
            }
        }
    } else {
        std::fs::remove_dir_all(snapshots).unwrap();
    }
    assert_eq!(
        std::fs::read(source.0.join("schema/schema-0")).unwrap(),
        std::fs::read(fixture(&format!(
            "paimon-standard-v1/{profile}/schema/schema-0"
        )))
        .unwrap()
    );
    source
}

fn no_snapshot_metadata(hosted: &HostedPlugin, session: &str) {
    let overview = projected(hosted, session, json!({}));
    assert!(matches!(
        value(&overview, "Selected Snapshot"),
        Value::Absent { .. }
    ));
    assert_eq!(value(&overview, "Active file identities"), &Value::count(0));
    // Metadata does not substitute a fabricated logical count for a Query.
    assert!(matches!(
        value(&overview, "Logical table rows"),
        Value::Absent { .. }
    ));
    let selected = projected(hosted, session, json!({"section":"snapshot"}));
    assert!(matches!(value(&selected, "Snapshot"), Value::Absent { .. }));
    assert_eq!(value(&selected, "Selected Schema"), &Value::text("0"));
}

fn release_refs(hosted: &HostedPlugin, session: &str) {
    let presentation = hosted.workbench.session_presentation(session).unwrap();
    for _ in 0..presentation.run_references {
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
    assert!(hosted.workbench.session_presentation(session).is_err());
}

pub(super) fn release_empty(
    hosted: &HostedPlugin,
    ledger: &QueryMemoryLedger,
    source: &Source,
    session: &str,
) {
    release_refs(hosted, session);
    #[cfg(target_os = "macos")]
    {
        let deadline = Instant::now() + Duration::from_secs(10);
        while probe::source_fds(&source.0) != 0 {
            assert!(
                Instant::now() < deadline,
                "zero-file Session retained source descriptors"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = source;
    zero(ledger);
}

#[test]
fn private_pk_no_snapshot_mor_and_dv_use_actual_paid_jobs_with_typed_empty_schema_and_count_zero() {
    for profile in ["pk_mor", "pk_dv"] {
        for metrics in ["collect", "off"] {
            let source = schema_only(profile, metrics == "off");
            let observed = Arc::new(probe::Probe::default());
            observed.observe_root(source.0.clone());
            let eofs = Arc::new(Eofs::default());
            let (hosted, ledger) = private_hosted(&observed, Some(eofs.observer()));
            let (session, opened) = open(&hosted, &source, "private-pk-no-snapshot").unwrap();
            assert_eq!(opened.overview.query_columns, ["id", "value"]);
            no_snapshot_metadata(&hosted, &session);
            for (sql, expected) in [
                ("SELECT * FROM data", vec![]),
                ("SELECT value FROM data WHERE id=1", vec![]),
                ("SELECT COUNT(*) FROM data", vec![vec![json!(0)]]),
                ("SELECT COUNT(*) FROM data", vec![vec![json!(0)]]),
                (
                    "SELECT COUNT(*) FROM data a JOIN data b ON a.id=b.id",
                    vec![vec![json!(0)]],
                ),
            ] {
                let before = observed.executions.load(Ordering::SeqCst);
                let result = claimed(&hosted, &ledger, &session, sql, metrics);
                assert_eq!(result_rows(&result), expected);
                assert!(
                    observed.executions.load(Ordering::SeqCst) > before,
                    "NoStats COUNT must execute the original source even with no files"
                );
                if sql == "SELECT * FROM data" {
                    let (_, schema, batches) = decode_frame(&result.frame);
                    assert_eq!(schema.field(0).name(), "id");
                    assert_eq!(schema.field(0).data_type(), &DataType::Int32);
                    assert!(!schema.field(0).is_nullable());
                    assert_eq!(schema.field(1).name(), "value");
                    assert_eq!(schema.field(1).data_type(), &DataType::Utf8);
                    assert!(schema.field(1).is_nullable());
                    assert_eq!(batches.iter().map(RecordBatch::num_rows).sum::<usize>(), 0);
                }
                zero(&ledger);
                observed.retired();
            }
            assert_eq!(eofs.files.load(Ordering::SeqCst), 0);
            assert_eq!(eofs.rows.load(Ordering::SeqCst), 0);
            assert_eq!(observed.source_batches.load(Ordering::SeqCst), 0);
            assert!(observed.eofs.load(Ordering::SeqCst) > 0);
            no_snapshot_metadata(&hosted, &session);
            release_empty(&hosted, &ledger, &source, &session);
            observed.retired();
        }
    }
}

#[test]
fn private_pk_no_snapshot_required_schema_mutation_refuses_query_but_retains_frozen_metadata() {
    for profile in ["pk_mor", "pk_dv"] {
        let source = schema_only(profile, false);
        let observed = Arc::new(probe::Probe::default());
        let (hosted, ledger) = private_hosted(&observed, None);
        let (session, _) = open(&hosted, &source, "empty-required-schema").unwrap();
        let schema = source.0.join("schema/schema-0");
        let original = std::fs::read(&schema).unwrap();
        std::fs::write(&schema, b"{").unwrap();
        failed(&hosted, &ledger, &session, "sourceChanged");
        no_snapshot_metadata(&hosted, &session);
        observed.retired();
        std::fs::write(&schema, original).unwrap();
        let (recovered, _) = open(&hosted, &source, "empty-required-schema-restored").unwrap();
        assert_eq!(
            result_rows(&claimed(
                &hosted,
                &ledger,
                &recovered,
                "SELECT COUNT(*) FROM data",
                "off"
            )),
            vec![vec![json!(0)]]
        );
        observed.retired();
        // The recovered Session also owns this root: release both references
        // before checking FD-zero, rather than treating a still-live owner as a leak.
        release_refs(&hosted, &session);
        release_empty(&hosted, &ledger, &source, &recovered);
    }
}

#[test]
fn private_pk_no_snapshot_actual_final_required_schema_fence_refuses_collected_count_zero() {
    for profile in ["pk_mor", "pk_dv"] {
        let source = schema_only(profile, false);
        let observed = probe::Probe::mutate_final(source.0.join("schema/schema-0"));
        let (hosted, ledger) = private_hosted(&observed, None);
        let (session, _) = open(&hosted, &source, "empty-final-required-schema").unwrap();
        let job =
            hosted.submit_function_query("paimon.query", &session, "SELECT COUNT(*) FROM data");
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
        assert!(observed.eofs.load(Ordering::SeqCst) > 0);
        assert_eq!(observed.finals.load(Ordering::SeqCst), 1);
        no_results(&hosted, &job, &terminal);
        zero(&ledger);
        observed.retired();
        no_snapshot_metadata(&hosted, &session);
        release_empty(&hosted, &ledger, &source, &session);
    }
}

#[test]
fn private_pk_frozen_no_snapshot_stays_empty_after_new_commit_while_fresh_open_selects_snapshot() {
    let source = schema_only("pk_mor", false);
    let observed = Arc::new(probe::Probe::default());
    let (hosted, ledger) = private_hosted(&observed, None);
    let (old_session, opened) = open(&hosted, &source, "frozen-empty-before-commit").unwrap();
    let committed = Source::new("pk_mor");
    for directory in ["snapshot", "manifest", "bucket-0"] {
        std::fs::rename(committed.0.join(directory), source.0.join(directory)).unwrap();
    }
    // Existing Discovery observations are frozen after Open publication. The
    // original Required schema descriptor is unchanged; this is not a new SDK
    // rule and does not turn discovery absence into permanent Required absence.
    assert_eq!(
        result_rows(&claimed(
            &hosted,
            &ledger,
            &old_session,
            "SELECT COUNT(*) FROM data",
            "off"
        )),
        vec![vec![json!(0)]]
    );
    no_snapshot_metadata(&hosted, &old_session);
    let (fresh_session, fresh) = open(&hosted, &source, "fresh-after-real-commit").unwrap();
    assert_ne!(
        opened.overview.source_revision,
        fresh.overview.source_revision
    );
    let current = projected(&hosted, &fresh_session, json!({}));
    assert_eq!(value(&current, "Selected Snapshot"), &Value::text("4"));
    assert_eq!(
        result_rows(&claimed(
            &hosted,
            &ledger,
            &fresh_session,
            "SELECT COUNT(*) FROM data",
            "off"
        )),
        vec![vec![json!(4)]]
    );
    observed.retired();
    // Host removes presentation immediately but releases the Worker owner on
    // a background thread. Release the old references, then use the existing
    // bounded helper to wait for BOTH actual owners' source descriptors to retire.
    release_refs(&hosted, &old_session);
    release_empty(&hosted, &ledger, &source, &fresh_session);
}

#[test]
fn production_adapter_queries_no_snapshot_pk_as_typed_empty_without_fabricating_metadata_rows() {
    for profile in ["pk_mor", "pk_dv"] {
        let source = schema_only(profile, false);
        let observed = Arc::new(probe::Probe::default());
        *observed.expected_binding.lock().unwrap() = Some("target.paimon.pk-held.v1");
        let (hosted, ledger) = probe::hosted(&observed);
        let (session, opened) = open(&hosted, &source, "ordinary-empty-pk").unwrap();
        assert_eq!(opened.overview.query_columns, ["id", "value"]);
        no_snapshot_metadata(&hosted, &session);
        let all = claimed(&hosted, &ledger, &session, "SELECT * FROM data", "off");
        let (_, schema, batches) = decode_frame(&all.frame);
        assert_eq!(schema.fields().len(), 2);
        assert_eq!(schema.field(0).data_type(), &DataType::Int32);
        assert_eq!(schema.field(1).data_type(), &DataType::Utf8);
        assert!(rows(&batches).is_empty());
        let count = claimed(
            &hosted,
            &ledger,
            &session,
            "SELECT COUNT(*) FROM data",
            "off",
        );
        assert_eq!(result_rows(&count), vec![vec![json!(0)]]);
        no_snapshot_metadata(&hosted, &session);
        assert!(observed.executions.load(Ordering::SeqCst) > 0);
        release_empty(&hosted, &ledger, &source, &session);
    }
}
