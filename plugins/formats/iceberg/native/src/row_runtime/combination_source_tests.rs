//! Existing original SDK P/W and System observer. These are request/binding
//! probes, not source admission or a replacement for ordinary Host semantics.
use super::*;
use crate::row_runtime::{equality_source as eq, projection_source};
use iceberg::expr::Reference;
use iceberg::spec::{DataContentType, DataFileFormat, Datum, NestedField, PrimitiveType, Type};
use std::alloc::Layout;
fn data_task() -> (
    iceberg::scan::FileScanTask,
    iceberg::arrow::CheckedParquetFile,
    SchemaRef,
) {
    let (old, file, _) = identity_fixture();
    let mut fields = old.schema().as_struct().fields().to_vec();
    fields[1] = Arc::new(NestedField::optional(
        2,
        "i",
        Type::Primitive(PrimitiveType::Long),
    ));
    fields.push(Arc::new(NestedField::optional(
        6,
        "missing_key",
        Type::Primitive(PrimitiveType::String),
    )));
    let table = Arc::new(
        iceberg::spec::Schema::builder()
            .with_schema_id(1)
            .with_fields(fields)
            .build()
            .unwrap(),
    );
    let expected = Arc::new(iceberg::arrow::schema_to_arrow_schema(&table).unwrap());
    let delete = iceberg::scan::FileScanTaskDeleteFile::builder()
        .with_file_path("delete/actual.parquet".into())
        .with_file_size_in_bytes(100)
        .with_file_type(DataContentType::EqualityDeletes)
        .with_file_format(DataFileFormat::Parquet)
        .with_partition_spec_id(0)
        .with_equality_ids(Some(vec![2, 6]))
        .build()
        .unwrap();
    let task = iceberg::scan::FileScanTask::builder()
        .with_file_size_in_bytes(100)
        .with_start(0)
        .with_length(100)
        .with_data_file_path("data/actual.parquet".to_owned())
        .with_data_file_format(DataFileFormat::Parquet)
        .with_schema(table)
        .with_project_field_ids(vec![1, 2, 3, 4, 5, 6])
        .with_case_sensitive(true)
        .with_deletes(vec![delete])
        .build()
        .unwrap();
    (task, file, expected)
}
#[test]
fn actual_data_ids_allow_optional_missing_eq_key_and_legal_long_promotion_but_guard_literal_domain_without_allocating()
 {
    let (task, file, expected) = data_task();
    let (answer, sample) = observed(|| projection_source::task_bytes(&task, &file, &expected));
    assert!(answer.unwrap() > 0);
    assert_eq!((sample.count, sample.requested), (0, 0));
    for value in [i64::from(i32::MIN), -1, 0, i64::from(i32::MAX)] {
        let predicate = Reference::new("i")
            .is_null()
            .or(Reference::new("i").not_equal_to(Datum::long(value)));
        let (answer, sample) = observed(|| eq::scalar_cast_count(&predicate, &task, &file));
        assert_eq!(answer, Ok(1));
        assert_eq!((sample.count, sample.requested), (0, 0));
    }
    for value in [i64::from(i32::MIN) - 1, i64::from(i32::MAX) + 1] {
        let predicate = Reference::new("i")
            .is_null()
            .or(Reference::new("i").not_equal_to(Datum::long(value)));
        let (answer, sample) = observed(|| eq::scalar_cast_count(&predicate, &task, &file));
        assert_eq!(answer, Err(Refusal::ScalarProfile));
        assert_eq!((sample.count, sample.requested), (0, 0));
        // Genuine Arrow safe-cast oracle outside any paid production branch:
        // NULL proves why executing the old visitor would be the wrong domain.
        let scalar = Int64Array::from(vec![value]);
        let cast = datafusion::arrow::compute::cast(&scalar, &DataType::Int32).unwrap();
        assert!(cast.is_null(0));
    }
    let predicate = Reference::new("missing_key").is_not_null();
    let (answer, sample) = observed(|| eq::scalar_cast_count(&predicate, &task, &file));
    assert_eq!(answer, Ok(0));
    assert_eq!((sample.count, sample.requested), (0, 0));
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn original_w_scalar_cast_prior_q_and_one_less_cover_fresh_values_validity_array_and_scalar_arc()
 {
    for value in [i64::from(i32::MIN), -1, 0, i64::from(i32::MAX)] {
        let quote = eq::scalar_cast_bytes().unwrap();
        for short in [true, false] {
            let source = Int64Array::from(vec![value]);
            let ((refused, sample), pool, _) =
                in_original_w(quote - usize::from(short), move |original| {
                    let (fee, sample) = observed(|| original.reserve(quote));
                    assert_eq!((sample.count, sample.requested), (0, 0));
                    let fee = match fee {
                        Ok(fee) => fee,
                        Err(FundingError::Capacity) => return (true, sample),
                        Err(other) => panic!("{other:?}"),
                    };
                    let (scalar, sample) = observed(|| {
                        let array =
                            datafusion::arrow::compute::cast(&source, &DataType::Int32).unwrap();
                        Arc::new(datafusion::arrow::array::Scalar::new(array))
                    });
                    assert!(sample.requested <= quote, "{} > {quote}", sample.requested);
                    assert_eq!(
                        Layout::for_value(scalar.as_ref()),
                        Layout::new::<datafusion::arrow::array::Scalar<ArrayRef>>()
                    );
                    drop(scalar);
                    drop(fee);
                    (false, sample)
                })
                .await;
            assert_eq!(refused, short);
            if short {
                assert_eq!((sample.count, sample.requested), (0, 0))
            }
            assert_eq!(pool.reserved(), 0);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn original_w_delete_side_evolution_casts_real_old_key_before_original_parser_only_after_prior_q()
 {
    let (task, _, _) = data_task();
    let key = datafusion::parquet::arrow::PARQUET_FIELD_ID_META_KEY;
    let schema = Arc::new(Schema::new(vec![
        Field::new("i", DataType::Int32, true).with_metadata([(key.into(), "2".into())].into()),
        Field::new("missing_key", DataType::Utf8, true)
            .with_metadata([(key.into(), "6".into())].into()),
    ]));
    let batch = RecordBatch::try_new(
        schema,
        vec![
            Arc::new(Int32Array::from(vec![Some(i32::MIN), None, Some(i32::MAX)])),
            Arc::new(StringArray::from(vec![None, Some(""), Some("鍵")])),
        ],
    )
    .unwrap();
    let (quote, sample) =
        observed(|| eq::delete_evolution_batch_bytes(&task.schema_ref(), &[2, 6], &batch));
    let quote = quote.unwrap();
    assert_eq!((sample.count, sample.requested), (0, 0));
    assert_eq!(
        quote,
        crate::row_runtime::evolution_source::promote_int32_bytes(3).unwrap()
    );
    for short in [true, false] {
        let batch = batch.clone();
        let ((refused, sample), pool, _) =
            in_original_w(quote - usize::from(short), move |original| {
                let (fee, sample) = observed(|| original.reserve(quote));
                assert_eq!((sample.count, sample.requested), (0, 0));
                let fee = match fee {
                    Ok(fee) => fee,
                    Err(FundingError::Capacity) => return (true, sample),
                    Err(other) => panic!("{other:?}"),
                };
                let (array, sample) = observed(|| {
                    datafusion::arrow::compute::cast(batch.column(0).as_ref(), &DataType::Int64)
                        .unwrap()
                });
                assert!(sample.requested <= quote, "{} > {quote}", sample.requested);
                let array64 = array.as_any().downcast_ref::<Int64Array>().unwrap();
                assert_eq!(array64.value(0), i64::from(i32::MIN));
                assert_eq!(array64.value(2), i64::from(i32::MAX));
                drop(array);
                drop(fee);
                (false, sample)
            })
            .await;
        assert_eq!(refused, short);
        if short {
            assert_eq!((sample.count, sample.requested), (0, 0))
        }
        assert_eq!(pool.reserved(), 0);
    }
}
