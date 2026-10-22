use super::*;

fn inspect(bytes: &[u8]) -> Result<JsonStats, JsonError<&'static str>> {
    preflight(bytes, &JsonLimits::default(), || Ok(()))
}
fn limited(bytes: &[u8], limits: JsonLimits) -> Result<JsonStats, JsonError<&'static str>> {
    preflight(bytes, &limits, || Ok(()))
}
fn syntax(bytes: &[u8], kind: JsonSyntax) {
    assert!(
        matches!(inspect(bytes), Err(JsonError::Syntax { kind: got, .. }) if got == kind),
        "{bytes:?}"
    );
}

#[test]
fn complete_grammar_accepts_scalars_containers_and_surrounding_json_whitespace() {
    for bytes in [
        b"null".as_slice(),
        b"false",
        b"true",
        b"-0",
        b"1.25e-12",
        b"1E+6",
        b"1e9999",
        b"[]",
        b"{}",
        b"\t\n {\"a\":[true,null,-23,{}]}\r ",
        br#""\"\\\/\b\f\n\r\t\u0000""#,
        "\"é中🦀\"".as_bytes(),
        br#""\u00e9\u4e2d\uD83E\uDD80""#,
    ] {
        assert!(inspect(bytes).is_ok(), "{bytes:?}");
    }
}

#[test]
fn node_and_string_counters_include_keys_without_counting_the_decode_pass_twice() {
    let text = "{\"a\":[\"é\",1],\"b\":true}";
    let stats = inspect(text.as_bytes()).unwrap();
    assert_eq!(stats.input_bytes, text.len());
    assert_eq!(stats.nodes, 7);
    assert_eq!(stats.strings, 3);
    assert_eq!(stats.string_source_bytes, 4);
    assert_eq!(stats.string_decoded_bytes, 4);
    assert_eq!(stats.container_items, 4);
    assert_eq!(stats.max_container_items, 2);
    assert_eq!(stats.depth, 2);
    assert_eq!(stats.number_bytes, 1);
    assert_eq!(stats.max_number_bytes, 1);
    let escaped = inspect(br#"{"\u0061":"\ud83e\udd80"}"#).unwrap();
    assert_eq!(escaped.string_source_bytes, 18);
    assert_eq!(escaped.string_decoded_bytes, 5);
}

#[test]
fn every_limit_has_an_exact_and_one_smaller_case() {
    let bytes = br#"{"name":["\u0061",-12.5e+6],"other":null}"#;
    let stats = inspect(bytes).unwrap();
    for axis in [
        JsonLimit::InputBytes,
        JsonLimit::Depth,
        JsonLimit::Nodes,
        JsonLimit::StringBytes,
        JsonLimit::TotalStringBytes,
        JsonLimit::ContainerItems,
        JsonLimit::TotalContainerItems,
        JsonLimit::NumberBytes,
        JsonLimit::WorkSteps,
    ] {
        let exact = match axis {
            JsonLimit::InputBytes => bytes.len(),
            JsonLimit::Depth => stats.depth,
            JsonLimit::Nodes => stats.nodes,
            JsonLimit::StringBytes => 6,
            JsonLimit::TotalStringBytes => stats.string_source_bytes,
            JsonLimit::ContainerItems => stats.max_container_items,
            JsonLimit::TotalContainerItems => stats.container_items,
            JsonLimit::NumberBytes => stats.max_number_bytes,
            JsonLimit::WorkSteps => stats.work_steps,
        };
        let apply = |limit| {
            let mut limits = JsonLimits::default();
            match axis {
                JsonLimit::InputBytes => limits.max_input_bytes = limit,
                JsonLimit::Depth => limits.max_depth = limit,
                JsonLimit::Nodes => limits.max_nodes = limit,
                JsonLimit::StringBytes => limits.max_string_bytes = limit,
                JsonLimit::TotalStringBytes => limits.max_total_string_bytes = limit,
                JsonLimit::ContainerItems => limits.max_container_items = limit,
                JsonLimit::TotalContainerItems => limits.max_total_container_items = limit,
                JsonLimit::NumberBytes => limits.max_number_bytes = limit,
                JsonLimit::WorkSteps => limits.max_work_steps = limit,
            }
            limits
        };
        assert!(limited(bytes, apply(exact)).is_ok(), "exact {axis:?}");
        assert!(
            matches!(limited(bytes, apply(exact - 1)), Err(JsonError::Limit { axis: actual, .. }) if actual == axis),
            "one smaller {axis:?}"
        );
    }
}

#[test]
fn zero_limits_allow_empty_strings_empty_containers_and_scalar_depth_zero() {
    let mut limits = JsonLimits {
        max_string_bytes: 0,
        max_total_string_bytes: 0,
        ..JsonLimits::default()
    };
    assert!(limited(br#""""#, limits).is_ok());
    assert!(limited(br#"{"":0}"#, limits).is_ok());
    assert!(limited(br#""a""#, limits).is_err());
    limits.max_container_items = 0;
    limits.max_total_container_items = 0;
    assert!(limited(b"{}", limits).is_ok());
    assert!(limited(b"[]", limits).is_ok());
    assert!(limited(b"[null]", limits).is_err());
    limits.max_depth = 0;
    assert!(limited(b"true", limits).is_ok());
    assert!(limited(b"[]", limits).is_err());
    limits.max_number_bytes = 0;
    assert!(limited(b"true", limits).is_ok());
    assert!(limited(b"0", limits).is_err());
    limits.max_nodes = 0;
    assert!(limited(b"true", limits).is_err());
    limits.max_work_steps = 0;
    assert!(limited(b"true", limits).is_err());
}

#[test]
fn delimiters_separators_and_trailing_input_are_not_a_lexical_approximation() {
    for bytes in [
        b"".as_slice(),
        b" ",
        b"[}",
        b"{]",
        b"{",
        b"[",
        b"{true:1}",
        b"{\"a\" 1}",
        b"{\"a\":1,}",
        b"[1,]",
        b"[1 2]",
        b"[1:2]",
        b"{\"a\":1 \"b\":2}",
        b"null null",
        b"nullx",
        b"[nulltrue]",
        b"\x0bnull",
        b"\xef\xbb\xbfnull",
    ] {
        assert!(inspect(bytes).is_err(), "{bytes:?}");
    }
    syntax(b"true false", JsonSyntax::TrailingInput);
}

#[test]
fn numbers_validate_grammar_without_float_conversion_or_normalization() {
    for bytes in [
        b"01".as_slice(),
        b"-01",
        b"+1",
        b".1",
        b"1.",
        b"1e",
        b"1e+",
        b"1e-",
        b"--1",
        b"-",
        b"NaN",
        b"Infinity",
        b"0x10",
    ] {
        assert!(inspect(bytes).is_err(), "{bytes:?}");
    }
    assert!(inspect(b"1e9999").is_ok());
    assert!(serde_json::from_slice::<serde_json::Value>(b"1e9999").is_err());
    let text = format!("-0.{}e-{}", "0".repeat(10_000), "0".repeat(10_000));
    let limits = JsonLimits {
        max_number_bytes: text.len(),
        ..JsonLimits::default()
    };
    assert!(limited(text.as_bytes(), limits).is_ok());
}

#[test]
fn malformed_utf8_escapes_controls_and_surrogates_are_rejected() {
    for bytes in [
        b"\"\xc0\xaf\"".as_slice(),
        b"\"\xed\xa0\x80\"",
        b"\"\xf4\x90\x80\x80\"",
        b"\"\x80\"",
        b"\"\xe2\x82\"",
        b"\"\xff\"",
        b"\xff",
        b"[\xff]",
        b"\"a\n\"",
        b"\"a\x00\"",
        br#""\x20""#,
        br#""\u12""#,
        br#""\uZZZZ""#,
        br#""\ud800""#,
        br#""\udc00""#,
        br#""\ud800a""#,
        br#""\ud800\u0041""#,
        br#""\ud800\ud800""#,
    ] {
        assert!(inspect(bytes).is_err(), "{bytes:?}");
    }
    assert!(inspect(br#""\u0000\n\ud800\udc00\udbff\udfff""#).is_ok());
}

#[test]
fn duplicate_keys_compare_decoded_unicode_with_per_object_scope() {
    for bytes in [
        br#"{"name":0,"n\u0061me":1}"#.as_slice(),
        "{\"é\":0,\"\\u00e9\":1}".as_bytes(),
        "{\"🦀\":0,\"\\ud83e\\udd80\":1}".as_bytes(),
        br#"{"":0,"":1}"#,
        br#"{"a/b":0,"a\/b":1}"#,
        br#"{"x":{"a":0,"\u0061":1}}"#,
    ] {
        syntax(bytes, JsonSyntax::DuplicateKey);
    }
    assert!(inspect(br#"{"a":{"x":0},"b":{"x":1}}"#).is_ok());
    assert!(
        inspect("{\"é\":0,\"é\":1}".as_bytes()).is_ok(),
        "no NFC normalization"
    );
}

#[test]
fn aggregate_items_and_strings_include_all_nested_and_sibling_containers() {
    let text = br#"[["aa"],["bb"],{"cc":["dd"]}]"#;
    let stats = inspect(text).unwrap();
    assert_eq!(stats.container_items, 7);
    assert_eq!(stats.string_source_bytes, 8);
    let limits = JsonLimits {
        max_total_string_bytes: 7,
        ..JsonLimits::default()
    };
    assert!(matches!(
        limited(text, limits),
        Err(JsonError::Limit {
            axis: JsonLimit::TotalStringBytes,
            ..
        })
    ));
    let limits = JsonLimits {
        max_total_container_items: 6,
        ..JsonLimits::default()
    };
    assert!(matches!(
        limited(text, limits),
        Err(JsonError::Limit {
            axis: JsonLimit::TotalContainerItems,
            ..
        })
    ));
}

#[test]
fn hard_stack_ceiling_is_checked_before_recursion_even_for_maximum_caller_limits() {
    let limits = JsonLimits {
        max_depth: usize::MAX,
        ..JsonLimits::default()
    };
    assert!(matches!(
        limited(b"0", limits),
        Err(JsonError::UnsupportedDepthLimit { .. })
    ));
    let text = format!("{}0{}", "[".repeat(MAX_DEPTH), "]".repeat(MAX_DEPTH));
    let limits = JsonLimits {
        max_depth: MAX_DEPTH,
        ..JsonLimits::default()
    };
    assert_eq!(limited(text.as_bytes(), limits).unwrap().depth, MAX_DEPTH);
    let over = format!("[{text}]");
    assert!(matches!(
        limited(over.as_bytes(), limits),
        Err(JsonError::Limit {
            axis: JsonLimit::Depth,
            ..
        })
    ));
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stop {
    Cancel,
    Deadline,
}

#[test]
fn interruption_is_exact_during_long_numbers_strings_whitespace_and_key_work() {
    let prefix = "a".repeat(4_000);
    let inputs = [
        format!("{}null", " ".repeat(10_000)),
        format!("1e{}", "0".repeat(10_000)),
        format!("\"{}\"", "é".repeat(8_000)),
        format!("\"{}\"", "\\u0061".repeat(8_000)),
        format!("{{\"{prefix}c\":0,\"{prefix}a\":1,\"{prefix}b\":2}}"),
    ];
    for input in inputs {
        let limits = JsonLimits {
            max_number_bytes: input.len(),
            ..JsonLimits::default()
        };
        let mut calls = 0;
        preflight(input.as_bytes(), &limits, || {
            calls += 1;
            Ok::<_, Stop>(())
        })
        .unwrap();
        assert!(calls >= 10);
        for fail_at in 1..=calls {
            let mut ticks = 0;
            let reason = if fail_at % 2 == 0 {
                Stop::Deadline
            } else {
                Stop::Cancel
            };
            assert_eq!(
                preflight(input.as_bytes(), &limits, || {
                    ticks += 1;
                    if ticks == fail_at {
                        Err(reason)
                    } else {
                        Ok(())
                    }
                }),
                Err(JsonError::Interrupted(reason))
            );
        }
    }
}

#[test]
fn key_comparison_and_index_movement_consume_work_beyond_source_scanning() {
    let prefix = "x".repeat(128);
    let text = format!("{{\"{prefix}c\":0,\"{prefix}b\":1,\"{prefix}a\":2}}");
    let stats = inspect(text.as_bytes()).unwrap();
    assert!(stats.work_steps > text.len() * 2);
    let limits = JsonLimits {
        max_work_steps: text.len() * 2,
        ..JsonLimits::default()
    };
    assert!(matches!(
        limited(text.as_bytes(), limits),
        Err(JsonError::Limit {
            axis: JsonLimit::WorkSteps,
            ..
        })
    ));
}

#[test]
fn admission_matches_serde_json_for_a_deterministic_mutation_corpus() {
    let samples = [
        r#"{"a":[1,-1.25e+3,true,null,"é\u0000🦀"],"b":{}}"#,
        r#"[[],{"name":"value","other":false},0]"#,
        r#""\ud83e\udd80\\\"""#,
    ];
    for text in samples {
        let bytes = text.as_bytes();
        for cut in 0..=bytes.len() {
            let candidate = &bytes[..cut];
            assert_eq!(
                inspect(candidate).is_ok(),
                serde_json::from_slice::<serde_json::Value>(candidate).is_ok(),
                "prefix {candidate:?}"
            );
        }
        for at in 0..bytes.len() {
            for replacement in 0..=255_u8 {
                let mut candidate = bytes.to_vec();
                candidate[at] = replacement;
                let ours = inspect(&candidate);
                // Duplicate names are intentionally stricter than serde's map.
                if matches!(
                    ours,
                    Err(JsonError::Syntax {
                        kind: JsonSyntax::DuplicateKey,
                        ..
                    })
                ) {
                    continue;
                }
                assert_eq!(
                    ours.is_ok(),
                    serde_json::from_slice::<serde_json::Value>(&candidate).is_ok(),
                    "at {at}, byte {replacement}: {candidate:?}; {ours:?}"
                );
            }
        }
    }
}

#[test]
fn generated_valid_values_roundtrip_without_borrowing_semantic_representation() {
    for n in 0..128_u32 {
        let value = serde_json::json!({
            "n": n, "signed": -(i64::from(n)), "text": format!("value {n} · é 🦀"),
            "list": [null, true, false, {"nested": [n, n + 1]}]
        });
        let bytes = serde_json::to_vec(&value).unwrap();
        assert!(inspect(&bytes).is_ok());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
            value
        );
    }
}
