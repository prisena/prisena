use datafusion::arrow::array::{Array, Int64Array, StringArray};
use prisena_model::document::{Block, DocumentPageResultV1, OpenDocumentResultV1, Value};

use prisena_core::{FormatJobTarget, LocalSourceSelection, PrivateFormatPayload};
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_format_plugin_contract::{WorkerJobSettingsV1, WorkerOpenReadPolicyV1};
use prisena_format_plugin_host::FrozenHostJobPolicy;
use prisena_plugin_harness::{
    HarnessError, HostedWorker, decode_frame, is_terminal, state, wait_for,
};
#[cfg(feature = "query")]
use prisena_plugin_sdk::tabular_frame::QUERY_RUN_RESULT_SCHEMA;

#[cfg(target_os = "macos")]
use crate::host_query_tests::plugin_test_support::one_spawned_worker_at_a_time;
#[cfg(feature = "query")]
use crate::host_query_tests::plugin_test_support::rows;
use crate::host_query_tests::plugin_test_support::{HostedPlugin, failure_code, fixture};

pub(super) fn decode_open_document(bytes: Vec<u8>) -> Result<OpenDocumentResultV1, HarnessError> {
    let result: OpenDocumentResultV1 = serde_json::from_slice(&bytes)?;
    result
        .validate()
        .map_err(|_| HarnessError::InvalidReply("CSV Open Document"))?;
    Ok(result)
}

fn count_preview_rows(frame: Vec<u8>) -> Result<usize, HarnessError> {
    let (_, _, decoded) = decode_frame(&frame);
    Ok(decoded.iter().map(|batch| batch.num_rows()).sum())
}

fn open_sample(hosted: &HostedPlugin) -> (String, OpenDocumentResultV1) {
    let (session, open) = hosted
        .open_file("csv.open.v1", &fixture("csv-standard-v1.csv"), b"{}")
        .unwrap();
    let result: OpenDocumentResultV1 = serde_json::from_slice(&open).unwrap();
    result.validate().unwrap();
    (session, result)
}

fn fact(result: &OpenDocumentResultV1, label: &str) -> Value {
    result.document.pages[0]
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::KeyValues { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .find(|row| row.label == label)
        .map(|row| row.value.clone())
        .unwrap_or_else(|| panic!("the Overview states {label}"))
}

#[test]
fn csv_open_returns_a_validated_document_with_its_revision() {
    let hosted = HostedPlugin::start("csv");
    let (_, result) = open_sample(&hosted);
    assert_eq!(result.overview.source_name, "csv-standard-v1.csv");
    assert_eq!(result.overview.file_size, Some(47));
    assert!(result.overview.source_revision.starts_with("rev·"));
    assert!(result.overview.warnings.is_empty());
    let pages = result
        .document
        .pages
        .iter()
        .map(|page| page.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(pages, ["overview", "schema", "sample"]);
    assert_eq!(fact(&result, "Delimiter"), Value::text("comma (detected)"));
    assert_eq!(fact(&result, "Rows"), Value::count(2));
    assert_eq!(fact(&result, "Columns"), Value::count(3));
    assert_eq!(fact(&result, "Record ending"), Value::text("LF"));
    assert_eq!(
        fact(&result, "Revision"),
        Value::revision(&result.overview.source_revision)
    );
}

#[test]
fn csv_schema_page_projects_the_inferred_columns() {
    let hosted = HostedPlugin::start("csv");
    let (session, _) = open_sample(&hosted);
    let page: DocumentPageResultV1 =
        serde_json::from_value(hosted.project("csv.schema.v1", &session, b"{}")).unwrap();
    page.validate().unwrap();
    let Some(Block::TreeTable { rows, .. }) = page
        .page
        .blocks
        .iter()
        .find(|block| matches!(block, Block::TreeTable { .. }))
    else {
        panic!("the Schema page holds the Columns table");
    };
    assert!(rows.iter().all(|row| row.depth == 1 && row.link.is_none()));
    let summary = rows
        .iter()
        .map(|row| {
            (
                row.cells[0].clone(),
                row.cells[1].clone(),
                row.cells[2].clone(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        summary,
        [
            (
                Value::text("id"),
                Value::marked("Int64", "storage.data-type.number"),
                Value::boolean(false)
            ),
            (
                Value::text("name"),
                Value::marked("Utf8", "storage.data-type.text"),
                Value::boolean(true)
            ),
            (
                Value::text("note"),
                Value::marked("Utf8", "storage.data-type.text"),
                Value::boolean(false)
            ),
        ]
    );
}

#[test]
fn csv_preview_returns_a_rows_frame_of_typed_values() {
    let hosted = HostedPlugin::start("csv");
    let (session, _) = open_sample(&hosted);
    let frame = hosted
        .live_read(
            "csv.preview.v1",
            &session,
            serde_json::json!({ "request": {}, "offset": 0, "limit": 50 }),
        )
        .unwrap();
    let (header, schema, batches) = decode_frame(&frame);
    assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
    assert_eq!(header["total"], 2);
    assert_eq!(header["retainedRows"], 2);
    assert_eq!(header["columns"][0]["type"], "Int64");
    assert_eq!(schema.fields().len(), 3);
    let ids = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(ids.value(1), 2);
    let names = batches[0]
        .column(1)
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap();
    assert!(names.is_null(1), "an empty field is a missing value");
    let notes = batches[0]
        .column(2)
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap();
    assert_eq!(notes.value(1), "two\nlines");

    let past = hosted
        .live_read(
            "csv.preview.v1",
            &session,
            serde_json::json!({ "request": {}, "offset": 5, "limit": 50 }),
        )
        .unwrap();
    let (header, _, _) = decode_frame(&past);
    assert_eq!(
        (header["offset"].as_u64(), header["retainedRows"].as_u64()),
        (Some(2), Some(0))
    );
}

#[cfg(feature = "query")]
#[test]
fn csv_query_counts_rows_through_the_host_api() {
    let hosted = HostedPlugin::start("csv");
    let (session, _) = open_sample(&hosted);
    let frame = hosted.function_query("csv.query", &session, "SELECT count(*) AS n FROM data");
    let (header, _, batches) = decode_frame(&frame);
    assert_eq!(header["schemaVersion"], QUERY_RUN_RESULT_SCHEMA);
    let count = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(count.value(0), 2);

    let frame = hosted.function_query(
        "csv.query",
        &session,
        "SELECT id, note FROM data WHERE name IS NULL",
    );
    let (_, schema, batches) = decode_frame(&frame);
    assert_eq!(schema.field(0).data_type().to_string(), "Int64");
    assert_eq!(rows(&batches), 1);
}

#[test]
fn csv_open_refuses_a_table_member() {
    let hosted = HostedPlugin::start("csv");
    let refused = hosted
        .open_file(
            "csv.open.v1",
            &fixture("csv-standard-v1.csv"),
            br#"{"tableMember":"member.csv"}"#,
        )
        .unwrap_err();
    assert_eq!(state(&refused), JobState::Failed);
    assert_eq!(failure_code(&refused).as_deref(), Some("unsupportedSource"));
}

#[test]
fn csv_publication_refusal_leaves_capacity_for_the_next_open() {
    let hosted = HostedPlugin::start("csv");
    let workbench = &hosted.workbench;
    let fixture = fixture("csv-standard-v1.csv");
    let policy = FrozenHostJobPolicy::new(
        0,
        WorkerJobSettingsV1::default(),
        WorkerOpenReadPolicyV1 {
            process_sessions: 1,
            ..WorkerOpenReadPolicyV1::default()
        },
    )
    .unwrap();

    let submit = |request_id: &str| {
        workbench
            .accept_local_source(
                "csv.open.v1",
                request_id,
                LocalSourceSelection::StandaloneFile(&fixture),
            )
            .unwrap();
        workbench
            .submit_job(
                "csv.open.v1",
                &FormatJobTarget::Opening {
                    open_request_id: request_id.into(),
                },
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                policy,
            )
            .unwrap()
    };
    let claim = |job: &str| {
        let succeeded = hosted.wait_terminal(job);
        assert_eq!(state(&succeeded), JobState::Succeeded);
        hosted
            .claim_terminal(job, |result| decode_open_document(result.private_result))
            .unwrap()
            .receipt
            .attachment
            .unwrap()
            .session_handle
    };

    let first = claim(&submit("csv-publication-first"));
    let refused = hosted.wait_terminal(&submit("csv-publication-refused"));
    assert_eq!(state(&refused), JobState::Failed);
    assert_eq!(
        failure_code(&refused).as_deref(),
        Some("workerSessionLimit")
    );
    assert_eq!(workbench.ownership_snapshot().sessions, 1);
    hosted.project("csv.schema.v1", &first, b"{}");

    assert!(hosted.release_file(&first).unwrap());
    assert_eq!(workbench.ownership_snapshot().sessions, 0);
    let recovered = claim(&submit("csv-publication-recovered"));
    assert_ne!(first, recovered);
    assert!(hosted.release_file(&recovered).unwrap());
    assert_eq!(workbench.ownership_snapshot().sessions, 0);
}

#[test]
fn csv_reads_refuse_a_changed_file() {
    assert_changed_csv_is_refused(&HostedPlugin::start("csv"));
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires a paired local CSV development Worker in PRISENA_CSV_PROBE_WORKER"]
fn confined_csv_reads_refuse_a_changed_file() {
    let _serial = one_spawned_worker_at_a_time();
    assert_changed_csv_is_refused(&start_confined_csv());
}

#[cfg(target_os = "macos")]
fn start_confined_csv() -> HostedWorker {
    let binary = std::env::var_os("PRISENA_CSV_PROBE_WORKER")
        .expect("set PRISENA_CSV_PROBE_WORKER to the paired Worker executable");
    HostedWorker::spawn(
        std::path::Path::new(&binary),
        &crate::native_platform(),
        "csv",
        false,
    )
    .unwrap()
}

#[cfg(all(
    target_os = "macos",
    feature = "query",
    feature = "query-test-controls"
))]
#[test]
#[ignore = "requires a paired CSV development Worker with Query test controls"]
fn confined_csv_cancel_preserves_the_open_session() {
    let _serial = one_spawned_worker_at_a_time();
    let hosted = start_confined_csv();
    let (session, _) = hosted
        .open_file(
            "csv.open.v1",
            "csv-cancel-open",
            &fixture("csv-standard-v1.csv"),
            b"{}",
            decode_open_document,
        )
        .unwrap();
    let job = hosted
        .submit_query(
            "csv.query",
            &session,
            "/* prisena-test:hold */ SELECT COUNT(*) FROM data",
            "off",
        )
        .unwrap();
    wait_for(&hosted.workbench, &job, |snapshot| {
        state(snapshot) == JobState::Running
            && snapshot
                .progress
                .as_ref()
                .and_then(|progress| progress.phase.as_deref())
                == Some("hold")
    })
    .unwrap();
    hosted.workbench.cancel_job(&job).unwrap();
    let terminal = wait_for(&hosted.workbench, &job, is_terminal).unwrap();
    assert_eq!(state(&terminal), JobState::Canceled);

    let preview = hosted
        .live_read(
            "csv.preview.v1",
            &session,
            br#"{"request":{},"offset":0,"limit":10}"#,
            count_preview_rows,
        )
        .unwrap();
    assert_eq!(preview, 2);
    assert!(hosted.release_file(&session).unwrap());
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
}

fn assert_changed_csv_is_refused(hosted: &HostedWorker) {
    let directory = std::env::temp_dir().join(format!(
        "prisena-csv-changed-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("changing.csv");
    std::fs::write(&path, "id,name\n1,Ada\n").unwrap();
    let path = path.canonicalize().unwrap();
    let (session, _) = hosted
        .open_file(
            "csv.open.v1",
            "csv-changing",
            &path,
            b"{}",
            decode_open_document,
        )
        .unwrap();
    let request = br#"{"request":{},"offset":0,"limit":10}"#;
    let rows = hosted
        .live_read("csv.preview.v1", &session, request, count_preview_rows)
        .unwrap();
    assert_eq!(rows, 1);

    std::fs::write(&path, "id,name\n1,Ada\n2,Grace\n").unwrap();
    let preview = hosted
        .submit_live_read("csv.preview.v1", &session, request)
        .unwrap();
    let preview = wait_for(&hosted.workbench, &preview, is_terminal).unwrap();
    assert_eq!(state(&preview), JobState::Failed);
    assert_eq!(failure_code(&preview).as_deref(), Some("sourceChanged"));
    #[cfg(feature = "query")]
    {
        let query = hosted
            .submit_query("csv.query", &session, "SELECT * FROM data", "off")
            .unwrap();
        let snapshot = wait_for(&hosted.workbench, &query, is_terminal).unwrap();
        assert_eq!(state(&snapshot), JobState::Failed);
        assert_eq!(failure_code(&snapshot).as_deref(), Some("sourceChanged"));
        let origin = snapshot.failure.as_ref().unwrap().origin.as_deref();
        assert!(
            origin.is_some_and(
                |site| site.starts_with("crates/prisena-plugin-sdk/src/local_source.rs:")
            ),
            "{origin:?}"
        );
    }
    assert!(hosted.release_file(&session).unwrap());
    assert_eq!(hosted.workbench.ownership_snapshot().sessions, 0);
    std::fs::remove_dir_all(&directory).unwrap();
}
