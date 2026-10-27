//! Ordinary generated-factory/Host/post-Seatbelt H3 gate; needs a matched Worker.
//! The test-only stock reader consumes one private checksum-verified fixture
//! copy. No oracle/parser/source control enters the Worker or native adapter.
use super::*;
use datafusion::arrow::array::{Array, ArrayRef, Int64Array, StringArray};
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::parquet::arrow::arrow_reader::{
    ArrowReaderOptions, ParquetRecordBatchReaderBuilder,
};
use prisena_model::document::{DocumentRowsHeaderV1, MAX_ROWS_WINDOW};
use std::collections::{BTreeMap, BTreeSet};

const KEY: &str = "_hoodie_record_key";
const ALL: &str = "SELECT * FROM data ORDER BY \"_hoodie_record_key\"";

struct Oracle {
    schema: SchemaRef,
    physical_order: Vec<String>,
    rows: BTreeMap<String, Vec<ArrayRef>>,
    original: Vec<u8>,
    data_headers: BTreeSet<usize>,
    footer_start: usize,
}
impl Oracle {
    fn new(fixture: &OfficialSource) -> Self {
        let entry = fixture.binding["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["path"] == fixture.selected())
            .unwrap();
        let source = fixture.source.root.join(fixture.selected());
        let original = bounded_snapshot(
            &source,
            usize::try_from(entry["bytes"].as_u64().unwrap()).unwrap(),
        );
        assert_eq!(
            format!("{:x}", Sha256::digest(&original)),
            entry["sha256"].as_str().unwrap()
        );
        // Private verified copy, outside the table namespace. No unbounded
        // re-open of the upstream ZIP or original selected path by the oracle.
        let private = fixture._outer.root.join("verified-stock-oracle.parquet");
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(private)
            .unwrap();
        file.write_all(&original).unwrap();
        file.sync_all().unwrap();
        let options = ArrowReaderOptions::new().with_skip_arrow_metadata(true);
        let builder = ParquetRecordBatchReaderBuilder::try_new_with_options(file, options).unwrap();
        let schema = builder.schema().clone();
        let footer_len = u32::from_le_bytes(
            original[original.len() - 8..original.len() - 4]
                .try_into()
                .unwrap(),
        ) as usize;
        let footer_start = original.len().checked_sub(8 + footer_len).unwrap();
        let mut data_headers = BTreeSet::new();
        for group in builder.metadata().row_groups() {
            for column in group.columns() {
                let offset = usize::try_from(column.data_page_offset()).unwrap();
                assert!((4..footer_start).contains(&offset));
                assert_ne!(
                    original[offset], 0,
                    "real data/dictionary header starts before STOP"
                );
                data_headers.insert(offset);
            }
        }
        assert!(!data_headers.is_empty());
        let batches = builder
            .with_batch_size(2)
            .build()
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        let (physical_order, rows) = keyed_rows(&schema, &batches);
        assert_eq!(
            rows.len(),
            4,
            "actual decoded original latest-member fixture rows"
        );
        assert_eq!(physical_order.len(), rows.len());
        Self {
            schema,
            physical_order,
            rows,
            original,
            data_headers,
            footer_start,
        }
    }
    fn corrupt_all_data_headers(&self) -> Vec<u8> {
        let mut changed = self.original.clone();
        for offset in &self.data_headers {
            changed[*offset] = 0;
        }
        assert_ne!(changed, self.original);
        assert_eq!(changed.len(), self.original.len());
        assert_eq!(
            &changed[self.footer_start..],
            &self.original[self.footer_start..],
            "entire original footer+trailer unchanged"
        );
        changed
    }
}
fn keyed_rows(
    schema: &SchemaRef,
    batches: &[RecordBatch],
) -> (Vec<String>, BTreeMap<String, Vec<ArrayRef>>) {
    let key_column = schema.index_of(KEY).unwrap();
    let mut order = Vec::new();
    let mut rows = BTreeMap::new();
    for batch in batches {
        assert_eq!(batch.num_columns(), schema.fields().len());
        let keys = batch
            .column(key_column)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        assert_eq!(keys.null_count(), 0);
        for row in 0..batch.num_rows() {
            let key = keys.value(row).to_owned();
            let values = batch
                .columns()
                .iter()
                .map(|array| array.slice(row, 1))
                .collect();
            assert!(
                rows.insert(key.clone(), values).is_none(),
                "original COW record keys are unique"
            );
            order.push(key);
        }
    }
    (order, rows)
}
fn assert_schema(oracle: &Oracle, actual: &SchemaRef) {
    assert_eq!(actual.fields().len(), oracle.schema.fields().len());
    for (expected, actual) in oracle.schema.fields().iter().zip(actual.fields()) {
        assert_eq!(actual.name(), expected.name());
        assert_eq!(actual.data_type(), expected.data_type());
        assert_eq!(actual.is_nullable(), expected.is_nullable());
    }
}
fn assert_window(
    oracle: &Oracle,
    schema: &SchemaRef,
    batches: &[RecordBatch],
    expected: &[String],
) {
    assert_schema(oracle, schema);
    let (order, actual) = keyed_rows(schema, batches);
    assert_eq!(order, expected);
    assert_eq!(actual.len(), expected.len());
    for key in expected {
        let before = &oracle.rows[key];
        let after = &actual[key];
        assert_eq!(before.len(), after.len());
        for (column, (a, b)) in before.iter().zip(after).enumerate() {
            assert_eq!(a.to_data(), b.to_data(), "key {key}, column {column}");
        }
    }
}
fn assert_recipe_identity(fixture: &OfficialSource, open: &OpenDocumentResultV1) {
    assert!(
        open.overview
            .source_revision
            .starts_with("hudi-cow-recipe-sha256:")
    );
    let recipe = page(open, "cow-recipe");
    assert_eq!(
        fact(recipe, "Completed requested instant"),
        &Value::text(fixture.binding["expectedLatest"].as_str().unwrap())
    );
    assert_eq!(fact(recipe, "Selected held base members"), &Value::count(1));
    let rows = recipe
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][0], Value::text(fixture.selected()));
    // H2's helper deliberately asserts no rows. Do not reuse those historical
    // callability/warning assertions after H3 is actually enabled.
}
fn query(hosted: &HostedPlugin, session: &str, sql: &str, retained_rows: u64) -> ClaimedQuery {
    let settings = WorkerJobSettingsV1 {
        result_rows: retained_rows,
        ..WorkerJobSettingsV1::default()
    };
    // These cases change retained rows (100 -> 2 -> 100). As in Settings,
    // transport and acknowledge the actual values before freezing this Job;
    // an invented future revision cannot authorize a normal Query submission.
    let registry = hosted._process.worker_registry();
    let previous = registry.worker_policy_status().unwrap();
    let revision = previous.committed_revision.checked_add(1).unwrap();
    registry
        .apply_worker_job_settings(revision, settings)
        .unwrap();
    let acknowledged = registry.worker_policy_status().unwrap();
    assert_eq!(acknowledged.committed_revision, revision);
    assert_eq!(acknowledged.applied_revision, Some(revision));
    assert!(acknowledged.constraint.is_none());
    let policy =
        FrozenHostJobPolicy::new(revision, settings, WorkerOpenReadPolicyV1::default()).unwrap();
    let job = hosted
        .workbench
        .submit_session_query(
            "hudi.query",
            session,
            PrivateFormatPayload::new(
                serde_json::to_vec(&serde_json::json!({
                    "sql": sql, "captureProfile": {"runtimeMetrics":"collect"}
                }))
                .unwrap(),
            )
            .unwrap(),
            policy,
        )
        .unwrap();
    let result = hosted.claim_succeeded_query(&job);
    let account = hosted.workbench.ownership_snapshot();
    assert_eq!(
        (
            account.jobs,
            account.fetched_result_count,
            account.fetched_result_bytes
        ),
        (0, 0, 0)
    );
    if let Some(recording) = GateRecording::begin("query") {
        recording.write("query-run.bin", &result.frame);
        recording.write("query-evidence.bin", &result.segment);
        // The Host envelope is a typed decoded projection, explicitly labelled;
        // Results and Run Evidence remain the exact already-claimed bytes.
        let envelope =
            query_result_envelope(&result.worker_job_id, result.frame.len(), &result.envelope);
        recording.write(
            "query-envelope.decoded.json",
            &serde_json::to_vec_pretty(&envelope).unwrap(),
        );
        recording.write("query.sql", sql.as_bytes());
        recording.write("host-job.txt", job.as_bytes());
        recording.write("host-session.txt", session.as_bytes());
    }
    result
}
fn failed_snapshot(hosted: &HostedPlugin, job: &str, expected: &str) -> JobSnapshot {
    let snapshot = hosted.wait_terminal(job);
    assert_eq!(state(&snapshot), JobState::Failed, "{snapshot:?}");
    assert_eq!(
        failure_code(&snapshot).as_deref(),
        Some(expected),
        "{snapshot:?}"
    );
    snapshot
}
fn failed_live_read(hosted: &HostedPlugin, job: &str, expected: &str, subject: Option<&str>) {
    let snapshot = failed_snapshot(hosted, job, expected);
    if let Some(subject) = subject {
        assert_eq!(
            snapshot
                .failure
                .as_ref()
                .and_then(|failure| failure.subject.as_deref()),
            Some(subject),
            "{snapshot:?}"
        );
    }
    assert!(snapshot.result.is_none());
    assert!(hosted.workbench.fetch_result(job).unwrap().is_none());
    forget(hosted, job);
}
fn failed_query(hosted: &HostedPlugin, job: &str, expected: &str) {
    use prisena_format_plugin_contract::QueryCaptureOutcomeV1;
    let snapshot = failed_snapshot(hosted, job, expected);
    let Some(reference) = snapshot.result.clone() else {
        // A planning/binding failure may precede any executable Run evidence.
        assert!(hosted.workbench.fetch_result(job).unwrap().is_none());
        forget(hosted, job);
        return;
    };
    // Execution failure retains only its real typed Run Evidence, never rows.
    // Use the existing Host claim/chunk protocol and acknowledge it exactly as
    // a failed Run is claimed; silently dropping this result would leak a Job.
    assert_eq!(reference.encoded_bytes, 0);
    assert!(reference.evidence_segment.is_some());
    let result = hosted.workbench.fetch_result(job).unwrap().unwrap();
    assert_eq!(result.reference, reference);
    assert!(result.private_result.is_empty());
    let worker_job = reference
        .job
        .as_ref()
        .and_then(|job| job.job_id.as_deref())
        .unwrap();
    let (envelope, segment) = run_evidence_segment(hosted, job);
    assert_eq!(envelope.run_id, worker_job);
    assert_eq!(envelope.capture, QueryCaptureOutcomeV1::Partial);
    assert!(envelope.result_coverage.is_none());
    let records = segment_records(&segment);
    let record_kinds = kinds(&records);
    assert_eq!(record_kinds.first(), Some(&"head"));
    assert_eq!(record_kinds.last(), Some(&"end"));
    // Fetch/accept validate the envelope against this actual failed Job,
    // source Session, settings, policy and Worker epoch through the Host.
    let receipt = hosted
        .workbench
        .accept_decoded_result(job, reference)
        .unwrap();
    assert_eq!(
        receipt.disposition,
        prisena_format_plugin_contract::grpc_wire::AckDisposition::Claimed
    );
    assert!(receipt.attachment.is_none());
    assert!(receipt.published_generation.is_none());
    assert!(
        hosted
            .workbench
            .fetch_evidence_chunk(job, 0)
            .unwrap()
            .is_none()
    );
    assert!(hosted.workbench.fetch_result(job).unwrap().is_none());
    assert!(hosted.workbench.job_worker(job).is_none());
    let account = hosted.workbench.ownership_snapshot();
    assert_eq!(
        (
            account.jobs,
            account.fetched_result_count,
            account.fetched_result_bytes
        ),
        (0, 0, 0)
    );
}
fn forget(hosted: &HostedPlugin, job: &str) {
    let worker = hosted.workbench.job_worker(job).unwrap();
    assert_eq!(hosted.workbench.forget_settled_jobs(&worker).unwrap(), 1);
    assert!(hosted.workbench.job_worker(job).is_none());
    let account = hosted.workbench.ownership_snapshot();
    assert_eq!(
        (
            account.jobs,
            account.fetched_result_count,
            account.fetched_result_bytes
        ),
        (0, 0, 0)
    );
}
fn stream_nodes(run: &ClaimedQuery) -> usize {
    let phases = run.plan_phases();
    let executed = phases
        .iter()
        .find(|phase| phase["phase"]["nativeId"] == "physical.executed")
        .unwrap();
    assert_eq!(executed["executionBinding"], "sameExecutionInstance");
    assert_eq!(executed["raw"]["completeness"], "complete");
    let nodes = executed["projections"][0]["nodes"].as_array().unwrap();
    assert!(
        !nodes
            .iter()
            .any(|n| n["nativeKind"] == "PlaceholderRowExec")
    );
    nodes
        .iter()
        .filter(|n| n["nativeKind"] == "StreamingTableExec")
        .count()
}
fn count(run: &ClaimedQuery, expected: usize) {
    let (header, _, batches) = decode_frame(&run.frame);
    assert_eq!(header["tables"], serde_json::json!(["data"]));
    assert_eq!(rows(&batches), 1);
    let value = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert!(!value.is_null(0));
    assert_eq!(value.value(0), expected as i64);
    assert_eq!(
        stream_nodes(run),
        1,
        "COUNT has the actual streaming source, not a statistics placeholder"
    );
    // Plan presence is not read-byte evidence. The fresh footer-preserving
    // corrupt-Page COUNT control below separately proves a real column path.
}
fn preview_job(hosted: &HostedPlugin, session: &str, offset: u64, limit: u64) -> String {
    hosted
        .workbench
        .submit_job(
            "hudi.preview.v1",
            &FormatJobTarget::Session {
                session_handle: session.into(),
            },
            PrivateFormatPayload::new(
                serde_json::to_vec(
                    &serde_json::json!({"request":{},"offset":offset,"limit":limit}),
                )
                .unwrap(),
            )
            .unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap()
}
fn preview(hosted: &HostedPlugin, session: &str, offset: u64, limit: u64) -> Vec<u8> {
    let job = preview_job(hosted, session, offset, limit);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    assert!(result.query_run.is_none());
    hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap();
    // Observe real terminal, one fetch/ack and the next same-PID requests.
    let account = hosted.workbench.ownership_snapshot();
    assert_eq!(
        (
            account.jobs,
            account.fetched_result_count,
            account.fetched_result_bytes
        ),
        (0, 0, 0)
    );
    if let Some(recording) = GateRecording::begin("preview") {
        recording.write("rows.bin", &result.private_result);
        recording.write("host-job.txt", job.as_bytes());
        recording.write("host-session.txt", session.as_bytes());
    }
    result.private_result
}
fn preview_window(oracle: &Oracle, frame: &[u8], offset: usize, limit: usize) {
    let (header, schema, batches) = decode_frame(frame);
    let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
    header.validate().unwrap();
    let start = offset.min(oracle.physical_order.len());
    let end = start.saturating_add(limit).min(oracle.physical_order.len());
    // With total=None the current Preview contract echoes the requested
    // offset even when the actual source ends before it; only slicing clamps.
    assert_eq!(header.offset, offset as u64);
    assert_eq!(header.limit, limit as u64);
    assert!(
        header.total.is_none(),
        "the current source does not publish a row population"
    );
    assert_eq!(header.retained_rows, (end - start) as u64);
    assert_window(
        oracle,
        &schema,
        &batches,
        &oracle.physical_order[start..end],
    );
}
struct RestoreSelected {
    path: PathBuf,
    backup: PathBuf,
    recovered: bool,
}
impl RestoreSelected {
    fn replace(fixture: &OfficialSource, original: &[u8], replacement: &[u8]) -> Self {
        let path = fixture.source.root.join(fixture.selected());
        assert_eq!(bounded_snapshot(&path, original.len()), original);
        let backup = fixture._outer.root.join("original-selected-backup.parquet");
        std::fs::rename(&path, &backup).unwrap();
        let restore = Self {
            path,
            backup,
            recovered: false,
        };
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&restore.path)
            .unwrap();
        out.write_all(replacement).unwrap();
        out.sync_all().unwrap();
        restore
    }
    fn recover(&mut self, original: &[u8]) {
        std::fs::remove_file(&self.path).unwrap();
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&self.path)
            .unwrap();
        out.write_all(original).unwrap();
        out.sync_all().unwrap();
        // Backup still owns the real original inode. Recovery therefore has
        // a new physical identity without assumed timestamps/revision nonces.
        assert_ne!(
            out.metadata().unwrap().ino(),
            std::fs::metadata(&self.backup).unwrap().ino()
        );
        self.recovered = true;
    }
}
impl Drop for RestoreSelected {
    fn drop(&mut self) {
        if self.recovered {
            let _ = std::fs::remove_file(&self.backup);
        } else {
            let _ = std::fs::remove_file(&self.path);
            let _ = std::fs::rename(&self.backup, &self.path);
        }
    }
}
fn retired_member(pid: libc::pid_t, identity: &std::fs::Metadata) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if held(&worker_fds(pid), identity, "REG", None) == 0 {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "live original Worker retains the released member identity"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
#[ignore = "needs matched H3 hudi-development Worker (real Query+Preview+testControls), original bound ZIP and macOS lsof"]
fn hudi_cow_spawned_worker_reads_original_rows_previews_and_recovers() {
    assert!(
        cfg!(feature = "query-test-controls"),
        "the existing development cancellation control must be compiled"
    );
    let _serialized = spawned_worker::one_spawned_worker_at_a_time();
    let fixture = official_source();
    let oracle = Oracle::new(&fixture);
    let hosted = HostedPlugin::spawn("hudi");
    assert!(hosted.describes_function("hudi.query"));
    assert!(hosted.live_reads.iter().any(|id| id == "hudi.preview"));
    let binary = spawned_worker::worker_binary();
    let children = spawned_worker::worker_children(&binary);
    assert_eq!(children.len(), 1);
    let pid = children[0];
    let endpoint = hosted.connection.diagnostic_endpoint().unwrap();
    assert!(endpoint.set_generation(1));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if endpoint.drain().iter().any(|p| p.kind == Kind::Ready) {
            break;
        }
        assert!(Instant::now() < deadline, "no actual post-Seatbelt Ready");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(endpoint.set_generation(0));
    let (session, opened) = open(&hosted, &fixture.source, "h3-original-rows");
    assert_recipe_identity(&fixture, &opened);
    let selected_path = fixture.source.root.join(fixture.selected());
    let original_identity = std::fs::metadata(&selected_path).unwrap();
    assert!(
        held(
            &worker_fds(pid),
            &original_identity,
            "REG",
            Some(&selected_path)
        ) > 0
    );

    let all = query(&hosted, &session, ALL, 100);
    let (header, schema, batches) = decode_frame(&all.frame);
    assert_eq!(header["coverage"]["totalRows"], oracle.rows.len());
    assert_eq!(header["coverage"]["retainedRows"], oracle.rows.len());
    let sorted = oracle.rows.keys().cloned().collect::<Vec<_>>();
    assert_window(&oracle, &schema, &batches, &sorted);
    let retained_sha = Sha256::digest(&all.frame);
    count(
        &query(&hosted, &session, "SELECT COUNT(*) AS n FROM data", 100),
        oracle.rows.len(),
    );

    let empty = query(&hosted, &session, "SELECT * FROM data LIMIT 0", 100);
    let (_, empty_schema, empty_batches) = decode_frame(&empty.frame);
    assert_schema(&oracle, &empty_schema);
    assert_eq!(
        rows(&empty_batches),
        0,
        "typed empty IPC schema comes from the real source"
    );
    let prefix = query(&hosted, &session, ALL, 2);
    let (header, schema, batches) = decode_frame(&prefix.frame);
    assert_eq!(header["coverage"]["totalRows"], oracle.rows.len());
    assert_eq!(header["coverage"]["retainedRows"], 2);
    assert!(
        prefix
            .envelope
            .result_coverage
            .as_ref()
            .unwrap()
            .complete_execution
    );
    assert_window(&oracle, &schema, &batches, &sorted[..2]);

    let join = query(
        &hosted,
        &session,
        "SELECT l.\"_hoodie_record_key\" AS left_key, r.\"_hoodie_record_key\" AS right_key FROM data l CROSS JOIN data r ORDER BY left_key, right_key",
        100,
    );
    let (_, _, batches) = decode_frame(&join.frame);
    assert_eq!(rows(&batches), oracle.rows.len() * oracle.rows.len());
    assert_eq!(
        stream_nodes(&join),
        2,
        "two actual streaming plan branches share the one Query policy"
    );
    let mut pairs = BTreeSet::new();
    for batch in batches {
        let left = batch
            .column(0)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        let right = batch
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap();
        assert_eq!(left.null_count() + right.null_count(), 0);
        for row in 0..batch.num_rows() {
            pairs.insert((left.value(row).to_owned(), right.value(row).to_owned()));
        }
    }
    let expected = sorted
        .iter()
        .flat_map(|a| sorted.iter().map(move |b| (a.clone(), b.clone())))
        .collect::<BTreeSet<_>>();
    assert_eq!(pairs, expected);
    let write = hosted.submit_function_query(
        "hudi.query",
        &session,
        "CREATE TABLE forbidden AS SELECT * FROM data",
    );
    failed_query(&hosted, &write, "queryPlanningFailed");

    preview_window(&oracle, &preview(&hosted, &session, 0, 2), 0, 2);
    assert_eq!(spawned_worker::worker_children(&binary), vec![pid]);
    preview_window(
        &oracle,
        &preview(&hosted, &session, (oracle.rows.len() - 1) as u64, 2),
        oracle.rows.len() - 1,
        2,
    );
    preview_window(&oracle, &preview(&hosted, &session, 10_000, 2), 10_000, 2);
    for limit in [0, MAX_ROWS_WINDOW + 1] {
        let invalid = preview_job(&hosted, &session, 0, limit);
        failed_live_read(
            &hosted,
            &invalid,
            "invalidDocument",
            Some("documentLimitExceeded"),
        );
    }
    preview_window(&oracle, &preview(&hosted, &session, 0, 2), 0, 2);
    assert_eq!(spawned_worker::worker_children(&binary), vec![pid]);

    let bad = oracle.corrupt_all_data_headers();
    let mut restore = RestoreSelected::replace(&fixture, &oracle.original, &bad);
    let bad_identity = std::fs::metadata(&selected_path).unwrap();
    assert_ne!(
        std::fs::metadata(&selected_path).unwrap().ino(),
        original_identity.ino()
    );
    let changed =
        hosted.submit_function_query("hudi.query", &session, "SELECT COUNT(*) AS n FROM data");
    failed_query(&hosted, &changed, "sourceChanged");
    let changed_preview = preview_job(&hosted, &session, 0, 2);
    failed_live_read(&hosted, &changed_preview, "sourceChanged", None);
    let (bad_session, bad_open) = open(&hosted, &fixture.source, "h3-fresh-corrupt-pages");
    assert_recipe_identity(&fixture, &bad_open);
    assert_ne!(
        opened.overview.source_revision,
        bad_open.overview.source_revision
    );
    let no_stats =
        hosted.submit_function_query("hudi.query", &bad_session, "SELECT COUNT(*) AS n FROM data");
    failed_query(&hosted, &no_stats, "hudiMalformedPhysical");
    release(&hosted, &bad_session);
    retired_member(pid, &bad_identity);
    restore.recover(&oracle.original);
    assert_eq!(
        bounded_snapshot(&selected_path, oracle.original.len()),
        oracle.original
    );
    let (fresh, fresh_open) = open(&hosted, &fixture.source, "h3-restored-source");
    assert_recipe_identity(&fixture, &fresh_open);
    assert_ne!(
        opened.overview.source_revision,
        fresh_open.overview.source_revision
    );
    let fresh_run = query(&hosted, &fresh, ALL, 100);
    assert_ne!(
        all.envelope.target.revision,
        fresh_run.envelope.target.revision
    );
    let (_, schema, batches) = decode_frame(&fresh_run.frame);
    assert_window(&oracle, &schema, &batches, &sorted);
    preview_window(&oracle, &preview(&hosted, &fresh, 0, 2), 0, 2);

    // Existing development hold exercises Host/ordinary Worker cancellation.
    // It does NOT claim a deterministic cancellation inside Hudi range decoding.
    let held_job = hosted.submit_function_query(
        "hudi.query",
        &fresh,
        "/* prisena-test:hold */ SELECT * FROM data",
    );
    hosted.wait_for(&held_job, |s| {
        s.progress.as_ref().and_then(|p| p.phase.as_deref()) == Some("hold")
    });
    hosted.workbench.cancel_job(&held_job).unwrap();
    let canceled = hosted.wait_terminal(&held_job);
    assert_eq!(state(&canceled), JobState::Canceled, "{canceled:?}");
    assert!(canceled.result.is_none());
    forget(&hosted, &held_job);
    count(
        &query(&hosted, &fresh, "SELECT COUNT(*) AS n FROM data", 100),
        oracle.rows.len(),
    );
    preview_window(&oracle, &preview(&hosted, &fresh, 0, 2), 0, 2);
    assert_eq!(spawned_worker::worker_children(&binary), vec![pid]);

    release(&hosted, &session);
    release(&hosted, &fresh);
    worker_source_released(pid, &fixture.source.root);
    retired_member(pid, &original_identity);
    drop(restore);
    assert_eq!(Sha256::digest(&all.frame), retained_sha);
    let (_, schema, batches) = decode_frame(&all.frame);
    assert_window(&oracle, &schema, &batches, &sorted);
    assert_eq!(spawned_worker::worker_children(&binary), vec![pid]);
    // Terminal + next same-PID request and live FD retirement are observed.
    // They are not substitutes for native Some pool/Layout/account-zero units.
    let retired = hosted.workbench.ownership_snapshot();
    assert_eq!(
        (
            retired.sessions,
            retired.jobs,
            retired.fetched_result_count,
            retired.fetched_result_bytes
        ),
        (0, 0, 0, 0)
    );
    // Workbench shutdown only fences/releases owner routes; with all routes
    // retired above it does not send WorkerConnection Shutdown or close lanes.
    hosted.workbench.shutdown().unwrap();
    assert!(hosted.connection.is_live());
    hosted.connection.shutdown().expect(
        "the actual Worker must return the nonce-correlated clean gRPC Shutdown acknowledgement",
    );
    assert!(!hosted.connection.is_live());
    drop(endpoint);
    drop(hosted);
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );
    let (_, schema, batches) = decode_frame(&all.frame);
    assert_window(&oracle, &schema, &batches, &sorted);
    // A clean correlated gRPC Job-runtime acknowledgement and actual reap were
    // observed separately. The public supervisor does not expose the startup
    // control-lane exit disposition, so no no-fallback claim is made.
}

// Actual generated-factory MOR row gate; ignored until explicitly qualified.
#[path = "hudi_mor_rows_spawned_tests.rs"]
mod mor_rows_gate;
