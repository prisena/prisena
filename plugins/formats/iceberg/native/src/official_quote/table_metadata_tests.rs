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
    let source = serde_json::to_vec(v).unwrap();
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
        v["schemas"].as_array().unwrap().len(),
        v["snapshots"].as_array().map_or(0, Vec::len)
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
