use super::super::pages::Level;
use super::*;

#[derive(Default)]
struct Control {
    checks: usize,
    stop: Option<usize>,
}
impl PhysicalControl for Control {
    type Error = &'static str;
    type Permit = ();
    fn checkpoint(&mut self) -> std::result::Result<(), Self::Error> {
        self.checks += 1;
        if self.stop == Some(self.checks) {
            Err("original-interruption")
        } else {
            Ok(())
        }
    }
    fn reserve(&mut self, _: u64) -> std::result::Result<(), Self::Error> {
        Ok(())
    }
}
fn walk(
    bytes: &[u8],
    width: u8,
    n: usize,
) -> std::result::Result<Vec<u32>, PhysicalError<&'static str>> {
    let mut values = Vec::new();
    hybrid(
        bytes,
        width,
        n,
        &mut Work::new(100_000),
        &mut Control::default(),
        |_, v| {
            values.push(v);
            Ok(())
        },
    )?;
    Ok(values)
}
#[test]
fn hybrid_exact_counts_zero_width_and_only_last_bitpack_padding() {
    assert_eq!(walk(&[6, 1], 1, 3).unwrap(), [1, 1, 1]);
    assert_eq!(walk(&[3, 0b101], 1, 3).unwrap(), [1, 0, 1]);
    assert_eq!(walk(&[6], 0, 3).unwrap(), [0, 0, 0]);
    assert!(walk(&[], 0, 0).unwrap().is_empty());
    for (bytes, width, n) in [
        (&[0][..], 1, 1),
        (&[1], 1, 1),
        (&[8, 1], 1, 3),
        (&[3], 1, 3),
        (&[5, 0, 0], 1, 1),
        (&[3, 0, 2, 0], 1, 1),
        (&[6, 1, 2, 0], 1, 3),
        (&[0x86, 0, 1], 1, 3),
        (&[0xff, 0xff, 0xff, 0xff, 0x10], 1, 1),
        (&[2, 2], 1, 1),
        (&[], 33, 0),
    ] {
        assert!(
            walk(bytes, width, n).is_err(),
            "{bytes:?} width{width} count{n}"
        );
    }
}
#[test]
fn every_level_is_checked_and_unused_streams_cannot_hide_payload() {
    let mut out = vec![Level::default(); 3];
    levels(
        &[6, 2],
        2,
        &mut out,
        false,
        &mut Work::new(100),
        &mut Control::default(),
    )
    .unwrap();
    assert!(out.iter().all(|l| l.def == 2));
    assert!(
        levels(
            &[6, 3],
            2,
            &mut out,
            false,
            &mut Work::new(100),
            &mut Control::default()
        )
        .is_err()
    );
    assert!(
        levels(
            &[0],
            0,
            &mut out,
            true,
            &mut Work::new(100),
            &mut Control::default()
        )
        .is_err()
    );
}
#[test]
fn plain_scalars_have_exact_extent_utf8_and_exact_byte_limits() {
    let limits = PhysicalLimits {
        max_scalar_bytes: 5,
        max_expanded_binary_bytes: 5,
        ..PhysicalLimits::default()
    };
    let bytes = [5i32.to_le_bytes().as_slice(), b"hello"].concat();
    assert_eq!(
        plain(
            &bytes,
            Scalar {
                count: 1,
                kind: Type::BYTE_ARRAY,
                layout: ScalarLayout::Utf8
            },
            &limits,
            &mut Work::new(100),
            &mut Control::default(),
            None
        )
        .unwrap(),
        5
    );
    for limit in [
        PhysicalLimits {
            max_scalar_bytes: 4,
            ..limits
        },
        PhysicalLimits {
            max_expanded_binary_bytes: 4,
            ..limits
        },
    ] {
        assert!(
            plain(
                &bytes,
                Scalar {
                    count: 1,
                    kind: Type::BYTE_ARRAY,
                    layout: ScalarLayout::Utf8
                },
                &limit,
                &mut Work::new(100),
                &mut Control::default(),
                None
            )
            .is_err()
        );
    }
    for bytes in [
        (-1i32).to_le_bytes().to_vec(),
        [1i32.to_le_bytes().as_slice(), &[0xff]].concat(),
        vec![0, 0, 0],
    ] {
        assert!(
            plain(
                &bytes,
                Scalar {
                    count: 1,
                    kind: Type::BYTE_ARRAY,
                    layout: ScalarLayout::Utf8
                },
                &limits,
                &mut Work::new(100),
                &mut Control::default(),
                None
            )
            .is_err()
        );
    }
    assert!(
        plain(
            &[0; 7],
            Scalar {
                count: 2,
                kind: Type::INT32,
                layout: ScalarLayout::Native
            },
            &limits,
            &mut Work::new(100),
            &mut Control::default(),
            None
        )
        .is_err()
    );
    assert!(
        plain(
            &[0; 8],
            Scalar {
                count: 2,
                kind: Type::INT32,
                layout: ScalarLayout::Native
            },
            &limits,
            &mut Work::new(100),
            &mut Control::default(),
            None
        )
        .is_ok()
    );
    assert!(
        plain(
            &[0; 2],
            Scalar {
                count: 9,
                kind: Type::BOOLEAN,
                layout: ScalarLayout::Native
            },
            &limits,
            &mut Work::new(100),
            &mut Control::default(),
            None
        )
        .is_ok()
    );
    assert!(
        plain(
            &[0; 1],
            Scalar {
                count: 9,
                kind: Type::BOOLEAN,
                layout: ScalarLayout::Native
            },
            &limits,
            &mut Work::new(100),
            &mut Control::default(),
            None
        )
        .is_err()
    );
}
#[test]
fn dictionary_prefix_width_range_and_expansion_are_preflighted() {
    let limits = PhysicalLimits {
        max_expanded_binary_bytes: 9,
        ..PhysicalLimits::default()
    };
    assert_eq!(
        dictionary_indices(
            &[0, 6],
            3,
            1,
            &[3],
            &limits,
            &mut Work::new(100),
            &mut Control::default()
        )
        .unwrap(),
        9
    );
    assert!(
        dictionary_indices(
            &[0, 6],
            3,
            1,
            &[3],
            &PhysicalLimits {
                max_expanded_binary_bytes: 8,
                ..limits
            },
            &mut Work::new(100),
            &mut Control::default()
        )
        .is_err()
    );
    for (bytes, count, entries) in [
        (&[][..], 0, 0),
        (&[33], 0, 1),
        (&[1, 2, 1], 1, 1),
        (&[0, 4], 3, 1),
    ] {
        assert!(
            dictionary_indices(
                bytes,
                count,
                entries,
                &[],
                &limits,
                &mut Work::new(100),
                &mut Control::default()
            )
            .is_err()
        );
    }
    assert_eq!(
        dictionary_indices(
            &[0],
            0,
            0,
            &[],
            &limits,
            &mut Work::new(100),
            &mut Control::default()
        )
        .unwrap(),
        0
    );
}
#[test]
fn loops_preserve_original_interruption_and_charge_the_exact_work_limit() {
    let mut control = Control {
        stop: Some(1),
        ..Control::default()
    };
    let mut work = Work::new(10_000);
    let mut data = Vec::new();
    data.extend_from_slice(&[0xd0, 0x0f, 1]); // 1000 RLE values
    let error = hybrid(&data, 1, 1000, &mut work, &mut control, |_, _| Ok(())).unwrap_err();
    // 1000 values + one header is below1024, so final checkpoint is the interrupt.
    assert!(matches!(
        error,
        PhysicalError::Interrupted("original-interruption")
    ));
    assert!(
        hybrid(
            &[6, 1],
            1,
            3,
            &mut Work::new(4),
            &mut Control::default(),
            |_, _| Ok(())
        )
        .is_ok()
    );
    assert!(matches!(
        hybrid(
            &[6, 1],
            1,
            3,
            &mut Work::new(3),
            &mut Control::default(),
            |_, _| Ok(())
        ),
        Err(PhysicalError::Limit("work"))
    ));
}

#[test]
fn boolean_rle_requires_an_exact_nonnegative_prefix_and_stream() {
    let valid = [2, 0, 0, 0, 8, 1];
    boolean_rle(&valid, 4, &mut Work::new(100), &mut Control::default()).unwrap();
    for bytes in [
        &valid[..3],
        &valid[..5],
        &[255, 255, 255, 255][..],
        &[3, 0, 0, 0, 8, 1][..],
    ] {
        assert!(boolean_rle(bytes, 4, &mut Work::new(100), &mut Control::default()).is_err());
    }
}

#[test]
fn dictionary_storage_does_not_count_as_referenced_output() {
    let bytes = [1i32.to_le_bytes().as_slice(), b"x"].concat();
    let limits = PhysicalLimits {
        max_expanded_binary_bytes: 0,
        ..PhysicalLimits::default()
    };
    let mut lengths = Vec::with_capacity(1);
    plain(
        &bytes,
        Scalar {
            count: 1,
            kind: Type::BYTE_ARRAY,
            layout: ScalarLayout::Utf8,
        },
        &limits,
        &mut Work::new(100),
        &mut Control::default(),
        Some(&mut lengths),
    )
    .unwrap();
    assert_eq!(lengths, [1]);
}

#[path = "hudi_v6_payload_tests.rs"]
mod hudi_v6;
