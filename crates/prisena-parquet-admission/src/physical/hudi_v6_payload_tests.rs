use super::*;
use crate::adversarial::count_allocations;

fn decimal(value: i64) -> [u8; 5] {
    value.to_be_bytes()[3..].try_into().unwrap()
}
fn check(bytes: &[u8], count: usize, kind: Type, work: usize) -> Result<usize, Control> {
    plain(
        bytes,
        Scalar {
            count,
            kind,
            layout: crate::physical::scalar::ScalarLayout::Native,
        },
        &PhysicalLimits::default(),
        &mut Work::new(work),
        &mut Control::default(),
        None,
    )
}
#[test]
fn fixed5_decimal_precision_and_exact_width_are_checked_before_decoder() {
    let bytes = [decimal(-9_999_999_999), decimal(9_999_999_999)].concat();
    let (result, allocation) =
        count_allocations(|| check(&bytes, 2, Type::FIXED_LEN_BYTE_ARRAY, 10));
    result.unwrap();
    assert_eq!(allocation.calls, 0);
    assert!(matches!(
        check(&bytes, 2, Type::FIXED_LEN_BYTE_ARRAY, 9),
        Err(PhysicalError::Limit("work"))
    ));
    for value in [
        -10_000_000_000,
        10_000_000_000,
        -(1i64 << 39),
        (1i64 << 39) - 1,
    ] {
        assert!(matches!(
            check(&decimal(value), 1, Type::FIXED_LEN_BYTE_ARRAY, 100),
            Err(PhysicalError::Invalid("decimal-precision"))
        ));
    }
    for bytes in [&bytes[..9], &bytes[..5], &bytes[..0]] {
        assert!(matches!(
            check(bytes, 2, Type::FIXED_LEN_BYTE_ARRAY, 100),
            Err(PhysicalError::Invalid("plain-value-extent"))
        ));
    }
}
#[test]
fn float_and_double_plain_widths_preserve_all_ieee_payloads() {
    let floats = [
        f32::from_bits(0x7fc00123).to_le_bytes(),
        (-0.0f32).to_le_bytes(),
    ]
    .concat();
    let doubles = [
        f64::from_bits(0x7ff8000000000123).to_le_bytes(),
        f64::NEG_INFINITY.to_le_bytes(),
    ]
    .concat();
    for (bytes, kind, width) in [(&floats, Type::FLOAT, 8), (&doubles, Type::DOUBLE, 16)] {
        check(bytes, 2, kind, width).unwrap();
        assert!(check(&bytes[..bytes.len() - 1], 2, kind, 100).is_err());
        assert!(matches!(
            check(bytes, 2, kind, width - 1),
            Err(PhysicalError::Limit("work"))
        ));
    }
}
#[test]
fn decimal_payload_cancellation_preserves_original_callback_failure() {
    let bytes = vec![0; 5 * 1024];
    let mut good = Control::default();
    plain(
        &bytes,
        Scalar {
            count: 1024,
            kind: Type::FIXED_LEN_BYTE_ARRAY,
            layout: crate::physical::scalar::ScalarLayout::Native,
        },
        &PhysicalLimits::default(),
        &mut Work::new(100000),
        &mut good,
        None,
    )
    .unwrap();
    for stop in 1..=good.checks {
        let mut control = Control {
            checks: 0,
            stop: Some(stop),
        };
        let (result, allocation) = count_allocations(|| {
            plain(
                &bytes,
                Scalar {
                    count: 1024,
                    kind: Type::FIXED_LEN_BYTE_ARRAY,
                    layout: crate::physical::scalar::ScalarLayout::Native,
                },
                &PhysicalLimits::default(),
                &mut Work::new(100000),
                &mut control,
                None,
            )
        });
        assert_eq!(
            result.unwrap_err().into_interrupted(),
            Some("original-interruption")
        );
        assert_eq!(allocation.calls, 0);
    }
}

#[test]
fn int64_decimal_precision_little_endian_extent_and_work_are_checked_without_heap() {
    let bytes = [
        (-9_999_999_999i64).to_le_bytes(),
        9_999_999_999i64.to_le_bytes(),
    ]
    .concat();
    let (result, allocation) =
        count_allocations(|| decimal_i64(&bytes, 2, &mut Work::new(16), &mut Control::default()));
    result.unwrap();
    assert_eq!(allocation.calls, 0);
    assert!(matches!(
        decimal_i64(&bytes, 2, &mut Work::new(15), &mut Control::default()),
        Err(PhysicalError::Limit("work"))
    ));
    for value in [-10_000_000_000, 10_000_000_000, i64::MIN, i64::MAX] {
        let (result, allocation) = count_allocations(|| {
            decimal_i64(
                &value.to_le_bytes(),
                1,
                &mut Work::new(8),
                &mut Control::default(),
            )
        });
        assert!(matches!(
            result,
            Err(PhysicalError::Invalid("decimal-precision"))
        ));
        assert_eq!(allocation.calls, 0);
    }
    decimal_i64(
        &1i64.to_le_bytes(),
        1,
        &mut Work::new(8),
        &mut Control::default(),
    )
    .unwrap();
    assert!(matches!(
        decimal_i64(
            &1i64.to_be_bytes(),
            1,
            &mut Work::new(8),
            &mut Control::default()
        ),
        Err(PhysicalError::Invalid("decimal-precision"))
    ));
    for bytes in [&bytes[..15], &bytes[..8], &bytes[..0]] {
        assert!(matches!(
            decimal_i64(bytes, 2, &mut Work::new(16), &mut Control::default()),
            Err(PhysicalError::Invalid("plain-value-extent"))
        ));
    }
    assert!(matches!(
        decimal_i64(&[], usize::MAX, &mut Work::new(0), &mut Control::default()),
        Err(PhysicalError::Invalid("plain-size"))
    ));
    decimal_i64(&[], 0, &mut Work::new(0), &mut Control::default()).unwrap();
    // Ordinary INT64 values do not acquire Decimal semantics from their width.
    check(&i64::MIN.to_le_bytes(), 1, Type::INT64, 8).unwrap();
}

#[test]
fn int64_decimal_each_actual_checkpoint_preserves_original_error_without_heap() {
    let bytes = vec![0; 8 * 1024];
    let mut good = Control::default();
    decimal_i64(&bytes, 1024, &mut Work::new(8192), &mut good).unwrap();
    assert!(good.checks > 1);
    for stop in 1..=good.checks {
        let mut control = Control {
            checks: 0,
            stop: Some(stop),
        };
        let (result, allocation) =
            count_allocations(|| decimal_i64(&bytes, 1024, &mut Work::new(8192), &mut control));
        assert_eq!(
            result.unwrap_err().into_interrupted(),
            Some("original-interruption")
        );
        assert_eq!(allocation.calls, 0);
    }
}
