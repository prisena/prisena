//! Included beneath the native importer's one existing System observer.
//! Objects are built before observation. This is quote/original-P evidence,
//! not Complete provenance, native admission or a whole planner cohort proof.
use super::*;
use crate::row_runtime::planning_quote::{Required, quote_borrowed};
use iceberg::spec::{
    DataContentType, DataFileBuilder, DataFileFormat, Manifest, ManifestContentType, ManifestEntry,
    ManifestMetadata, ManifestStatus, PartitionSpec, TableMetadata,
};
use prisena_plugin_sdk::query_funding::QueryPlanningOwner;

fn source_table() -> TableMetadata {
    let table: TableMetadata = serde_json::from_str(
        r#"{
      "format-version":2,"table-uuid":"12345678-1234-1234-1234-123456789abc",
      "location":"file:///quoted/table","last-sequence-number":2,"last-updated-ms":1,
      "last-column-id":2,"current-schema-id":0,
      "schemas":[{"type":"struct","schema-id":0,"identifier-field-ids":[],"fields":[
        {"id":1,"name":"id","required":true,"type":"long"},
        {"id":2,"name":"region","required":false,"type":"string"}]}],
      "partition-specs":[{"spec-id":0,"fields":[]}],"default-spec-id":0,
      "last-partition-id":999,"properties":{},"current-snapshot-id":1,
      "snapshots":[{"snapshot-id":1,"sequence-number":2,"timestamp-ms":1,
        "manifest-list":"metadata/list.avro","schema-id":0,"summary":{"operation":"append"}}],
      "snapshot-log":[],"metadata-log":[],"sort-orders":[{"order-id":0,"fields":[]}],
      "default-sort-order-id":0
    }"#,
    )
    .unwrap();
    let root = table.current_schema().as_struct();
    for field in root.fields() {
        assert!(root.field_by_id(field.id).is_some());
        assert!(root.field_by_name(&field.name).is_some());
    }
    table
}
fn record(content: DataContentType, path: &str) -> ManifestEntry {
    let data = DataFileBuilder::default()
        .content(content)
        .file_path(path.to_string())
        .file_format(DataFileFormat::Parquet)
        .record_count(1)
        .file_size_in_bytes(100)
        .equality_ids((content == DataContentType::EqualityDeletes).then_some(vec![1]))
        .build()
        .unwrap();
    ManifestEntry {
        status: ManifestStatus::Added,
        snapshot_id: Some(1),
        sequence_number: Some(2),
        file_sequence_number: Some(2),
        data_file: data,
    }
}
fn input(with_deletes: bool) -> (TableMetadata, iceberg::spec::ManifestList, Vec<Manifest>) {
    let table = source_table();
    let fixture = fixtures::list_fixture(FormatVersion::V2, true, Codec::Null);
    let mut records = Vec::new();
    for content in 0..if with_deletes { 2 } else { 1 } {
        let mut value = fixture.values[0].clone();
        let apache_avro::types::Value::Record(fields) = &mut value else {
            panic!("fixture record");
        };
        for (name, value) in fields {
            match name.as_str() {
                "content" => *value = apache_avro::types::Value::Int(content),
                "partition_spec_id" => *value = apache_avro::types::Value::Int(0),
                "manifest_path" => {
                    *value = apache_avro::types::Value::String(format!("metadata/{content}.avro"))
                }
                _ => (),
            }
        }
        records.push(value);
    }
    let mut writer = apache_avro::Writer::new(&fixture.writer, Vec::new()).unwrap();
    for record in records {
        writer.append_value(record).unwrap();
    }
    let list = iceberg::spec::ManifestList::parse_with_version(
        &writer.into_inner().unwrap(),
        FormatVersion::V2,
    )
    .unwrap();
    let manifests = list
        .entries()
        .iter()
        .map(|parent| {
            let entries = if parent.content == ManifestContentType::Data {
                vec![
                    record(DataContentType::Data, "data/a.parquet"),
                    record(DataContentType::Data, "data/b.parquet"),
                ]
            } else {
                vec![
                    record(DataContentType::PositionDeletes, "data/pos.parquet"),
                    record(DataContentType::EqualityDeletes, "data/eq.parquet"),
                ]
            };
            Manifest::new(
                ManifestMetadata {
                    schema: table.current_schema().clone(),
                    schema_id: 0,
                    partition_spec: PartitionSpec::unpartition_spec(),
                    format_version: FormatVersion::V2,
                    content: parent.content,
                },
                entries,
            )
        })
        .collect();
    (table, list, manifests)
}

#[test]
fn actual_borrowed_quote_allocates_nothing_and_prices_delete_multiplicity() {
    let (table, list, manifests) = input(true);
    let projection = vec!["id".to_string(), "region".to_string()];
    let (q, sample) = observed(|| {
        quote_borrowed(
            &table,
            1,
            &list,
            manifests.iter().enumerate(),
            Some(&projection),
            false,
        )
    });
    let q = q.unwrap();
    assert_eq!(sample.count, 0);
    assert_eq!(sample.requested, 0);
    assert_eq!(q.data_entries(), 2);
    assert_eq!(q.delete_entries(), 2);
    assert_eq!(q.manifest_occurrences(), 2);
    assert_eq!(q.check_calls_upper(), 10); // initial+list, 2 per parent, 4 entries
    assert!(q.delete_index() > 0 && q.file_tasks() > 0 && q.first_error() > 0);
    let (plain_table, plain_list, plain) = input(false);
    let plain_q = quote_borrowed(
        &plain_table,
        1,
        &plain_list,
        plain.iter().enumerate(),
        Some(&projection),
        false,
    )
    .unwrap();
    assert!(q.file_tasks() > plain_q.file_tasks());
    assert!(q.delete_index() > plain_q.delete_index());
}

#[test]
fn exact_original_p_admits_q_and_q_minus_one_refuses_before_any_constructor() {
    let (table, list, manifests) = input(true);
    let q = quote_borrowed(&table, 1, &list, manifests.iter().enumerate(), None, false).unwrap();
    let task = datafusion::execution::TaskContext::default();
    let controls = QueryPlanningOwner::control_bytes().unwrap();
    let short = QueryPlanningOwner::admit(&task, controls + q.total() - 1).unwrap();
    let (refused, sample) = observed(|| q.reserve(&short));
    assert!(refused.is_err());
    assert_eq!(sample.count, 0);
    assert_eq!(sample.requested, 0);
    // No source/scan/future/error constructor is called on this refusal route.
    let exact = QueryPlanningOwner::admit(&task, controls + q.total()).unwrap();
    let (lease, sample) = observed(|| q.reserve(&exact));
    let lease = lease.unwrap();
    assert_eq!(sample.count, 0);
    assert_eq!(sample.requested, 0);
    assert!(
        exact.reserve(1).is_err(),
        "same real P subdivision remains charged"
    );
    drop(lease);
    assert!(
        q.reserve(&exact).is_ok(),
        "last lease releases its original debit"
    );
}

#[test]
fn unsupported_predicate_projection_and_occurrence_shape_refuse_without_allocating() {
    let (table, list, manifests) = input(true);
    let bad_projection = vec!["_partition".to_string()];
    let ((), sample) = observed(|| {
        assert_eq!(
            quote_borrowed(&table, 1, &list, manifests.iter().enumerate(), None, true),
            Err(Required::Predicate)
        );
        assert_eq!(
            quote_borrowed(
                &table,
                1,
                &list,
                manifests.iter().enumerate(),
                Some(&bad_projection),
                false
            ),
            Err(Required::Projection)
        );
        assert_eq!(
            quote_borrowed(
                &table,
                1,
                &list,
                manifests.iter().enumerate().skip(1),
                None,
                false
            ),
            Err(Required::Occurrences)
        );
    });
    assert_eq!(sample.count, 0);
    assert_eq!(sample.requested, 0);
}

#[test]
fn canonical_no_current_planner_quotes_only_real_empty_branch_and_one_live_check() {
    use crate::row_runtime::planning_quote::quote_empty_borrowed;
    let active = source_table();
    let (refused, sample) = observed(|| quote_empty_borrowed(&active, None, false));
    assert_eq!(refused, Err(Required::Snapshot));
    assert_eq!((sample.count, sample.requested), (0, 0));
    let mut json = serde_json::to_value(active).unwrap();
    json["current-snapshot-id"] = serde_json::Value::Null;
    json["refs"] = serde_json::json!({});
    json["snapshot-log"] = serde_json::json!([]);
    let source: TableMetadata = serde_json::from_value(json).unwrap();
    let fields = source.current_schema().as_struct();
    for field in fields.fields() {
        let _ = fields.field_by_id(field.id);
        let _ = fields.field_by_name(&field.name);
    }
    let projection = vec!["region".to_owned()];
    for names in [None, Some(&[][..]), Some(projection.as_slice())] {
        let (q, sample) = observed(|| quote_empty_borrowed(&source, names, false));
        let q = q.unwrap();
        assert_eq!((sample.count, sample.requested), (0, 0));
        assert_eq!(
            (
                q.data_entries(),
                q.delete_entries(),
                q.manifest_occurrences(),
                q.file_tasks(),
                q.delete_index(),
                q.manifest_context_copies()
            ),
            (0, 0, 0, 0, 0, 0)
        );
        assert_eq!(q.check_calls_upper(), 1);
        let task = datafusion::execution::TaskContext::default();
        let controls = QueryPlanningOwner::control_bytes().unwrap();
        let p = QueryPlanningOwner::admit(&task, controls + q.total() - 1).unwrap();
        let (denied, sample) = observed(|| q.reserve(&p));
        assert!(denied.is_err());
        assert_eq!((sample.count, sample.requested), (0, 0));
    }
    assert_eq!(
        quote_empty_borrowed(&source, None, true),
        Err(Required::Predicate)
    );
}

#[test]
fn actual_scoped_partition_index_quote_prices_both_maps_each_duplicate_key_clone_and_original_p_one_less()
 {
    use iceberg::spec::{Literal, Struct};
    let (plain, list, _) = input(true);
    let mut previous = 0;
    for value in ["a".to_owned(), "分区".repeat(256)] {
        let mut source = serde_json::to_value(&plain).unwrap();
        source["partition-specs"] = serde_json::json!([{"spec-id":0,"fields":[{"source-id":2,"field-id":1000,"name":"part_region","transform":"identity"}]}]);
        source["last-partition-id"] = 1000.into();
        let table: TableMetadata = serde_json::from_value(source).unwrap();
        let fields = table.current_schema().as_struct();
        for field in fields.fields() {
            let _ = fields.field_by_id(field.id);
            let _ = fields.field_by_name(&field.name);
        }
        let entry = |kind, path: &str, part: &str| ManifestEntry {
            status: ManifestStatus::Added,
            snapshot_id: Some(1),
            sequence_number: Some(2),
            file_sequence_number: Some(2),
            data_file: DataFileBuilder::default()
                .content(kind)
                .file_path(path.to_owned())
                .file_format(DataFileFormat::Parquet)
                .partition(Struct::from_iter([Some(Literal::string(part))]))
                .record_count(1)
                .file_size_in_bytes(100)
                .equality_ids((kind == DataContentType::EqualityDeletes).then_some(vec![1]))
                .build()
                .unwrap(),
        };
        let manifests = list
            .entries()
            .iter()
            .map(|parent| {
                let records = if parent.content == ManifestContentType::Data {
                    vec![
                        entry(DataContentType::Data, "data/a.parquet", &value),
                        entry(DataContentType::Data, "data/b.parquet", "b"),
                    ]
                } else {
                    vec![
                        entry(DataContentType::PositionDeletes, "delete/p.parquet", &value),
                        entry(
                            DataContentType::EqualityDeletes,
                            "delete/e0.parquet",
                            &value,
                        ),
                        entry(
                            DataContentType::EqualityDeletes,
                            "delete/e1.parquet",
                            &value,
                        ),
                        entry(DataContentType::EqualityDeletes, "delete/e2.parquet", "b"),
                    ]
                };
                Manifest::new(
                    ManifestMetadata {
                        schema: table.current_schema().clone(),
                        schema_id: 0,
                        partition_spec: table.default_partition_spec().as_ref().clone(),
                        format_version: FormatVersion::V2,
                        content: parent.content,
                    },
                    records,
                )
            })
            .collect::<Vec<_>>();
        let (quote, sample) = observed(|| {
            quote_borrowed(&table, 1, &list, manifests.iter().enumerate(), None, false)
        });
        let quote = quote.unwrap();
        assert_eq!((sample.count, sample.requested), (0, 0));
        assert_eq!(quote.delete_entries(), 4);
        assert!(quote.delete_index() > previous);
        previous = quote.delete_index();
        let task = datafusion::execution::TaskContext::default();
        let controls = QueryPlanningOwner::control_bytes().unwrap();
        for short in [true, false] {
            let original =
                QueryPlanningOwner::admit(&task, controls + quote.total() - usize::from(short))
                    .unwrap();
            let (payment, sample) = observed(|| quote.reserve(&original));
            assert_eq!((sample.count, sample.requested), (0, 0));
            if short {
                assert!(payment.is_err())
            } else {
                let fee = payment.unwrap();
                assert!(original.reserve(1).is_err());
                drop(fee);
                assert!(quote.reserve(&original).is_ok());
            }
        }
    }
}
