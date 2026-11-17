//! Every compiled repository operation has a valid fixture and a semantic
//! assertion through the real adapter/runtime/Host path. This test-only table
//! does not register operations or generate production declarations. Adding an
//! operation without its fixture fails coverage before any requests run.
//!
//! Recognition is deliberately not a Job: its catalog declaration is checked
//! separately. Query and Generate cases exist only with their compiled features.
//! Values are decoded and retained locally before acknowledgement, so this
//! harness does not depend on native post-claim payload retention.

use std::collections::BTreeMap;

use datafusion::arrow::array::Int64Array;
use prisena_core::FormatResultReceipt;
use prisena_format_plugin_contract::grpc_wire::AckDisposition;
use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1};
use prisena_format_plugin_host::HostJobResult;
#[allow(unused_imports)] // Used by the remaining feature-gated Document fixtures.
use prisena_model::document::{Block, Value};
use prisena_model::document::{
    DocumentOutlineResultV1, DocumentPageResultV1, OpenDocumentResultV1, Page,
};
use serde_json::json;

#[cfg(feature = "plugin-hudi")]
use crate::plugin_host_tests::plugin_hudi::cow_fixture::HudiFixture;

use super::*;

pub(crate) type Exercise = fn(&HostedPlugin, &str, &OperationDeclarationV1, &Driver);

pub(crate) struct OperationFixture {
    key: &'static str,
    class: OperationClassV1,
    exercise: Exercise,
}

pub(crate) struct Driver {
    pub(crate) source: &'static str,
    pub(crate) rows: i64,
    pub(crate) open: &'static str,
    /// The tables the Open states beside `data`, each read by the Query case.
    pub(crate) query_tables: &'static [&'static str],
    pub(crate) cases: Vec<OperationFixture>,
}

pub(crate) fn case(
    key: &'static str,
    class: OperationClassV1,
    exercise: Exercise,
) -> OperationFixture {
    OperationFixture {
        key,
        class,
        exercise,
    }
}

fn driver(plugin: &str) -> Driver {
    if let Some(driver) = crate::plugin_host_tests::driver(plugin) {
        return driver;
    }
    #[allow(unused_imports)] // The generated drivers import their own operation classes.
    use OperationClassV1::{LiveRead, RetainedProjection};
    match plugin {
        #[cfg(feature = "plugin-iceberg")]
        "iceberg" => Driver {
            source: "iceberg-json-v2",
            rows: 0, // This declaration is metadata-only, with no admitted rows.
            open: "iceberg.open.v1",
            query_tables: &[],
            cases: vec![
                case("iceberg.schema.v1", RetainedProjection, iceberg_projection),
                case(
                    "iceberg.snapshots.v1",
                    RetainedProjection,
                    iceberg_projection,
                ),
                case("iceberg.history.v1", RetainedProjection, iceberg_projection),
                case(
                    "iceberg.metadata.v1",
                    RetainedProjection,
                    iceberg_projection,
                ),
                case("iceberg.raw.v1", RetainedProjection, iceberg_raw),
                case("iceberg.preview.v1", LiveRead, iceberg_ordinary_rows),
                case("iceberg.physical.v1", LiveRead, iceberg_ordinary_rows),
                #[cfg(feature = "query")]
                case(
                    "iceberg.query.v1",
                    OperationClassV1::EngineExecution,
                    iceberg_ordinary_rows,
                ),
            ],
        },
        #[cfg(feature = "plugin-delta")]
        "delta" => Driver {
            source: super::delta_documents::FIXTURE_NAME,
            rows: 0, // Metadata-only: this is not an admitted logical row total.
            open: "delta.open.v1",
            query_tables: &[],
            cases: vec![
                case("delta.actions.v1", RetainedProjection, delta_actions),
                case("delta.cdf.v1", RetainedProjection, delta_cdf),
                case("delta.schema.v1", RetainedProjection, delta_schema),
                case("delta.history.v1", RetainedProjection, delta_history),
                case("delta.files.v1", RetainedProjection, delta_files),
                case("delta.metadata.v1", RetainedProjection, delta_metadata),
                case("delta.raw.v1", RetainedProjection, delta_raw),
                case("delta.checkpoint.v1", RetainedProjection, delta_checkpoint),
                case("delta.bytes.v1", RetainedProjection, delta_checkpoint_bytes),
                case("delta.state.v1", RetainedProjection, delta_state),
                case("delta.value.v1", RetainedProjection, delta_value),
                case("delta.physical.v1", LiveRead, delta_held_footer),
                case("delta.preview.v1", LiveRead, delta_ordinary_rows),
                #[cfg(feature = "query")]
                case(
                    "delta.query.v1",
                    OperationClassV1::EngineExecution,
                    delta_ordinary_rows,
                ),
            ],
        },
        _ => panic!("compiled plugin {plugin} has no operation conformance driver"),
    }
}

fn check_coverage(driver: &Driver, declarations: &[OperationDeclarationV1]) {
    let declared = declarations
        .iter()
        .filter(|operation| operation.class != OperationClassV1::Control)
        .map(|operation| (operation.operation_key.as_str(), operation.class))
        .collect::<BTreeMap<_, _>>();
    let mut fixtures = BTreeMap::from([(driver.open, OperationClassV1::Open)]);
    for case in &driver.cases {
        assert!(
            fixtures.insert(case.key, case.class).is_none(),
            "duplicate fixture {}",
            case.key
        );
    }
    assert_eq!(
        declared, fixtures,
        "every callable operation needs a valid fixture of its declared class"
    );
}

pub(crate) fn claim<T>(
    hosted: &HostedPlugin,
    job: &str,
    decode: impl FnOnce(&HostJobResult) -> T,
) -> (T, FormatResultReceipt) {
    let snapshot = hosted.wait_terminal(job);
    assert_eq!(state(&snapshot), JobState::Succeeded, "{snapshot:?}");
    let result = hosted
        .workbench
        .fetch_result(job)
        .unwrap()
        .expect("succeeded fixture has a result");
    let decoded = decode(&result);
    let receipt = hosted
        .workbench
        .accept_decoded_result(job, result.reference)
        .unwrap();
    assert!(matches!(
        receipt.disposition,
        AckDisposition::Claimed | AckDisposition::AlreadyApplied
    ));
    (decoded, receipt)
}

pub(crate) fn read<T>(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    request: serde_json::Value,
    decode: impl FnOnce(&[u8]) -> T,
) -> T {
    let request = PrivateFormatPayload::new(serde_json::to_vec(&request).unwrap()).unwrap();
    if operation.class == OperationClassV1::RetainedProjection {
        let payload = hosted
            .workbench
            .project_retained(&operation.operation_key, session, request)
            .unwrap();
        decode(payload.as_bytes())
    } else {
        assert_eq!(operation.class, OperationClassV1::LiveRead);
        let job = hosted
            .workbench
            .submit_job(
                &operation.operation_key,
                &FormatJobTarget::Session {
                    session_handle: session.into(),
                },
                request,
                HostedPlugin::policy(),
            )
            .unwrap();
        claim(hosted, &job, |result| decode(&result.private_result)).0
    }
}

pub(crate) fn page(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    request: serde_json::Value,
    expected: &str,
) -> Page {
    read(hosted, session, operation, request, |bytes| {
        let result: DocumentPageResultV1 = serde_json::from_slice(bytes).unwrap();
        result.validate().unwrap();
        assert_eq!(result.page.id, expected);
        result.page
    })
}

pub(crate) fn outline(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    request: serde_json::Value,
    expected_first: &str,
) {
    read(hosted, session, operation, request, |bytes| {
        let result: DocumentOutlineResultV1 = serde_json::from_slice(bytes).unwrap();
        result.validate().unwrap();
        assert_eq!(
            result.nodes[0].deferred_page.as_ref().unwrap().id,
            expected_first
        );
    });
}

// These retired member routes are deliberately not restored by the local table
// plugins. In particular delta.bytes is a different, retained metadata operation.
const UNAVAILABLE_MEMBER_FUNCTIONS: [&str; 6] = [
    "child.parquet.preview",
    "child.parquet.page-introspect",
    "child.orc.preview",
    "child.orc.stream-introspect",
    "child.avro.preview",
    "child.avro.block-detail",
];

#[test]
fn table_local_limits_preserve_logical_functions_and_exclude_retired_member_routes() {
    for plugin in crate::plugin_factories::COMPILED
        .iter()
        .filter(|plugin| matches!(plugin.manifest.id, "delta" | "iceberg"))
    {
        let assembly = crate::ServedPlugin::Declared(plugin)
            .assemble(&native_platform())
            .unwrap();
        let operations = &assembly.catalog().operation_catalog().operations;
        let name = plugin.manifest.id;
        let class = |function: &str| {
            operations
                .iter()
                .find(|operation| operation.function_id == function)
                .map(|operation| operation.class)
        };
        assert_eq!(
            class(&format!("{name}.preview")),
            Some(OperationClassV1::LiveRead)
        );
        #[cfg(feature = "query")]
        assert_eq!(
            class(&format!("{name}.query")),
            Some(OperationClassV1::EngineExecution)
        );
        for suffix in UNAVAILABLE_MEMBER_FUNCTIONS {
            assert_eq!(class(&format!("{name}.{suffix}")), None);
        }
        if name == "delta" {
            assert_eq!(
                class("delta.cdf"),
                Some(OperationClassV1::RetainedProjection)
            );
            assert_eq!(
                class("delta.bytes"),
                Some(OperationClassV1::RetainedProjection)
            );
            assert_eq!(class("delta.cdf.rows"), None);
        } else {
            assert_eq!(
                class("iceberg.raw"),
                Some(OperationClassV1::RetainedProjection)
            );
        }
    }
}

fn table_local_limit_refusals_recover_same_session(
    hosted: &HostedPlugin,
    session: &str,
    plugin: &str,
) {
    use prisena_core::SelectedHostErrorCode;
    let sessions = hosted.workbench.ownership_snapshot().sessions;
    let mut unavailable = UNAVAILABLE_MEMBER_FUNCTIONS.to_vec();
    if plugin == "delta" {
        unavailable.push("cdf.rows");
    }
    for suffix in unavailable {
        let function = format!("{plugin}.{suffix}");
        assert!(!hosted.describes_function(&function));
        let refused = hosted
            .workbench
            .submit_job(
                &format!("{function}.v1"),
                &FormatJobTarget::Session {
                    session_handle: session.into(),
                },
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap_err();
        assert_eq!(refused.code, SelectedHostErrorCode::UnknownOperation);
        assert!(
            refused.operation_failure.is_none(),
            "no Worker read was dispatched"
        );
        assert_eq!(hosted.workbench.ownership_snapshot().sessions, sessions);
        let payload = hosted
            .workbench
            .project_retained(
                &format!("{plugin}.schema.v1"),
                session,
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            )
            .unwrap();
        let recovered: DocumentPageResultV1 = serde_json::from_slice(payload.as_bytes()).unwrap();
        recovered.validate().unwrap();
        assert_eq!(
            recovered.page.id,
            match plugin {
                "delta" => "schema",
                "iceberg" => "schemas",
                other => panic!("unexpected local table recovery plugin {other}"),
            }
        );
        assert!(hosted.connection.is_live());
    }
}

#[test]
fn every_compiled_operation_has_a_successful_semantic_fixture() {
    for plugin in crate::plugin_factories::COMPILED {
        // The native process-wide four-database cap also applies to this
        // ordinary Host path; serialize with the real DuckDB ownership tests.
        #[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
        let _duckdb_serial = (plugin.manifest.id == "duckdb").then(|| {
            crate::plugin_host_tests::plugin_duckdb::fixtures::NATIVE
                .lock()
                .unwrap()
        });
        let driver = driver(plugin.manifest.id);
        let assembly = crate::ServedPlugin::Declared(plugin)
            .assemble(&native_platform())
            .unwrap();
        let declarations = &assembly.catalog().operation_catalog().operations;
        check_coverage(&driver, declarations);
        let controls = declarations
            .iter()
            .filter(|operation| operation.class == OperationClassV1::Control)
            .collect::<Vec<_>>();
        assert_eq!(
            controls.len(),
            1,
            "only recognition is outside Job execution"
        );
        let recognition = controls[0];
        assert_eq!(
            recognition.function_id,
            format!("{}.recognize", plugin.manifest.format_id)
        );
        assert!(!recognition.cancellable && !recognition.requires_execution_permit);
        assert!(recognition.required_authority.is_empty());
        use prisena_format_plugin_contract::InspectionTargetShapeV1;
        match plugin.manifest.target_shape {
            InspectionTargetShapeV1::File => {
                assert!(!plugin.manifest.recognition.extensions.is_empty());
                assert!(plugin.manifest.recognition.directory_markers.is_empty());
            }
            InspectionTargetShapeV1::Directory => {
                assert!(plugin.manifest.recognition.extensions.is_empty());
                assert!(!plugin.manifest.recognition.directory_markers.is_empty());
            }
        }
        #[cfg(feature = "plugin-delta")]
        let delta_source =
            (plugin.manifest.id == "delta").then(super::delta_documents::Source::new);
        #[cfg(feature = "plugin-hudi")]
        let hudi_source = (plugin.manifest.id == "hudi").then(HudiFixture::new);
        // Generated table fixtures own their real source until HostedPlugin
        // retires. Their driver source is a label, not a tracked fixture path;
        // only the selected tracked-fixture branch may canonicalize it.
        let source = match plugin.manifest.id {
            #[cfg(feature = "plugin-delta")]
            "delta" => delta_source
                .as_ref()
                .expect("selected Delta fixture")
                .root
                .clone(),
            #[cfg(feature = "plugin-hudi")]
            "hudi" => hudi_source
                .as_ref()
                .expect("selected Hudi fixture")
                .root
                .clone(),
            _ => fixture(driver.source),
        };
        #[cfg(feature = "plugin-iceberg")]
        let explicit_metadata = source.join("metadata/00001.metadata.json");
        let selection = match plugin.manifest.target_shape {
            InspectionTargetShapeV1::File => LocalSourceSelection::StandaloneFile(&source),
            InspectionTargetShapeV1::Directory => {
                #[cfg(feature = "plugin-iceberg")]
                if plugin.manifest.id == "iceberg" {
                    LocalSourceSelection::TableRootWithMetadata {
                        root: &source,
                        metadata: &explicit_metadata,
                    }
                } else {
                    LocalSourceSelection::TableRoot(&source)
                }
                #[cfg(not(feature = "plugin-iceberg"))]
                {
                    LocalSourceSelection::TableRoot(&source)
                }
            }
        };
        let hosted = HostedPlugin::start(plugin.manifest.id);
        hosted
            .workbench
            .accept_local_source(driver.open, "conformance-open", selection)
            .unwrap();
        let job = hosted
            .workbench
            .submit_job(
                driver.open,
                &FormatJobTarget::Opening {
                    open_request_id: "conformance-open".into(),
                },
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap();
        let (open, receipt) = claim(&hosted, &job, |result| {
            let open: OpenDocumentResultV1 =
                serde_json::from_slice(&result.private_result).unwrap();
            open.validate().unwrap();
            assert_eq!(
                open.overview.source_name,
                std::path::Path::new(driver.source)
                    .file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
            );
            assert!(!open.overview.source_revision.is_empty());
            let tables = open
                .overview
                .query_tables
                .iter()
                .map(|table| table.name.as_str())
                .collect::<Vec<_>>();
            assert_eq!(tables, driver.query_tables);
            assert!(
                open.overview
                    .query_tables
                    .iter()
                    .all(|table| !table.columns.is_empty())
            );
            assert!(open.document.pages.iter().any(|page| page.id == "overview"));
            open
        });
        let session = receipt.attachment.unwrap().session_handle;
        assert!(!open.overview.session_id.is_empty());
        if matches!(plugin.manifest.id, "delta" | "iceberg") {
            table_local_limit_refusals_recover_same_session(&hosted, &session, plugin.manifest.id);
        }
        for case in &driver.cases {
            let operation = declarations
                .iter()
                .find(|operation| operation.operation_key == case.key)
                .unwrap();
            (case.exercise)(&hosted, &session, operation, &driver);
        }
    }
}

#[cfg(feature = "plugin-iceberg")]
fn iceberg_projection(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let (expected, total) = match operation.function_id.as_str() {
        "iceberg.schema" => ("schemas", 1),
        "iceberg.snapshots" => ("snapshots", 1),
        "iceberg.history" => ("snapshot-log", 2),
        "iceberg.metadata" => ("properties", 2),
        other => panic!("unexpected Iceberg projection {other}"),
    };
    let result = page(hosted, session, operation, json!({}), expected);
    assert!(result.blocks.iter().any(|block| matches!(block, Block::Table { total: Some(n), rows, .. } if *n == total && rows.len() == total as usize)));
    if operation.function_id == "iceberg.history" {
        let metadata = page(
            hosted,
            session,
            operation,
            json!({"section":"metadataLog"}),
            "metadata-log",
        );
        assert!(metadata.blocks.iter().any(|block| matches!(block, Block::Table { rows, .. } if rows.iter().any(|row| row.iter().any(|cell| match cell { Value::Text { value, .. } => serde_json::from_str::<serde_json::Value>(value).ok().is_some_and(|value| value["metadata-file"] == "file:///unopened/old.metadata.json"), _ => false })))));
    }
}

#[cfg(feature = "plugin-iceberg")]
fn iceberg_raw(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let result = page(hosted, session, operation, json!({}), "raw-0");
    assert!(result.blocks.iter().any(|block| matches!(block, Block::Code { text, .. } if text.as_bytes() == std::fs::read(fixture("iceberg-json-v2").join("metadata/00001.metadata.json")).unwrap())));
}

#[test]
#[cfg(any(
    feature = "plugin-parquet",
    feature = "plugin-csv",
    feature = "plugin-orc",
    feature = "plugin-avro",
    feature = "plugin-paimon",
    feature = "plugin-delta"
))]
#[should_panic(expected = "every callable operation needs a valid fixture")]
fn coverage_rejects_a_catalog_operation_without_a_fixture() {
    let plugin = crate::plugin_factories::COMPILED.first().unwrap();
    let assembly = crate::ServedPlugin::Declared(plugin)
        .assemble(&native_platform())
        .unwrap();
    let mut driver = driver(plugin.manifest.id);
    driver.cases.pop();
    check_coverage(&driver, &assembly.catalog().operation_catalog().operations);
}

#[cfg(feature = "plugin-iceberg")]
fn iceberg_ordinary_rows(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    super::iceberg_documents::ordinary_conformance(hosted, &operation.function_id);
}
#[cfg(feature = "plugin-delta")]
fn delta_ordinary_rows(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    use datafusion::arrow::array::StringArray;

    // Existing metadata fixture intentionally refuses rows. Reuse the exact
    // ordinary-success writer fixture through a fresh real Open on this Host.
    let source = super::delta_documents::Source::new();
    let root = source.root.join("ordinary-conformance");
    super::delta_documents::write_ordinary_conformance(&root);
    let root = root.canonicalize().unwrap();
    let request = format!("conformance-{}", operation.function_id.replace('.', "-"));
    let (session, bytes) =
        super::delta_documents::open_table(hosted, &root, &request, b"{}").unwrap();
    let open: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    open.validate().unwrap();
    assert_eq!(open.overview.source_path, root.display().to_string());
    assert_eq!(
        open.overview.query_columns,
        ["id", "label", "payload", "enabled", "narrow", "region"]
    );
    match operation.function_id.as_str() {
        "delta.preview" => {
            let frame = hosted
                .live_read(
                    &operation.operation_key,
                    &session,
                    json!({"request":{},"offset":1,"limit":3}),
                )
                .unwrap();
            let (header, schema, batches) = decode_frame(&frame);
            assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
            assert_eq!(header["offset"], 1);
            assert_eq!(header["retainedRows"], 3);
            assert!(header["total"].is_null());
            assert_eq!(schema.fields().len(), 6);
            let ids = batches
                .iter()
                .flat_map(|b| {
                    let ids = b.column(0).as_any().downcast_ref::<Int64Array>().unwrap();
                    (0..b.num_rows()).map(|n| ids.value(n)).collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            assert_eq!(ids, [1, 2, 3]);
            for batch in &batches {
                let region = batch
                    .column(5)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                for row in 0..batch.num_rows() {
                    assert_eq!(region.value(row), "east");
                }
            }
        }
        #[cfg(feature = "query")]
        "delta.query" => {
            let result = hosted.claim_function_query(
                &operation.function_id,
                &session,
                "SELECT COUNT(*) AS n, SUM(id) AS total_id FROM data",
            );
            let (header, _, batches) = decode_frame(&result.frame);
            assert_eq!(header["tables"], json!(["data"]));
            assert_eq!(rows(&batches), 1);
            let a = batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            let b = batches[0]
                .column(1)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            assert_eq!((a.value(0), b.value(0)), (601, 180300));
            assert_eq!(result.plan_phases().len(), 4);
        }
        other => panic!("unexpected ordinary Delta conformance {other}"),
    }
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while super::delta_documents::ordinary_source_descriptors(&root) != 0
        && Instant::now() < deadline
    {
        std::thread::yield_now();
    }
    assert_eq!(
        super::delta_documents::ordinary_source_descriptors(&root),
        0
    );
    assert!(hosted.connection.is_live());
}
#[cfg(feature = "plugin-delta")]
fn delta_held_footer(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    // The original metadata fixture intentionally does not hold a row member.
    // Reuse the same real ordinary writer, not a new source or provider facade.
    let source = super::delta_documents::Source::new();
    let root = source.root.join("held-footer-conformance");
    super::delta_documents::write_ordinary_conformance(&root);
    let root = root.canonicalize().unwrap();
    let (session, bytes) =
        super::delta_documents::open_table(hosted, &root, "conformance-delta-held-footer", b"{}")
            .unwrap();
    let open: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    open.validate().unwrap();
    // Admitted rows are the landing page's first read and its Rows block.
    let landing = &open.document.pages[0];
    assert!(
        landing
            .actions
            .first()
            .is_some_and(|action| matches!(action,
        Value::Link { label, .. } if label == "Preview data"))
    );
    assert!(
        landing
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Rows { .. }))
    );
    let result = page(
        hosted,
        &session,
        operation,
        json!({"activeFile":0,"section":"file","offset":0,
            "rowGroup":null,"revision":open.overview.source_revision}),
        "delta-held-data-0-file-rg-4294967295-col-4294967295-window-0",
    );
    let value = |label: &str| {
        result
            .blocks
            .iter()
            .find_map(|block| {
                if let Block::KeyValues { rows, .. } = block {
                    rows.iter()
                        .find(|row| row.label == label)
                        .map(|row| &row.value)
                } else {
                    None
                }
            })
            .unwrap()
    };
    assert_eq!(value("Rows"), &Value::count(601));
    assert!(matches!(value("Row Groups"), Value::Link { label, .. } if label == "10"));
    assert!(matches!(value("Statistics"), Value::Absent { .. }));
    assert!(matches!(value("Metadata bytes read"), Value::Bytes { value, .. } if *value > 0));
    assert_eq!(value("Data bytes read"), &Value::bytes(0));
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File,)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while super::delta_documents::ordinary_source_descriptors(&root) != 0
        && Instant::now() < deadline
    {
        std::thread::yield_now();
    }
    assert_eq!(
        super::delta_documents::ordinary_source_descriptors(&root),
        0
    );
    assert!(hosted.connection.is_live());
}
#[cfg(feature = "plugin-delta")]
fn delta_actions(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let actions = page(hosted, session, operation, json!({}), "actions");
    assert!(
        matches!(&actions.blocks[1],Block::Table{total:Some(8),rows,..}if rows.len()==8&&rows[0][0]==Value::text("0")&&rows[0][1]==Value::count(0)&&rows[0][2]==Value::text("protocol"))
    );
}
#[cfg(feature = "plugin-delta")]
fn delta_cdf(hosted: &HostedPlugin, session: &str, operation: &OperationDeclarationV1, _: &Driver) {
    let cdf = page(hosted, session, operation, json!({}), "cdf");
    // Its declarations are the Properties Tool's, after its figures (D26).
    let rows = cdf
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::KeyValues { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .collect::<Vec<_>>();
    assert!(
        rows.iter()
            .any(|r| r.label == "Current CDF configuration" && r.value == Value::text("Disabled"))
    );
    assert!(rows.iter().any(
        |r| r.label == "Readable CDF version range" && matches!(&r.value, Value::Absent { .. })
    ));
    assert!(matches!(&cdf.blocks[2],Block::Table{total:Some(0),rows,..}if rows.is_empty()));
}
#[cfg(feature = "plugin-delta")]
fn delta_schema(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let schema = page(hosted, session, operation, json!({}), "schema");
    assert!(
        matches!(schema.blocks.iter().find(|b| matches!(b, Block::TreeTable { .. })).unwrap(), Block::TreeTable { total: Some(4), rows, .. }
        if rows.iter().any(|row| row.cells[0] == Value::text("score"))
            && rows.iter().all(|row| row.id != "field-0"))
    );
}
#[cfg(feature = "plugin-delta")]
fn delta_history(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let history = page(hosted, session, operation, json!({}), "history");
    let Some(Block::Table { total, rows, .. }) = history
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Table { .. }))
    else {
        panic!()
    };
    assert_eq!(*total, Some(2));
    assert_eq!(rows[0][2], Value::timestamp("2025-01-01T00:00:00.000Z"));
    assert_eq!(rows[1][2], Value::absent("not declared"));
    assert_eq!(rows[1][3], Value::text("MERGE"));
}
#[cfg(feature = "plugin-delta")]
fn delta_files(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let inventory = page(hosted, session, operation, json!({}), "files");
    assert!(
        matches!(inventory.blocks.iter().find(|b| matches!(b, Block::Table { .. })).unwrap(), Block::Table { total: Some(1), rows, .. }
        if rows[0][1] == Value::text("region=west/part-00001.parquet")
        && rows[0][4] == Value::count(3))
    );
    let file = page(hosted, session, operation, json!({"file":0}), "file-0");
    assert!(file.detail.is_none()); // Retained detail needs no live read.
    assert!(
        file.blocks
            .iter()
            .any(|block| matches!(block, Block::KeyValues { rows, .. }
        if rows.iter().any(|row| row.label == "Declared physical records" && row.value == Value::count(3))))
    );
    outline(
        hosted,
        session,
        operation,
        json!({"outline":true}),
        "file-0",
    );
}
#[cfg(feature = "plugin-delta")]
fn delta_metadata(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let metadata = page(hosted, session, operation, json!({}), "metadata");
    assert!(
        metadata
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Table { rows, .. }
        if rows.iter().any(|row| row.contains(&Value::text("fixture.longValue")))))
    );
    // The omitted long cell retains an operation linking the original JSON,
    // rather than becoming an empty or fabricated short value.
    assert!(!metadata.actions.is_empty());
}
#[cfg(feature = "plugin-delta")]
fn delta_raw(hosted: &HostedPlugin, session: &str, operation: &OperationDeclarationV1, _: &Driver) {
    for (request, expected) in [
        (json!({"section":"schema"}), "raw-schema-current-0"),
        (json!({"section":"log", "version":0}), "raw-log-0-0"),
        (json!({"section":"log", "version":1}), "raw-log-1-0"),
        (json!({"section":"stats", "file":0}), "raw-stats-0-0"),
    ] {
        let raw = page(hosted, session, operation, request, expected);
        assert!(
            raw.blocks
                .iter()
                .any(|block| matches!(block, Block::Code { text, .. } if !text.is_empty()))
        );
    }
}

#[cfg(feature = "plugin-delta")]
fn delta_checkpoint(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let base = page(hosted, session, operation, json!({}), "checkpoint");
    assert!(base.blocks.iter().any(|block| matches!(block,
        Block::KeyValues { rows, .. }
        if rows.iter().any(|row| row.value == Value::absent("complete JSON history selected"))
    )));
}

#[cfg(feature = "plugin-delta")]
fn delta_checkpoint_bytes(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    use prisena_model::document::{BYTE_WINDOW_BYTES, DocumentBytesWindowV1};

    // The other conformance cases deliberately retain the complete JSON
    // fixture. This read needs real captured checkpoint bytes.
    let source = super::delta_documents::Source::checkpoint();
    let (session, _) = source.open(hosted);
    let original = std::fs::read(source.root.join(
        "_delta_log/00000000000000000008.checkpoint.11111111-2222-4333-8444-555555555555.json",
    ))
    .unwrap();
    let start = BYTE_WINDOW_BYTES as usize;
    assert!(original.len() > start);
    read(
        hosted,
        &session,
        operation,
        json!({"request":{"subject":"checkpoint","member":0},"window":1}),
        |bytes| {
            let result: DocumentBytesWindowV1 = serde_json::from_slice(bytes).unwrap();
            result.validate().unwrap();
            assert_eq!(
                result,
                DocumentBytesWindowV1::new(
                    1,
                    original.len() as u64,
                    &original[start..original.len().min(start * 2)]
                )
            );
        },
    );
}

#[cfg(feature = "plugin-delta")]
fn delta_state(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let state = page(
        hosted,
        session,
        operation,
        json!({"section":"tombstones"}),
        "tombstones",
    );
    assert!(
        matches!(state.blocks.iter().find(|b| matches!(b, Block::Table { .. })).unwrap(), Block::Table { total: Some(1), rows, .. }
        if rows[0][1] == Value::text("region=east/part-00000.parquet"))
    );
}

#[cfg(feature = "plugin-delta")]
fn delta_value(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let value = page(
        hosted,
        session,
        operation,
        json!({"subject":"metadata","entry":0}),
        "value-metadata-0-value-0",
    );
    assert!(value.blocks.iter().any(|block| matches!(block,
        Block::Code { text, .. } if text == "false"
    )));
}

pub(crate) fn query_count(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    driver: &Driver,
) {
    assert_eq!(
        single_count(hosted, session, operation, "data"),
        driver.rows
    );
    // Every table the Open stated is registered beside `data`.
    for table in driver.query_tables {
        assert!(single_count(hosted, session, operation, table) > 0);
    }
}

/// `COUNT(*)` of one Session table, whose Run names that table alone.
pub(crate) fn single_count(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    table: &str,
) -> i64 {
    let sql = format!("SELECT COUNT(*) AS n FROM {table}");
    query_value(hosted, session, operation, &sql, &[table])
}

/// The one `BIGINT` value `n` a statement returns, checking that its Run
/// names `tables`.
pub(crate) fn query_value(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    sql: &str,
    tables: &[&str],
) -> i64 {
    let job = hosted.submit_function_query(&operation.function_id, session, sql);
    claim(hosted, &job, |result| {
        assert!(result.query_run.as_ref().unwrap().settings.values.contains(
            &prisena_format_plugin_contract::QuerySettingValueV1::Integer {
                key: "queryEngine.executorThreads".into(),
                value: 1,
            }
        ));
        let (header, schema, batches) = decode_frame(&result.private_result);
        assert_eq!(header["schemaVersion"], QUERY_RUN_RESULT_SCHEMA);
        assert_eq!(header["sql"], sql);
        assert_eq!(header["tables"], json!(tables));
        assert_eq!(header["coverage"]["totalRows"], 1);
        assert_eq!(schema.field(0).name(), "n");
        assert_eq!(rows(&batches), 1);
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0)
    })
    .0
}

#[cfg(feature = "plugin-hudi")]
#[path = "hudi_footer_spawned_test.rs"]
mod hudi_footer_host_tests;
