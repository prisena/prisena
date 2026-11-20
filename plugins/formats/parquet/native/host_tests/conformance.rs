use std::fs::File;
#[cfg(feature = "generate")]
use std::path::PathBuf;

use datafusion::arrow::array::Int32Array;
#[cfg(feature = "generate")]
use datafusion::arrow::array::StringArray;
#[cfg(feature = "generate")]
use prisena_core::{PrivateFormatPayload, SelectedGenerationDestination};
use prisena_format_plugin_contract::{OperationClassV1, OperationDeclarationV1};
use prisena_model::document::{
    BYTE_WINDOW_BYTES, Block, DocumentBytesWindowV1, DocumentRowsHeaderV1, Value,
};
use prisena_plugin_harness::decode_frame;
use serde_json::json;

#[cfg(feature = "generate")]
use crate::host_query_tests::plugin_test_support::claim;
#[cfg(feature = "query")]
use crate::host_query_tests::plugin_test_support::{
    COUNT_DATA_SQL, query_count, query_value, single_count,
};
use crate::host_query_tests::plugin_test_support::{
    CaseContext, Driver, HostedPlugin, case, fixture, outline, page, read, rows,
};

pub(crate) fn driver() -> Driver {
    use OperationClassV1::{LiveRead, RetainedProjection};
    Driver {
        source: "prisena-demo.parquet",
        rows: 6_000,
        open: "parquet.open.v1",
        open_request: json!({}),
        exceptions: &[],
        query_tables: &["row_groups", "column_chunks", "pages"],
        cases: vec![
            case(
                "parquet.schema.v1",
                RetainedProjection,
                json!({}),
                parquet_schema,
            ),
            case(
                "parquet.row-groups.v1",
                RetainedProjection,
                json!({"offset":0,"limit":3}),
                parquet_row_groups,
            ),
            case(
                "parquet.column-chunks.v1",
                RetainedProjection,
                json!({"rowGroup":0,"offset":0,"limit":3}),
                parquet_columns,
            ),
            case(
                "parquet.pages.v1",
                RetainedProjection,
                json!({"rowGroup":0,"column":0,"offset":0,"limit":3}),
                parquet_pages,
            ),
            case(
                "parquet.quick-look.v1",
                RetainedProjection,
                json!({"subject":{"kind":"target"},"detail":"folded"}),
                parquet_quick_look,
            ),
            case(
                "parquet.preview.v1",
                LiveRead,
                json!({"request":{"scope":{"kind":"file"}},"offset":1,"limit":2}),
                parquet_rows,
            ),
            case(
                "parquet.page-bytes.v1",
                LiveRead,
                json!({"request": {"rowGroup":0,"column":0,"page":0,"view":"stored"}, "window": 0}),
                parquet_bytes,
            ),
            case(
                "parquet.page-introspect.v1",
                LiveRead,
                json!({"rowGroup":0,"column":0,"page":0}),
                parquet_detail,
            ),
            #[cfg(feature = "query")]
            case(
                "parquet.query.v1",
                OperationClassV1::EngineExecution,
                COUNT_DATA_SQL,
                parquet_query_count,
            ),
            #[cfg(feature = "generate")]
            case(
                "parquet.generate.v1",
                OperationClassV1::Generation,
                json!({"scaleFactor":"0.001","tables":["region"],"formats":["parquet"]}),
                parquet_generation,
            ),
        ],
    }
}

fn parquet_schema(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let schema = page(hosted, session, operation, case.request.json(), "schema");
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
    case: CaseContext<'_>,
) {
    let page = page(
        hosted,
        session,
        operation,
        case.request.json(),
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
    case: CaseContext<'_>,
) {
    let page = page(
        hosted,
        session,
        operation,
        case.request.json(),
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
    case: CaseContext<'_>,
) {
    let chunk = page(
        hosted,
        session,
        operation,
        case.request.json(),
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
    case: CaseContext<'_>,
) {
    read(hosted, session, operation, case.request.json(), |bytes| {
        let account: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(account["subject"], json!({"kind":"target"}));
        assert_eq!(account["rows"].as_array().unwrap().len(), 12);
        assert_eq!(account["columns"].as_array().unwrap().len(), 15);
        assert!(!account["cells"].as_array().unwrap().is_empty());
        assert!(account["layout"].is_object());
    });
}

fn parquet_rows(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    read(hosted, session, operation, case.request.json(), |bytes| {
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
    });
}

fn parquet_detail(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    let page = page(
        hosted,
        session,
        operation,
        case.request.json(),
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
    case: CaseContext<'_>,
) {
    // The window holds the file's own bytes from the Page header's first
    // byte, as the retained inventory places it.
    let window = read(hosted, session, operation, case.request.json(), |bytes| {
        let window: DocumentBytesWindowV1 = serde_json::from_slice(bytes).unwrap();
        window.validate().unwrap();
        window
    });
    use datafusion::parquet::file::reader::{FileReader, SerializedFileReader};
    let footer =
        SerializedFileReader::new(File::open(fixture(case.driver.source)).unwrap()).unwrap();
    let chunk = footer.metadata().row_group(0).column(0);
    let start = chunk
        .dictionary_page_offset()
        .unwrap_or_else(|| chunk.data_page_offset()) as usize;
    let file = std::fs::read(fixture(case.driver.source)).unwrap();
    let held = (0..window.hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&window.hex[at..at + 2], 16).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(held, file[start..start + held.len()]);
    assert_eq!(held.len() as u64, window.length.min(BYTE_WINDOW_BYTES));
}

/// Parquet's Query states the counts every Query does, and its structure
/// states what the rows are: the Row Groups' row counts add up to `data`'s,
/// and a Column Chunk's Pages join their chunk.
#[cfg(feature = "query")]
fn parquet_query_count(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
) {
    query_count(hosted, session, operation, case);
    let sql = "SELECT CAST(SUM(num_rows) AS BIGINT) AS n FROM row_groups";
    assert_eq!(
        query_value(hosted, session, operation, sql, &["row_groups"]),
        case.driver.rows
    );
    let sql = "SELECT COUNT(*) AS n FROM pages p JOIN column_chunks c \
               ON p.row_group = c.row_group AND p.column = c.column";
    let pages = single_count(hosted, session, operation, "pages");
    assert_eq!(
        query_value(hosted, session, operation, sql, &["column_chunks", "pages"]),
        pages
    );
}

#[cfg(feature = "generate")]
struct OutputDirectory(PathBuf);

#[cfg(feature = "generate")]
impl Drop for OutputDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(feature = "generate")]
fn parquet_generation(
    hosted: &HostedPlugin,
    _: &str,
    operation: &OperationDeclarationV1,
    case: CaseContext<'_>,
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
            PrivateFormatPayload::new(serde_json::to_vec(&case.request.json()).unwrap()).unwrap(),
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
