use crate::*;
#[test]
fn header_only_v2_is_an_empty_inventory() {
    let keytab = parse_keytab_v2(&[5, 2]).unwrap();
    assert_eq!((keytab.record_count(), keytab.entry_count()), (0, 0));
}

fn base() -> std::vec::Vec<u8> {
    include_str!("../fixtures/base.hex")
        .split_whitespace()
        .map(|n| u8::from_str_radix(n, 16).unwrap())
        .collect()
}
#[test]
fn invented_entry_has_borrowed_structured_fields_and_private_key() {
    let input = base();
    let table = parse_keytab_v2(&input).unwrap();
    assert_eq!((table.record_count(), table.entry_count()), (1, 1));
    let entry = table.entry(0).unwrap();
    let p = entry.principal();
    assert_eq!(
        (
            p.realm(),
            p.component_count(),
            p.component(0),
            p.component(1),
            p.name_type_bits()
        ),
        ("R", 1, Some("u"), None, 1)
    );
    assert_eq!(
        (
            entry.timestamp_bits(),
            entry.kvno8(),
            entry.kvno32_word(),
            entry.effective_kvno(),
            entry.enctype_wire_bits(),
            entry.enctype_mit(),
            entry.residual_padding_bytes()
        ),
        (0, 7, None, 7, 20, 20, 0)
    );
    assert_eq!(entry.key_bytes(), &[0; 32]);
    assert_eq!(entry.key_bytes().as_ptr(), input[27..].as_ptr());
    assert!(table.entry(1).is_none());
}
fn extra(extra: &[u8]) -> std::vec::Vec<u8> {
    let mut input = base();
    input[2..6].copy_from_slice(&(53i32 + extra.len() as i32).to_be_bytes());
    input.extend(extra);
    input
}
#[test]
fn nonzero_32bit_word_overrides_kvno_and_residual_zero_padding_remains_valid() {
    let input = extra(&[0, 0, 1, 7, 0, 0, 0]);
    let table = parse_keytab_v2(&input).unwrap();
    let entry = table.entry(0).unwrap();
    assert_eq!(
        (
            entry.kvno8(),
            entry.kvno32_word(),
            entry.effective_kvno(),
            entry.residual_padding_bytes()
        ),
        (7, Some(263), 263, 3)
    );
}
#[test]
fn complete_zero_filled_negative_hole_is_counted_and_skipped() {
    let mut input = std::vec![5, 2, 255, 255, 255, 254, 0, 0];
    input.extend(&base()[2..]);
    let table = parse_keytab_v2(&input).unwrap();
    assert_eq!((table.record_count(), table.entry_count()), (2, 1));
    assert_eq!(table.entry(0).unwrap().principal().component(0), Some("u"));
}
#[test]
fn zero_marker_ends_records_and_zero_terminal_fill_is_not_more_headers() {
    let mut input = base();
    input.extend([0; 11]);
    let table = parse_keytab_v2(&input).unwrap();
    assert_eq!((table.record_count(), table.entry_count()), (2, 1));
}

fn failure(input: &[u8]) -> KeytabParseError {
    match parse_keytab_v2(input) {
        Err(e) => e,
        Ok(_) => panic!("unexpected format admission"),
    }
}
fn kind(input: &[u8], expected: KeytabErrorKind) {
    assert_eq!(failure(input).kind, expected);
}
fn payload(realm: &[u8], components: &[&[u8]], key: &[u8]) -> std::vec::Vec<u8> {
    let mut p = std::vec::Vec::new();
    p.extend((components.len() as u16).to_be_bytes());
    p.extend((realm.len() as u16).to_be_bytes());
    p.extend(realm);
    for c in components {
        p.extend((c.len() as u16).to_be_bytes());
        p.extend(*c);
    }
    p.extend(1u32.to_be_bytes());
    p.extend(0u32.to_be_bytes());
    p.push(7);
    p.extend(20u16.to_be_bytes());
    p.extend((key.len() as u16).to_be_bytes());
    p.extend(key);
    p
}
fn file(p: &[u8]) -> std::vec::Vec<u8> {
    let mut f = std::vec![5, 2];
    f.extend((p.len() as i32).to_be_bytes());
    f.extend(p);
    f
}
#[test]
fn versions_and_partial_record_headers_are_refused_without_end_of_file_laundering() {
    for input in [&[][..], &[5][..]] {
        kind(input, KeytabErrorKind::Truncated);
    }
    for input in [&[5, 1][..], &[4, 2][..], &[5, 3][..]] {
        kind(input, KeytabErrorKind::Version);
    }
    for len in 1..=3 {
        let mut f = base();
        f.extend(std::vec![0;len]);
        let e = failure(&f);
        assert_eq!(
            (e.kind, e.field, e.offset, e.record),
            (
                KeytabErrorKind::Truncated,
                KeytabField::RecordLength,
                59,
                Some(1)
            )
        );
    }
}
#[test]
fn complete_physical_extent_and_record_local_reads_are_required() {
    let mut short = base();
    short.pop();
    kind(&short, KeytabErrorKind::Truncated);
    let mut missing = base();
    missing[2..6].copy_from_slice(&52i32.to_be_bytes());
    // Extra bytes physically exist, but key data cannot borrow from another record.
    missing.extend(&base()[2..]);
    let e = failure(&missing);
    assert_eq!(
        (e.kind, e.field),
        (KeytabErrorKind::Truncated, KeytabField::Key)
    );
    kind(&[5, 2, 255, 255, 255, 254, 0], KeytabErrorKind::Truncated);
    kind(&[5, 2, 128, 0, 0, 0], KeytabErrorKind::RecordLength);
    kind(&[5, 2, 127, 255, 255, 255], KeytabErrorKind::Truncated);
}
#[test]
fn zero_word_is_observed_without_override_and_short_zero_padding_is_not_a_word() {
    for padding in 1..=3 {
        let input = extra(&std::vec![0;padding]);
        let t = parse_keytab_v2(&input).unwrap();
        let e = t.entry(0).unwrap();
        assert_eq!(
            (
                e.kvno32_word(),
                e.effective_kvno(),
                e.residual_padding_bytes()
            ),
            (None, 7, padding)
        );
    }
    let input = extra(&[0; 8]);
    let t = parse_keytab_v2(&input).unwrap();
    let e = t.entry(0).unwrap();
    assert_eq!(
        (
            e.kvno32_word(),
            e.effective_kvno(),
            e.residual_padding_bytes()
        ),
        (Some(0), 7, 4)
    );
    let input = extra(&[128, 0, 0, 3]);
    let t = parse_keytab_v2(&input).unwrap();
    let e = t.entry(0).unwrap();
    assert_eq!(
        (e.kvno8(), e.kvno32_word(), e.effective_kvno()),
        (7, Some(0x8000_0003), 0x8000_0003)
    );
}
#[test]
fn nonzero_hole_residual_and_terminal_fill_are_strictly_refused() {
    let e = failure(&[5, 2, 255, 255, 255, 255, 1]);
    assert_eq!(
        (e.kind, e.field, e.offset),
        (KeytabErrorKind::Padding, KeytabField::Hole, 6)
    );
    kind(&extra(&[1]), KeytabErrorKind::Padding);
    let e = failure(&extra(&[0, 0, 0, 3, 1]));
    assert_eq!(
        (e.kind, e.field, e.offset),
        (KeytabErrorKind::Padding, KeytabField::Padding, 63)
    );
    let mut terminal = base();
    terminal.extend([0, 0, 0, 0, 1]);
    let e = failure(&terminal);
    assert_eq!(
        (e.kind, e.field, e.offset),
        (KeytabErrorKind::Padding, KeytabField::Terminal, 63)
    );
}
#[test]
fn record_and_live_entry_limits_include_holes_and_terminal_but_never_truncate() {
    let mut holes = std::vec![5, 2];
    for _ in 0..255 {
        holes.extend([255, 255, 255, 255, 0]);
    }
    holes.extend([0; 4]);
    let t = parse_keytab_v2(&holes).unwrap();
    assert_eq!((t.record_count(), t.entry_count()), (256, 0));
    let mut over = std::vec![5, 2];
    for _ in 0..256 {
        over.extend([255, 255, 255, 255, 0]);
    }
    let t = parse_keytab_v2(&over).unwrap();
    assert_eq!(t.record_count(), 256);
    over.extend([0; 4]);
    kind(&over, KeytabErrorKind::RecordLimit);
    let record = base()[2..].to_vec();
    let mut entries = std::vec![5, 2];
    for _ in 0..64 {
        entries.extend(&record);
    }
    let t = parse_keytab_v2(&entries).unwrap();
    assert_eq!((t.record_count(), t.entry_count()), (64, 64));
    assert_eq!(t.entry(63).unwrap().principal().component(0), Some("u"));
    entries.extend(&record);
    kind(&entries, KeytabErrorKind::EntryLimit);
}
#[test]
fn raw_input_exact_limit_is_independent_of_vault_envelope() {
    let mut exact = std::vec![0;46080];
    exact[..2].copy_from_slice(&[5, 2]);
    let t = parse_keytab_v2(&exact).unwrap();
    assert_eq!((t.record_count(), t.entry_count()), (1, 0));
    exact.push(0);
    kind(&exact, KeytabErrorKind::InputLength);
}
#[test]
fn component_and_text_bounds_are_utf8_byte_bounds_with_no_control_defaults() {
    let text = std::vec![b'a';255];
    let comps = [&text[..]; 8];
    let input = file(&payload(&text, &comps, &[0]));
    let t = parse_keytab_v2(&input).unwrap();
    let p = t.entry(0).unwrap().principal();
    assert_eq!(
        (
            p.realm().len(),
            p.component_count(),
            p.component(7).unwrap().len()
        ),
        (255, 8, 255)
    );
    for count in [0, 9] {
        let comps = std::vec![&b"u"[..];count];
        kind(
            &file(&payload(b"R", &comps, &[0])),
            KeytabErrorKind::ComponentCount,
        );
    }
    let long = std::vec![b'a';256];
    kind(
        &file(&payload(&long, &[b"u"], &[0])),
        KeytabErrorKind::TextLength,
    );
    kind(
        &file(&payload(b"R", &[&long], &[0])),
        KeytabErrorKind::TextLength,
    );
    for bad in [
        &b""[..],
        &b"\xff"[..],
        &b"a\0b"[..],
        &b"a\nb"[..],
        &[0xc2, 0x85][..],
    ] {
        let expected = if bad.is_empty() {
            KeytabErrorKind::TextLength
        } else if core::str::from_utf8(bad).is_err() {
            KeytabErrorKind::TextEncoding
        } else {
            KeytabErrorKind::TextControl
        };
        kind(&file(&payload(bad, &[b"u"], &[0])), expected);
        kind(&file(&payload(b"R", &[bad], &[0])), expected);
    }
    let mut multibyte = "é".repeat(127).into_bytes();
    multibyte.push(b'a');
    let input = file(&payload(&multibyte, &[b"u"], &[0]));
    assert_eq!(
        parse_keytab_v2(&input)
            .unwrap()
            .entry(0)
            .unwrap()
            .principal()
            .realm()
            .len(),
        255
    );
}
#[test]
fn structured_delimiters_unicode_and_opaque_scalar_metadata_are_preserved() {
    let mut p = payload(b"R", &[b"u/@\\", "雪".as_bytes()], &[0]);
    // Fixed offsets come from the worked two-component field layout, not parser output.
    let scalar = 2 + 3 + 2 + 4 + 2 + 3;
    p[scalar..scalar + 4].copy_from_slice(&u32::MAX.to_be_bytes());
    p[scalar + 4..scalar + 8].copy_from_slice(&0x8000_0001u32.to_be_bytes());
    p[scalar + 9..scalar + 11].copy_from_slice(&0xffffu16.to_be_bytes());
    let input = file(&p);
    let t = parse_keytab_v2(&input).unwrap();
    let e = t.entry(0).unwrap();
    let p = e.principal();
    assert_eq!(
        (
            p.realm(),
            p.component_count(),
            p.component(0),
            p.component(1),
            p.name_type_bits()
        ),
        ("R", 2, Some("u/@\\"), Some("雪"), u32::MAX)
    );
    assert_eq!(
        (e.timestamp_bits(), e.enctype_wire_bits(), e.enctype_mit()),
        (0x8000_0001, 65535, -1)
    );
}
#[test]
fn key_length_bounds_do_not_admit_an_algorithm_or_select_a_principal() {
    for n in [1, 1024] {
        let input = file(&payload(b"R", &[b"u"], &std::vec![0;n]));
        let t = parse_keytab_v2(&input).unwrap();
        assert_eq!(t.entry(0).unwrap().key_bytes().len(), n);
    }
    for n in [0, 1025] {
        kind(
            &file(&payload(b"R", &[b"u"], &std::vec![0;n])),
            KeytabErrorKind::KeyLength,
        );
    }
    let mut input = base();
    let mut other = base();
    other[13] = b'v';
    other[23..25].copy_from_slice(&18u16.to_be_bytes());
    input.extend(&other[2..]);
    input.extend(&base()[2..]);
    let table = parse_keytab_v2(&input).unwrap();
    assert_eq!((table.record_count(), table.entry_count()), (3, 3));
    assert_eq!(
        (
            table.entry(1).unwrap().principal().component(0),
            table.entry(1).unwrap().enctype_mit()
        ),
        (Some("v"), 18)
    );
    assert_eq!(table.entry(2).unwrap().principal().component(0), Some("u"));
}
#[test]
fn no_partial_inventory_or_input_fields_escape_a_failure() {
    let mut input = base();
    input.extend([0, 0, 0, 1, 255]);
    let e = failure(&input);
    assert_eq!(e.record, Some(1));
    let input = file(&payload(b"R", &[b"fictional-secret\0"], &[0]));
    let e = failure(&input);
    let text = std::format!("{e}");
    assert!(!text.contains("fictional-secret"));
}
#[test]
fn compiled_views_have_small_fixed_layouts_not_allocator_or_account_claims() {
    let table = core::mem::size_of::<KeytabV2<'_>>();
    let entry = core::mem::size_of::<KeytabEntryView<'_>>();
    let principal = core::mem::size_of::<KeytabPrincipalView<'_>>();
    std::println!(
        "keytab layouts: table={table} entry={entry} principal={principal} tableAlign={} entryAlign={} principalAlign={}",
        core::mem::align_of::<KeytabV2<'_>>(),
        core::mem::align_of::<KeytabEntryView<'_>>(),
        core::mem::align_of::<KeytabPrincipalView<'_>>()
    );
    assert!(table <= 512);
    assert!(entry <= 512);
    assert!(principal <= 256);
}

#[test]
fn every_incomplete_literal_prefix_is_refused_except_the_complete_empty_header() {
    let input = base();
    for len in 0..input.len() {
        if len != 2 {
            assert!(parse_keytab_v2(&input[..len]).is_err(), "prefix {len}");
        }
    }
}
#[test]
fn checked_in_positive_mit_oracle_fixtures_agree_with_literal_rust_expectations() {
    let rows = [
        (include_str!("../fixtures/base.hex"), 1, &[7][..], &[20][..]),
        (
            include_str!("../fixtures/kvno32.hex"),
            1,
            &[263][..],
            &[20][..],
        ),
        (
            include_str!("../fixtures/zero-kvno-word.hex"),
            1,
            &[7][..],
            &[20][..],
        ),
        (
            include_str!("../fixtures/padding-1.hex"),
            1,
            &[7][..],
            &[20][..],
        ),
        (
            include_str!("../fixtures/padding-3.hex"),
            1,
            &[7][..],
            &[20][..],
        ),
        (
            include_str!("../fixtures/padding-after-word.hex"),
            1,
            &[263][..],
            &[20][..],
        ),
        (
            include_str!("../fixtures/hole-before.hex"),
            2,
            &[7][..],
            &[20][..],
        ),
        (
            include_str!("../fixtures/zero-end.hex"),
            2,
            &[7][..],
            &[20][..],
        ),
        (
            include_str!("../fixtures/zero-tail.hex"),
            2,
            &[7][..],
            &[20][..],
        ),
        (
            include_str!("../fixtures/mixed-duplicates.hex"),
            3,
            &[7, 7, 7][..],
            &[20, 18, 20][..],
        ),
    ];
    for (hex, records, kvnos, enctypes) in rows {
        let input: std::vec::Vec<_> = hex
            .split_whitespace()
            .map(|n| u8::from_str_radix(n, 16).unwrap())
            .collect();
        let table = parse_keytab_v2(&input).unwrap();
        assert_eq!(
            (table.record_count(), table.entry_count()),
            (records, kvnos.len())
        );
        for i in 0..kvnos.len() {
            let e = table.entry(i).unwrap();
            assert_eq!(
                (
                    e.principal().realm(),
                    e.principal().component(0),
                    e.effective_kvno(),
                    e.enctype_mit(),
                    e.key_bytes()
                ),
                ("R", Some("u"), kvnos[i], enctypes[i], &[0; 32][..])
            );
        }
    }
}
