//! Real compiled Delta adapter/runtime/Host tests over generated local tables.
//! Fixtures contain complete JSON and real checkpoint metadata. Data Parquet
//! files are real test data, but this metadata slice never reads their rows.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use prisena_core::{FormatJobTarget, LocalSourceSelection, PrivateFormatPayload};
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_model::document::{Block, DocumentOutlineResultV1, OpenDocumentResultV1, Page, Value};
use prisena_plugin_harness::state;
use serde_json::json;

use super::fixtures::{FIXTURE_NAME, Source, linked_figure, open_table, projected, value};
use super::{checkpoint_fixtures, ordinary_fixture, row_source_tests};
use crate::host_query_tests::plugin_test_support::{HostedPlugin, export_fixture, failure_code};

#[test]
fn delta_host_opens_a_real_directory_recipe_and_every_retained_function() {
    let source = Source::new();
    let hosted = HostedPlugin::start("delta");
    let (session, open) = source.open(&hosted);
    assert_eq!(open.overview.source_name, FIXTURE_NAME);
    assert_eq!(open.overview.file_size, None);
    assert_eq!(open.overview.modified_at, None);
    assert!(open.overview.query_tables.is_empty());
    let overview = serde_json::to_value(&open.overview).unwrap();
    assert!(overview.get("fileSize").is_none());
    assert!(overview.get("modifiedAt").is_none());
    let landing = &open.document.pages[0];
    assert_eq!(linked_figure(landing, "Version"), "1");
    assert_eq!(linked_figure(landing, "Data files"), "1");
    assert_eq!(value(landing, "JSON commits"), &Value::count(2));
    assert_eq!(
        value(landing, "Captured log bytes"),
        &Value::bytes(source.log_bytes())
    );
    assert_eq!(
        hosted.describes_function("delta.query"),
        cfg!(feature = "query")
    );
    assert!(hosted.describes_function("delta.preview"));
    assert_eq!(hosted.live_reads, ["delta.physical", "delta.preview"]);
    assert!(open.overview.query_columns.is_empty());
    assert!(
        !open
            .document
            .pages
            .iter()
            .flat_map(|page| &page.blocks)
            .any(|block| matches!(block, Block::Rows { .. }))
    );
    let active = source.root.join("region=west/part-00001.parquet");
    let retired = source.root.join("region=east/part-00000.parquet");
    assert_eq!(row_source_tests::source_descriptor_count::<8>(&active), 0);
    assert_eq!(row_source_tests::source_descriptor_count::<8>(&retired), 0);
    // Query is now declared. This fixture's unadmitted configuration is a
    // native Session refusal, not an absent Host operation. In a Query build,
    // observe that precise first cause at the real Worker's terminal boundary.
    #[cfg(feature = "query")]
    for sql in ["SELECT * FROM data", "SELECT COUNT(*) FROM data"] {
        let query = hosted.submit_function_query("delta.query", &session, sql);
        let failed = hosted.wait_terminal(&query);
        assert_eq!(state(&failed), JobState::Failed, "{failed:?}");
        assert_eq!(
            failure_code(&failed).as_deref(),
            Some("deltaRowsUnsupported"),
            "{failed:?}"
        );
        assert!(
            failed.result.is_none(),
            "a refused Session publishes no rows"
        );
        assert!(
            hosted.connection.is_live(),
            "native refusal preserves this Worker"
        );
        assert_eq!(row_source_tests::source_descriptor_count::<8>(&active), 0);
        assert_eq!(row_source_tests::source_descriptor_count::<8>(&retired), 0);
    }
    let schema = projected(&hosted, &session, "delta.schema.v1", json!({}));
    assert!(
        matches!(schema.blocks.iter().find(|b| matches!(b, Block::TreeTable { .. })).unwrap(),Block::TreeTable { total:Some(4),rows,.. } if rows.iter().any(|r| r.cells[0]==Value::text("score")) && rows.iter().all(|r| r.id != "field-0"))
    );
    let history = projected(&hosted, &session, "delta.history.v1", json!({}));
    // The page opens with its figures (D26); its picture draws each real
    // commit's actions, and its listing follows.
    assert!(matches!(
        &history.blocks[0],
        Block::KeyValues {
            layout: Some(prisena_model::document::KeyValuesLayout::Metrics),
            ..
        }
    ));
    assert!(matches!(
        &history.blocks[1],
        Block::KeyValues { layout: Some(layout), rows, .. }
            if *layout == prisena_model::document::KeyValuesLayout::Series && rows.len() == 2
    ));
    let Some(Block::Table { rows, .. }) = history
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Table { .. }))
    else {
        panic!()
    };
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][2], Value::timestamp("2025-01-01T00:00:00.000Z"));
    assert_eq!(rows[1][2], Value::absent("not declared"));
    assert_eq!(rows[1][3], Value::text("MERGE"));
    let files = projected(&hosted, &session, "delta.files.v1", json!({}));
    assert!(
        matches!(files.blocks.iter().find(|b| matches!(b, Block::Table { .. })).unwrap(),Block::Table{total:Some(1),rows,..} if rows[0][1]==Value::text("region=west/part-00001.parquet") && rows[0][4]==Value::count(3))
    );
    let _: Page = projected(&hosted, &session, "delta.files.v1", json!({"file":0}));
    let outline: DocumentOutlineResultV1 =
        serde_json::from_value(hosted.project("delta.files.v1", &session, br#"{"outline":true}"#))
            .unwrap();
    outline.validate().unwrap();
    assert_eq!(outline.nodes.len(), 1);
    let _: Page = projected(&hosted, &session, "delta.metadata.v1", json!({}));
    for request in [
        json!({"section":"schema"}),
        json!({"section":"log","version":0}),
        json!({"section":"log","version":1}),
        json!({"section":"stats","file":0}),
    ] {
        projected(&hosted, &session, "delta.raw.v1", request);
    }
    for request in [
        json!({"section":"schema","offset":1}),
        json!({"section":"log","version":999}),
        json!({"section":"stats","file":999}),
    ] {
        let error = hosted
            .workbench
            .project_retained(
                "delta.raw.v1",
                &session,
                PrivateFormatPayload::new(serde_json::to_vec(&request).unwrap()).unwrap(),
            )
            .unwrap_err();
        assert_eq!(error.operation_failure.unwrap().code, "invalidWindow");
    }
    assert!(hosted.connection.is_live());
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File,)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(10);
    while row_source_tests::source_descriptor_count::<16>(&source.root) != 0
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        row_source_tests::source_descriptor_count::<16>(&source.root),
        0,
        "metadata/source descriptors drain before Worker shutdown"
    );
}

#[test]
fn delta_source_revision_binds_the_recipe_without_per_open_authority_or_clock_nonces() {
    let source = Source::new();
    let hosted = HostedPlugin::start("delta");
    let revision = |request_id| {
        let (_, bytes) = open_table(&hosted, &source.root, request_id, b"{}").unwrap();
        let open: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
        open.validate().unwrap();
        open.overview.source_revision
    };
    let first = revision("revision-first");
    assert_eq!(revision("revision-second"), first);
    let original = std::fs::read_to_string(source.log(0)).unwrap();
    let changed = original.replace("\"WRITE\"", "\"APPEND\"");
    assert_ne!(changed, original);
    std::fs::write(source.log(0), changed).unwrap();
    assert_ne!(revision("revision-changed-log"), first);
}

#[test]
fn delta_retained_projections_need_no_source_io_after_the_log_changes_or_disappears() {
    let source = Source::new();
    let hosted = HostedPlugin::start("delta");
    let (session, _) = source.open(&hosted);
    let requests = [
        ("delta.schema.v1", json!({})),
        ("delta.history.v1", json!({})),
        ("delta.files.v1", json!({})),
        ("delta.files.v1", json!({"file":0})),
        ("delta.metadata.v1", json!({})),
        ("delta.raw.v1", json!({"section":"log","version":1})),
    ];
    let before = requests
        .iter()
        .map(|(op, r)| hosted.project(op, &session, &serde_json::to_vec(r).unwrap()))
        .collect::<Vec<_>>();
    std::fs::write(source.log(0), b"changed").unwrap();
    std::fs::remove_dir_all(source.root.join("_delta_log")).unwrap();
    for ((op, r), expected) in requests.iter().zip(before) {
        assert_eq!(
            hosted.project(op, &session, &serde_json::to_vec(r).unwrap()),
            expected
        );
    }
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
}

#[test]
fn delta_open_refuses_checkpoint_dependent_or_incomplete_history_without_fallback() {
    for checkpoint in [false, true] {
        let source = Source::new();
        std::fs::remove_file(source.log(0)).unwrap();
        if checkpoint {
            std::fs::write(
                source
                    .root
                    .join("_delta_log/00000000000000000001.checkpoint.parquet"),
                b"",
            )
            .unwrap();
        }
        let hosted = HostedPlugin::start("delta");
        let failed = open_table(&hosted, &source.root, "refused-history", b"{}").unwrap_err();
        assert_eq!(state(&failed), JobState::Failed);
        assert_eq!(
            failure_code(&failed).as_deref(),
            Some("deltaInvalidMetadata")
        );
        assert!(failed.result.is_none());
    }
}
#[test]
fn delta_open_distinguishes_budgets_unsupported_actions_and_json_syntax() {
    for (content, expected) in [
        (vec![b' '; 1024 * 1024 + 1], "deltaBudgetExceeded"),
        (b"{\"futureAction\":{}}\n".to_vec(), "deltaUnsupported"),
        (b"{\"add\":{]".to_vec(), "deltaInvalidMetadata"),
    ] {
        let source = Source::new();
        std::fs::write(source.log(1), content).unwrap();
        let hosted = HostedPlugin::start("delta");
        let failed = open_table(&hosted, &source.root, "refused-source", b"{}").unwrap_err();
        assert_eq!(state(&failed), JobState::Failed);
        assert_eq!(failure_code(&failed).as_deref(), Some(expected));
        assert!(failed.result.is_none());
    }
}
#[test]
fn delta_open_preserves_native_source_failures_instead_of_calling_them_json_errors() {
    let source = Source::new();
    std::fs::remove_file(source.log(0)).unwrap();
    std::os::unix::fs::symlink(
        source.root.join("region=east/part-00000.parquet"),
        source.log(0),
    )
    .unwrap();
    let hosted = HostedPlugin::start("delta");
    let failed = open_table(&hosted, &source.root, "refused-symlink", b"{}").unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert_eq!(failure_code(&failed).as_deref(), Some("sourceChanged"));
    assert!(failed.result.is_none());
}

#[test]
fn delta_open_rejects_unadmitted_version_selection_and_nonobject_requests() {
    let source = Source::new();
    let hosted = HostedPlugin::start("delta");
    for (id, request) in [
        ("version-is-not-admitted", br#"{"version":0}"#.as_slice()),
        ("null-is-not-an-object", b"null".as_slice()),
        ("array-is-not-an-object", b"[]".as_slice()),
    ] {
        let failed = open_table(&hosted, &source.root, id, request).unwrap_err();
        assert_eq!(state(&failed), JobState::Failed);
        assert_eq!(
            failure_code(&failed).as_deref(),
            Some("privateSchemaMismatch")
        );
        assert!(failed.result.is_none());
    }
}

/// Gate before delegating to the real adapter so cancellation is deterministic
/// without substituting metadata or inventing a production source factory.
struct BeforeCapture {
    inner: Arc<dyn prisena_plugin_sdk::adapter::DefaultFormatAdapter>,
    entered: std::sync::mpsc::SyncSender<()>,
    first: AtomicBool,
}
impl prisena_plugin_sdk::adapter::DefaultFormatAdapter for BeforeCapture {
    fn contribution(
        &self,
        platform: &prisena_format_plugin_contract::PlatformIdentity,
    ) -> prisena_plugin_sdk::catalog::AdapterContribution {
        self.inner.contribution(platform)
    }
    fn execute(
        &self,
        job: prisena_format_worker_runtime::AdapterJob,
        context: prisena_format_worker_runtime::JobExecutionContext,
    ) -> Result<
        prisena_format_worker_runtime::AdapterResult,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        if self.first.swap(false, Ordering::Relaxed) {
            self.entered.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !context.is_cancelled() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(
                context.is_cancelled(),
                "the Host must cancel the gated Open"
            );
        }
        self.inner.execute(job, context)
    }
    fn project_retained(
        &self,
        request: prisena_format_worker_runtime::RetainedProjectionRequest,
    ) -> Result<
        prisena_format_worker_runtime::AdapterResult,
        prisena_format_worker_runtime::AdapterFailure,
    > {
        self.inner.project_retained(request)
    }
    fn release_session(&self, id: &str) {
        self.inner.release_session(id);
    }
    fn release_owner(&self, owner: &prisena_format_plugin_contract::grpc_wire::OwnerReference) {
        self.inner.release_owner(owner);
    }
    fn revoke_connection_revision(
        &self,
        revision: &str,
    ) -> Result<(), prisena_format_worker_runtime::AdapterFailure> {
        self.inner.revoke_connection_revision(revision)
    }
}
#[test]
fn delta_checkpoint_open_honors_host_cancellation_then_retries_real_capture() {
    let source = checkpoint_fixtures::source(checkpoint_fixtures::Topology::JsonSidecar, true);
    let (entered, receiver) = std::sync::mpsc::sync_channel(1);
    let hosted = HostedPlugin::start_with_adapter("delta", move |inner| {
        Arc::new(BeforeCapture {
            inner,
            entered,
            first: AtomicBool::new(true),
        })
    });
    hosted
        .workbench
        .accept_local_source(
            "delta.open.v1",
            "cancel-delta",
            LocalSourceSelection::TableRoot(&source.root),
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "delta.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: "cancel-delta".into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    receiver.recv_timeout(Duration::from_secs(5)).unwrap();
    hosted.workbench.cancel_job(&job).unwrap();
    let canceled = hosted.wait_terminal(&job);
    assert_eq!(state(&canceled), JobState::Canceled, "{canceled:?}");
    assert!(canceled.result.is_none());
    let (session, _) = open_table(&hosted, &source.root, "retry-after-cancel", b"{}").unwrap();
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
}

#[test]
#[ignore = "creates a persistent, create-new disposable Delta table for native smoke"]
fn write_disposable_delta_fixture() {
    let mut source = Source::new();
    eprintln!(
        "PRISENA_DELTA_FIXTURE {}",
        json!({"root":source.root,"selectedVersion":1,"activeFiles":1,"jsonCommits":2,"capturedLogBytes":source.log_bytes(),"declaredPhysicalRecords":3,"dataPayloadsAdmitted":false})
    );
    source.cleanup = None;
}

#[test]
#[ignore = "exports the existing601-row ordinary writer to explicit create-new TMP root"]
fn export_ordinary_delta_rows_for_native_acceptance() {
    let source = Source::new();
    let root = source.root.join("ordinary-native-export");
    ordinary_fixture::fixture(&root, "normal");
    export_fixture(
        &root,
        "PRISENA_DELTA_ROWS_EXPORT_ROOT",
        "delta",
        &["_delta_log/00000000000000000000.json", "part.parquet"],
        json!({"selectedVersion":0,"expectedRows":601,"expectedSumId":180300,"schema":["id","label","payload","enabled","narrow","region"]}),
    ).unwrap();
}
