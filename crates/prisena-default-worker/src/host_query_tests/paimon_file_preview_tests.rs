//! An append data file's own rows (S6e), on the official append corpus: the
//! whole table's rows name their data files, each file's page offers its own
//! rows, and the Preview reads that file alone. A primary-key merge stays
//! whole-table.
use super::*;
use datafusion::arrow::util::display::array_value_to_string;
use prisena_model::document::{DocumentRowsAnnotation, DocumentRowsHeaderV1};

const PREVIEW: &str = "paimon.preview.v1";

fn hosted() -> HostedPlugin {
    let plugin = compiled_plugins()
        .into_iter()
        .find(|plugin| plugin.id() == "paimon")
        .unwrap();
    let assembly = plugin.assemble(&native_platform()).unwrap();
    HostedPlugin::serve("paimon", plugin.provider_id(), assembly, None)
}
/// One Preview's validated header and its rows, each cell as text.
fn preview(
    hosted: &HostedPlugin,
    session: &str,
    request: serde_json::Value,
) -> (DocumentRowsHeaderV1, Vec<Vec<String>>) {
    let bytes = hosted
        .live_read(
            PREVIEW,
            session,
            json!({ "request": request, "offset": 0, "limit": 100 }),
        )
        .unwrap_or_else(|snapshot| panic!("{:?}", snapshot.failure));
    let (header, _, batches) = decode_frame(&bytes);
    let header: DocumentRowsHeaderV1 = serde_json::from_value(header).unwrap();
    header.validate().unwrap();
    let rows = batches
        .iter()
        .flat_map(|batch| {
            (0..batch.num_rows()).map(|row| {
                batch
                    .columns()
                    .iter()
                    .map(|column| array_value_to_string(column, row).unwrap())
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    (header, rows)
}
fn failure(hosted: &HostedPlugin, session: &str, request: serde_json::Value) -> Option<String> {
    let failed = hosted
        .live_read(
            PREVIEW,
            session,
            json!({ "request": request, "offset": 0, "limit": 10 }),
        )
        .unwrap_err();
    failure_code(&failed)
}
fn annotation(header: &DocumentRowsHeaderV1) -> &DocumentRowsAnnotation {
    let [annotation] = header.annotations.as_slice() else {
        panic!("one annotation: {:?}", header.annotations)
    };
    assert_eq!(
        (annotation.id.as_str(), annotation.label.as_str()),
        ("dataFile", "Data file")
    );
    annotation
}
/// The page's own rows block and its subject bar's read, if it offers them.
fn offered(page: &Page) -> Option<serde_json::Value> {
    let block = page.blocks.iter().find_map(|block| match block {
        Block::Rows { operation, .. } => Some(operation),
        _ => None,
    });
    let action = page.actions.iter().find_map(|action| match action {
        Value::Link {
            target: LinkTarget::Rows { operation },
            ..
        } => Some(operation),
        _ => None,
    });
    assert_eq!(block, action, "{}", page.id);
    let operation = block?;
    assert_eq!(operation.function_id, "paimon.preview");
    Some(operation.request.clone())
}

#[test]
fn paimon_append_rows_name_their_files_and_each_files_page_reads_its_own() {
    let source = Source::from_corpus("paimon-append-read-v1", "partitioned");
    let hosted = hosted();
    let (session, _) = open(&hosted, &source, "paimon-file-preview").unwrap();

    // The whole table's rows: no scope, and every row names its data file,
    // whose page each target opens.
    let (whole, rows) = preview(&hosted, &session, json!({}));
    assert!(whole.scope.is_empty());
    let named = annotation(&whole);
    assert_eq!(named.values.len(), rows.len());
    assert!(named.values.iter().all(Option::is_some));
    assert_eq!(named.targets.len(), 4, "four held files hold rows");
    for target in &named.targets {
        let page = projected(&hosted, &session, target.page.load.request.clone());
        assert_eq!(page.id, target.page.id);
        assert_eq!(page.kind.as_deref(), Some("Data file"));
        let entry = target.value;
        assert_eq!(offered(&page), Some(json!({ "entry": entry })));
        assert!(page.blocks.iter().any(|block| matches!(
            block,
            Block::Rows { title: Some(title), .. } if title == "Rows of this data file"
        )));

        // The file's own rows are the whole table's rows that name it, in
        // the same order; the scope is the file and every row names it.
        let (own, own_rows) = preview(&hosted, &session, json!({ "entry": entry }));
        let expected = rows
            .iter()
            .zip(&named.values)
            .filter(|(_, value)| **value == Some(entry))
            .map(|(row, _)| row.clone())
            .collect::<Vec<_>>();
        assert!(!expected.is_empty());
        assert_eq!(own_rows, expected, "entry {entry}");
        assert_eq!(own.total, Some(expected.len() as u64));
        let [crumb] = own.scope.as_slice() else {
            panic!("one crumb")
        };
        assert!(crumb.label.ends_with(".parquet"), "{}", crumb.label);
        let mine = annotation(&own);
        assert_eq!(mine.values, vec![Some(entry); expected.len()]);
        assert_eq!(
            mine.targets
                .iter()
                .map(|target| (target.value, &target.page))
                .collect::<Vec<_>>(),
            [(entry, &target.page)]
        );
    }

    // An entry the recipe does not hold refuses, and the Session still reads.
    assert_eq!(
        failure(&hosted, &session, json!({ "entry": 9999 })).as_deref(),
        Some("paimonPreviewFileUnavailable")
    );
    let (again, _) = preview(&hosted, &session, json!({}));
    assert_eq!(again.retained_rows, whole.retained_rows);
}

#[test]
fn paimon_primary_key_rows_stay_whole_table() {
    let source = Source::new("pk_mor");
    let hosted = hosted();
    let (session, open_result) = open(&hosted, &source, "paimon-pk-file-preview").unwrap();
    // The merge's rows name no file, no file page offers rows, and a file
    // request refuses.
    let (whole, rows) = preview(&hosted, &session, json!({}));
    assert!(!rows.is_empty());
    assert!(whole.scope.is_empty() && whole.annotations.is_empty());
    let files = projected(&hosted, &session, json!({ "section": "files" }));
    let first = files
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Table { rows, .. } => rows.first().and_then(|row| row.first()),
            _ => None,
        })
        .and_then(|value| match value {
            Value::Link {
                target: LinkTarget::DeferredPage { page },
                ..
            } => Some(page.load.request.clone()),
            _ => None,
        })
        .expect("the Data files page lists a held file");
    let entry = first["item"].as_u64().unwrap();
    assert_eq!(
        offered(&projected(&hosted, &session, first)),
        None,
        "a primary-key file's page offers no rows"
    );
    assert_eq!(
        failure(&hosted, &session, json!({ "entry": entry })).as_deref(),
        Some("paimonPreviewFileUnavailable")
    );
    drop(open_result);
}

#[test]
fn paimon_file_preview_follows_its_source() {
    // A changed data file refuses a file's Preview, since its Required
    // verification covers the whole recipe; a new Open reads again.
    use std::io::Write;
    let source = Source::from_corpus("paimon-append-read-v1", "append");
    let hosted = hosted();
    let (session, _) = open(&hosted, &source, "paimon-file-changed").unwrap();
    let (whole, _) = preview(&hosted, &session, json!({}));
    let entry = annotation(&whole).targets[0].value;
    let path = std::fs::read_dir(source.0.join("bucket-0"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "parquet"))
        .unwrap();
    std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(&[0])
        .unwrap();
    assert_eq!(
        failure(&hosted, &session, json!({ "entry": entry })).as_deref(),
        Some("sourceChanged")
    );
    let fresh = Source::from_corpus("paimon-append-read-v1", "append");
    let (session, _) = open(&hosted, &fresh, "paimon-file-recovered").unwrap();
    let (own, rows) = preview(&hosted, &session, json!({ "entry": entry }));
    assert!(!rows.is_empty());
    assert_eq!(own.scope.len(), 1);
}
