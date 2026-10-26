use super::*;
use crate::adversarial::count_allocations;
use crate::physical::PhysicalOptions;

fn hudi_projection(text: &str, selected: &[usize]) -> Projection {
    let schema = SchemaDescriptor::new(Arc::new(parse_message_type(text).unwrap()));
    let mut work = Work::new(1_000_000);
    let options = PhysicalOptions::hudi_v6_cow();
    let size = estimate_with_options(
        &schema,
        selected,
        &PhysicalLimits::default(),
        &mut work,
        &mut Control,
        options,
    )
    .unwrap();
    build_with_options(&schema, selected, size, &mut work, &mut Control, options).unwrap()
}
const LEGACY: &str = "message root { OPTIONAL group xs (LIST) { REPEATED group array { OPTIONAL BINARY a (UTF8); OPTIONAL INT32 b; } } }";
const STRUCT_VALUE: &str = "message root { OPTIONAL group m (MAP) { REPEATED group key_value { REQUIRED BINARY key (UTF8); OPTIONAL group value { OPTIONAL DOUBLE a; OPTIONAL BOOLEAN b; } } } }";

#[test]
fn hudi_legacy_list_struct_requires_every_sibling_entry_trace() {
    let p = hudi_projection(LEGACY, &[0, 1]);
    // null list / empty list / two non-null Struct entries with independent
    // nullable fields. The two leaves must share entry counts and boundaries.
    let a = [(0, 0), (0, 1), (0, 2), (1, 3)];
    let b = [(0, 0), (0, 1), (0, 3), (1, 2)];
    aligned(&p, &[column(&a), column(&b)], 3).unwrap();
    for wrong in [
        vec![(0, 0), (0, 1), (0, 3)],
        vec![(0, 1), (0, 1), (0, 3), (1, 2)],
        vec![(0, 0), (0, 1), (0, 1), (1, 2)],
    ] {
        assert!(aligned(&p, &[column(&a), column(&wrong)], 3).is_err());
    }
}
#[test]
fn hudi_map_struct_nullness_is_per_entry_not_per_root_row() {
    let p = hudi_projection(STRUCT_VALUE, &[0, 1, 2]);
    let key = [(0, 0), (0, 1), (0, 2), (1, 2), (1, 2)];
    // Three entries: null value Struct; present Struct/a null; present/b null.
    let a = [(0, 0), (0, 1), (0, 2), (1, 3), (1, 4)];
    let b = [(0, 0), (0, 1), (0, 2), (1, 4), (1, 3)];
    aligned(&p, &[column(&key), column(&a), column(&b)], 3).unwrap();
    let wrong_struct = [(0, 0), (0, 1), (0, 3), (1, 4), (1, 3)];
    assert!(matches!(
        aligned(&p, &[column(&key), column(&a), column(&wrong_struct)], 3),
        Err(PhysicalError::Invalid("repeated-struct-presence"))
    ));
    let wrong_entry = [(0, 0), (0, 1), (0, 1), (1, 4), (1, 3)];
    assert!(aligned(&p, &[column(&key), column(&a), column(&wrong_entry)], 3).is_err());
}
#[test]
fn all_leaf_shape_is_heap_free_profile_closed_and_projection_complete() {
    for text in [LEGACY, STRUCT_VALUE] {
        let schema = SchemaDescriptor::new(Arc::new(parse_message_type(text).unwrap()));
        for options in [PhysicalOptions::default(), PhysicalOptions::gzip_pages()] {
            let (result, allocation) = count_allocations(|| {
                estimate_all(
                    &schema,
                    &PhysicalLimits::default(),
                    &mut Work::new(1_000_000),
                    &mut Control,
                    options,
                )
            });
            assert!(matches!(result, Err(PhysicalError::Unsupported(_))));
            assert_eq!(allocation.calls, 0);
        }
        let mut work = Work::new(1_000_000);
        let (result, allocation) = count_allocations(|| {
            estimate_all(
                &schema,
                &PhysicalLimits::default(),
                &mut work,
                &mut Control,
                PhysicalOptions::hudi_v6_cow(),
            )
        });
        let shape = result.unwrap();
        assert_eq!(shape.leaves, schema.num_columns());
        assert_eq!(allocation.calls, 0);
        let exact = work.steps();
        estimate_all(
            &schema,
            &PhysicalLimits::default(),
            &mut Work::new(exact),
            &mut Control,
            PhysicalOptions::hudi_v6_cow(),
        )
        .unwrap();
        assert!(matches!(
            estimate_all(
                &schema,
                &PhysicalLimits::default(),
                &mut Work::new(exact - 1),
                &mut Control,
                PhysicalOptions::hudi_v6_cow()
            ),
            Err(PhysicalError::Limit("work"))
        ));
        let (result, allocation) = count_allocations(|| {
            estimate_with_options(
                &schema,
                &[0],
                &PhysicalLimits::default(),
                &mut Work::new(1_000_000),
                &mut Control,
                PhysicalOptions::hudi_v6_cow(),
            )
        });
        assert!(matches!(result, Err(PhysicalError::Unsupported(_))));
        assert_eq!(allocation.calls, 0);
    }
}
#[test]
fn complete_shape_refuses_unsupported_unselected_types() {
    let schema = SchemaDescriptor::new(Arc::new(
        parse_message_type("message root { REQUIRED INT32 id; OPTIONAL INT96 other; }").unwrap(),
    ));
    let (result, allocation) = count_allocations(|| {
        estimate_all(
            &schema,
            &PhysicalLimits::default(),
            &mut Work::new(1_000_000),
            &mut Control,
            PhysicalOptions::hudi_v6_cow(),
        )
    });
    assert!(matches!(
        result,
        Err(PhysicalError::Unsupported("selected-scalar-type"))
    ));
    assert_eq!(allocation.calls, 0);
}
