//! Actual EngineExecution uses the shared Query service and original account.
//! Named finite native P/W subdivisions remain mechanism fixtures.
use super::*;
use prisena_plugin_delta::logical_component_fixture::ordinary_query_probe;

#[test]
fn actual_delta_ordinary_query_service_runs_windows_count_zero_rows_and_recovers_after_error() {
    // Isolate process-wide tracing history from the legacy diagnostics-off C
    // fixtures. All six actual Jobs still share this child's Host/File Session.
    const CHILD: &str = "PRISENA_ORDINARY_DELTA_QUERY_CHILD";
    if std::env::var(CHILD).as_deref() != Ok("v1") {
        let full = concat!(
            module_path!(),
            "::actual_delta_ordinary_query_service_runs_windows_count_zero_rows_and_recovers_after_error"
        );
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(CHILD, "v1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "ordinary Query child failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        eprintln!(
            "ordinary Query child stdout={} stderr={}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let source = Source::new();
    let root = range_fixture(&source);
    let path = root.join("part.parquet");
    let adapter = ordinary_query_probe::create(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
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
    let hosted = HostedPlugin::serve(
        "delta",
        ordinary_query_probe::MANIFEST.provider_id(),
        assembly,
        None,
    );
    let (session, document) = open_table(&hosted, &root, "ordinary-delta-open", b"{}").unwrap();
    let document: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&document).unwrap();
    assert_eq!(source_descriptor_count::<8>(&path), 1);
    eprintln!("ordinary Query next statement at line {}", line!());
    let claimed = hosted.claim_function_query(
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT value FROM data LIMIT 7 OFFSET 5",
    );
    let (header, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(rows(&batches), 7);
    assert_eq!(header["coverage"]["totalRows"], 7);
    let mut next = 5;
    for batch in &batches {
        let values = batch
            .column(0)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int64Array>()
            .unwrap();
        for value in values.values() {
            assert_eq!(*value, next);
            next += 1;
        }
    }
    assert_eq!(next, 12);
    assert_eq!(
        claimed.envelope.target.revision,
        prisena_plugin_sdk::plugin_support::query_revision(&document.overview.source_revision)
    );
    drop(batches);
    drop(claimed);
    eprintln!("ordinary Query next statement at line {}", line!());
    let claimed = hosted.claim_function_query(
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n, SUM(value) AS total FROM data",
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(rows(&batches), 1);
    let batch = &batches[0];
    assert_eq!(
        batch
            .column(0)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int64Array>()
            .unwrap()
            .value(0),
        16_384
    );
    assert_eq!(
        batch
            .column(1)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int64Array>()
            .unwrap()
            .value(0),
        134_209_536
    );
    drop(batches);
    drop(claimed);
    // COUNT's zero physical projection reads genuine source rows; no Add stats
    // or manufactured empty batch supplies the cardinality.
    eprintln!("ordinary Query next statement at line {}", line!());
    let claimed = hosted.claim_function_query(
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n FROM data",
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(rows(&batches), 1);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int64Array>()
            .unwrap()
            .value(0),
        16_384
    );
    drop(batches);
    drop(claimed);
    eprintln!("ordinary Query next statement at line {}", line!());
    let claimed = hosted.claim_function_query(
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT value FROM data LIMIT 0",
    );
    let (_, schema, batches) = decode_frame(&claimed.frame);
    assert_eq!(schema.fields().len(), 1);
    assert_eq!(rows(&batches), 0);
    drop(batches);
    drop(schema);
    drop(claimed);
    // A genuine planning error must not retain a native source/payment or
    // poison the next ordinary Job on the same File Session/Worker.
    let failed = hosted.submit_function_query(
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT missing_column FROM data",
    );
    let terminal = hosted.wait_terminal(&failed);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("queryPlanningFailed")
    );
    eprintln!("ordinary Query next statement at line {}", line!());
    let claimed = hosted.claim_function_query(
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n FROM data",
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<datafusion::arrow::array::Int64Array>()
            .unwrap()
            .value(0),
        16_384
    );
    drop(batches);
    drop(claimed);
    assert!(hosted.connection.is_live());
    assert_eq!(source_descriptor_count::<8>(&path), 1);
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    wait_source_closed(&path);
    assert!(hosted.connection.is_live());
    assert_eq!(
        hosted.workbench.ownership_snapshot().fetched_result_bytes,
        0
    );
}
