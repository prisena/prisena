use super::*;
use crate::partition::tests::measured;
use std::convert::Infallible;

fn live() -> Result<(), Infallible> {
    Ok(())
}
fn crc(bytes: &[u8]) -> u32 {
    let mut value = !0_u32;
    for byte in bytes {
        value ^= u32::from(*byte);
        for _ in 0..8 {
            value = if value & 1 == 1 {
                (value >> 1) ^ 0xedb8_8320
            } else {
                value >> 1
            };
        }
    }
    !value
}
fn wrap(portable: &[u8]) -> Vec<u8> {
    let mut body = MAGIC.to_be_bytes().to_vec();
    body.extend_from_slice(portable);
    let mut stored = (body.len() as u32).to_be_bytes().to_vec();
    stored.extend_from_slice(&body);
    stored.extend_from_slice(&crc(&body).to_be_bytes());
    stored
}
fn reseal(stored: &mut [u8]) {
    let end = stored.len() - 4;
    let checksum = crc(&stored[4..end]);
    stored[end..].copy_from_slice(&checksum.to_be_bytes());
}
fn selected(stored: &[u8], cardinality: u64, rows: u64) -> SelectedFrame<'_> {
    SelectedFrame {
        stored,
        declared_body_bytes: (stored.len() - 8) as u64,
        declared_cardinality: cardinality,
        index_version: 1,
        physical_rows: rows,
    }
}
fn checked(stored: &[u8], cardinality: u64, rows: u64) -> Bitmap32<'_> {
    admit(selected(stored, cardinality, rows), Limits::default(), live).unwrap()
}
fn hex(value: &str) -> Vec<u8> {
    value
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let text = std::str::from_utf8(pair).unwrap();
            u8::from_str_radix(text, 16).unwrap()
        })
        .collect()
}
struct Container {
    key: u16,
    cardinality: usize,
    run: bool,
    bytes: Vec<u8>,
}
fn array(key: u16, values: &[u16]) -> Container {
    Container {
        key,
        cardinality: values.len(),
        run: false,
        bytes: values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect(),
    }
}
fn bitset(key: u16, words: &[u64; 1024]) -> Container {
    Container {
        key,
        cardinality: words.iter().map(|word| word.count_ones() as usize).sum(),
        run: false,
        bytes: words.iter().flat_map(|word| word.to_le_bytes()).collect(),
    }
}
fn runs(key: u16, pairs: &[(u16, u16)]) -> Container {
    let mut bytes = (pairs.len() as u16).to_le_bytes().to_vec();
    for (start, length) in pairs {
        bytes.extend_from_slice(&start.to_le_bytes());
        bytes.extend_from_slice(&length.to_le_bytes());
    }
    Container {
        key,
        cardinality: pairs
            .iter()
            .map(|(_, length)| usize::from(*length) + 1)
            .sum(),
        run: true,
        bytes,
    }
}
fn portable(containers: &[Container], run_cookie: bool) -> Vec<u8> {
    let count = containers.len();
    let mut out = if run_cookie {
        assert!(count > 0);
        let mut out = (RUN | (((count - 1) as u32) << 16)).to_le_bytes().to_vec();
        out.resize(4 + count.div_ceil(8), 0);
        for (index, c) in containers.iter().enumerate() {
            if c.run {
                out[4 + index / 8] |= 1 << (index % 8);
            }
        }
        out
    } else {
        let mut out = NO_RUN.to_le_bytes().to_vec();
        out.extend_from_slice(&(count as u32).to_le_bytes());
        out
    };
    for c in containers {
        assert!(c.cardinality > 0 && c.cardinality <= 65536);
        out.extend_from_slice(&c.key.to_le_bytes());
        out.extend_from_slice(&((c.cardinality - 1) as u16).to_le_bytes());
    }
    if !run_cookie || count >= 4 {
        let mut offset = out.len() + count * 4;
        for c in containers {
            out.extend_from_slice(&(offset as u32).to_le_bytes());
            offset += c.bytes.len();
        }
    }
    for c in containers {
        out.extend_from_slice(&c.bytes);
    }
    out
}
fn reject(stored: &[u8], cardinality: u64, rows: u64) -> Error<Infallible> {
    let (result, allocations) =
        measured(|| admit(selected(stored, cardinality, rows), Limits::default(), live));
    assert_eq!(allocations, 0);
    result.unwrap_err()
}

#[test]
fn original_official_frames_crc_cardinality_and_physical_membership() {
    assert_eq!(crc(b"123456789"), 0xcbf4_3926);
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-pk-oracle-v1/oracle.json"
    ))
    .unwrap();
    for record in oracle["deletionVectors"].as_array().unwrap() {
        let stored = hex(record["originalStoredFrameHex"].as_str().unwrap());
        let count = record["declaredCardinality"].as_u64().unwrap();
        let filename = record["dataFileName"].as_str().unwrap();
        let physical = oracle["physicalFiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|file| file["path"].as_str().unwrap().rsplit('/').next() == Some(filename))
            .unwrap();
        let rows = physical["rows"].as_array().unwrap().len() as u64;
        let (view, allocations) = measured(|| checked(&stored, count, rows));
        assert_eq!(allocations, 0);
        assert_eq!(view.cardinality(), count);
        assert_eq!(view.physical_rows(), rows);
        assert_eq!(
            stored.len() as u64,
            record["fullStoredSpanBytes"].as_u64().unwrap()
        );
        assert_eq!(
            crc(&stored[4..stored.len() - 4]) as u64,
            record["crc32ObservedUnsigned"].as_u64().unwrap()
        );
        for ordinal in 0..rows {
            let expected = record["officialDeletedPhysicalFileOrdinals"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v.as_u64() == Some(ordinal));
            assert_eq!(view.contains(ordinal), Ok(expected));
        }
        assert_eq!(view.contains(rows), Err(MembershipError::OutOfRange));
    }
}
#[test]
fn empty_and_both_cookie_forms_are_real_sets() {
    let empty = wrap(&portable(&[], false));
    let view = checked(&empty, 0, 0);
    assert_eq!(view.container_count(), 0);
    assert_eq!(view.contains(0), Err(MembershipError::OutOfRange));
    assert_eq!(checked(&empty, 0, 7).contains(6), Ok(false));
    for run_cookie in [false, true] {
        let stored = wrap(&portable(&[array(0, &[0, 2, 65535])], run_cookie));
        let view = checked(&stored, 3, 65536);
        assert_eq!(view.contains(65535), Ok(true));
        assert_eq!(view.contains(1), Ok(false));
    }
}
#[test]
fn arrays_bitsets_runs_and_mixed_offset_forms_cover_boundaries() {
    let values = (0..4096).collect::<Vec<u16>>();
    let stored = wrap(&portable(&[array(0, &values)], false));
    let view = checked(&stored, 4096, 5000);
    assert_eq!(view.contains(4095), Ok(true));
    assert_eq!(view.contains(4096), Ok(false));
    let mut words = [0_u64; 1024];
    for value in 0..4097 {
        words[value / 64] |= 1 << (value % 64);
    }
    let stored = wrap(&portable(&[bitset(0, &words)], false));
    let view = checked(&stored, 4097, 5000);
    assert_eq!(view.contains(4096), Ok(true));
    assert_eq!(view.contains(4097), Ok(false));
    let stored = wrap(&portable(&[bitset(0, &[!0; 1024])], false));
    let view = checked(&stored, 65536, 65536);
    assert_eq!(view.contains(65535), Ok(true));
    for count in [1, 3, 4, 8] {
        let containers = (0..count)
            .map(|i| runs(i, &[(0, 0), (1, 2), (65535, 0)]))
            .collect::<Vec<_>>();
        let stored = wrap(&portable(&containers, true));
        let view = checked(&stored, u64::from(count) * 5, u64::from(count) * 65536);
        assert_eq!(view.offsets.is_some(), count >= 4);
        for key in 0..count {
            let high = u64::from(key) << 16;
            for low in [0, 1, 2, 3, 65535] {
                assert_eq!(view.contains(high + low), Ok(true));
            }
            assert_eq!(view.contains(high + 4), Ok(false));
        }
    }
    let containers = [
        runs(0, &[(10, 100)]),
        array(2, &[1, 5]),
        bitset(4, &words),
        runs(32767, &[(65533, 1)]),
    ];
    let stored = wrap(&portable(&containers, true));
    let view = checked(&stored, 101 + 2 + 4097 + 2, MAX_ROWS);
    assert_eq!(view.contains(32767 * 65536 + 65534), Ok(true));
    assert_eq!(
        view.contains(32767 * 65536 + 65535),
        Err(MembershipError::OutOfRange)
    );
    assert_eq!(view.contains(65536), Ok(false));
}
#[test]
fn every_truncated_byte_and_trailing_span_refuse_without_allocating() {
    let mut words = [0_u64; 1024];
    for i in 0..4097 {
        words[i / 64] |= 1 << (i % 64);
    }
    for stored in [
        wrap(&portable(&[], false)),
        wrap(&portable(&[array(0, &[1, 2])], false)),
        wrap(&portable(
            &[
                runs(0, &[(1, 5)]),
                array(1, &[3]),
                bitset(2, &words),
                runs(3, &[(9, 1)]),
            ],
            true,
        )),
    ] {
        for end in 0..stored.len() {
            let frame = SelectedFrame {
                stored: &stored[..end],
                declared_body_bytes: (stored.len() - 8) as u64,
                declared_cardinality: 0,
                index_version: 1,
                physical_rows: MAX_ROWS,
            };
            let (result, allocations) = measured(|| admit(frame, Limits::default(), live));
            assert!(result.is_err(), "truncated at {end}");
            assert_eq!(allocations, 0);
        }
        let mut extra = stored.clone();
        extra.push(0);
        let trailing = SelectedFrame {
            stored: &extra,
            declared_body_bytes: (stored.len() - 8) as u64,
            declared_cardinality: 0,
            index_version: 1,
            physical_rows: MAX_ROWS,
        };
        assert_eq!(
            admit(trailing, Limits::default(), live),
            Err(Error::Invalid("exact stored span"))
        );
    }
}
#[test]
fn checksum_covers_each_magic_payload_and_crc_byte_before_view() {
    let stored = wrap(&portable(&[runs(0, &[(1, 3)]), array(1, &[8, 9])], true));
    for index in 4..stored.len() {
        let mut changed = stored.clone();
        changed[index] ^= 1;
        assert!(
            admit(selected(&changed, 6, MAX_ROWS), Limits::default(), live).is_err(),
            "changed byte{index}"
        );
    }
    let mut changed = stored.clone();
    changed[12] ^= 1;
    assert_eq!(reject(&changed, 6, MAX_ROWS), Error::Invalid("checksum"));
}
#[test]
fn invalid_outer_declarations_and_bitmap64_are_explicit_refusals() {
    let stored = wrap(&portable(&[array(0, &[1])], false));
    let mut frame = selected(&stored, 1, 2);
    frame.index_version = 0;
    assert_eq!(
        admit(frame, Limits::default(), live),
        Err(Error::Unsupported("index version"))
    );
    frame = selected(&stored, 1, 2);
    frame.declared_body_bytes += 1;
    assert_eq!(
        admit(frame, Limits::default(), live),
        Err(Error::Invalid("body length"))
    );
    for length in [0, 3, u32::MAX, 0x8000_0000] {
        let mut changed = stored.clone();
        changed[..4].copy_from_slice(&length.to_be_bytes());
        assert!(reject(&changed, 1, 2).to_string().contains("length"));
    }
    let mut changed = stored.clone();
    changed[4..8].copy_from_slice(&1681511377_u32.to_le_bytes());
    reseal(&mut changed);
    assert_eq!(reject(&changed, 1, 2), Error::Unsupported("Bitmap32 magic"));
    assert_eq!(
        reject(&stored, 0, 2),
        Error::Invalid("declared cardinality")
    );
    assert_eq!(
        reject(&stored, 2, 2),
        Error::Invalid("complete bitmap extent or cardinality")
    );
    assert_eq!(
        reject(&stored, 1, MAX_ROWS + 1),
        Error::Unsupported("signed-positive Bitmap32 row profile")
    );
    assert_eq!(reject(&stored, 1, 1), Error::Invalid("physical ordinal"));
}
#[test]
fn malformed_cookies_flags_keys_values_and_offsets_refuse_after_valid_crc() {
    let base = wrap(&portable(&[array(0, &[1, 2]), array(1, &[3])], false));
    for offset in [0, 8, 23, 25, 1000, u32::MAX] {
        let mut changed = base.clone();
        changed[24..28].copy_from_slice(&offset.to_le_bytes());
        reseal(&mut changed);
        assert_eq!(
            reject(&changed, 3, MAX_ROWS),
            Error::Invalid("contiguous offset")
        );
    }
    for cookie in [0, NO_RUN | 0x10000, u32::MAX] {
        let mut changed = base.clone();
        changed[8..12].copy_from_slice(&cookie.to_le_bytes());
        reseal(&mut changed);
        assert!(admit(selected(&changed, 3, MAX_ROWS), Limits::default(), live).is_err());
    }
    let mut changed = base.clone();
    changed[20..22].copy_from_slice(&0_u16.to_le_bytes());
    reseal(&mut changed);
    assert_eq!(
        reject(&changed, 3, MAX_ROWS),
        Error::Invalid("container ordering")
    );
    for values in [&[1, 1][..], &[2, 1][..]] {
        let stored = wrap(&portable(&[array(0, values)], false));
        assert_eq!(reject(&stored, 2, 3), Error::Invalid("array ordering"));
    }
    let mut flags = wrap(&portable(&[runs(0, &[(1, 1)])], true));
    flags[12] |= 0x80;
    reseal(&mut flags);
    assert_eq!(reject(&flags, 2, 3), Error::Invalid("unused run flags"));
    let keys = wrap(&portable(&[array(1, &[1]), array(0, &[1])], false));
    assert_eq!(
        reject(&keys, 2, MAX_ROWS),
        Error::Invalid("container ordering")
    );
}
#[test]
fn malformed_runs_and_bitset_populations_cannot_escape_cardinality_or_row_bounds() {
    for pairs in [
        &[(65535, 1)][..],
        &[(4, 2), (6, 0)][..],
        &[(5, 0), (4, 0)][..],
    ] {
        let stored = wrap(&portable(&[runs(0, pairs)], true));
        let count = pairs.iter().map(|(_, n)| u64::from(*n) + 1).sum();
        assert_eq!(
            reject(&stored, count, MAX_ROWS),
            Error::Invalid("run ordering or endpoint")
        );
    }
    let mut stored = wrap(&portable(&[runs(0, &[(0, 3)])], true));
    stored[15..17].copy_from_slice(&0_u16.to_le_bytes());
    reseal(&mut stored);
    assert_eq!(
        reject(&stored, 4, 5),
        Error::Invalid("container cardinality")
    );
    let mut words = [0_u64; 1024];
    for i in 0..4097 {
        words[i / 64] |= 1 << (i % 64);
    }
    let stored = wrap(&portable(&[bitset(0, &words)], false));
    assert_eq!(
        reject(&stored, 4097, 4096),
        Error::Invalid("cardinality exceeds physical rows")
    );
    let mut changed = stored.clone();
    changed[24] ^= 1;
    reseal(&mut changed);
    assert_eq!(
        reject(&changed, 4097, 5000),
        Error::Invalid("container cardinality")
    );
    let mut changed = stored.clone();
    changed[24 + 8191] |= 0x80;
    reseal(&mut changed);
    assert_eq!(
        reject(&changed, 4097, 5000),
        Error::Invalid("physical ordinal")
    );
    let array_high = wrap(&portable(&[array(32768, &[0])], false));
    assert_eq!(
        reject(&array_high, 1, MAX_ROWS),
        Error::Invalid("physical ordinal")
    );
    let run_high = wrap(&portable(&[runs(32767, &[(65534, 1)])], true));
    assert_eq!(
        reject(&run_high, 2, MAX_ROWS),
        Error::Invalid("physical ordinal")
    );
}
#[test]
fn exact_work_one_less_and_every_checkpoint_preserve_the_original_typed_cause() {
    let mut words = [0_u64; 1024];
    for i in 0..4097 {
        words[i / 64] |= 1 << (i % 64);
    }
    let stored = wrap(&portable(
        &[array(0, &[1, 2]), runs(1, &[(2, 3)]), bitset(2, &words)],
        true,
    ));
    let frame = selected(&stored, 4103, MAX_ROWS);
    let mut checkpoints = 0;
    let view = admit(frame, Limits::default(), || {
        checkpoints += 1;
        Ok::<_, Infallible>(())
    })
    .unwrap();
    let work = view.work_steps();
    let exact = Limits {
        max_work_steps: work,
        ..Limits::default()
    };
    assert_eq!(admit(frame, exact, live).unwrap().work_steps(), work);
    assert_eq!(
        admit(
            frame,
            Limits {
                max_work_steps: work - 1,
                ..exact
            },
            live
        ),
        Err(Error::Limit("work"))
    );
    #[derive(Debug, Eq, PartialEq)]
    struct Cause(usize);
    for stop in 0..checkpoints {
        let mut now = 0;
        let (result, allocations) = measured(|| {
            admit(frame, Limits::default(), || {
                let at = now;
                now += 1;
                if at == stop { Err(Cause(stop)) } else { Ok(()) }
            })
        });
        assert_eq!(result, Err(Error::Interrupted(Cause(stop))));
        assert_eq!(allocations, 0);
        assert_eq!(now, stop + 1);
    }
}
#[test]
fn every_axis_narrows_and_arithmetic_extremes_refuse() {
    let stored = wrap(&portable(&[array(0, &[1, 2])], false));
    let frame = selected(&stored, 2, 3);
    let defaults = Limits::default();
    for limits in [
        Limits {
            max_stored_bytes: stored.len() - 1,
            ..defaults
        },
        Limits {
            max_containers: 0,
            ..defaults
        },
        Limits {
            max_cardinality: 1,
            ..defaults
        },
        Limits {
            max_physical_rows: 2,
            ..defaults
        },
        Limits {
            max_work_steps: 0,
            ..defaults
        },
    ] {
        assert!(matches!(admit(frame, limits, live), Err(Error::Limit(_))));
    }
    let exact = Limits {
        max_stored_bytes: stored.len(),
        max_containers: 1,
        max_cardinality: 2,
        max_physical_rows: 3,
        ..defaults
    };
    assert!(admit(frame, exact, live).is_ok());
    for limits in [
        Limits {
            max_stored_bytes: usize::MAX,
            ..defaults
        },
        Limits {
            max_containers: usize::MAX,
            ..defaults
        },
        Limits {
            max_cardinality: u64::MAX,
            ..defaults
        },
        Limits {
            max_physical_rows: u64::MAX,
            ..defaults
        },
        Limits {
            max_work_steps: u64::MAX,
            ..defaults
        },
    ] {
        assert_eq!(
            admit(frame, limits, live),
            Err(Error::Limit("limits widen profile"))
        );
    }
    let frame = SelectedFrame {
        declared_body_bytes: u64::MAX,
        ..frame
    };
    assert_eq!(
        admit(frame, defaults, live),
        Err(Error::Invalid("body length"))
    );
}
#[test]
fn hard_stored_cardinality_and_container_limits_have_real_exact_vectors() {
    let full = (0..4096).collect::<Vec<u16>>();
    let short = (0..3574).collect::<Vec<u16>>();
    let containers = (0..128)
        .map(|key| array(key, if key == 127 { &short } else { &full }))
        .collect::<Vec<_>>();
    let stored = wrap(&portable(&containers, false));
    assert_eq!(stored.len(), MAX_STORED_BYTES);
    let count = containers.iter().map(|c| c.cardinality as u64).sum();
    assert!(admit(selected(&stored, count, MAX_ROWS), Limits::default(), live).is_ok());
    let mut extra = stored.clone();
    extra.push(0);
    assert_eq!(
        reject(&extra, count, MAX_ROWS),
        Error::Limit("stored bytes")
    );
    let containers = (0..16)
        .map(|key| bitset(key, &[!0; 1024]))
        .collect::<Vec<_>>();
    let stored = wrap(&portable(&containers, false));
    assert_eq!(
        checked(&stored, MAX_CARDINALITY, MAX_CARDINALITY).cardinality(),
        MAX_CARDINALITY
    );
    let mut frame = selected(&stored, MAX_CARDINALITY + 1, MAX_ROWS);
    assert_eq!(
        admit(frame, Limits::default(), live),
        Err(Error::Limit("cardinality"))
    );
    frame.declared_cardinality = MAX_CARDINALITY;
    assert!(
        admit(
            frame,
            Limits {
                max_cardinality: MAX_CARDINALITY - 1,
                ..Limits::default()
            },
            live
        )
        .is_err()
    );
    let containers = (0..MAX_CONTAINERS as u16)
        .map(|key| array(key, &[0]))
        .collect::<Vec<_>>();
    let stored = wrap(&portable(&containers, false));
    let view = checked(&stored, MAX_CONTAINERS as u64, MAX_ROWS);
    assert_eq!(view.container_count(), MAX_CONTAINERS);
    assert_eq!(view.contains(32767 * 65536), Ok(true));
    assert!(matches!(
        admit(
            selected(&stored, MAX_CONTAINERS as u64, MAX_ROWS),
            Limits {
                max_containers: MAX_CONTAINERS - 1,
                ..Limits::default()
            },
            live
        ),
        Err(Error::Limit("containers"))
    ));
}
#[test]
fn worst_lookup_geometry_is_fixed_size_and_allocation_free() {
    assert!(std::mem::size_of::<Bitmap32<'_>>() <= 128);
    let pairs = (0..65535)
        .map(|value| (value as u16, 0))
        .collect::<Vec<_>>();
    let mut containers = Vec::with_capacity(MAX_CONTAINERS);
    containers.push(runs(0, &pairs));
    containers.extend((1..MAX_CONTAINERS as u16).map(|key| array(key, &[0])));
    let stored = wrap(&portable(&containers, true));
    let cardinality = 65535 + MAX_CONTAINERS as u64 - 1;
    let (result, allocations) = measured(|| {
        admit(
            selected(&stored, cardinality, MAX_ROWS),
            Limits::default(),
            live,
        )
    });
    assert_eq!(allocations, 0);
    let view = result.unwrap();
    for (ordinal, expected) in [
        (65534, Ok(true)),
        (65535, Ok(false)),
        (32767 * 65536, Ok(true)),
        (32767 * 65536 + 1, Ok(false)),
        (MAX_ROWS, Err(MembershipError::OutOfRange)),
        (u64::MAX, Err(MembershipError::OutOfRange)),
    ] {
        let (actual, allocations) = measured(|| view.contains(ordinal));
        assert_eq!(actual, expected);
        assert_eq!(allocations, 0);
    }
}

#[test]
fn independent_published_java_candidates_and_normalized_roundtrips_match() {
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-dv-bitmap32-v1/oracle.json"
    ))
    .unwrap();
    assert_eq!(
        oracle["schemaVersion"],
        "prisena-paimon-dv-bitmap32-reference-oracle-v1"
    );
    let variants = oracle["variants"].as_array().unwrap();
    assert_eq!(variants.len(), 11);
    let mut total_probes = 0;
    for variant in variants {
        assert_eq!(
            variant["storedFrameOrigin"],
            "observer-framed-candidate: BE length + BE Paimon magic + exact portable bytes + BE CRC32"
        );
        assert_eq!(variant["candidateFrameRead"]["inputFullyConsumed"], true);
        let cardinality = variant["cardinality"].as_u64().unwrap();
        let rows = variant["physicalRows"].as_u64().unwrap();
        assert_eq!(
            variant["candidateFrameRead"]["cardinality"].as_u64(),
            Some(cardinality)
        );
        let stored = hex(variant["storedFrameHex"].as_str().unwrap());
        assert_eq!(
            stored.len() as u64,
            variant["storedFrameBytes"].as_u64().unwrap()
        );
        assert_eq!(
            crc(&stored[4..stored.len() - 4]) as u64,
            variant["crc32Unsigned"].as_u64().unwrap()
        );
        let frame = SelectedFrame {
            declared_body_bytes: variant["declaredBodyLength"].as_u64().unwrap(),
            ..selected(&stored, cardinality, rows)
        };
        let (result, allocations) = measured(|| admit(frame, Limits::default(), live));
        assert_eq!(allocations, 0);
        let view = result.unwrap();
        assert_eq!(
            view.container_count() as u64,
            variant["roaringLayout"]["containerCount"].as_u64().unwrap()
        );
        assert_eq!(
            view.offsets.is_some(),
            variant["roaringLayout"]["offsetsPresent"]
                .as_bool()
                .unwrap()
        );
        for (index, kind) in variant["roaringLayout"]["containerKinds"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            let desc = view.descriptor(index).unwrap();
            let count = usize::from(le16(view.bytes, desc + 2).unwrap()) + 1;
            let observed = if view.is_run(index).unwrap() {
                "run"
            } else if count <= 4096 {
                "array"
            } else {
                "bitset"
            };
            assert_eq!(kind.as_str().unwrap(), observed);
        }
        let roundtrip = hex(variant["publicRoundtrip"]["storedFrameHex"]
            .as_str()
            .unwrap());
        let second = checked(&roundtrip, cardinality, rows);
        for probe in variant["probes"].as_array().unwrap() {
            let ordinal = probe["ordinal"].as_u64().unwrap();
            let expected = probe["deleted"].as_bool().unwrap();
            let (actual, allocations) = measured(|| view.contains(ordinal));
            assert_eq!(allocations, 0);
            assert_eq!(actual, Ok(expected), "{} at{ordinal}", variant["id"]);
            assert_eq!(second.contains(ordinal), Ok(expected));
            total_probes += 1;
        }
        assert_eq!(view.contains(rows), Err(MembershipError::OutOfRange));
        // Every prefix of every independently produced candidate refuses;
        // the declared full body is retained rather than shortened with it.
        for end in 0..stored.len() {
            let truncated = SelectedFrame {
                stored: &stored[..end],
                ..frame
            };
            let (result, allocations) = measured(|| admit(truncated, Limits::default(), live));
            assert!(result.is_err());
            assert_eq!(allocations, 0);
        }
    }
    assert!(total_probes >= 60);
}

#[test]
fn prefix_geometry_matches_official_frames_without_granting_admission() {
    let oracle: serde_json::Value = serde_json::from_str(include_str!(
        "../../../test-data/paimon-pk-oracle-v1/oracle.json"
    ))
    .unwrap();
    // The existing independent Java record supplies exact original frame bytes.
    let vectors = oracle["deletionVectors"].as_array().unwrap();
    assert_eq!(vectors.len(), 2);
    for vector in vectors {
        let stored = hex(vector["originalStoredFrameHex"].as_str().unwrap());
        let prefix = stored[..8].try_into().unwrap();
        let declared = vector["declaredLength"].as_u64().unwrap();
        let count = vector["declaredCardinality"].as_u64().unwrap();
        let (geometry, allocations) = measured(|| inspect_bitmap32_prefix(prefix, declared));
        assert_eq!(allocations, 0);
        assert_eq!(geometry, Ok(stored.len()));
        let frame = SelectedFrame {
            stored: &stored[..8],
            declared_body_bytes: declared,
            declared_cardinality: count,
            index_version: 1,
            physical_rows: MAX_ROWS,
        };
        assert_eq!(
            admit(frame, Limits::default(), live),
            Err(Error::Invalid("exact stored span"))
        );
        let mut changed = stored.clone();
        let end = changed.len() - 1;
        changed[end] ^= 1;
        assert_eq!(inspect_bitmap32_prefix(prefix, declared), Ok(changed.len()));
        assert_eq!(
            admit(selected(&changed, count, MAX_ROWS), Limits::default(), live),
            Err(Error::Invalid("checksum"))
        );
    }
}

#[test]
fn prefix_geometry_checks_signed_length_declaration_and_encoding_before_span() {
    fn prefix(length: u32, magic: u32) -> [u8; 8] {
        let mut prefix = [0; 8];
        prefix[..4].copy_from_slice(&length.to_be_bytes());
        prefix[4..].copy_from_slice(&magic.to_be_bytes());
        prefix
    }
    for length in [4, 22, 24, i32::MAX as u32] {
        let prefix = prefix(length, MAGIC);
        assert_eq!(
            inspect_bitmap32_prefix(&prefix, u64::from(length)),
            Ok(length as usize + 8)
        );
        assert_eq!(
            inspect_bitmap32_prefix(&prefix, u64::from(length) + 1),
            Err(Error::Invalid("body length"))
        );
    }
    for length in [0, 1, 3, 0x8000_0000, u32::MAX] {
        assert_eq!(
            inspect_bitmap32_prefix(&prefix(length, MAGIC), u64::from(length)),
            Err(Error::Invalid("body length"))
        );
    }
    for magic in [0, 1, 1681511377_u32.swap_bytes(), MAGIC.swap_bytes()] {
        assert_eq!(
            inspect_bitmap32_prefix(&prefix(22, magic), 22),
            Err(Error::Unsupported("Bitmap32 magic"))
        );
    }
    assert_eq!(
        inspect_bitmap32_prefix(&prefix(4, MAGIC), u64::MAX),
        Err(Error::Invalid("body length"))
    );
}
