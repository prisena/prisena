use super::*;
use crate::requested_layout::{measure as allocations, measure_with_failure};
use prisena_json::{JsonError, JsonLimit, JsonSyntax};
use std::{cell::Cell, mem::size_of};
include!("mor_fixture_sources.rs");

fn string(t: Text<'_>) -> String {
    let mut bytes = vec![0; t.decoded_len()];
    let n = t.copy_into(&mut bytes, || Ok::<_, ()>(())).unwrap();
    String::from_utf8(bytes[..n].to_vec()).unwrap()
}
fn raw_delta() -> &'static str {
    r#"{"fileId":"f","path":"p/.f_100.log.3_0-0-1","partitionPath":"p","prevCommit":"100","fileSizeInBytes":42,"logVersion":3,"logOffset":7,"baseFile":"f_0-0-1_100.parquet","logFiles":[".f_100.log.2_0-0-1",".f_100.log.1_0-0-1",".f_100.log.3_0-0-1"]}"#
}
fn root(stat: &str) -> Vec<u8> {
    format!(r#"{{"partitionToWriteStats":{{"p":[{stat}]}},"compacted":false,"operationType":"UPSERT","extraMetadata":{{"schema":"raw not parsed Avro"}}}}"#).into_bytes()
}
fn base() -> Vec<u8> {
    root(r#"{"fileId":"f","path":"p/f_0-0-1_200.parquet","prevCommit":"null"}"#)
}
fn run(bytes: &[u8], l: Limits) -> Result<MorCommitDeclarations<'_>, Error<()>> {
    decode(bytes, "200", l, || Ok(()))
}
fn retained(out: &MorCommitDeclarations<'_>) -> usize {
    std::mem::size_of_val(out.original.nodes())
        + out.writes.capacity() * size_of::<WriteStat<'_>>()
        + out.log_files.capacity() * size_of::<LogReference<'_>>()
        + out.unadmitted_fields.capacity() * size_of::<UnadmittedField<'_>>()
}
fn interrupted<E>(error: Error<E>) -> E {
    match error {
        Error::Interrupted(e) | Error::Json(JsonError::Interrupted(e)) => e,
        _ => panic!("original interrupted path"),
    }
}
#[test]
fn seventeen_original_payloads_preserve_thirty_stats_and_eleven_references_without_row_claims() {
    let (mut stats, mut deltas, mut refs) = (0, 0, 0);
    for fixture in FIXTURES {
        let quote = storage_quote::<()>(fixture.bytes.len(), &Limits::default()).unwrap();
        let (result, layout) = allocations(|| {
            decode(fixture.bytes, fixture.instant, Limits::default(), || {
                Ok::<_, ()>(())
            })
        });
        let out = result.unwrap();
        assert_eq!(out.stats.writes, fixture.stats);
        assert_eq!(out.stats.log_writes, fixture.delta);
        assert_eq!(out.stats.log_references, fixture.logs);
        assert_eq!(
            out.stats.base_writes + out.stats.log_writes,
            out.writes.len()
        );
        assert_eq!(layout.reallocations, 0);
        assert!(layout.requests <= 4);
        assert_eq!(layout.requested, out.stats.requested_bytes);
        assert_eq!(layout.live, retained(&out));
        assert!(layout.peak <= quote.peak_requested_bytes);
        assert!(out.schema_json.value().is_some());
        for stat in &out.writes {
            assert_eq!(stat.source.kind, Kind::Object);
            assert_eq!(
                fixture.bytes[stat.source.range.clone()].first(),
                Some(&b'{')
            );
            assert_eq!(&fixture.bytes[stat.path.range()], stat.path.encoded());
            if let Declaration::Value { source, .. } = &stat.log_offset {
                assert_eq!(source.kind, Kind::Number);
            }
        }
        for log in &out.log_files {
            assert_eq!(
                &fixture.bytes[log.source.range.clone()],
                log.basename.encoded()
            );
            assert_eq!(out.writes[log.stat_ordinal].kind, WrittenMemberKind::Log);
        }
        stats += out.stats.writes;
        deltas += out.stats.log_writes;
        refs += out.stats.log_references;
    }
    assert_eq!((FIXTURES.len(), stats, deltas, refs), (17, 30, 8, 11));
}
#[test]
fn log_references_keep_source_order_two_one_three_and_written_size_has_exact_numeric_span() {
    let bytes = root(raw_delta());
    let out = run(&bytes, Limits::default()).unwrap();
    assert_eq!(
        out.log_files
            .iter()
            .map(|l| l.numeric_version)
            .collect::<Vec<_>>(),
        [2, 1, 3]
    );
    assert_eq!(out.writes[0].log_files.value(), Some(&(0..3)));
    assert_eq!(out.writes[0].file_size_in_bytes.value(), Some(&42));
    assert_eq!(out.writes[0].log_offset.value(), Some(&7));
    assert_eq!(out.writes[0].log_version.value(), Some(&3));
    for field in [&out.writes[0].file_size_in_bytes, &out.writes[0].log_offset] {
        let source = field.source().unwrap();
        assert_eq!(source.kind, Kind::Number);
        assert!(bytes[source.range.clone()].iter().all(u8::is_ascii_digit));
    }
    // Neither numeric declaration is compared with an actual FD extent here.
    assert_eq!(out.writes[0].kind, WrittenMemberKind::Log);
}
#[test]
fn absent_json_null_empty_and_literal_null_sentinel_are_distinct() {
    let base_bytes = base();
    let a = run(&base_bytes, Limits::default()).unwrap();
    assert!(matches!(a.writes[0].base_file, Declaration::Absent));
    assert!(matches!(
        a.writes[0].file_size_in_bytes,
        Declaration::Absent
    ));
    assert_eq!(
        string(*a.writes[0].previous_commit.value().unwrap()),
        "null"
    );
    let bytes = root(
        r#"{"fileId":"f","path":"p/f_0-0-1_200.parquet","prevCommit":null,"fileSizeInBytes":null,"baseFile":null,"logFiles":null,"logOffset":null,"logVersion":null}"#,
    );
    let b = run(&bytes, Limits::default()).unwrap();
    assert!(matches!(
        b.writes[0].previous_commit,
        Declaration::Null { .. }
    ));
    assert!(matches!(b.writes[0].base_file, Declaration::Null { .. }));
    assert!(matches!(b.writes[0].log_files, Declaration::Null { .. }));
    assert!(matches!(
        b.writes[0].file_size_in_bytes,
        Declaration::Null { .. }
    ));
    for replacement in [r#""baseFile":"""#, r#""baseFile":null"#] {
        let source = raw_delta().replace(r#""baseFile":"f_0-0-1_100.parquet""#, replacement);
        let bytes = root(&source);
        let out = run(&bytes, Limits::default()).unwrap();
        assert_eq!(out.writes[0].kind, WrittenMemberKind::Log);
        if replacement.ends_with("null") {
            assert!(matches!(out.writes[0].base_file, Declaration::Null { .. }));
        } else {
            assert_eq!(string(*out.writes[0].base_file.value().unwrap()), "");
        }
    }
    let bytes = root(
        r#"{"fileId":"f","path":"p/.f_100.log.1_0-0-1","prevCommit":"100","logVersion":1,"logFiles":[".f_100.log.1_0-0-1"]}"#,
    );
    let out = run(&bytes, Limits::default()).unwrap();
    assert!(matches!(out.writes[0].base_file, Declaration::Absent));
    assert!(matches!(out.writes[0].log_offset, Declaration::Absent));
}
#[test]
fn root_schema_is_outer_text_only_and_has_independent_encoded_and_decoded_bounds() {
    let bytes = br#"{"partitionToWriteStats":{},"compacted":false,"operationType":"UPSERT","extraMetadata":{"schema":"\u0078\u0079\u007a\u0077"}}"#;
    let out = run(bytes, Limits::default()).unwrap();
    let schema = *out.schema_json.value().unwrap();
    assert_eq!(schema.decoded_len(), 4);
    assert_eq!(schema.encoded().len(), 26);
    assert_eq!(string(schema), "xyzw");
    let mut exact = Limits::default();
    exact.commit.schema_bytes = 4;
    exact.commit.json.max_string_bytes = 24;
    // Escaped schema contents have24 bytes; decoded text has4 (quotes add2).
    run(bytes, exact).unwrap();
    exact.commit.json.max_string_bytes = 23;
    assert!(matches!(
        run(bytes, exact),
        Err(Error::Json(JsonError::Limit {
            axis: JsonLimit::StringBytes,
            ..
        }))
    ));
    exact.commit.json.max_string_bytes = 24;
    exact.commit.schema_bytes = 3;
    assert!(matches!(
        run(bytes, exact),
        Err(Error::Limit { axis: "schema", .. })
    ));
    let arbitrary = root(raw_delta());
    let out = run(&arbitrary, Limits::default()).unwrap();
    assert_eq!(
        string(*out.schema_json.value().unwrap()),
        "raw not parsed Avro"
    );
}
// Test-only access to the existing preorder Index; no second JSON parser.
fn indexed_field_value(index: &Index<'_>, name: &str) -> Option<prisena_json::Node> {
    index.nodes().iter().enumerate().find_map(|(id, node)| {
        if node.kind == Kind::Key && string(index.text(id).unwrap()) == name {
            Some(index.node(id + 1))
        } else {
            None
        }
    })
}
#[test]
fn schema_is_absent_for_missing_null_and_empty_metadata_parents() {
    for (bytes, parent) in [
        (
            br#"{"partitionToWriteStats":{},"compacted":false,"operationType":"UPSERT"}"#.as_slice(),
            None,
        ),
        (
            br#"{"partitionToWriteStats":{},"compacted":false,"operationType":"UPSERT","extraMetadata":null}"#.as_slice(),
            Some((Kind::Null, b"null".as_slice())),
        ),
        (
            br#"{"partitionToWriteStats":{},"compacted":false,"operationType":"UPSERT","extraMetadata":{}}"#.as_slice(),
            Some((Kind::Object, b"{}".as_slice())),
        ),
    ] {
        let out = run(bytes, Limits::default()).unwrap();
        assert!(matches!(out.schema_json, Declaration::Absent));
        assert!(out.schema_json.source().is_none());
        assert!(indexed_field_value(&out.original, "schema").is_none());
        assert_eq!(out.stats.schema_encoded_token_bytes, 0);
        assert_eq!(out.stats.schema_decoded_bytes, 0);
        // The enclosing declaration stays original; it is never a schema token.
        let actual_parent = indexed_field_value(&out.original, "extraMetadata");
        match parent {
            None => assert!(actual_parent.is_none()),
            Some((kind, token)) => {
                let actual_parent = actual_parent.unwrap();
                let key = br#""extraMetadata":"#;
                let start = bytes.windows(key.len()).position(|p| p == key).unwrap() + key.len();
                assert_eq!(actual_parent.kind, kind);
                assert_eq!(actual_parent.start..actual_parent.end, start..start + token.len());
                assert_eq!(&bytes[actual_parent.start..actual_parent.end], token);
            }
        }
    }
}
#[test]
fn explicit_null_and_empty_schema_keep_the_exact_child_token_span() {
    for (bytes, key, kind, token) in [
        (
            br#"{"partitionToWriteStats":{},"compacted":false,"operationType":"UPSERT","extraMetadata":{"schema":null}}"#.as_slice(),
            br#""schema":"#.as_slice(),
            Kind::Null,
            b"null".as_slice(),
        ),
        (
            br#"{"partitionToWriteStats":{},"compacted":false,"operationType":"UPSERT","extraMetadata":{"schema":""}}"#.as_slice(),
            br#""schema":"#.as_slice(),
            Kind::String,
            br#""""#.as_slice(),
        ),
        (
            br#"{"partitionToWriteStats":{},"compacted":false,"operationType":"UPSERT","extraMetadata":{"\u0073chema":null}}"#.as_slice(),
            br#""\u0073chema":"#.as_slice(),
            Kind::Null,
            b"null".as_slice(),
        ),
    ] {
        let out = run(bytes, Limits::default()).unwrap();
        let parent = indexed_field_value(&out.original, "extraMetadata").unwrap();
        let child = indexed_field_value(&out.original, "schema").unwrap();
        let start = bytes.windows(key.len()).position(|p| p == key).unwrap() + key.len();
        let source = out.schema_json.source().unwrap();
        assert_eq!(source.kind, kind);
        assert_eq!(source.range, start..start + token.len());
        assert_eq!(source.range, child.start..child.end);
        assert_eq!(&bytes[source.range.clone()], token);
        assert_eq!(parent.kind, Kind::Object);
        assert!(parent.start < source.range.start && source.range.end < parent.end);
        assert_ne!(source.range, parent.start..parent.end);
        match (&out.schema_json, kind) {
            (Declaration::Null { .. }, Kind::Null) => {
                assert!(out.schema_json.value().is_none());
                assert_eq!(out.stats.schema_encoded_token_bytes, 0);
            }
            (Declaration::Value { value, .. }, Kind::String) => {
                assert_eq!(string(*value), "");
                assert_eq!(value.decoded_len(), 0);
                assert_eq!(value.encoded(), token);
                assert_eq!(out.stats.schema_encoded_token_bytes, 2);
            }
            _ => panic!("explicit schema token must own its declaration"),
        }
        assert_eq!(out.stats.schema_decoded_bytes, 0);
    }
}
#[test]
fn unknown_controls_and_operations_are_explicit_unadmitted_original_evidence() {
    let bytes = root(raw_delta());
    let source = String::from_utf8(bytes)
        .unwrap()
        .replace(
            r#""operationType":"UPSERT""#,
            r#""operationType":"FUTURE_OPERATION","newRoot":{"x":1e9999}"#,
        )
        .replace(r#""compacted":false"#, r#""compacted":true"#)
        .replace(
            r#""logVersion":3"#,
            r#""logVersion":3,"cdcStats":{"../unadmitted":99},"futureStat":[true]"#,
        );
    let out = run(source.as_bytes(), Limits::default()).unwrap();
    for reason in [
        UnadmittedReason::UnknownRootField,
        UnadmittedReason::UnknownStatField,
        UnadmittedReason::UnknownOperation,
        UnadmittedReason::Compacted,
        UnadmittedReason::ControlField,
    ] {
        assert!(out.unadmitted_fields.iter().any(|u| u.reason == reason));
    }
    for field in &out.unadmitted_fields {
        assert!(!source.as_bytes()[field.source.range.clone()].is_empty());
    }
    assert_eq!(out.writes[0].kind, WrittenMemberKind::Log);
    assert_eq!(out.log_files.len(), 3);
}
#[test]
fn metadata_missing_and_null_never_become_false_compacted_or_default_upsert() {
    for source in [
        br#"{"partitionToWriteStats":{}}"#.as_slice(),
        br#"{"partitionToWriteStats":{},"operationType":null,"compacted":null,"extraMetadata":null}"#.as_slice(),
    ] {
        let out = run(source, Limits::default()).unwrap();
        assert!(out.operation.value().is_none());
        assert!(out.compacted.value().is_none());
        assert_eq!(out.unadmitted_fields.len(), 2);
    }
    for source in [
        br#"{"partitionToWriteStats":null}"#.as_slice(),
        br#"{}"#.as_slice(),
    ] {
        assert!(run(source, Limits::default()).is_err());
    }
}
#[test]
fn unsafe_paths_and_conflicting_member_declarations_refuse_in_both_literal_and_escaped_forms() {
    for (from, to) in [
        ("p/.f_100.log.3_0-0-1", "../p/.f_100.log.3_0-0-1"),
        ("p/.f_100.log.3_0-0-1", "file:/p/.f_100.log.3_0-0-1"),
        (
            "p/.f_100.log.3_0-0-1",
            r#"p\u002f..\u002f.f_100.log.3_0-0-1"#,
        ),
        (r#""partitionPath":"p""#, r#""partitionPath":"q""#),
        (r#""fileId":"f""#, r#""fileId":"g""#),
        ("f_0-0-1_100.parquet", "g_0-0-1_100.parquet"),
        ("f_0-0-1_100.parquet", "f_0-0-1_099.parquet"),
        (r#""logVersion":3"#, r#""logVersion":2"#),
        (r#""prevCommit":"100""#, r#""prevCommit":"099""#),
        (r#"".f_100.log.1_0-0-1""#, r#"".f_099.log.1_0-0-1""#),
    ] {
        let bytes = root(&raw_delta().replace(from, to));
        let (r, o) = allocations(|| run(&bytes, Limits::default()));
        assert!(r.is_err(), "{from} -> {to}");
        assert_eq!(o.reallocations, 0);
        assert_eq!(o.live, 0);
    }
}
#[test]
fn written_path_must_be_listed_once_and_duplicate_decoded_logs_refuse() {
    for replacement in [
        r#""logFiles":[]"#,
        r#""logFiles":null"#,
        r#""logFiles":[".f_100.log.1_0-0-1"]"#,
        r#""logFiles":[".f_100.log.3_0-0-1",".f_100.log.3_0-0-1"]"#,
        r#""logFiles":[".f_100.log.3_0-0-1",".f_100.log.3_0-0-\u0031"]"#,
    ] {
        let source = raw_delta().replace(
            r#""logFiles":[".f_100.log.2_0-0-1",".f_100.log.1_0-0-1",".f_100.log.3_0-0-1"]"#,
            replacement,
        );
        assert!(run(&root(&source), Limits::default()).is_err());
    }
}
#[test]
fn declared_numeric_fields_refuse_fraction_exponent_sign_overflow_or_wrong_type() {
    for key in ["fileSizeInBytes", "logOffset", "logVersion"] {
        let from = match key {
            "fileSizeInBytes" => r#""fileSizeInBytes":42"#,
            "logOffset" => r#""logOffset":7"#,
            _ => r#""logVersion":3"#,
        };
        for raw in ["-1", "1.0", "1e1", "18446744073709551616", "\"1\"", "true"] {
            assert!(
                run(
                    &root(&raw_delta().replace(from, &format!("\"{key}\":{raw}"))),
                    Limits::default()
                )
                .is_err()
            );
        }
    }
    assert!(
        run(
            &root(&raw_delta().replace(r#""logVersion":3"#, r#""logVersion":4294967296"#)),
            Limits::default()
        )
        .is_err()
    );
    let source = raw_delta().replace(
        r#""fileSizeInBytes":42"#,
        r#""fileSizeInBytes":18446744073709551615"#,
    );
    assert_eq!(
        run(&root(&source), Limits::default()).unwrap().writes[0]
            .file_size_in_bytes
            .value(),
        Some(&u64::MAX)
    );
}
#[test]
fn duplicate_keys_use_the_one_existing_json_grammar_and_no_second_parser() {
    for stat in [
        raw_delta().replace(r#""fileId":"f""#, r#""fileId":"f","file\u0049d":"g""#),
        raw_delta().replace(r#""logOffset":7"#, r#""logOffset":7,"logOffset":8"#),
    ] {
        let bytes = root(&stat);
        let (r, o) = allocations(|| run(&bytes, Limits::default()));
        assert!(matches!(
            r,
            Err(Error::Json(JsonError::Syntax {
                kind: JsonSyntax::DuplicateKey,
                ..
            }))
        ));
        assert_eq!(o.requests, 0);
        assert_eq!(o.live, 0);
    }
}
#[test]
fn exact_prior_layout_and_each_narrow_limit_are_checked_before_typed_construction() {
    let bytes = root(raw_delta());
    let full = run(&bytes, Limits::default()).unwrap();
    let mut exact = Limits::default();
    exact.commit.requested_bytes = full.stats.requested_bytes;
    exact.commit.work_steps = full.stats.work_steps;
    exact.commit.writes = 1;
    exact.commit.partitions = 1;
    exact.logs = 3;
    exact.logs_per_stat = 3;
    exact.partition_bytes = 1;
    exact.member_bytes = ".f_100.log.3_0-0-1".len().max("f_0-0-1_100.parquet".len());
    run(&bytes, exact).unwrap();
    let mut cases = Vec::new();
    let mut l = exact;
    l.commit.requested_bytes -= 1;
    cases.push(l);
    let mut l = exact;
    l.commit.work_steps -= 1;
    cases.push(l);
    let mut l = exact;
    l.commit.writes = 0;
    cases.push(l);
    let mut l = exact;
    l.commit.partitions = 0;
    cases.push(l);
    let mut l = exact;
    l.logs -= 1;
    cases.push(l);
    let mut l = exact;
    l.logs_per_stat -= 1;
    cases.push(l);
    let mut l = exact;
    l.partition_bytes = 0;
    cases.push(l);
    let mut l = exact;
    l.member_bytes = 0;
    cases.push(l);
    for limits in cases {
        let (r, o) = allocations(|| run(&bytes, limits));
        assert!(r.is_err(), "{limits:?}");
        assert_eq!(o.reallocations, 0);
        assert_eq!(o.live, 0);
        assert!(o.requests <= 1, "semantic failure precedes typed Vecs");
    }
}
#[test]
fn aggregate_log_limit_and_unadmitted_limit_do_not_reset_per_stat_or_partition() {
    let second = raw_delta()
        .replace("\"f\"", "\"g\"")
        .replace(".f_", ".g_")
        .replace("\"f_", "\"g_");
    let bytes = root(&format!("{},{}", raw_delta(), second));
    let l = Limits {
        logs: 5,
        ..Limits::default()
    };
    assert!(matches!(
        run(&bytes, l),
        Err(Error::Limit {
            axis: "log references",
            ..
        })
    ));
    let bytes = root(&raw_delta().replace(
        r#""logOffset":7"#,
        r#""logOffset":7,"unknown":true,"cdcStats":{}"#,
    ));
    let l = Limits {
        unadmitted_fields: 1,
        ..Limits::default()
    };
    assert!(matches!(
        run(&bytes, l),
        Err(Error::Limit {
            axis: "unadmitted fields",
            ..
        })
    ));
}
#[test]
fn each_real_reservation_failure_is_fallible_and_keeps_the_same_prior_quote() {
    let bytes = root(&raw_delta().replace(r#""logOffset":7"#, r#""logOffset":7,"unknown":true"#));
    let quote = storage_quote::<()>(bytes.len(), &Limits::default()).unwrap();
    let (result, full) = allocations(|| run(&bytes, Limits::default()));
    result.unwrap();
    assert_eq!(full.requests, 4);
    for prefix in 1..=full.requests {
        let (result, seen) = measure_with_failure(prefix, || run(&bytes, Limits::default()));
        assert!(result.is_err());
        assert_eq!(seen.requests, prefix);
        assert_eq!(seen.live, 0);
        assert_eq!(seen.reallocations, 0);
        assert!(seen.requested <= quote.peak_requested_bytes);
    }
}
#[test]
fn every_reached_checkpoint_moves_original_heap_error_and_stops_immediately() {
    let bytes = root(
        r#"{"fileId":"f","path":"p/.f_100.log.1_0-0-1","prevCommit":"100","logVersion":1,"logFiles":[".f_100.log.1_0-0-1"],"unknown":true}"#,
    );
    let calls = Cell::new(0usize);
    decode(&bytes, "200", Limits::default(), || {
        calls.set(calls.get() + 1);
        Ok::<_, Box<usize>>(())
    })
    .unwrap();
    for prefix in 1..=calls.get() {
        let original = Box::new(prefix);
        let pointer = &*original as *const usize;
        let mut original = Some(original);
        let mut reached = 0;
        let (result, observed) = allocations(|| {
            decode(&bytes, "200", Limits::default(), || {
                reached += 1;
                assert!(reached <= prefix);
                if reached == prefix {
                    Err(original.take().unwrap())
                } else {
                    Ok(())
                }
            })
        });
        let returned = interrupted(result.unwrap_err());
        assert_eq!(&*returned as *const usize, pointer);
        assert_eq!(reached, prefix);
        assert_eq!(observed.reallocations, 0);
        assert_eq!(observed.live, 0);
    }
}
#[test]
fn generated_policy_failure_precedes_checkpoint_or_any_heap_request() {
    let bytes = root(raw_delta());
    for l in [
        Limits {
            logs: MAX_LOGS + 1,
            ..Limits::default()
        },
        Limits {
            member_bytes: MAX_MEMBER_BYTES + 1,
            ..Limits::default()
        },
    ] {
        let calls = Cell::new(0);
        let (r, o) = allocations(|| {
            decode(&bytes, "200", l, || {
                calls.set(calls.get() + 1);
                Ok::<_, ()>(())
            })
        });
        assert!(matches!(r, Err(Error::Policy)));
        assert_eq!(calls.get(), 0);
        assert_eq!(o.requests, 0);
    }
}
#[test]
fn base_stats_still_use_existing_cow_validator_and_never_hide_non_null_mor_fields() {
    for original in [
        base(),
        root(r#"{"fileId":"f","path":"p/f_0-0-1_200.parquet","baseFile":"f_0-0-1_100.parquet"}"#),
        root(r#"{"fileId":"f","path":"p/f_0-0-1_200.parquet","logFiles":[]}"#),
    ] {
        let cow = super::super::decode(
            &original,
            super::super::Action::Commit,
            "200",
            super::super::Limits::default(),
            || Ok::<_, ()>(()),
        );
        let mor = run(&original, Limits::default());
        assert_eq!(cow.is_ok(), mor.is_ok());
    }
}

#[test]
fn new_log_only_group_and_delete_controls_remain_declarations_not_base_or_row_fallbacks() {
    let bytes = root(
        r#"{"fileId":"f","path":"p/.f_200.log.1_0-0-1","prevCommit":"200","baseFile":"","logVersion":1,"logOffset":0,"logFiles":[".f_200.log.1_0-0-1"],"numDeletes":3}"#,
    );
    let out = run(&bytes, Limits::default()).unwrap();
    assert_eq!(out.stats.base_writes, 0);
    assert_eq!(out.stats.log_writes, 1);
    assert_eq!(string(*out.writes[0].base_file.value().unwrap()), "");
    assert!(
        out.unadmitted_fields
            .iter()
            .any(|f| f.reason == UnadmittedReason::ControlField)
    );
    assert_eq!(out.log_files.len(), 1);
}

#[test]
fn original_trips_delete_prepped_metadata_has_no_unadmitted_semantics() {
    const ORIGINAL: &[u8] = include_bytes!("../../checks/mor_commit/testdata/05.deltacommit");
    let limits = Limits::default();
    let quote = storage_quote::<()>(ORIGINAL.len(), &limits).unwrap();
    let (result, layout) =
        allocations(|| decode(ORIGINAL, "20250618054714114", limits, || Ok::<_, ()>(())));
    let out = result.unwrap();
    assert_eq!(string(*out.operation.value().unwrap()), "DELETE_PREPPED");
    assert_eq!(
        (
            out.stats.base_writes,
            out.stats.log_writes,
            out.stats.log_references
        ),
        (0, 1, 1)
    );
    assert_eq!(out.writes[0].kind, WrittenMemberKind::Log);
    assert_eq!(out.writes[0].file_size_in_bytes.value(), Some(&1098));
    let count = indexed_field_value(&out.original, "numDeletes").unwrap();
    let marker = indexed_field_value(&out.original, "_hoodie.spark.sql.writes.prepped").unwrap();
    assert_eq!(count.start..count.end, 342..343);
    assert_eq!(marker.start..marker.end, 1910..1916);
    assert_eq!(&ORIGINAL[count.start..count.end], b"3");
    assert_eq!(&ORIGINAL[marker.start..marker.end], br#""true""#);
    assert_eq!(layout.reallocations, 0);
    assert_eq!(layout.requested, out.stats.requested_bytes);
    assert_eq!(layout.live, retained(&out));
    assert!(layout.peak <= quote.peak_requested_bytes);
    let unadmitted = out
        .unadmitted_fields
        .iter()
        .map(|field| {
            (
                field.reason,
                field.key.map(string),
                field.source.range.clone(),
            )
        })
        .collect::<Vec<_>>();
    assert!(
        unadmitted.is_empty(),
        "original Delete3 metadata must admit without erasing original evidence: {unadmitted:?}"
    );
}

// Mutations below are negative/boundary inputs, not additional upstream oracles.
fn mutated_trips_delete(from: &str, to: &str) -> Vec<u8> {
    let original = std::str::from_utf8(include_bytes!(
        "../../checks/mor_commit/testdata/05.deltacommit"
    ))
    .unwrap();
    assert_eq!(original.matches(from).count(), 1);
    original.replacen(from, to, 1).into_bytes()
}
fn run_trips_delete(bytes: &[u8], limits: Limits) -> Result<MorCommitDeclarations<'_>, Error<()>> {
    decode(bytes, "20250618054714114", limits, || Ok(()))
}
fn has_unadmitted(out: &MorCommitDeclarations<'_>, reason: UnadmittedReason, key: &str) -> bool {
    out.unadmitted_fields
        .iter()
        .any(|field| field.reason == reason && field.key.is_some_and(|text| string(text) == key))
}

#[test]
fn prepped_marker_requires_exact_true_string_and_an_already_supported_prepped_operation() {
    const MARKER: &str = "_hoodie.spark.sql.writes.prepped";
    for (operation, admitted) in [
        ("UPSERT_PREPPED", true),
        ("DELETE_PREPPED", true),
        ("UPSERT", false),
        ("INSERT", false),
        ("DELETE", false),
        ("FUTURE_PREPPED", false),
    ] {
        let bytes = mutated_trips_delete("DELETE_PREPPED", operation);
        // Zero is unchanged for non-DELETE operations; isolate marker admission.
        let bytes = String::from_utf8(bytes)
            .unwrap()
            .replace("\"numDeletes\" : 3", "\"numDeletes\" : 0")
            .into_bytes();
        let out = run_trips_delete(&bytes, Limits::default()).unwrap();
        assert_eq!(
            !has_unadmitted(&out, UnadmittedReason::ExtraMetadata, MARKER),
            admitted,
            "{operation}"
        );
        if admitted {
            assert!(out.unadmitted_fields.is_empty());
        }
    }
    for value in [
        "false",
        "true",
        "null",
        "0",
        "\"false\"",
        "\"True\"",
        "\"true \"",
        "{}",
    ] {
        let bytes = mutated_trips_delete(
            "\"_hoodie.spark.sql.writes.prepped\" : \"true\"",
            &format!("\"{MARKER}\" : {value}"),
        );
        let out = run_trips_delete(&bytes, Limits::default()).unwrap();
        assert!(
            has_unadmitted(&out, UnadmittedReason::ExtraMetadata, MARKER),
            "{value}"
        );
    }
    let bytes = mutated_trips_delete(
        "\"_hoodie.spark.sql.writes.prepped\" : \"true\"",
        r#""_hoodie.spark.sql.writes.\u0070repped" : "\u0074rue""#,
    );
    let out = run_trips_delete(&bytes, Limits::default()).unwrap();
    assert!(out.unadmitted_fields.is_empty());
    let value = indexed_field_value(&out.original, MARKER).unwrap();
    assert_eq!(&bytes[value.start..value.end], br#""\u0074rue""#);
    // The marker is optional evidence, not a new operation/default constructor.
    let bytes = mutated_trips_delete(",\n    \"_hoodie.spark.sql.writes.prepped\" : \"true\"", "");
    assert!(
        run_trips_delete(&bytes, Limits::default())
            .unwrap()
            .unadmitted_fields
            .is_empty()
    );
    let bytes = mutated_trips_delete(
        "\"_hoodie.spark.sql.writes.prepped\" : \"true\"",
        "\"unknownExtra\" : \"true\"",
    );
    let out = run_trips_delete(&bytes, Limits::default()).unwrap();
    assert!(has_unadmitted(
        &out,
        UnadmittedReason::ExtraMetadata,
        "unknownExtra"
    ));
}

#[test]
fn delete_prepped_log_count_uses_strict_unsigned_original_token_without_row_authority() {
    for value in ["0", "3", "18446744073709551615"] {
        let bytes =
            mutated_trips_delete("\"numDeletes\" : 3", &format!("\"numDeletes\" : {value}"));
        let out = run_trips_delete(&bytes, Limits::default()).unwrap();
        assert!(out.unadmitted_fields.is_empty(), "{value}");
        let token = indexed_field_value(&out.original, "numDeletes").unwrap();
        assert_eq!(token.kind, Kind::Number);
        assert_eq!(&bytes[token.start..token.end], value.as_bytes());
        // It remains in original JSON only; the declared log's 1098-byte write
        // extent is independent, and actual Delete body/count is still W work.
        assert_eq!(out.writes[0].file_size_in_bytes.value(), Some(&1098));
    }
    for value in [
        "null",
        "true",
        "\"3\"",
        "-1",
        "-0",
        "3.0",
        "3e0",
        "18446744073709551616",
        "[]",
    ] {
        let bytes =
            mutated_trips_delete("\"numDeletes\" : 3", &format!("\"numDeletes\" : {value}"));
        let out = run_trips_delete(&bytes, Limits::default()).unwrap();
        assert!(
            has_unadmitted(&out, UnadmittedReason::ControlField, "numDeletes"),
            "{value}"
        );
    }
}

#[test]
fn nonzero_delete_count_stays_unadmitted_for_other_operations_base_stats_and_other_controls() {
    for operation in [
        "UPSERT",
        "INSERT",
        "UPSERT_PREPPED",
        "DELETE",
        "FUTURE_PREPPED",
    ] {
        let bytes = mutated_trips_delete("DELETE_PREPPED", operation);
        let out = run_trips_delete(&bytes, Limits::default()).unwrap();
        assert!(
            has_unadmitted(&out, UnadmittedReason::ControlField, "numDeletes"),
            "{operation}"
        );
    }
    let source = std::str::from_utf8(include_bytes!(
        "../../checks/mor_commit/testdata/04.deltacommit"
    ))
    .unwrap()
    .replace(
        "\"operationType\" : \"UPSERT\"",
        "\"operationType\" : \"DELETE_PREPPED\"",
    )
    .replacen("\"numDeletes\" : 0", "\"numDeletes\" : 3", 1);
    let out = decode(
        source.as_bytes(),
        "20250618054711154",
        Limits::default(),
        || Ok::<_, ()>(()),
    )
    .unwrap();
    assert_eq!(out.stats.base_writes, 3);
    assert!(has_unadmitted(
        &out,
        UnadmittedReason::ControlField,
        "numDeletes"
    ));
    for control in [
        "totalWriteErrors",
        "totalLogRecords",
        "totalLogBlocks",
        "totalRollbackBlocks",
    ] {
        let bytes =
            mutated_trips_delete(&format!("\"{control}\" : 0"), &format!("\"{control}\" : 1"));
        let out = run_trips_delete(&bytes, Limits::default()).unwrap();
        assert!(
            has_unadmitted(&out, UnadmittedReason::ControlField, control),
            "{control}"
        );
    }
}

#[test]
fn duplicate_prepped_marker_or_delete_count_still_refuses_before_any_heap_request() {
    for (from, to) in [
        (
            "\"numDeletes\" : 3",
            "\"numDeletes\" : 3, \"numDeletes\" : 3",
        ),
        (
            "\"numDeletes\" : 3",
            r#""numDeletes" : 3, "num\u0044eletes" : 3"#,
        ),
        (
            "\"_hoodie.spark.sql.writes.prepped\" : \"true\"",
            "\"_hoodie.spark.sql.writes.prepped\" : \"true\", \"_hoodie.spark.sql.writes.prepped\" : \"true\"",
        ),
        (
            "\"_hoodie.spark.sql.writes.prepped\" : \"true\"",
            r#""_hoodie.spark.sql.writes.prepped" : "true", "_hoodie.spark.sql.writes.\u0070repped" : "true""#,
        ),
    ] {
        let bytes = mutated_trips_delete(from, to);
        let (result, layout) = allocations(|| run_trips_delete(&bytes, Limits::default()));
        assert!(matches!(
            result,
            Err(Error::Json(JsonError::Syntax {
                kind: JsonSyntax::DuplicateKey,
                ..
            }))
        ));
        assert_eq!(layout.requests, 0);
        assert_eq!(layout.reallocations, 0);
        assert_eq!(layout.live, 0);
    }
}

#[test]
fn original_delete_prepped_exact_work_layout_and_each_reservation_remain_prior_bounded() {
    let bytes = include_bytes!("../../checks/mor_commit/testdata/05.deltacommit");
    let full = run_trips_delete(bytes, Limits::default()).unwrap();
    let mut exact = Limits::default();
    exact.commit.work_steps = full.stats.work_steps;
    exact.commit.requested_bytes = full.stats.requested_bytes;
    let (result, layout) = allocations(|| run_trips_delete(bytes, exact));
    let out = result.unwrap();
    assert!(out.unadmitted_fields.is_empty());
    assert_eq!(layout.requests, 3); // Index + write arena + log arena; no unknowns.
    assert_eq!(layout.reallocations, 0);
    assert_eq!(layout.requested, full.stats.requested_bytes);
    assert_eq!(layout.live, retained(&out));
    for limits in [
        {
            let mut l = exact;
            l.commit.work_steps -= 1;
            l
        },
        {
            let mut l = exact;
            l.commit.requested_bytes -= 1;
            l
        },
    ] {
        let (result, layout) = allocations(|| run_trips_delete(bytes, limits));
        assert!(matches!(result, Err(Error::Limit { .. })));
        assert!(
            layout.requests <= 1,
            "full replay and typed storage prepaid before constructors"
        );
        assert_eq!(layout.reallocations, 0);
        assert_eq!(layout.live, 0);
    }
    let quote = storage_quote::<()>(bytes.len(), &Limits::default()).unwrap();
    for prefix in 1..=layout.requests {
        let (result, layout) = measure_with_failure(prefix, || run_trips_delete(bytes, exact));
        assert!(matches!(
            result,
            Err(Error::Allocation { .. }) | Err(Error::Json(JsonError::Allocation { .. }))
        ));
        assert_eq!(layout.requests, prefix);
        assert_eq!(layout.live, 0);
        assert_eq!(layout.reallocations, 0);
        assert!(layout.requested <= quote.peak_requested_bytes);
    }
}

#[test]
fn prepped_marker_and_delete_count_every_checkpoint_moves_original_error_without_retry() {
    let bytes = String::from_utf8(root(
        &raw_delta().replace(r#""logOffset":7"#, r#""logOffset":7,"numDeletes":3"#),
    ))
    .unwrap()
    .replace(
        "\"operationType\":\"UPSERT\"",
        "\"operationType\":\"DELETE_PREPPED\"",
    )
    .replace(
        "\"extraMetadata\":{",
        "\"extraMetadata\":{\"_hoodie.spark.sql.writes.prepped\":\"true\",",
    )
    .into_bytes();
    let calls = Cell::new(0usize);
    let full = decode(&bytes, "200", Limits::default(), || {
        calls.set(calls.get() + 1);
        Ok::<_, Box<usize>>(())
    })
    .unwrap();
    assert!(full.unadmitted_fields.is_empty());
    for prefix in 1..=calls.get() {
        let original = Box::new(prefix);
        let pointer = &*original as *const usize;
        let mut original = Some(original);
        let mut reached = 0;
        let (result, layout) = allocations(|| {
            decode(&bytes, "200", Limits::default(), || {
                reached += 1;
                assert!(reached <= prefix);
                if reached == prefix {
                    Err(original.take().unwrap())
                } else {
                    Ok(())
                }
            })
        });
        let returned = interrupted(result.unwrap_err());
        assert_eq!(&*returned as *const usize, pointer);
        assert_eq!(reached, prefix);
        assert_eq!(layout.reallocations, 0);
        assert_eq!(layout.live, 0);
    }
}
