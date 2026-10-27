use super::*;
use crate::requested_layout::{measure, measure_with_failure};
use std::cell::Cell;

const HEADER: &[u8] =
    include_bytes!("../checks/cow_schema_inner/testdata/parquet-log-writer-schema.json");
const USER: &[u8] = include_bytes!("../checks/cow_schema_inner/testdata/latest-user-schema.json");
const SIMPLE: &[u8] =
    br#"{"type":"record","name":"R","fields":[{"name":"a","type":["null","int"],"default":null}]}"#;
const META: [&str; 5] = [
    "_hoodie_commit_time",
    "_hoodie_commit_seqno",
    "_hoodie_record_key",
    "_hoodie_partition_path",
    "_hoodie_file_name",
];
fn header() -> &'static str {
    std::str::from_utf8(HEADER).unwrap()
}
fn children(out: &OwnedSchema, root: usize) -> Vec<usize> {
    let mut children = Vec::new();
    let mut at = out.nodes()[root].child();
    while let Some(id) = at {
        children.push(id);
        let next = out.nodes()[id].next();
        at = (next < out.nodes()[root].next()).then_some(next);
    }
    children
}
fn run(bytes: &[u8], form: InnerSchemaForm) -> Result<OwnedSchema, Error<()>> {
    inspect_inner(bytes, form, &Limits::default(), || Ok(()))
}
// Synthetic OUTER encoding is used only for old-entry regression/refusal tests,
// never to admit an inner header or to invent its original source provenance.
fn outer_encoding(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![b'"'];
    for b in bytes {
        match *b {
            b'"' | b'\\' => {
                out.push(b'\\');
                out.push(*b);
            }
            b'\n' => out.extend_from_slice(br"\n"),
            b'\r' => out.extend_from_slice(br"\r"),
            b'\t' => out.extend_from_slice(br"\t"),
            _ => out.push(*b),
        }
    }
    out.push(b'"');
    out
}
fn outer_text(bytes: &[u8]) -> Text<'_> {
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

#[test]
fn real_2906_byte_header_preserves_all_five_meta_and_all_sixteen_user_fields() {
    assert_eq!(HEADER.len(), 2906);
    let q = inner_storage_quote(HEADER.len(), &Limits::default()).unwrap();
    let (result, profile) = measure(|| run(HEADER, InnerSchemaForm::FullStoredMetadata));
    let schema = result.unwrap();
    let fields = children(&schema, 0);
    assert_eq!(fields.len(), 21);
    assert_eq!(schema.nodes().len(), 33);
    assert_eq!(schema.stats().fields, 30);
    assert_eq!(schema.stats().outer_encoded_bytes, 0);
    assert_eq!(schema.stats().decoded_bytes, HEADER.len());
    assert_eq!(schema.allocation_quote(), q);
    for (id, name) in fields[..5].iter().zip(META) {
        assert_eq!(schema.field_name(*id), Some(name));
        assert_eq!(schema.nodes()[*id].kind(), PureNodeKind::String);
        assert!(schema.nodes()[*id].nullable());
    }
    assert_eq!(schema.field_name(fields[5]), Some("id"));
    assert_eq!(
        schema.field_name(*fields.last().unwrap()),
        Some("byteField")
    );
    assert_eq!(
        q.decoded_source_bytes, 0,
        "no copied/requoted original header"
    );
    assert_eq!(
        profile.requests, 5,
        "index/nodes/names/definitions/scratch only"
    );
    assert_eq!(profile.reallocations, 0);
    assert!(profile.requested <= q.peak_requested_bytes && profile.peak <= q.peak_requested_bytes);
    assert_eq!(Some(profile.live), schema.retained_heap_bytes());
}

#[test]
fn explicit_user_form_has_no_header_fallback_or_metadata_stripping() {
    let schema = run(USER, InnerSchemaForm::UserFields).unwrap();
    let fields = children(&schema, 0);
    assert_eq!(fields.len(), 16);
    assert_eq!(schema.field_name(fields[0]), Some("id"));
    assert!(
        run(USER, InnerSchemaForm::FullStoredMetadata).is_err(),
        "no fabricated meta prefix"
    );
    assert!(
        run(HEADER, InnerSchemaForm::UserFields).is_err(),
        "header is not a user schema"
    );
    let without_docs = header().replace(",\"doc\":\"\"", "");
    let error = run(without_docs.as_bytes(), InnerSchemaForm::UserFields).unwrap_err();
    assert!(matches!(
        error,
        Error::Unsupported {
            feature: "reserved field outside stored metadata prefix",
            ..
        }
    ));
    assert!(run(without_docs.as_bytes(), InnerSchemaForm::FullStoredMetadata).is_ok());
}

#[test]
fn original_outer_entry_still_refuses_real_header_doc_at_original_decoded_offset() {
    let quoted = outer_encoding(HEADER);
    let outer = outer_text(&quoted);
    let error = inspect(outer, &Limits::default(), || Ok::<_, ()>(())).unwrap_err();
    assert_eq!(
        error,
        Error::Unsupported {
            feature: "attribute (including aliases/doc/order)",
            offset: header().find("\"doc\"").unwrap(),
        }
    );
    // Original outer requested-Layout/decoded-copy family stays unchanged.
    let source = outer_encoding(SIMPLE);
    let outer = outer_text(&source);
    let q = storage_quote(outer, &Limits::default()).unwrap();
    let (result, profile) = measure(|| inspect(outer, &Limits::default(), || Ok::<_, ()>(())));
    let schema = result.unwrap();
    assert_eq!(profile.requests, 6);
    assert_eq!(profile.reallocations, 0);
    assert_eq!(q.decoded_source_bytes, SIMPLE.len());
    assert_eq!(schema.stats().outer_encoded_bytes, source.len());
    assert!(profile.requested <= q.peak_requested_bytes && profile.peak <= q.peak_requested_bytes);
    assert_eq!(Some(profile.live), schema.retained_heap_bytes());
}

#[test]
fn empty_doc_exception_is_only_the_full_root_fixed_five_field_positions() {
    let six = header().replacen(r#"{"name":"id","type"#, r#"{"name":"id","doc":"","type"#, 1);
    let nested = header().replacen(
        r#"{"name":"arr_struct_f1","type"#,
        r#"{"name":"arr_struct_f1","doc":"","type"#,
        1,
    );
    let root = header().replacen(
        r#"{"type":"record","name"#,
        r#"{"type":"record","doc":"","name"#,
        1,
    );
    for source in [six, nested, root] {
        let error = run(source.as_bytes(), InnerSchemaForm::FullStoredMetadata).unwrap_err();
        assert!(matches!(
            error,
            Error::Unsupported {
                feature: "attribute (including aliases/doc/order)",
                ..
            }
        ));
    }
    let user_doc = br#"{"type":"record","name":"R","fields":[{"name":"a","type":"int","doc":""}]}"#;
    assert!(run(user_doc, InnerSchemaForm::UserFields).is_err());
}

#[test]
fn fixed_prefix_names_order_nullable_string_type_and_minimum_length_are_explicit() {
    for source in [
        header().replacen("_hoodie_commit_time", "not_standard", 1),
        header().replacen("_hoodie_commit_seqno", "_hoodie_record_key", 1),
        header().replacen(r#"["null","string"]"#, r#"["null","long"]"#, 1),
        header().replacen(r#"["null","string"]"#, r#""string""#, 1),
    ] {
        assert!(run(source.as_bytes(), InnerSchemaForm::FullStoredMetadata).is_err());
    }
    let short = br#"{"type":"record","name":"R","fields":[{"name":"_hoodie_commit_time","type":["null","string"]}]}"#;
    assert!(matches!(
        run(short, InnerSchemaForm::FullStoredMetadata),
        Err(Error::Invalid {
            field: "complete stored metadata prefix",
            ..
        })
    ));
    let extra = header().replacen(
        r#"{"name":"id","type"#,
        r#"{"name":"_hoodie_operation","type"#,
        1,
    );
    assert!(matches!(
        run(extra.as_bytes(), InnerSchemaForm::FullStoredMetadata),
        Err(Error::Unsupported {
            feature: "reserved field outside stored metadata prefix",
            ..
        })
    ));
}

#[test]
fn nonempty_or_nonstrings_docs_and_nonnull_defaults_refuse_at_original_inner_spans() {
    let bad = header().replacen(r#""doc":"""#, r#""doc":"not-empty""#, 1);
    assert_eq!(
        run(bad.as_bytes(), InnerSchemaForm::FullStoredMetadata).unwrap_err(),
        Error::Unsupported {
            feature: "empty stored metadata field doc",
            offset: bad.find("\"not-empty\"").unwrap(),
        }
    );
    for doc in ["null", "0", "false", "{}", "[]"] {
        let bad = header().replacen(r#""doc":"""#, &format!("\"doc\":{doc}"), 1);
        assert!(matches!(
            run(bad.as_bytes(), InnerSchemaForm::FullStoredMetadata),
            Err(Error::Unsupported {
                feature: "empty stored metadata field doc",
                ..
            })
        ));
    }
    let default = header().replacen(r#""default":null"#, r#""default":"""#, 1);
    assert!(matches!(
        run(default.as_bytes(), InnerSchemaForm::FullStoredMetadata),
        Err(Error::Unsupported {
            feature: "non-null field default",
            ..
        })
    ));
}

#[test]
fn shared_grammar_shapes_errors_and_inner_offsets_match_original_outer_decoding() {
    for source in [
        b"not json".as_slice(), b"null", b"[]", b"{}",
        br#"{"type":"record","name":"R","fields":[{"name":"a","type":"int","ty\u0070e":"long"}]}"#,
        br#"{"type":"record","name":"R","fields":[{"name":"a","type":["int","null"]}]}"#,
        br#"{"type":"record","name":"R","fields":[{"name":"a","type":{"type":"enum","name":"E","symbols":["A"]}}]}"#,
        br#"{"type":"record","name":"R","fields":[{"name":"a","type":["null","int"],"default":1}]}"#,
        br#"{"type":"record","name":"R","fields":[{"name":"a","type":{"type":"long","logicalType":"timestamp-millis"}}]}"#,
        br#"{"type":"record","name":"R","fields":[{"name":"a","type":{"type":"array","items":{"type":"map","values":"int"}}}]}"#,
    ] {
        let quoted = outer_encoding(source); let outer = outer_text(&quoted);
        let expected = inspect(outer, &Limits::default(), || Ok::<_, ()>(())).unwrap_err();
        assert_eq!(run(source, InnerSchemaForm::UserFields).unwrap_err(), expected);
    }
    assert!(matches!(
        run(&[b'{', 0xff, b'}'], InnerSchemaForm::UserFields),
        Err(Error::Json(_))
    ));
    let mut trailing = SIMPLE.to_vec();
    trailing.extend_from_slice(b" false");
    assert!(matches!(
        run(&trailing, InnerSchemaForm::UserFields),
        Err(Error::Json(_))
    ));
}

#[test]
fn independent_prior_quote_is_allocation_free_and_omits_exactly_owned_source_copy() {
    let quoted = outer_encoding(SIMPLE);
    let outer = outer_text(&quoted);
    let outer_q = storage_quote(outer, &Limits::default()).unwrap();
    let (inner_q, profile) = measure_with_failure(1, || {
        inner_storage_quote(SIMPLE.len(), &Limits::default()).unwrap()
    });
    assert_eq!(
        (profile.requests, profile.reallocations, profile.live),
        (0, 0, 0)
    );
    assert_eq!(inner_q.decoded_source_bytes, 0);
    assert_eq!(
        outer_q.peak_requested_bytes - inner_q.peak_requested_bytes,
        SIMPLE.len()
    );
    assert_eq!(
        inner_q.peak_requested_bytes,
        inner_q.json_index_bytes
            + inner_q.node_slots_bytes
            + inner_q.definition_slots_bytes
            + inner_q.names_bytes
            + inner_q.text_scratch_bytes
    );
    assert!(inner_storage_quote(MAX_DECODED_BYTES, &Limits::default()).is_ok());
    assert!(matches!(
        inner_storage_quote(MAX_DECODED_BYTES + 1, &Limits::default()),
        Err(QuoteError::Limit("decoded bytes"))
    ));
    assert!(
        inner_storage_quote(
            SIMPLE.len(),
            &Limits {
                outer_bytes: 0,
                ..Limits::default()
            }
        )
        .is_ok()
    );
    assert_eq!(
        inner_storage_quote(
            SIMPLE.len(),
            &Limits {
                outer_bytes: MAX_OUTER_BYTES + 1,
                ..Limits::default()
            }
        ),
        Err(QuoteError::InvalidLimits)
    );
}

#[test]
fn exact_prior_storage_and_one_less_refusal_precede_every_allocation() {
    let q = inner_storage_quote(HEADER.len(), &Limits::default()).unwrap();
    let exact = Limits {
        storage_bytes: q.peak_requested_bytes,
        ..Limits::default()
    };
    let (_, profile) = measure(|| {
        let result = inspect_inner(HEADER, InnerSchemaForm::FullStoredMetadata, &exact, || {
            Ok::<_, ()>(())
        })
        .unwrap();
        drop(result);
    });
    assert_eq!(profile.requests, 5);
    assert_eq!(profile.reallocations, 0);
    assert_eq!(profile.live, 0);
    let short = Limits {
        storage_bytes: q.peak_requested_bytes - 1,
        ..exact
    };
    let (result, profile) = measure_with_failure(1, || {
        inspect_inner(HEADER, InnerSchemaForm::FullStoredMetadata, &short, || {
            Ok::<_, ()>(())
        })
    });
    assert!(matches!(
        result,
        Err(Error::Quote(QuoteError::Limit("requested storage")))
    ));
    assert_eq!(
        (profile.requests, profile.reallocations, profile.live),
        (0, 0, 0)
    );
}

#[test]
fn every_inner_narrow_axis_including_exact_work_reuses_the_original_limits() {
    let baseline = run(HEADER, InnerSchemaForm::FullStoredMetadata).unwrap();
    let stats = baseline.stats();
    let exact = Limits {
        outer_bytes: 0,
        decoded_bytes: HEADER.len(),
        json_nodes: stats.json_nodes,
        nodes: stats.nodes,
        fields: stats.fields,
        name_bytes: stats.names_bytes,
        work_steps: stats.work_steps,
        ..Limits::default()
    };
    inspect_inner(HEADER, InnerSchemaForm::FullStoredMetadata, &exact, || {
        Ok::<_, ()>(())
    })
    .unwrap();
    for short in [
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
        let (result, profile) = measure(|| {
            inspect_inner(HEADER, InnerSchemaForm::FullStoredMetadata, &short, || {
                Ok::<_, ()>(())
            })
        });
        assert!(result.is_err());
        assert_eq!(profile.live, 0);
    }
    for wide in [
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
        let (result, profile) = measure_with_failure(1, || {
            inspect_inner(SIMPLE, InnerSchemaForm::UserFields, &wide, || {
                Ok::<_, ()>(())
            })
        });
        assert!(matches!(
            result,
            Err(Error::Quote(QuoteError::InvalidLimits))
        ));
        assert_eq!(profile.requests, 0);
    }
}

#[test]
fn all_five_fallible_constructors_use_the_single_existing_observer_and_drain() {
    let (result, good) = measure(|| run(HEADER, InnerSchemaForm::FullStoredMetadata));
    assert!(result.is_ok());
    assert_eq!(good.requests, 5);
    assert_eq!(good.reallocations, 0);
    drop(result);
    for fail in 1..=good.requests {
        let (result, profile) =
            measure_with_failure(fail, || run(HEADER, InnerSchemaForm::FullStoredMetadata));
        assert!(matches!(
            result,
            Err(Error::Allocation | Error::Json(JsonError::Allocation { .. }))
        ));
        assert_eq!(profile.requests, fail);
        assert_eq!(profile.reallocations, 0);
        assert_eq!(profile.live, 0);
    }
}

#[test]
fn every_inner_checkpoint_preserves_original_box_error_and_stops_without_recheck() {
    let checks = Cell::new(0usize);
    inspect_inner(
        SIMPLE,
        InnerSchemaForm::UserFields,
        &Limits::default(),
        || {
            checks.set(checks.get() + 1);
            Ok::<_, Box<usize>>(())
        },
    )
    .unwrap();
    for stop in 0..checks.get() {
        let original = Box::new(stop);
        let pointer = original.as_ref() as *const usize;
        let mut slot = Some(original);
        let calls = Cell::new(0usize);
        let (result, profile) = measure(|| {
            inspect_inner(
                SIMPLE,
                InnerSchemaForm::UserFields,
                &Limits::default(),
                || {
                    let ordinal = calls.get();
                    calls.set(ordinal + 1);
                    if ordinal == stop {
                        Err(slot.take().unwrap())
                    } else {
                        Ok(())
                    }
                },
            )
        });
        let returned = result.unwrap_err().into_interrupted().unwrap();
        assert_eq!(returned.as_ref() as *const usize, pointer);
        assert_eq!(calls.get(), stop + 1);
        assert_eq!(profile.live, 0);
        assert_eq!(profile.reallocations, 0);
    }
}

#[test]
fn real_full_header_first_middle_final_checkpoint_failure_drains_original_arenas() {
    let checks = Cell::new(0usize);
    inspect_inner(
        HEADER,
        InnerSchemaForm::FullStoredMetadata,
        &Limits::default(),
        || {
            checks.set(checks.get() + 1);
            Ok::<_, Box<usize>>(())
        },
    )
    .unwrap();
    for stop in [0, checks.get() / 2, checks.get() - 1] {
        let original = Box::new(stop);
        let pointer = original.as_ref() as *const usize;
        let mut slot = Some(original);
        let calls = Cell::new(0usize);
        let (result, profile) = measure(|| {
            inspect_inner(
                HEADER,
                InnerSchemaForm::FullStoredMetadata,
                &Limits::default(),
                || {
                    let ordinal = calls.get();
                    calls.set(ordinal + 1);
                    if ordinal == stop {
                        Err(slot.take().unwrap())
                    } else {
                        Ok(())
                    }
                },
            )
        });
        let returned = result.unwrap_err().into_interrupted().unwrap();
        assert_eq!(returned.as_ref() as *const usize, pointer);
        assert_eq!(calls.get(), stop + 1);
        assert_eq!(profile.live, 0);
        assert_eq!(profile.reallocations, 0);
    }
}

#[test]
fn rejected_doc_or_prefix_never_leaks_an_owned_arena() {
    let changed = header().replacen(r#""doc":"""#, r#""doc":"reject""#, 1);
    for (source, form) in [
        (HEADER, InnerSchemaForm::UserFields),
        (USER, InnerSchemaForm::FullStoredMetadata),
        (changed.as_bytes(), InnerSchemaForm::FullStoredMetadata),
    ] {
        let (result, profile) = measure(|| run(source, form));
        assert!(result.is_err());
        assert_eq!(profile.live, 0);
        assert_eq!(profile.reallocations, 0);
    }
}
