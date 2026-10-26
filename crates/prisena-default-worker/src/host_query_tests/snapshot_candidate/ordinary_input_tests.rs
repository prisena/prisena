//! Real ordinary Query over empty files and a changed held source.
//! Caller-paid fixture generation is separate from original format P/C/W.
use super::*;
use datafusion::arrow::array::Int64Array;
use std::{fs::OpenOptions, io::Write, path::Path};

fn ordinary_host(root: &Path) -> HostedPlugin {
    let adapter = ordinary_query_probe::create(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        root,
        ordinary_query_probe::FixtureBudget {
            planning_bytes: 48 * 1024 * 1024,
            native_preparation_bytes: 8 * 1024 * 1024,
            source_reads: QueryReadLimits {
                metadata_bytes: 4 * 1024 * 1024,
                data_bytes: 8 * 1024 * 1024,
                total_bytes: 12 * 1024 * 1024,
            },
        },
    );
    let assembly = crate::adapter::assemble_worker(
        &native_platform(),
        adapter,
        Some(&ordinary_query_probe::MANIFEST),
    )
    .unwrap();
    HostedPlugin::serve(
        "delta",
        ordinary_query_probe::MANIFEST.provider_id(),
        assembly,
        None,
    )
}

fn exact_child(full: &str, variable: &str) -> bool {
    if std::env::var(variable).as_deref() == Ok("v1") {
        return true;
    }
    let exact = full.split_once("::").unwrap().1;
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([exact, "--exact", "--nocapture", "--test-threads=1"])
        .env(variable, "v1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "{exact} failed: {stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("test result: ok. 1 passed; 0 failed; 0 ignored;"),
        "the exact local-input child must execute one test: {stdout}"
    );
    eprintln!("ordinary local-input child stdout={stdout} stderr={stderr}");
    false
}

fn empty_file_with_false_stats(root: &Path) {
    let path = root.join("part.parquet");
    let schema = Arc::new(Schema::new(vec![Field::new(
        "value",
        DataType::Int64,
        false,
    )]));
    let mut payload = Vec::new();
    datafusion::parquet::arrow::ArrowWriter::try_new(&mut payload, schema, None)
        .unwrap()
        .close()
        .unwrap();
    std::fs::write(&path, payload).unwrap();
    {
        use datafusion::parquet::file::reader::{FileReader as _, SerializedFileReader};
        let actual = SerializedFileReader::new(std::fs::File::open(&path).unwrap()).unwrap();
        assert_eq!(actual.metadata().num_row_groups(), 0);
        assert_eq!(actual.metadata().file_metadata().num_rows(), 0);
        assert_eq!(
            actual
                .metadata()
                .file_metadata()
                .schema_descr()
                .num_columns(),
            1
        );
    }
    let log = root.join("_delta_log/00000000000000000000.json");
    let raw = std::fs::read_to_string(&log).unwrap();
    let mut actions: Vec<serde_json::Value> = raw
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let add = actions
        .iter_mut()
        .find_map(|action| action.get_mut("add"))
        .unwrap();
    add["size"] = json!(std::fs::metadata(&path).unwrap().len());
    add["stats"] = json!(
        json!({
            "numRecords": 9_999,
            "minValues": {"value": -123},
            "maxValues": {"value": 456},
            "nullCount": {"value": 0}
        })
        .to_string()
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(add["stats"].as_str().unwrap()).unwrap()["numRecords"],
        9_999
    );
    std::fs::write(
        log,
        actions
            .iter()
            .map(|action| action.to_string() + "\n")
            .collect::<String>(),
    )
    .unwrap();
}

fn release_file(hosted: &HostedPlugin, session: &str, path: &Path) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    wait_source_closed(path);
    assert!(hosted.connection.is_live());
    assert_eq!(
        hosted.workbench.ownership_snapshot().fetched_result_bytes,
        0
    );
}

#[test]
fn actual_delta_ordinary_empty_file_ignores_false_add_stats_and_keeps_schema() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_delta_ordinary_empty_file_ignores_false_add_stats_and_keeps_schema"
        ),
        "PRISENA_ORDINARY_DELTA_EMPTY_FILE_CHILD",
    ) {
        return;
    }
    let source = Source::new();
    let root = range_fixture(&source);
    empty_file_with_false_stats(&root);
    let path = root.join("part.parquet");
    let hosted = ordinary_host(&root);
    let (session, _) = open_table(&hosted, &root, "ordinary-zero-file-open", b"{}").unwrap();
    assert_eq!(source_descriptor_count::<8>(&path), 1);
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n, SUM(value) AS total FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(rows(&batches), 1);
    let count = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(
        count.value(0),
        0,
        "NoStats cannot turn the false Add hint into rows"
    );
    let sum = batches[0]
        .column(1)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert!(sum.is_null(0));
    drop(batches);
    drop(claimed);
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(rows(&batches), 1);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        0
    );
    drop(batches);
    drop(claimed);
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT value FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, schema, batches) = decode_frame(&claimed.frame);
    assert_eq!(schema.fields().len(), 1);
    assert_eq!(schema.field(0).name(), "value");
    assert_eq!(schema.field(0).data_type(), &DataType::Int64);
    assert_eq!(rows(&batches), 0);
    drop(schema);
    drop(batches);
    drop(claimed);
    assert_eq!(source_descriptor_count::<8>(&path), 1);
    release_file(&hosted, &session, &path);
}

#[test]
fn actual_delta_ordinary_changed_source_refuses_and_new_open_recovers() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_delta_ordinary_changed_source_refuses_and_new_open_recovers"
        ),
        "PRISENA_ORDINARY_DELTA_CHANGED_FILE_CHILD",
    ) {
        return;
    }
    let source = Source::new();
    let root = range_fixture(&source);
    let path = root.join("part.parquet");
    let original = std::fs::read(&path).unwrap();
    let original_mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
    let hosted = ordinary_host(&root);
    let (session, bytes) =
        open_table(&hosted, &root, "ordinary-original-source-open", b"{}").unwrap();
    let original_document: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&bytes).unwrap();
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        16_384
    );
    drop(batches);
    drop(claimed);
    OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(&[0])
        .unwrap();
    assert_eq!(
        std::fs::metadata(&path).unwrap().len(),
        original.len() as u64 + 1
    );
    let failed = submit_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n FROM data",
        OrdinarySettings::Defaults,
    );
    let terminal = hosted.wait_terminal(&failed);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    assert!(terminal.result.is_none());
    assert!(hosted.connection.is_live());
    assert_eq!(source_descriptor_count::<8>(&path), 1);
    // Restore identical bytes on the same inode, but deliberately establish a
    // different real witness. The old fixed Session cannot adopt that change.
    std::fs::write(&path, &original).unwrap();
    std::fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(std::fs::FileTimes::new().set_modified(original_mtime + Duration::from_secs(1)))
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_ne!(
        std::fs::metadata(&path).unwrap().modified().unwrap(),
        original_mtime
    );
    let failed = submit_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n FROM data",
        OrdinarySettings::Defaults,
    );
    let terminal = hosted.wait_terminal(&failed);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    assert!(terminal.result.is_none());
    release_file(&hosted, &session, &path);
    let (recovered, bytes) =
        open_table(&hosted, &root, "ordinary-restored-source-open", b"{}").unwrap();
    let recovered_document: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&bytes).unwrap();
    assert_ne!(
        recovered_document.overview.source_revision,
        original_document.overview.source_revision
    );
    assert_ne!(recovered, session);
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &recovered,
        "SELECT COUNT(*) AS n FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        16_384
    );
    assert_eq!(
        claimed.envelope.target.revision,
        prisena_plugin_sdk::plugin_support::query_revision(
            &recovered_document.overview.source_revision
        )
    );
    drop(batches);
    drop(claimed);
    assert_eq!(source_descriptor_count::<8>(&path), 1);
    release_file(&hosted, &recovered, &path);
}

#[test]
fn actual_delta_ordinary_evolved_nullable_fields_use_real_rows_and_required_fields_refuse() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_delta_ordinary_evolved_nullable_fields_use_real_rows_and_required_fields_refuse"
        ),
        "PRISENA_ORDINARY_DELTA_EVOLVED_CHILD",
    ) {
        return;
    }
    {
        let source = Source::new();
        let root = range_fixture(&source);
        add_evolved_fields(&root, true);
        let path = root.join("part.parquet");
        let hosted = ordinary_host(&root);
        let (session, _) = open_table(&hosted, &root, "ordinary-evolved-open", b"{}").unwrap();
        let claimed = claim_ordinary_query_with_settings(
            &hosted,
            ordinary_query_probe::FUNCTION,
            &session,
            "SELECT value, flag, small, added, label, payload FROM data ORDER BY value LIMIT 7 OFFSET 5",
            OrdinarySettings::Defaults,
        );
        let (_, _, batches) = decode_frame(&claimed.frame);
        assert_eq!(rows(&batches), 7);
        let mut next = 5i64;
        for batch in &batches {
            assert_eq!(batch.num_columns(), 6);
            let values = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            for row in 0..batch.num_rows() {
                assert_eq!(values.value(row), next);
                next += 1;
            }
            for (array, kind) in batch.columns()[1..].iter().zip([
                DataType::Boolean,
                DataType::Int32,
                DataType::Int64,
                DataType::Utf8,
                DataType::Binary,
            ]) {
                assert_eq!(array.data_type(), &kind);
                assert_eq!(array.null_count(), batch.num_rows());
            }
        }
        assert_eq!(next, 12);
        drop(batches);
        drop(claimed);
        // Every requested data column is missing here. A genuine physical
        // value column remains the row carrier through the checked helper.
        let claimed = claim_ordinary_query_with_settings(
            &hosted,
            ordinary_query_probe::FUNCTION,
            &session,
            "SELECT label, payload FROM data LIMIT 3",
            OrdinarySettings::Defaults,
        );
        let (_, _, batches) = decode_frame(&claimed.frame);
        assert_eq!(rows(&batches), 3);
        for batch in &batches {
            for array in batch.columns() {
                assert_eq!(array.null_count(), batch.num_rows());
            }
        }
        drop(batches);
        drop(claimed);
        let claimed = claim_ordinary_query_with_settings(
            &hosted,
            ordinary_query_probe::FUNCTION,
            &session,
            "SELECT COUNT(*) AS n, COUNT(added) AS non_null_added FROM data",
            OrdinarySettings::Defaults,
        );
        let (_, _, batches) = decode_frame(&claimed.frame);
        assert_eq!(rows(&batches), 1);
        assert_eq!(
            batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            16_384
        );
        assert_eq!(
            batches[0]
                .column(1)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            0
        );
        drop(batches);
        drop(claimed);
        release_file(&hosted, &session, &path);
    }
    {
        let source = Source::new();
        let root = range_fixture(&source);
        add_evolved_fields(&root, false);
        let path = root.join("part.parquet");
        let hosted = ordinary_host(&root);
        let (session, _) =
            open_table(&hosted, &root, "ordinary-required-field-open", b"{}").unwrap();
        let failed = submit_ordinary_query_with_settings(
            &hosted,
            ordinary_query_probe::FUNCTION,
            &session,
            "SELECT added FROM data LIMIT 1",
            OrdinarySettings::Defaults,
        );
        let terminal = hosted.wait_terminal(&failed);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("queryExecutionFailed")
        );
        // Failed Runs retain real plan/evidence without a Results payload.
        let reference = terminal
            .result
            .expect("failed execution retains its Run evidence");
        assert_eq!(reference.encoded_bytes, 0);
        let (envelope, segment) = run_evidence_segment(&hosted, &failed);
        assert!(envelope.result_coverage.is_none());
        assert!(
            segment_records(&segment)
                .iter()
                .any(|record| record["record"] == "planPhase")
        );
        hosted
            .workbench
            .accept_decoded_result(&failed, reference)
            .unwrap();
        assert!(hosted.connection.is_live());
        release_file(&hosted, &session, &path);
    }
}

#[path = "ordinary_empty_table_tests.rs"]
mod ordinary_empty_table_tests;

#[path = "ordinary_multi_add_tests.rs"]
mod ordinary_multi_add_tests;
