use super::*;

fn values(bytes: &[u8], width: u8, n: usize) -> Result<Vec<u32>, HybridError<()>> {
    let mut values = Vec::new();
    walk_hybrid(
        bytes,
        width,
        n,
        |_| Ok(()),
        |position, value| {
            assert_eq!(position, values.len(), "values arrive in stream order");
            values.push(value);
            Ok(())
        },
    )?;
    Ok(values)
}

fn indices(bytes: &[u8], count: usize, entries: usize) -> Result<(u8, Vec<u32>), HybridError<()>> {
    let mut indices = Vec::new();
    let width = walk_dictionary_indices(
        bytes,
        count,
        entries,
        |_| Ok(()),
        |_, index| {
            indices.push(index);
            Ok(())
        },
    )?;
    Ok((width, indices))
}

#[test]
fn rle_and_bit_packed_runs_decode_exact_counts() {
    // An RLE run of three 1s; one bit-packed group of 1, 0, 1 padded by five.
    assert_eq!(values(&[6, 1], 1, 3).unwrap(), [1, 1, 1]);
    assert_eq!(values(&[3, 0b101], 1, 3).unwrap(), [1, 0, 1]);
    // A zero-width RLE run holds its count of zeros in no value bytes.
    assert_eq!(values(&[6], 0, 3).unwrap(), [0, 0, 0]);
    assert!(values(&[], 0, 0).unwrap().is_empty());
    // A run's value is little-endian over the width's whole bytes.
    assert_eq!(values(&[2, 0x34, 0x12], 13, 1).unwrap(), [0x1234]);
    // An RLE run then a bit-packed group: 2, 2, then 3-bit 1, 0, 2.
    assert_eq!(
        values(&[4, 2, 3, 0b10_000_001, 0, 0], 3, 5).unwrap(),
        [2, 2, 1, 0, 2]
    );
}

#[test]
fn a_stream_that_is_not_exactly_its_values_is_refused_with_its_reason() {
    for (bytes, width, n, reason) in [
        (&[0][..], 1, 1, "hybrid-empty-run"),
        (&[1], 1, 1, "hybrid-empty-run"),
        (&[8, 1], 1, 3, "hybrid-extra-values"),
        (&[3], 1, 3, "hybrid-bitpack-extent"),
        (&[2], 8, 1, "hybrid-run-value"),
        (&[5, 0, 0], 1, 1, "hybrid-padding"),
        (&[3, 0, 2, 0], 1, 1, "hybrid-padding"),
        (&[6, 1, 2, 0], 1, 3, "hybrid-extra-run"),
        (&[0x86, 0, 1], 1, 3, "hybrid-overlong-run"),
        (&[0xff, 0xff, 0xff, 0xff, 0x10], 1, 1, "hybrid-run-overflow"),
        (&[0x80], 1, 1, "hybrid-run-header"),
        (&[2, 2], 1, 1, "hybrid-value-width"),
        (&[2, 1], 1, 2, "hybrid-value-count"),
        (&[], 33, 0, "hybrid-bit-width"),
    ] {
        assert_eq!(
            values(bytes, width, n),
            Err(HybridError::Invalid(reason)),
            "{bytes:?} width {width} count {n}"
        );
    }
}

#[test]
fn every_header_and_value_is_charged_before_it_is_emitted() {
    let steps = std::cell::Cell::new(0);
    let mut emitted = 0;
    walk_hybrid(
        &[6, 1],
        1,
        3,
        |n| {
            steps.set(steps.get() + n);
            Ok::<(), ()>(())
        },
        |_, _| {
            // The run header and this value are both already charged.
            assert_eq!(steps.get(), emitted + 2);
            emitted += 1;
            Ok(())
        },
    )
    .unwrap();
    // One run header and three values.
    assert_eq!((steps.get(), emitted), (4, 3));
}

#[test]
fn a_callers_refusal_survives_unchanged() {
    assert_eq!(
        walk_hybrid(&[6, 1], 1, 3, |_| Err("stop"), |_, _| Ok(())),
        Err(HybridError::Caller("stop"))
    );
    assert_eq!(
        walk_hybrid(&[6, 1], 1, 3, |_| Ok(()), |_, _| Err("full")),
        Err(HybridError::Caller("full"))
    );
}

#[test]
fn dictionary_indices_have_a_width_prefix_and_stay_below_the_entries() {
    // Width 2, an RLE run of two 2s, then a bit-packed group 0, 1, 2.
    assert_eq!(
        indices(&[2, 4, 2, 3, 0b10_01_00, 0], 5, 3).unwrap(),
        (2, vec![2, 2, 0, 1, 2])
    );
    // A one-entry dictionary can use width zero, and no values need no runs.
    assert_eq!(indices(&[0, 6], 3, 1).unwrap(), (0, vec![0, 0, 0]));
    assert_eq!(indices(&[0], 0, 0).unwrap(), (0, vec![]));
    for (bytes, count, entries, reason) in [
        (&[][..], 0, 0, "dictionary-index-prefix"),
        (&[33], 0, 1, "dictionary-index-width"),
        (&[1, 2, 1], 1, 1, "dictionary-index-range"),
        (&[0, 4], 3, 1, "hybrid-value-count"),
        (&[2, 4, 2], 2, 2, "dictionary-index-range"),
    ] {
        assert_eq!(
            indices(bytes, count, entries),
            Err(HybridError::Invalid(reason)),
            "{bytes:?} count {count} entries {entries}"
        );
    }
}
