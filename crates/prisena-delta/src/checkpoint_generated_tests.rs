//! Reproducible in-memory writer fixtures. The stock reader is used only for
//! the exact inventoried immutable P1 classic source, never generated negatives.
use super::*;
use arrow_array::builder::{ListBuilder, StringBuilder};
use arrow_array::{
    Array, ArrayRef, Int32Array, Int64Array, RecordBatch, StringArray, StructArray, new_null_array,
};
use arrow_schema::{DataType, Field, FieldRef, Fields, Schema, SchemaRef};
use parquet::arrow::{ArrowWriter, arrow_reader::ParquetRecordBatchReaderBuilder};
use parquet::basic::{Compression, Encoding};
use parquet::file::properties::{WriterProperties, WriterVersion};

const CLASSIC: &str = "_delta_log/00000000000000000010.checkpoint.parquet";
const UUID: &str =
    "_delta_log/00000000000000000010.checkpoint.11111111-1111-4111-8111-111111111111.parquet";
fn trusted_batch() -> RecordBatch {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../spikes/delta-plugin-reintroduction/fixtures/simple_table_with_checkpoint")
        .join(CLASSIC);
    let mut reader = ParquetRecordBatchReaderBuilder::try_new(std::fs::File::open(path).unwrap())
        .unwrap()
        .with_batch_size(13)
        .build()
        .unwrap();
    let batch = reader.next().unwrap().unwrap();
    assert_eq!(batch.num_rows(), 13);
    assert!(reader.next().is_none());
    batch
}
/// Generated V2 state declares the real required protocol feature in both
/// lists; only the non-file protocol state changes from the trusted classic.
fn v2_state(batch: &RecordBatch) -> RecordBatch {
    let original = batch
        .column_by_name("protocol")
        .unwrap()
        .as_any()
        .downcast_ref::<StructArray>()
        .unwrap();
    let mut features = ListBuilder::new(StringBuilder::new()).with_field(Field::new(
        "element",
        DataType::Utf8,
        true,
    ));
    for row in 0..batch.num_rows() {
        if original.is_valid(row) {
            features.values().append_value("v2Checkpoint");
            features.append(true);
        } else {
            features.append(false);
        }
    }
    let features = Arc::new(features.finish()) as ArrayRef;
    let fields = Fields::from(vec![
        Field::new("minReaderVersion", DataType::Int32, true),
        Field::new("minWriterVersion", DataType::Int32, true),
        Field::new("readerFeatures", features.data_type().clone(), true),
        Field::new("writerFeatures", features.data_type().clone(), true),
    ]);
    let reader = Int32Array::from(
        (0..batch.num_rows())
            .map(|r| original.is_valid(r).then_some(3))
            .collect::<Vec<_>>(),
    );
    let writer = Int32Array::from(
        (0..batch.num_rows())
            .map(|r| original.is_valid(r).then_some(7))
            .collect::<Vec<_>>(),
    );
    let protocol = Arc::new(StructArray::new(
        fields.clone(),
        vec![
            Arc::new(reader),
            Arc::new(writer),
            Arc::clone(&features),
            features,
        ],
        original.nulls().cloned(),
    )) as ArrayRef;
    let schema = Arc::new(Schema::new(
        batch
            .schema()
            .fields()
            .iter()
            .map(|f| {
                if f.name() == "protocol" {
                    Arc::new(Field::new(
                        "protocol",
                        DataType::Struct(fields.clone()),
                        true,
                    ))
                } else {
                    Arc::clone(f)
                }
            })
            .collect::<Vec<_>>(),
    ));
    let columns = batch
        .schema()
        .fields()
        .iter()
        .enumerate()
        .map(|(i, f)| {
            if f.name() == "protocol" {
                Arc::clone(&protocol)
            } else {
                Arc::clone(batch.column(i))
            }
        })
        .collect::<Vec<_>>();
    RecordBatch::try_new(schema, columns).unwrap()
}
fn write_batches(batches: &[RecordBatch]) -> Arc<[u8]> {
    assert!(!batches.is_empty());
    let schema = batches[0].schema();
    let mut bytes = Vec::new();
    let properties = WriterProperties::builder()
        .set_writer_version(WriterVersion::PARQUET_1_0)
        .set_compression(Compression::SNAPPY)
        .set_dictionary_enabled(true)
        .set_encoding(Encoding::PLAIN)
        .build();
    {
        let mut writer =
            ArrowWriter::try_new(&mut bytes, schema.clone(), Some(properties)).unwrap();
        for batch in batches {
            assert_eq!(batch.schema(), schema);
            writer.write(batch).unwrap();
        }
        writer.close().unwrap();
    }
    Arc::from(bytes)
}
fn rows(batch: &RecordBatch, kind: &str) -> Vec<usize> {
    let column = batch.column_by_name(kind).unwrap();
    (0..batch.num_rows())
        .filter(|&i| column.is_valid(i))
        .collect()
}
fn expected_paths(batch: &RecordBatch) -> BTreeSet<String> {
    let add = batch
        .column_by_name("add")
        .unwrap()
        .as_any()
        .downcast_ref::<StructArray>()
        .unwrap();
    let paths = add
        .column_by_name("path")
        .unwrap()
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap();
    rows(batch, "add")
        .into_iter()
        .map(|i| paths.value(i).to_owned())
        .collect()
}
fn only(path: &str, bytes: Arc<[u8]>) -> Memory {
    Memory {
        files: BTreeMap::from([(path.into(), bytes)]),
        ..Memory::default()
    }
}
fn assert_state(inspection: &DeltaInspection, expected: &BTreeSet<String>) {
    assert_eq!(inspection.version, 10);
    assert_eq!(inspection.active_files.len(), 11);
    assert_eq!(
        inspection
            .active_files
            .iter()
            .map(|f| f.identity.path.clone())
            .collect::<BTreeSet<_>>(),
        *expected
    );
    assert!(inspection.history.is_empty());
    assert!(inspection.captured_logs.is_empty());
    assert!(inspection.recipe.tail.is_none());
    assert!(
        inspection
            .active_files
            .iter()
            .all(|f| f.added_version.is_none())
    );
    assert!(
        inspection
            .active_files
            .iter()
            .all(|f| matches!(f.origin, DeltaActionOrigin::Checkpoint { version: 10, .. }))
    );
}
fn checkpoint_metadata(version: i64) -> (FieldRef, ArrayRef) {
    let fields = Fields::from(vec![Field::new("version", DataType::Int64, false)]);
    let value = Arc::new(StructArray::new(
        fields.clone(),
        vec![Arc::new(Int64Array::from(vec![version]))],
        None,
    )) as ArrayRef;
    (
        Arc::new(Field::new(
            "checkpointMetadata",
            DataType::Struct(fields),
            true,
        )),
        value,
    )
}
fn sidecar_declaration(path: &str, size: usize) -> (FieldRef, ArrayRef) {
    let fields = Fields::from(vec![
        Field::new("path", DataType::Utf8, false),
        Field::new("sizeInBytes", DataType::Int64, false),
        Field::new("modificationTime", DataType::Int64, true),
    ]);
    let value = Arc::new(StructArray::new(
        fields.clone(),
        vec![
            Arc::new(StringArray::from(vec![path])),
            Arc::new(Int64Array::from(vec![size as i64])),
            Arc::new(Int64Array::from(vec![Some(1234)])),
        ],
        None,
    )) as ArrayRef;
    (
        Arc::new(Field::new("sidecar", DataType::Struct(fields), true)),
        value,
    )
}
fn extended_schema(batch: &RecordBatch, extra: &[FieldRef]) -> SchemaRef {
    let mut fields = batch.schema().fields().iter().cloned().collect::<Vec<_>>();
    for field in extra {
        assert!(fields.iter().all(|f| f.name() != field.name()));
        fields.push(Arc::clone(field));
    }
    Arc::new(Schema::new(fields))
}
fn synthetic(schema: &SchemaRef, values: &[(&str, ArrayRef)]) -> RecordBatch {
    let arrays = schema
        .fields()
        .iter()
        .map(|field| {
            values
                .iter()
                .find(|(name, _)| *name == field.name().as_str())
                .map(|(_, a)| Arc::clone(a))
                .unwrap_or_else(|| new_null_array(field.data_type(), 1))
        })
        .collect::<Vec<_>>();
    RecordBatch::try_new(schema.clone(), arrays).unwrap()
}
fn lift(batch: &RecordBatch, schema: &SchemaRef) -> RecordBatch {
    let arrays = schema
        .fields()
        .iter()
        .map(|field| {
            batch
                .column_by_name(field.name())
                .cloned()
                .unwrap_or_else(|| new_null_array(field.data_type(), batch.num_rows()))
        })
        .collect::<Vec<_>>();
    RecordBatch::try_new(schema.clone(), arrays).unwrap()
}
fn inline_v2(state: &RecordBatch, version: i64) -> Arc<[u8]> {
    let (field, metadata) = checkpoint_metadata(version);
    let schema = extended_schema(state, &[field]);
    write_batches(&[
        synthetic(&schema, &[("checkpointMetadata", metadata)]),
        lift(state, &schema),
    ])
}
fn add_only(state: &RecordBatch, selected: &[usize]) -> Arc<[u8]> {
    let original_schema = state.schema();
    let field = original_schema
        .fields()
        .iter()
        .find(|f| f.name() == "add")
        .unwrap()
        .clone();
    let schema = Arc::new(Schema::new(vec![field]));
    let batches = selected
        .iter()
        .map(|&row| {
            RecordBatch::try_new(
                schema.clone(),
                vec![state.column_by_name("add").unwrap().slice(row, 1)],
            )
            .unwrap()
        })
        .collect::<Vec<_>>();
    write_batches(&batches)
}
fn one_action(state: &RecordBatch, kind: &str) -> Arc<[u8]> {
    let field = state
        .schema()
        .fields()
        .iter()
        .find(|f| f.name() == kind)
        .unwrap()
        .clone();
    let schema = Arc::new(Schema::new(vec![field]));
    let row = rows(state, kind)[0];
    write_batches(&[RecordBatch::try_new(
        schema,
        vec![state.column_by_name(kind).unwrap().slice(row, 1)],
    )
    .unwrap()])
}
fn manifest(
    state: &RecordBatch,
    version: i64,
    sidecars: &[(&str, Arc<[u8]>)],
    include_metadata: bool,
) -> Arc<[u8]> {
    let (meta_field, metadata) = checkpoint_metadata(version);
    let (sidecar_field, _) = sidecar_declaration("unused.parquet", 0);
    let mut extra = vec![sidecar_field];
    if include_metadata {
        extra.push(meta_field);
    }
    let schema = extended_schema(state, &extra);
    let mut batches = Vec::new();
    if include_metadata {
        batches.push(synthetic(&schema, &[("checkpointMetadata", metadata)]));
    }
    for (path, bytes) in sidecars {
        let (_, value) = sidecar_declaration(path, bytes.len());
        batches.push(synthetic(&schema, &[("sidecar", value)]));
    }
    for kind in ["protocol", "metaData"] {
        let indices = rows(state, kind);
        assert_eq!(indices.len(), 1);
        batches.push(lift(&state.slice(indices[0], 1), &schema));
    }
    write_batches(&batches)
}
fn sidecar_memory(state: &RecordBatch, sidecars: &[(&str, Arc<[u8]>)]) -> Memory {
    let root = manifest(state, 10, sidecars, true);
    let mut memory = only(UUID, root);
    for (name, bytes) in sidecars {
        memory
            .files
            .insert(format!("_delta_log/_sidecars/{name}"), Arc::clone(bytes));
    }
    memory
}

#[test]
fn generated_two_part_v1_reconstructs_the_real_thirteen_row_state() {
    let state = trusted_batch();
    let expected = expected_paths(&state);
    assert_eq!(expected.len(), 11);
    let first = write_batches(&[state.slice(0, 6)]);
    let second = write_batches(&[state.slice(6, 7)]);
    let a = "_delta_log/00000000000000000010.checkpoint.0000000001.0000000002.parquet";
    let b = "_delta_log/00000000000000000010.checkpoint.0000000002.0000000002.parquet";
    let mut memory = only(a, first);
    memory.files.insert(b.into(), second);
    let inspection = inspect_cp(&mut memory);
    assert_state(&inspection, &expected);
    let base = inspection.recipe.base.as_ref().unwrap();
    assert_eq!(
        base.instance,
        DeltaCheckpointInstance::Multipart { parts: 2 }
    );
    assert_eq!(base.format, DeltaCheckpointFormat::V1);
    assert_eq!(
        base.members
            .iter()
            .map(|m| m.physical_stats.as_ref().unwrap().rows)
            .sum::<usize>(),
        13
    );
    assert_eq!(
        base.members.iter().map(|m| m.part).collect::<Vec<_>>(),
        [Some(1), Some(2)]
    );
    assert_eq!(memory.reads, [a, b]);
    memory.files.remove(b);
    memory.reads.clear();
    assert!(inspect_with_checkpoint_replay(&mut memory, &DeltaOpenBudget::default()).is_err());
    assert!(memory.reads.is_empty());
}
#[test]
fn generated_uuid_and_classic_parquet_v2_are_classified_from_actual_metadata_rows() {
    let state = v2_state(&trusted_batch());
    let expected = expected_paths(&state);
    for path in [UUID, CLASSIC] {
        let mut memory = only(path, inline_v2(&state, 10));
        let inspection = inspect_cp(&mut memory);
        assert_state(&inspection, &expected);
        let base = inspection.recipe.base.as_ref().unwrap();
        assert_eq!(base.format, DeltaCheckpointFormat::V2Parquet);
        assert_eq!(base.checkpoint_metadata.as_ref().unwrap().version, 10);
        assert_eq!(base.members[0].physical_stats.as_ref().unwrap().rows, 14);
        assert!(base.sidecars.is_empty());
        assert_eq!(
            matches!(base.instance, DeltaCheckpointInstance::Uuid { .. }),
            path == UUID
        );
    }
}
#[test]
fn generated_v2_parquet_manifest_resolves_exact_add_only_sidecar_closure() {
    let state = v2_state(&trusted_batch());
    let expected = expected_paths(&state);
    let sidecar = add_only(&state, &rows(&state, "add"));
    let mut memory = sidecar_memory(&state, &[("actions.parquet", sidecar)]);
    let inspection = inspect_cp(&mut memory);
    assert_state(&inspection, &expected);
    let base = inspection.recipe.base.as_ref().unwrap();
    assert_eq!(base.format, DeltaCheckpointFormat::V2Parquet);
    assert_eq!(base.members[0].physical_stats.as_ref().unwrap().rows, 4);
    assert_eq!(base.sidecars[0].physical_stats.as_ref().unwrap().rows, 11);
    assert_eq!(base.sidecar_declarations[0].raw_path, "actions.parquet");
    assert_eq!(base.sidecar_declarations[0].modification_time, Some(1234));
    assert!(
        inspection
            .active_files
            .iter()
            .all(|f| matches!(f.origin, DeltaActionOrigin::Checkpoint { member: 1, .. }))
    );
    assert_eq!(memory.reads, [UUID, "_delta_log/_sidecars/actions.parquet"]);
}
#[test]
fn parquet_v2_missing_or_wrong_checkpoint_metadata_refuses_without_json_fallback() {
    let state = v2_state(&trusted_batch());
    for bytes in [
        write_batches(std::slice::from_ref(&state)),
        inline_v2(&state, 9),
    ] {
        let mut memory = only(UUID, bytes);
        assert!(inspect_with_checkpoint_replay(&mut memory, &DeltaOpenBudget::default()).is_err());
        assert_eq!(memory.reads, [UUID]);
    }
}
#[test]
fn actual_parquet_sidecars_cannot_supply_protocol_or_recurse() {
    let state = v2_state(&trusted_batch());
    let protocol = one_action(&state, "protocol");
    let (field, value) = sidecar_declaration("never-open.parquet", 1);
    let schema = Arc::new(Schema::new(vec![field]));
    let recursive = write_batches(&[synthetic(&schema, &[("sidecar", value)])]);
    for bytes in [protocol, recursive] {
        let mut memory = sidecar_memory(&state, &[("bad.parquet", bytes)]);
        assert!(matches!(
            inspect_with_checkpoint_replay(&mut memory, &DeltaOpenBudget::default()),
            Err(DeltaError::Invalid {
                subject: "sidecar",
                ..
            })
        ));
        assert_eq!(memory.reads, [UUID, "_delta_log/_sidecars/bad.parquet"]);
    }
}
#[test]
fn actual_parquet_sidecars_cannot_repeat_one_logical_file_identity() {
    let state = v2_state(&trusted_batch());
    let first = rows(&state, "add")[0];
    let bytes = add_only(&state, &[first]);
    let mut memory = sidecar_memory(
        &state,
        &[("a.parquet", Arc::clone(&bytes)), ("b.parquet", bytes)],
    );
    assert!(matches!(
        inspect_with_checkpoint_replay(&mut memory, &DeltaOpenBudget::default()),
        Err(DeltaError::Invalid {
            subject: "checkpoint",
            ..
        })
    ));
    assert_eq!(
        memory.reads,
        [
            UUID,
            "_delta_log/_sidecars/a.parquet",
            "_delta_log/_sidecars/b.parquet"
        ]
    );
}

#[test]
fn generated_multipart_v1_cannot_claim_the_v2_checkpoint_feature() {
    let state = v2_state(&trusted_batch());
    let first = "_delta_log/00000000000000000010.checkpoint.0000000001.0000000002.parquet";
    let second = "_delta_log/00000000000000000010.checkpoint.0000000002.0000000002.parquet";
    let mut memory = only(first, write_batches(&[state.slice(0, 6)]));
    memory
        .files
        .insert(second.into(), write_batches(&[state.slice(6, 7)]));
    assert!(inspect_with_checkpoint_replay(&mut memory, &DeltaOpenBudget::default()).is_err());
    assert_eq!(memory.reads, [first, second]);
}

/// Change a semantic field while preserving its actual physical type and every
/// parent validity bitmap. Nullable leaves are legal Parquet, not malformed
/// footer/Page fixtures; the checked reader must reach the semantic refusal.
fn replace_nested(batch: &RecordBatch, path: &[&str], replacement: ArrayRef) -> RecordBatch {
    fn structure(array: &StructArray, path: &[&str], value: ArrayRef) -> StructArray {
        let index = array
            .fields()
            .iter()
            .position(|f| f.name() == path[0])
            .unwrap();
        let mut columns = array.columns().to_vec();
        columns[index] = if path.len() == 1 {
            value
        } else {
            Arc::new(structure(
                columns[index]
                    .as_any()
                    .downcast_ref::<StructArray>()
                    .unwrap(),
                &path[1..],
                value,
            ))
        };
        let mut fields = array.fields().iter().cloned().collect::<Vec<_>>();
        fields[index] = Arc::new(Field::new(
            path[0],
            columns[index].data_type().clone(),
            true,
        ));
        StructArray::new(fields.into(), columns, array.nulls().cloned())
    }
    assert!(path.len() >= 2);
    assert_eq!(replacement.len(), batch.num_rows());
    let index = batch.schema().index_of(path[0]).unwrap();
    let mut columns = batch.columns().to_vec();
    columns[index] = Arc::new(structure(
        columns[index]
            .as_any()
            .downcast_ref::<StructArray>()
            .unwrap(),
        &path[1..],
        replacement,
    ));
    let mut fields = batch.schema().fields().iter().cloned().collect::<Vec<_>>();
    fields[index] = Arc::new(Field::new(
        path[0],
        columns[index].data_type().clone(),
        true,
    ));
    RecordBatch::try_new(Arc::new(Schema::new(fields)), columns).unwrap()
}
fn null_nested(batch: &RecordBatch, path: &[&str]) -> RecordBatch {
    let mut array = batch.column_by_name(path[0]).unwrap();
    for name in &path[1..] {
        array = array
            .as_any()
            .downcast_ref::<StructArray>()
            .unwrap()
            .column_by_name(name)
            .unwrap();
    }
    replace_nested(
        batch,
        path,
        new_null_array(array.data_type(), batch.num_rows()),
    )
}
/// The trusted checkpoint has no txn/remove actions. Rebuild that inactive
/// column's schema explicitly, then append a single genuine action row.
fn appended_action(state: &RecordBatch, kind: &str, value: ArrayRef) -> Vec<RecordBatch> {
    if state.column_by_name(kind).is_some() {
        assert!(rows(state, kind).is_empty());
    }
    let mut fields = state
        .schema()
        .fields()
        .iter()
        .filter(|f| f.name() != kind)
        .cloned()
        .collect::<Vec<_>>();
    fields.push(Arc::new(Field::new(kind, value.data_type().clone(), true)));
    let schema = Arc::new(Schema::new(fields));
    let columns = schema
        .fields()
        .iter()
        .map(|f| {
            if f.name() == kind {
                new_null_array(f.data_type(), state.num_rows())
            } else {
                state.column_by_name(f.name()).unwrap().clone()
            }
        })
        .collect::<Vec<_>>();
    vec![
        RecordBatch::try_new(schema.clone(), columns).unwrap(),
        synthetic(&schema, &[(kind, value)]),
    ]
}
#[test]
fn generated_parquet_signed_transaction_version_survives_checkpoint_and_ordered_tail() {
    let state = trusted_batch();
    let fields = Fields::from(vec![
        Field::new("appId", DataType::Utf8, false),
        Field::new("version", DataType::Int64, false),
    ]);
    let txn = Arc::new(StructArray::new(
        fields,
        vec![
            Arc::new(StringArray::from(vec!["signed-app"])),
            Arc::new(Int64Array::from(vec![-1])),
        ],
        None,
    )) as ArrayRef;
    let mut memory = only(CLASSIC, write_batches(&appended_action(&state, "txn", txn)));
    let base = inspect_cp(&mut memory);
    assert_eq!(base.transactions.len(), 1);
    assert_eq!(base.transactions[0].version, -1);
    assert_eq!(
        base.transactions[0].origin,
        DeltaActionOrigin::Checkpoint {
            version: 10,
            member: 0,
            row: 13
        }
    );
    let tail = "_delta_log/00000000000000000011.json";
    memory.files.insert(
        tail.into(),
        Arc::from(&br#"{"txn":{"appId":"signed-app","version":-2}}"#[..]),
    );
    let inspection = inspect_cp(&mut memory);
    assert_eq!(inspection.version, 11);
    assert_eq!(inspection.transactions.len(), 1);
    assert_eq!(inspection.transactions[0].version, -2);
    assert_eq!(
        inspection.transactions[0].origin,
        DeltaActionOrigin::Json {
            version: 11,
            line: 1
        }
    );
    assert_eq!(inspection.history.len(), 1);
    assert_eq!(inspection.history[0].counts.txn, 1);
}
#[test]
fn generated_parquet_null_required_action_fields_refuse_without_empty_or_scalar_defaults() {
    let state = trusted_batch();
    for path in [
        &["metaData", "partitionColumns"][..],
        &["metaData", "configuration"],
        &["metaData", "format", "options"],
        &["add", "partitionValues"],
        &["add", "modificationTime"],
    ] {
        let invalid = null_nested(&state, path);
        let mut memory = only(CLASSIC, write_batches(&[invalid]));
        let result = inspect_with_checkpoint_replay(&mut memory, &DeltaOpenBudget::default());
        assert!(
            matches!(
                result,
                Err(DeltaError::Invalid {
                    subject,
                    reason: "required value is absent"
                }) if subject == *path.last().unwrap()
            ),
            "{path:?}: {result:?}"
        );
        assert_eq!(memory.reads, [CLASSIC]);
    }
    let fields = Fields::from(vec![
        Field::new("path", DataType::Utf8, false),
        Field::new("dataChange", DataType::Boolean, true),
    ]);
    let remove = Arc::new(StructArray::new(
        fields,
        vec![
            Arc::new(StringArray::from(vec!["not-active.parquet"])),
            new_null_array(&DataType::Boolean, 1),
        ],
        None,
    )) as ArrayRef;
    let mut memory = only(
        CLASSIC,
        write_batches(&appended_action(&state, "remove", remove)),
    );
    assert!(matches!(
        inspect_with_checkpoint_replay(&mut memory, &DeltaOpenBudget::default()),
        Err(DeltaError::Invalid {
            subject: "dataChange",
            reason: "required value is absent"
        })
    ));
    assert_eq!(memory.reads, [CLASSIC]);
}
#[test]
fn generated_parquet_protocol_list_presence_is_not_normalized_to_empty() {
    let modern = v2_state(&trusted_batch());
    let protocol = modern
        .column_by_name("protocol")
        .unwrap()
        .as_any()
        .downcast_ref::<StructArray>()
        .unwrap();
    let versions = |version| {
        Arc::new(Int32Array::from(
            (0..modern.num_rows())
                .map(|i| protocol.is_valid(i).then_some(version))
                .collect::<Vec<_>>(),
        )) as ArrayRef
    };
    let legacy = replace_nested(
        &replace_nested(&modern, &["protocol", "minReaderVersion"], versions(1)),
        &["protocol", "minWriterVersion"],
        versions(2),
    );
    let mut empty = ListBuilder::new(StringBuilder::new()).with_field(Field::new(
        "element",
        DataType::Utf8,
        true,
    ));
    for i in 0..modern.num_rows() {
        empty.append(protocol.is_valid(i));
    }
    let empty = Arc::new(empty.finish()) as ArrayRef;
    for (selected, other) in [
        ("readerFeatures", "writerFeatures"),
        ("writerFeatures", "readerFeatures"),
    ] {
        let null_modern = null_nested(&modern, &["protocol", selected]);
        let present_legacy = replace_nested(
            &null_nested(&legacy, &["protocol", other]),
            &["protocol", selected],
            Arc::clone(&empty),
        );
        for invalid in [null_modern, present_legacy] {
            let mut memory = only(CLASSIC, write_batches(&[invalid]));
            let result = inspect_with_checkpoint_replay(&mut memory, &DeltaOpenBudget::default());
            assert!(
                matches!(
                    result,
                    Err(DeltaError::Invalid {
                        subject: "protocol",
                        ..
                    })
                ),
                "{selected}: {result:?}"
            );
            assert_eq!(memory.reads, [CLASSIC]);
        }
    }
}
