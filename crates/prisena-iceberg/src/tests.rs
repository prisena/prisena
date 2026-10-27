use super::*;
use serde_json::json;
use std::convert::Infallible;

fn v1() -> Value {
    json!({"format-version":1,"schema":{"type":"struct","fields":[{"id":1,"name":"id","required":true,"type":"long"}]},"partition-spec":[],"current-snapshot-id":-1})
}

#[test]
fn explicit_null_snapshot_is_retained_and_distinct_from_absence_and_minus_one() {
    let mut value = v1();
    value["current-snapshot-id"] = Value::Null;
    let bytes = serde_json::to_vec(&value).unwrap();
    let inspection = inspect(&bytes, || Ok::<_, Infallible>(())).unwrap();
    assert_eq!(inspection.current_snapshot_id(), None);
    assert_eq!(
        inspection.current_snapshot_declaration(),
        CurrentSnapshotDeclaration::ExplicitNull
    );
    assert_eq!(
        inspection.metadata().get("current-snapshot-id"),
        Some(&Value::Null)
    );
    assert!(!inspection.metadata().contains_key("snapshots"));

    value.as_object_mut().unwrap().remove("current-snapshot-id");
    let absent = inspect(&serde_json::to_vec(&value).unwrap(), || {
        Ok::<_, Infallible>(())
    })
    .unwrap();
    assert_eq!(
        absent.current_snapshot_declaration(),
        CurrentSnapshotDeclaration::NotDeclared
    );
    value["current-snapshot-id"] = json!(-1);
    let sentinel = inspect(&serde_json::to_vec(&value).unwrap(), || {
        Ok::<_, Infallible>(())
    })
    .unwrap();
    assert_eq!(
        sentinel.current_snapshot_declaration(),
        CurrentSnapshotDeclaration::ExplicitNone
    );
}
fn v2() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../test-data/iceberg-json-v2/metadata/00001.metadata.json"
    ))
    .unwrap()
}
fn parse(value: &Value) -> Result<IcebergInspection, IcebergError<Infallible>> {
    inspect(&serde_json::to_vec(value).unwrap(), || Ok(()))
}

#[test]
fn legacy_partition_field_ids_remain_optional_and_accept_positive_i32_boundaries() {
    for own in [1, i64::from(i32::MAX)] {
        let mut metadata = v1();
        metadata["partition-spec"] = json!([
            {"source-id":1,"name":"missing_before","transform":"identity"},
            {"source-id":1,"field-id":own,"name":"present","transform":"identity"},
            {"source-id":1,"name":"missing_after","transform":"identity"}
        ]);
        metadata["last-partition-id"] = json!(own);
        let inspection = parse(&metadata).unwrap();
        let fields = inspection.array("partition-spec");
        assert!(fields[0].get("field-id").is_none());
        assert_eq!(fields[1]["field-id"].as_i64(), Some(own));
        assert!(fields[2].get("field-id").is_none());
    }
}

#[test]
fn legacy_partition_field_ids_refuse_invalid_recognized_integer_domains() {
    for own in [json!(0), json!(-1), json!("1000"), json!(2147483648_i64)] {
        let mut metadata = v1();
        metadata["partition-spec"] =
            json!([{"source-id":1,"field-id":own,"name":"p","transform":"identity"}]);
        assert!(
            matches!(parse(&metadata), Err(IcebergError::Invalid(_))),
            "present legacy field-id must be positive i32: {own}"
        );
    }
}

#[test]
fn legacy_partition_field_ids_refuse_duplicate_present_ids() {
    let mut metadata = v1();
    metadata["partition-spec"] = json!([
        {"source-id":1,"name":"missing_before","transform":"identity"},
        {"source-id":1,"field-id":1000,"name":"first","transform":"identity"},
        {"source-id":1,"name":"missing_between","transform":"identity"},
        {"source-id":1,"field-id":1000,"name":"duplicate","transform":"identity"}
    ]);
    assert!(matches!(parse(&metadata), Err(IcebergError::Invalid(_))));
}

#[test]
fn legacy_partition_field_ids_cannot_exceed_last_partition_id() {
    let mut metadata = v1();
    metadata["partition-spec"] =
        json!([{"source-id":1,"field-id":1000,"name":"p","transform":"identity"}]);
    metadata["last-partition-id"] = json!(1000);
    assert!(parse(&metadata).is_ok());
    metadata["partition-spec"][0]["field-id"] = json!(1001);
    assert!(matches!(parse(&metadata), Err(IcebergError::Invalid(_))));
}

#[test]
fn known_i32_identity_domain_counterexample_is_refused() {
    let bytes = br#"{"format-version":1,"schema":{"type":"struct","schema-id":2147483648,"fields":[{"id":2147483648,"name":"x","required":false,"type":"long"}]},"current-schema-id":2147483648,"last-column-id":2147483648}"#;
    assert!(matches!(
        inspect(bytes, || Ok::<_, Infallible>(())),
        Err(IcebergError::Invalid(_))
    ));
}

fn known_i32_domain_fixture(family: &str, value: i64) -> Value {
    let mut metadata = if matches!(
        family,
        "schema-id"
            | "field-id"
            | "element-id"
            | "map-key-id"
            | "map-value-id"
            | "identifier-field-id"
            | "legacy-partition-source-id"
    ) {
        v1()
    } else {
        v2()
    };
    match family {
        "schema-id" => metadata["schema"]["schema-id"] = json!(value),
        "current-schema-id" => {
            metadata["schemas"][0]["schema-id"] = json!(value);
            metadata["current-schema-id"] = json!(value);
            metadata["snapshots"][0]["schema-id"] = json!(value);
        }
        "snapshot-schema-id" => {
            let mut historical = metadata["schemas"][0].clone();
            historical["schema-id"] = json!(value);
            metadata["schemas"].as_array_mut().unwrap().push(historical);
            metadata["snapshots"][0]["schema-id"] = json!(value);
        }
        "field-id" => metadata["schema"]["fields"][0]["id"] = json!(value),
        "element-id" => {
            metadata["schema"]["fields"][0]["type"] =
                json!({"type":"list","element-id":value,"element-required":false,"element":"long"})
        }
        "map-key-id" => {
            metadata["schema"]["fields"][0]["type"] = json!({"type":"map","key-id":value,"key":"long","value-id":2,"value-required":false,"value":"long"})
        }
        "map-value-id" => {
            metadata["schema"]["fields"][0]["type"] = json!({"type":"map","key-id":2,"key":"long","value-id":value,"value-required":false,"value":"long"})
        }
        "identifier-field-id" => {
            metadata["schema"]["fields"][0]["id"] = json!(value);
            metadata["schema"]["identifier-field-ids"] = json!([value]);
        }
        "spec-id" => metadata["partition-specs"]
            .as_array_mut()
            .unwrap()
            .push(json!({"spec-id":value,"fields":[]})),
        "default-spec-id" => {
            metadata["partition-specs"][0]["spec-id"] = json!(value);
            metadata["default-spec-id"] = json!(value);
        }
        "partition-source-id" | "sort-source-id" => {
            // The valid boundary references an actual admitted schema field.
            // The out-of-range case changes only the source-id declaration.
            metadata["schemas"][0]["fields"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":i32::MAX,"name":"wide_source","required":false,"type":"long"}));
            metadata["last-column-id"] = json!(i32::MAX);
            if family == "partition-source-id" {
                metadata["partition-specs"][0]["fields"] =
                    json!([{"source-id":value,"field-id":1000,"name":"p","transform":"identity"}]);
                metadata["last-partition-id"] = json!(1000);
            } else {
                metadata["sort-orders"][0]["fields"] = json!([{"source-id":value,"transform":"identity","direction":"asc","null-order":"nulls-first"}]);
            }
        }
        "partition-field-id" => {
            metadata["partition-specs"][0]["fields"] =
                json!([{"source-id":1,"field-id":value,"name":"p","transform":"identity"}]);
            metadata["last-partition-id"] = json!(value);
        }
        "last-column-id" | "last-partition-id" => metadata[family] = json!(value),
        "legacy-partition-source-id" => {
            metadata["schema"]["fields"][0]["id"] = json!(i32::MAX);
            metadata["partition-spec"] =
                json!([{"source-id":value,"name":"p","transform":"identity"}]);
        }
        "min-snapshots-to-keep" => metadata["refs"]["main"][family] = json!(value),
        _ => panic!("unknown recognized i32 domain fixture"),
    }
    metadata
}

#[test]
fn recognized_i32_identity_and_counter_families_accept_max_and_refuse_overflow() {
    for family in [
        "schema-id",
        "current-schema-id",
        "snapshot-schema-id",
        "field-id",
        "element-id",
        "map-key-id",
        "map-value-id",
        "identifier-field-id",
        "spec-id",
        "default-spec-id",
        "partition-source-id",
        "sort-source-id",
        "partition-field-id",
        "last-column-id",
        "last-partition-id",
        "legacy-partition-source-id",
        "min-snapshots-to-keep",
    ] {
        let accepted = parse(&known_i32_domain_fixture(family, i64::from(i32::MAX)));
        assert!(
            accepted.is_ok(),
            "{family} must admit i32::MAX: {accepted:?}"
        );
        assert!(
            matches!(
                parse(&known_i32_domain_fixture(family, i64::from(i32::MAX) + 1)),
                Err(IcebergError::Invalid(_))
            ),
            "{family} must refuse i32::MAX + 1"
        );
    }
}

#[test]
fn snapshot_sort_order_sequence_time_and_retention_ages_keep_their_i64_domain() {
    let mut metadata = v2();
    metadata["current-snapshot-id"] = json!(i64::MAX);
    metadata["snapshots"][0]["snapshot-id"] = json!(i64::MAX);
    metadata["snapshots"][0]["timestamp-ms"] = json!(i64::MAX);
    metadata["snapshots"][0]["sequence-number"] = json!(i64::MAX);
    metadata["last-updated-ms"] = json!(i64::MAX);
    metadata["last-sequence-number"] = json!(i64::MAX);
    metadata["snapshot-log"][1]["snapshot-id"] = json!(i64::MAX);
    metadata["snapshot-log"][1]["timestamp-ms"] = json!(i64::MAX);
    metadata["sort-orders"][0]["order-id"] = json!(i64::MAX);
    metadata["default-sort-order-id"] = json!(i64::MAX);
    metadata["refs"]["main"]["snapshot-id"] = json!(i64::MAX);
    metadata["refs"]["main"]["min-snapshots-to-keep"] = json!(i32::MAX);
    metadata["refs"]["main"]["max-snapshot-age-ms"] = json!(i64::MAX);
    metadata["refs"]["main"]["max-ref-age-ms"] = json!(i64::MAX);
    let inspection = parse(&metadata).unwrap();
    assert_eq!(inspection.current_snapshot_id(), Some(i64::MAX));
    for field in [
        "last-updated-ms",
        "last-sequence-number",
        "default-sort-order-id",
    ] {
        assert_eq!(inspection.metadata()[field].as_i64(), Some(i64::MAX));
    }
    assert_eq!(
        inspection.array("sort-orders")[0]["order-id"].as_i64(),
        Some(i64::MAX)
    );
    for field in ["max-snapshot-age-ms", "max-ref-age-ms"] {
        assert_eq!(
            inspection.metadata()["refs"]["main"][field].as_i64(),
            Some(i64::MAX)
        );
    }
}

#[test]
fn unknown_nested_integer_declarations_do_not_gain_known_i32_constraints() {
    let bytes = br#"{"format-version":1,"schema":{"type":"struct","fields":[{"id":1,"name":"id","required":true,"type":"long"}],"vendor":{"schema-id":2147483648,"exact":18446744073709551615,"wide":18446744073709551617}},"partition-spec":[],"current-snapshot-id":-1}"#;
    let inspection = inspect(bytes, || Ok::<_, Infallible>(())).unwrap();
    let vendor = &inspection.metadata()["schema"]["vendor"];
    assert_eq!(vendor["schema-id"].as_i64(), Some(i64::from(i32::MAX) + 1));
    assert_eq!(vendor["exact"].as_u64(), Some(u64::MAX));
    assert!(vendor["wide"].is_number());
    assert_eq!(inspection.stats().input_bytes, bytes.len());
    // The raw input remains the caller's original source. Parsed floating
    // declarations are separately withheld by the existing native projection.
    assert!(
        std::str::from_utf8(bytes)
            .unwrap()
            .contains("18446744073709551617")
    );
}

#[test]
fn v1_missing_schema_ids_stay_unknown_and_empty_snapshot_never_infers_rows() {
    let inspection = parse(&v1()).unwrap();
    assert_eq!(inspection.format_version(), 1);
    assert_eq!(inspection.current_schema_id(), None);
    assert_eq!(inspection.current_snapshot_id(), None);
    assert_eq!(
        inspection.current_snapshot_declaration(),
        CurrentSnapshotDeclaration::ExplicitNone
    );
    assert!(inspection.array("snapshots").is_empty());
    assert_eq!(inspection.schemas().len(), 1);
    let mut value = v1();
    value.as_object_mut().unwrap().remove("current-snapshot-id");
    let missing = parse(&value).unwrap();
    assert_eq!(missing.current_snapshot_id(), None);
    assert_eq!(
        missing.current_snapshot_declaration(),
        CurrentSnapshotDeclaration::NotDeclared
    );
    value["snapshots"] = json!([]);
    assert!(parse(&value).unwrap().array("snapshots").is_empty());
    value["current-snapshot-id"] = json!(4);
    assert!(parse(&value).is_err());
}

#[test]
fn v2_exact_i64_snapshot_and_expired_history_remain_declared_evidence() {
    let inspection = parse(&v2()).unwrap();
    assert_eq!(inspection.current_schema_id(), Some(3));
    assert_eq!(inspection.current_snapshot_id(), Some(9007199254740993));
    assert_eq!(inspection.array("snapshot-log")[0]["snapshot-id"], 7);
    assert_eq!(
        inspection.array("metadata-log")[0]["metadata-file"],
        "file:///unopened/old.metadata.json"
    );
    assert_eq!(
        inspection.metadata()["location"],
        "s3://display-only-bucket/table"
    );
}

#[test]
fn shared_preflight_refuses_duplicate_escaped_keys_invalid_utf8_and_bad_numbers() {
    for bytes in [
        b"{\"format-version\":1,\"format-\\u0076ersion\":2}".as_slice(),
        b"{\"x\":\"\xff\"}",
        b"{\"x\":1e}",
        b"{\"x\":01}",
        b"{} {}",
    ] {
        assert!(matches!(
            inspect(bytes, || Ok::<_, Infallible>(())),
            Err(IcebergError::Json(_))
        ));
    }
    for replacement in [
        json!(1.5),
        json!("2"),
        json!(true),
        json!(null),
        json!(18446744073709551615u64),
    ] {
        let mut value = v2();
        value["format-version"] = replacement;
        assert!(matches!(parse(&value), Err(IcebergError::Invalid(_))));
    }
    let mut value = v2();
    value["format-version"] = json!(3);
    assert!(matches!(parse(&value), Err(IcebergError::Unsupported(_))));
}

#[test]
fn all_resource_axes_refuse_before_dom_funding() {
    let cases = [
        vec![b' '; MAX_METADATA_BYTES + 1],
        format!(
            "{}0{}",
            "[".repeat(MAX_JSON_DEPTH + 1),
            "]".repeat(MAX_JSON_DEPTH + 1)
        )
        .into_bytes(),
        format!(
            "[{}]",
            std::iter::repeat_n("0", MAX_CONTAINER_ITEMS + 1)
                .collect::<Vec<_>>()
                .join(",")
        )
        .into_bytes(),
        format!("{{\"x\":\"{}\"}}", "a".repeat(8193)).into_bytes(),
        format!(
            "[{}]",
            std::iter::repeat_n(
                format!(
                    "[{}]",
                    std::iter::repeat_n("0", 250).collect::<Vec<_>>().join(",")
                ),
                17
            )
            .collect::<Vec<_>>()
            .join(",")
        )
        .into_bytes(),
        format!("{{\"x\":{}}}", "1".repeat(33)).into_bytes(),
    ];
    for bytes in cases {
        let mut semantic = false;
        let result = inspect_with_funding(
            &bytes,
            || Ok::<_, Infallible>(()),
            |phase, _| {
                semantic |= phase == AllocationPhase::Semantic;
                Ok(())
            },
        );
        assert!(result.is_err());
        assert!(
            !semantic,
            "DOM funding must follow successful bounded preflight"
        );
    }
}

#[test]
fn semantic_funding_and_cancellation_preserve_original_causes() {
    let bytes = serde_json::to_vec(&v2()).unwrap();
    assert!(matches!(
        inspect_with_funding(
            &bytes,
            || Ok::<_, &'static str>(()),
            |phase, _| if phase == AllocationPhase::Semantic {
                Err("original-payment")
            } else {
                Ok(())
            }
        ),
        Err(IcebergError::Interrupted("original-payment"))
    ));
    for stop in 0..20 {
        let mut calls = 0;
        let result = inspect(&bytes, || {
            calls += 1;
            if calls > stop {
                Err("original-cancel")
            } else {
                Ok(())
            }
        });
        assert!(matches!(
            result,
            Err(IcebergError::Interrupted("original-cancel"))
        ));
    }
}

#[test]
fn identity_and_reference_coherence_rejects_conflicts_without_rejecting_expiry() {
    for (pointer, replacement) in [
        ("/current-schema-id", json!(44)),
        ("/current-snapshot-id", json!(7)),
        ("/current-snapshot-id", json!(-2)),
        ("/snapshots/0/schema-id", json!(99)),
        (
            "/snapshots/0/parent-snapshot-id",
            json!(9007199254740993i64),
        ),
        ("/snapshots/0/sequence-number", json!(2)),
        ("/refs/main/snapshot-id", json!(7)),
        ("/refs/main/type", json!("tag")),
        ("/default-spec-id", json!(4)),
        ("/default-sort-order-id", json!(8)),
        ("/last-column-id", json!(0)),
        ("/schemas/0/identifier-field-ids/0", json!(88)),
        ("/schemas/0/fields/1/id", json!(1)),
        ("/properties/owner", json!(true)),
    ] {
        let mut value = v2();
        *value.pointer_mut(pointer).unwrap() = replacement;
        assert!(parse(&value).is_err(), "{pointer}");
    }
    let mut value = v2();
    let duplicate = value["snapshots"][0].clone();
    value["snapshots"].as_array_mut().unwrap().push(duplicate);
    assert!(parse(&value).is_err());
    let mut value = v2();
    let duplicate = value["schemas"][0].clone();
    value["schemas"].as_array_mut().unwrap().push(duplicate);
    assert!(parse(&value).is_err());
    let mut value = v2();
    value["snapshot-log"][1]["timestamp-ms"] = json!(0);
    assert!(parse(&value).is_err());
}

#[test]
fn nested_list_map_and_struct_field_ids_share_one_schema_namespace() {
    let mut value = v1();
    value["schema"]["fields"][0]["type"] = json!({"type":"list","element-id":2,"element-required":false,"element":{"type":"map","key-id":3,"key":"string","value-id":4,"value-required":true,"value":"long"}});
    assert!(parse(&value).is_ok());
    value["schema"]["fields"][0]["type"]["element"]["value-id"] = json!(2);
    assert!(parse(&value).is_err());
}

mod requested_layouts {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;
    #[derive(Clone, Copy, Default, Debug)]
    struct Meter {
        enabled: bool,
        live: usize,
        peak: usize,
        foreign_free: usize,
    }
    thread_local! { static METER: Cell<Meter> = const { Cell::new(Meter { enabled: false, live: 0, peak: 0, foreign_free: 0 }) }; }
    struct Measured;
    #[global_allocator]
    static ALLOCATOR: Measured = Measured;
    fn add(n: usize) {
        let _ = METER.try_with(|m| {
            let mut value = m.get();
            if value.enabled {
                value.live += n;
                value.peak = value.peak.max(value.live);
                m.set(value);
            }
        });
    }
    fn sub(n: usize) {
        let _ = METER.try_with(|m| {
            let mut value = m.get();
            if value.enabled {
                value.foreign_free += n.saturating_sub(value.live);
                value.live = value.live.saturating_sub(n);
                m.set(value);
            }
        });
    }
    // Observe requested Layout sizes, with conservative old/new realloc overlap.
    // This is not process RSS or allocator-internal bookkeeping.
    unsafe impl GlobalAlloc for Measured {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            add(layout.size());
            let p = unsafe { System.alloc(layout) };
            if p.is_null() {
                sub(layout.size());
            }
            p
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            add(layout.size());
            let p = unsafe { System.alloc_zeroed(layout) };
            if p.is_null() {
                sub(layout.size());
            }
            p
        }
        unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
            sub(layout.size());
            unsafe { System.dealloc(p, layout) }
        }
        unsafe fn realloc(&self, p: *mut u8, old: Layout, new: usize) -> *mut u8 {
            add(new);
            let p = unsafe { System.realloc(p, old, new) };
            sub(if p.is_null() { new } else { old.size() });
            p
        }
    }
    fn run(bytes: &[u8]) {
        let mut lexical = 0;
        let mut semantic = 0;
        let mut lexical_peak = 0;
        METER.with(|m| {
            m.set(Meter {
                enabled: true,
                ..Meter::default()
            })
        });
        let value = inspect_with_funding(
            bytes,
            || Ok::<_, Infallible>(()),
            |phase, quote| {
                match phase {
                    AllocationPhase::Lexical => lexical = quote,
                    AllocationPhase::Semantic => {
                        lexical_peak = METER.with(|m| {
                            let mut v = m.get();
                            let p = v.peak;
                            v.peak = v.live;
                            m.set(v);
                            p
                        });
                        semantic = quote;
                    }
                }
                Ok(())
            },
        )
        .unwrap();
        let allowance = value.semantic_retained_allowance().unwrap();
        let retained = METER.with(|m| m.get().live);
        drop(value);
        let measured = METER.with(|m| {
            let v = m.get();
            m.set(Meter::default());
            v
        });
        assert_eq!(measured.live, 0, "{measured:?}");
        assert_eq!(measured.foreign_free, 0, "{measured:?}");
        assert!(
            lexical_peak as u64 <= lexical,
            "lexical {lexical_peak} > {lexical}"
        );
        assert!(
            measured.peak as u64 <= semantic,
            "semantic {measured:?} > {semantic}"
        );
        assert!(
            retained as u64 <= allowance,
            "retained {retained} > {allowance}"
        );
    }
    #[test]
    fn low_occupancy_growth_and_escaped_string_requested_layouts_fit_prior_quotes() {
        run(&serde_json::to_vec(&v1()).unwrap());
        run(&serde_json::to_vec(&v2()).unwrap());
        let mut value = v1();
        let mut nested = json!(0);
        for _ in 0..16 {
            nested = json!({"":nested});
        }
        value["unknown-retained"] = nested;
        run(&serde_json::to_vec(&value).unwrap());
        for entries in [1, 3, 7, 15, 31, 63, 127, 255, 256] {
            let mut value = v1();
            value["properties"] = Value::Object(
                (0..entries)
                    .map(|n| (format!("p{n}"), json!("x")))
                    .collect(),
            );
            run(&serde_json::to_vec(&value).unwrap());
        }
        let bytes = serde_json::to_string(&v1()).unwrap();
        let bytes = bytes.replacen(
            "\"partition-spec\":[]",
            &format!(
                "\"partition-spec\":[],\"properties\":{{\"escaped\":\"{}\"}}",
                "\\u0061".repeat(1000)
            ),
            1,
        );
        run(bytes.as_bytes());
    }
}

thread_local! {
    static VALUE_CONSTRUCTOR_ENTRIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
pub(super) fn note_value_constructor() {
    VALUE_CONSTRUCTOR_ENTRIES.with(|n| n.set(n.get() + 1));
}
fn reset_value_constructor() {
    VALUE_CONSTRUCTOR_ENTRIES.with(|n| n.set(0));
}
fn value_constructor_entries() -> usize {
    VALUE_CONSTRUCTOR_ENTRIES.with(std::cell::Cell::get)
}

#[test]
fn representation_key_refusal_is_before_semantic_payment_and_real_value_constructor() {
    for bytes in [
        br#"{"$serde_json::private::RawValue":"{}"}"#.as_slice(),
        br#"{"\u0024serde_json::private::RawValue":"{}"}"#,
        br#"{"$serde_json::private::Raw\u0056alue":"{}"}"#,
        br#"{"normal":0,"$serde_json::private::RawValue":"{}"}"#,
        br#"{"opaque":{"$serde_json::private::RawValue":"{}"}}"#,
        br#"[{"$serde_json::private::RawValue":"{}"}]"#,
        br#"{"$serde_json::private::Number":"0"}"#,
        br#"{"\u0024serde_json::private::Number":"0"}"#,
        br#"{"normal":0,"$serde_json::private::Number":"0"}"#,
        br#"{"opaque":{"$serde_json::private::Number":"0"}}"#,
    ] {
        reset_value_constructor();
        let mut phases = Vec::with_capacity(2);
        let result = inspect_with_funding(
            bytes,
            || Ok::<_, Infallible>(()),
            |phase, _| {
                phases.push(phase);
                Ok(())
            },
        );
        assert!(matches!(
            result,
            Err(IcebergError::Json(JsonError::KeyRejected { .. }))
        ));
        assert_eq!(phases, [AllocationPhase::Lexical]);
        assert_eq!(value_constructor_entries(), 0);
    }
}

#[test]
fn representation_key_strings_and_suffix_names_reach_a_real_admitted_constructor() {
    let mut metadata = v1();
    metadata["opaque"] = json!({
        "rawName": "$serde_json::private::RawValue",
        "numberName": "$serde_json::private::Number",
        "$serde_json::private::RawValue_suffix": "{}",
        "$serde_json::private::Number_suffix": "0"
    });
    let bytes = serde_json::to_vec(&metadata).unwrap();
    reset_value_constructor();
    let admitted = inspect(&bytes, || Ok::<_, Infallible>(())).unwrap();
    assert_eq!(value_constructor_entries(), 1);
    assert_eq!(admitted.metadata()["opaque"], metadata["opaque"]);
}

#[test]
fn representation_key_checks_keep_original_typed_interruptions_and_funding_errors() {
    use std::sync::Arc;
    let bytes = serde_json::to_vec(&v1()).unwrap();
    let mut calls = 0;
    inspect(&bytes, || {
        calls += 1;
        Ok::<_, Arc<u8>>(())
    })
    .unwrap();
    for fail_at in 1..=calls {
        let original = Arc::new(73_u8);
        let mut tick = 0;
        let failure = inspect(&bytes, || {
            tick += 1;
            if tick == fail_at {
                Err(Arc::clone(&original))
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert!(
            matches!(failure, IcebergError::Interrupted(ref got) if Arc::ptr_eq(got, &original))
        );
        assert_eq!(tick, fail_at);
    }
    for phase in [AllocationPhase::Lexical, AllocationPhase::Semantic] {
        reset_value_constructor();
        let original = Arc::new(74_u8);
        let failure = inspect_with_funding(
            &bytes,
            || Ok::<_, Arc<u8>>(()),
            |at, _| {
                if at == phase {
                    Err(Arc::clone(&original))
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
        assert!(
            matches!(failure, IcebergError::Interrupted(ref got) if Arc::ptr_eq(got, &original))
        );
        assert_eq!(value_constructor_entries(), 0);
    }
}

#[test]
fn representation_key_serde_reference_branches_are_observed_not_used_as_admission_policy() {
    let raw: Value = serde_json::from_slice(br#"{"$serde_json::private::RawValue":"{}"}"#).unwrap();
    let number: Value = serde_json::from_slice(br#"{"$serde_json::private::Number":"0"}"#).unwrap();
    let raw_enabled = raw == json!({});
    let number_enabled = number == json!(0);
    assert!(
        raw_enabled
            || raw
                .get("$serde_json::private::RawValue")
                .and_then(Value::as_str)
                == Some("{}")
    );
    assert!(
        number_enabled
            || number
                .get("$serde_json::private::Number")
                .and_then(Value::as_str)
                == Some("0")
    );
    eprintln!("reference serde RawValue branch enabled: {raw_enabled}");
    eprintln!("reference serde Number branch enabled: {number_enabled}");
}

#[test]
fn representation_key_expansion_examples_refuse_before_the_real_constructor() {
    let source = serde_json::to_string(&v1()).unwrap();
    let padded = format!("{}{}", " ".repeat(4_000), source);
    let wrapped = format!(
        r#"{{"$serde_json::private::RawValue":{}}}"#,
        serde_json::to_string(&padded).unwrap()
    );
    let inner = format!(
        "[{}]",
        std::iter::repeat_n("0", 2_000)
            .collect::<Vec<_>>()
            .join(",")
    );
    let mut metadata = v1();
    metadata["opaque"] = json!({"$serde_json::private::RawValue": inner});
    let opaque = serde_json::to_vec(&metadata).unwrap();
    for bytes in [wrapped.as_bytes(), opaque.as_slice()] {
        reset_value_constructor();
        assert!(matches!(
            inspect(bytes, || Ok::<_, Infallible>(())),
            Err(IcebergError::Json(JsonError::KeyRejected { .. }))
        ));
        assert_eq!(value_constructor_entries(), 0);
    }
}

#[test]
fn representation_key_observe_ordinary_work_checkpoint_and_payment_trace() {
    let bytes = serde_json::to_vec(&v1()).unwrap();
    let mut calls = 0;
    let mut quotes = Vec::with_capacity(2);
    let admitted = inspect_with_funding(
        &bytes,
        || {
            calls += 1;
            Ok::<_, Infallible>(())
        },
        |phase, bytes| {
            quotes.push((phase, bytes));
            Ok(())
        },
    )
    .unwrap();
    eprintln!(
        "ordinary Iceberg trace: work={} checkpoints={calls} quotes={quotes:?}",
        admitted.stats().work_steps
    );
}

#[test]
fn official_implicit_zero_defaults_preserve_original_declarations_without_inventing_rows() {
    for keep_other in [false, true] {
        let mut v = v2();
        v["partition-specs"] = if keep_other {
            json!([{"spec-id": 4, "fields": []}])
        } else {
            json!([])
        };
        v["sort-orders"] = if keep_other {
            json!([{"order-id": 8, "fields": []}])
        } else {
            json!([])
        };
        let admitted = parse(&v).unwrap();
        assert_eq!(admitted.metadata(), v.as_object().unwrap());
        assert_eq!(
            admitted.array("partition-specs").len(),
            usize::from(keep_other)
        );
        assert_eq!(admitted.array("sort-orders").len(), usize::from(keep_other));
        assert!(
            !admitted
                .array("partition-specs")
                .iter()
                .any(|v| v["spec-id"] == 0)
        );
        assert!(
            !admitted
                .array("sort-orders")
                .iter()
                .any(|v| v["order-id"] == 0)
        );
    }
    for list in ["partition-specs", "sort-orders"] {
        let mut missing = v2();
        missing.as_object_mut().unwrap().remove(list);
        assert!(
            parse(&missing).is_err(),
            "V2's required array {list} is not fabricated"
        );
    }
    let mut legacy = v1();
    legacy["default-sort-order-id"] = json!(0);
    let admitted = parse(&legacy).unwrap();
    assert!(!admitted.metadata().contains_key("sort-orders"));
    // V1's explicit empty partition-specs vector does not have V2's fallback.
    legacy["default-spec-id"] = json!(0);
    legacy["partition-specs"] = json!([]);
    assert!(parse(&legacy).is_err());
    for key in ["default-spec-id", "default-sort-order-id"] {
        let mut v = v2();
        v[key] = json!(99);
        assert!(matches!(
            parse(&v),
            Err(IcebergError::Invalid(
                "default spec/order ID is absent from its declarations"
            ))
        ));
    }
}
