//! Actual official TableMetadata constructors, same original q/q−1 account.
//! Included under the existing native importer observer; no second allocator.
use super::*;
use crate::official_quote::table_metadata as table_q;
use crate::source_control::OriginalCaptureControl;
use iceberg::spec::TableMetadata;

fn declaration() -> serde_json::Value {
    serde_json::from_slice(include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../test-data/iceberg-json-v2/metadata/00001.metadata.json"
    )))
    .unwrap()
}
fn inspect(source: &[u8]) -> prisena_iceberg::IcebergInspection {
    // Independent trusted fixture setup. This DOM has its own earlier JSON
    // payment in production; the observed interval is official construction.
    prisena_iceberg::inspect(source, || Ok::<(), ()>(())).unwrap()
}
fn actual(v: &serde_json::Value) {
    actual_v2_source(serde_json::to_vec(v).unwrap());
}
fn actual_v2_source(source: Vec<u8>) {
    let inspection = inspect(&source);
    let (q, reflected) = observed(|| table_q::quote(&source, &inspection));
    assert_eq!(reflected.requested, 0);
    assert_eq!(reflected.count, 0);
    let q = q.unwrap();
    let original = exact_source_quote_runtime(q.total as u64);
    let mut control = OriginalCaptureControl::fixture(original.clone());
    let (payment, requests) = observed(|| {
        control.reserve_official(OfficialInput::TableMetadata {
            source: &source,
            inspection: &inspection,
        })
    });
    let payment = payment.unwrap();
    assert_eq!(requests.requested, 0);
    assert_eq!(original.progress().working_bytes, q.total as u64);
    let alive: prisena_ocf::complete::CompleteCheck<crate::source_control::SourceControlFailure> =
        Arc::new(|| Ok(()));
    let (table, requests) = observed(|| {
        let table = serde_json::from_slice::<TableMetadata>(&source).unwrap();
        crate::schema_cache::table(&table, &mut control, &alive).unwrap();
        table
    });
    eprintln!(
        "I1 TableMetadata actual source q={} requests={} calls={} schemas={} snapshots={}",
        q.total,
        requests.requested,
        requests.count,
        inspection.array("schemas").len(),
        inspection.array("snapshots").len()
    );
    assert!(
        requests.requested <= q.total,
        "actual complete official constructor/cache request sum exceeds its source terms"
    );
    assert!(
        iceberg::spec::checked_records::retained_storage::table_metadata(&table).unwrap()
            <= q.total
    );
    drop(table);
    drop(payment);
    assert_eq!(original.progress().working_bytes, 0);
    let short = exact_source_quote_runtime(q.total as u64 - 1);
    let mut control = OriginalCaptureControl::fixture(short.clone());
    let (refused, requests) = observed(|| {
        control.reserve_official(OfficialInput::TableMetadata {
            source: &source,
            inspection: &inspection,
        })
    });
    assert!(refused.is_err());
    assert_eq!(requests.requested, 0);
    assert_eq!(requests.count, 0);
    assert_eq!(short.progress().working_bytes, 0);
    assert_eq!(short.progress().outstanding_reservations, 0);
    // No original TableMetadata or cache constructor is called after refusal.
}
#[test]
fn selected_wide_snapshot_metadata_has_actual_positive_prior_q_and_zero_alloc_one_less() {
    actual(&declaration());
}
#[test]
fn metadata_schema_maximum_flat_primitive_and_identifier_owners_are_paid() {
    let mut v = declaration();
    v["schemas"][0]["fields"]=serde_json::Value::Array((1..=16).map(|id|serde_json::json!({"id":id,"name":format!("column_{id}"),"required":true,"type":(["long","boolean","int","float","double","string","binary"][(id as usize-1)%7]),"doc":"original field documentation"})).collect());
    v["last-column-id"] = 16.into();
    actual(&v);
}
#[test]
fn metadata_history_schema_maps_and_both_real_default_insertions_have_positive_q() {
    let mut v = declaration();
    let schema = v["schemas"][0].clone();
    v["schemas"] = serde_json::Value::Array(
        (0..16)
            .map(|id| {
                let mut v = schema.clone();
                v["schema-id"] = id.into();
                v
            })
            .collect(),
    );
    v["partition-specs"] = serde_json::json!([]);
    v["sort-orders"] = serde_json::json!([]);
    v.as_object_mut().unwrap().remove("refs");
    let selected = v["snapshots"][0].clone();
    let mut snapshots = vec![selected.clone()];
    for id in 0..16 {
        let mut snapshot = selected.clone();
        snapshot["snapshot-id"] = (100 + id).into();
        snapshot["schema-id"] = id.into();
        snapshots.push(snapshot);
    }
    v["snapshots"] = snapshots.into();
    actual(&v);
    v["refs"] = serde_json::json!({});
    actual(&v);
}
#[test]
fn unsupported_metadata_semantics_refuse_before_any_official_error_or_allocation() {
    for (key, replacement, earlier) in [
        ("table-uuid", serde_json::json!("invalid uuid"), None),
        (
            "last-sequence-number",
            serde_json::json!(0),
            Some("snapshot sequence exceeds last-sequence-number"),
        ),
        (
            "last-updated-ms",
            serde_json::json!(i64::MIN),
            Some("metadata counters must be nonnegative integers"),
        ),
        ("statistics", serde_json::Value::Null, None),
        (
            "default-sort-order-id",
            serde_json::json!(1),
            Some("default spec/order ID is absent from its declarations"),
        ),
    ] {
        let mut v = declaration();
        v[key] = replacement;
        let source = serde_json::to_vec(&v).unwrap();
        let admitted = prisena_iceberg::inspect(&source, || Ok::<(), ()>(()));
        if let Some(expected) = earlier {
            assert!(
                matches!(&admitted, Err(prisena_iceberg::IcebergError::Invalid(reason)) if *reason == expected),
                "{key}: {admitted:?}"
            );
            // This is the actual earlier refusal; no unrelated inspection or
            // official constructor is supplied to force a later quote call.
            continue;
        }
        let inspection = admitted.unwrap();
        let (result, requests) = observed(|| table_q::quote(&source, &inspection));
        assert!(result.is_err(), "{key}");
        assert_eq!(requests.requested, 0);
        assert_eq!(requests.count, 0);
    }
}

fn v1_declaration() -> serde_json::Value {
    serde_json::json!({
        "format-version":1,
        "location":"file:///original-v1-root",
        "last-updated-ms":1735689600000i64,
        "last-column-id":2,
        "schema":{"type":"struct","fields":[
            {"id":1,"name":"id","required":false,"type":"long"},
            {"id":2,"name":"region","required":false,"type":"string"}
        ]},
        "current-snapshot-id":9007199254740993i64,
        "snapshots":[{"snapshot-id":9007199254740993i64,
            "timestamp-ms":1735689600000i64,"manifest-list":"metadata/list.avro"}],
        "snapshot-log":[{"timestamp-ms":1735689600000i64,"snapshot-id":9007199254740993i64}],
        "metadata-log":[]
    })
}
fn actual_v1_table(v: &serde_json::Value) {
    actual_v1_source(serde_json::to_vec(v).unwrap());
}
fn actual_v1_source(source: Vec<u8>) {
    let inspection = inspect(&source);
    let (q, requests) = observed(|| table_q::quote_v1(&source, &inspection));
    assert_eq!((requests.requested, requests.count), (0, 0));
    let q = q.unwrap();
    let original = exact_source_quote_runtime(q.total as u64);
    let mut control = OriginalCaptureControl::fixture(original.clone());
    // The actual original production dispatcher uses this same pure V1 guard;
    // the independent permanent process invoice is never borrowed for it.
    let (prior, requests) = observed(|| {
        control.reserve_official(OfficialInput::TableMetadata {
            source: &source,
            inspection: &inspection,
        })
    });
    let prior = prior.unwrap();
    assert_eq!((requests.requested, requests.count), (0, 0));
    let alive: prisena_ocf::complete::CompleteCheck<crate::source_control::SourceControlFailure> =
        Arc::new(|| Ok(()));
    let (table, requests) = observed(|| {
        let table = serde_json::from_slice::<TableMetadata>(&source).unwrap();
        crate::schema_cache::table(&table, &mut control, &alive).unwrap();
        table
    });
    assert!(
        requests.requested <= q.total,
        "V1 source constructor/cache family: {q:?}, requested {}",
        requests.requested
    );
    assert!(
        iceberg::spec::checked_records::retained_storage::table_metadata(&table).unwrap()
            <= q.total
    );
    if inspection.metadata().get("table-uuid").is_none() {
        assert!(table.uuid().is_nil());
        assert!(
            inspection.metadata().get("table-uuid").is_none(),
            "official nil UUID is not source evidence"
        );
    }
    if let Some(schema) = inspection.metadata().get("schema")
        && schema.get("schema-id").is_none()
        && inspection.metadata().get("schemas").is_none()
    {
        assert_eq!(table.current_schema_id(), 0);
        assert!(
            schema.get("schema-id").is_none(),
            "official schema0 is not a declaration"
        );
    }
    if let Some(snapshot) = inspection.array("snapshots").first() {
        let official = table
            .snapshot_by_id(snapshot["snapshot-id"].as_i64().unwrap())
            .unwrap();
        if snapshot.get("summary").is_none() {
            assert!(snapshot.get("summary").is_none());
            assert_eq!(official.sequence_number(), 0);
            assert_eq!(
                official.summary().operation,
                iceberg::spec::Operation::Append
            );
        }
    }
    drop(table);
    drop(prior);
    assert_eq!(original.progress().working_bytes, 0);
    let short = exact_source_quote_runtime(q.total as u64 - 1);
    let mut control = OriginalCaptureControl::fixture(short.clone());
    let (failure, requests) = observed(|| {
        control.reserve_official(OfficialInput::TableMetadata {
            source: &source,
            inspection: &inspection,
        })
    });
    assert!(failure.is_err());
    assert_eq!((requests.requested, requests.count), (0, 0));
    assert_eq!(short.progress().working_bytes, 0);
    assert_eq!(short.progress().outstanding_reservations, 0);
}
#[test]
fn v1_original_singular_defaults_and_wide_snapshot_have_prior_table_invoice_without_synthetic_declarations()
 {
    actual_v1_table(&v1_declaration());
    for declaration in [None, Some(serde_json::Value::Null), Some((-1).into())] {
        let mut v = v1_declaration();
        v.as_object_mut().unwrap().remove("current-snapshot-id");
        if let Some(declaration) = declaration {
            v["current-snapshot-id"] = declaration;
        }
        actual_v1_table(&v);
    }
}
#[test]
fn v1_modern_schema_vector_clone_and_unused_singular_dto_are_both_priced() {
    let mut v = v1_declaration();
    v["schema"]["schema-id"] = 0.into();
    v["schemas"] = serde_json::json!([v["schema"].clone(), {
        "schema-id":1,"type":"struct","fields":[{"id":1,"name":"historical_id","required":false,"type":"long"}]
    }]);
    v["current-schema-id"] = 0.into();
    v["partition-specs"] = serde_json::json!([{"spec-id":0,"fields":[]}]);
    v["partition-spec"] = serde_json::json!([]);
    v["default-spec-id"] = 0.into();
    v["last-partition-id"] = 0.into();
    v["sort-orders"] = serde_json::json!([{"order-id":0,"fields":[]}]);
    v["default-sort-order-id"] = 0.into();
    v["table-uuid"] = "00000000-0000-0000-0000-000000000000".into();
    actual_v1_table(&v);
}
#[test]
fn v1_legacy_manifest_arrays_and_unqualified_families_refuse_before_official_or_reference_io() {
    for mutation in [0, 1, 2] {
        let mut v = v1_declaration();
        match mutation {
            0 => {
                v["snapshots"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("manifest-list");
                v["snapshots"][0]["manifests"] =
                    serde_json::json!(["metadata/direct-manifest.avro"]);
            }
            1 => {
                v["partition-spec"] = serde_json::json!([{"source-id":1,"field-id":1000,"name":"id","transform":"identity"}]);
                v["last-partition-id"] = 1000.into();
            }
            _ => {
                v["schema"]["fields"][0]["type"] = "uuid".into();
            }
        }
        let source = serde_json::to_vec(&v).unwrap();
        let admitted = inspect(&source);
        let (result, requests) = observed(|| table_q::quote_v1(&source, &admitted));
        assert!(matches!(result, Err(table_q::Error::Profile)));
        assert_eq!((requests.requested, requests.count), (0, 0));
    }
}

// Preserve actual input key order, independent of serde_json Map features.
// Caller-owned raw fixture construction precedes source quote observation.
fn snapshots_first_version_last(value: &serde_json::Value) -> Vec<u8> {
    let mut source = br#"{"snapshots":"#.to_vec();
    source.extend(serde_json::to_vec(&value["snapshots"]).unwrap());
    for (key, value) in value.as_object().unwrap() {
        if matches!(key.as_str(), "snapshots" | "format-version") {
            continue;
        }
        source.push(b',');
        source.extend(serde_json::to_vec(key).unwrap());
        source.push(b':');
        source.extend(serde_json::to_vec(value).unwrap());
    }
    source.extend(b",\"format-version\":");
    source.extend(serde_json::to_vec(&value["format-version"]).unwrap());
    source.push(b'}');
    assert!(source.starts_with(br#"{"snapshots":"#));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&source).unwrap(),
        *value
    );
    source
}
#[test]
fn v1_late_version_preserves_key_order_and_pays_both_real_failed_snapshot_prefixes() {
    for summary in [false, true] {
        let mut v = v1_declaration();
        if summary {
            v["snapshots"][0]["summary"] =
                serde_json::json!({"operation":"append","added-records":"2"});
        }
        let selected = v["snapshots"][0].clone();
        for id in 1..4 {
            let mut history = selected.clone();
            history["snapshot-id"] = (9007199254740993i64 - id).into();
            v["snapshots"].as_array_mut().unwrap().push(history);
        }
        let source = snapshots_first_version_last(&v);
        let inspection = inspect(&source);
        let (quote, requests) = observed(|| table_q::quote(&source, &inspection));
        assert_eq!((requests.requested, requests.count), (0, 0));
        let quote = quote.unwrap();
        assert!(
            quote.failed_snapshot_dtos > 0
                && quote.failed_snapshot_payloads > 0
                && quote.failed_version_errors > 0
        );
        // Genuine untagged TableMetadata deserialization, original account q
        // before it, and q-1 zero-allocation refusal. No reordered DTO bypass.
        actual_v1_source(source);
    }
}
#[test]
fn v2_late_version_pays_real_failed_v3_snapshot_prefix_and_keeps_v3_payloads_in_json_mode() {
    let v = declaration();
    let source = snapshots_first_version_last(&v);
    let inspection = inspect(&source);
    let (quote, requests) = observed(|| table_q::quote(&source, &inspection));
    assert_eq!((requests.requested, requests.count), (0, 0));
    let quote = quote.unwrap();
    assert!(
        quote.failed_snapshot_dtos > 0
            && quote.failed_snapshot_payloads > 0
            && quote.failed_version_errors > 0
    );
    actual_v2_source(source);
    for key in ["next-row-id", "encryption-keys"] {
        let mut extended = v.clone();
        extended[key] = if key == "next-row-id" {
            0.into()
        } else {
            serde_json::json!([])
        };
        let source = snapshots_first_version_last(&extended);
        let inspection = inspect(&source);
        let (quote, requests) = observed(|| table_q::quote(&source, &inspection));
        assert!(matches!(quote, Err(table_q::Error::Profile)));
        assert_eq!((requests.requested, requests.count), (0, 0));
        assert_eq!(
            inspection.metadata().get(key),
            extended.get(key),
            "JSON declaration remains original"
        );
    }
}

#[test]
fn actual_v1_v2_identity_specs_pay_fields_default_clone_partition_type_and_warmed_maps_before_construction()
 {
    for mut v in [declaration(), v1_declaration()] {
        v["partition-specs"] = serde_json::json!([{"spec-id":0,"fields":[{"source-id":2,"field-id":1000,"name":"part_region","transform":"identity"}]}]);
        v["default-spec-id"] = 0.into();
        v["last-partition-id"] = 1000.into();
        actual(&v);
    }
}

#[test]
fn identity_declarations_reject_foreign_source_transform_duplicate_ids_and_source_type_evolution_without_allocating()
 {
    let mut valid = declaration();
    valid["partition-specs"] = serde_json::json!([{"spec-id":0,"fields":[{"source-id":2,"field-id":1000,"name":"part_region","transform":"identity"}]}]);
    valid["last-partition-id"] = 1000.into();
    for case in 0..5 {
        let mut v = valid.clone();
        match case {
            0 => v["partition-specs"][0]["fields"][0]["source-id"] = 99.into(),
            1 => v["partition-specs"][0]["fields"][0]["transform"] = "truncate[3]".into(),
            2 => {
                let mut p = v["partition-specs"][0]["fields"][0].clone();
                p["field-id"] = 1001.into();
                v["last-partition-id"] = 1001.into();
                v["partition-specs"][0]["fields"]
                    .as_array_mut()
                    .unwrap()
                    .push(p)
            }
            3 => v["partition-specs"][0]["fields"][0]["name"] = "id".into(),
            _ => {
                let mut old = v["schemas"][0].clone();
                old["schema-id"] = 1.into();
                old["fields"][1]["type"] = "long".into();
                v["schemas"].as_array_mut().unwrap().push(old)
            }
        }
        let source = serde_json::to_vec(&v).unwrap();
        let inspection = inspect(&source);
        let (answer, sample) = observed(|| table_q::quote(&source, &inspection));
        assert!(answer.is_err(), "case{case}");
        assert_eq!((sample.count, sample.requested), (0, 0));
    }
}
