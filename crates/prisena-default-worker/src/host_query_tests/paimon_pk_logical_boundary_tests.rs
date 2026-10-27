//! SOURCE-ONLY / UNCOMPILED / UNRUN current-Job regressions over sealed Java
//! fixtures. Observer cases and normal-factory positive cases remain source-only.
//! Every source grant/Open/Query/Task/fence/account is supplied by the ordinary
//! Host helpers; no reader, Recipe, Task, runtime, issuer or ledger is invented.
use super::*;

const CORPUS: &str = "paimon-p5-empty-rowkind-v1";
const FILES: usize = 16;
const MAX_STATEMENTS: usize = 8;
const LITERALS: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../test-data/paimon-p5-empty-rowkind-v1/literal-expectations.json"
));
const PHYSICAL: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../test-data/paimon-p5-empty-rowkind-v1/physical-observations.json"
));

#[derive(Clone, Copy)]
struct Case {
    table: &'static str,
    // None is explicitly derived selection, not a fabricated official case or ID0.
    snapshot: Option<i64>,
    commit: &'static str,
    rows: &'static [(i32, &'static str)],
    physical: &'static [u64],
}
fn want(rows: &[(i32, &str)]) -> Vec<Vec<JsonValue>> {
    rows.iter()
        .map(|(id, value)| vec![json!(id), json!(value)])
        .collect()
}
fn sealed_case(case: Case) -> JsonValue {
    let literals: JsonValue = serde_json::from_str(LITERALS).unwrap();
    assert_eq!(literals["caseCount"], 14);
    assert!(case.physical.len() <= FILES);
    let snapshot = case
        .snapshot
        .expect("None has no official selected-Snapshot oracle");
    let selected = literals["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|selected| {
            selected["actualTable"] == case.table && selected["snapshotId"] == snapshot
        })
        .unwrap()
        .clone();
    assert_eq!(selected["snapshotExists"], true);
    assert_eq!(selected["schemaId"], 0);
    assert_eq!(selected["commitKind"], case.commit);
    assert_eq!(selected["literalRows"], json!(want(case.rows)));
    assert_eq!(selected["logicalCount"], case.rows.len());
    assert_eq!(selected["actualActiveFileCount"], case.physical.len());
    assert_eq!(
        selected["actualRawPhysicalRows"],
        case.physical.iter().sum::<u64>()
    );
    assert_eq!(selected["officialObservation"]["literalPassed"], true);
    assert_eq!(selected["officialObservation"]["defaultBatchReader"], true);
    let physical: JsonValue = serde_json::from_str(PHYSICAL).unwrap();
    let mut measured = Vec::new(); // caller-paid small oracle work, not a Query owner
    for file in selected["activeFiles"].as_array().unwrap() {
        let actual = physical["physicalFiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|actual| actual["fixtureMember"] == file["fixtureMember"])
            .unwrap();
        assert_eq!(actual["sha256"], file["sha256"]);
        assert_eq!(actual["actualTable"], case.table);
        let rows = actual["rows"].as_array().unwrap();
        assert_eq!(actual["actualPhysicalRows"], rows.len());
        assert_eq!(file["actualPhysicalRows"], rows.len());
        assert_eq!(
            file["actualRowKinds"],
            JsonValue::Array(
                rows.iter()
                    .map(|row| row["values"]["_VALUE_KIND"].clone())
                    .collect()
            )
        );
        measured.push(rows.len() as u64);
    }
    let mut literal = case.physical.to_vec();
    measured.sort_unstable();
    literal.sort_unstable();
    assert_eq!(measured, literal);
    // Snapshot totals are declarations. They are deliberately never used to
    // seed actual EOF, cache geometry, count answers or deletion masks.
    selected
}

fn selected_source(case: Case) -> Source {
    let source = Source::from_corpus(CORPUS, &format!("tables/{}", case.table));
    let snapshots = source.0.join("snapshot");
    let mut records = 0;
    for child in std::fs::read_dir(snapshots).unwrap() {
        let child = child.unwrap();
        assert!(child.file_type().unwrap().is_file());
        let name = child.file_name().into_string().unwrap();
        if let Some(id) = name.strip_prefix("snapshot-") {
            let id: i64 = id.parse().unwrap();
            assert!(id > 0 && id <= 6);
            records += 1;
            if case.snapshot.is_none_or(|selected| id > selected) {
                // Derived selection ONLY in this existing exclusive Source.
                // Keep original remaining bytes and LATEST/EARLIEST unchanged.
                std::fs::remove_file(child.path()).unwrap();
            }
        }
    }
    assert!(records > 0 && records <= 6);
    source
}

// Caller-paid fixed scalar telemetry only. This callback captures no source,
// Task, runtime, owner, reader, ledger or mask and allocates nothing on events.
#[derive(Default)]
struct Eofs16 {
    files: [AtomicUsize; FILES],
    rows: [AtomicU64; FILES],
}
#[derive(Clone, Copy)]
struct Reading {
    files: [usize; FILES],
    rows: [u64; FILES],
}
impl Eofs16 {
    fn observer(self: &Arc<Self>) -> PkObserver {
        let telemetry = Arc::clone(self);
        Arc::new(move |event| {
            if let PrivatePkTestEvent::FileEof { file, actual_rows } = event {
                assert!(file < FILES);
                assert!(actual_rows <= 16_384);
                let previous = telemetry.files[file].fetch_add(1, Ordering::SeqCst);
                assert!(previous < MAX_STATEMENTS);
                telemetry.rows[file].fetch_add(actual_rows, Ordering::SeqCst);
            }
        })
    }
    fn read(&self) -> Reading {
        Reading {
            files: self.files.each_ref().map(|n| n.load(Ordering::SeqCst)),
            rows: self.rows.each_ref().map(|n| n.load(Ordering::SeqCst)),
        }
    }
    fn complete_single_scan(&self, before: Reading, literal: &[u64]) {
        assert!(literal.len() <= FILES);
        let after = self.read();
        let mut measured = [0; FILES];
        let mut expected = [0; FILES];
        for (file, measured_rows) in measured.iter_mut().enumerate() {
            assert_eq!(
                after.files[file] - before.files[file],
                usize::from(file < literal.len()),
                "actual original file ID {file} must reach EOF once in this one-source SQL"
            );
            *measured_rows = after.rows[file] - before.rows[file];
            if file >= literal.len() {
                assert_eq!(*measured_rows, 0);
            }
        }
        expected[..literal.len()].copy_from_slice(literal);
        // Actual IDs are native bindings, not official HashMap iteration order.
        // Check every ID once and the independent row-count multiset; never
        // claim a basename/ID mapping or multiply by Probe wrapper executions.
        measured[..literal.len()].sort_unstable();
        expected[..literal.len()].sort_unstable();
        assert_eq!(&measured[..literal.len()], &expected[..literal.len()]);
        assert_eq!(measured.iter().sum::<u64>(), literal.iter().sum::<u64>());
    }
}

struct Opened {
    hosted: HostedPlugin,
    ledger: Arc<QueryMemoryLedger>,
    observed: Arc<probe::Probe>,
    telemetry: Arc<Eofs16>,
    session: String,
    case: Case,
    statements: usize,
    source: Source, // original exclusive Source outlives the Host fields
}
impl Opened {
    fn new(case: Case) -> Self {
        if case.snapshot.is_some() {
            sealed_case(case);
        }
        let source = selected_source(case);
        let observed = Arc::new(probe::Probe::default());
        observed.observe_root(source.0.clone());
        let telemetry = Arc::new(Eofs16::default());
        let (hosted, ledger) = private_hosted(&observed, Some(telemetry.observer()));
        let (session, opened) = open(&hosted, &source, "logical-boundary").unwrap();
        assert_eq!(opened.overview.query_columns, ["id", "value"]);
        let result = Self {
            hosted,
            ledger,
            observed,
            telemetry,
            session,
            case,
            statements: 0,
            source,
        };
        result.metadata();
        result
    }
    fn metadata(&self) {
        let page = projected(&self.hosted, &self.session, json!({}));
        match self.case.snapshot {
            Some(id) => assert_eq!(
                value(&page, "Selected Snapshot"),
                &Value::text(id.to_string())
            ),
            None => assert!(matches!(
                value(&page, "Selected Snapshot"),
                Value::Absent { .. }
            )),
        }
        assert_eq!(value(&page, "Selected Schema"), &Value::text("0"));
        assert_eq!(
            value(&page, "Active file identities"),
            &Value::count(u64::try_from(self.case.physical.len()).unwrap())
        );
        assert!(matches!(
            value(&page, "Logical table rows"),
            Value::Absent { .. }
        ));
        if self.case.snapshot.is_some() {
            let snapshot = projected(&self.hosted, &self.session, json!({"section":"snapshot"}));
            assert_eq!(
                value(&snapshot, "Commit kind"),
                &Value::text(self.case.commit)
            );
        }
    }
    fn query(&mut self, sql: &str, expected: Vec<Vec<JsonValue>>) {
        assert!(self.statements < MAX_STATEMENTS);
        self.statements += 1;
        let before = self.telemetry.read();
        let executions = self.observed.executions.load(Ordering::SeqCst);
        let metrics = if self.statements.is_multiple_of(2) {
            "collect"
        } else {
            "off"
        };
        let result = claimed(&self.hosted, &self.ledger, &self.session, sql, metrics);
        assert_eq!(
            canonical(result_rows(&result)),
            canonical(expected),
            "{sql}"
        );
        assert!(
            self.observed.executions.load(Ordering::SeqCst) > executions,
            "NoStats COUNT/filter must execute on the actual original Task"
        );
        self.telemetry
            .complete_single_scan(before, self.case.physical);
        if sql == "SELECT * FROM data ORDER BY id" {
            let (_, schema, batches) = decode_frame(&result.frame);
            assert_eq!(schema.fields().len(), 2);
            assert_eq!(schema.field(0).name(), "id");
            assert_eq!(schema.field(0).data_type(), &DataType::Int32);
            assert!(!schema.field(0).is_nullable());
            assert_eq!(schema.field(1).name(), "value");
            assert_eq!(schema.field(1).data_type(), &DataType::Utf8);
            assert!(schema.field(1).is_nullable());
            assert_eq!(
                batches.iter().map(RecordBatch::num_rows).sum::<usize>(),
                self.case.rows.len()
            );
        }
        if self.case.rows.is_empty() {
            assert_eq!(self.observed.source_batches.load(Ordering::SeqCst), 0);
        }
        zero(&self.ledger);
        self.observed.retired();
    }
    fn baseline(&mut self) {
        self.query("SELECT * FROM data ORDER BY id", want(self.case.rows));
        self.query(
            "SELECT COUNT(*) FROM data",
            vec![vec![json!(self.case.rows.len())]],
        );
    }
    fn finish(self) {
        self.metadata();
        release(&self.hosted, &self.ledger, &self.source, &self.session);
        self.observed.retired();
    }
}
fn release(hosted: &HostedPlugin, ledger: &QueryMemoryLedger, source: &Source, session: &str) {
    let refs = hosted.workbench.session_presentation(session).unwrap();
    assert!(usize::try_from(refs.run_references).unwrap() <= MAX_STATEMENTS);
    for _ in 0..refs.run_references {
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
    // Presentation removal starts an asynchronous Worker owner release. Wait
    // for actual descriptors; do not treat Host return as completed teardown.
    #[cfg(target_os = "macos")]
    {
        let deadline = Instant::now() + Duration::from_secs(10);
        while probe::source_fds(&source.0) != 0 {
            assert!(
                Instant::now() < deadline,
                "original Session source descriptors did not retire"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = source;
    zero(ledger);
}
fn ordinary_positive(case: Case) {
    if case.snapshot.is_some() {
        sealed_case(case);
    }
    let source = selected_source(case);
    let observed = Arc::new(probe::Probe::default());
    observed.observe_root(source.0.clone());
    *observed.expected_binding.lock().unwrap() = Some("target.paimon.pk-held.v1");
    let (hosted, ledger) = probe::hosted(&observed);
    let (session, opened) = open(&hosted, &source, "logical-boundary-production-positive").unwrap();
    assert_eq!(opened.overview.query_columns, ["id", "value"]);
    assert!(!hosted.describes_function("paimon.preview"));
    let before = projected(&hosted, &session, json!({"section":"files"}));
    let metadata = projected(&hosted, &session, json!({}));
    assert!(matches!(
        value(&metadata, "Logical table rows"),
        Value::Absent { .. }
    ));
    let key_one: Vec<_> = case
        .rows
        .iter()
        .copied()
        .filter(|(id, _)| *id == 1)
        .collect();
    for (sql, expected) in [
        ("SELECT * FROM data ORDER BY id", want(case.rows)),
        (
            "SELECT COUNT(*) FROM data",
            vec![vec![json!(case.rows.len())]],
        ),
        (
            "SELECT id,value FROM data WHERE id=1 LIMIT 1",
            want(&key_one),
        ),
    ] {
        let executions = observed.executions.load(Ordering::SeqCst);
        let result = claimed(&hosted, &ledger, &session, sql, "off");
        assert_eq!(
            canonical(result_rows(&result)),
            canonical(expected),
            "{}: {sql}",
            case.table
        );
        assert!(observed.executions.load(Ordering::SeqCst) > executions);
        zero(&ledger);
        observed.retired();
    }
    assert_eq!(
        projected(&hosted, &session, json!({"section":"files"})),
        before
    );
    assert_eq!(projected(&hosted, &session, json!({})), metadata);
    observed.retired();
    release(&hosted, &ledger, &source, &session);
}

#[test]
fn private_pk_logical_boundary_all_four_actual_rowkinds_merge_before_filter_count_and_limit() {
    for (snapshot, rows, physical) in [
        (1, &[(1, "before"), (2, "delete")][..], &[2][..]),
        (2, &[(1, "after"), (2, "delete")][..], &[2, 1][..]),
        (3, &[(2, "delete")][..], &[2, 1, 1][..]),
        (4, &[][..], &[2, 1, 1, 1][..]),
        (
            5,
            &[(1, "revived-1"), (2, "revived-2")][..],
            &[2, 1, 1, 1, 2][..],
        ),
    ] {
        let case = Case {
            table: "mor_rowkinds4",
            snapshot: Some(snapshot),
            commit: "APPEND",
            rows,
            physical,
        };
        let mut run = Opened::new(case);
        run.baseline();
        run.query(
            "SELECT id,value FROM data WHERE value='before' ORDER BY id",
            if snapshot == 1 {
                want(&[(1, "before")])
            } else {
                vec![]
            },
        );
        run.query(
            "SELECT id,value FROM data WHERE value='after' ORDER BY id",
            if snapshot == 2 {
                want(&[(1, "after")])
            } else {
                vec![]
            },
        );
        if snapshot == 5 {
            run.query("SELECT id,value FROM data WHERE value IN ('before','revived-2') ORDER BY id LIMIT 1",
                want(&[(2,"revived-2")]));
            // The sealed physical UPDATE_BEFORE is real kind1, not merely the
            // Java UPDATE_BEFORE recipe label or a fabricated Rust datum.
            let physical: JsonValue = serde_json::from_str(PHYSICAL).unwrap();
            assert!(physical["physicalFiles"].as_array().unwrap().iter()
                .filter(|file| file["actualTable"]=="mor_rowkinds4")
                .flat_map(|file| file["rows"].as_array().unwrap())
                .any(|row| row["values"]==json!({"_KEY_id":1,"_SEQUENCE_NUMBER":3,"_VALUE_KIND":1,"id":1,"value":"after"})));
        }
        run.finish();
    }
    ordinary_positive(Case {
        table: "mor_rowkinds4",
        snapshot: Some(5),
        commit: "APPEND",
        rows: &[(1, "revived-1"), (2, "revived-2")],
        physical: &[2, 1, 1, 1, 2],
    });
}

#[test]
fn private_pk_logical_boundary_natural_mor_all_delete_reads_four_raw_rows_then_reinserts() {
    for (snapshot, rows, physical, filtered) in [
        (1, &[(1, "a"), (2, "b")][..], &[2][..], &[(1, "a")][..]),
        (2, &[][..], &[2, 2][..], &[][..]),
        (
            3,
            &[(2, "revived")][..],
            &[2, 2, 1][..],
            &[(2, "revived")][..],
        ),
    ] {
        let mut run = Opened::new(Case {
            table: "mor_all_delete",
            snapshot: Some(snapshot),
            commit: "APPEND",
            rows,
            physical,
        });
        run.baseline();
        run.query(
            "SELECT id,value FROM data WHERE value IN ('a','revived') ORDER BY id LIMIT 1",
            want(filtered),
        );
        run.finish();
    }
    ordinary_positive(Case {
        table: "mor_all_delete",
        snapshot: Some(2),
        commit: "APPEND",
        rows: &[],
        physical: &[2, 2],
    });
}

#[test]
fn private_pk_logical_boundary_natural_dv_committed_empty_is_some_four_distinct_from_derived_none()
{
    for (snapshot, rows, physical, filtered) in [
        (
            Some(2),
            &[(1, "a"), (2, "b")][..],
            &[2][..],
            &[(1, "a")][..],
        ),
        (Some(4), &[][..], &[][..], &[][..]),
        (
            Some(6),
            &[(2, "revived")][..],
            &[1][..],
            &[(2, "revived")][..],
        ),
        // Derived no-selected-Snapshot copy retains official schema bytes and
        // stale hints/orphan members. No official Java None observation claimed.
        (None, &[][..], &[][..], &[][..]),
    ] {
        let case = Case {
            table: "dv_all_delete",
            snapshot,
            commit: "COMPACT",
            rows,
            physical,
        };
        if snapshot == Some(4) {
            let oracle = sealed_case(case);
            assert_eq!(oracle["selectedIndexRole"], "KnownAbsent");
            assert!(oracle["selectedPayloads"].as_array().unwrap().is_empty());
        }
        let mut run = Opened::new(case);
        run.baseline();
        run.query(
            "SELECT id,value FROM data WHERE value IN ('a','revived') ORDER BY id LIMIT 1",
            want(filtered),
        );
        run.finish();
    }
    ordinary_positive(Case {
        table: "dv_all_delete",
        snapshot: Some(4),
        commit: "COMPACT",
        rows: &[],
        physical: &[],
    });
}

#[test]
fn private_pk_logical_boundary_actual_compact_full_mask_and_one_byte_empty_payload_remain_required()
{
    for (snapshot, rows, physical, filtered) in [
        (2, &[(1, "a"), (2, "b")][..], &[2][..], &[(1, "a")][..]),
        (3, &[][..], &[2][..], &[][..]),
        (5, &[(2, "revived")][..], &[1][..], &[(2, "revived")][..]),
    ] {
        let case = Case {
            table: "dv_api_compact_fullmask",
            snapshot: Some(snapshot),
            commit: "COMPACT",
            rows,
            physical,
        };
        let oracle = sealed_case(case);
        if snapshot == 3 {
            assert_eq!(oracle["declaredSnapshotTotalRecordCount"], 2);
            assert_eq!(oracle["selectedPayloads"][0]["fileSize"], 33);
            let range = &oracle["selectedPayloads"][0]["ranges"][0];
            assert_eq!(range["actualFullSpanBytes"], 32);
            assert_eq!(range["crcPassed"], true);
            assert_eq!(range["deletedOrdinals"], json!([0, 1]));
            // Comparison evidence only; no bitmap/ordinal enters the native path.
        } else if snapshot == 5 {
            assert_eq!(oracle["selectedIndexRole"], "Complete");
            assert_eq!(oracle["selectedPayloads"][0]["fileSize"], 1);
            assert_eq!(oracle["selectedPayloads"][0]["actualVersion"], 1);
            assert!(
                oracle["selectedPayloads"][0]["ranges"]
                    .as_array()
                    .unwrap()
                    .is_empty()
            );
        }
        let mut run = Opened::new(case);
        run.baseline();
        run.query(
            "SELECT id,value FROM data WHERE value IN ('a','revived') ORDER BY id LIMIT 1",
            want(filtered),
        );
        run.finish();
    }
    // These independent copied-member negatives require the real current Job
    // reader to consume/check CRC and even the complete-empty version byte.
    for (snapshot, bytes, physical) in [(3, 33, &[2][..]), (5, 1, &[1][..])] {
        let case = Case {
            table: "dv_api_compact_fullmask",
            snapshot: Some(snapshot),
            commit: "COMPACT",
            rows: if snapshot == 3 {
                &[]
            } else {
                &[(2, "revived")]
            },
            physical,
        };
        let oracle = sealed_case(case);
        let relative = oracle["selectedPayloads"][0]["fixtureMember"]
            .as_str()
            .unwrap()
            .strip_prefix("tables/dv_api_compact_fullmask/")
            .unwrap();
        let source = selected_source(case);
        let path = source.0.join(relative);
        let mut changed = std::fs::read(&path).unwrap();
        assert_eq!(changed.len(), bytes);
        let offset = if snapshot == 3 { changed.len() - 1 } else { 0 };
        changed[offset] ^= 1;
        std::fs::write(&path, changed).unwrap(); // BEFORE Open: unchanged captured witness at Query
        let observed = Arc::new(probe::Probe::default());
        let telemetry = Arc::new(Eofs16::default());
        let (hosted, ledger) = private_hosted(&observed, Some(telemetry.observer()));
        let (session, _) = open(&hosted, &source, "logical-boundary-invalid-held-payload").unwrap();
        let metadata = projected(&hosted, &session, json!({"section":"index"}));
        let before = telemetry.read();
        let job =
            hosted.submit_function_query("paimon.query", &session, "SELECT COUNT(*) FROM data");
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        // Existing dv_failure -> Pk::Invalid -> Fault::Physical -> guard code;
        // no source mutation after Open can mask this body/version validation.
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("paimonPhysicalReadFailed")
        );
        assert_eq!(observed.source_batches.load(Ordering::SeqCst), 0);
        assert!(observed.executions.load(Ordering::SeqCst) > 0);
        if snapshot == 3 {
            telemetry.complete_single_scan(before, physical);
        } else {
            // The actual selected payload header is checked before opening any
            // physical data file, including a Complete payload with no ranges.
            telemetry.complete_single_scan(before, &[]);
        }
        no_results(&hosted, &job, &terminal);
        assert_eq!(
            projected(&hosted, &session, json!({"section":"index"})),
            metadata
        );
        zero(&ledger);
        observed.retired();
        release(&hosted, &ledger, &source, &session);
        // A different untouched Source obtains its own ordinary Host grant and
        // fresh captured witnesses in this SAME Host after the failed source.
        let healthy = selected_source(case);
        let (recovered, _) =
            open(&hosted, &healthy, "logical-boundary-held-payload-recovery").unwrap();
        let before = telemetry.read();
        assert_eq!(
            result_rows(&claimed(
                &hosted,
                &ledger,
                &recovered,
                "SELECT COUNT(*) FROM data",
                "off"
            )),
            vec![vec![json!(case.rows.len())]]
        );
        telemetry.complete_single_scan(before, case.physical);
        observed.retired();
        release(&hosted, &ledger, &healthy, &recovered);
    }
    // Real held payload changes only at the existing actual final guard after
    // physical EOF+successful mask; collected COUNT0 still cannot publish.
    let case = Case {
        table: "dv_api_compact_fullmask",
        snapshot: Some(3),
        commit: "COMPACT",
        rows: &[],
        physical: &[2],
    };
    let oracle = sealed_case(case);
    let relative = oracle["selectedPayloads"][0]["fixtureMember"]
        .as_str()
        .unwrap()
        .strip_prefix("tables/dv_api_compact_fullmask/")
        .unwrap();
    let source = selected_source(case);
    let observed = probe::Probe::mutate_final(source.0.join(relative));
    let telemetry = Arc::new(Eofs16::default());
    let (hosted, ledger) = private_hosted(&observed, Some(telemetry.observer()));
    let (session, _) = open(&hosted, &source, "logical-boundary-final-held-payload").unwrap();
    let metadata = projected(&hosted, &session, json!({"section":"index"}));
    let before = telemetry.read();
    let job = hosted.submit_function_query("paimon.query", &session, "SELECT COUNT(*) FROM data");
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    telemetry.complete_single_scan(before, case.physical);
    assert!(observed.eofs.load(Ordering::SeqCst) > 0);
    assert_eq!(observed.finals.load(Ordering::SeqCst), 1);
    assert_eq!(observed.source_batches.load(Ordering::SeqCst), 0);
    no_results(&hosted, &job, &terminal);
    assert_eq!(
        projected(&hosted, &session, json!({"section":"index"})),
        metadata
    );
    zero(&ledger);
    observed.retired();
    release(&hosted, &ledger, &source, &session);
    let healthy = selected_source(case);
    let (recovered, _) = open(&hosted, &healthy, "logical-boundary-final-fence-recovery").unwrap();
    let before = telemetry.read();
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
    telemetry.complete_single_scan(before, case.physical);
    observed.retired();
    release(&hosted, &ledger, &healthy, &recovered);
    ordinary_positive(Case {
        table: "dv_api_compact_fullmask",
        snapshot: Some(3),
        commit: "COMPACT",
        rows: &[],
        physical: &[2],
    });
}
