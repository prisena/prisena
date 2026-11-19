//! Existing Iceberg row fixtures and the ordinary production-factory conformance.

use super::*;
#[cfg(feature = "query")]
use crate::host_query_tests::plugin_test_support::rows;
use crate::host_query_tests::plugin_test_support::{FixtureRequest, ResolvedJson, export_fixture};
use datafusion::arrow::array::{Int64Array, StringArray};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::parquet::arrow::{
    ArrowWriter, PARQUET_FIELD_ID_META_KEY, arrow_writer::ArrowWriterOptions,
};
use datafusion::parquet::basic::{Compression, Encoding};
use datafusion::parquet::file::properties::{EnabledStatistics, WriterProperties};

pub(crate) fn fixture(rows: usize) -> CompleteSource {
    fixture_regions(
        rows,
        Arc::new(StringArray::from_iter_values(std::iter::repeat_n(
            "east", rows,
        ))),
    )
}
pub(crate) fn fixture_regions(rows: usize, regions: Arc<StringArray>) -> CompleteSource {
    let schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), "1".to_owned())].into()),
        Field::new("region", DataType::Utf8, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), "2".to_owned())].into()),
    ]));
    let batch = RecordBatch::try_new(
        schema.clone(),
        vec![
            Arc::new(Int64Array::from_iter_values((0..rows).map(|n| n as i64))),
            regions,
        ],
    )
    .unwrap();
    let options = ArrowWriterOptions::new()
        .with_skip_arrow_metadata(true)
        .with_properties(
            WriterProperties::builder()
                .set_compression(Compression::UNCOMPRESSED)
                .set_dictionary_enabled(false)
                .set_encoding(Encoding::PLAIN)
                .set_statistics_enabled(EnabledStatistics::None)
                .build(),
        );
    let mut bytes = Vec::new();
    let mut writer = ArrowWriter::try_new_with_options(&mut bytes, schema, options).unwrap();
    writer.write(&batch).unwrap();
    writer.close().unwrap();
    let root = std::env::temp_dir().join(format!(
        "prisena-iceberg-ready-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&root).unwrap();
    prisena_plugin_iceberg::capture_probe::write_row_fixture(&root, &bytes, rows as u64).unwrap();
    let root = root.canonicalize().unwrap();
    let members = [
        "metadata/selected.json",
        "metadata/list.avro",
        "metadata/manifest.avro",
        "data/part-0.parquet",
        "data/part-1.parquet",
    ]
    .into_iter()
    .map(|p| {
        let m = std::fs::metadata(root.join(p)).unwrap();
        (m.dev(), m.ino())
    })
    .collect();
    CompleteSource { root, members }
}
pub(crate) fn ordinary_body(n: usize) -> CompleteSource {
    let regions = StringArray::from(
        (0..n)
            .map(|i| match i % 4 {
                0 => None,
                1 => Some(""),
                2 => Some("元"),
                _ => Some("east"),
            })
            .collect::<Vec<_>>(),
    );
    fixture_regions(n, Arc::new(regions))
}
pub(crate) fn ordinary_footer_request(
    hosted: &HostedPlugin,
    session: &str,
    _: &prisena_model::document::OpenDocumentResultV1,
) -> ResolvedJson {
    use prisena_model::document::{Block, DocumentPageResultV1, LinkTarget, Value};
    let members = hosted.project(
        "iceberg.metadata.v1",
        session,
        br#"{"completeSection":"members","offset":0}"#,
    );
    let members: DocumentPageResultV1 = serde_json::from_value(members).unwrap();
    let descriptor = members
        .page
        .blocks
        .into_iter()
        .find_map(|b| match b {
            Block::Table { rows, .. } => {
                rows.into_iter()
                    .flat_map(|r| r.into_iter())
                    .find_map(|v| match v {
                        Value::Link {
                            target: LinkTarget::DeferredPage { page },
                            ..
                        } if page.load.function_id == "iceberg.physical" => Some(page),
                        _ => None,
                    })
            }
            _ => None,
        })
        .unwrap();
    ResolvedJson {
        body: descriptor.load.request,
        page_id: Some(descriptor.id),
    }
}

/// Ordinary generated-factory success fixture for the exhaustive catalog test.
/// This receives the existing real Host; no probe/fixture profile/Task is injected.
pub(crate) fn ordinary_conformance(
    hosted: &HostedPlugin,
    operation: &prisena_format_plugin_contract::OperationDeclarationV1,
    request: &FixtureRequest,
) {
    use datafusion::arrow::array::Array as _;
    let function = operation.function_id.as_str();
    let source = ordinary_body(257);
    let request_id = format!("conformance-{}", function.replace('.', "-"));
    let (job, terminal) = submit(hosted, &source, &request_id);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let open: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&result.private_result).unwrap();
    open.validate().unwrap();
    assert_eq!(open.overview.source_path, source.root.display().to_string());
    assert_eq!(open.overview.query_columns, ["id", "region"]);
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    match function {
        "iceberg.physical" => {
            use prisena_model::document::{Block, DocumentPageResultV1, Value};
            let resolved = request.resolve_json(hosted, &session, &open, operation);
            let bytes = hosted
                .live_read("iceberg.physical.v1", &session, resolved.body)
                .unwrap();
            let page: DocumentPageResultV1 = serde_json::from_slice(&bytes).unwrap();
            page.validate().unwrap();
            assert_eq!(page.page.id, resolved.page_id.unwrap());
            let rows = page
                .page
                .blocks
                .iter()
                .find_map(|b| match b {
                    Block::KeyValues {
                        title: Some(t),
                        rows,
                        ..
                    } if t == "Source reads" => Some(rows),
                    _ => None,
                })
                .unwrap();
            assert!(rows.iter().any(|r| r.label == "Metadata bytes read"
                && matches!(&r.value, Value::Bytes { value, .. } if *value > 0)));
            assert!(rows.iter().any(|r| r.label == "Data bytes read"
                && matches!(&r.value, Value::Bytes { value: 0, .. })));
        }
        "iceberg.preview" => {
            let frame = hosted
                .live_read("iceberg.preview.v1", &session, request.json())
                .unwrap();
            let (header, schema, batches) = decode_frame(&frame);
            assert_eq!(header["schemaVersion"], "prisena-document-rows-v1");
            assert_eq!(header["retainedRows"], 100);
            assert!(header["total"].is_null());
            assert_eq!(schema.field(0).name(), "id");
            let mut next = 0_i64;
            for batch in &batches {
                let ids = batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap();
                let regions = batch
                    .column(1)
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .unwrap();
                for row in 0..batch.num_rows() {
                    assert_eq!(ids.value(row), next);
                    match next % 4 {
                        0 => assert!(regions.is_null(row)),
                        1 => assert_eq!(regions.value(row), ""),
                        2 => assert_eq!(regions.value(row), "元"),
                        _ => assert_eq!(regions.value(row), "east"),
                    };
                    next += 1;
                }
            }
            assert_eq!(next, 100);
        }
        #[cfg(feature = "query")]
        "iceberg.query" => {
            let result = hosted.claim_function_query(function, &session, request.sql());
            let (header, _, batches) = decode_frame(&result.frame);
            assert_eq!(header["tables"], json!(["data"]));
            assert_eq!(rows(&batches), 1);
            let values = (0..3)
                .map(|c| {
                    batches[0]
                        .column(c)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap()
                        .value(0)
                })
                .collect::<Vec<_>>();
            assert_eq!(values, [514, 65792, 384]);
            assert_eq!(result.plan_phases().len(), 4);
        }
        other => panic!("unexpected ordinary Iceberg conformance {other}"),
    }
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, SessionReferenceKind::File)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while source.descriptors() != 0 && Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert_eq!(
        source.descriptors(),
        0,
        "same real ordinary fixture descriptors retire"
    );
    assert!(hosted.connection.is_live());
}
#[cfg(feature = "query")]
pub(crate) fn fixture_positions(
    rows: usize,
    regions: Arc<StringArray>,
    empty: bool,
) -> CompleteSource {
    // All disposable writer/Value work precedes Open and every observation.
    fn physical_body(batch: RecordBatch, row_group_rows: Option<usize>) -> Vec<u8> {
        let options = ArrowWriterOptions::new()
            .with_skip_arrow_metadata(true)
            .with_properties(
                WriterProperties::builder()
                    .set_compression(Compression::UNCOMPRESSED)
                    .set_dictionary_enabled(false)
                    .set_encoding(Encoding::PLAIN)
                    .set_statistics_enabled(EnabledStatistics::None)
                    .set_max_row_group_row_count(row_group_rows)
                    .build(),
            );
        let mut bytes = Vec::new();
        let mut writer =
            ArrowWriter::try_new_with_options(&mut bytes, batch.schema(), options).unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
        bytes
    }
    fn body(paths: Vec<&str>, positions: Vec<i64>) -> Vec<u8> {
        let schema = Arc::new(Schema::new(vec![
            Field::new("file_path", DataType::Utf8, true).with_metadata(
                [(
                    PARQUET_FIELD_ID_META_KEY.to_owned(),
                    "2147483546".to_owned(),
                )]
                .into(),
            ),
            Field::new("pos", DataType::Int64, true).with_metadata(
                [(
                    PARQUET_FIELD_ID_META_KEY.to_owned(),
                    "2147483545".to_owned(),
                )]
                .into(),
            ),
        ]));
        physical_body(
            RecordBatch::try_new(
                schema,
                vec![
                    Arc::new(StringArray::from_iter_values(paths)),
                    Arc::new(Int64Array::from_iter_values(positions)),
                ],
            )
            .unwrap(),
            None,
        )
    }
    let mut fixture = fixture_regions(rows, regions.clone());
    let data_schema = Arc::new(Schema::new(vec![
        Field::new("id", DataType::Int64, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), "1".to_owned())].into()),
        Field::new("region", DataType::Utf8, true)
            .with_metadata([(PARQUET_FIELD_ID_META_KEY.to_owned(), "2".to_owned())].into()),
    ]));
    let data_bytes = physical_body(
        RecordBatch::try_new(
            data_schema,
            vec![
                Arc::new(Int64Array::from_iter_values((0..rows).map(|id| id as i64))),
                regions,
            ],
        )
        .unwrap(),
        Some(129),
    );
    // Data has TWO physical Row Groups129+128; a global position256 lies in
    // the second group. The separate260-row delete body crosses batch256.
    for index in 0..2 {
        std::fs::write(
            fixture.root.join(format!("data/part-{index}.parquet")),
            &data_bytes,
        )
        .unwrap();
    }
    // Existing5 applies to old data0/seq5, NOT later data1/seq7. It contains a
    // data1 position deliberately, so a leaked shared path index changes the
    // real SQL oracle when the original planner reads old data0 first.
    let older = if empty {
        body(Vec::new(), Vec::new())
    } else {
        body(
            vec!["data/part-0.parquet", "data/part-1.parquet"],
            vec![1, 2],
        )
    };
    let mut paths = vec![
        "data/part-0.parquet",
        "data/part-1.parquet",
        "data/part-0.parquet",
        "data/part-1.parquet",
    ];
    let mut positions = vec![0, 0, 256, 256];
    for n in 0..256 {
        paths.push(if n % 2 == 0 {
            "data/part-0.parquet"
        } else {
            "data/part-1.parquet"
        });
        positions.push(3); // duplicates and alternating runs across batch256
    }
    let newer = if empty {
        body(Vec::new(), Vec::new())
    } else {
        body(paths, positions)
    };
    prisena_plugin_iceberg::capture_probe::add_position_delete_row_fixture(
        &fixture.root,
        &data_bytes,
        rows as u64,
        [
            (&older, if empty { 0 } else { 2 }),
            (&newer, if empty { 0 } else { 260 }),
        ],
    )
    .unwrap();
    fixture.members.extend(
        [
            "metadata/positions-manifest.avro",
            "delete/positions-0.parquet",
            "delete/positions-1.parquet",
        ]
        .into_iter()
        .map(|path| {
            let metadata = std::fs::metadata(fixture.root.join(path)).unwrap();
            (metadata.dev(), metadata.ino())
        }),
    );
    fixture
}

#[cfg(feature = "query")]
#[path = "ordinary_generated.rs"]
pub(crate) mod ordinary_generated;

#[test]
#[ignore = "exports the existing two257-row ordinary writer to explicit create-new TMP root"]
fn export_ordinary_iceberg_rows_for_native_acceptance() {
    let source = ordinary_body(257);
    export_fixture(
        &source.root,
        "PRISENA_ICEBERG_ROWS_EXPORT_ROOT",
        "iceberg",
        &[
            "metadata/selected.json",
            "metadata/list.avro",
            "metadata/manifest.avro",
            "data/part-0.parquet",
            "data/part-1.parquet",
        ],
        json!({"selectedMetadata":"metadata/selected.json","snapshotId":99,"expectedRows":514,"expectedSumId":65792,"expectedCountRegion":384,"schema":["id","region"]}),
    ).unwrap();
}
