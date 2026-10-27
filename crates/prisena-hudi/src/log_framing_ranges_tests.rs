use super::*;
use crate::log_framing as whole;
use crate::requested_layout::{measure, measure_with_failure};
use std::cell::Cell;
const REAL: &[u8] = include_bytes!("../checks/log_framing/fixtures/09.hudi-log");
const SOURCES: [&[u8]; 11] = [
    include_bytes!("../checks/log_framing/fixtures/00.hudi-log"),
    include_bytes!("../checks/log_framing/fixtures/01.hudi-log"),
    include_bytes!("../checks/log_framing/fixtures/02.hudi-log"),
    include_bytes!("../checks/log_framing/fixtures/03.hudi-log"),
    include_bytes!("../checks/log_framing/fixtures/04.hudi-log"),
    include_bytes!("../checks/log_framing/fixtures/05.hudi-log"),
    include_bytes!("../checks/log_framing/fixtures/06.hudi-log"),
    include_bytes!("../checks/log_framing/fixtures/07.hudi-log"),
    include_bytes!("../checks/log_framing/fixtures/08.hudi-log"),
    REAL,
    include_bytes!("../checks/log_framing/fixtures/10.hudi-log"),
];
fn oracle(bytes: &[u8]) -> Vec<whole::Frame<'_>> {
    let mut frames = Vec::new();
    whole::visit(
        bytes,
        &whole::Limits::default(),
        || Ok::<_, ()>(()),
        |f| {
            frames.push(f);
            Ok(())
        },
    )
    .unwrap();
    frames
}
fn safe_capture(bytes: &[u8], limits: &Limits, usage: &Usage) -> Result<OwnedMetadata, Error<()>> {
    let forbidden = oracle(bytes)
        .iter()
        .map(|f| f.content().range())
        .collect::<Vec<_>>();
    capture(
        bytes.len(),
        limits,
        usage,
        |offset, out| {
            let range = offset..offset + out.len();
            assert!(
                forbidden
                    .iter()
                    .all(|b| range.end <= b.start || range.start >= b.end),
                "ANY opaque body read is refused by this test source"
            );
            out.copy_from_slice(&bytes[range]);
            Ok(())
        },
        || Ok(()),
    )
}
fn wire() -> Vec<u8> {
    // Independent literal Java format1 construction, not a production decoder.
    let mut body = Vec::new();
    body.extend(1u32.to_be_bytes());
    body.extend(5u32.to_be_bytes());
    body.extend(1u32.to_be_bytes());
    body.extend(2u32.to_be_bytes());
    body.extend(2u32.to_be_bytes());
    body.extend(b"{}");
    body.extend(4u64.to_be_bytes());
    body.extend(b"DATA");
    body.extend(0u32.to_be_bytes());
    let length = body.len() as u64 + 8;
    let mut out = b"#HUDI#".to_vec();
    out.extend(length.to_be_bytes());
    out.extend(body);
    out.extend((length + 6).to_be_bytes());
    out
}
#[test]
fn all_eleven_real_sources_match_whole_metadata_and_explicitly_never_read_body() {
    let usage = Usage::default();
    for bytes in SOURCES {
        let expected = oracle(bytes);
        let got = safe_capture(bytes, &Limits::default(), &usage).unwrap();
        assert_eq!(got.frames(), expected.len());
        assert_eq!(got.file_extent(), bytes.len());
        for (ordinal, frame) in expected.iter().enumerate() {
            let value = got.frame(ordinal).unwrap();
            assert_eq!(value.ordinal(), ordinal);
            assert_eq!(value.block_type(), frame.block_type());
            assert_eq!(value.wire_range(), frame.wire().range());
            assert_eq!(value.header_range(), frame.header_wire().range());
            assert_eq!(value.content_range(), frame.content().range());
            assert_eq!(value.footer_range(), frame.footer_wire().range());
            let headers = value.headers().collect::<Vec<_>>();
            for (a, b) in headers.iter().zip(frame.headers()) {
                assert_eq!(a.key(), b.key());
                assert_eq!(a.wire_range(), b.wire().range());
                assert_eq!(a.value_range(), b.value().range());
                assert_eq!(a.bytes(), b.value().bytes());
            }
            assert_eq!(headers.len(), frame.headers().len());
            let (range, data) = value.captured_prefix();
            assert_eq!(data, &bytes[range]);
            let (range, data) = value.captured_trailer();
            assert_eq!(data, &bytes[range]);
        }
    }
    let s = usage.snapshot();
    assert_eq!(s.attempted_files, 11);
    assert_eq!(s.requested_bytes, s.successful_metadata_bytes);
    assert_eq!(s.failed_reads_with_unknown_partial_delivery, 0);
}
#[test]
fn real_type5_schema_has_original_span_and_owned_2906_bytes_only() {
    let usage = Usage::default();
    let out = safe_capture(REAL, &Limits::default(), &usage).unwrap();
    let f = out.frame(0).unwrap();
    assert_eq!(f.content_range(), 2973..11856);
    let h = f.headers().find(|h| h.key() == HeaderKey::Schema).unwrap();
    assert_eq!(h.value_range(), 59..2965);
    assert_eq!(h.bytes(), &REAL[59..2965]);
    assert_eq!(h.bytes().len(), 2906);
    let s = usage.snapshot();
    assert_eq!(s.exact_read_calls, 14);
    assert_eq!(s.requested_bytes, 2985);
    assert_eq!(s.successful_metadata_bytes, 2985);
    assert_eq!(
        out.bytes.len(),
        2985,
        "no holes, dummy body or whole-log Vec length"
    );
    let mut trace = Vec::new();
    capture(
        REAL.len(),
        &Limits::default(),
        &Usage::default(),
        |offset, dst| {
            assert!(offset + dst.len() <= 2973 || offset >= 11856);
            trace.push((offset, dst.len()));
            dst.copy_from_slice(&REAL[offset..offset + dst.len()]);
            Ok::<_, ()>(())
        },
        || Ok(()),
    )
    .unwrap();
    assert_eq!(
        trace,
        [
            (0, 6),
            (6, 8),
            (14, 4),
            (18, 4),
            (22, 4),
            (26, 4),
            (30, 4),
            (34, 17),
            (51, 4),
            (55, 4),
            (59, 2906),
            (2965, 8),
            (11856, 4),
            (11860, 8)
        ]
    );
    let fixed = [
        trace[0].1,
        trace[1].1,
        trace[2].1,
        trace[3].1,
        trace[4].1,
        trace[11].1,
        trace[12].1,
        trace[13].1,
    ];
    assert_eq!(fixed, FIXED_FIELD_BYTES);
    assert_eq!(fixed.iter().sum::<usize>(), 46);
    assert_eq!(f.header_range().len(), 2943);
    assert_eq!(46 + (2943 - 4), 2985);
    assert_eq!(OUTSIDE_HEADER_MAP_BYTES, 46 - 4);

    assert!(out.bytes.len() < REAL.len());
}
#[test]
fn body_mutation_does_not_change_metadata_but_w_must_revalidate_actual_content() {
    let mut changed = REAL.to_vec();
    changed[3000] ^= 0xff;
    let a = safe_capture(REAL, &Limits::default(), &Usage::default()).unwrap();
    let b = safe_capture(&changed, &Limits::default(), &Usage::default()).unwrap();
    assert_eq!(a.bytes, b.bytes);
    assert_eq!(a.frames, b.frames);
    // This equality deliberately is NOT a row/schema/Parquet/whole-source proof.
    assert_ne!(REAL, &changed[..]);
}
#[test]
fn multiple_frames_keep_original_offsets_without_sparse_spans_or_body_aliases() {
    let one = wire();
    let mut source = one.clone();
    source.extend(&one);
    let usage = Usage::default();
    let out = safe_capture(&source, &Limits::default(), &usage).unwrap();
    assert_eq!(out.frames(), 2);
    assert_eq!(out.frame(1).unwrap().wire_range(), one.len()..2 * one.len());
    let h = out.frame(1).unwrap().headers().next().unwrap();
    assert_eq!(h.bytes(), b"{}");
    assert!(h.value_range().start > one.len());
    assert_eq!(out.bytes.len(), source.len() - 8);
    assert_eq!(usage.snapshot().declared_content_bytes, 8);
}
#[test]
fn corrupt_last_frame_or_eof_never_returns_a_partial_owned_result() {
    let one = wire();
    let mut source = one.clone();
    source.extend(&one);
    let n = source.len();
    source[n - 1] ^= 1;
    let usage = Usage::default();
    let out = capture(
        source.len(),
        &Limits::default(),
        &usage,
        |offset, dst| {
            dst.copy_from_slice(&source[offset..offset + dst.len()]);
            Ok::<_, ()>(())
        },
        || Ok(()),
    );
    assert!(matches!(
        out,
        Err(Error::Framing(whole::Error::Invalid {
            failure: whole::Failure::ReverseLength,
            ..
        }))
    ));
    assert!(
        usage.snapshot().successful_metadata_bytes > 0,
        "failed attempt remains charged; collected first frame was destroyed"
    );
    for cut in 1..one.len() {
        let source = &one[..cut];
        let usage = Usage::default();
        assert!(
            capture(
                source.len(),
                &Limits::default(),
                &usage,
                |offset, dst| {
                    dst.copy_from_slice(&source[offset..offset + dst.len()]);
                    Ok::<_, ()>(())
                },
                || Ok(())
            )
            .is_err()
        );
    }
}
#[test]
fn malformed_magic_length_version_key_utf8_footer_and_reverse_use_shared_grammar() {
    let original = wire();
    let mut all = Vec::new();
    for (at, value) in [(0, b'?'), (17, 2), (25, 10), (29, 99), (34, 0xff)] {
        let mut m = original.clone();
        m[at] = value;
        all.push(m);
    }
    let mut m = original.clone();
    m[6..14].copy_from_slice(&31u64.to_be_bytes());
    all.push(m);
    let mut m = original.clone();
    let n = m.len();
    m[n - 12..n - 8].copy_from_slice(&1u32.to_be_bytes());
    all.push(m);
    for bytes in all {
        let expected =
            whole::measure(&bytes, &whole::Limits::default(), || Ok::<_, ()>(())).unwrap_err();
        let actual = capture(
            bytes.len(),
            &Limits::default(),
            &Usage::default(),
            |offset, dst| {
                dst.copy_from_slice(&bytes[offset..offset + dst.len()]);
                Ok::<_, ()>(())
            },
            || Ok(()),
        )
        .unwrap_err();
        let Error::Framing(actual) = actual else {
            panic!("must be the same core framing rejection")
        };
        assert_eq!(format!("{actual:?}"), format!("{expected:?}"));
    }
}
#[test]
fn quote_is_allocation_free_two_owned_reservations_fit_and_each_failure_drains() {
    let (q, observed) =
        measure_with_failure(1, || storage_quote(REAL.len(), &Limits::default()).unwrap());
    assert_eq!(observed.requests, 0);
    assert_eq!(
        q.peak_requested_bytes,
        q.metadata_slots_bytes + q.frame_slots_bytes
    );
    let forbidden = oracle(REAL)
        .iter()
        .map(|f| f.content().range())
        .collect::<Vec<_>>();
    let usage = Usage::default();
    let read = |offset: usize, dst: &mut [u8]| {
        assert!(
            forbidden
                .iter()
                .all(|b| offset + dst.len() <= b.start || offset >= b.end)
        );
        dst.copy_from_slice(&REAL[offset..offset + dst.len()]);
        Ok::<_, ()>(())
    };
    let (result, observed) =
        measure(|| capture(REAL.len(), &Limits::default(), &usage, read, || Ok(())));
    let out = result.unwrap();
    assert_eq!(observed.requests, 2);
    assert_eq!(observed.reallocations, 0);
    assert_eq!(Some(observed.live), out.retained_heap_bytes());
    assert!(
        observed.requested <= q.peak_requested_bytes && observed.peak <= q.peak_requested_bytes
    );
    drop(out);
    for fail in 1..=2 {
        let usage = Usage::default();
        let (result, profile) = measure_with_failure(fail, || {
            capture(
                REAL.len(),
                &Limits::default(),
                &usage,
                |_, _| Ok::<_, ()>(()),
                || Ok(()),
            )
        });
        assert!(matches!(result, Err(Error::Allocation)));
        assert_eq!(profile.live, 0);
        assert_eq!(profile.requests, fail);
        assert_eq!(profile.reallocations, 0);
        assert_eq!(usage.snapshot().exact_read_calls, 0);
    }
}
#[test]
fn cumulative_limits_do_not_reset_after_success_failure_or_a_later_file() {
    let nested_usage = Usage::default();
    let nested = Cell::new(false);
    let source = wire();
    capture(
        source.len(),
        &Limits::default(),
        &nested_usage,
        |offset, dst| {
            dst.copy_from_slice(&source[offset..offset + dst.len()]);
            Ok::<_, ()>(())
        },
        || {
            if !nested.replace(true) {
                assert!(matches!(
                    capture(
                        source.len(),
                        &Limits::default(),
                        &nested_usage,
                        |_, _| panic!("nested source forbidden"),
                        || Ok::<_, ()>(())
                    ),
                    Err(Error::Busy)
                ));
            }
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(nested_usage.snapshot().attempted_files, 1);
    safe_capture(&source, &Limits::default(), &nested_usage).unwrap();
    assert_eq!(
        nested_usage.snapshot().attempted_files,
        2,
        "producer guard resets after complete cleanup"
    );
    let source = wire();
    let usage = Usage::default();
    let limits = Limits {
        files: 1,
        ..Limits::default()
    };
    safe_capture(&source, &limits, &usage).unwrap();
    assert!(matches!(
        safe_capture(&source, &limits, &usage),
        Err(Error::Limit(Axis::Files))
    ));
    let usage = Usage::default();
    let limits = Limits {
        total_frames: 1,
        ..Limits::default()
    };
    safe_capture(&source, &limits, &usage).unwrap();
    assert!(matches!(
        safe_capture(&source, &limits, &usage),
        Err(Error::Limit(Axis::Frames))
    ));
    let usage = Usage::default();
    let limits = Limits {
        requested_bytes: 1,
        ..Limits::default()
    };
    assert!(
        capture(
            source.len(),
            &limits,
            &usage,
            |_, _| panic!("no request passes full byte cap"),
            || Ok::<_, ()>(())
        )
        .is_err()
    );
    assert_eq!(usage.snapshot().exact_read_calls, 0);
    let usage = Usage::default();
    let error = Box::new(1);
    let mut slot = Some(error);
    let e = capture(
        source.len(),
        &Limits::default(),
        &usage,
        |_, _| Err(slot.take().unwrap()),
        || Ok(()),
    )
    .unwrap_err();
    assert!(matches!(e, Error::Source(_)));
    assert_eq!(usage.snapshot().attempted_files, 1);
    assert_eq!(usage.snapshot().requested_bytes, 6);
    assert_eq!(
        usage.snapshot().failed_reads_with_unknown_partial_delivery,
        1
    );
}
#[test]
fn every_exact_callback_error_moves_original_e_and_partial_delivery_stays_unknown() {
    let usage = Usage::default();
    safe_capture(REAL, &Limits::default(), &usage).unwrap();
    let calls = usage.snapshot().exact_read_calls;
    for stop in 0..calls {
        let original = Box::new(stop);
        let ptr = original.as_ref() as *const usize;
        let mut slot = Some(original);
        let count = Cell::new(0usize);
        let usage = Usage::default();
        let (result, profile) = measure(|| {
            capture(
                REAL.len(),
                &Limits::default(),
                &usage,
                |offset, dst| {
                    let at = count.get();
                    count.set(at + 1);
                    if at == stop {
                        dst[0] = REAL[offset];
                        Err(slot.take().unwrap())
                    } else {
                        dst.copy_from_slice(&REAL[offset..offset + dst.len()]);
                        Ok(())
                    }
                },
                || Ok(()),
            )
        });
        let Error::Source(returned) = result.unwrap_err() else {
            panic!("source E alternative")
        };
        assert_eq!(returned.as_ref() as *const usize, ptr);
        assert_eq!(count.get(), stop + 1);
        assert_eq!(profile.live, 0);
        assert_eq!(profile.reallocations, 0);
        let s = usage.snapshot();
        assert_eq!(s.failed_reads_with_unknown_partial_delivery, 1);
        assert!(
            s.requested_bytes > s.successful_metadata_bytes,
            "do not report the failed callback prefix as zero actual delivery"
        );
    }
}
#[test]
fn every_checkpoint_failure_preserves_original_e_and_stops_source_calls() {
    let checks = Cell::new(0usize);
    capture(
        REAL.len(),
        &Limits::default(),
        &Usage::default(),
        |offset, dst| {
            dst.copy_from_slice(&REAL[offset..offset + dst.len()]);
            Ok::<_, Box<usize>>(())
        },
        || {
            checks.set(checks.get() + 1);
            Ok(())
        },
    )
    .unwrap();
    for stop in 0..checks.get() {
        let original = Box::new(stop);
        let ptr = original.as_ref() as *const usize;
        let mut slot = Some(original);
        let n = Cell::new(0usize);
        let usage = Usage::default();
        let (result, profile) = measure(|| {
            capture(
                REAL.len(),
                &Limits::default(),
                &usage,
                |offset, dst| {
                    dst.copy_from_slice(&REAL[offset..offset + dst.len()]);
                    Ok(())
                },
                || {
                    let at = n.get();
                    n.set(at + 1);
                    if at == stop {
                        Err(slot.take().unwrap())
                    } else {
                        Ok(())
                    }
                },
            )
        });
        let Error::Interrupted(returned) = result.unwrap_err() else {
            panic!("checkpoint E alternative")
        };
        assert_eq!(returned.as_ref() as *const usize, ptr);
        assert_eq!(n.get(), stop + 1);
        assert_eq!(profile.live, 0);
        assert_eq!(profile.reallocations, 0);
    }
}
#[test]
fn whole_byte_visit_stays_zero_heap_under_failure_at_first_allocation() {
    let (result, profile) = measure_with_failure(1, || {
        whole::visit(
            REAL,
            &whole::Limits::default(),
            || Ok::<_, ()>(()),
            |_| Ok(()),
        )
    });
    assert!(result.is_ok());
    assert_eq!(
        (profile.requests, profile.reallocations, profile.live),
        (0, 0, 0)
    );
}
#[test]
fn original_metadata_read_bytes_and_charged_work_one_less_refuse() {
    let usage = Usage::default();
    safe_capture(REAL, &Limits::default(), &usage).unwrap();
    let s = usage.snapshot();
    for limits in [
        Limits {
            requests: s.exact_read_calls - 1,
            ..Limits::default()
        },
        Limits {
            requested_bytes: s.requested_bytes - 1,
            ..Limits::default()
        },
        Limits {
            work_steps: s.charged_work_steps - 1,
            ..Limits::default()
        },
        Limits {
            total_header_bytes: s.charged_header_bytes - 1,
            ..Limits::default()
        },
        Limits {
            total_header_entries: s.charged_header_entries - 1,
            ..Limits::default()
        },
        Limits {
            total_content_extent: s.declared_content_bytes - 1,
            ..Limits::default()
        },
        Limits {
            total_extent: REAL.len() - 1,
            ..Limits::default()
        },
    ] {
        assert!(safe_capture(REAL, &limits, &Usage::default()).is_err());
    }
    let exact = Limits {
        requests: s.exact_read_calls,
        requested_bytes: s.requested_bytes,
        work_steps: s.charged_work_steps,
        total_header_bytes: s.charged_header_bytes,
        total_header_entries: s.charged_header_entries,
        total_content_extent: s.declared_content_bytes,
        total_extent: REAL.len(),
        files: 1,
        total_frames: 1,
        ..Limits::default()
    };
    assert!(safe_capture(REAL, &exact, &Usage::default()).is_ok());
    assert!(matches!(
        storage_quote(
            REAL.len(),
            &Limits {
                requests: MAX_REQUESTS + 1,
                ..Limits::default()
            }
        ),
        Err(Error::Policy)
    ));
}
#[test]
fn actual_joint_128_frame_1024_header_4096_read_136448_byte_boundary_is_finite() {
    // Independent wire writer: exact MAX header bytes, all1024 values nonempty,
    // and one opaque byte in each frame. This reaches BOTH derived read maxima.
    let mut source = Vec::new();
    for frame in 0..128 {
        let headers = if frame < 113 {
            9
        } else if frame == 113 {
            7
        } else {
            0
        };
        let mut body = Vec::new();
        body.extend(1u32.to_be_bytes());
        body.extend(5u32.to_be_bytes());
        body.extend((headers as u32).to_be_bytes());
        for key in 0..headers {
            let n = if key == 0 && frame < 3 {
                32768
            } else if key == 0 && frame == 3 {
                23044
            } else {
                1
            };
            body.extend((key as u32).to_be_bytes());
            body.extend((n as u32).to_be_bytes());
            body.extend(std::iter::repeat_n(b'a', n));
        }
        body.extend(1u64.to_be_bytes());
        body.push(0xff);
        body.extend(0u32.to_be_bytes());
        let length = body.len() as u64 + 8;
        source.extend(b"#HUDI#");
        source.extend(length.to_be_bytes());
        source.extend(body);
        source.extend((length + 6).to_be_bytes());
    }
    let usage = Usage::default();
    let result = safe_capture(&source, &Limits::default(), &usage).unwrap();
    let s = usage.snapshot();
    assert_eq!(result.frames(), 128);
    assert_eq!(s.charged_header_entries, 1024);
    assert_eq!(s.charged_header_bytes, 128 * 1024);
    assert_eq!(s.exact_read_calls, MAX_REQUESTS);
    assert_eq!(s.requested_bytes, MAX_METADATA_BYTES);
    assert_eq!(s.successful_metadata_bytes, MAX_METADATA_BYTES);
    assert_eq!(result.bytes.len(), MAX_METADATA_BYTES);
    assert_eq!(s.declared_content_bytes, 128);
    assert_eq!(source.len(), MAX_METADATA_BYTES + 128);
    for limits in [
        Limits {
            requests: MAX_REQUESTS - 1,
            ..Limits::default()
        },
        Limits {
            requested_bytes: MAX_METADATA_BYTES - 1,
            ..Limits::default()
        },
        Limits {
            total_frames: 127,
            ..Limits::default()
        },
        Limits {
            total_header_entries: 1023,
            ..Limits::default()
        },
        Limits {
            total_header_bytes: 128 * 1024 - 1,
            ..Limits::default()
        },
    ] {
        assert!(safe_capture(&source, &limits, &Usage::default()).is_err());
    }
}
