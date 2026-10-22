//! Independent wire generators and allocation probes. Hostile inputs are sent
//! only to the preflight, never to an upstream metadata materializer.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use parquet::file::metadata::ParquetMetaDataReader;
use parquet::file::properties::WriterProperties;
use parquet::file::writer::SerializedFileWriter;
use parquet::schema::parser::parse_message_type;

use crate::{FooterError, FooterLimits, FooterStats, FooterSyntax, preflight_footer};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AllocationStats {
    pub(crate) calls: usize,
    pub(crate) requested_bytes: usize,
    pub(crate) max_request: usize,
    pub(crate) live_requested_bytes: usize,
    pub(crate) peak_requested_bytes: usize,
    pub(crate) unmatched_deallocation_bytes: usize,
}
thread_local! {
    static COUNTING: Cell<bool> = const { Cell::new(false) };
    static ALLOCATIONS: Cell<AllocationStats> = const { Cell::new(AllocationStats {
        calls: 0, requested_bytes: 0, max_request: 0,
        live_requested_bytes: 0, peak_requested_bytes: 0, unmatched_deallocation_bytes: 0,
    }) };
}
struct CountingSystem;
#[global_allocator]
static ALLOCATOR: CountingSystem = CountingSystem;
fn note_allocation(bytes: usize) {
    let _ = COUNTING.try_with(|active| {
        if active.get() {
            let _ = ALLOCATIONS.try_with(|slot| {
                let mut stats = slot.get();
                stats.calls = stats.calls.saturating_add(1);
                stats.requested_bytes = stats.requested_bytes.saturating_add(bytes);
                stats.max_request = stats.max_request.max(bytes);
                stats.live_requested_bytes = stats.live_requested_bytes.saturating_add(bytes);
                stats.peak_requested_bytes =
                    stats.peak_requested_bytes.max(stats.live_requested_bytes);
                slot.set(stats);
            });
        }
    });
}
fn note_deallocation(bytes: usize) {
    let _ = COUNTING.try_with(|active| {
        if active.get() {
            let _ = ALLOCATIONS.try_with(|slot| {
                let mut stats = slot.get();
                stats.unmatched_deallocation_bytes = stats
                    .unmatched_deallocation_bytes
                    .saturating_add(bytes.saturating_sub(stats.live_requested_bytes));
                stats.live_requested_bytes = stats.live_requested_bytes.saturating_sub(bytes);
                slot.set(stats);
            });
        }
    });
}
// Peak accounting uses requested Layout sizes, with old and new realloc blocks
// overlapping conservatively. Test closures keep pre-existing owners alive and
// drop all new owners before the probe ends; this is not process memory or RSS.
// The allocator forwards every allocation unchanged. Per-thread counters cover
// only the synchronous tested call, excluding fixture creation/test reporting.
unsafe impl GlobalAlloc for CountingSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_allocation(layout.size());
        let value = unsafe { System.alloc(layout) };
        if value.is_null() {
            note_deallocation(layout.size());
        }
        value
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note_allocation(layout.size());
        let value = unsafe { System.alloc_zeroed(layout) };
        if value.is_null() {
            note_deallocation(layout.size());
        }
        value
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note_deallocation(layout.size());
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        note_allocation(size);
        let value = unsafe { System.realloc(ptr, layout, size) };
        note_deallocation(if value.is_null() { size } else { layout.size() });
        value
    }
}
pub(crate) fn count_allocations<T>(run: impl FnOnce() -> T) -> (T, AllocationStats) {
    assert!(!COUNTING.with(Cell::get), "allocation probes cannot nest");
    ALLOCATIONS.with(|slot| slot.set(AllocationStats::default()));
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            COUNTING.with(|active| active.set(false));
        }
    }
    let reset = Reset;
    COUNTING.with(|active| active.set(true));
    let value = run();
    COUNTING.with(|active| active.set(false));
    let stats = ALLOCATIONS.with(Cell::get);
    drop(reset);
    (value, stats)
}

// Compact protocol tags, encoded here independently from production helpers.
const TRUE: u8 = 1;
const FALSE: u8 = 2;
const BYTE: u8 = 3;
const I16: u8 = 4;
const I32: u8 = 5;
const I64: u8 = 6;
const DOUBLE: u8 = 7;
const BINARY: u8 = 8;
const LIST: u8 = 9;
const SET: u8 = 10;
const MAP: u8 = 11;
const STRUCT: u8 = 12;
const UUID: u8 = 13;
type Field = (i16, u8, Vec<u8>);
type LimitSetter = fn(&mut FooterLimits, usize);

fn unsigned(mut value: u64) -> Vec<u8> {
    let mut bytes = Vec::new();
    loop {
        let low = (value & 127) as u8;
        value >>= 7;
        bytes.push(low | if value == 0 { 0 } else { 128 });
        if value == 0 {
            return bytes;
        }
    }
}
fn integer(value: i64) -> Vec<u8> {
    unsigned(((value as u64) << 1) ^ ((value >> 63) as u64))
}
fn binary(bytes: &[u8]) -> Vec<u8> {
    let mut out = unsigned(bytes.len() as u64);
    out.extend_from_slice(bytes);
    out
}
fn structure(fields: impl IntoIterator<Item = Field>) -> Vec<u8> {
    let mut out = Vec::new();
    for (id, tag, value) in fields {
        // Delta=0 always supplies the explicit zig-zag i16 field ID.
        out.push(tag);
        out.extend(integer(i64::from(id)));
        out.extend(value);
    }
    out.push(0);
    out
}
fn collection(tag: u8, count: u64, body: &[u8]) -> Vec<u8> {
    let mut out = vec![((count.min(15) as u8) << 4) | tag];
    if count >= 15 {
        out.extend(unsigned(count));
    }
    out.extend_from_slice(body);
    out
}
fn list(tag: u8, items: &[Vec<u8>]) -> Vec<u8> {
    collection(tag, items.len() as u64, &items.concat())
}
fn map(count: u64, key: u8, value: u8, body: &[u8]) -> Vec<u8> {
    let mut out = unsigned(count);
    if count != 0 {
        out.push(key << 4 | value);
    }
    out.extend_from_slice(body);
    out
}
fn root_schema() -> Vec<u8> {
    structure([(4, BINARY, binary(b"schema")), (5, I32, integer(1))])
}
fn leaf_schema() -> Vec<u8> {
    structure([
        (1, I32, integer(2)), // INT64
        (3, I32, integer(0)), // REQUIRED
        (4, BINARY, binary(b"x")),
    ])
}
fn base_fields() -> Vec<Field> {
    vec![
        (1, I32, integer(1)),
        (2, LIST, list(STRUCT, &[root_schema(), leaf_schema()])),
        (3, I64, integer(0)),
        (4, LIST, list(STRUCT, &[])),
    ]
}
fn footer() -> Vec<u8> {
    structure(base_fields())
}
fn with_field(id: i16, tag: u8, value: Vec<u8>) -> Vec<u8> {
    let mut fields = base_fields();
    if let Some(field) = fields.iter_mut().find(|field| field.0 == id) {
        *field = (id, tag, value);
    } else {
        fields.push((id, tag, value));
    }
    structure(fields)
}
fn column_metadata(values: i64, additional: Vec<Field>) -> Vec<u8> {
    let mut fields = vec![
        (1, I32, integer(2)),
        (2, LIST, list(I32, &[integer(0)])),
        (3, LIST, list(BINARY, &[binary(b"x")])),
        (4, I32, integer(0)),
        (5, I64, integer(values)),
        (6, I64, integer(0)),
        (7, I64, integer(0)),
        (9, I64, integer(4)),
    ];
    for additional in additional {
        if let Some(old) = fields.iter_mut().find(|field| field.0 == additional.0) {
            *old = additional;
        } else {
            fields.push(additional);
        }
    }
    structure(fields)
}
fn row_group(rows: i64, column: Vec<u8>) -> Vec<u8> {
    let chunk = structure([(2, I64, integer(4)), (3, STRUCT, column)]);
    structure([
        (1, LIST, list(STRUCT, &[chunk])),
        (2, I64, integer(0)),
        (3, I64, integer(rows)),
    ])
}
fn footer_with_row_group(rows: i64, column: Vec<u8>) -> Vec<u8> {
    let mut fields = base_fields();
    fields[2].2 = integer(rows);
    fields[3].2 = list(STRUCT, &[row_group(rows, column)]);
    structure(fields)
}
fn accept(bytes: &[u8], limits: &FooterLimits) -> FooterStats {
    preflight_footer(bytes, limits, || Ok::<_, ()>(())).unwrap()
}
fn reject(bytes: &[u8]) {
    assert!(
        preflight_footer(bytes, &FooterLimits::default(), || Ok::<_, ()>(())).is_err(),
        "hostile bytes unexpectedly admitted: {bytes:?}"
    );
}
fn assert_syntax(bytes: &[u8], expected: FooterSyntax) {
    let result = preflight_footer(bytes, &FooterLimits::default(), || Ok::<_, ()>(()));
    assert!(
        matches!(result, Err(FooterError::Syntax { kind, .. }) if kind == expected),
        "{result:?}"
    );
}
fn assert_limit(bytes: &[u8], limits: &FooterLimits) {
    let result = preflight_footer(bytes, limits, || Ok::<_, ()>(()));
    assert!(
        matches!(result, Err(FooterError::Limit { .. })),
        "{result:?}"
    );
}

#[test]
fn trusted_writer_footer_and_independent_compact_fixture_are_both_admitted() {
    let mut bytes = Vec::new();
    let schema = Arc::new(parse_message_type("message fixture { REQUIRED INT64 x; }").unwrap());
    SerializedFileWriter::new(&mut bytes, schema, Arc::new(WriterProperties::default()))
        .unwrap()
        .close()
        .unwrap();
    assert_eq!(&bytes[bytes.len() - 4..], b"PAR1");
    let length =
        u32::from_le_bytes(bytes[bytes.len() - 8..bytes.len() - 4].try_into().unwrap()) as usize;
    let trusted = &bytes[bytes.len() - 8 - length..bytes.len() - 8];
    let stats = accept(trusted, &FooterLimits::default());
    assert_eq!(stats.schema_elements, 2);
    assert_eq!(stats.row_groups, 0);
    assert_eq!(stats.declared_rows, 0);
    // Only locally generated/trusted fixtures cross the upstream constructor.
    let decoded = ParquetMetaDataReader::decode_metadata(trusted).unwrap();
    assert_eq!(decoded.file_metadata().schema_descr().num_columns(), 1);
    let manual = footer();
    accept(&manual, &FooterLimits::default());
    let decoded = ParquetMetaDataReader::decode_metadata(&manual).unwrap();
    assert_eq!(decoded.file_metadata().schema_descr().num_columns(), 1);
}

#[test]
fn enormous_counts_and_lengths_refuse_without_heap_allocation() {
    let limits = FooterLimits::default();
    let mut inputs = Vec::new();
    for count in [
        16_385,
        i32::MAX as u64,
        i32::MAX as u64 + 1,
        u32::MAX as u64,
        u64::MAX,
    ] {
        inputs.push(with_field(2, LIST, collection(STRUCT, count, &[])));
        inputs.push(with_field(4, LIST, collection(STRUCT, count, &[])));
        inputs.push(with_field(100, MAP, map(count, BINARY, BINARY, &[])));
        inputs.push(with_field(100, BINARY, unsigned(count)));
    }
    for input in inputs {
        let (result, allocations) =
            count_allocations(|| preflight_footer(&input, &limits, || Ok::<_, ()>(())));
        assert!(result.is_err(), "advertised count/length was admitted");
        assert_eq!(allocations.calls, 0, "{allocations:?}");
        assert_eq!(allocations.max_request, 0);
        assert_eq!(allocations.requested_bytes, 0);
    }
    let valid = footer();
    let (result, allocations) =
        count_allocations(|| preflight_footer(&valid, &limits, || Ok::<_, ()>(())));
    assert!(result.is_ok());
    assert_eq!(allocations.calls, 0);
}

#[test]
fn malformed_varints_integer_narrowing_and_field_id_overflow_fail_closed() {
    assert_syntax(
        &with_field(1, I32, vec![0x82, 0]),
        FooterSyntax::OverlongVarint,
    );
    for outside in [i64::from(i32::MAX) + 1, i64::from(i32::MIN) - 1] {
        assert_syntax(
            &with_field(1, I32, integer(outside)),
            FooterSyntax::IntegerOverflow,
        );
    }
    for integer_bytes in [
        vec![0x80],
        vec![0x82, 0], // Redundant encoding of 1.
        vec![0x80; 11],
        vec![0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 2],
        integer(i64::from(i32::MAX) + 1),
        integer(i64::from(i32::MIN) - 1),
    ] {
        reject(&with_field(1, I32, integer_bytes));
    }
    for id in [i64::from(i16::MAX) + 1, i64::from(i16::MIN) - 1] {
        let mut input = footer();
        input.pop();
        input.push(I32);
        input.extend(integer(id));
        input.extend(integer(0));
        input.push(0);
        reject(&input);
    }
    let mut input = footer();
    input.pop();
    input.push(I32);
    input.extend(integer(i64::from(i16::MAX)));
    input.extend(integer(0));
    input.push(0x15); // Delta=1 after i16::MAX overflows the field ID.
    input.extend(integer(0));
    input.push(0);
    reject(&input);
    // Signed unknown integers/IDs retain the exact Compact range, rather than
    // applying semantic nonnegative-count policy to every integer.
    let mut fields = base_fields();
    fields.extend([
        (i16::MIN, I16, integer(i64::from(i16::MIN))),
        (0, I32, integer(i64::from(i32::MIN))),
        (i16::MAX, I64, integer(i64::MIN)),
    ]);
    accept(&structure(fields), &FooterLimits::default());
}

#[test]
fn every_known_root_wire_type_and_list_element_type_is_checked_even_when_empty() {
    for (field, expected) in [(1, I32), (2, LIST), (3, I64), (4, LIST), (6, BINARY)] {
        for wrong in [
            TRUE, BYTE, I16, I32, I64, DOUBLE, BINARY, LIST, SET, MAP, STRUCT, UUID,
        ] {
            if wrong != expected {
                assert_syntax(
                    &with_field(field, wrong, Vec::new()),
                    FooterSyntax::WrongFieldType,
                );
            }
        }
    }
    for field in [2, 4] {
        for wrong in [
            TRUE, BYTE, I16, I32, I64, DOUBLE, BINARY, LIST, SET, MAP, UUID,
        ] {
            assert_syntax(
                &with_field(field, LIST, collection(wrong, 0, &[])),
                FooterSyntax::WrongElementType,
            );
        }
        assert_syntax(&with_field(field, LIST, vec![0]), FooterSyntax::InvalidType); // An empty List still needs a valid element type.
    }
    for tag in [14, 15] {
        reject(&with_field(100, tag, Vec::new()));
    }
}

#[test]
fn complete_struct_termination_does_not_substitute_for_required_fields() {
    let reject = |bytes: &[u8]| assert_syntax(bytes, FooterSyntax::MissingRequiredField);
    for missing in 1..=4 {
        let mut fields = base_fields();
        fields.retain(|field| field.0 != missing);
        reject(&structure(fields));
    }
    let unnamed_root = structure([(5, I32, integer(1))]);
    reject(&with_field(
        2,
        LIST,
        list(STRUCT, &[unnamed_root, leaf_schema()]),
    ));
    let chunk = structure([
        (2, I64, integer(4)),
        (3, STRUCT, column_metadata(0, vec![])),
    ]);
    for missing in 1..=3 {
        let mut group = vec![
            (1, LIST, list(STRUCT, std::slice::from_ref(&chunk))),
            (2, I64, integer(0)),
            (3, I64, integer(0)),
        ];
        group.retain(|field| field.0 != missing);
        reject(&with_field(4, LIST, list(STRUCT, &[structure(group)])));
    }
}

#[test]
fn duplicate_known_unknown_and_nested_field_ids_never_replace_earlier_values() {
    let reject = |bytes: &[u8]| assert_syntax(bytes, FooterSyntax::DuplicateField);
    let mut fields = base_fields();
    fields.push((1, I32, integer(2)));
    reject(&structure(fields));
    let mut fields = base_fields();
    fields.extend([
        (100, BINARY, binary(b"first")),
        (100, BINARY, binary(b"second")),
    ]);
    reject(&structure(fields));
    let repeated_name = structure([
        (4, BINARY, binary(b"schema")),
        (5, I32, integer(1)),
        (4, BINARY, binary(b"replacement")),
    ]);
    reject(&with_field(
        2,
        LIST,
        list(STRUCT, &[repeated_name, leaf_schema()]),
    ));
    let mut fields = base_fields();
    fields.extend([(-10, I32, integer(1)), (-10, I32, integer(1))]);
    reject(&structure(fields));
}

#[test]
fn text_and_binary_policies_are_distinct_and_unknown_wire_kinds_are_traversed() {
    assert_syntax(
        &with_field(6, BINARY, binary(&[0xff])),
        FooterSyntax::InvalidUtf8,
    );
    let invalid_name = structure([(4, BINARY, binary(&[0xff])), (5, I32, integer(1))]);
    assert_syntax(
        &with_field(2, LIST, list(STRUCT, &[invalid_name, leaf_schema()])),
        FooterSyntax::InvalidUtf8,
    );
    let input = with_field(100, BINARY, binary(&[0xff, 0x80, 0]));
    let stats = accept(&input, &FooterLimits::default());
    assert_eq!(stats.binary_bytes - stats.text_bytes, 3);
    let stats_field = structure([(1, BINARY, binary(&[0xff, 0x80]))]);
    let column = column_metadata(0, vec![(12, STRUCT, stats_field)]);
    accept(&footer_with_row_group(0, column), &FooterLimits::default());

    let mut fields = base_fields();
    fields.extend([
        (100, TRUE, vec![]),
        (101, FALSE, vec![]),
        (102, BYTE, vec![255]),
        (103, DOUBLE, 1.5_f64.to_le_bytes().to_vec()),
        (104, UUID, vec![0xff; 16]),
        (105, LIST, list(I64, &[integer(-1), integer(2)])),
        (106, SET, list(I16, &[integer(-1)])),
        (
            107,
            MAP,
            map(1, I16, BINARY, &[integer(-1), binary(&[0xff])].concat()),
        ),
        (108, MAP, map(0, 0, 0, &[])),
        // Unknown structs use an opaque context: field ID 4 must not inherit
        // FileMetaData.row_groups or SchemaElement.name's known wire rules.
        (
            109,
            STRUCT,
            structure([(4, BINARY, binary(&[0xff])), (2, I32, integer(-1))]),
        ),
    ]);
    accept(&structure(fields), &FooterLimits::default());
    reject(&with_field(100, MAP, map(1, 0, 0, &[])));
    reject(&with_field(100, UUID, vec![0; 15]));
}

#[test]
fn empty_list_and_set_keep_element_types_while_empty_map_has_its_zero_encoding() {
    for container in [LIST, SET] {
        assert_syntax(
            &with_field(100, container, vec![0]),
            FooterSyntax::InvalidType,
        );
        for element in [
            TRUE, FALSE, BYTE, I16, I32, I64, DOUBLE, BINARY, LIST, SET, MAP, STRUCT, UUID,
        ] {
            accept(
                &with_field(100, container, collection(element, 0, &[])),
                &FooterLimits::default(),
            );
        }
    }
    // Known RowGroup lists also retain their Struct element tag when empty.
    accept(
        &with_field(4, LIST, list(STRUCT, &[])),
        &FooterLimits::default(),
    );
    accept(&with_field(100, MAP, vec![0]), &FooterLimits::default());
}

#[test]
fn extended_list_and_set_sizes_start_at_fifteen() {
    for container in [LIST, SET] {
        for count in [0, 14] {
            let mut extended = vec![0xf0 | BYTE, count];
            extended.resize(2 + usize::from(count), 0);
            assert_syntax(
                &with_field(100, container, extended),
                FooterSyntax::InvalidContainerSize,
            );
        }
        for count in [15, 16] {
            let mut extended = vec![0xf0 | BYTE, count];
            extended.resize(2 + usize::from(count), 0);
            accept(
                &with_field(100, container, extended),
                &FooterLimits::default(),
            );
        }
        accept(
            &with_field(100, container, collection(BYTE, 0, &[])),
            &FooterLimits::default(),
        );
    }
}

#[test]
fn boolean_collection_values_validate_all_elements_and_inline_bool_consumes_no_payload() {
    let reject = |bytes: &[u8]| assert_syntax(bytes, FooterSyntax::InvalidBoolean);
    for tag in [TRUE, FALSE] {
        accept(
            &with_field(100, LIST, collection(tag, 2, &[1, 2])),
            &FooterLimits::default(),
        );
        accept(
            &with_field(100, SET, collection(tag, 2, &[2, 1])),
            &FooterLimits::default(),
        );
        accept(
            &with_field(100, MAP, map(1, tag, tag, &[1, 2])),
            &FooterLimits::default(),
        );
        for bad in [0, 3, 255] {
            reject(&with_field(100, LIST, collection(tag, 2, &[1, bad])));
            reject(&with_field(100, SET, collection(tag, 1, &[bad])));
            reject(&with_field(
                100,
                MAP,
                map(1, tag, I32, &[vec![bad], integer(1)].concat()),
            ));
            reject(&with_field(
                100,
                MAP,
                map(1, I32, tag, &[integer(1), vec![bad]].concat()),
            ));
        }
    }
    let stats = structure([(7, TRUE, vec![]), (8, FALSE, vec![])]);
    let input = footer_with_row_group(0, column_metadata(0, vec![(12, STRUCT, stats)]));
    accept(&input, &FooterLimits::default());
}

#[test]
fn nested_known_shapes_require_typed_lists_single_union_members_and_empty_markers() {
    let logical = |physical, annotation| {
        let leaf = structure([
            (1, I32, integer(physical)),
            (3, I32, integer(0)),
            (4, BINARY, binary(b"x")),
            (10, STRUCT, annotation),
        ]);
        with_field(2, LIST, list(STRUCT, &[root_schema(), leaf]))
    };
    let empty_marker = structure([]);
    accept(
        &logical(6, structure([(1, STRUCT, empty_marker.clone())])),
        &FooterLimits::default(),
    );
    reject(&logical(6, structure([])));
    reject(&logical(
        6,
        structure([
            (1, STRUCT, empty_marker.clone()),
            (2, STRUCT, empty_marker.clone()),
        ]),
    ));
    reject(&logical(
        6,
        structure([(1, STRUCT, structure([(1, I32, integer(1))]))]),
    ));
    // LogicalType.Timestamp -> adjustedToUTC + TimeUnit union; those nested
    // required types cannot be guessed from otherwise valid Compact syntax.
    let unit = structure([(1, STRUCT, empty_marker.clone())]);
    accept(
        &logical(
            2,
            structure([(
                8,
                STRUCT,
                structure([(1, FALSE, vec![]), (2, STRUCT, unit)]),
            )]),
        ),
        &FooterLimits::default(),
    );
    let bad_unit = structure([
        (1, STRUCT, empty_marker.clone()),
        (2, STRUCT, empty_marker.clone()),
    ]);
    reject(&logical(
        2,
        structure([(
            8,
            STRUCT,
            structure([(1, TRUE, vec![]), (2, STRUCT, bad_unit)]),
        )]),
    ));
    reject(&logical(
        2,
        structure([(8, STRUCT, structure([(1, I32, integer(1))]))]),
    ));
    for field in [2, 3] {
        // encodings:list<i32>, path_in_schema:list<string>
        let wrong = if field == 2 { BINARY } else { I32 };
        reject(&footer_with_row_group(
            0,
            column_metadata(0, vec![(field, LIST, collection(wrong, 0, &[]))]),
        ));
    }
    let malformed_stats = structure([(7, BYTE, vec![1])]);
    reject(&footer_with_row_group(
        0,
        column_metadata(0, vec![(12, STRUCT, malformed_stats)]),
    ));
    let malformed_key_value = structure([(1, BINARY, binary(&[0xff]))]);
    reject(&with_field(5, LIST, list(STRUCT, &[malformed_key_value])));
    let column_order = structure([(1, STRUCT, structure([(1, I32, integer(1))]))]);
    reject(&with_field(7, LIST, list(STRUCT, &[column_order])));
}

#[test]
fn truncation_trailing_bytes_and_binary_extents_cannot_admit_a_prefix() {
    let valid = footer();
    for end in 0..valid.len() {
        reject(&valid[..end]);
    }
    for suffix in [&[0][..], &[0xff][..], b"PAR1"] {
        reject(&[valid.as_slice(), suffix].concat());
    }
    let mut too_short = unsigned(16);
    too_short.extend_from_slice(b"short");
    reject(&with_field(6, BINARY, too_short));
    // A known i32 inside the nested schema cannot borrow its successor as a
    // differently typed payload merely because the field ID is recognizable.
    let bad_schema = structure([(4, BINARY, binary(b"schema")), (5, I64, integer(1))]);
    reject(&with_field(
        2,
        LIST,
        list(STRUCT, &[bad_schema, leaf_schema()]),
    ));
}

#[test]
fn every_frozen_aggregate_and_local_budget_has_an_exact_and_one_smaller_boundary() {
    let input = footer();
    let stats = accept(&input, &FooterLimits::default());
    let boundaries: Vec<(&str, usize, LimitSetter)> = vec![
        ("input", stats.input_bytes, |p, n| p.max_input_bytes = n),
        ("depth", stats.depth, |p, n| p.max_depth = n),
        ("fields", stats.fields, |p, n| p.max_fields = n),
        ("fields per struct", 4, |p, n| p.max_fields_per_struct = n),
        ("container items", stats.max_container_items, |p, n| {
            p.max_container_items = n
        }),
        ("total container items", stats.container_items, |p, n| {
            p.max_total_container_items = n
        }),
        ("binary value", 6, |p, n| p.max_binary_bytes = n),
        ("total binary", stats.binary_bytes, |p, n| {
            p.max_total_binary_bytes = n
        }),
        ("work", stats.work_steps, |p, n| p.max_work_steps = n),
        ("schema elements", 2, |p, n| p.max_schema_elements = n),
    ];
    for (axis, exact, set) in boundaries {
        assert!(exact > 0, "boundary fixture needs positive {axis}");
        let mut policy = FooterLimits::default();
        set(&mut policy, exact);
        accept(&input, &policy);
        set(&mut policy, exact - 1);
        assert_limit(&input, &policy);
    }
    let input = footer_with_row_group(7, column_metadata(7, vec![]));
    let stats = accept(&input, &FooterLimits::default());
    assert_eq!(
        (
            stats.row_groups,
            stats.column_chunks,
            stats.declared_rows,
            stats.max_column_values
        ),
        (1, 1, 7, 7)
    );
    let boundaries: Vec<(usize, LimitSetter)> = vec![
        (1, |p, n| p.max_row_groups = n),
        (1, |p, n| p.max_columns_per_row_group = n),
        (1, |p, n| p.max_column_chunks = n),
        (7, |p, n| p.max_rows = n as u64),
        (7, |p, n| p.max_column_values = n as u64),
    ];
    for (exact, set) in boundaries {
        let mut policy = FooterLimits::default();
        set(&mut policy, exact);
        accept(&input, &policy);
        set(&mut policy, exact - 1);
        assert_limit(&input, &policy);
    }
}

#[test]
fn negative_known_counts_and_offsets_are_not_unknown_signed_integers() {
    reject(&with_field(3, I64, integer(-1)));
    let bad_root = structure([(4, BINARY, binary(b"schema")), (5, I32, integer(-1))]);
    reject(&with_field(
        2,
        LIST,
        list(STRUCT, &[bad_root, leaf_schema()]),
    ));
    reject(&footer_with_row_group(-1, column_metadata(0, vec![])));
    reject(&footer_with_row_group(0, column_metadata(-1, vec![])));
    for field in [6, 7, 9] {
        reject(&footer_with_row_group(
            0,
            column_metadata(0, vec![(field, I64, integer(-1))]),
        ));
    }
}

#[test]
fn deep_unknown_structs_containers_and_field_scratch_limits_refuse_boundedly() {
    let nested = |depth| {
        let mut node = structure([]);
        for _ in 0..depth {
            node = structure([(1, STRUCT, node)]);
        }
        with_field(100, STRUCT, node)
    };
    let input = nested(8);
    let stats = accept(&input, &FooterLimits::default());
    let mut limits = FooterLimits {
        max_depth: stats.depth,
        ..FooterLimits::default()
    };
    accept(&input, &limits);
    limits.max_depth -= 1;
    assert_limit(&input, &limits);
    assert_limit(&nested(40), &FooterLimits::default());
    let mut node = collection(I64, 1, &integer(1));
    for _ in 0..40 {
        node = collection(LIST, 1, &node);
    }
    reject(&with_field(100, LIST, node));
    let mut fields = base_fields();
    fields.extend((100..224).map(|id| (id, I32, integer(0))));
    let exact = structure(fields.clone());
    accept(&exact, &FooterLimits::default());
    fields.push((224, I32, integer(0)));
    let too_many = structure(fields);
    let (result, allocations) = count_allocations(|| {
        preflight_footer(&too_many, &FooterLimits::default(), || Ok::<_, ()>(()))
    });
    assert!(matches!(result, Err(FooterError::Limit { .. })));
    assert_eq!(allocations.calls, 0);
}

#[test]
fn zero_limits_stay_meaningful_and_policy_cannot_raise_shipped_ceilings() {
    let empty_rows = footer();
    let limits = FooterLimits {
        max_rows: 0,
        max_column_values: 0,
        max_row_groups: 0,
        max_column_chunks: 0,
        ..FooterLimits::default()
    };
    accept(&empty_rows, &limits);
    for set in [
        (|p: &mut FooterLimits| p.max_input_bytes += 1) as fn(&mut FooterLimits),
        |p| p.max_depth = 33,
        |p| p.max_fields_per_struct = 129,
        |p| p.max_work_steps += 1,
    ] {
        let mut limits = FooterLimits::default();
        set(&mut limits);
        assert!(matches!(
            preflight_footer(&empty_rows, &limits, || Ok::<_, ()>(())),
            Err(FooterError::InvalidPolicy { .. })
        ));
    }
}

#[test]
fn cancellation_preserves_the_exact_original_reason_and_never_yields_partial_stats() {
    let mut fields = base_fields();
    fields.push((100, LIST, list(I64, &vec![integer(0); 4_096])));
    let input = structure(fields);
    let mut completed_calls = 0;
    preflight_footer(&input, &FooterLimits::default(), || {
        completed_calls += 1;
        Ok::<_, &'static str>(())
    })
    .unwrap();
    assert!(completed_calls > 2);
    for cancel_at in [1, completed_calls / 2, completed_calls] {
        let mut calls = 0;
        let result = preflight_footer(&input, &FooterLimits::default(), || {
            calls += 1;
            if calls == cancel_at {
                Err("original-native-deadline-or-source-failure")
            } else {
                Ok(())
            }
        });
        assert!(matches!(
            result,
            Err(FooterError::Interrupted(
                "original-native-deadline-or-source-failure"
            ))
        ));
        assert_eq!(calls, cancel_at);
    }
}
