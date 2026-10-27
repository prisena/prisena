//! Pure constructor quote and original-P debit tests under the one importer
//! observer. Real Table/provider construction needs the actual runtime/Task
//! path and remains a separate gate; these tests do not simulate that authority.
use super::*;
use crate::row_runtime::bootstrap::{Required, quote_borrowed};
use iceberg::spec::TableMetadata;
use prisena_plugin_sdk::query_funding::QueryPlanningOwner;

fn metadata() -> TableMetadata {
    metadata_with_default_cache(true)
}
fn metadata_with_default_cache(warm_default: bool) -> TableMetadata {
    let value: TableMetadata = serde_json::from_str(
        r#"{
      "format-version":2,"table-uuid":"12345678-1234-1234-1234-123456789abc",
      "location":"file:///bootstrap/table","last-sequence-number":2,"last-updated-ms":1,
      "last-column-id":5,"current-schema-id":0,
      "schemas":[{"type":"struct","schema-id":0,"identifier-field-ids":[],"fields":[
        {"id":1,"name":"flag","required":false,"type":"boolean"},
        {"id":2,"name":"id","required":true,"type":"int"},
        {"id":3,"name":"ordinal","required":true,"type":"long"},
        {"id":4,"name":"value","required":false,"type":"double"},
        {"id":5,"name":"region","required":false,"type":"string","doc":"real source doc"}]}],
      "partition-specs":[{"spec-id":0,"fields":[]}],"default-spec-id":0,
      "last-partition-id":999,"properties":{},"current-snapshot-id":1,
      "snapshots":[{"snapshot-id":1,"sequence-number":2,"timestamp-ms":1,
        "manifest-list":"metadata/list.avro","schema-id":0,"summary":{"operation":"append"}}],
      "snapshot-log":[],"metadata-log":[],"sort-orders":[{"order-id":0,"fields":[]}],
      "default-sort-order-id":0
    }"#,
    )
    .unwrap();
    let root = value.current_schema().as_struct();
    for field in root.fields() {
        assert!(root.field_by_id(field.id).is_some());
        assert!(root.field_by_name(&field.name).is_some());
    }
    if warm_default {
        // Production schema_cache::table warms THIS independently stored
        // StructType too, even for a true-empty partition spec. Warming only
        // the current Schema does not initialize either of these OnceLocks.
        let default = value.default_partition_type();
        let _ = default.field_by_id(i32::MIN);
        let _ = default.field_by_name("");
    }
    value
}
#[test]
fn bootstrap_quote_reads_actual_five_scalar_metadata_without_allocating() {
    let table = metadata();
    let (quote, sample) = observed(|| quote_borrowed(&table, 1));
    let quote = quote.unwrap();
    assert_eq!(sample.count, 0);
    assert_eq!(sample.requested, 0);
    assert!(quote.metadata() > std::mem::size_of::<TableMetadata>());
    assert!(quote.expected_schema() > 5 * std::mem::size_of::<arrow_schema::Field>());
    assert!(quote.table() > 0 && quote.controls() > 0);
    assert_eq!(
        quote.total(),
        quote.metadata() + quote.table() + quote.expected_schema() + quote.controls()
    );
    let retained =
        iceberg::spec::checked_records::retained_storage::table_metadata(&table).unwrap();
    let cloned =
        iceberg::spec::checked_records::retained_storage::table_metadata_clone(&table).unwrap();
    assert!(
        cloned >= retained,
        "fresh clone control groups cannot use retained8 as a hidden discount"
    );
}
#[test]
fn bootstrap_exact_original_p_debit_and_one_less_are_allocation_free() {
    let table = metadata();
    let q = quote_borrowed(&table, 1).unwrap();
    let task = datafusion::execution::TaskContext::default();
    let controls = QueryPlanningOwner::control_bytes().unwrap();
    let short = QueryPlanningOwner::admit(&task, controls + q.total() - 1).unwrap();
    let (refused, sample) = observed(|| q.reserve(&short));
    assert!(refused.is_err());
    assert_eq!((sample.count, sample.requested), (0, 0));
    let exact = QueryPlanningOwner::admit(&task, controls + q.total()).unwrap();
    let (lease, sample) = observed(|| q.reserve(&exact));
    let lease = lease.unwrap();
    assert_eq!((sample.count, sample.requested), (0, 0));
    assert!(exact.reserve(1).is_err());
    drop(lease);
    assert!(q.reserve(&exact).is_ok());
}
#[test]
fn bootstrap_unknown_snapshot_refuses_before_official_or_error_construction() {
    let table = metadata();
    let (refused, sample) = observed(|| quote_borrowed(&table, i64::MAX));
    assert_eq!(refused, Err(Required::Snapshot));
    assert_eq!((sample.count, sample.requested), (0, 0));
}

#[test]
fn bootstrap_cold_default_partition_cache_is_refused_and_same_object_prewarming_restores_the_quote()
{
    use iceberg::spec::checked_records::retained_storage::{self, Refusal};
    let table = metadata_with_default_cache(false);
    let (refused, sample) = observed(|| {
        assert_eq!(
            retained_storage::table_metadata_clone(&table),
            Err(Refusal::CacheNotWarm)
        );
        quote_borrowed(&table, 1)
    });
    assert_eq!(refused, Err(Required::CapturedHistory));
    assert_eq!((sample.count, sample.requested), (0, 0));
    // The exact same object is warmed outside quote/observation, matching the
    // original-account production constructor sequence. No gate is removed.
    let default = table.default_partition_type();
    let _ = default.field_by_id(i32::MIN);
    let _ = default.field_by_name("");
    let (paid_shape, sample) = observed(|| quote_borrowed(&table, 1));
    assert!(paid_shape.is_ok());
    assert_eq!((sample.count, sample.requested), (0, 0));
}

#[test]
fn canonical_no_current_constructor_quote_preserves_prior_p_and_refuses_active_snapshot() {
    use crate::row_runtime::bootstrap::quote_declared_empty_borrowed;
    let active = metadata();
    let (refused, sample) = observed(|| quote_declared_empty_borrowed(&active));
    assert_eq!(refused, Err(Required::Snapshot));
    assert_eq!((sample.count, sample.requested), (0, 0));
    for value in [serde_json::Value::Null, serde_json::json!(-1)] {
        let mut source = serde_json::to_value(metadata()).unwrap();
        source["current-snapshot-id"] = value;
        source["refs"] = serde_json::json!({});
        source["snapshot-log"] = serde_json::json!([]);
        let source: TableMetadata = serde_json::from_value(source).unwrap();
        assert!(source.current_snapshot().is_none());
        let fields = source.current_schema().as_struct();
        for field in fields.fields() {
            let _ = fields.field_by_id(field.id);
            let _ = fields.field_by_name(&field.name);
        }
        let default = source.default_partition_type();
        let _ = default.field_by_id(i32::MIN);
        let _ = default.field_by_name("");
        let (q, sample) = observed(|| quote_declared_empty_borrowed(&source));
        let q = q.unwrap();
        assert_eq!((sample.count, sample.requested), (0, 0));
        let task = datafusion::execution::TaskContext::default();
        let controls = QueryPlanningOwner::control_bytes().unwrap();
        let p = QueryPlanningOwner::admit(&task, controls + q.total() - 1).unwrap();
        let (denied, sample) = observed(|| q.reserve(&p));
        assert!(denied.is_err());
        assert_eq!((sample.count, sample.requested), (0, 0));
        let p = QueryPlanningOwner::admit(&task, controls + q.total()).unwrap();
        let (paid, sample) = observed(|| q.reserve(&p));
        let paid = paid.unwrap();
        assert_eq!((sample.count, sample.requested), (0, 0));
        assert!(p.reserve(1).is_err());
        drop(paid);
        assert!(q.reserve(&p).is_ok());
    }
}
