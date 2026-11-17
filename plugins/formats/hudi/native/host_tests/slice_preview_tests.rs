//! A COW file slice's own rows (S6d2), on the composed v6 COW table: the
//! slice page offers them, the Preview reads the slice's one base file, and
//! the rows header states the slice and annotates every row with that base
//! file, whose footer page each value opens.
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::arrow::record_batch::RecordBatch;
use prisena_model::document::{
    Block, DocumentPageResultV1, DocumentRowsHeaderV1, LinkTarget, Page, PageDescriptor, Value,
};
use prisena_plugin_harness::decode_frame;
use serde_json::json;

use crate::host_query_tests::plugin_test_support::{HostedPlugin, failure_code};

use super::cow_fixture::{HUDI_SELECTED, HudiFixture, PHYSICAL, hudi_open, hudi_selected_rows};

const PREVIEW: &str = "hudi.preview.v1";

fn hosted() -> HostedPlugin {
    HostedPlugin::start("hudi")
}
/// One Preview's validated header, schema and rows.
fn preview(
    hosted: &HostedPlugin,
    session: &str,
    request: serde_json::Value,
) -> (DocumentRowsHeaderV1, SchemaRef, Vec<RecordBatch>) {
    let bytes = hosted
        .live_read(PREVIEW, session, request)
        .unwrap_or_else(|snapshot| panic!("{:?}", snapshot.failure));
    let (header, schema, batches) = decode_frame(&bytes);
    let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
    header.validate().unwrap();
    (header, schema, batches)
}
/// The footer page the slice page's own footer action opens.
fn footer(slice: &Page) -> &PageDescriptor {
    slice
        .actions
        .iter()
        .find_map(|action| match action {
            Value::Link {
                target: LinkTarget::DeferredPage { page },
                ..
            } => Some(page.as_ref()),
            _ => None,
        })
        .expect("a slice page opens its base file's footer")
}

#[test]
fn hudi_slice_preview_reads_its_base_file_states_its_slice_and_opens_its_footer() {
    let fixture = HudiFixture::new();
    let hosted = hosted();
    let (session, open) = hudi_open(&hosted, &fixture, "hudi-slice-preview");
    let slice = open
        .document
        .pages
        .iter()
        .find(|page| page.id == "cow-slice-0")
        .expect("the composed table's one slice page");
    let Some(Block::Rows { operation, .. }) = slice.blocks.last() else {
        panic!("the slice page offers its own rows")
    };
    assert_eq!(operation.function_id, "hudi.preview");
    assert_eq!(operation.request, json!({ "slice": 0 }));

    // The slice's rows are every row of its one base file, here the whole
    // table's, in the same order.
    let rows = hudi_selected_rows(&fixture);
    let (header, schema, batches) = preview(
        &hosted,
        &session,
        json!({ "request": operation.request, "offset": 0, "limit": 100 }),
    );
    let (whole, whole_schema, whole_batches) = preview(
        &hosted,
        &session,
        json!({ "request": {}, "offset": 0, "limit": 100 }),
    );
    assert_eq!(header.retained_rows, rows);
    assert_eq!(schema, whole_schema);
    assert_eq!(concat(&batches), concat(&whole_batches));
    // The whole snapshot's rows state neither a scope nor annotations.
    assert!(whole.scope.is_empty() && whole.annotations.is_empty());

    // The scope is the slice page's own title.
    assert_eq!(
        header
            .scope
            .iter()
            .map(|crumb| (crumb.label.as_str(), crumb.icon.as_deref()))
            .collect::<Vec<_>>(),
        [(slice.title.as_str(), Some("fileSlice"))]
    );
    // Every row names its base file, and the one target is the footer page
    // the slice page opens, which loads.
    let [annotation] = header.annotations.as_slice() else {
        panic!("one annotation")
    };
    assert_eq!(
        (annotation.id.as_str(), annotation.label.as_str()),
        ("baseFile", "Base file")
    );
    let page = footer(slice);
    let file = page.load.request["file"].as_u64().unwrap();
    assert_eq!(annotation.values, vec![Some(file); rows as usize]);
    let [target] = annotation.targets.as_slice() else {
        panic!("one target")
    };
    assert_eq!((target.value, &target.page), (file, page));
    let bytes = hosted
        .live_read(PHYSICAL, &session, target.page.load.request.clone())
        .unwrap_or_else(|snapshot| panic!("{:?}", snapshot.failure));
    let loaded: DocumentPageResultV1 = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(loaded.page.id, target.page.id);

    // A window keeps the values of the rows it keeps.
    let (header, _, batches) = preview(
        &hosted,
        &session,
        json!({ "request": { "slice": 0 }, "offset": 1, "limit": 2 }),
    );
    assert_eq!((header.offset, header.retained_rows), (1, 2));
    assert_eq!(concat(&batches), concat(&whole_batches).slice(1, 2));
    assert_eq!(header.annotations[0].values, vec![Some(file); 2]);

    // A slice the recipe does not hold refuses, and the Session still reads.
    let failed = hosted
        .live_read(
            PREVIEW,
            &session,
            json!({ "request": { "slice": 1 }, "offset": 0, "limit": 10 }),
        )
        .unwrap_err();
    assert_eq!(failure_code(&failed).as_deref(), Some("hudiPreviewRefused"));
    let (header, _, _) = preview(
        &hosted,
        &session,
        json!({ "request": { "slice": 0 }, "offset": 0, "limit": 1 }),
    );
    assert_eq!(header.retained_rows, 1);
}

/// A frame's rows as one batch, whatever its batch boundaries.
fn concat(batches: &[RecordBatch]) -> RecordBatch {
    datafusion::arrow::compute::concat_batches(&batches[0].schema(), batches).unwrap()
}

#[test]
fn hudi_slice_preview_follows_its_source() {
    // A grown base file refuses the slice's Preview at binding; a new Open
    // reads again.
    use std::io::Write;
    let fixture = HudiFixture::new();
    let hosted = hosted();
    let (session, _) = hudi_open(&hosted, &fixture, "hudi-slice-changed");
    std::fs::OpenOptions::new()
        .append(true)
        .open(fixture.root.join(HUDI_SELECTED))
        .unwrap()
        .write_all(&[0])
        .unwrap();
    let failed = hosted
        .live_read(
            PREVIEW,
            &session,
            json!({ "request": { "slice": 0 }, "offset": 0, "limit": 10 }),
        )
        .unwrap_err();
    assert_eq!(failure_code(&failed).as_deref(), Some("sourceChanged"));
    assert!(failed.result.is_none());
    let fresh = HudiFixture::new();
    let (session, _) = hudi_open(&hosted, &fresh, "hudi-slice-recovered");
    let (header, _, _) = preview(
        &hosted,
        &session,
        json!({ "request": { "slice": 0 }, "offset": 0, "limit": 10 }),
    );
    assert_eq!(header.retained_rows, hudi_selected_rows(&fresh));
}
