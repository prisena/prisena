//! Hostile schema declarations go only to the allocation-free preflight.
use crate::{FooterError, FooterLimits, FooterSyntax, preflight_footer, preflight_footer_schema};

fn unsigned(mut value: u64) -> Vec<u8> {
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
fn integer(value: i64) -> Vec<u8> {
    unsigned(((value as u64) << 1) ^ ((value >> 63) as u64))
}
fn text(value: &str) -> Vec<u8> {
    let mut out = unsigned(value.len() as u64);
    out.extend_from_slice(value.as_bytes());
    out
}
fn record(fields: Vec<(i16, u8, Vec<u8>)>) -> Vec<u8> {
    let mut out = Vec::new();
    for (id, tag, body) in fields {
        out.push(tag);
        out.extend(integer(i64::from(id)));
        out.extend(body);
    }
    out.push(0);
    out
}
fn list(items: Vec<Vec<u8>>) -> Vec<u8> {
    let mut out = if items.len() < 15 {
        vec![((items.len() as u8) << 4) | 12]
    } else {
        let mut out = vec![0xfc];
        out.extend(unsigned(items.len() as u64));
        out
    };
    for item in items {
        out.extend(item);
    }
    out
}
fn node(
    name: &str,
    physical: Option<i64>,
    repetition: Option<i64>,
    children: Option<i64>,
) -> Vec<u8> {
    let mut fields = Vec::new();
    if let Some(value) = physical {
        fields.push((1, 5, integer(value)));
    }
    if let Some(value) = repetition {
        fields.push((3, 5, integer(value)));
    }
    fields.push((4, 8, text(name)));
    if let Some(value) = children {
        fields.push((5, 5, integer(value)));
    }
    record(fields)
}
fn footer(nodes: Vec<Vec<u8>>) -> Vec<u8> {
    record(vec![
        (1, 5, integer(2)),
        (2, 9, list(nodes)),
        (3, 6, integer(0)),
        (4, 9, list(Vec::new())),
    ])
}
fn preflight(bytes: &[u8]) -> Result<super::FooterSchemaStats, FooterError<()>> {
    preflight_footer_schema(bytes, &FooterLimits::default(), || Ok(())).map(|(_, schema)| schema)
}

#[test]
fn flattened_geometry_counts_constructor_children_and_repeated_leaf_path_copies() {
    let bytes = footer(vec![
        node("m", None, None, Some(2)),
        node("a", None, Some(0), Some(2)),
        node("x", Some(1), Some(0), None),
        node("y", Some(2), Some(1), None),
        node("void", None, Some(0), Some(0)),
    ]);
    let (out, allocations) = crate::adversarial::count_allocations(|| preflight(&bytes));
    let schema = out.unwrap();
    assert_eq!(schema.nodes, 5);
    assert_eq!(schema.groups, 3);
    assert_eq!(schema.leaves, 2);
    assert_eq!(schema.child_slots, 4);
    assert_eq!(schema.max_depth, 2);
    assert_eq!(schema.name_bytes, 8);
    assert_eq!(schema.leaf_path_components, 4);
    assert_eq!(schema.leaf_path_name_bytes, 4);
    assert_eq!(schema.leaf_path_capacity_slots, 8);
    assert_eq!(allocations.calls, 0);
}

#[test]
fn schema_name_and_path_quotes_count_utf8_bytes_not_characters() {
    let bytes = footer(vec![
        node("消息", None, None, Some(1)),
        node("组", None, Some(0), Some(1)),
        node("值", Some(6), Some(1), None),
    ]);
    let schema = preflight(&bytes).unwrap();
    assert_eq!(
        (
            schema.name_bytes,
            schema.leaf_path_name_bytes,
            schema.leaf_path_components
        ),
        (12, 6, 2)
    );
}

#[test]
fn empty_message_schema_has_no_descriptor_leaf_or_path_allocations() {
    let schema = preflight(&footer(vec![node("m", None, None, Some(0))])).unwrap();
    assert_eq!(
        (
            schema.nodes,
            schema.groups,
            schema.leaves,
            schema.child_slots
        ),
        (1, 1, 0, 0)
    );
    assert_eq!(
        (schema.leaf_path_components, schema.leaf_path_name_bytes),
        (0, 0)
    );
}

#[test]
fn malformed_flattened_topologies_refuse_without_allocating_or_materializing() {
    let cases = vec![
        vec![],
        vec![node("m", Some(1), None, None)],
        vec![
            node("m", None, None, Some(0)),
            node("orphan", Some(1), Some(0), None),
        ],
        vec![node("m", None, None, Some(1))],
        vec![
            node("m", None, None, Some(2)),
            node("x", Some(1), Some(0), None),
        ],
        vec![
            node("m", None, None, Some(1)),
            node("x", Some(1), None, None),
        ],
        vec![
            node("m", None, None, Some(1)),
            node("x", Some(1), Some(0), Some(1)),
        ],
        vec![
            node("m", None, None, Some(1)),
            node("x", Some(8), Some(0), None),
        ],
        vec![
            node("m", None, None, Some(1)),
            node("x", Some(1), Some(3), None),
        ],
    ];
    for nodes in cases {
        let bytes = footer(nodes);
        let (out, allocations) = crate::adversarial::count_allocations(|| preflight(&bytes));
        assert!(matches!(
            out,
            Err(FooterError::Syntax {
                kind: FooterSyntax::InvalidSchemaTopology,
                ..
            })
        ));
        assert_eq!(allocations.calls, 0);
    }
}

fn chain(depth: usize) -> Vec<u8> {
    let mut nodes = vec![node("m", None, None, Some(1))];
    for _ in 1..depth {
        nodes.push(node("g", None, Some(0), Some(1)));
    }
    nodes.push(node("x", Some(1), Some(0), None));
    footer(nodes)
}
#[test]
fn semantic_schema_depth_is_distinct_from_compact_wire_depth() {
    let admitted = chain(32);
    assert_eq!(preflight(&admitted).unwrap().max_depth, 32);
    let deeper = chain(33);
    // Legacy protocol-only behavior is unchanged: the list remains wire-flat.
    assert!(preflight_footer(&deeper, &FooterLimits::default(), || Ok::<_, ()>(())).is_ok());
    let (result, allocations) = crate::adversarial::count_allocations(|| preflight(&deeper));
    assert!(matches!(
        result,
        Err(FooterError::Syntax {
            kind: FooterSyntax::InvalidSchemaTopology,
            ..
        })
    ));
    assert_eq!(allocations.calls, 0);
}

#[test]
fn original_source_checkpoint_error_survives_before_any_schema_work() {
    let bytes = chain(2);
    let (out, allocations) = crate::adversarial::count_allocations(|| {
        preflight_footer_schema(&bytes, &FooterLimits::default(), || {
            Err::<(), _>("original source ended")
        })
    });
    assert_eq!(out, Err(FooterError::Interrupted("original source ended")));
    assert_eq!(allocations.calls, 0);
}
