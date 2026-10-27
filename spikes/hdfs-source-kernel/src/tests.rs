use super::*;
use std::{vec, vec::Vec};

#[test]
fn absent_file_response_is_borrowed_and_correlated() {
    // Hadoop 3.5 RpcResponseHeader(callId=7,status=SUCCESS), empty located response.
    let logical = [4, 8, 7, 16, 0, 0];
    let checked =
        preflight_get_located_file_info(NnLogicalLength::check(6).unwrap(), &logical, 7).unwrap();
    assert_eq!(checked.header_wire(), &[8, 7, 16, 0]);
    assert!(checked.body_wire().is_empty());
    assert!(checked.file_status_wire().is_none());
    assert_eq!(checked.header_wire().as_ptr(), logical[1..].as_ptr());
    assert_eq!(checked.stats().fields, 2);
}

fn decode_hex(source: &str) -> Vec<u8> {
    source
        .split_whitespace()
        .map(|s| u8::from_str_radix(s, 16).unwrap())
        .collect()
}

#[test]
fn closed_empty_file_has_explicit_required_wire_fields() {
    let logical = decode_hex(include_str!("../fixtures/empty-file.hex"));
    let checked =
        preflight_get_located_file_info(NnLogicalLength::check(45).unwrap(), &logical, 7).unwrap();
    assert_eq!(checked.file_status_wire().unwrap().len(), 37);
    assert_eq!(checked.stats().blocks, 0);
    assert_eq!(checked.stats().locations, 0);
    assert_eq!(checked.stats().fields, 19);
    assert_eq!(checked.stats().max_depth, 3);
    assert_eq!(
        checked.file_status_wire().unwrap().as_ptr(),
        logical[8..].as_ptr()
    );
}

#[test]
fn one_block_response_preserves_opaque_wire_without_copying_tokens() {
    let logical = decode_hex(include_str!("../fixtures/one-block.hex"));
    let checked =
        preflight_get_located_file_info(NnLogicalLength::check(182).unwrap(), &logical, 7).unwrap();
    assert_eq!(checked.file_status_wire().unwrap().len(), 172);
    assert_eq!(checked.stats().blocks, 1);
    assert_eq!(checked.stats().locations, 1);
    assert_eq!(checked.stats().token_bytes, 54);
    assert_eq!(checked.stats().max_depth, 6);
    assert_eq!(
        checked.file_status_wire().unwrap().as_ptr(),
        logical[10..].as_ptr()
    );
}

fn varint(mut n: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while n >= 128 {
        out.push((n as u8 & 127) | 128);
        n >>= 7;
    }
    out.push(n as u8);
    out
}
fn message_field(field: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = varint(u64::from(field) * 8 + 2);
    out.extend(varint(payload.len() as u64));
    out.extend(payload);
    out
}
fn scalar_field(field: u32, n: u64) -> Vec<u8> {
    let mut out = varint(u64::from(field) * 8);
    out.extend(varint(n));
    out
}
fn frame(header: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = varint(header.len() as u64);
    out.extend(header);
    out.extend(varint(body.len() as u64));
    out.extend(body);
    out
}
fn checked(logical: &[u8]) -> Result<WireCheckedResponse<'_>, WireError> {
    preflight_get_located_file_info(NnLogicalLength::check(logical.len() as u32)?, logical, 7)
}
fn failure(logical: &[u8]) -> WireError {
    match checked(logical) {
        Err(error) => error,
        Ok(_) => panic!("wire unexpectedly passed"),
    }
}
fn empty_status() -> Vec<u8> {
    decode_hex(include_str!("../fixtures/empty-file.hex"))[8..].to_vec()
}
fn with_status(status: &[u8]) -> Vec<u8> {
    frame(&[8, 7, 16, 0], &message_field(1, status))
}

#[test]
fn successful_rpc_cannot_carry_error_metadata() {
    // RpcResponseHeader exceptionClassName=E on a declared SUCCESS.
    let logical = frame(&[8, 7, 16, 0, 34, 1, 69], &[]);
    assert_eq!(failure(&logical).kind, WireErrorKind::Correlation);
}

#[test]
fn logical_limit_is_checked_before_buffers_and_includes_header_and_body() {
    assert_eq!(
        NnLogicalLength::check(8_388_608).unwrap().bytes(),
        8_388_608
    );
    assert_eq!(
        NnLogicalLength::check(8_388_609).unwrap_err().kind,
        WireErrorKind::Length
    );
    let short = [4, 8, 7, 16, 0, 0];
    assert!(matches!(
        preflight_get_located_file_info(NnLogicalLength::check(7).unwrap(), &short, 7),
        Err(WireError {
            kind: WireErrorKind::Length,
            ..
        })
    ));
    // One unknown byte field: 5 header bytes + 4 body-length bytes + 2 tag
    // bytes + 4 field-length bytes. No nested-message envelope is double charged.
    let payload = vec![0; 8_388_593];
    let logical = frame(&[8, 7, 16, 0], &message_field(100, &payload));
    assert_eq!(logical.len(), 8_388_608);
    let got = checked(&logical).unwrap();
    assert_eq!(got.stats().leaf_bytes, 8_388_593);
    assert_eq!(got.stats().repeated_elements, 1);
}

#[test]
fn malformed_frames_and_header_correlation_fail_without_payload_dump() {
    let cases: &[(&[u8], WireErrorKind)] = &[
        (&[], WireErrorKind::Malformed),
        (&[4, 8, 7], WireErrorKind::Malformed),
        (&[0, 0], WireErrorKind::Required),
        (&[4, 8, 6, 16, 0, 0], WireErrorKind::Correlation),
        (&[4, 8, 7, 16, 1, 0], WireErrorKind::Unsupported),
        (&[4, 8, 7, 16, 0, 0, 0], WireErrorKind::Malformed),
    ];
    for (wire, expected) in cases {
        assert_eq!(failure(wire).kind, *expected);
    }
    let duplicated_header = frame(&[8, 7, 8, 7, 16, 0], &[]);
    assert_eq!(failure(&duplicated_header).kind, WireErrorKind::Duplicate);
}

#[test]
fn required_identity_presence_duplicates_and_types_are_checked_before_decoding() {
    let status = empty_status();
    let no_file_id = with_status(&status[..35]);
    assert_eq!(
        (failure(&no_file_id).kind, failure(&no_file_id).field),
        (WireErrorKind::Required, 13)
    );
    let mut duplicate = status.clone();
    duplicate.extend([104, 42]);
    assert_eq!(
        failure(&with_status(&duplicate)).kind,
        WireErrorKind::Duplicate
    );
    let mut two = message_field(1, &status);
    two.extend(message_field(1, &status));
    assert_eq!(
        failure(&frame(&[8, 7, 16, 0], &two)).kind,
        WireErrorKind::Duplicate
    );
    assert_eq!(
        failure(&frame(&[8, 7, 16, 0], &[8, 0])).kind,
        WireErrorKind::Type
    );
}

#[test]
fn malformed_unknown_fields_are_bounded_and_never_parsed_as_messages() {
    for body in [
        vec![0],
        vec![163, 6],
        vec![164, 6],
        vec![167, 6],
        vec![10, 255],
        vec![128; 11],
    ] {
        assert!(matches!(
            failure(&frame(&[8, 7, 16, 0], &body)).kind,
            WireErrorKind::Malformed | WireErrorKind::Unsupported
        ));
    }
    // Unknown length-delimited bytes are opaque, not recursively guessed protobuf.
    let body = message_field(100, &[0, 11, 255, 255]);
    let logical = frame(&[8, 7, 16, 0], &body);
    let got = checked(&logical).unwrap();
    assert_eq!(got.stats().max_depth, 1);
    assert_eq!(got.stats().leaf_bytes, 4);
    let mut invalid_tag = varint(0x2000_0000u64 * 8);
    invalid_tag.push(0);
    assert_eq!(
        failure(&frame(&[8, 7, 16, 0], &invalid_tag)).kind,
        WireErrorKind::Malformed
    );
}

#[test]
fn signed_length_and_known_scalar_types_do_not_silently_truncate() {
    let status = empty_status();
    let mut max = status[..4].to_vec();
    max.extend(scalar_field(3, i64::MAX as u64));
    max.extend(&status[6..]);
    assert!(checked(&with_status(&max)).is_ok());
    let mut overflow = status[..4].to_vec();
    overflow.extend(scalar_field(3, i64::MAX as u64 + 1));
    overflow.extend(&status[6..]);
    assert_eq!(
        (
            failure(&with_status(&overflow)).kind,
            failure(&with_status(&overflow)).field
        ),
        (WireErrorKind::Number, 3)
    );
    // uint32 replication cannot consume a >u32 value; the selected 16-bit bound
    // also refuses the schema's representable 65536 before a native conversion.
    for n in [65_536, u64::from(u32::MAX) + 1] {
        let mut bad = status[..21].to_vec();
        bad.extend(scalar_field(10, n));
        bad.extend(&status[23..]);
        assert_eq!(failure(&with_status(&bad)).kind, WireErrorKind::Number);
    }
    let mut bad_bool = status.clone();
    bad_bool[32] = 2;
    assert_eq!(failure(&with_status(&bad_bool)).kind, WireErrorKind::Number);
}

fn locations_body(blocks: &[Vec<u8>]) -> Vec<u8> {
    let mut locations = vec![8, 4];
    for block in blocks {
        locations.extend(message_field(2, block));
    }
    locations.extend([24, 0, 40, 1]);
    let status = empty_status();
    let mut out = status[..27].to_vec();
    out.extend(message_field(12, &locations));
    out.extend([104, 42]);
    message_field(1, &out)
}
fn with_locations(blocks: &[Vec<u8>]) -> Vec<u8> {
    frame(&[8, 7, 16, 0], &locations_body(blocks))
}
fn block_with(nodes: &[u8], arrays: &[u8], identifier: &[u8]) -> Vec<u8> {
    // Public worked schema values; deliberately no DN location by default.
    let mut block = decode_hex("0a 0a 0a 02 42 50 10 01 18 01 20 04 10 00");
    block.extend(nodes);
    block.extend([32, 0]);
    let mut token = message_field(1, identifier);
    token.extend(message_field(2, &[0; 32]));
    token.extend(message_field(3, b"HDFS_BLOCK_TOKEN"));
    token.extend(message_field(4, &[]));
    block.extend(message_field(5, &token));
    block.extend(arrays);
    block
}

#[test]
fn collection_bounds_apply_before_materialization() {
    let block = block_with(&[], &[], b"public");
    let mut blocks = vec![block; 4096];
    let good = with_locations(&blocks);
    assert_eq!(checked(&good).unwrap().stats().blocks, 4096);
    blocks.push(block_with(&[], &[], b"public"));
    assert_eq!(
        failure(&with_locations(&blocks)).message,
        "block occurrences"
    );
    // Unknown occurrences count toward both work and the conservative element cap.
    let unknown = [160, 6, 0]; // field 100, varint 0
    let good = frame(&[8, 7, 16, 0], &unknown.repeat(65_536));
    assert_eq!(checked(&good).unwrap().stats().repeated_elements, 65_536);
    assert_eq!(
        failure(&frame(&[8, 7, 16, 0], &unknown.repeat(65_537))).message,
        "repeated elements"
    );
}

#[test]
fn per_block_location_and_mixed_packed_array_limits_count_elements() {
    let fixture = decode_hex(include_str!("../fixtures/one-block.hex"));
    let node_field = &fixture[59..100]; // worked field 3: one DatanodeInfo
    let eight_nodes = node_field.repeat(8);
    let good = with_locations(&[block_with(&eight_nodes, &[50, 2, 0, 1, 48, 0], b"public")]);
    assert_eq!(checked(&good).unwrap().stats().locations, 8);
    let bad = with_locations(&[block_with(&node_field.repeat(9), &[], b"public")]);
    assert_eq!(failure(&bad).message, "per-block array elements");
    let eight = [50, 8, 0, 1, 0, 1, 0, 1, 0, 1];
    assert!(checked(&with_locations(&[block_with(&[], &eight, b"public")])).is_ok());
    let mut nine = eight.to_vec();
    nine.extend([48, 0]);
    assert_eq!(
        failure(&with_locations(&[block_with(&[], &nine, b"public")])).message,
        "per-block array elements"
    );
    assert_eq!(
        failure(&with_locations(&[block_with(&[], &[50, 1, 2], b"public")])).kind,
        WireErrorKind::Number
    );
}

#[test]
fn aggregate_token_limit_counts_all_copies_and_all_token_fields() {
    // Each wire token contains 976 identifier +32 public dummy password +16
    // kind +0 service bytes =1024. 4096 such occurrences total exactly 4 MiB.
    let block = block_with(&[], &[], &vec![0; 976]);
    let mut blocks = vec![block; 4096];
    let good = with_locations(&blocks);
    assert_eq!(checked(&good).unwrap().stats().token_bytes, 4_194_304);
    blocks[0] = block_with(&[], &[], &vec![0; 977]);
    assert_eq!(
        failure(&with_locations(&blocks)).message,
        "aggregate token bytes"
    );
}

#[test]
fn field_work_limit_applies_to_known_singular_fields_in_repeated_messages() {
    let fixture = decode_hex(include_str!("../fixtures/one-block.hex"));
    let mut node = fixture[61..100].to_vec(); // id message (one known field)
    for field in [2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13, 15, 16, 17] {
        node.extend(scalar_field(field, 0));
    }
    for field in [8, 14, 18] {
        node.extend(message_field(field, &[]));
    }
    let node_field = message_field(3, &node);
    let block = block_with(&node_field.repeat(8), &[], b"public");
    // Below the block/location/repeated/raw-byte caps, these known metadata
    // fields independently exhaust 262144 field occurrences.
    // Each block has 13 fields outside its DNs plus 8*(18+6+1)=200
    // DN fields: 213. Base response/status fields=19. 1230*213+19=262009;
    // 135 unknown fields reaches exactly 262144 and 136 crosses it.
    let mut exact_body = locations_body(&vec![block; 1230]);
    exact_body.extend([160, 6, 0].repeat(135));
    let exact = frame(&[8, 7, 16, 0], &exact_body);
    assert_eq!(checked(&exact).unwrap().stats().fields, 262_144);
    exact_body.extend([160, 6, 0]);
    let bad = frame(&[8, 7, 16, 0], &exact_body);
    let got = failure(&bad);
    assert_eq!(got.kind, WireErrorKind::Limit);
    assert_eq!(got.message, "field work");
}

#[test]
fn metadata_utf8_lengths_and_unsupported_features_refuse_early() {
    let status = empty_status();
    let mut invalid = status.clone();
    invalid[13] = 255;
    assert_eq!(failure(&with_status(&invalid)).message, "metadata UTF-8");
    for (n, allowed) in [(4096, true), (4097, false)] {
        let mut owner = status[..11].to_vec();
        owner.extend(message_field(5, &vec![b'u'; n]));
        owner.extend(&status[14..]);
        assert_eq!(checked(&with_status(&owner)).is_ok(), allowed);
    }
    for field in [15, 17] {
        let mut unsupported = status.clone();
        unsupported.extend(message_field(field, &[]));
        assert_eq!(
            failure(&with_status(&unsupported)).kind,
            WireErrorKind::Unsupported
        );
    }
}

#[test]
fn empty_packed_chunks_consume_fields_but_no_array_elements() {
    let mut arrays = vec![50, 8, 0, 1, 0, 1, 0, 1, 0, 1];
    arrays.extend([50, 0].repeat(9));
    let logical = with_locations(&[block_with(&[], &arrays, b"public")]);
    let got = checked(&logical).unwrap();
    // One repeated block plus eight values; the empty chunks add no elements.
    assert_eq!(got.stats().repeated_elements, 9);
}
