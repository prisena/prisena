use super::super::pages::CheckedPage;
use super::*;
use bytes::Bytes;
use parquet::basic::Encoding;
use parquet::column::page::Page;
use parquet::schema::parser::parse_message_type;
use std::sync::Arc;

struct Control;
impl PhysicalControl for Control {
    type Error = &'static str;
    type Permit = ();
    fn checkpoint(&mut self) -> std::result::Result<(), Self::Error> {
        Ok(())
    }
    fn reserve(&mut self, _: u64) -> std::result::Result<(), Self::Error> {
        Ok(())
    }
}
fn projection(schema: &str, leaves: &[usize]) -> Projection {
    let schema = SchemaDescriptor::new(Arc::new(parse_message_type(schema).unwrap()));
    let mut work = Work::new(PhysicalLimits::default().max_work_steps);
    let size = estimate(
        &schema,
        leaves,
        &PhysicalLimits::default(),
        ScalarPolicy::Original,
        &mut work,
        &mut Control,
    )
    .unwrap();
    build(
        &schema,
        leaves,
        size,
        ScalarPolicy::Original,
        &mut work,
        &mut Control,
    )
    .unwrap()
}
fn column(pairs: &[(i16, i16)]) -> CheckedColumn {
    let rows = pairs.iter().filter(|v| v.0 == 0).count() as u64;
    CheckedColumn {
        pages: vec![CheckedPage {
            page: Page::DataPageV2 {
                buf: Bytes::new(),
                num_values: pairs.len() as u32,
                encoding: Encoding::PLAIN,
                num_nulls: 0,
                num_rows: rows as u32,
                def_levels_byte_len: 0,
                rep_levels_byte_len: 0,
                is_compressed: false,
                statistics: None,
            },
            num_rows: rows as u32,
        }],
        levels: pairs.iter().map(|&(rep, def)| Level { rep, def }).collect(),
        num_rows: rows,
        num_values: pairs.len() as u64,
        expanded_binary_bytes: 0,
        decoded_bytes: 0,
        dictionary_bytes: 0,
        dictionary_values: 0,
        owned_bytes: 0,
        work_steps: 0,
    }
}
fn aligned(
    projection: &Projection,
    columns: &[CheckedColumn],
    rows: usize,
) -> std::result::Result<(), PhysicalError<&'static str>> {
    let limits = PhysicalLimits::default();
    align(
        projection,
        columns,
        rows,
        &limits,
        &mut Work::new(limits.max_work_steps),
        &mut Control,
    )
}
const STRUCT_MAP: &str = "message root { OPTIONAL group action { OPTIONAL INT64 scalar; OPTIONAL group attrs (MAP) { REPEATED group key_value { REQUIRED BINARY key (UTF8); OPTIONAL BINARY value (UTF8); } } } }";

#[test]
fn shared_struct_presence_is_reduced_per_root_row_across_repetition() {
    let projection = projection(STRUCT_MAP, &[0, 1, 2]);
    // action=null; action present/map empty/scalar null; action present with
    // two map entries, the first value null. Unequal scalar/map level lengths
    // are legitimate; only their shared ancestor's row presence must agree.
    let good = vec![
        column(&[(0, 0), (0, 1), (0, 2)]),
        column(&[(0, 0), (0, 2), (0, 3), (1, 3)]),
        column(&[(0, 0), (0, 2), (0, 3), (1, 4)]),
    ];
    aligned(&projection, &good, 3).unwrap();
    let bad = vec![
        column(&[(0, 1), (0, 1), (0, 2)]),
        column(&[(0, 0), (0, 2), (0, 3), (1, 3)]),
        column(&[(0, 0), (0, 2), (0, 3), (1, 4)]),
    ];
    assert!(matches!(
        aligned(&projection, &bad, 3),
        Err(PhysicalError::Invalid("shared-struct-presence"))
    ));
}

#[test]
fn map_clamp_distinguishes_null_empty_missing_entry_and_nullable_value() {
    let projection = projection(
        "message root { OPTIONAL group m (MAP) { REPEATED group key_value { REQUIRED BINARY key (UTF8); OPTIONAL BINARY value (UTF8); } } }",
        &[0, 1],
    );
    // null map / empty map / two entries, one nullable value.
    let good = vec![
        column(&[(0, 0), (0, 1), (0, 2), (1, 2)]),
        column(&[(0, 0), (0, 1), (0, 2), (1, 3)]),
    ];
    aligned(&projection, &good, 3).unwrap();
    for value in [
        column(&[(0, 1), (0, 1), (0, 2), (1, 3)]), // null != empty
        column(&[(0, 0), (0, 1), (0, 3)]),         // one missing entry
        column(&[(0, 0), (0, 1), (0, 1), (1, 3)]), // placeholder cannot acquire entries
    ] {
        let columns = vec![column(&[(0, 0), (0, 1), (0, 2), (1, 2)]), value];
        assert!(aligned(&projection, &columns, 3).is_err());
    }
    let missing_key = vec![
        column(&[(0, 0), (0, 1), (0, 1)]),
        column(&[(0, 0), (0, 1), (0, 3)]),
    ];
    assert!(matches!(
        aligned(&projection, &missing_key, 3),
        Err(PhysicalError::Invalid("map-entry-presence"))
    ));
}

#[test]
fn scalar_list_null_empty_and_null_elements_are_distinct() {
    let projection = projection(
        "message root { OPTIONAL group xs (LIST) { REPEATED group list { OPTIONAL INT64 element; } } }",
        &[0],
    );
    aligned(&projection, &[column(&[(0, 0), (0, 1), (0, 2), (1, 3)])], 3).unwrap();
    assert!(aligned(&projection, &[column(&[(0, 0), (1, 3)])], 1).is_err());
    let mut page_split = column(&[(0, 3), (1, 3)]);
    let make_page = |rows| CheckedPage {
        page: Page::DataPageV2 {
            buf: Bytes::new(),
            num_values: 1,
            encoding: Encoding::PLAIN,
            num_nulls: 0,
            num_rows: rows,
            def_levels_byte_len: 0,
            rep_levels_byte_len: 0,
            is_compressed: false,
            statistics: None,
        },
        num_rows: rows,
    };
    page_split.pages = vec![make_page(1), make_page(0)];
    assert!(matches!(
        aligned(&projection, &[page_split], 1),
        Err(PhysicalError::Invalid("page-record-boundary"))
    ));
}

#[test]
fn incomplete_map_and_unproved_nested_collection_shapes_are_refused_before_plan_allocation() {
    let cases = [
        (STRUCT_MAP, vec![1]),
        (
            "message root { OPTIONAL group m (MAP) { REPEATED group key_value { OPTIONAL BINARY key (UTF8); OPTIONAL BINARY value (UTF8); } } }",
            vec![0, 1],
        ),
        (
            "message root { OPTIONAL group xs (LIST) { REPEATED group list { OPTIONAL group element (LIST) { REPEATED group list { OPTIONAL INT64 element; } } } } }",
            vec![0],
        ),
    ];
    for (text, selected) in cases {
        let schema = SchemaDescriptor::new(Arc::new(parse_message_type(text).unwrap()));
        let result = estimate(
            &schema,
            &selected,
            &PhysicalLimits::default(),
            ScalarPolicy::Original,
            &mut Work::new(1_000_000),
            &mut Control,
        );
        assert!(matches!(result, Err(PhysicalError::Unsupported(_))));
    }
}

#[path = "hudi_v6_levels_tests.rs"]
mod hudi_v6;

#[test]
fn hudi_scalar_profile_is_exact_and_does_not_admit_other_units_or_widths() {
    let good = "message root { REQUIRED FLOAT f; REQUIRED DOUBLE d; REQUIRED INT32 day (DATE); REQUIRED INT64 stamp (TIMESTAMP(MICROS,true)); REQUIRED FIXED_LEN_BYTE_ARRAY(5) amount (DECIMAL(10,5)); REQUIRED INT64 stored_amount (DECIMAL(10,5)); }";
    let schema = SchemaDescriptor::new(Arc::new(parse_message_type(good).unwrap()));
    for options in [
        crate::physical::PhysicalOptions::default(),
        crate::physical::PhysicalOptions::gzip_pages(),
    ] {
        assert!(
            estimate_all(
                &schema,
                &PhysicalLimits::default(),
                &mut Work::new(100000),
                &mut Control,
                options
            )
            .is_err()
        );
    }
    estimate_all(
        &schema,
        &PhysicalLimits::default(),
        &mut Work::new(100000),
        &mut Control,
        crate::physical::PhysicalOptions::hudi_v6_cow(),
    )
    .unwrap();
    for declaration in [
        "REQUIRED INT64 ts (TIMESTAMP(MICROS,false));",
        "REQUIRED INT64 ts (TIMESTAMP(MILLIS,true));",
        "REQUIRED FIXED_LEN_BYTE_ARRAY(6) amount (DECIMAL(10,5));",
        "REQUIRED FIXED_LEN_BYTE_ARRAY(5) amount (DECIMAL(10,4));",
        "REQUIRED INT64 amount (DECIMAL(10,4));",
        "REQUIRED INT64 amount (DECIMAL(11,5));",
    ] {
        let schema = SchemaDescriptor::new(Arc::new(
            parse_message_type(&format!("message root {{ {declaration} }}")).unwrap(),
        ));
        assert!(matches!(
            estimate_all(
                &schema,
                &PhysicalLimits::default(),
                &mut Work::new(100000),
                &mut Control,
                crate::physical::PhysicalOptions::hudi_v6_cow()
            ),
            Err(PhysicalError::Unsupported(_))
        ));
    }
}
