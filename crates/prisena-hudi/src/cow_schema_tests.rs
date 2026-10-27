use super::*;
use crate::requested_layout::{measure, measure_with_failure};

fn encoded(schema: &str) -> Vec<u8> {
    let mut out = String::from("\"");
    for c in schema.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out.into_bytes()
}
fn text(bytes: &[u8]) -> Text<'_> {
    json::index(
        bytes,
        &JsonLimits {
            max_depth: 0,
            max_nodes: 1,
            ..JsonLimits::default()
        },
        || Ok::<_, ()>(()),
    )
    .unwrap()
    .text(0)
    .unwrap()
}
fn run(schema: &str) -> Result<OwnedSchema, Error<()>> {
    let source = encoded(schema);
    inspect(text(&source), &Limits::default(), || Ok(()))
}
fn record(fields: &str) -> String {
    format!(r#"{{"type":"record","name":"R","fields":[{fields}]}}"#)
}
fn children(out: &OwnedSchema, node: usize) -> Vec<usize> {
    let mut at = out.nodes()[node].child();
    let mut result = Vec::new();
    while let Some(id) = at {
        result.push(id);
        let next = out.nodes()[id].next();
        at = (next < out.nodes()[node].next()).then_some(next);
    }
    result
}
const SIMPLE: &str = r#"{"type":"record","name":"n.R","fields":[{"name":"id","type":"int"},{"name":"newField","type":["null","string"],"default":null}]}"#;

#[test]
fn six_latest_original_commit_declarations_admit_without_changing_source_authority() {
    use crate::cow_selection::{self as cow, SchemaSource};
    let mut count = 0;
    for fixture in crate::cow_selection_fixture_sources::ALL {
        let selection =
            cow::select(fixture.input, cow::Limits::default(), || Ok::<_, ()>(())).unwrap();
        let SchemaSource::Commit {
            active_ordinal,
            outer_declaration: Some(locator),
        } = selection.schema()
        else {
            assert_eq!(fixture.name, "v6_empty");
            continue;
        };
        let member = fixture.input.active.members[active_ordinal];
        assert!(member.name.starts_with(fixture.latest.unwrap()));
        assert!(
            member.payload.unwrap().len() <= 32 * 1024,
            "original native metadata input ceiling"
        );
        let original_encoded = locator.encoded_from(fixture.input).unwrap();
        let outer = text(original_encoded);
        let q = storage_quote(outer, &Limits::default()).unwrap();
        let (result, observed) = measure(|| inspect(outer, &Limits::default(), || Ok::<_, ()>(())));
        let out = result.unwrap();
        assert_eq!(observed.reallocations, 0);
        assert!(observed.requested <= q.peak_requested_bytes);
        assert!(observed.peak <= q.peak_requested_bytes);
        assert_eq!(Some(observed.live), out.retained_heap_bytes());
        assert_eq!(out.nodes()[0].kind(), PureNodeKind::Record);
        assert!(!out.nodes()[0].nullable());
        let root = children(&out, 0);
        assert_eq!(
            root.len(),
            if fixture.name == "v6_timebasedkeygen_nonhivestyle" {
                17
            } else {
                16
            }
        );
        assert_eq!(out.nodes().len(), if root.len() == 17 { 29 } else { 28 });
        assert_eq!(out.field_name(root[0]), Some("id"));
        assert!(root.iter().all(|id| out.nodes()[*id].nullable()));
        let decimal = root
            .iter()
            .find(|id| out.field_name(**id) == Some("decimalField"))
            .unwrap();
        assert_eq!(out.nodes()[*decimal].kind(), PureNodeKind::Decimal10_5);
        let array = root
            .iter()
            .find(|id| out.field_name(**id) == Some("arrayField"))
            .unwrap();
        let item = out.nodes()[*array].child().unwrap();
        assert_eq!(out.nodes()[item].kind(), PureNodeKind::Record);
        assert!(
            out.nodes()[item].nullable(),
            "retain declared nullable items even if physical is required"
        );
        assert_eq!(out.field_name(item), None);
        assert_eq!(children(&out, item).len(), 2);
        count += 1;
    }
    assert_eq!(count, 6);
}

#[test]
fn owned_field_order_types_nullability_and_evolved_declaration_remain_exact() {
    let base = run(&record(r#"{"name":"id","type":"int"}"#)).unwrap();
    let evolved = run(SIMPLE).unwrap();
    assert_eq!(children(&base, 0).len(), 1);
    let fields = children(&evolved, 0);
    assert_eq!(
        fields
            .iter()
            .map(|id| evolved.field_name(*id).unwrap())
            .collect::<Vec<_>>(),
        ["id", "newField"]
    );
    assert_eq!(evolved.nodes()[fields[0]].kind(), PureNodeKind::Int);
    assert!(!evolved.nodes()[fields[0]].nullable());
    assert!(evolved.nodes()[fields[1]].nullable());
    assert_eq!(evolved.nodes()[0].next(), evolved.nodes().len());
    assert_eq!(evolved.definition_name(0), Some("n.R"));
    // Source temporaries and Index were dropped by run(); no self-borrow remains.
    assert_eq!(evolved.field_name(fields[1]), Some("newField"));
}

#[test]
fn every_scalar_and_exact_logical_profile_is_explicit() {
    let fields = r#"{"name":"a","type":"boolean"},{"name":"b","type":"int"},{"name":"c","type":"long"},{"name":"d","type":"float"},{"name":"e","type":"double"},{"name":"f","type":"bytes"},{"name":"g","type":"string"},{"name":"h","type":{"type":"int","logicalType":"date"}},{"name":"i","type":{"type":"long","logicalType":"timestamp-micros"}},{"name":"j","type":{"type":"fixed","name":"D","size":5,"logicalType":"decimal","precision":10,"scale":5}}"#;
    let out = run(&record(fields)).unwrap();
    let actual = children(&out, 0)
        .iter()
        .map(|id| out.nodes()[*id].kind())
        .collect::<Vec<_>>();
    assert_eq!(
        actual,
        [
            PureNodeKind::Boolean,
            PureNodeKind::Int,
            PureNodeKind::Long,
            PureNodeKind::Float,
            PureNodeKind::Double,
            PureNodeKind::Bytes,
            PureNodeKind::String,
            PureNodeKind::Date,
            PureNodeKind::TimestampMicros,
            PureNodeKind::Decimal10_5
        ]
    );
    for ty in [
        r#"{"type":"long","logicalType":"date"}"#,
        r#"{"type":"int","logicalType":"timestamp-micros"}"#,
        r#"{"type":"long","logicalType":"timestamp-millis"}"#,
        r#"{"type":"bytes","logicalType":"decimal","precision":10,"scale":5}"#,
        r#"{"type":"string","logicalType":"uuid"}"#,
    ] {
        assert!(run(&record(&format!(r#"{{"name":"x","type":{ty}}}"#))).is_err());
    }
}

#[test]
fn fixed_width_precision_scale_and_all_unknown_semantics_refuse() {
    for changed in [
        r#""size":6"#,
        r#""precision":11"#,
        r#""scale":4"#,
        r#""size":"5""#,
        r#""size":5.0"#,
    ] {
        let original = r#"{"type":"fixed","name":"D","size":5,"logicalType":"decimal","precision":10,"scale":5}"#;
        let key = changed.split(':').next().unwrap();
        let old = match key {
            "\"size\"" => "\"size\":5",
            "\"precision\"" => "\"precision\":10",
            _ => "\"scale\":5",
        };
        let schema = record(&format!(
            r#"{{"name":"x","type":{}}}"#,
            original.replace(old, changed)
        ));
        assert!(run(&schema).is_err(), "{changed}");
    }
    for schema in [
        r#"{"type":"record","name":"R","aliases":["Old"],"fields":[{"name":"a","type":"int"}]}"#,
        r#"{"type":"record","name":"R","doc":"raw doc","fields":[{"name":"a","type":"int"}]}"#,
        r#"{"type":"record","name":"R","fields":[{"name":"a","type":"int","order":"descending"}]}"#,
        r#"{"type":"record","name":"R","fields":[{"name":"a","type":{"type":"int","unknown":true}}]}"#,
    ] {
        assert!(matches!(run(schema), Err(Error::Unsupported { .. })));
    }
}

#[test]
fn null_first_union_and_default_policy_are_not_general_evolution() {
    for ty in [
        r#"["int","null"]"#,
        r#"["null","int","long"]"#,
        r#"["null","null"]"#,
        r#"["null",["null","int"]]"#,
        r#"[null,"int"]"#,
        r#""null""#,
        r#""R""#,
    ] {
        assert!(
            run(&record(&format!(r#"{{"name":"a","type":{ty}}}"#))).is_err(),
            "{ty}"
        );
    }
    for default in [
        r#", "default":1"#,
        r#", "default":"x""#,
        r#", "default":{}"#,
        r#", "default":[]"#,
    ] {
        assert!(matches!(
            run(&record(&format!(
                r#"{{"name":"a","type":["null","int"]{default}}}"#
            ))),
            Err(Error::Unsupported {
                feature: "non-null field default",
                ..
            })
        ));
    }
    assert!(run(&record(r#"{"name":"a","type":["null","int"]}"#)).is_ok());
    assert!(
        run(&record(
            r#"{"name":"a","type":["null","int"],"default":null}"#
        ))
        .is_ok()
    );
    assert!(matches!(
        run(&record(r#"{"name":"a","type":"int","default":null}"#)),
        Err(Error::Invalid {
            field: "null default for nonnullable field",
            ..
        })
    ));
    assert!(
        run(r#"["null",{"type":"record","name":"R","fields":[{"name":"a","type":"int"}]}]"#)
            .is_err()
    );
}

#[test]
fn decoded_duplicate_fields_and_duplicate_json_keys_refuse() {
    assert!(matches!(
        run(&record(
            r#"{"name":"a","type":"int"},{"name":"\u0061","type":"long"}"#
        )),
        Err(Error::Invalid {
            field: "duplicate field name",
            ..
        })
    ));
    assert!(matches!(
        run(
            r#"{"type":"record","name":"R","fields":[{"name":"a","type":"int","ty\u0070e":"long"}]}"#
        ),
        Err(Error::Json(JsonError::Syntax {
            kind: json::JsonSyntax::DuplicateKey,
            ..
        }))
    ));
}

#[test]
fn fullname_namespace_inheritance_and_global_named_definition_uniqueness() {
    let out = run(r#"{"type":"record","name":"n.Root","namespace":"ignored","fields":[{"name":"a","type":{"type":"record","name":"Child","fields":[{"name":"x","type":"int"}]}},{"name":"b","type":{"type":"record","name":"Local","namespace":"","fields":[{"name":"x","type":"long"}]}}]}"#).unwrap();
    let fields = children(&out, 0);
    assert_eq!(out.definition_name(0), Some("n.Root"));
    assert_eq!(out.definition_name(fields[0]), Some("n.Child"));
    assert_eq!(out.definition_name(fields[1]), Some("Local"));
    let duplicate = r#"{"type":"record","name":"n.R","fields":[{"name":"a","type":{"type":"record","name":"Child","fields":[{"name":"x","type":"int"}]}},{"name":"b","type":{"type":"record","name":"n.Ch\u0069ld","fields":[{"name":"y","type":"long"}]}}]}"#;
    assert!(matches!(
        run(duplicate),
        Err(Error::Invalid {
            field: "duplicate named definition",
            ..
        })
    ));
    assert!(run(&record(r#"{"name":"x","type":{"type":"fixed","name":"R","size":5,"logicalType":"decimal","precision":10,"scale":5}}"#)).is_err());
    assert!(
        run(&record(r#"{"name":"x","type":"n.R"}"#)).is_err(),
        "named refs and recursion are unsupported even after a definition"
    );
}

#[test]
fn name_grammar_is_ascii_case_sensitive_and_never_repaired() {
    for name in ["", "1bad", "has-dash", "a..B", ".B", "a.", "中文"] {
        let schema = format!(
            r#"{{"type":"record","name":"{name}","fields":[{{"name":"a","type":"int"}}]}}"#
        );
        assert!(run(&schema).is_err(), "{name}");
    }
    for name in ["a.b", "1bad", "has-dash", "中文"] {
        assert!(run(&record(&format!(r#"{{"name":"{name}","type":"int"}}"#))).is_err());
    }
    for name in ["int", "ns.int", "null"] {
        assert!(
            run(&format!(
                r#"{{"type":"record","name":"{name}","fields":[{{"name":"a","type":"int"}}]}}"#
            ))
            .is_err()
        );
    }
    assert!(
        run(&record(
            r#"{"name":"A","type":"int"},{"name":"a","type":"int"}"#
        ))
        .is_ok()
    );
    assert!(run(r#"{"type":"record","name":"n.R","namespace":"bad..namespace","fields":[{"name":"a","type":"int"}]}"#).is_err());
}

#[test]
fn collections_preserve_nullable_items_values_and_one_repeated_ancestor() {
    let out = run(&record(r#"{"name":"a","type":{"type":"array","items":["null","string"]}},{"name":"b","type":{"type":"map","values":["null","int"]}}"#)).unwrap();
    let fields = children(&out, 0);
    for id in fields {
        let child = out.nodes()[id].child().unwrap();
        assert!(out.nodes()[child].nullable());
        assert_eq!(out.field_name(child), None);
    }
    for ty in [
        r#"{"type":"array","items":{"type":"array","items":"int"}}"#,
        r#"{"type":"array","items":{"type":"record","name":"Item","fields":[{"name":"m","type":{"type":"map","values":"int"}}]}}"#,
        r#"{"type":"map","values":{"type":"array","items":"int"}}"#,
    ] {
        assert!(matches!(
            run(&record(&format!(r#"{{"name":"x","type":{ty}}}"#))),
            Err(Error::Unsupported {
                feature: "nested repeated ancestor",
                ..
            })
        ));
    }
}

#[test]
fn malformed_shapes_and_unknown_named_enum_forms_refuse() {
    for schema in [
        "not json",
        "null",
        "[]",
        "{}",
        r#"{"type":"record","name":"R","fields":[]}"#,
        r#"{"type":"record","name":"R","fields":{}}"#,
        r#"{"type":"record","name":"R","fields":[{"name":"a"}]}"#,
        r#"{"type":"record","name":"R","fields":[{"name":1,"type":"int"}]}"#,
        r#"{"type":"record","name":"R","fields":[{"name":"a","type":{"type":"enum","name":"E","symbols":["A"]}}]}"#,
    ] {
        assert!(run(schema).is_err(), "{schema}");
    }
}

#[test]
fn semantic_depth_eight_and_nine_are_distinguished_from_json_nesting() {
    fn nested(depth: usize) -> String {
        let mut ty = "\"int\"".to_owned();
        for level in (0..depth).rev() {
            ty = format!(
                r#"{{"type":"record","name":"N{level}","fields":[{{"name":"f","type":{ty}}}]}}"#
            );
        }
        ty
    }
    let out = run(&nested(MAX_DEPTH)).unwrap();
    assert_eq!(out.nodes().len(), MAX_DEPTH + 1);
    assert!(matches!(
        run(&nested(MAX_DEPTH + 1)),
        Err(Error::Limit { axis: "depth", .. })
    ));
}

#[test]
fn actual_512_field_and_1024_node_boundaries_refuse_the_next_constructor() {
    fn wide(count: usize, arrays: usize) -> String {
        let fields = (0..count)
            .map(|id| {
                let ty = if id < arrays {
                    r#"{"type":"array","items":"int"}"#
                } else {
                    "\"int\""
                };
                format!(r#"{{"name":"f{id}","type":{ty}}}"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        record(&fields)
    }
    let at_fields = run(&wide(MAX_FIELDS, 0)).unwrap();
    assert_eq!(at_fields.stats().fields, MAX_FIELDS);
    assert!(matches!(
        run(&wide(MAX_FIELDS + 1, 0)),
        Err(Error::Limit { axis: "fields", .. })
    ));
    let at_nodes = run(&wide(MAX_FIELDS, MAX_FIELDS - 1)).unwrap();
    assert_eq!(at_nodes.nodes().len(), MAX_NODES);
    assert_eq!(at_nodes.stats().fields, MAX_FIELDS);
    assert!(matches!(
        run(&wide(MAX_FIELDS, MAX_FIELDS)),
        Err(Error::Limit { axis: "nodes", .. })
    ));
}

#[test]
fn allocation_free_prior_quote_and_exact_one_less_storage_hold() {
    let source = encoded(SIMPLE);
    let outer = text(&source);
    let (q, observed) = measure(|| storage_quote(outer, &Limits::default()).unwrap());
    assert_eq!(observed.requests, 0);
    assert_eq!(
        q.peak_requested_bytes,
        q.decoded_source_bytes
            + q.json_index_bytes
            + q.node_slots_bytes
            + q.definition_slots_bytes
            + q.names_bytes
            + q.text_scratch_bytes
    );
    let exact = Limits {
        storage_bytes: q.peak_requested_bytes,
        ..Limits::default()
    };
    let (out, observed) = measure(|| inspect(outer, &exact, || Ok::<_, ()>(())).unwrap());
    assert_eq!(observed.reallocations, 0);
    assert!(observed.requested <= q.peak_requested_bytes);
    assert!(observed.peak <= q.peak_requested_bytes);
    assert_eq!(Some(observed.live), out.retained_heap_bytes());
    let short = Limits {
        storage_bytes: q.peak_requested_bytes - 1,
        ..exact
    };
    let (result, observed) = measure(|| inspect(outer, &short, || Ok::<_, ()>(())));
    assert!(matches!(
        result,
        Err(Error::Quote(QuoteError::Limit("requested storage")))
    ));
    assert_eq!(observed.requests, 0);
    assert_eq!(observed.live, 0);
}

#[test]
fn every_narrow_axis_and_exact_work_node_field_name_limits_are_checked() {
    let source = encoded(SIMPLE);
    let outer = text(&source);
    let baseline = inspect(outer, &Limits::default(), || Ok::<_, ()>(())).unwrap();
    let stats = baseline.stats();
    let exact = Limits {
        outer_bytes: outer.encoded().len(),
        decoded_bytes: outer.decoded_len(),
        json_nodes: stats.json_nodes,
        nodes: stats.nodes,
        fields: stats.fields,
        name_bytes: stats.names_bytes,
        work_steps: stats.work_steps,
        ..Limits::default()
    };
    inspect(outer, &exact, || Ok::<_, ()>(())).unwrap();
    for short in [
        Limits {
            outer_bytes: exact.outer_bytes - 1,
            ..exact
        },
        Limits {
            decoded_bytes: exact.decoded_bytes - 1,
            ..exact
        },
        Limits {
            json_nodes: exact.json_nodes - 1,
            ..exact
        },
        Limits {
            nodes: exact.nodes - 1,
            ..exact
        },
        Limits {
            fields: exact.fields - 1,
            ..exact
        },
        Limits {
            name_bytes: exact.name_bytes - 1,
            ..exact
        },
        Limits {
            work_steps: exact.work_steps - 1,
            ..exact
        },
        Limits { depth: 0, ..exact },
    ] {
        let (result, observed) = measure(|| inspect(outer, &short, || Ok::<_, ()>(())));
        assert!(result.is_err(), "{short:?}");
        assert_eq!(observed.live, 0);
    }
    for wide in [
        Limits {
            outer_bytes: MAX_OUTER_BYTES + 1,
            ..Limits::default()
        },
        Limits {
            decoded_bytes: MAX_DECODED_BYTES + 1,
            ..Limits::default()
        },
        Limits {
            json_nodes: MAX_JSON_NODES + 1,
            ..Limits::default()
        },
        Limits {
            nodes: MAX_NODES + 1,
            ..Limits::default()
        },
        Limits {
            fields: MAX_FIELDS + 1,
            ..Limits::default()
        },
        Limits {
            depth: MAX_DEPTH + 1,
            ..Limits::default()
        },
        Limits {
            name_bytes: MAX_NAME_BYTES + 1,
            ..Limits::default()
        },
        Limits {
            work_steps: MAX_WORK_STEPS + 1,
            ..Limits::default()
        },
        Limits {
            storage_bytes: MAX_STORAGE_BYTES + 1,
            ..Limits::default()
        },
    ] {
        let (result, observed) = measure(|| inspect(outer, &wide, || Ok::<_, ()>(())));
        assert!(matches!(
            result,
            Err(Error::Quote(QuoteError::InvalidLimits))
        ));
        assert_eq!(observed.requests, 0);
    }
}

#[test]
fn every_observed_cancellation_prefix_preserves_original_error_and_drains_allocations() {
    use std::sync::Arc;
    let source = encoded(SIMPLE);
    let outer = text(&source);
    let mut checks = 0;
    inspect(outer, &Limits::default(), || {
        checks += 1;
        Ok::<_, Arc<u8>>(())
    })
    .unwrap();
    assert!(checks > 20);
    for stop in 0..checks {
        let identity = Arc::new(7);
        let mut calls = 0;
        let (result, observed) = measure(|| {
            inspect(outer, &Limits::default(), || {
                let ordinal = calls;
                calls += 1;
                if ordinal == stop {
                    Err(Arc::clone(&identity))
                } else {
                    Ok(())
                }
            })
        });
        assert!(Arc::ptr_eq(
            &result.unwrap_err().into_interrupted().unwrap(),
            &identity
        ));
        assert_eq!(observed.live, 0, "prefix {stop}");
    }
}

#[test]
fn every_fallible_constructor_failure_returns_an_owning_error_without_growth_or_leak() {
    let source = encoded(SIMPLE);
    let outer = text(&source);
    let (good, observed) = measure(|| inspect(outer, &Limits::default(), || Ok::<_, ()>(())));
    assert!(good.is_ok());
    assert_eq!(
        observed.requests, 6,
        "decoded/index/nodes/names/definitions/scratch reserve once"
    );
    assert_eq!(observed.reallocations, 0);
    drop(good);
    for fail in 1..=observed.requests {
        let (result, observed) = measure_with_failure(fail, || {
            inspect(outer, &Limits::default(), || Ok::<_, ()>(()))
        });
        assert!(matches!(
            result,
            Err(Error::Allocation | Error::Json(JsonError::Allocation { .. }))
        ));
        assert_eq!(observed.live, 0, "failure {fail}");
        assert_eq!(observed.reallocations, 0);
    }
}
