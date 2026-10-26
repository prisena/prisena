include!("gzip_fixture_sources.rs");
use super::*;
use crate::adversarial::count_allocations;
use parquet::basic::Compression;
use parquet::compression::{CodecOptions, create_codec};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Stop(usize);
#[derive(Default)]
struct Control {
    checks: usize,
    stop: Option<usize>,
}
impl PhysicalControl for Control {
    type Error = Stop;
    type Permit = ();
    fn checkpoint(&mut self) -> std::result::Result<(), Stop> {
        let n = self.checks;
        self.checks += 1;
        if self.stop == Some(n) {
            Err(Stop(n))
        } else {
            Ok(())
        }
    }
    fn reserve(&mut self, _: u64) -> std::result::Result<(), Stop> {
        panic!("codec must use the caller's paid output")
    }
}
fn encoded(input: &[u8]) -> Vec<u8> {
    let mut codec = create_codec(
        Compression::GZIP(Default::default()),
        &CodecOptions::default(),
    )
    .unwrap()
    .unwrap();
    let mut out = Vec::new();
    codec.compress(input, &mut out).unwrap();
    out
}
fn decode(input: &[u8], out: &mut [u8], work: &mut Work, c: &mut Control) -> Result<(), Control> {
    preflight(input, out.len(), work, c)?.inflate(out, work, c)
}
#[test]
fn all23_inventoried_v6_cow_page_streams_decode_without_heap() {
    assert_eq!(FIXTURES.len(), 23);
    for (source, expected) in FIXTURES {
        let mut out = vec![0; expected.len()];
        let mut work = Work::new(PhysicalLimits::default().max_work_steps);
        let mut c = Control::default();
        let (result, alloc) = count_allocations(|| decode(source, &mut out, &mut work, &mut c));
        result.unwrap();
        assert_eq!(&out, expected);
        assert_eq!(alloc.calls, 0);
        assert!(work.steps() > source.len() + expected.len());
    }
}
#[test]
fn gzip_empty_and_input_output_quantum_boundaries_match_trusted_writer() {
    for n in [0, 1, 65535, 65536, 65537, 2 * 65536, 2 * 65536 + 17] {
        for repeated in [false, true] {
            let mut seed = 7u32;
            let input = (0..n)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    if repeated { 42 } else { seed as u8 }
                })
                .collect::<Vec<_>>();
            let compressed = encoded(&input);
            let mut out = vec![0; n];
            decode(
                &compressed,
                &mut out,
                &mut Work::new(PhysicalLimits::default().max_work_steps),
                &mut Control::default(),
            )
            .unwrap();
            assert_eq!(out, input);
        }
    }
}
fn with_options(original: &[u8]) -> Vec<u8> {
    let mut out = original[..10].to_vec();
    out[3] = 0x1f; // TEXT/EXTRA/NAME/COMMENT/HCRC
    out.extend_from_slice(&[3, 0, 255, 0, 254]);
    out.extend_from_slice(b"name\0comment\0");
    let crc = crc32fast::hash(&out) as u16;
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&original[10..]);
    out
}
#[test]
fn optional_header_fields_and_header_crc_are_bounded_original_bytes() {
    let source = encoded(b"hello");
    let mut options = with_options(&source);
    let mut out = [0; 5];
    decode(
        &options,
        &mut out,
        &mut Work::new(100000),
        &mut Control::default(),
    )
    .unwrap();
    assert_eq!(&out, b"hello");
    let checksum = options.len() - (source.len() - 10) - 2;
    options[checksum] ^= 1;
    assert!(matches!(
        preflight(&options, 5, &mut Work::new(100000), &mut Control::default()),
        Err(PhysicalError::Invalid("gzip-header-crc"))
    ));
    for index in [0, 1, 2] {
        let mut bad = source.clone();
        bad[index] ^= 255;
        assert!(preflight(&bad, 5, &mut Work::new(100000), &mut Control::default()).is_err());
    }
    for flag in [0x20, 0x40, 0x80] {
        let mut bad = source.clone();
        bad[3] |= flag;
        assert!(matches!(
            preflight(&bad, 5, &mut Work::new(100000), &mut Control::default()),
            Err(PhysicalError::Invalid("gzip-header"))
        ));
    }
}
#[test]
fn truncated_trailing_concatenated_checksum_and_size_fail_closed() {
    let source = encoded(b"hello");
    for n in 0..source.len() {
        let mut out = [0; 5];
        assert!(
            decode(
                &source[..n],
                &mut out,
                &mut Work::new(100000),
                &mut Control::default()
            )
            .is_err(),
            "prefix{n}"
        );
    }
    let mut crc = source.clone();
    let n = crc.len();
    crc[n - 8] ^= 1;
    assert!(matches!(
        decode(
            &crc,
            &mut [0; 5],
            &mut Work::new(100000),
            &mut Control::default()
        ),
        Err(PhysicalError::Invalid("gzip-crc"))
    ));
    let mut size = source.clone();
    size[n - 4] ^= 1;
    let (result, a) =
        count_allocations(|| preflight(&size, 5, &mut Work::new(100000), &mut Control::default()));
    assert!(matches!(
        result,
        Err(PhysicalError::Invalid("gzip-output-size"))
    ));
    assert_eq!(a.calls, 0);
    let mut concatenated = source.clone();
    concatenated.extend_from_slice(&source);
    assert!(matches!(
        decode(
            &concatenated,
            &mut [0; 5],
            &mut Work::new(100000),
            &mut Control::default()
        ),
        Err(PhysicalError::Unsupported("gzip-multiple-members"))
    ));
    for pad in 1..=16 {
        let mut trailing = source[..n - 8].to_vec();
        trailing.extend(std::iter::repeat_n(0, pad));
        trailing.extend_from_slice(&source[n - 8..]);
        assert!(
            decode(
                &trailing,
                &mut [0; 5],
                &mut Work::new(100000),
                &mut Control::default()
            )
            .is_err(),
            "padding{pad}"
        );
    }
    let mut short = source.clone();
    short[n - 4..].copy_from_slice(&4u32.to_le_bytes());
    assert!(
        decode(
            &short,
            &mut [0; 4],
            &mut Work::new(100000),
            &mut Control::default()
        )
        .is_err()
    );
    let mut long = source.clone();
    long[n - 4..].copy_from_slice(&6u32.to_le_bytes());
    assert!(
        decode(
            &long,
            &mut [0; 6],
            &mut Work::new(100000),
            &mut Control::default()
        )
        .is_err()
    );
}
#[test]
fn gzip_page_and_exact_work_limits_precede_corresponding_work() {
    let source = encoded(&vec![42; 131072]);
    let mut out = vec![0; 131072];
    let mut work = Work::new(PhysicalLimits::default().max_work_steps);
    decode(&source, &mut out, &mut work, &mut Control::default()).unwrap();
    let exact = work.steps();
    decode(
        &source,
        &mut out,
        &mut Work::new(exact),
        &mut Control::default(),
    )
    .unwrap();
    let (r, a) = count_allocations(|| {
        decode(
            &source,
            &mut out,
            &mut Work::new(exact - 1),
            &mut Control::default(),
        )
    });
    assert!(matches!(r, Err(PhysicalError::Limit("work"))));
    assert_eq!(a.calls, 0);
    let max = PhysicalLimits::default().max_page_bytes;
    assert!(matches!(
        preflight(
            &source,
            max + 1,
            &mut Work::new(usize::MAX),
            &mut Control::default()
        ),
        Err(PhysicalError::Limit("gzip-page-bytes"))
    ));
    let oversized = vec![0; max + 1];
    assert!(matches!(
        preflight(
            &oversized,
            0,
            &mut Work::new(usize::MAX),
            &mut Control::default()
        ),
        Err(PhysicalError::Limit("gzip-page-bytes"))
    ));
    let mut bad = source[..10].to_vec();
    bad[3] = 8;
    bad.extend(std::iter::repeat_n(1, 128 * 1024));
    bad.extend_from_slice(&source[source.len() - 8..]);
    assert!(matches!(
        preflight(
            &bad,
            out.len(),
            &mut Work::new(1024),
            &mut Control::default()
        ),
        Err(PhysicalError::Limit("work"))
    ));
}
#[test]
fn every_codec_cancellation_prefix_preserves_the_original_failure() {
    let source = encoded(&vec![42; 3 * 65536]);
    let mut out = vec![0; 3 * 65536];
    let mut good = Control::default();
    decode(
        &source,
        &mut out,
        &mut Work::new(PhysicalLimits::default().max_work_steps),
        &mut good,
    )
    .unwrap();
    for stop in 0..good.checks {
        let mut c = Control {
            checks: 0,
            stop: Some(stop),
        };
        let r = decode(
            &source,
            &mut out,
            &mut Work::new(PhysicalLimits::default().max_work_steps),
            &mut c,
        );
        assert_eq!(r.unwrap_err().into_interrupted(), Some(Stop(stop)));
    }
}

#[test]
fn optional_empty_fields_and_missing_terminators_fail_in_their_closed_bounds() {
    let source = encoded(b"hello");
    let mut empty = source[..10].to_vec();
    empty[3] = 0x1c;
    empty.extend_from_slice(&[0, 0, 0, 0]);
    empty.extend_from_slice(&source[10..]);
    let mut out = [0; 5];
    decode(
        &empty,
        &mut out,
        &mut Work::new(100000),
        &mut Control::default(),
    )
    .unwrap();
    assert_eq!(&out, b"hello");
    let mut extra = source[..10].to_vec();
    extra[3] = 4;
    extra.extend_from_slice(&[255, 255]);
    extra.extend_from_slice(&source[source.len() - 8..]);
    assert!(matches!(
        preflight(&extra, 5, &mut Work::new(100000), &mut Control::default()),
        Err(PhysicalError::Invalid("gzip-header"))
    ));
    for flags in [8, 16] {
        let mut text = source[..10].to_vec();
        text[3] = flags;
        text.extend(std::iter::repeat_n(1, 2048));
        text.extend_from_slice(&source[source.len() - 8..]);
        assert!(matches!(
            preflight(&text, 5, &mut Work::new(100000), &mut Control::default()),
            Err(PhysicalError::Invalid("gzip-header"))
        ));
    }
}
#[test]
fn high_ratio_extra_output_cannot_grow_the_fixed_destination() {
    let max = PhysicalLimits::default().max_page_bytes;
    let mut source = encoded(&vec![42; max + 1]);
    let n = source.len();
    source[n - 4..].copy_from_slice(&(max as u32).to_le_bytes());
    let mut output = vec![0; max];
    let (result, heap) = count_allocations(|| {
        decode(
            &source,
            &mut output,
            &mut Work::new(PhysicalLimits::default().max_work_steps),
            &mut Control::default(),
        )
    });
    assert!(matches!(
        result,
        Err(PhysicalError::Invalid("gzip-output-size"))
    ));
    assert_eq!(heap.calls, 0);
}

// Independently Python gzip/zlib-validated source-bound controls from review.
// DEFLATE permits empty stored blocks after all output has already been emitted.
fn full_output_empty_blocks(expected: &[u8]) -> Vec<u8> {
    assert!(expected.len() <= 1);
    let mut source = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    let len = expected.len() as u16;
    source.push(0); // Nonfinal stored block, byte aligned.
    source.extend_from_slice(&len.to_le_bytes());
    source.extend_from_slice(&(!len).to_le_bytes());
    source.extend_from_slice(expected);
    for _ in 0..14000 {
        source.extend_from_slice(&[0, 0, 0, 255, 255]);
    }
    source.extend_from_slice(&[1, 0, 0, 255, 255]); // Final empty stored block.
    source.extend_from_slice(&crc32fast::hash(expected).to_le_bytes());
    source.extend_from_slice(&(expected.len() as u32).to_le_bytes());
    source
}

#[test]
fn full_output_can_consume_later_empty_blocks_across_input_quanta() {
    for expected in [b"".as_slice(), b"x".as_slice()] {
        let source = full_output_empty_blocks(expected);
        assert_eq!(source.len(), 70028 + expected.len());
        let mut c = Control::default();
        let mut work = Work::new(PhysicalLimits::default().max_work_steps);
        let frame = preflight(&source, expected.len(), &mut work, &mut c).unwrap();
        let mut state = DecompressorOxide::new();
        let mut output = vec![0; expected.len()];
        let (status, used, made) = core::decompress(
            &mut state,
            &frame.deflate[..QUANTUM],
            &mut output,
            0,
            inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF
                | inflate_flags::TINFL_FLAG_HAS_MORE_INPUT,
        );
        // miniz 0.8.9 core1980..1988 upgrades NeedsMoreInput to HasMoreOutput
        // when output is full. That status alone cannot establish overflow.
        assert_eq!(status, TINFLStatus::HasMoreOutput);
        assert!(used > 0);
        assert_eq!(made, expected.len());
        let (result, heap) = count_allocations(|| {
            decode(
                &source,
                &mut output,
                &mut Work::new(1000000),
                &mut Control::default(),
            )
        });
        result.unwrap(); // Expected RED on frozen 3b2474da wrapper; not yet run.
        assert_eq!(output, expected);
        assert_eq!(heap.calls, 0);
    }
}

#[test]
fn full_output_later_empty_blocks_preserve_exact_work_and_every_cancel_prefix() {
    for expected in [b"".as_slice(), b"x".as_slice()] {
        let source = full_output_empty_blocks(expected);
        let mut output = vec![0; expected.len()];
        let mut c = Control::default();
        let mut work = Work::new(1000000);
        decode(&source, &mut output, &mut work, &mut c).unwrap();
        let exact = work.steps();
        decode(
            &source,
            &mut output,
            &mut Work::new(exact),
            &mut Control::default(),
        )
        .unwrap();
        assert!(matches!(
            decode(
                &source,
                &mut output,
                &mut Work::new(exact - 1),
                &mut Control::default()
            ),
            Err(PhysicalError::Limit("work"))
        ));
        for stop in 0..c.checks {
            let mut c = Control {
                checks: 0,
                stop: Some(stop),
            };
            let (result, heap) =
                count_allocations(|| decode(&source, &mut output, &mut Work::new(exact), &mut c));
            assert_eq!(result.unwrap_err().into_interrupted(), Some(Stop(stop)));
            assert_eq!(heap.calls, 0);
        }
    }
}
