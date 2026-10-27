//! Same original SDK W and System observer as the existing scalar source tests.
//! Public Arrow kernels below corroborate each named request family only;
//! actual official-transformer/registered-query semantics require Host tests.
use super::{in_original_w, observed};
use crate::row_runtime::evolution_source::{null_column_bytes, promote_int32_bytes};
use datafusion::arrow::array::{Array, Int32Array, Int64Array, new_null_array};
use datafusion::arrow::datatypes::DataType;
use prisena_plugin_sdk::query_funding::FundingError;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn original_w_null_kernel_prior_q_and_one_less_include_zero_and_nonzero_buffers() {
    for rows in [0usize, 1, 8, 257, 514] {
        for ty in [
            DataType::Boolean,
            DataType::Int32,
            DataType::Int64,
            DataType::Float64,
            DataType::Utf8,
        ] {
            let (q, sample) = observed(|| null_column_bytes(&ty, rows).unwrap());
            assert_eq!((sample.requested, sample.count), (0, 0));
            for short in [false, true] {
                let ty = ty.clone();
                let ((refused, sample), pool, _) =
                    in_original_w(q - usize::from(short), move |owner| {
                        let (fee, sample) = observed(|| owner.reserve(q));
                        assert_eq!((sample.requested, sample.count), (0, 0));
                        match fee {
                            Err(FundingError::Capacity) => (true, sample),
                            Err(other) => panic!("unexpected original W cause: {other:?}"),
                            Ok(fee) => {
                                let (array, sample) = observed(|| new_null_array(&ty, rows));
                                assert_eq!(array.data_type(), &ty);
                                assert_eq!(array.len(), rows);
                                assert_eq!(array.null_count(), rows);
                                assert!(
                                    sample.requested <= q,
                                    "actual {sample_requested} > source{q}",
                                    sample_requested = sample.requested
                                );
                                drop(array); // actual payload before original fee refund
                                drop(fee);
                                (false, sample)
                            }
                        }
                    })
                    .await;
                assert_eq!(refused, short);
                if short {
                    assert_eq!((sample.requested, sample.count), (0, 0));
                }
                assert_eq!(pool.reserved(), 0);
            }
        }
    }
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn original_w_lossless_cast_prior_q_pays_fresh_validity_and_values_for_nullable_extremes() {
    for rows in [0usize, 1, 8, 257, 514] {
        for short in [false, true] {
            let source = Int32Array::from(
                (0..rows)
                    .map(|i| match i % 5 {
                        0 => Some(i32::MIN),
                        1 => Some(i32::MAX),
                        2 => None,
                        3 => Some(-1),
                        _ => Some(0),
                    })
                    .collect::<Vec<_>>(),
            );
            let q = promote_int32_bytes(rows).unwrap();
            let ((refused, sample), pool, _) =
                in_original_w(q - usize::from(short), move |owner| {
                    let (fee, sample) = observed(|| owner.reserve(q));
                    assert_eq!((sample.requested, sample.count), (0, 0));
                    match fee {
                        Err(FundingError::Capacity) => (true, sample),
                        Err(other) => panic!("unexpected original W cause: {other:?}"),
                        Ok(fee) => {
                            let (array, sample) = observed(|| {
                                datafusion::arrow::compute::cast(&source, &DataType::Int64).unwrap()
                            });
                            let actual = array.as_any().downcast_ref::<Int64Array>().unwrap();
                            assert_eq!(actual.len(), source.len());
                            for i in 0..source.len() {
                                assert_eq!(actual.is_null(i), source.is_null(i));
                                if !source.is_null(i) {
                                    assert_eq!(actual.value(i), i64::from(source.value(i)));
                                }
                            }
                            assert!(
                                sample.requested <= q,
                                "actual {} > source{q}",
                                sample.requested
                            );
                            drop(array);
                            drop(fee);
                            (false, sample)
                        }
                    }
                })
                .await;
            assert_eq!(refused, short);
            if short {
                assert_eq!((sample.requested, sample.count), (0, 0));
            }
            assert_eq!(pool.reserved(), 0);
        }
    }
}

#[test]
fn evolution_kernel_quotes_refuse_unsupported_or_overflow_before_any_constructor() {
    for (answer, sample) in [
        observed(|| null_column_bytes(&DataType::Int64, usize::MAX)),
        observed(|| promote_int32_bytes(usize::MAX)),
    ] {
        assert!(matches!(
            answer,
            Err(crate::row_runtime::transform_quote::Refusal::Arithmetic)
        ));
        assert_eq!((sample.requested, sample.count), (0, 0));
    }
    let (answer, sample) = observed(|| null_column_bytes(&DataType::Binary, 1));
    assert!(matches!(
        answer,
        Err(crate::row_runtime::transform_quote::Refusal::ScalarProfile)
    ));
    assert_eq!((sample.requested, sample.count), (0, 0));
}
