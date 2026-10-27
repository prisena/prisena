//! Original-W source request probes. Fixtures precede observation. Actual
//! private checked compiler/evaluator invocation is the separate ordinary Host
//! family, never inferred from these public constructor request probes.
use super::*;
use crate::row_runtime::equality_source::identity_constants as q;
use iceberg::arrow::CheckedParquetFile;
use iceberg::expr::{Bind, Predicate, Reference};
use iceberg::scan::{FileScanTask, FileScanTaskDeleteFile};
use iceberg::spec::{
    DataContentType, DataFileFormat, Datum, Literal, PartitionSpec, Struct, Transform,
};
fn fixture_task(value: &str) -> (FileScanTask, CheckedParquetFile) {
    let (old, file, _) = identity_fixture();
    let spec = Arc::new(
        PartitionSpec::builder(old.schema_ref())
            .add_partition_field("s", "part_s", Transform::Identity)
            .unwrap()
            .build()
            .unwrap(),
    );
    let partition = Struct::from_iter([Some(Literal::string(value))]);
    let delete = FileScanTaskDeleteFile::builder()
        .with_file_path("delete/key.parquet".into())
        .with_file_size_in_bytes(100)
        .with_file_type(DataContentType::EqualityDeletes)
        .with_file_format(DataFileFormat::Parquet)
        .with_partition_spec_id(0)
        .with_equality_ids(Some(vec![5]))
        .build()
        .unwrap();
    let task = FileScanTask::builder()
        .with_file_size_in_bytes(100)
        .with_start(0)
        .with_length(100)
        .with_data_file_path("not-a-partition-path".into())
        .with_data_file_format(DataFileFormat::Parquet)
        .with_schema(old.schema_ref())
        .with_project_field_ids(vec![1, 2, 3, 4, 5])
        .with_partition_spec(Some(spec))
        .with_partition(Some(partition))
        .with_deletes(vec![delete])
        .with_case_sensitive(true)
        .build()
        .unwrap();
    // A real matching flat descriptor/schema pair, no fake materialized batch.
    let arrow = Arc::new(Schema::new(file.arrow_schema.fields()[..4].to_vec()));
    let parquet=Arc::new(datafusion::parquet::schema::types::SchemaDescriptor::new(Arc::new(
        datafusion::parquet::schema::parser::parse_message_type(
            "message schema { OPTIONAL BOOLEAN b = 1; OPTIONAL INT32 i = 2; OPTIONAL INT64 l = 3; OPTIONAL DOUBLE d = 4; }").unwrap())));
    let file = CheckedParquetFile::from_iterator(
        parquet,
        arrow,
        Arc::new(()),
        std::iter::empty::<iceberg::Result<iceberg::arrow::CheckedPhysicalBatch>>(),
    );
    (task, file)
}
fn partition_schema(task: &FileScanTask) -> iceberg::spec::SchemaRef {
    let fields = task
        .partition_spec()
        .unwrap()
        .partition_type(task.schema())
        .unwrap();
    Arc::new(
        iceberg::spec::Schema::builder()
            .with_fields(fields.fields().iter().cloned())
            .build()
            .unwrap(),
    )
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_partition_schema_builder_has_two_field_vecs_prior_original_w_q_and_one_less() {
    for value in ["".to_owned(), "分区-東".to_owned(), "ßİ鍵".repeat(1024)] {
        let (task, file) = fixture_task(&value);
        let (quote, sample) = observed(|| q::schema_bytes(&task, &file));
        let quote = quote.unwrap();
        assert!(quote > 0);
        assert_eq!((sample.count, sample.requested), (0, 0));
        for short in [true, false] {
            let task = task.clone();
            let ((held, denial, constructor), pool, total) =
                in_original_w(quote - usize::from(short), move |original| {
                    let (fee, denial) = observed(|| original.reserve(quote));
                    match fee {
                        Ok(fee) => {
                            let (schema, sample) = observed(|| partition_schema(&task));
                            (Some((schema, fee)), denial, sample)
                        }
                        Err(FundingError::Capacity) => {
                            (None, denial, super::super::Requests::default())
                        }
                        Err(other) => panic!("{other:?}"),
                    }
                })
                .await;
            assert_eq!((denial.count, denial.requested), (0, 0));
            if let Some((schema, fee)) = held {
                assert!(!short);
                assert!(
                    constructor.requested <= quote,
                    "{}>{quote}",
                    constructor.requested
                );
                assert_eq!(schema.as_struct().fields()[0].id, 1000);
                assert_eq!(schema.as_struct().fields()[0].name, "part_s");
                assert_eq!(pool.reserved(), total);
                drop(schema);
                drop(fee);
                assert_eq!(pool.reserved(), 0);
            } else {
                assert!(short);
                assert_eq!((constructor.count, constructor.requested), (0, 0));
                assert_eq!(pool.reserved(), 0);
            }
        }
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_identity_project_bind_reference_literal_and_partition_clone_requests_have_original_w_prior_q()
 {
    for value in ["".to_owned(), "分区-東".to_owned(), "ßİ鍵".repeat(1024)] {
        let (task, file) = fixture_task(&value);
        for predicate in [
            Reference::new("s").is_null(),
            Reference::new("s").not_equal_to(Datum::string("delete-鍵")),
        ] {
            let (quote, sample) = observed(|| q::leaf_bytes(&predicate, &task, &file));
            let quote = quote.unwrap();
            assert!(quote > 0);
            assert_eq!((sample.count, sample.requested), (0, 0));
            for short in [true, false] {
                let task = task.clone();
                let predicate = predicate.clone();
                let schema = partition_schema(&task);
                let ((refused, denial, constructor), pool, _) =
                    in_original_w(quote - usize::from(short), move |original| {
                        let (fee, denial) = observed(|| original.reserve(quote));
                        let fee = match fee {
                            Ok(f) => f,
                            Err(FundingError::Capacity) => {
                                return (true, denial, super::super::Requests::default());
                            }
                            Err(other) => panic!("{other:?}"),
                        };
                        let ((bound, partition_copy), sample) = observed(|| {
                            let bound = predicate.bind(task.schema_ref(), true).unwrap();
                            let part = &task.partition_spec().unwrap().fields()[0];
                            let projected =
                                part.transform.project(&part.name, &bound).unwrap().unwrap();
                            let bound = projected.bind(schema.clone(), true).unwrap();
                            // Same actual deep PrimitiveLiteral String clone family
                            // as the original private StructAccessor::get. Comparison
                            // is NOT replicated here; real evaluator is Host-tested.
                            let copy = task.partition().unwrap().fields()[0].clone();
                            (bound, copy)
                        });
                        drop(bound);
                        drop(partition_copy);
                        drop(fee);
                        (false, denial, sample)
                    })
                    .await;
                assert_eq!(refused, short);
                assert_eq!((denial.count, denial.requested), (0, 0));
                if short {
                    assert_eq!((constructor.count, constructor.requested), (0, 0));
                } else {
                    assert!(
                        constructor.requested <= quote,
                        "{}>{quote}",
                        constructor.requested
                    );
                }
                assert_eq!(pool.reserved(), 0);
            }
        }
        // Presence always takes precedence, even when the actual physical
        // column could contain NULL. A borrowed q never materializes a value.
        let (_, present, _) = identity_fixture();
        assert!(q::key(&task, &present, "s").is_none());
        assert_eq!(q::schema_bytes(&task, &present), Ok(0));
        assert_eq!(
            q::leaf_bytes(&Predicate::AlwaysTrue, &task, &present),
            Ok(0)
        );
    }
}
