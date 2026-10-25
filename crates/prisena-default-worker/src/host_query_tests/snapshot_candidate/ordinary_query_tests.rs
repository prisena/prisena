//! Actual EngineExecution uses the shared Query service and original account.
//! Named finite native P/W subdivisions remain mechanism fixtures.
use super::*;
use prisena_format_plugin_contract::{
    QuerySettingDescriptorV1, QuerySettingValueV1, default_query_settings_v1,
};
use prisena_plugin_delta::logical_component_fixture::ordinary_query_probe;

// Deliberate fixture input, selected through the actual Host preparation API.
// The unchanged declaration still defaults to 8192 and permits 512..=65536;
// this mechanism test does not qualify that whole batch-size range.
const ORDINARY_FIXTURE_BATCH_ROWS: i64 = 512;

fn submit_ordinary_query_at_minimum(
    hosted: &HostedPlugin,
    function_id: &str,
    session: &str,
    sql: &str,
) -> String {
    assert_eq!(function_id, ordinary_query_probe::FUNCTION);
    let declaration = hosted
        .workbench
        .session_query_declaration(function_id, session)
        .unwrap();
    assert!(declaration.settings.iter().any(|descriptor| matches!(
        descriptor,
        QuerySettingDescriptorV1::Integer {
            key,
            minimum: ORDINARY_FIXTURE_BATCH_ROWS,
            maximum: 65_536,
            default: 8_192,
            ..
        } if key == "queryEngine.batchSize"
    )));
    let mut settings = default_query_settings_v1(&declaration);
    let batch_rows = settings
        .values
        .iter_mut()
        .find_map(|setting| match setting {
            QuerySettingValueV1::Integer { key, value } if key == "queryEngine.batchSize" => {
                Some(value)
            }
            _ => None,
        })
        .expect("the unchanged ordinary Query declares batchSize");
    assert_eq!(*batch_rows, 8_192);
    *batch_rows = ORDINARY_FIXTURE_BATCH_ROWS;
    let partitions = settings
        .values
        .iter_mut()
        .find_map(|setting| match setting {
            QuerySettingValueV1::Integer { key, value }
                if key == "queryEngine.targetPartitions" =>
            {
                Some(value)
            }
            _ => None,
        })
        .expect("ordinary Query declares targetPartitions");
    assert_eq!(*partitions, 0, "unchanged auto default");
    *partitions = 1; // explicit finite mechanism-fixture Host input

    let prepared = hosted
        .workbench
        .prepare_session_query_with_settings(
            function_id,
            session,
            PrivateFormatPayload::new(
                serde_json::to_vec(&serde_json::json!({
                    "sql": sql,
                    "captureProfile": { "runtimeMetrics": "collect" },
                }))
                .unwrap(),
            )
            .unwrap(),
            settings,
            HostedPlugin::policy(),
        )
        .unwrap();
    hosted.workbench.submit_prepared(prepared).unwrap()
}

fn claim_ordinary_query_at_minimum(
    hosted: &HostedPlugin,
    function_id: &str,
    session: &str,
    sql: &str,
) -> ClaimedQuery {
    let job = submit_ordinary_query_at_minimum(hosted, function_id, session, sql);
    let terminal = hosted.wait_terminal(&job);
    if state(&terminal) != JobState::Succeeded {
        let (_, segment) = run_evidence_segment(hosted, &job);
        for record in segment_records(&segment) {
            if record["record"] == "planPhase" {
                eprintln!("actual failed ordinary Query plan: {record}");
            }
        }
    }
    let claimed = hosted.claim_succeeded_query(&job);
    assert!(
        claimed
            .envelope
            .settings
            .values
            .iter()
            .any(|setting| matches!(
                setting,
                QuerySettingValueV1::Integer { key, value: ORDINARY_FIXTURE_BATCH_ROWS }
                    if key == "queryEngine.batchSize"
            ))
    );
    assert!(
        claimed
            .envelope
            .settings
            .values
            .iter()
            .any(|setting| matches!(setting,
        QuerySettingValueV1::Integer { key, value: 1 } if key == "queryEngine.targetPartitions"))
    );
    let (header, _, _) = decode_frame(&claimed.frame);
    let observed = header["observedEngineOptions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|option| option["key"] == "datafusion.execution.batch_size")
        .expect("the actual executing engine reports its batch size");
    assert_eq!(observed["value"], "512");
    let partitions = header["observedEngineOptions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|option| option["key"] == "datafusion.execution.target_partitions")
        .expect("actual executing engine reports targetPartitions");
    assert_eq!(partitions["value"], "1");
    claimed
}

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
    let claimed = claim_ordinary_query_at_minimum(
        &hosted,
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
    let claimed = claim_ordinary_query_at_minimum(
        &hosted,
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
    let claimed = claim_ordinary_query_at_minimum(
        &hosted,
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
    let claimed = claim_ordinary_query_at_minimum(
        &hosted,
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
    let failed = submit_ordinary_query_at_minimum(
        &hosted,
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
    let claimed = claim_ordinary_query_at_minimum(
        &hosted,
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

#[path = "ordinary_cancel_tests.rs"]
mod ordinary_cancel_tests;
