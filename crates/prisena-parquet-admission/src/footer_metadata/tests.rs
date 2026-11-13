//! Independent Compact fixtures. Even malformed inputs run only in preflight.
use crate::{
    FooterError, FooterLimits, FooterSyntax, preflight_footer, preflight_footer_allocations,
};
type Field = (i16, u8, Vec<u8>);
fn var(mut value: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let byte = (value & 127) as u8;
        value >>= 7;
        out.push(byte | if value == 0 { 0 } else { 128 });
        if value == 0 {
            return out;
        }
    }
}
fn int(value: i64) -> Vec<u8> {
    var(((value as u64) << 1) ^ ((value >> 63) as u64))
}
fn bin(value: &[u8]) -> Vec<u8> {
    let mut out = var(value.len() as u64);
    out.extend(value);
    out
}
fn rec(fields: Vec<Field>) -> Vec<u8> {
    let mut out = Vec::new();
    for (id, tag, body) in fields {
        out.push(tag);
        out.extend(int(i64::from(id)));
        out.extend(body);
    }
    out.push(0);
    out
}
fn list(tag: u8, items: Vec<Vec<u8>>) -> Vec<u8> {
    let mut out = if items.len() < 15 {
        vec![(items.len() as u8) << 4 | tag]
    } else {
        let mut out = vec![0xf0 | tag];
        out.extend(var(items.len() as u64));
        out
    };
    for item in items {
        out.extend(item);
    }
    out
}
fn kv(key: &[u8], value: &[u8]) -> Vec<u8> {
    rec(vec![(1, 8, bin(key)), (2, 8, bin(value))])
}
fn schema() -> Vec<u8> {
    list(
        12,
        vec![
            rec(vec![(4, 8, bin(b"m")), (5, 5, int(1))]),
            rec(vec![(1, 5, int(6)), (3, 5, int(0)), (4, 8, bin(b"x"))]),
        ],
    )
}
fn column() -> Vec<u8> {
    rec(vec![
        (1, 5, int(6)),
        (2, 9, list(5, vec![int(0)])),
        (3, 9, list(8, vec![bin(b"x")])),
        (4, 5, int(0)),
        (5, 6, int(0)),
        (6, 6, int(0)),
        (7, 6, int(0)),
        (
            8,
            9,
            list(
                12,
                vec![kv(b"column-only", b"ignored by selected constructor")],
            ),
        ),
        (9, 6, int(4)),
        (
            12,
            12,
            rec(vec![
                (1, 8, bin(b"a")),
                (2, 8, bin(b"bb")),
                (5, 8, bin(b"123456789")),
                (6, 8, bin(b"")),
            ]),
        ),
        (
            13,
            9,
            list(
                12,
                vec![rec(vec![(1, 5, int(0)), (2, 5, int(0)), (3, 5, int(1))])],
            ),
        ),
        (
            16,
            12,
            rec(vec![
                (2, 9, list(6, vec![int(1), int(2)])),
                (3, 9, list(6, vec![int(3)])),
            ]),
        ),
        (
            17,
            12,
            rec(vec![(2, 9, list(5, vec![int(1), int(2), int(3)]))]),
        ),
    ])
}
fn fields(columns: usize) -> Vec<Field> {
    let chunks = (0..columns)
        .map(|_| rec(vec![(2, 6, int(4)), (3, 12, column())]))
        .collect();
    vec![
        (1, 5, int(2)),
        (2, 9, schema()),
        (3, 6, int(0)),
        (
            4,
            9,
            list(
                12,
                vec![rec(vec![
                    (1, 9, list(12, chunks)),
                    (2, 6, int(0)),
                    (3, 6, int(0)),
                    (
                        4,
                        9,
                        list(
                            12,
                            vec![rec(vec![(1, 5, int(0)), (2, 1, vec![]), (3, 2, vec![])])],
                        ),
                    ),
                ])],
            ),
        ),
        (5, 9, list(12, vec![kv(b"k", b"v")])),
        (6, 8, bin(b"writer")),
        (7, 9, list(12, vec![rec(vec![(1, 12, rec(vec![]))])])),
    ]
}
fn inspect(bytes: &[u8]) -> Result<super::FooterMetadataStats, FooterError<()>> {
    preflight_footer_allocations(bytes, &FooterLimits::default(), || Ok(()))
        .map(|(_, _, stats)| stats)
}

#[test]
fn selected_constructor_counts_are_distinct_from_wire_totals_and_allocate_nothing() {
    let bytes = rec(fields(1));
    let (result, allocations) = crate::adversarial::count_allocations(|| inspect(&bytes));
    let stats = result.unwrap();
    assert_eq!(
        (
            stats.row_groups,
            stats.column_capacity_slots,
            stats.sorting_slots
        ),
        (1, 1, 1)
    );
    assert_eq!(
        (
            stats.key_value_slots,
            stats.key_value_text_bytes,
            stats.created_by_bytes
        ),
        (1, 2, 6)
    );
    assert_eq!((stats.column_order_slots, stats.histogram_slots), (1, 3));
    assert_eq!(
        (stats.geospatial_boxes, stats.geospatial_type_slots),
        (1, 3)
    );
    assert_eq!(
        (
            stats.statistics_buffer_slots,
            stats.statistics_buffer_capacity_bytes
        ),
        (3, 25)
    );
    assert_eq!(allocations.calls, 0);
}

#[test]
fn incoherent_column_capacity_is_refused_before_a_metadata_constructor() {
    for count in [0, 2] {
        let bytes = rec(fields(count));
        assert!(preflight_footer(&bytes, &FooterLimits::default(), || Ok::<_, ()>(())).is_ok());
        let (result, allocations) = crate::adversarial::count_allocations(|| inspect(&bytes));
        assert!(matches!(
            result,
            Err(FooterError::Syntax {
                kind: FooterSyntax::UnadmittedField,
                ..
            })
        ));
        assert_eq!(allocations.calls, 0);
    }
}

#[test]
fn closed_constructor_profile_refuses_extensions_and_crypto_without_changing_neutral_preflight() {
    let additions = [
        (99, 5, int(1)),
        (8, 12, rec(vec![(1, 12, rec(vec![]))])),
        (9, 8, bin(b"signature")),
    ];
    for additional in additions {
        let mut input = fields(1);
        input.push(additional);
        let bytes = rec(input);
        assert!(preflight_footer(&bytes, &FooterLimits::default(), || Ok::<_, ()>(())).is_ok());
        let (result, allocations) = crate::adversarial::count_allocations(|| inspect(&bytes));
        assert!(matches!(
            result,
            Err(FooterError::Syntax {
                kind: FooterSyntax::UnadmittedField,
                ..
            })
        ));
        assert_eq!(allocations.calls, 0);
    }
}

#[test]
fn row_groups_must_follow_the_completed_schema_before_the_selected_builder() {
    let mut input = fields(1);
    input.swap(1, 3);
    let bytes = rec(input);
    assert!(preflight_footer(&bytes, &FooterLimits::default(), || Ok::<_, ()>(())).is_ok());
    assert!(matches!(
        inspect(&bytes),
        Err(FooterError::Syntax {
            kind: FooterSyntax::UnadmittedField,
            ..
        })
    ));
}

#[test]
fn external_column_file_path_refuses_before_owned_string_materialization() {
    let external = rec(vec![
        (1, 8, bin(b"external.parquet")),
        (2, 6, int(4)),
        (3, 12, column()),
    ]);
    let mut input = fields(1);
    input[3].2 = list(
        12,
        vec![rec(vec![
            (1, 9, list(12, vec![external])),
            (2, 6, int(0)),
            (3, 6, int(0)),
        ])],
    );
    let bytes = rec(input);
    assert!(preflight_footer(&bytes, &FooterLimits::default(), || Ok::<_, ()>(())).is_ok());
    let (result, allocations) = crate::adversarial::count_allocations(|| inspect(&bytes));
    assert!(matches!(
        result,
        Err(FooterError::Syntax {
            kind: FooterSyntax::UnadmittedField,
            ..
        })
    ));
    assert_eq!(allocations.calls, 0);
}

#[test]
fn duplicate_owned_fields_refuse_instead_of_pricing_only_the_last_value() {
    let mut input = fields(1);
    input.push((6, 8, bin(b"replacement")));
    let bytes = rec(input);
    let (result, allocations) = crate::adversarial::count_allocations(|| inspect(&bytes));
    assert!(matches!(
        result,
        Err(FooterError::Syntax {
            kind: FooterSyntax::DuplicateField,
            ..
        })
    ));
    assert_eq!(allocations.calls, 0);
}

#[test]
fn separate_inspection_profile_does_not_inherit_table_declaration_or_input_caps() {
    let mut input = fields(1);
    input[2].2 = int(1_000_000);
    let bytes = rec(input);
    // Declaration admission only: no rows/metadata constructor is invoked.
    assert!(preflight_footer(&bytes, &FooterLimits::default(), || Ok::<_, ()>(())).is_err());
    let limits = crate::inspection_footer_ceiling();
    let (out, allocations) = crate::adversarial::count_allocations(|| {
        crate::preflight_footer_inspection(&bytes, &limits, || Ok::<_, ()>(()))
    });
    assert_eq!(out.unwrap().0.declared_rows, 1_000_000);
    assert_eq!(allocations.calls, 0);
    assert_eq!(FooterLimits::default().max_rows, 16_384);

    let large = vec![b'x'; 300 * 1024];
    let mut input = fields(1);
    input[4].2 = list(12, vec![kv(b"k", &large)]);
    let bytes = rec(input);
    assert!(preflight_footer(&bytes, &FooterLimits::default(), || Ok::<_, ()>(())).is_err());
    let (out, allocations) = crate::adversarial::count_allocations(|| {
        crate::preflight_footer_inspection(&bytes, &limits, || Ok::<_, ()>(()))
    });
    assert_eq!(out.unwrap().2.key_value_text_bytes, large.len() + 1);
    assert_eq!(allocations.calls, 0);
    assert_eq!(FooterLimits::default().max_input_bytes, 256 * 1024);
}
