//! Trusted reference-frame units, not a funded source/EOF/native qualification.
use super::*;
use std::convert::Infallible;
fn frame() -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../test-data/paimon-standard-v1/pk_dv/index/index-cd75974c-6c1b-4895-a39e-72d4b0cfb356-0")).unwrap()
}
fn selected(bytes: &[u8]) -> deletion_vector::SelectedFrame<'_> {
    // Three rows come from the independent official physical-reader oracle,
    // not from the index rowCount or a fabricated pre-EOF native measurement.
    deletion_vector::SelectedFrame {
        stored: &bytes[1..],
        declared_body_bytes: 22,
        declared_cardinality: 1,
        index_version: bytes[0],
        physical_rows: 3,
    }
}
#[test]
fn borrowed_reference_frame_builds_only_fixed_mask_and_parser_quota_is_malformed_safe() {
    assert_eq!(size_of::<Mask>(), 2048);
    assert_eq!(parse_work(65_551), Some(540_800));
    assert_eq!(parse_work(u64::MAX), None);
    let bytes = frame();
    let mut mask = Mask::empty();
    let mut work = Work::new(192 * 1024 * 1024).unwrap();
    admit_mask(selected(&bytes), &mut mask, &mut work, &mut || {
        Ok::<_, Infallible>(())
    })
    .unwrap();
    assert_eq!(mask.words()[0], 2);
    assert!(mask.words()[1..].iter().all(|n| *n == 0));
    assert!(work.used() >= parse_work(22).unwrap());
}
#[test]
fn crc_unknown_prefix_and_actual_ordinal_overflow_do_not_make_empty_masks() {
    let original = frame();
    for fault in 0..3 {
        let mut bytes = original.clone();
        let mut mask = Mask::empty();
        let mut work = Work::new(192 * 1024 * 1024).unwrap();
        if fault == 0 {
            let last = bytes.len() - 1;
            bytes[last] ^= 1;
        }
        if fault == 1 {
            bytes[5] ^= 1;
        }
        let mut input = selected(&bytes);
        if fault == 2 {
            input.physical_rows = 1;
        }
        assert!(admit_mask(input, &mut mask, &mut work, &mut || Ok::<_, Infallible>(())).is_err());
    }
}
#[test]
fn frame_algorithm_uses_same_work_account_and_preserves_typed_stops() {
    let bytes = frame();
    let mut first = Work::new(192 * 1024 * 1024).unwrap();
    let mut mask = Mask::empty();
    let mut calls = 0;
    admit_mask(selected(&bytes), &mut mask, &mut first, &mut || {
        calls += 1;
        Ok::<_, Infallible>(())
    })
    .unwrap();
    let used = first.used();
    let mut exact = Work::new(used).unwrap();
    admit_mask(selected(&bytes), &mut mask, &mut exact, &mut || {
        Ok::<_, Infallible>(())
    })
    .unwrap();
    assert!(
        admit_mask(selected(&bytes), &mut mask, &mut exact, &mut || Ok::<
            _,
            Infallible,
        >(
            ()
        ))
        .is_err()
    );
    let mut less = Work::new(used - 1).unwrap();
    assert!(
        admit_mask(selected(&bytes), &mut mask, &mut less, &mut || Ok::<
            _,
            Infallible,
        >(()))
        .is_err()
    );
    for stop in 0..calls {
        let mut work = Work::new(192 * 1024 * 1024).unwrap();
        let mut at = 0;
        let error = admit_mask(selected(&bytes), &mut mask, &mut work, &mut || {
            let current = at;
            at += 1;
            if current == stop { Err(stop) } else { Ok(()) }
        })
        .unwrap_err();
        assert!(matches!(error,Error::Interrupted(n)if n==stop));
        assert_eq!(at, stop + 1);
    }
}
