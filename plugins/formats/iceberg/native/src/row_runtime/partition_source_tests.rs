//! Same original SDK W/observer. Public kernels corroborate named source
//! request families; actual values/official semantics are the Host oracle.
use super::*;
use crate::row_runtime::{partition_source as q, projection_source};
use datafusion::arrow::buffer::BooleanBuffer;
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_identity_repeated_scalar_kernels_reserve_original_w_before_constructor_and_zero_alloc_one_less()
 {
    for rows in [0usize, 1, 8, 257, 8192] {
        for ty in [
            DataType::Boolean,
            DataType::Int32,
            DataType::Int64,
            DataType::Float64,
            DataType::Utf8,
        ] {
            for text in ["", "分区-東"] {
                let (quote, sample) = observed(|| q::repeated_scalar_bytes(&ty, text.len(), rows));
                let quote = quote.unwrap();
                assert_eq!((sample.count, sample.requested), (0, 0));
                for short in [false, true] {
                    let ty = ty.clone();
                    let ((refused, sample), pool, _) =
                        in_original_w(quote - usize::from(short), move |original| {
                            let (fee, sample) = observed(|| original.reserve(quote));
                            assert_eq!((sample.count, sample.requested), (0, 0));
                            let fee = match fee {
                                Ok(v) => v,
                                Err(FundingError::Capacity) => return (true, sample),
                                Err(other) => panic!("{other:?}"),
                            };
                            let (array, sample) = observed(|| -> ArrayRef {
                                match &ty {
                                    DataType::Boolean => Arc::new(BooleanArray::new(
                                        BooleanBuffer::new_set(rows),
                                        None,
                                    )),
                                    DataType::Int32 => {
                                        Arc::new(Int32Array::from(vec![i32::MIN; rows]))
                                    }
                                    DataType::Int64 => {
                                        Arc::new(Int64Array::from(vec![9_000_000_007; rows]))
                                    }
                                    DataType::Float64 => {
                                        Arc::new(Float64Array::from(vec![-0.0; rows]))
                                    }
                                    DataType::Utf8 => Arc::new(StringArray::from_iter_values(
                                        std::iter::repeat_n(text, rows),
                                    )),
                                    _ => unreachable!(),
                                }
                            });
                            assert_eq!(array.len(), rows);
                            assert_eq!(array.null_count(), 0);
                            assert_eq!(array.data_type(), &ty);
                            assert!(sample.requested <= quote, "{} > {quote}", sample.requested);
                            drop(array);
                            drop(fee);
                            (false, sample)
                        })
                        .await;
                    assert_eq!(refused, short);
                    if short {
                        assert_eq!((sample.count, sample.requested), (0, 0));
                    }
                    assert_eq!(pool.reserved(), 0);
                }
            }
        }
    }
}
#[test]
fn identity_repeated_quotes_reject_offset_overflow_unsupported_and_machine_overflow_without_allocating()
 {
    for (ty, len, rows) in [
        (DataType::Utf8, usize::MAX, 8192),
        (DataType::Utf8, 2, i32::MAX as usize),
        (DataType::Int64, 0, usize::MAX),
        (DataType::Boolean, 0, usize::MAX),
        (DataType::Binary, 1, 1),
    ] {
        let (answer, sample) = observed(|| q::repeated_scalar_bytes(&ty, len, rows));
        assert!(answer.is_err());
        assert_eq!((sample.count, sample.requested), (0, 0));
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn identity_task_quote_uses_actual_typed_values_and_physical_id_presence_before_original_w_reserve()
 {
    use iceberg::spec::{Literal, PartitionSpec, Struct, Transform};
    let (old, mut file, _) = identity_fixture();
    let expected = file.arrow_schema.clone();
    let mut spec = PartitionSpec::builder(old.schema_ref());
    for (name, target) in [
        ("b", "part_b"),
        ("i", "part_i"),
        ("l", "part_l"),
        ("d", "part_d"),
        ("s", "part_s"),
    ] {
        spec = spec
            .add_partition_field(name, target, Transform::Identity)
            .unwrap();
    }
    let spec = Arc::new(spec.build().unwrap());
    let values = Struct::from_iter([
        Some(Literal::bool(true)),
        Some(Literal::int(i32::MIN)),
        Some(Literal::long(9_000_000_007_i64)),
        Some(Literal::double(-0.0)),
        Some(Literal::string("分区-東")),
    ]);
    let task = iceberg::scan::FileScanTask::builder()
        .with_file_size_in_bytes(100)
        .with_start(0)
        .with_length(100)
        .with_data_file_path("deliberately-not-a-partition-path".to_owned())
        .with_data_file_format(iceberg::spec::DataFileFormat::Parquet)
        .with_schema(old.schema_ref())
        .with_project_field_ids(vec![1, 2, 3, 4, 5])
        .with_case_sensitive(true)
        .with_partition(Some(values))
        .with_partition_spec(Some(spec))
        .build()
        .unwrap();
    let (all, sample) = observed(|| q::task_quote(&task, &file, &expected));
    let all = all.unwrap();
    assert_eq!((sample.count, sample.requested), (0, 0));
    assert!(all.total > 0);
    for i in 0..5 {
        assert!(
            !all.materializers.fills(i),
            "present physical NULLs must not be filled"
        )
    }
    let physical = Arc::new(file.arrow_schema.project(&[0]).unwrap());
    let descriptor = Arc::new(datafusion::parquet::schema::types::SchemaDescriptor::new(
        Arc::new(
            datafusion::parquet::schema::types::Type::group_type_builder("schema")
                .with_fields(vec![
                    file.parquet_schema.root_schema().get_fields()[0].clone(),
                ])
                .build()
                .unwrap(),
        ),
    ));
    file.arrow_schema = physical;
    file.parquet_schema = descriptor;
    let (actual, sample) = observed(|| q::task_quote(&task, &file, &expected));
    let actual = actual.unwrap();
    assert_eq!((sample.count, sample.requested), (0, 0));
    assert!(!actual.materializers.fills(0));
    for i in 1..5 {
        assert!(actual.materializers.fills(i))
    }
    assert!(projection_source::task_bytes(&task, &file, &expected).is_ok());
    let quote = actual.total;
    for short in [true, false] {
        let ((payment, sample), pool, _) =
            in_original_w(quote - usize::from(short), move |original| {
                observed(|| original.reserve(quote))
            })
            .await;
        assert_eq!((sample.count, sample.requested), (0, 0));
        if short {
            assert!(matches!(payment, Err(FundingError::Capacity)))
        } else {
            drop(payment.unwrap())
        }
        assert_eq!(pool.reserved(), 0);
    }
}
