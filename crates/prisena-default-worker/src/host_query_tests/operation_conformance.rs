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
use std::fs::File;

use datafusion::arrow::array::{Array, Int32Array, Int64Array, StringArray};
use prisena_core::{FormatResultReceipt, SelectedGenerationDestination};
use prisena_format_plugin_contract::grpc_wire::AckDisposition;
use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1};
use prisena_format_plugin_host::HostJobResult;
use prisena_model::document::{
    BYTE_WINDOW_BYTES, Block, DocumentBytesWindowV1, DocumentOutlineResultV1, DocumentPageResultV1,
    DocumentRowsHeaderV1, OpenDocumentResultV1, Page, Value,
};
use serde_json::json;

use super::*;

type Exercise = fn(&HostedPlugin, &str, &OperationDeclarationV1, &Driver);

struct OperationFixture {
    key: &'static str,
    class: OperationClassV1,
    exercise: Exercise,
}

struct Driver {
    source: &'static str,
    rows: i64,
    open: &'static str,
    /// The tables the Open states beside `data`, each read by the Query case.
    query_tables: &'static [&'static str],
    cases: Vec<OperationFixture>,
}

fn case(key: &'static str, class: OperationClassV1, exercise: Exercise) -> OperationFixture {
    OperationFixture {
        key,
        class,
        exercise,
    }
}

fn driver(plugin: &str) -> Driver {
    use OperationClassV1::{LiveRead, RetainedProjection};
    match plugin {
        #[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
        "duckdb" => Driver {
            source: "duckdb-metadata-small.duckdb",
            rows: 3, // Known fixture rows; Open still publishes no whole-table row count.
            open: "duckdb.open.v1",
            query_tables: &[],
            cases: vec![
                case("duckdb.catalog.v1", RetainedProjection, duckdb_catalog),
                case("duckdb.preview.v1", LiveRead, duckdb_rows),
                #[cfg(feature = "query")]
                case(
                    "duckdb.query.v1",
                    OperationClassV1::EngineExecution,
                    duckdb_query,
                ),
            ],
        },
        #[cfg(feature = "plugin-paimon")]
        "paimon" => Driver {
            source: "paimon-standard-v1/append",
            rows: 4,
            open: "paimon.open.v1",
            query_tables: &["snapshots", "schemas", "manifests", "files"],
            cases: vec![
                case("paimon.page.v1", RetainedProjection, paimon_page),
                case("paimon.physical.v1", LiveRead, paimon_held_footer),
                case("paimon.preview.v1", LiveRead, paimon_rows),
                #[cfg(feature = "query")]
                case(
                    "paimon.query.v1",
                    OperationClassV1::EngineExecution,
                    query_count,
                ),
            ],
        },
        #[cfg(feature = "plugin-hudi")]
        "hudi" => Driver {
            source: "v6_nonpartitioned",
            // Exact immutable latest-member fixture expectation, exercised by
            // the real provider; commit row declarations are not the result.
            rows: 4,
            open: "hudi.open.v1",
            query_tables: &["timeline", "properties", "files"],
            cases: vec![
                case("hudi.physical.v1", LiveRead, hudi_held_footer),
                case("hudi.preview.v1", LiveRead, hudi_rows),
                #[cfg(feature = "query")]
                case(
                    "hudi.query.v1",
                    OperationClassV1::EngineExecution,
                    query_count,
                ),
            ],
        },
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
        #[cfg(feature = "plugin-avro")]
        "avro" => Driver {
            source: "avro-demo-v1.avro",
            rows: 3,
            open: "avro.open.v1",
            query_tables: &[],
            cases: vec![
                case("avro.schema.v1", RetainedProjection, avro_schema),
                case("avro.blocks.v1", RetainedProjection, avro_blocks),
                case("avro.block-bytes.v1", LiveRead, avro_bytes),
                case("avro.preview.v1", LiveRead, avro_rows),
                #[cfg(feature = "query")]
                case(
                    "avro.query.v1",
                    OperationClassV1::EngineExecution,
                    avro_query,
                ),
            ],
        },
        "orc" => Driver {
            source: "orc-inspection-v1.orc",
            rows: 4,
            open: "orc.open.v1",
            query_tables: &[],
            cases: vec![
                case("orc.schema.v1", RetainedProjection, orc_schema),
                case("orc.stripes.v1", RetainedProjection, orc_stripes),
                case("orc.columns.v1", RetainedProjection, orc_columns),
                case("orc.streams.v1", RetainedProjection, orc_streams),
                case("orc.stream-bytes.v1", LiveRead, orc_bytes),
                case("orc.stream-detail.v1", LiveRead, orc_index_detail),
                case("orc.preview.v1", LiveRead, orc_rows),
                #[cfg(feature = "query")]
                case("orc.query.v1", OperationClassV1::EngineExecution, orc_query),
            ],
        },
        "csv" => Driver {
            source: "csv-standard-v1.csv",
            rows: 2,
            open: "csv.open.v1",
            query_tables: &[],
            cases: vec![
                case("csv.schema.v1", RetainedProjection, csv_schema),
                case("csv.preview.v1", LiveRead, csv_rows),
                #[cfg(feature = "query")]
                case(
                    "csv.query.v1",
                    OperationClassV1::EngineExecution,
                    query_count,
                ),
            ],
        },
        "parquet" => Driver {
            source: "prisena-demo.parquet",
            rows: 6_000,
            open: "parquet.open.v1",
            query_tables: &["row_groups", "column_chunks", "pages"],
            cases: vec![
                case("parquet.schema.v1", RetainedProjection, parquet_schema),
                case(
                    "parquet.row-groups.v1",
                    RetainedProjection,
                    parquet_row_groups,
                ),
                case(
                    "parquet.column-chunks.v1",
                    RetainedProjection,
                    parquet_columns,
                ),
                case("parquet.pages.v1", RetainedProjection, parquet_pages),
                case(
                    "parquet.quick-look.v1",
                    RetainedProjection,
                    parquet_quick_look,
                ),
                case("parquet.preview.v1", LiveRead, parquet_rows),
                case("parquet.page-bytes.v1", LiveRead, parquet_bytes),
                case("parquet.page-introspect.v1", LiveRead, parquet_detail),
                #[cfg(feature = "query")]
                case(
                    "parquet.query.v1",
                    OperationClassV1::EngineExecution,
                    parquet_query_count,
                ),
                #[cfg(feature = "generate")]
                case(
                    "parquet.generate.v1",
                    OperationClassV1::Generation,
                    parquet_generation,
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

fn claim<T>(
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

fn read<T>(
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

fn page(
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

fn outline(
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
        let _duckdb_serial = (plugin.manifest.id == "duckdb")
            .then(|| super::duckdb_documents::NATIVE.lock().unwrap());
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

/// Smaller trusted composition of authentic v6 fixture bytes. No external ZIP
/// or environment is needed, and no extra tracked binary copy is introduced.
/// The obsolete physical base is absent; both real completed commits preserve
/// predecessor closure. The actual generated adapter owns capture and rows.
#[cfg(feature = "plugin-hudi")]
struct HudiFixture {
    root: PathBuf,
    outer: PathBuf,
}
/// The composed table's one selected base file.
#[cfg(feature = "plugin-hudi")]
const HUDI_SELECTED: &str =
    "a079bdb3-731c-4894-b855-abfcd6921007-0_0-203-274_20240418173551906.parquet";
#[cfg(feature = "plugin-hudi")]
impl HudiFixture {
    fn new() -> Self {
        use sha2::{Digest, Sha256};
        use std::sync::atomic::{AtomicU64, Ordering};
        use std::time::{SystemTime, UNIX_EPOCH};

        static NEXT: AtomicU64 = AtomicU64::new(1);
        let outer = std::env::temp_dir().join(format!(
            "prisena-hudi-conformance-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        std::fs::create_dir(&outer).unwrap();
        let fixture = Self {
            root: outer.join("v6_nonpartitioned"),
            outer,
        };
        std::fs::create_dir_all(fixture.root.join(".hoodie/archived")).unwrap();
        for (relative, bytes, expected) in [
            (
                ".hoodie/hoodie.properties",
                include_bytes!("../../../prisena-hudi/checks/cow_selection/testdata/v6_nonpartitioned/.hoodie/hoodie.properties").as_slice(),
                "cb5baae820f2764b914f57e6389004511ebf8c19c1df2a5a3767bec829175faf",
            ),
            (
                ".hoodie/20240418173550988.commit",
                include_bytes!("../../../prisena-hudi/checks/commit/testdata/v6_nonpartitioned/.hoodie/20240418173550988.commit").as_slice(),
                "5fc7736b10dd227a2c04c9005f1727cd048c6afd5563a93ca9b8ff20410e206e",
            ),
            (
                ".hoodie/20240418173551906.commit",
                include_bytes!("../../../prisena-hudi/checks/commit/testdata/v6_nonpartitioned/.hoodie/20240418173551906.commit").as_slice(),
                "ee5e811d6fb929c6555e36f75ebd69918d352b468a3b1ad83e3182f1bc11b2e5",
            ),
            (
                HUDI_SELECTED,
                include_bytes!("../../../prisena-parquet-admission/checks/hudi_v6/testdata/v6_nonpartitioned-1-0.parquet").as_slice(),
                "cc18898bf01dcd707edb8552a7931ddd8809f3b5b99881628f351cb852b9c83e",
            ),
        ] {
            assert_eq!(format!("{:x}", Sha256::digest(bytes)), expected);
            std::fs::write(fixture.root.join(relative), bytes).unwrap();
        }
        fixture
    }
}
#[cfg(feature = "plugin-hudi")]
impl Drop for HudiFixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.outer);
    }
}

/// Open one composed table and claim its Session.
#[cfg(feature = "plugin-hudi")]
fn hudi_open(
    hosted: &HostedPlugin,
    fixture: &HudiFixture,
    id: &str,
) -> (String, OpenDocumentResultV1) {
    hosted
        .workbench
        .accept_local_source(
            "hudi.open.v1",
            id,
            LocalSourceSelection::TableRoot(&fixture.root),
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "hudi.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: id.into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let (open, receipt) = claim(hosted, &job, |result| {
        let open: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
        open.validate().unwrap();
        open
    });
    (receipt.attachment.unwrap().session_handle, open)
}

/// The recipe's footer links, one per selected base file, in its order.
#[cfg(feature = "plugin-hudi")]
fn hudi_footers(open: &OpenDocumentResultV1) -> Vec<prisena_model::document::PageDescriptor> {
    let recipe = open
        .document
        .pages
        .iter()
        .find(|page| page.id == "cow-recipe")
        .expect("a frozen recipe lists its selected base files");
    recipe
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .filter_map(|row| match row.last() {
            Some(Value::Link {
                target: prisena_model::document::LinkTarget::DeferredPage { page },
                ..
            }) if page.load.function_id == "hudi.physical" => Some((**page).clone()),
            _ => None,
        })
        .collect()
}

/// The rows the composed table's selected base file declares in its footer.
#[cfg(feature = "plugin-hudi")]
fn hudi_selected_rows(fixture: &HudiFixture) -> u64 {
    use datafusion::parquet::file::reader::{FileReader, SerializedFileReader};
    let file = File::open(fixture.root.join(HUDI_SELECTED)).unwrap();
    u64::try_from(
        SerializedFileReader::new(file)
            .unwrap()
            .metadata()
            .file_metadata()
            .num_rows(),
    )
    .unwrap()
}

/// A held base file's footer, from the recipe's link. The Document is the
/// Open's own, so a fresh Open of the same composed table supplies it.
#[cfg(feature = "plugin-hudi")]
fn hudi_held_footer(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let fixture = HudiFixture::new();
    let (session, open) = hudi_open(hosted, &fixture, "conformance-hudi-held-footer");
    let footers = hudi_footers(&open);
    assert_eq!(footers.len(), 1);
    assert_eq!(
        footers[0].load.request["revision"],
        open.overview.source_revision
    );
    let result = page(
        hosted,
        &session,
        operation,
        footers[0].load.request.clone(),
        &footers[0].id,
    );
    assert_eq!(result.title, HUDI_SELECTED);
    let value = |label: &str| {
        result
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::KeyValues { rows, .. } => rows
                    .iter()
                    .find(|row| row.label == label)
                    .map(|row| &row.value),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(value("Rows"), &Value::count(hudi_selected_rows(&fixture)));
    assert!(matches!(value("Metadata bytes read"), Value::Bytes { value, .. } if *value > 0));
    assert_eq!(value("Data bytes read"), &Value::bytes(0));
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
}

#[cfg(feature = "plugin-hudi")]
fn hudi_rows(hosted: &HostedPlugin, session: &str, operation: &OperationDeclarationV1, _: &Driver) {
    read(
        hosted,
        session,
        operation,
        json!({"request":{},"offset":1,"limit":2}),
        |bytes| {
            let (header, schema, batches) = decode_frame(bytes);
            let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
            header.validate().unwrap();
            assert_eq!(
                (
                    header.offset,
                    header.limit,
                    header.total,
                    header.retained_rows
                ),
                (1, 2, None, 2)
            );
            assert_eq!(header.captured_columns as usize, schema.fields().len());
            assert_eq!(header.total_columns, header.captured_columns);
            assert_eq!(rows(&batches), 2);
            let column = schema.index_of("_hoodie_record_key").unwrap();
            let keys = batches
                .iter()
                .flat_map(|batch| {
                    let values = batch
                        .column(column)
                        .as_any()
                        .downcast_ref::<StringArray>()
                        .unwrap();
                    assert_eq!(values.null_count(), 0);
                    values
                        .iter()
                        .map(|value| value.unwrap().to_owned())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            assert_eq!(keys.len(), 2);
            assert!(keys.iter().all(|value| !value.is_empty()));
            assert_ne!(
                keys[0], keys[1],
                "real v6 COW fixture record identities are distinct"
            );
        },
    );
}

#[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
fn duckdb_catalog(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    fn rows(page: &Page, expected: u64) -> &[Vec<Value>] {
        let Block::Table { rows, total, .. } = &page.blocks[0] else {
            panic!("the retained catalog must expose its real native declarations");
        };
        assert_eq!(*total, Some(expected));
        assert_eq!(rows.len(), expected as usize);
        rows
    }
    fn code(value: &Value) -> &str {
        let Value::Code { value, .. } = value else {
            panic!("native identifiers must remain complete Code values");
        };
        value
    }
    let schemas = page(
        hosted,
        session,
        operation,
        json!({"section":"schemas"}),
        "schemas",
    );
    let mut names = rows(&schemas, 2)
        .iter()
        .map(|row| code(&row[1]))
        .collect::<Vec<_>>();
    names.sort_unstable();
    assert_eq!(names, ["main", "模式\"catalog"]);

    let tables = page(
        hosted,
        session,
        operation,
        json!({"section":"tables"}),
        "tables",
    );
    let rows = rows(&tables, 4);
    let mut identifiers = rows
        .iter()
        .map(|row| (code(&row[1]), code(&row[2])))
        .collect::<Vec<_>>();
    identifiers.sort_unstable();
    assert_eq!(
        identifiers,
        [
            ("main", "parent"),
            ("main", "parent_view"),
            ("main", "子\"δ"),
            ("模式\"catalog", "data"),
        ]
    );
    assert_eq!(
        rows.iter()
            .filter(|row| row[3] == Value::text("View"))
            .count(),
        1
    );
    assert!(
        rows.iter()
            .all(|row| matches!(row[5], Value::Absent { .. }))
    );
}

#[cfg(all(feature = "plugin-duckdb", target_os = "macos"))]
fn duckdb_rows(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    // Use the ordinal actually captured in this Session, not a filename or
    // guessed ordinal that could accidentally exercise a different table.
    let catalog: DocumentPageResultV1 = serde_json::from_value(hosted.project(
        "duckdb.catalog.v1",
        session,
        br#"{"section":"tables"}"#,
    ))
    .unwrap();
    catalog.validate().unwrap();
    let Block::Table {
        rows: relations, ..
    } = &catalog.page.blocks[0]
    else {
        panic!("the actual catalog must expose admitted relations");
    };
    let parent = relations
        .iter()
        .find(|row| {
            matches!(&row[1], Value::Code { value, .. } if value == "main")
                && matches!(&row[2], Value::Code { value, .. } if value == "parent")
        })
        .unwrap();
    let Value::Link {
        target: prisena_model::document::LinkTarget::DeferredPage { page },
        ..
    } = &parent[0]
    else {
        panic!("the retained relation must carry its real deferred-page request");
    };
    let table = page.load.request["table"].as_u64().unwrap();
    read(
        hosted,
        session,
        operation,
        json!({"request":{"table":table},"offset":1,"limit":2}),
        |bytes| {
            let (header, schema, batches) = decode_frame(bytes);
            let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
            header.validate().unwrap();
            assert_eq!(
                (
                    header.offset,
                    header.limit,
                    header.total,
                    header.retained_rows
                ),
                (1, 2, None, 2)
            );
            assert_eq!(rows(&batches), 2);
            assert_eq!(schema.field(0).name(), "a");
            let values = batches
                .iter()
                .flat_map(|batch| {
                    batch
                        .column(0)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap()
                        .values()
                        .iter()
                        .copied()
                })
                .collect::<Vec<_>>();
            assert_eq!(values, [2, 3]);
        },
    );
}

#[cfg(all(feature = "plugin-duckdb", feature = "query", target_os = "macos"))]
fn duckdb_query(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    driver: &Driver,
) {
    // All three independently registered native tables take part in the
    // shared DataFusion execution, including quoted Unicode identifiers.
    let sql = r#"SELECT COUNT(*) AS n FROM "main"."parent" AS p
JOIN "main"."子""δ" AS c ON p."a"=c."a" AND p."b"=c."b"
JOIN "模式""catalog"."data" AS d ON c."id"=d."id""#;
    assert_eq!(
        query_value(
            hosted,
            session,
            operation,
            sql,
            &[
                r#""main"."parent""#,
                r#""main"."子""δ""#,
                r#""模式""catalog"."data""#
            ]
        ),
        driver.rows
    );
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

#[cfg(feature = "plugin-paimon")]
fn paimon_rows(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    read(
        hosted,
        session,
        operation,
        json!({"request":{},"offset":0,"limit":100}),
        |bytes| {
            let (header, schema, batches) = decode_frame(bytes);
            let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
            header.validate().unwrap();
            assert_eq!(
                (
                    header.offset,
                    header.limit,
                    header.total,
                    header.retained_rows
                ),
                (0, 100, Some(4), 4)
            );
            assert_eq!(schema.fields().len(), 2);
            let mut actual: Vec<_> = batches
                .iter()
                .flat_map(|batch| {
                    let ids = batch
                        .column(0)
                        .as_any()
                        .downcast_ref::<Int32Array>()
                        .unwrap();
                    let values = batch
                        .column(1)
                        .as_any()
                        .downcast_ref::<StringArray>()
                        .unwrap();
                    (0..batch.num_rows())
                        .map(|n| (ids.value(n), values.value(n).to_owned()))
                        .collect::<Vec<_>>()
                })
                .collect();
            actual.sort();
            assert_eq!(
                actual,
                vec![
                    (1, "a".into()),
                    (2, "b".into()),
                    (2, "b".into()),
                    (3, "c".into())
                ]
            );
        },
    );
}

/// A held data file's footer, from the link on its Data file page.
#[cfg(feature = "plugin-paimon")]
fn paimon_held_footer(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    use prisena_model::document::LinkTarget;
    let files: DocumentPageResultV1 = serde_json::from_value(hosted.project(
        "paimon.page.v1",
        session,
        br#"{"section":"files"}"#,
    ))
    .unwrap();
    let record = files
        .page
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => rows.first().and_then(|row| match row.first() {
                Some(Value::Link {
                    target: LinkTarget::DeferredPage { page },
                    ..
                }) => Some(page.load.request.clone()),
                _ => None,
            }),
            _ => None,
        })
        .unwrap();
    let detail: DocumentPageResultV1 = serde_json::from_value(hosted.project(
        "paimon.page.v1",
        session,
        &serde_json::to_vec(&record).unwrap(),
    ))
    .unwrap();
    let footer = detail
        .page
        .actions
        .iter()
        .find_map(|action| match action {
            Value::Link {
                label,
                target: LinkTarget::DeferredPage { page },
                ..
            } if label == "Parquet footer" => Some(page.as_ref().clone()),
            _ => None,
        })
        .unwrap();
    let result = page(
        hosted,
        session,
        operation,
        footer.load.request.clone(),
        &footer.id,
    );
    let value = |label: &str| {
        result
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::KeyValues { rows, .. } => rows
                    .iter()
                    .find(|row| row.label == label)
                    .map(|row| &row.value),
                _ => None,
            })
            .unwrap()
    };
    // Each of the append table's two files holds two of its four rows.
    assert_eq!(value("Rows"), &Value::count(2));
    assert!(matches!(value("Row Groups"), Value::Link { label, .. } if label == "1"));
    assert!(matches!(value("Metadata bytes read"), Value::Bytes { value, .. } if *value > 0));
    assert_eq!(value("Data bytes read"), &Value::bytes(0));
}

#[cfg(feature = "plugin-paimon")]
fn paimon_page(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let schemas = page(
        hosted,
        session,
        operation,
        json!({"section":"schema"}),
        "paimon-schema",
    );
    let declared = schemas
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => rows.iter().flatten().find_map(|value| match value {
                Value::Link {
                    target: prisena_model::document::LinkTarget::DeferredPage { page },
                    ..
                } => Some(page.as_ref()),
                _ => None,
            }),
            _ => None,
        })
        .unwrap();
    let schema = page(
        hosted,
        session,
        operation,
        declared.load.request.clone(),
        &declared.id,
    );
    assert!(schema.blocks.iter().any(|block| {
        match block {
            Block::Table { rows, .. } => rows.iter().any(|row| row.contains(&Value::text("value"))),
            Block::TreeTable { rows, .. } => rows
                .iter()
                .any(|row| row.cells.contains(&Value::text("value"))),
            _ => false,
        }
    }));
    let files = page(
        hosted,
        session,
        operation,
        json!({"section":"files"}),
        "paimon-files",
    );
    assert!(files.blocks.iter().any(|block| matches!(block,
        Block::Table { total: Some(2), rows, .. } if rows.len() == 2
    )));
    for section in ["snapshot", "manifests", "index", "raw"] {
        let expected = format!("paimon-{section}");
        page(
            hosted,
            session,
            operation,
            json!({"section":section}),
            &expected,
        );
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

#[cfg(feature = "plugin-avro")]
fn avro_schema(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    for (request, expected) in [
        (json!({}), "schema"),
        (json!({"section":"header"}), "header"),
        (json!({"section":"writerJson"}), "schema-json-0"),
    ] {
        let page = page(hosted, session, operation, request, expected);
        assert!(!page.blocks.is_empty());
    }
}

#[cfg(feature = "plugin-avro")]
fn avro_blocks(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let inventory = page(hosted, session, operation, json!({}), "blocks");
    assert!(inventory.blocks.iter().any(|block| matches!(block,
        Block::Table { rows, total:Some(2), .. } if rows.len()==2
    )));
    for block in [0, 1] {
        let detail = page(
            hosted,
            session,
            operation,
            json!({"block":block}),
            &format!("block-{block}"),
        );
        assert!(detail.detail.is_some());
    }
    outline(
        hosted,
        session,
        operation,
        json!({"outline":true}),
        "block-0",
    );
}

#[cfg(feature = "plugin-avro")]
fn avro_bytes(hosted: &HostedPlugin, session: &str, _: &OperationDeclarationV1, driver: &Driver) {
    super::avro_documents::assert_block_views(
        hosted,
        session,
        &std::fs::read(fixture(driver.source)).unwrap(),
    );
}

#[cfg(feature = "plugin-avro")]
fn avro_rows(hosted: &HostedPlugin, session: &str, operation: &OperationDeclarationV1, _: &Driver) {
    read(
        hosted,
        session,
        operation,
        json!({"request":{},"offset":1,"limit":2}),
        |bytes| {
            let (header, schema, batches) = decode_frame(bytes);
            let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
            header.validate().unwrap();
            assert_eq!(
                (
                    header.offset,
                    header.limit,
                    header.total,
                    header.retained_rows
                ),
                (1, 2, Some(3), 2)
            );
            assert_eq!(schema.fields().len(), 15);
            super::avro_documents::assert_rich_rows(&batches, &[2, 3]);
        },
    );
}

#[cfg(all(feature = "plugin-avro", feature = "query"))]
fn avro_query(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    driver: &Driver,
) {
    query_count(hosted, session, operation, driver);
    for (sql, expected) in [
        ("SELECT SUM(id) AS n FROM data", 6),
        ("SELECT SUM(nested.n) AS n FROM data", -6),
        (
            "SELECT SUM(a.id + b.id) AS n FROM data a JOIN data b ON a.id = b.id",
            12,
        ),
    ] {
        assert_eq!(
            query_value(hosted, session, operation, sql, &["data"]),
            expected
        );
    }
    let job = hosted.submit_function_query(
        &operation.function_id,
        session,
        "SELECT * FROM data ORDER BY id",
    );
    claim(hosted, &job, |result| {
        let (_, _, batches) = decode_frame(&result.private_result);
        super::avro_documents::assert_rich_rows(&batches, &[1, 2, 3]);
    });
}

fn orc_schema(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let schema = page(hosted, session, operation, json!({}), "schema");
    assert!(schema.blocks.iter().any(|block| matches!(block,
        Block::TreeTable { rows, .. } if !rows.is_empty())));
}

fn orc_stripes(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let inventory = page(hosted, session, operation, json!({}), "stripes");
    assert!(inventory.blocks.iter().any(|block| matches!(block,
        Block::Table { rows, .. } if rows.len() == 2)));
    outline(
        hosted,
        session,
        operation,
        json!({"outline":true}),
        "stripe-0",
    );
    let stripe = page(hosted, session, operation, json!({"stripe":0}), "stripe-0");
    assert!(
        stripe
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Table { rows, .. } if !rows.is_empty()))
    );
}

fn orc_columns(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let column = page(
        hosted,
        session,
        operation,
        json!({"stripe":0,"column":1}),
        "column-0-1",
    );
    assert!(
        column
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Table { rows, .. } if rows.len() == 1))
    );
}

fn orc_streams(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let stream = page(
        hosted,
        session,
        operation,
        json!({"stripe":0,"stream":0}),
        "stream-0-0",
    );
    assert!(
        stream
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Bytes { views, .. }
        if views.len() == 1 && views[0].length == 3 && views[0].file_offset == Some(3)))
    );
}

fn orc_bytes(hosted: &HostedPlugin, session: &str, operation: &OperationDeclarationV1, _: &Driver) {
    read(
        hosted,
        session,
        operation,
        json!({"request":{"stripe":0,"stream":0},"window":0}),
        |bytes| {
            let window: DocumentBytesWindowV1 = serde_json::from_slice(bytes).unwrap();
            window.validate().unwrap();
            assert_eq!(
                (window.window, window.length, window.hex.as_str()),
                (0, 3, "fe0204")
            );
        },
    );
}

fn orc_index_detail(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    // The basic four-row fixture stays unchanged. Index evidence gets its own
    // complete, reproducibly generated source and Session.
    let (session, _) = hosted
        .open_file("orc.open.v1", &fixture("orc-index-v1.orc"), b"{}")
        .unwrap();
    let summary = page(
        hosted,
        &session,
        operation,
        json!({"stripe":0,"stream":0}),
        "stream-0-0",
    );
    assert!(summary.detail.is_none(), "a completed detail never loops");
    assert!(summary.blocks.iter().any(|block| matches!(block,
        Block::KeyValues { rows, .. } if rows.iter().any(|row|
            row.label == "Decoded entries" && matches!(row.value, Value::Number { value:2.0, .. })
        )
    )));
    let entries = page(
        hosted,
        &session,
        operation,
        json!({"stripe":0,"stream":0,"view":"entries"}),
        "stream-0-0-entries",
    );
    assert!(entries.blocks.iter().any(|block| matches!(block,
        Block::Table { rows, total:Some(2), .. } if rows.len() == 2
    )));
    let positions = page(
        hosted,
        &session,
        operation,
        json!({"stripe":0,"stream":0,"view":"positions","entry":1}),
        "stream-0-0-positions-1",
    );
    let rows = positions
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap();
    assert!(matches!(&rows[0][1], Value::Text { value, .. } if value == "0"));
    assert!(matches!(&rows[1][1], Value::Text { value, .. } if value == "1"));
    for (stream, view, expected) in [(1, "words", "0000000000000081"), (2, "utf8", "81")] {
        let bitmap = page(
            hosted,
            &session,
            operation,
            json!({"stripe":0,"stream":stream,"view":view,"entry":0}),
            &format!("stream-0-{stream}-{view}-0"),
        );
        let rows = bitmap
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Table { rows, .. } => Some(rows),
                _ => None,
            })
            .unwrap();
        let cell = serde_json::to_value(&rows[0][1]).unwrap();
        assert_eq!(cell["value"], expected);
        assert!(matches!(rows[0][2], Value::Number { value: 2.0, .. }));
    }
}

fn orc_rows(hosted: &HostedPlugin, session: &str, operation: &OperationDeclarationV1, _: &Driver) {
    read(
        hosted,
        session,
        operation,
        json!({"request":{},"offset":1,"limit":2}),
        |bytes| {
            let (header, schema, batches) = decode_frame(bytes);
            let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
            header.validate().unwrap();
            assert_eq!(
                (
                    header.offset,
                    header.limit,
                    header.total,
                    header.retained_rows
                ),
                (1, 2, Some(4), 2)
            );
            assert_eq!(schema.field(0).name(), "id");
            assert_eq!(rows(&batches), 2);
            let ids = batches
                .iter()
                .flat_map(|batch| {
                    batch
                        .column(0)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap()
                        .values()
                        .iter()
                        .copied()
                })
                .collect::<Vec<_>>();
            assert_eq!(ids, [2, 3], "Preview crosses the Stripe boundary");
        },
    );
}

fn orc_query(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    driver: &Driver,
) {
    query_count(hosted, session, operation, driver);
    assert_eq!(
        query_value(
            hosted,
            session,
            operation,
            "SELECT SUM(id) AS n FROM data",
            &["data"]
        ),
        10
    );
    assert_eq!(
        query_value(
            hosted,
            session,
            operation,
            "SELECT SUM(a.id + b.id) AS n FROM data a JOIN data b ON a.id = b.id",
            &["data"]
        ),
        20
    );
}

fn csv_schema(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let schema = page(hosted, session, operation, json!({}), "schema");
    let rows = schema
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::TreeTable { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap();
    assert_eq!(rows.len(), 3);
    let names = rows
        .iter()
        .map(|row| match &row.cells[0] {
            Value::Text { value, .. } => value.as_str(),
            _ => panic!("column name is text"),
        })
        .collect::<Vec<_>>();
    assert_eq!(names, ["id", "name", "note"]);
}

fn csv_rows(hosted: &HostedPlugin, session: &str, operation: &OperationDeclarationV1, _: &Driver) {
    read(
        hosted,
        session,
        operation,
        json!({"request":{},"offset":0,"limit":2}),
        |bytes| {
            let (header, schema, batches) = decode_frame(bytes);
            let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
            header.validate().unwrap();
            assert_eq!(
                (
                    header.offset,
                    header.limit,
                    header.total,
                    header.retained_rows
                ),
                (0, 2, Some(2), 2)
            );
            assert_eq!(schema.fields().len(), 3);
            assert_eq!(rows(&batches), 2);
            assert_eq!(
                batches[0]
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .values(),
                &[1, 2]
            );
            let names = batches[0]
                .column(1)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            assert_eq!(names.value(0), "Ada");
            assert!(names.is_null(1));
            let notes = batches[0]
                .column(2)
                .as_any()
                .downcast_ref::<StringArray>()
                .unwrap();
            assert_eq!(notes.value(1), "two\nlines");
        },
    );
}

fn parquet_schema(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let schema = page(hosted, session, operation, json!({}), "schema");
    let rows = schema
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::TreeTable { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap();
    assert_eq!(rows.len(), 19);
    assert!(
        rows.iter()
            .any(|row| matches!(&row.cells[0], Value::Text { value, .. } if value == "borough"))
    );
}

fn parquet_row_groups(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let page = page(
        hosted,
        session,
        operation,
        json!({"offset":0,"limit":3}),
        "row-groups",
    );
    assert!(page.blocks.iter().any(|block| matches!(block, Block::Table { rows, total:Some(12), more:Some(_), .. } if rows.len() == 3)));
    outline(
        hosted,
        session,
        operation,
        json!({"offset":0,"limit":3,"outline":true}),
        "row-group:0",
    );
}

fn parquet_columns(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let page = page(
        hosted,
        session,
        operation,
        json!({"rowGroup":0,"offset":0,"limit":3}),
        "row-group:0",
    );
    assert!(page.blocks.iter().any(
        |block| matches!(block, Block::Table { rows, total:Some(15), .. } if rows.len() == 3)
    ));
    outline(
        hosted,
        session,
        operation,
        json!({"rowGroup":0,"offset":0,"limit":3,"outline":true}),
        "column-chunk:0:0",
    );
}

fn parquet_pages(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let chunk = page(
        hosted,
        session,
        operation,
        json!({"rowGroup":0,"column":0,"offset":0,"limit":3}),
        "column-chunk:0:0",
    );
    assert_eq!(chunk.title, "vendor_id");
    let physical = page(
        hosted,
        session,
        operation,
        json!({"rowGroup":0,"column":0,"page":0}),
        "page:0:0:0",
    );
    assert_eq!(
        physical.detail.unwrap().function_id,
        "parquet.page-introspect"
    );
    outline(
        hosted,
        session,
        operation,
        json!({"rowGroup":0,"column":0,"offset":0,"limit":3,"outline":true}),
        "page:0:0:0",
    );
}

fn parquet_quick_look(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    read(
        hosted,
        session,
        operation,
        json!({"subject":{"kind":"target"},"detail":"folded"}),
        |bytes| {
            let account: serde_json::Value = serde_json::from_slice(bytes).unwrap();
            assert_eq!(account["subject"], json!({"kind":"target"}));
            assert_eq!(account["rows"].as_array().unwrap().len(), 12);
            assert_eq!(account["columns"].as_array().unwrap().len(), 15);
            assert!(!account["cells"].as_array().unwrap().is_empty());
            assert!(account["layout"].is_object());
        },
    );
}

fn parquet_rows(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    read(
        hosted,
        session,
        operation,
        json!({"request":{"scope":{"kind":"file"}},"offset":1,"limit":2}),
        |bytes| {
            let (header, schema, batches) = decode_frame(bytes);
            let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
            header.validate().unwrap();
            assert_eq!(
                (
                    header.offset,
                    header.limit,
                    header.total,
                    header.retained_rows
                ),
                (1, 2, Some(6_000), 2)
            );
            assert_eq!(rows(&batches), 2);
            assert_eq!(schema.field(0).name(), "vendor_id");
            assert_eq!(
                batches[0]
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int32Array>()
                    .unwrap()
                    .values(),
                &[2, 3]
            );
        },
    );
}

fn parquet_detail(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    let page = page(
        hosted,
        session,
        operation,
        json!({"rowGroup":0,"column":0,"page":0}),
        "page:0:0:0",
    );
    assert!(page.detail.is_none());
    assert!(
        page.blocks
            .iter()
            .any(|block| matches!(block, Block::Bytes { .. }))
    );
}

fn parquet_bytes(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    driver: &Driver,
) {
    // The window holds the file's own bytes from the Page header's first
    // byte, as the retained inventory places it.
    let window = read(
        hosted,
        session,
        operation,
        json!({"request": {"rowGroup":0,"column":0,"page":0,"view":"stored"}, "window": 0}),
        |bytes| {
            let window: DocumentBytesWindowV1 = serde_json::from_slice(bytes).unwrap();
            window.validate().unwrap();
            window
        },
    );
    use datafusion::parquet::file::reader::{FileReader, SerializedFileReader};
    let footer = SerializedFileReader::new(File::open(fixture(driver.source)).unwrap()).unwrap();
    let chunk = footer.metadata().row_group(0).column(0);
    let start = chunk
        .dictionary_page_offset()
        .unwrap_or_else(|| chunk.data_page_offset()) as usize;
    let file = std::fs::read(fixture(driver.source)).unwrap();
    let held = (0..window.hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&window.hex[at..at + 2], 16).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(held, file[start..start + held.len()]);
    assert_eq!(held.len() as u64, window.length.min(BYTE_WINDOW_BYTES));
}

fn query_count(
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

/// Parquet's Query states the counts every Query does, and its structure
/// states what the rows are: the Row Groups' row counts add up to `data`'s,
/// and a Column Chunk's Pages join their chunk.
fn parquet_query_count(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    driver: &Driver,
) {
    query_count(hosted, session, operation, driver);
    let sql = "SELECT CAST(SUM(num_rows) AS BIGINT) AS n FROM row_groups";
    assert_eq!(
        query_value(hosted, session, operation, sql, &["row_groups"]),
        driver.rows
    );
    let sql = "SELECT COUNT(*) AS n FROM pages p JOIN column_chunks c \
               ON p.row_group = c.row_group AND p.column = c.column";
    let pages = single_count(hosted, session, operation, "pages");
    assert_eq!(
        query_value(hosted, session, operation, sql, &["column_chunks", "pages"]),
        pages
    );
}

/// `COUNT(*)` of one Session table, whose Run names that table alone.
fn single_count(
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
fn query_value(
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

struct OutputDirectory(PathBuf);

impl Drop for OutputDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn parquet_generation(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    _: &Driver,
) {
    use datafusion::parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let path = std::env::temp_dir().join(format!(
        "prisena-conformance-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir(&path).unwrap();
    let directory = OutputDirectory(path.canonicalize().unwrap());
    let destination = hosted
        .workbench
        .select_generation_directory(directory.0.clone())
        .unwrap();
    let sequence = hosted
        .workbench
        .prepare_generation(
            &operation.operation_key,
            "conformance-generation",
            &SelectedGenerationDestination::Selected {
                directory_id: destination.directory_id,
            },
            "generated",
            PrivateFormatPayload::new(
                serde_json::to_vec(
                    &json!({"scaleFactor":"0.001","tables":["region"],"formats":["parquet"]}),
                )
                .unwrap(),
            )
            .unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let job = hosted.workbench.submit_prepared(sequence).unwrap();
    let (_, receipt) = claim(hosted, &job, |result| {
        let payload: serde_json::Value = serde_json::from_slice(&result.private_result).unwrap();
        assert_eq!(
            payload["schemaVersion"],
            "prisena-parquet-generation-result-v1"
        );
        assert_eq!(payload["complete"], true);
        assert_eq!(payload["outputCount"], 1);
        let envelope = result.generation_result.as_ref().unwrap();
        assert_eq!(envelope.total_rows, 5);
        assert_eq!(envelope.outputs.len(), 1);
        assert_eq!(envelope.outputs[0].table, "region");
    });
    let published = receipt.published_generation.unwrap();
    assert_eq!(published.total_rows, 5);
    let output = hosted
        .workbench
        .resolve_published_output(&published.outputs[0].output_reference)
        .unwrap();
    assert_eq!(
        output.path,
        directory.0.join("generated/parquet/region.parquet")
    );
    let reader = ParquetRecordBatchReaderBuilder::try_new(File::open(&output.path).unwrap())
        .unwrap()
        .build()
        .unwrap();
    let batches = reader.collect::<Result<Vec<_>, _>>().unwrap();
    assert_eq!(rows(&batches), 5);
    assert_eq!(
        batches[0]
            .schema()
            .fields()
            .iter()
            .map(|field| field.name().as_str())
            .collect::<Vec<_>>(),
        ["r_regionkey", "r_name", "r_comment"]
    );
    assert_eq!(
        batches[0]
            .column(1)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap()
            .value(0),
        "AFRICA"
    );
}

#[cfg(feature = "plugin-hudi")]
#[path = "hudi_local_callback_tests.rs"]
mod hudi_local_callback_tests;

#[cfg(feature = "plugin-hudi")]
#[path = "hudi_footer_host_tests.rs"]
mod hudi_footer_host_tests;
// A COW file slice's own rows (S6d2).
#[cfg(feature = "plugin-hudi")]
#[path = "hudi_slice_preview_tests.rs"]
mod hudi_slice_preview_tests;

// The retained capture as SQL tables beside `data` (ADR-0234).
#[cfg(all(feature = "plugin-hudi", feature = "query"))]
#[path = "hudi_metadata_table_tests.rs"]
mod hudi_metadata_table_tests;
