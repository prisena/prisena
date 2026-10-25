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

#[derive(Clone, Copy, Debug)]
enum OrdinarySettings {
    MinimumSingle,
    Defaults,
}
impl OrdinarySettings {
    fn frozen(self) -> (i64, i64) {
        match self {
            Self::MinimumSingle => (ORDINARY_FIXTURE_BATCH_ROWS, 1),
            Self::Defaults => (8_192, 0),
        }
    }
    fn observed_partitions(self) -> usize {
        match self {
            Self::MinimumSingle => 1,
            // Same pinned default constructor used by prepare_query_context.
            // Caller-paid oracle only, never an executing replacement Session.
            Self::Defaults => datafusion::prelude::SessionConfig::new().target_partitions(),
        }
    }
}

fn submit_ordinary_query_at_minimum(
    hosted: &HostedPlugin,
    function_id: &str,
    session: &str,
    sql: &str,
) -> String {
    submit_ordinary_query_with_settings(
        hosted,
        function_id,
        session,
        sql,
        OrdinarySettings::MinimumSingle,
    )
}

fn submit_ordinary_query_with_settings(
    hosted: &HostedPlugin,
    function_id: &str,
    session: &str,
    sql: &str,
    profile: OrdinarySettings,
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
    if matches!(profile, OrdinarySettings::MinimumSingle) {
        *batch_rows = ORDINARY_FIXTURE_BATCH_ROWS;
    }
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
    if matches!(profile, OrdinarySettings::MinimumSingle) {
        *partitions = 1; // explicit finite mechanism-fixture Host input
    }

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
    claim_ordinary_query_with_settings(
        hosted,
        function_id,
        session,
        sql,
        OrdinarySettings::MinimumSingle,
    )
}

fn claim_ordinary_query_with_settings(
    hosted: &HostedPlugin,
    function_id: &str,
    session: &str,
    sql: &str,
    profile: OrdinarySettings,
) -> ClaimedQuery {
    let job = submit_ordinary_query_with_settings(hosted, function_id, session, sql, profile);
    let (batch_rows, frozen_partitions) = profile.frozen();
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
                QuerySettingValueV1::Integer { key, value }
                    if key == "queryEngine.batchSize" && *value == batch_rows
            ))
    );
    assert!(
        claimed
            .envelope
            .settings
            .values
            .iter()
            .any(|setting| matches!(setting,
        QuerySettingValueV1::Integer { key, value } if key == "queryEngine.targetPartitions" && *value == frozen_partitions))
    );
    let (header, _, _) = decode_frame(&claimed.frame);
    let observed = header["observedEngineOptions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|option| option["key"] == "datafusion.execution.batch_size")
        .expect("the actual executing engine reports its batch size");
    assert_eq!(observed["value"], batch_rows.to_string());
    let partitions = header["observedEngineOptions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|option| option["key"] == "datafusion.execution.target_partitions")
        .expect("actual executing engine reports targetPartitions");
    assert_eq!(
        partitions["value"],
        profile.observed_partitions().to_string()
    );
    claimed
}

#[test]
fn actual_delta_ordinary_query_service_runs_windows_count_zero_rows_and_recovers_after_error() {
    run_ordinary_child(
        concat!(
            module_path!(),
            "::actual_delta_ordinary_query_service_runs_windows_count_zero_rows_and_recovers_after_error"
        ),
        "PRISENA_ORDINARY_DELTA_QUERY_CHILD",
        OrdinarySettings::MinimumSingle,
    );
}

#[test]
fn actual_delta_ordinary_defaults_run_windows_count_zero_rows_and_recover_after_error() {
    run_ordinary_child(
        concat!(
            module_path!(),
            "::actual_delta_ordinary_defaults_run_windows_count_zero_rows_and_recover_after_error"
        ),
        "PRISENA_ORDINARY_DELTA_DEFAULTS_CHILD",
        OrdinarySettings::Defaults,
    );
}

fn run_ordinary_child(full: &str, child: &str, profile: OrdinarySettings) {
    // Both complete six-Job cases are distinct exact children. All six actual
    // submissions still share that child's Host/File Session/Worker. Ordinary
    // defaults remain8192/auto0; the earlier512/1 fixture remains separate.
    if std::env::var(child).as_deref() != Ok("v1") {
        let exact = full.split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([exact, "--exact", "--nocapture", "--test-threads=1"])
            .env(child, "v1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "ordinary Query {profile:?} child failed: {stdout}\n{stderr}"
        );
        assert!(
            stdout.contains("test result: ok. 1 passed; 0 failed; 0 ignored;"),
            "exact six-Job child must execute one test: {stdout}"
        );
        eprintln!("ordinary Query {profile:?} child stdout={stdout} stderr={stderr}");
        return;
    }
    run_ordinary_six_jobs(profile);
}

fn run_ordinary_six_jobs(profile: OrdinarySettings) {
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
    eprintln!(
        "ordinary Query {profile:?} next statement at line {}",
        line!()
    );
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        match profile {
            OrdinarySettings::MinimumSingle => "SELECT value FROM data LIMIT 7 OFFSET 5",
            // Auto repartition has no unordered row-order promise. This
            // explicit sort strengthens the deterministic value oracle and
            // exercises the full default queue, rather than relying on LIMIT
            // pushdown leaving one lucky first batch.
            OrdinarySettings::Defaults => "SELECT value FROM data ORDER BY value LIMIT 7 OFFSET 5",
        },
        profile,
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
    eprintln!(
        "ordinary Query {profile:?} next statement at line {}",
        line!()
    );
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n, SUM(value) AS total FROM data",
        profile,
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
    eprintln!(
        "ordinary Query {profile:?} next statement at line {}",
        line!()
    );
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n FROM data",
        profile,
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
    eprintln!(
        "ordinary Query {profile:?} next statement at line {}",
        line!()
    );
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT value FROM data LIMIT 0",
        profile,
    );
    let (_, schema, batches) = decode_frame(&claimed.frame);
    assert_eq!(schema.fields().len(), 1);
    assert_eq!(rows(&batches), 0);
    drop(batches);
    drop(schema);
    drop(claimed);
    // A genuine planning error must not retain a native source/payment or
    // poison the next ordinary Job on the same File Session/Worker.
    let failed = submit_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT missing_column FROM data",
        profile,
    );
    let terminal = hosted.wait_terminal(&failed);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("queryPlanningFailed")
    );
    eprintln!(
        "ordinary Query {profile:?} next statement at line {}",
        line!()
    );
    let claimed = claim_ordinary_query_with_settings(
        &hosted,
        ordinary_query_probe::FUNCTION,
        &session,
        "SELECT COUNT(*) AS n FROM data",
        profile,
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

#[path = "ordinary_input_tests.rs"]
mod ordinary_input_tests;
