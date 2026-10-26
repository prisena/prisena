use super::*;
use std::convert::Infallible;
use std::io::Cursor;
use std::path::{Path, PathBuf};

fn live() -> Result<(), Infallible> {
    Ok(())
}

fn workspace() -> Vec<u64> {
    vec![0; workspace_bytes().unwrap().div_ceil(size_of::<u64>())]
}

fn known_frame(bytes: &[u8]) -> Vec<u8> {
    zstd::bulk::compress(bytes, 1).unwrap()
}

fn unknown_frame(bytes: &[u8]) -> Vec<u8> {
    assert!(bytes.len() < 256);
    let known = known_frame(bytes);
    assert_eq!(known[4] & 0xe3, 0x20);
    let mut unknown = known[..5].to_vec();
    unknown[4] &= !0x20;
    // The ordinary writer profile also uses an unknown FCS and 512 KiB window.
    unknown.push(0x48);
    unknown.extend_from_slice(&known[6..]);
    unknown
}

#[test]
fn known_and_unknown_content_sizes_decode_into_exact_caller_capacity() {
    let bytes = b"bounded Paimon metadata";
    let mut arena = workspace();
    for frame in [known_frame(bytes), unknown_frame(bytes)] {
        let mut output = vec![0; bytes.len()];
        assert_eq!(
            decode(&frame, &mut output, &mut arena, live),
            Ok(bytes.len())
        );
        assert_eq!(output, bytes);
    }
    let empty = known_frame(&[]);
    assert_eq!(decode(&empty, &mut [], &mut arena, live), Ok(0));
}

#[test]
fn one_smaller_destination_refuses_known_and_unknown_sizes() {
    let bytes = b"metadata";
    let mut arena = workspace();
    let mut output = vec![0; bytes.len() - 1];
    assert_eq!(
        decode(&known_frame(bytes), &mut output, &mut arena, live),
        Err(ZstdError::Invalid(Error::DeclaredOutputLimit))
    );
    assert_eq!(
        decode(&unknown_frame(bytes), &mut output, &mut arena, live),
        Err(ZstdError::Invalid(Error::DecodedOutputLimit))
    );
}

#[test]
fn caller_storage_ceilings_refuse_before_native_construction() {
    let frame = known_frame(b"metadata");
    let mut arena = workspace();
    assert_eq!(
        decode(
            &vec![0; MAX_STORED_BYTES + 1],
            &mut [0; 8],
            &mut arena,
            live
        ),
        Err(ZstdError::Invalid(Error::StoredLimit))
    );
    assert_eq!(
        decode(&frame, &mut vec![0; MAX_OUTPUT_BYTES + 1], &mut arena, live),
        Err(ZstdError::Invalid(Error::OutputLimit))
    );
    let mut too_small = vec![0; arena.len() - 1];
    assert_eq!(
        decode(&frame, &mut [0; 8], &mut too_small, live),
        Err(ZstdError::Invalid(Error::WorkspaceTooSmall))
    );
    assert_eq!(
        decode(
            &frame,
            &mut [0; 8],
            &mut vec![0; MAX_WORKSPACE_BYTES / 8 + 1],
            live
        ),
        Err(ZstdError::Invalid(Error::WorkspaceLimit))
    );
}

#[test]
fn only_one_complete_ordinary_frame_without_dictionary_is_admitted() {
    let frame = known_frame(b"metadata");
    let mut arena = workspace();
    let mut output = [0; 8];
    let mut concatenated = frame.clone();
    concatenated.extend_from_slice(&frame);
    let mut trailing = frame.clone();
    trailing.push(0);
    for invalid in [concatenated, trailing] {
        assert_eq!(
            decode(&invalid, &mut output, &mut arena, live),
            Err(ZstdError::Invalid(Error::MultipleFramesOrTrailing))
        );
    }
    assert_eq!(
        decode(&frame[..frame.len() - 1], &mut output, &mut arena, live),
        Err(ZstdError::Invalid(Error::FrameExtent))
    );
    assert_eq!(
        decode(&frame[..4], &mut output, &mut arena, live),
        Err(ZstdError::Invalid(Error::TruncatedHeader))
    );
    assert_eq!(
        decode(
            &[0x50, 0x2a, 0x4d, 0x18, 0, 0, 0, 0],
            &mut output,
            &mut arena,
            live
        ),
        Err(ZstdError::Invalid(Error::UnsupportedFrame))
    );
    let mut dictionary = frame[..5].to_vec();
    dictionary[4] |= 1;
    dictionary.push(1);
    dictionary.extend_from_slice(&frame[5..]);
    assert_eq!(
        decode(&dictionary, &mut output, &mut arena, live),
        Err(ZstdError::Invalid(Error::Dictionary))
    );
    let mut wide = unknown_frame(b"metadata");
    wide[5] = 0x69; // 9 MiB, one window descriptor step above the 8 MiB ceiling.
    assert_eq!(
        decode(&wide, &mut output, &mut arena, live),
        Err(ZstdError::Invalid(Error::WindowLimit))
    );
}

#[test]
fn checksum_corruption_is_not_published() {
    let mut compressor = zstd::bulk::Compressor::new(1).unwrap();
    compressor
        .set_parameter(zstd::zstd_safe::CParameter::ChecksumFlag(true))
        .unwrap();
    let mut frame = compressor.compress(b"metadata").unwrap();
    *frame.last_mut().unwrap() ^= 1;
    assert_eq!(
        decode(&frame, &mut [0; 8], &mut workspace(), live),
        Err(ZstdError::Invalid(Error::Decode))
    );
}

#[derive(Debug, PartialEq, Eq)]
struct Stop(u8);

#[test]
fn interruption_keeps_its_original_type_before_and_after_native_call() {
    let frame = known_frame(b"metadata");
    for stop_at in 1..=3 {
        let mut calls = 0;
        let mut output = [0xa5; 8];
        let result = decode(&frame, &mut output, &mut workspace(), || {
            calls += 1;
            if calls == stop_at {
                Err(Stop(stop_at))
            } else {
                Ok(())
            }
        });
        assert_eq!(result, Err(ZstdError::Interrupted(Stop(stop_at))));
        assert_eq!(calls, stop_at);
        if stop_at < 3 {
            assert_eq!(output, [0xa5; 8]);
        }
    }
}

fn metadata_corpus(root: &Path, tables: &[&str]) -> (usize, usize, usize) {
    let mut files = 0;
    let mut blocks = 0;
    let mut unknown_sizes = 0;
    let mut arena = workspace();
    let mut output = vec![0; MAX_OUTPUT_BYTES];
    for table in tables {
        let manifest = root.join(table).join("manifest");
        let mut paths = std::fs::read_dir(manifest)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        paths.sort();
        for path in paths {
            let bytes = std::fs::read(&path).unwrap();
            let capture = prisena_ocf::inspect(
                &mut Cursor::new(&bytes),
                bytes.len() as u64,
                &prisena_ocf::OcfOpenBudget::default(),
                &mut || Ok(()),
            )
            .unwrap();
            assert_eq!(capture.compression, "zstandard");
            files += 1;
            for block in capture.blocks {
                let start = usize::try_from(block.payload_offset).unwrap();
                let length = usize::try_from(block.stored_bytes).unwrap();
                let stored = &bytes[start..start + length];
                // Only an observation; the decode function independently checks
                // this exact source and does not require a known content size.
                let mut header = MaybeUninit::<sys::ZSTD_FrameHeader>::zeroed();
                // SAFETY: The generated header is writable and the source slice
                // is valid; only a zero result permits assuming initialization.
                assert_eq!(
                    unsafe {
                        sys::ZSTD_getFrameHeader(
                            header.as_mut_ptr(),
                            stored.as_ptr().cast(),
                            stored.len(),
                        )
                    },
                    0
                );
                // SAFETY: The successful call above initialized the header.
                let header = unsafe { header.assume_init() };
                unknown_sizes += usize::from(header.frameContentSize == CONTENT_SIZE_UNKNOWN);
                let actual = decode(stored, &mut output, &mut arena, live).unwrap();
                assert!(actual <= MAX_OUTPUT_BYTES);
                blocks += 1;
            }
        }
    }
    (files, blocks, unknown_sizes)
}

#[test]
fn archived_writer_metadata_uses_unknown_content_sizes() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../spikes/paimon-reintroduction/fixtures");
    assert_eq!(
        metadata_corpus(&root, &["append_only", "pk_mor", "pk_dv", "schema_evo"]),
        (50, 46, 46)
    );
}

#[test]
fn current_java_writer_metadata_uses_unknown_content_sizes() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test-data/paimon-standard-v1");
    assert_eq!(
        metadata_corpus(&root, &["append", "pk_mor", "pk_dv"]),
        (44, 41, 41)
    );
}

fn empty_block_frame(blocks: usize) -> Vec<u8> {
    assert!(blocks > 0);
    let empty = known_frame(&[]);
    assert_eq!(empty[4] & 4, 0);
    assert!(matches!(
        zstd_safe::get_frame_content_size(&empty),
        Ok(Some(0))
    ));
    // SAFETY: This complete frame was produced by the selected test compressor.
    let header_bytes = unsafe { sys::ZSTD_frameHeaderSize(empty.as_ptr().cast(), empty.len()) };
    assert!(!is_error(header_bytes));
    let mut frame = empty[..header_bytes].to_vec();
    for block in 0..blocks {
        // Zero-sized raw blocks; only the last one sets the last-block bit.
        frame.extend_from_slice(&[u8::from(block + 1 == blocks), 0, 0]);
    }
    frame
}

#[test]
fn internal_block_count_accepts_exact_ceiling_and_refuses_one_more_before_context() {
    assert_eq!(
        decode(
            &empty_block_frame(MAX_INTERNAL_BLOCKS),
            &mut [],
            &mut workspace(),
            live
        ),
        Ok(0)
    );
    let mut arena = workspace();
    arena.fill(u64::MAX);
    let unchanged = arena.clone();
    assert_eq!(
        decode(
            &empty_block_frame(MAX_INTERNAL_BLOCKS + 1),
            &mut [],
            &mut arena,
            live
        ),
        Err(ZstdError::Invalid(Error::InternalBlockLimit))
    );
    assert_eq!(arena, unchanged);
    let mut reserved = empty_block_frame(1);
    *reserved.iter_mut().rev().nth(2).unwrap() = 7;
    assert_eq!(
        decode(&reserved, &mut [], &mut arena, live),
        Err(ZstdError::Invalid(Error::ReservedBlock))
    );
    assert_eq!(arena, unchanged);
}

#[test]
fn internal_block_prepass_retains_typed_interruptions_every_64_blocks() {
    let frame = empty_block_frame(MAX_INTERNAL_BLOCKS);
    for stop_at in 2..=5 {
        let mut arena = workspace();
        arena.fill(u64::MAX);
        let unchanged = arena.clone();
        let mut calls = 0;
        let result = decode(&frame, &mut [], &mut arena, || {
            calls += 1;
            if calls == stop_at {
                Err(Stop(stop_at))
            } else {
                Ok(())
            }
        });
        assert_eq!(result, Err(ZstdError::Interrupted(Stop(stop_at))));
        assert_eq!(calls, stop_at);
        assert_eq!(arena, unchanged);
    }
}

#[test]
fn unknown_content_size_expansion_cannot_exceed_the_output_ceiling() {
    let input = vec![b'x'; MAX_OUTPUT_BYTES + 1];
    let mut compressor = zstd::bulk::Compressor::new(1).unwrap();
    compressor
        .set_parameter(zstd::zstd_safe::CParameter::ContentSizeFlag(false))
        .unwrap();
    let frame = compressor.compress(&input).unwrap();
    assert!(matches!(
        zstd_safe::get_frame_content_size(&frame),
        Ok(None)
    ));
    assert!(frame.len() < MAX_STORED_BYTES);
    assert_eq!(
        decode(
            &frame,
            &mut vec![0; MAX_OUTPUT_BYTES],
            &mut workspace(),
            live
        ),
        Err(ZstdError::Invalid(Error::DecodedOutputLimit))
    );
}

#[test]
fn dictionary_id_zero_does_not_supply_a_required_raw_dictionary() {
    let mut state = 0x1234_5678_u32;
    let dictionary: Vec<_> = (0..8192)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        })
        .collect();
    let input = &dictionary[dictionary.len() - 1024..];
    let mut compressor = zstd::bulk::Compressor::with_dictionary(3, &dictionary).unwrap();
    let frame = compressor.compress(input).unwrap();
    assert_eq!(zstd_safe::get_dict_id_from_frame(&frame), None);
    assert!(frame.len() < input.len());
    assert_eq!(
        decode(&frame, &mut vec![0; input.len()], &mut workspace(), live),
        Err(ZstdError::Invalid(Error::Decode))
    );
}
