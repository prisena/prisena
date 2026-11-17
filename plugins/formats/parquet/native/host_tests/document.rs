use prisena_core::PrivateFormatPayload;
use prisena_model::document::{
    Block, BlockTool, DocumentOutlineResultV1, DocumentPageResultV1, LinkTarget,
    OpenDocumentResultV1, OperationRef, Page, PageDescriptor, Value,
};

use prisena_plugin_harness::decode_frame;

use crate::host_query_tests::plugin_test_support::{HostedPlugin, demo_fixture, rows};

fn open(hosted: &HostedPlugin) -> (String, OpenDocumentResultV1) {
    let (session, open) = hosted
        .open_file("parquet.open.v1", &demo_fixture(), b"{}")
        .unwrap();
    let result: OpenDocumentResultV1 = serde_json::from_slice(&open).unwrap();
    result.validate().unwrap();
    (session, result)
}

fn page(hosted: &HostedPlugin, session: &str, operation: &OperationRef, id: &str) -> Page {
    let result: DocumentPageResultV1 =
        serde_json::from_value(hosted.document_operation(session, operation)).unwrap();
    result.validate().unwrap();
    assert_eq!(
        result.page.id, id,
        "{} returns the page it was asked for",
        operation.function_id
    );
    result.page
}

fn open_descriptor(hosted: &HostedPlugin, session: &str, descriptor: &PageDescriptor) -> Page {
    page(hosted, session, &descriptor.load, &descriptor.id)
}

/// The first deferred-page link of a page whose id starts with `prefix`.
fn link_to(page: &Page, prefix: &str) -> PageDescriptor {
    page.blocks
        .iter()
        .flat_map(|block| match block {
            Block::KeyValues { rows, .. } => rows.iter().map(|row| &row.value).collect::<Vec<_>>(),
            Block::Table { rows, .. } => rows.iter().flatten().collect(),
            _ => Vec::new(),
        })
        .find_map(|value| match value {
            Value::Link {
                target: LinkTarget::DeferredPage { page },
                ..
            } if page.id.starts_with(prefix) => Some(page.as_ref().clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{} links a {prefix} page", page.id))
}

fn rows_operation(page: &Page) -> OperationRef {
    page.blocks
        .iter()
        .find_map(|block| match block {
            Block::Rows { operation, .. } => Some(operation.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{} has rows", page.id))
}

fn window(
    hosted: &HostedPlugin,
    session: &str,
    operation: &OperationRef,
    offset: u64,
    limit: u64,
) -> Vec<u8> {
    hosted
        .live_read(
            &format!("{}.v1", operation.function_id),
            session,
            serde_json::json!({ "request": operation.request, "offset": offset, "limit": limit }),
        )
        .unwrap_or_else(|snapshot| panic!("the rows window failed: {snapshot:?}"))
}

/// Open → Document → Row Groups → a Row Group → a Column Chunk → a Page →
/// Page detail (the one live read of the walk) → rows at Row Group scope.
#[test]
fn parquet_document_walk_reaches_page_detail_and_row_group_rows_through_the_host_api() {
    let hosted = HostedPlugin::start("parquet");
    let (session, open) = open(&hosted);
    assert_eq!(open.overview.source_name, "prisena-demo.parquet");
    let pages = open
        .document
        .pages
        .iter()
        .map(|page| page.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(pages, ["overview", "schema", "row-groups"]);

    let listed = &open.document.pages[2];
    let row_groups = page(
        &hosted,
        &session,
        listed.load.as_ref().unwrap(),
        "row-groups",
    );
    let Some(Block::Table { total, offset, .. }) = row_groups
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Table { .. }))
    else {
        panic!("the Row Groups page holds its window");
    };
    assert_eq!((*offset, *total), (Some(0), Some(12)));

    let row_group = open_descriptor(&hosted, &session, &link_to(&row_groups, "row-group:"));
    assert_eq!(row_group.id, "row-group:0");
    let column_chunk = open_descriptor(&hosted, &session, &link_to(&row_group, "column-chunk:"));
    assert_eq!(column_chunk.id, "column-chunk:0:0");
    let physical = open_descriptor(&hosted, &session, &link_to(&column_chunk, "page:"));
    assert_eq!(physical.id, "page:0:0:0");

    // Opening the Page read nothing. Its detail read (ADR-0160) is a live
    // read returning the same page, completed with its Page Detail.
    let read = physical
        .detail
        .clone()
        .expect("a Page names its detail read");
    assert!(hosted.live_reads.contains(&read.function_id));
    let detail = page(&hosted, &session, &read, "page:0:0:0");
    assert!(detail.detail.is_none());
    assert!(
        detail
            .blocks
            .iter()
            .any(|block| block.tool() == BlockTool::Physical)
    );
    assert!(
        detail
            .blocks
            .iter()
            .any(|block| matches!(block, Block::Bytes { .. }))
    );

    let (header, schema, batches) = decode_frame(&window(
        &hosted,
        &session,
        &rows_operation(&row_group),
        0,
        3,
    ));
    assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
    assert_eq!(header["retainedRows"], 3);
    assert_eq!(header["total"], 500);
    assert_eq!(rows(&batches), 3);
    assert_eq!(
        header["columns"].as_array().unwrap().len(),
        schema.fields().len()
    );
    assert_eq!(header["annotations"], serde_json::json!([]));
    // ADR-0175 leaves the scope's meaning in its title; a complete
    // Row Group window needs no repeated explanation or shortfall note.
    assert_eq!(header["notes"], serde_json::json!([]));
}

/// Open → Schema (a retained projection) → a leaf's field page → its
/// Column Chunk page, and a group's field page, through the Host API.
#[test]
fn parquet_schema_catalog_and_field_pages_project_through_the_host_api() {
    let hosted = HostedPlugin::start("parquet");
    let (session, open) = open(&hosted);
    let listed = &open.document.pages[1];
    assert!(
        !hosted
            .live_reads
            .contains(&listed.load.as_ref().unwrap().function_id)
    );
    let schema = page(&hosted, &session, listed.load.as_ref().unwrap(), "schema");
    let Some(Block::TreeTable {
        columns,
        rows,
        total,
        ..
    }) = schema
        .blocks
        .iter()
        .find(|block| matches!(block, Block::TreeTable { .. }))
    else {
        panic!("the Schema page holds the Columns table");
    };
    assert_eq!(rows.len(), 19);
    assert_eq!(*total, None);
    let position = |id: &str| columns.iter().position(|column| column.id == id).unwrap();
    let borough = rows
        .iter()
        .find(|row| matches!(&row.cells[0], Value::Text { value, .. } if value == "borough"))
        .unwrap();
    assert_eq!(borough.cells[position("rowGroups")], Value::count(12));
    assert_eq!(borough.cells[position("levels")], Value::text("1 / 0"));
    let Some(LinkTarget::DeferredPage { page: descriptor }) = &borough.link else {
        panic!("a row opens its field page");
    };

    // The field page: one Column Chunk per Row Group, each linking on.
    let field = open_descriptor(&hosted, &session, descriptor);
    let Some(Block::Table {
        rows: chunks,
        total,
        ..
    }) = field
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Table { .. }))
    else {
        panic!("a leaf's field page lists its Column Chunks");
    };
    assert_eq!((chunks.len(), *total), (12, Some(12)));
    let chunk = link_to(&field, "column-chunk:");
    assert_eq!(chunk.id, "column-chunk:0:10");
    let column_chunk = open_descriptor(&hosted, &session, &chunk);
    assert_eq!(column_chunk.title, "pickup_location.borough");
    assert_eq!(link_to(&field, "row-group:").id, "row-group:0");
    // Its Row Groups page through windows of the same projection.
    let window = page(
        &hosted,
        &session,
        &OperationRef::with_request(
            "parquet.schema",
            serde_json::json!({ "fieldPath": "pickup_location.borough", "offset": 10, "limit": 5 }),
        ),
        &descriptor.id,
    );
    let Some(Block::Table {
        rows,
        offset,
        previous,
        more,
        ..
    }) = window
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Table { .. }))
    else {
        panic!("the window is a table");
    };
    assert_eq!((rows.len(), *offset), (2, Some(10)));
    assert!(more.is_none() && previous.is_some());

    // A group's page lists its Members.
    let group = rows_link_free_group(&hosted, &session, &schema);
    assert!(group.blocks.iter().any(|block| matches!(block,
        Block::TreeTable { title: Some(title), rows, .. } if title == "Members" && rows.len() == 2)));

    // A window names a field; a window of the Schema page itself does not exist.
    let refused = hosted.workbench.project_retained(
        "parquet.schema.v1",
        &session,
        PrivateFormatPayload::new(br#"{"offset":5}"#.to_vec()).unwrap(),
    );
    assert!(refused.is_err());
}

/// The field page of `pickup_location`, opened from its Schema row.
fn rows_link_free_group(hosted: &HostedPlugin, session: &str, schema: &Page) -> Page {
    let Some(Block::TreeTable { rows, .. }) = schema
        .blocks
        .iter()
        .find(|block| matches!(block, Block::TreeTable { .. }))
    else {
        panic!("the Schema page holds the Columns table");
    };
    let row = rows
        .iter()
        .find(
            |row| matches!(&row.cells[0], Value::Text { value, .. } if value == "pickup_location"),
        )
        .unwrap();
    let Some(LinkTarget::DeferredPage { page }) = &row.link else {
        panic!("a group row opens its field page");
    };
    open_descriptor(hosted, session, page)
}

#[test]
fn parquet_rows_windows_annotate_row_and_page_ownership() {
    let hosted = HostedPlugin::start("parquet");
    let (session, _) = open(&hosted);
    let file = serde_json::json!({ "kind": "file" });
    let (header, _, batches) = decode_frame(&hosted.preview(&session, file, 495, 10));
    assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
    assert_eq!(
        (header["offset"].as_u64(), header["total"].as_u64()),
        (Some(495), Some(6_000))
    );
    assert_eq!(rows(&batches), 10);
    assert_eq!(header["annotations"][0]["id"], "rowGroup");
    // Each Row Group ordinal the window holds opens its Row Group page.
    assert_eq!(
        header["annotations"][0]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|target| (
                target["value"].as_u64().unwrap(),
                target["page"]["id"].as_str().unwrap()
            ))
            .collect::<Vec<_>>(),
        [(0, "row-group:0"), (1, "row-group:1")]
    );
    assert_eq!(
        header["annotations"][0]["values"],
        serde_json::json!([0, 0, 0, 0, 0, 1, 1, 1, 1, 1])
    );

    let chunk = serde_json::json!({ "kind": "columnChunk", "rowGroup": 0, "column": 0 });
    let (header, _, _) = decode_frame(&hosted.preview(&session, chunk, 0, 5));
    let ids = header["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|annotation| annotation["id"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert_eq!(ids, ["page", "columnChunkRow", "pageRow"]);
    // Each names the level its values count in.
    assert_eq!(
        header["annotations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|annotation| annotation["icon"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["page", "columnChunk", "range"]
    );
    // A Column Chunk's rows are its values in order.
    assert_eq!(
        header["annotations"][1]["values"],
        serde_json::json!([0, 1, 2, 3, 4])
    );

    // A Dictionary Page holds no logical rows: its window says why.
    let dictionary = serde_json::json!({ "kind": "page", "rowGroup": 0, "column": 0, "page": 0 });
    let (header, schema, batches) = decode_frame(&hosted.preview(&session, dictionary, 0, 5));
    if header["retainedRows"] == 0 && schema.fields().is_empty() {
        assert!(batches.iter().all(|batch| batch.num_rows() == 0));
        assert!(
            !header["unavailable"]["message"]
                .as_str()
                .unwrap()
                .is_empty()
        );
        assert!(header["unavailable"]["code"].is_string());
    }
}

#[test]
fn parquet_outline_lists_row_groups_column_chunks_and_pages_lazily() {
    let hosted = HostedPlugin::start("parquet");
    let (session, open) = open(&hosted);
    let row_groups = open.document.outline[0]
        .children
        .iter()
        .find(|node| node.id == "row-groups")
        .unwrap();
    let listing = |operation: &OperationRef| -> DocumentOutlineResultV1 {
        let result: DocumentOutlineResultV1 =
            serde_json::from_value(hosted.document_operation(&session, operation)).unwrap();
        result.validate().unwrap();
        result
    };
    let groups = listing(row_groups.more.as_ref().unwrap());
    assert_eq!(groups.nodes.len(), 12);
    assert!(groups.more.is_none());
    let first = &groups.nodes[0];
    assert_eq!(first.deferred_page.as_ref().unwrap().id, "row-group:0");
    let columns = listing(first.more.as_ref().unwrap());
    let chunk = &columns.nodes[0];
    assert_eq!(chunk.deferred_page.as_ref().unwrap().id, "column-chunk:0:0");
    let pages = listing(chunk.more.as_ref().unwrap());
    assert_eq!(
        pages.nodes[0].deferred_page.as_ref().unwrap().id,
        "page:0:0:0"
    );
    let schema = open.document.outline[0]
        .children
        .iter()
        .find(|node| node.id == "schema")
        .unwrap();
    assert!(!listing(schema.more.as_ref().unwrap()).nodes.is_empty());
}

#[test]
fn parquet_quick_look_accounts_project_from_the_retained_session() {
    let hosted = HostedPlugin::start("parquet");
    let (session, open) = open(&hosted);
    let Some(Block::Custom { payload, .. }) = open.document.pages[0]
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Custom { .. }))
    else {
        panic!("the landing page holds the Quick Look block");
    };
    let account = hosted.project(
        "parquet.quick-look.v1",
        &session,
        &serde_json::to_vec(
            &serde_json::json!({ "subject": payload["subject"], "detail": "folded" }),
        )
        .unwrap(),
    );
    assert_eq!(account["subject"], serde_json::json!({ "kind": "target" }));
    assert_eq!(account["coverage"]["kind"], "complete");
    assert!(!account["rows"].as_array().unwrap().is_empty());
}

#[test]
fn parquet_projections_refuse_conflicting_requests() {
    let hosted = HostedPlugin::start("parquet");
    let (session, _) = open(&hosted);
    let refused = hosted.workbench.project_retained(
        "parquet.pages.v1",
        &session,
        PrivateFormatPayload::new(br#"{"rowGroup":0,"column":0,"page":0,"outline":true}"#.to_vec())
            .unwrap(),
    );
    assert!(refused.is_err());
    let unknown = hosted.workbench.project_retained(
        "parquet.column-chunks.v1",
        &session,
        PrivateFormatPayload::new(br#"{"rowGroup":99}"#.to_vec()).unwrap(),
    );
    assert!(unknown.is_err());
}
