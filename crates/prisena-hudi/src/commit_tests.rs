use crate::commit::{Action, Error, Limits, decode, storage_quote};
use crate::commit_fixture_sources::FIXTURES;
use prisena_json::{self as json, JsonError, JsonLimit, JsonSyntax, Text};
const T: &str = "20240418173551906";
fn simple() -> Vec<u8> {
    format!(r#"{{"partitionToWriteStats":{{"p":[{{"fileId":"f-0","path":"p/f-0_0-1-2_{T}.parquet","partitionPath":"p","prevCommit":"null","fileSizeInBytes":42}}]}},"operationType":"UPSERT"}}"#).into_bytes()
}
fn str_text(t: Text<'_>) -> String {
    let mut b = vec![0; t.decoded_len()];
    let n = t.copy_into(&mut b, || Ok::<_, ()>(())).unwrap();
    String::from_utf8(b[..n].to_vec()).unwrap()
}
fn run(b: &[u8], l: Limits) -> Result<crate::commit::CommitDeclarations<'_>, Error<()>> {
    decode(b, Action::Commit, T, l, || Ok(()))
}
#[test]
fn official_fresh_metadata_matches_exact_archive_sizes_and_source_ranges() {
    let mut replace = 0;
    for fixture in FIXTURES {
        let bytes = fixture.bytes;
        let out = decode(
            bytes,
            fixture.action,
            fixture.instant,
            Limits::default(),
            || Ok::<_, ()>(()),
        )
        .unwrap();
        assert!(out.schema_json.is_some(), "{}", fixture.name);
        assert!(out.schema_json.unwrap().encoded().as_ptr() >= bytes.as_ptr());
        for w in &out.writes {
            let path = str_text(w.path);
            let physical = fixture.members.iter().find(|(p, _)| *p == path).unwrap();
            assert_eq!(Some(physical.1), w.declared_file_bytes);
            assert_eq!(bytes[w.source.clone()].first(), Some(&b'{'));
            assert_eq!(&bytes[w.path.range()], w.path.encoded());
        }
        assert!(
            out.requested_bytes
                <= storage_quote::<()>(bytes.len(), &Limits::default())
                    .unwrap()
                    .peak_requested_bytes
        );
        if fixture.action == Action::ReplaceCommit {
            replace += 1;
            assert_eq!(str_text(out.operation.unwrap()), "INSERT_OVERWRITE_TABLE");
            assert_eq!(out.writes.len(), 1);
            assert_eq!(str_text(out.writes[0].partition), "30");
            assert_eq!(out.replacements.len(), 3);
        }
    }
    assert_eq!((FIXTURES.len(), replace), (12, 1));
}

#[test]
fn preserves_order_escaped_fields_and_unknown_exact_source() {
    let b = format!(
        r#"{{"unknown":{{"hugeExponent":1e9999,"x":[null,true]}},"partitionToWriteStats":{{"z":[{{"fileId":"f","path":"z/f_t_{T}.parquet"}}],"a":[{{"fileId":"g","path":"a/g_t_{T}.parquet"}}]}},"partitionToReplaceFileIds":{{"z":["b","a"],"a":["c"]}},"operat\u0069onType":"UPSERT","extraMetadata":{{"schema":"this is raw schema declaration, not JSON syntax"}}}}"#
    );
    let o = decode(
        b.as_bytes(),
        Action::ReplaceCommit,
        T,
        Limits::default(),
        || Ok::<_, ()>(()),
    )
    .unwrap();
    assert_eq!(
        o.writes
            .iter()
            .map(|w| str_text(w.partition))
            .collect::<Vec<_>>(),
        ["z", "a"]
    );
    assert_eq!(
        o.replacements
            .iter()
            .map(|w| str_text(w.file_id))
            .collect::<Vec<_>>(),
        ["b", "a", "c"]
    );
    assert_eq!(str_text(o.operation.unwrap()), "UPSERT");
    assert!(
        o.original
            .nodes()
            .iter()
            .any(|n| &b.as_bytes()[n.start..n.end] == b"1e9999")
    );
    assert_eq!(
        str_text(o.schema_json.unwrap()),
        "this is raw schema declaration, not JSON syntax"
    );
}
#[test]
fn exact_limits_zero_and_no_widening() {
    let b = simple();
    let parsed = run(&b, Limits::default()).unwrap();
    let mut l = Limits::default();
    l.json.max_input_bytes = b.len();
    l.requested_bytes = parsed.requested_bytes;
    l.work_steps = parsed.work_steps;
    assert!(run(&b, l).is_ok());
    l.work_steps -= 1;
    assert!(matches!(
        run(&b, l),
        Err(Error::Limit {
            axis: "work steps",
            ..
        }) | Err(Error::Json(JsonError::Limit {
            axis: JsonLimit::WorkSteps,
            ..
        }))
    ));
    l = Limits::default();
    l.requested_bytes = parsed.requested_bytes - 1;
    assert!(matches!(
        run(&b, l),
        Err(Error::Limit {
            axis: "requested bytes",
            ..
        })
    ));
    l = Limits::default();
    l.json.max_input_bytes = b.len() - 1;
    assert!(matches!(
        run(&b, l),
        Err(Error::Limit {
            axis: "source bytes",
            ..
        })
    ));
    l = Limits::default();
    l.writes = 0;
    assert!(matches!(
        run(&b, l),
        Err(Error::Limit { axis: "writes", .. })
    ));
    l = Limits::default();
    l.path_bytes = 0;
    assert!(matches!(
        run(&b, l),
        Err(Error::Limit {
            axis: "partition",
            ..
        })
    ));
    l = Limits::default();
    l.partitions = 0;
    assert!(matches!(
        run(&b, l),
        Err(Error::Limit {
            axis: "partitions",
            ..
        })
    ));
    l = Limits::default();
    l.requested_bytes = 0;
    assert!(matches!(
        run(b"{}", l),
        Err(Error::Limit {
            axis: "requested bytes",
            ..
        })
    ));
    l = Limits::default();
    l.json.max_nodes = 0;
    assert!(matches!(
        run(b"{}", l),
        Err(Error::Json(JsonError::Limit {
            axis: JsonLimit::Nodes,
            ..
        }))
    ));
    l = Limits::default();
    l.json.max_depth = 0;
    assert!(matches!(
        run(b"{}", l),
        Err(Error::Json(JsonError::Limit {
            axis: JsonLimit::Depth,
            ..
        }))
    ));
    l = Limits::default();
    l.writes += 1;
    assert_eq!(run(&b, l).unwrap_err(), Error::Policy);
}
#[test]
fn every_json_axis_precedes_index_construction() {
    let b = br#"{"k":["abc",123]}"#;
    let base = Limits::default();
    let stats = json::measure(b, &base.json, || Ok::<_, ()>(())).unwrap();
    let mut l = base.json;
    l.max_nodes = stats.nodes;
    assert!(json::measure(b, &l, || Ok::<_, ()>(())).is_ok());
    l.max_nodes -= 1;
    assert!(matches!(
        json::measure(b, &l, || Ok::<_, ()>(())),
        Err(JsonError::Limit {
            axis: JsonLimit::Nodes,
            ..
        })
    ));
    for axis in 0..8 {
        let mut j = base.json;
        match axis {
            0 => j.max_depth = 1,
            1 => j.max_string_bytes = 2,
            2 => j.max_total_string_bytes = 3,
            3 => j.max_container_items = 1,
            4 => j.max_total_container_items = 2,
            5 => j.max_number_bytes = 2,
            6 => j.max_work_steps = stats.work_steps - 1,
            _ => j.max_input_bytes = b.len() - 1,
        };
        assert!(
            matches!(
                json::measure(b, &j, || Ok::<_, ()>(())),
                Err(JsonError::Limit { .. })
            ),
            "axis {axis}"
        );
    }
}
#[test]
fn malformed_duplicate_keys_utf8_surrogates_and_offsets() {
    for b in [
        b"{".as_slice(),
        br#"{"a":1,}"#,
        br#"[1,]"#,
        br#""\ud800""#,
        br#""\udc00""#,
        br#"[01]"#,
        b"\"\xff\"",
        br#"[true false]"#,
        br#"{}x"#,
    ] {
        assert!(
            matches!(
                run(b, Limits::default()),
                Err(Error::Json(JsonError::Syntax { .. }))
            ),
            "{b:?}"
        );
    }
    let b = br#"{"a":1,"\u0061":2}"#;
    assert_eq!(
        run(b, Limits::default()).unwrap_err(),
        Error::Json(JsonError::Syntax {
            kind: JsonSyntax::DuplicateKey,
            offset: 7
        })
    );
    // Equivalent Unicode escapes compare by scalar, including supplementary characters.
    let b = "{\"𝄞\":1,\"\\ud834\\udd1e\":2}".as_bytes();
    assert!(matches!(
        run(b, Limits::default()),
        Err(Error::Json(JsonError::Syntax {
            kind: JsonSyntax::DuplicateKey,
            ..
        }))
    ));
    // Same keys in separate objects are allowed.
    assert!(run(br#"{"a":{"k":1},"b":{"k":2}}"#, Limits::default()).is_ok());
}
#[test]
fn path_id_partition_and_numeric_refusals_keep_original_offsets() {
    fn replaced(field: &str, value: &str) -> Vec<u8> {
        let original = match field {
            "path" => format!("\"p/f-0_0-1-2_{T}.parquet\""),
            "fileId" => "\"f-0\"".into(),
            "partitionPath" => "\"p\"".into(),
            "fileSizeInBytes" => "42".into(),
            _ => panic!(),
        };
        String::from_utf8(simple())
            .unwrap()
            .replace(
                &format!("\"{field}\":{original}"),
                &format!("\"{field}\":{value}"),
            )
            .into_bytes()
    }
    for value in [
        r#""/outside""#,
        r#""../outside""#,
        r#""p/../f""#,
        r#""s3://b/f""#,
        r#""p\\f""#,
        r#""p//f""#,
        r#""p/\u0000f""#,
    ] {
        let b = replaced("path", value);
        match run(&b, Limits::default()).unwrap_err() {
            Error::UnsafePath { offset } => assert_eq!(b[offset], b'"'),
            e => panic!("{e:?}"),
        }
    }
    for (field, value, expected) in [
        ("fileId", r#""other""#, "fileId/instant/base filename"),
        ("partitionPath", r#""q""#, "partitionPath"),
    ] {
        let b = replaced(field, value);
        assert!(
            matches!(run(&b,Limits::default()),Err(Error::Conflict{field,..})if field==expected)
        );
    }
    for value in ["-1", "1.0", r#""1""#, "true", "18446744073709551616"] {
        let b = replaced("fileSizeInBytes", value);
        assert!(matches!(
            run(&b, Limits::default()),
            Err(Error::Shape {
                field: "fileSizeInBytes",
                ..
            })
        ));
    }
}

#[test]
fn replacement_and_profile_shapes_are_explicit() {
    assert!(matches!(
        run(
            br#"{"partitionToReplaceFileIds":{"p":["f"]}}"#,
            Limits::default()
        ),
        Err(Error::Conflict {
            field: "replacement ids in commit",
            ..
        })
    ));
    for extra in [r#", "logFiles":[]"#, r#", "baseFile":"f""#] {
        let b = format!(
            r#"{{"partitionToWriteStats":{{"p":[{{"fileId":"f","path":"p/f_t_{T}.parquet"{extra}}}]}}}}"#
        );
        assert!(matches!(
            run(b.as_bytes(), Limits::default()),
            Err(Error::Shape {
                field: "COW stat contains MOR field",
                ..
            })
        ));
    }
    for b in [
        b"[]".as_slice(),
        br#"{"partitionToWriteStats":[]}"#,
        br#"{"partitionToWriteStats":{"p":{}}}"#,
        br#"{"operationType":2}"#,
        br#"{"extraMetadata":{"schema":{}}}"#,
    ] {
        assert!(matches!(
            run(b, Limits::default()),
            Err(Error::Shape { .. })
        ));
    }
}
#[test]
fn original_checkpoint_value_survives_every_deterministic_cancel_prefix() {
    let b = simple();
    let mut calls = 0;
    decode(&b, Action::Commit, T, Limits::default(), || {
        calls += 1;
        Ok::<_, usize>(())
    })
    .unwrap();
    for stop in 1..=calls {
        let mut at = 0;
        let result = decode(&b, Action::Commit, T, Limits::default(), || {
            at += 1;
            if at == stop { Err(stop) } else { Ok(()) }
        });
        match result {
            Err(Error::Interrupted(e)) | Err(Error::Json(JsonError::Interrupted(e))) => {
                assert_eq!(e, stop)
            }
            other => panic!("stop {stop}: {other:?}"),
        }
    }
}
#[test]
fn valid_grammar_corpus_and_deterministic_mutation_never_panic() {
    for b in [
        r#"{"":{},"x":[-0,1e9999,0.1,true,false,null,"\u0000","\ud834\udd1e"]}"#,
        r#"{"x":"\\\"","v":{"x":1}}"#,
        r#"[[],{},[1,2,3]]"#,
    ] {
        assert!(json::measure(b.as_bytes(), &Limits::default().json, || Ok::<_, ()>(())).is_ok());
    }
    let original = simple();
    for pos in 0..original.len() {
        for c in [b'{', b'}', b'[', b']', b'"', b'\\', b',', 0xff, 0, b':'] {
            let mut b = original.clone();
            b[pos] = c;
            let _ = run(&b, Limits::default());
        }
    }
    for end in 0..original.len() {
        assert!(run(&original[..end], Limits::default()).is_err());
    }
}

#[test]
fn instant_identifiers_use_original_one_to_thirty_two_digit_grammar() {
    for width in [1, 2, 14, 17, 31, 32] {
        let t = "0".repeat(width);
        let b = format!(
            r#"{{"partitionToWriteStats":{{"":[{{"fileId":"f","path":"f_t_{t}.parquet","prevCommit":"{t}"}}]}}}}"#
        );
        let out = decode(b.as_bytes(), Action::Commit, &t, Limits::default(), || {
            Ok::<_, ()>(())
        })
        .unwrap();
        assert_eq!(out.instant, t);
        assert_eq!(str_text(out.writes[0].previous_commit.unwrap()), t);
    }
    for t in ["", "2024x", "123456789012345678901234567890123"] {
        assert!(matches!(
            decode(b"{}", Action::Commit, t, Limits::default(), || Ok::<_, ()>(
                ()
            )),
            Err(Error::Shape {
                field: "v6 instant token",
                ..
            })
        ));
    }
    let mut limits = Limits::default();
    limits.writes += 1;
    let mut checked = false;
    assert_eq!(
        decode(b"{}", Action::Commit, T, limits, || {
            checked = true;
            Err("must not run")
        })
        .unwrap_err(),
        Error::Policy
    );
    assert!(!checked);
}

#[test]
fn ambiguous_file_id_underscores_refuse_in_writes_and_replacements() {
    // Exact official base_file parsing splits from the left: f_extra_token_1
    // declares ID=f and instant=token, not ID=f_extra and instant=1.
    for (id, path) in [
        (r#"f_extra"#, r#"p/f_extra_token_1.parquet"#),
        (r#"f\u005fextra"#, r#"p/f\u005fextra_token_1.parquet"#),
    ] {
        let bytes =
            format!(r#"{{"partitionToWriteStats":{{"p":[{{"fileId":"{id}","path":"{path}"}}]}}}}"#);
        assert!(
            matches!(
                decode(
                    bytes.as_bytes(),
                    Action::Commit,
                    "1",
                    Limits::default(),
                    || Ok::<_, ()>(())
                ),
                Err(Error::Shape {
                    field: "fileId basename component",
                    ..
                })
            ),
            "write {id}"
        );
        let bytes = format!(r#"{{"partitionToReplaceFileIds":{{"p":["{id}"]}}}}"#);
        assert!(
            matches!(
                decode(
                    bytes.as_bytes(),
                    Action::ReplaceCommit,
                    "1",
                    Limits::default(),
                    || Ok::<_, ()>(())
                ),
                Err(Error::Shape {
                    field: "fileId basename component",
                    ..
                })
            ),
            "replacement {id}"
        );
    }
    // Encoded separators are decoded before the same exact-three-field check.
    let exact=br#"{"partitionToWriteStats":{"p":[{"fileId":"f","path":"p/f\u005ftoken\u005f1.parquet"}]},"partitionToReplaceFileIds":{"p":["f"]}}"#;
    assert!(
        decode(
            exact,
            Action::ReplaceCommit,
            "1",
            Limits::default(),
            || Ok::<_, ()>(())
        )
        .is_ok()
    );
    for path in [
        "p/f_token_1_extra.parquet",
        "p/f__token_1.parquet",
        "p/f_token_extra_1.parquet",
        "p/f__1.parquet",
    ] {
        let bytes =
            format!(r#"{{"partitionToWriteStats":{{"p":[{{"fileId":"f","path":"{path}"}}]}}}}"#);
        assert!(
            matches!(
                decode(
                    bytes.as_bytes(),
                    Action::Commit,
                    "1",
                    Limits::default(),
                    || Ok::<_, ()>(())
                ),
                Err(Error::Conflict {
                    field: "fileId/instant/base filename",
                    ..
                })
            ),
            "{path}"
        );
    }
}
