use crate::budget::{DeltaLimit, Meter, limit};
use crate::{DeltaError, DeltaInput};
use prisena_json::{JsonError, JsonLimits};
use serde_json::{Map, Value};

// These private first keys can replace ordinary object structure under serde
// RawValue or arbitrary-precision Number. Refuse decoded spellings in every
// Delta JSON scope/feature mode before constructing a Value. String values
// remain unrestricted. The neutral parser meters each list/key comparison.
const REJECTED_JSON_KEYS: [&str; 2] = [
    "$serde_json::private::RawValue",
    "$serde_json::private::Number",
];

pub(crate) fn parse<I: DeltaInput>(
    bytes: &[u8],
    scope: &'static str,
    input: &mut I,
    meter: &mut Meter<'_>,
) -> Result<Value, DeltaError<I::Error>> {
    let b = meter.budget;
    let limits = JsonLimits {
        max_input_bytes: bytes.len(),
        max_depth: b.max_json_depth,
        max_nodes: b.max_json_nodes.saturating_sub(meter.nodes),
        max_string_bytes: b.max_action_bytes,
        max_total_string_bytes: b.max_total_string_bytes.saturating_sub(meter.strings),
        max_container_items: b.max_json_nodes.min(bytes.len()),
        max_total_container_items: b.max_json_nodes.saturating_sub(meter.nodes),
        max_number_bytes: 128,
        max_work_steps: b.max_json_work.saturating_sub(meter.work),
    };
    // Before lexical scratch, admit 256 bytes per source byte. Each key/item
    // requires source grammar bytes; this covers its bounded decoded key and
    // geometric index slots, including nested one-key/empty-key objects.
    // The later Value construction has a separate node allowance below.
    let lexical = (bytes.len() as u64)
        .checked_mul(256)
        .ok_or(DeltaError::Allocation)?;
    let lexical_permit = meter.working(lexical)?;
    let stats =
        prisena_json::preflight_with_rejected_keys(bytes, &limits, &REJECTED_JSON_KEYS, || {
            input.checkpoint()
        })
        .map_err(|error| match error {
            JsonError::Interrupted(error) => DeltaError::Input(error),
            error => DeltaError::Json { scope, error },
        })?;
    // Preflight owns no surviving scratch; keep outer physical permits live,
    // but release this lexical scope before the separate Value construction.
    drop(lexical_permit);
    meter.nodes = meter
        .nodes
        .checked_add(stats.nodes)
        .ok_or(DeltaError::Allocation)?;
    meter.strings = meter
        .strings
        .checked_add(stats.string_source_bytes)
        .ok_or(DeltaError::Allocation)?;
    meter.work = meter
        .work
        .checked_add(stats.work_steps)
        .ok_or(DeltaError::Allocation)?;
    limit(DeltaLimit::JsonNodes, meter.nodes, b.max_json_nodes)?;
    limit(
        DeltaLimit::JsonStrings,
        meter.strings,
        b.max_total_string_bytes,
    )?;
    limit(DeltaLimit::JsonWork, meter.work, b.max_json_work)?;
    // serde_json 1.0.151 uses BTreeMap by default and IndexMap when the
    // native DataFusion graph unifies preserve_order. allowance.rs verifies
    // both inline-layout/node bounds and charges 2048 per syntax node plus
    // four source string bytes. Retained DeltaJsonValue trees cannot mutate
    // their hidden map capacity. Adversarial allocator tests run both graphs.
    // Keep the cumulative allowance even after transient Values are dropped.
    let heap = crate::allowance::json_heap_allowance(&stats).ok_or(DeltaError::Allocation)?;
    meter.retain(heap)?;
    input.checkpoint().map_err(DeltaError::Input)?;
    #[cfg(test)]
    key_policy_tests::note_value_constructor();
    let value = serde_json::from_slice(bytes).map_err(|_| {
        invalid(
            scope,
            "a bounded JSON number or value cannot be represented",
        )
    })?;
    input.checkpoint().map_err(DeltaError::Input)?;
    Ok(value)
}
pub(crate) fn invalid<E>(subject: &'static str, reason: &'static str) -> DeltaError<E> {
    DeltaError::Invalid { subject, reason }
}
pub(crate) fn object<E>(
    value: Value,
    subject: &'static str,
) -> Result<Map<String, Value>, DeltaError<E>> {
    match value {
        Value::Object(value) => Ok(value),
        _ => Err(invalid(subject, "expected an object")),
    }
}
pub(crate) fn string<E>(
    map: &mut Map<String, Value>,
    key: &str,
    subject: &'static str,
) -> Result<String, DeltaError<E>> {
    match map.remove(key) {
        Some(Value::String(value)) => Ok(value),
        _ => Err(invalid(subject, "missing or non-string property")),
    }
}
pub(crate) fn optional_string<E>(
    map: &mut Map<String, Value>,
    key: &str,
    subject: &'static str,
) -> Result<Option<String>, DeltaError<E>> {
    match map.remove(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value)),
        _ => Err(invalid(subject, "non-string optional property")),
    }
}
pub(crate) fn unsigned<E>(
    map: &mut Map<String, Value>,
    key: &str,
    subject: &'static str,
) -> Result<u64, DeltaError<E>> {
    map.remove(key)
        .and_then(|v| v.as_u64())
        .ok_or_else(|| invalid(subject, "missing or invalid nonnegative integer"))
}
pub(crate) fn optional_unsigned<E>(
    map: &mut Map<String, Value>,
    key: &str,
    subject: &'static str,
) -> Result<Option<u64>, DeltaError<E>> {
    match map.remove(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| invalid(subject, "invalid optional nonnegative integer")),
    }
}
pub(crate) fn optional_signed<E>(
    map: &mut Map<String, Value>,
    key: &str,
    subject: &'static str,
) -> Result<Option<i64>, DeltaError<E>> {
    match map.remove(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_i64()
            .map(Some)
            .ok_or_else(|| invalid(subject, "invalid optional signed integer")),
    }
}
pub(crate) fn boolean<E>(
    map: &mut Map<String, Value>,
    key: &str,
    subject: &'static str,
) -> Result<bool, DeltaError<E>> {
    map.remove(key)
        .and_then(|v| v.as_bool())
        .ok_or_else(|| invalid(subject, "missing or non-boolean property"))
}
pub(crate) fn strings<E>(
    value: Option<Value>,
    subject: &'static str,
) -> Result<Vec<String>, DeltaError<E>> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(values)) => values
            .into_iter()
            .map(|v| match v {
                Value::String(s) => Ok(s),
                _ => Err(invalid(subject, "expected string array")),
            })
            .collect(),
        _ => Err(invalid(subject, "expected string array")),
    }
}
pub(crate) fn string_map<E>(
    value: Option<Value>,
    subject: &'static str,
) -> Result<std::collections::BTreeMap<String, Option<String>>, DeltaError<E>> {
    match value {
        None | Some(Value::Null) => Ok(Default::default()),
        Some(Value::Object(map)) => map
            .into_iter()
            .map(|(k, v)| match v {
                Value::String(s) => Ok((k, Some(s))),
                Value::Null => Ok((k, None)),
                _ => Err(invalid(subject, "expected string/null map values")),
            })
            .collect(),
        _ => Err(invalid(subject, "expected map")),
    }
}

#[cfg(test)]
mod key_policy_tests {
    use super::*;
    use crate::budget::WorkingLedger;
    use crate::{DeltaListingLimits, DeltaLogEntry, DeltaOpenBudget};
    use std::cell::Cell;
    use std::sync::Arc;

    thread_local! { static VALUE_CONSTRUCTORS: Cell<usize> = const { Cell::new(0) }; }
    pub(super) fn note_value_constructor() {
        VALUE_CONSTRUCTORS.with(|n| n.set(n.get() + 1));
    }
    #[derive(Default)]
    struct Input {
        calls: usize,
        fail_at: Option<usize>,
        marker: Arc<u8>,
    }
    impl DeltaInput for Input {
        type Error = Arc<u8>;
        fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
            Ok(Vec::new())
        }
        fn capture(&mut self, _: &str, _: usize) -> Result<Arc<[u8]>, Self::Error> {
            Err(Arc::clone(&self.marker))
        }
        fn checkpoint(&mut self) -> Result<(), Self::Error> {
            self.calls += 1;
            if self.fail_at == Some(self.calls) {
                Err(Arc::clone(&self.marker))
            } else {
                Ok(())
            }
        }
    }
    fn attempt(
        bytes: &[u8],
        input: &mut Input,
        budget: &DeltaOpenBudget,
    ) -> Result<Value, DeltaError<Arc<u8>>> {
        let ledger = WorkingLedger::new(budget);
        let mut meter = Meter::new(budget, &ledger);
        parse(bytes, "key-policy", input, &mut meter)
    }

    #[test]
    fn private_keys_refuse_before_real_value_constructor_in_every_position_and_spelling() {
        for bytes in [
            br#"{"$serde_json::private::RawValue":"{}"}"#.as_slice(),
            br#"{"\u0024serde_json::private::RawValue":"{}"}"#,
            br#"{"$serde_json::private::Raw\u0056alue":"{}"}"#,
            br#"{"normal":0,"$serde_json::private::RawValue":"{}"}"#,
            br#"{"metadata":{"$serde_json::private::RawValue":"{}"}}"#,
            br#"[{"$serde_json::private::RawValue":"{}"}]"#,
            br#"{"$serde_json::private::Number":"0"}"#,
            br#"{"\u0024serde_json::private::Number":"0"}"#,
        ] {
            VALUE_CONSTRUCTORS.with(|n| n.set(0));
            assert!(matches!(
                attempt(bytes, &mut Input::default(), &DeltaOpenBudget::default()),
                Err(DeltaError::Json {
                    error: JsonError::KeyRejected { .. },
                    ..
                })
            ));
            assert_eq!(VALUE_CONSTRUCTORS.with(Cell::get), 0);
        }
        VALUE_CONSTRUCTORS.with(|n| n.set(0));
        assert!(attempt(br#"{"normal":"$serde_json::private::RawValue","$serde_json::private::RawValue_suffix":0}"#,
            &mut Input::default(), &DeltaOpenBudget::default()).is_ok());
        assert_eq!(
            VALUE_CONSTRUCTORS.with(Cell::get),
            1,
            "positive control reaches the actual constructor boundary"
        );
    }

    #[test]
    fn caller_cancellation_identity_and_prior_work_limit_survive_key_policy() {
        let bytes = br#"{"metadata":{"$serde_json::private::RawValue":"{}"}}"#;
        let mut original = Input::default();
        assert!(matches!(
            attempt(bytes, &mut original, &DeltaOpenBudget::default()),
            Err(DeltaError::Json {
                error: JsonError::KeyRejected { .. },
                ..
            })
        ));
        for fail_at in 1..=original.calls {
            let marker = Arc::new(41);
            let mut input = Input {
                fail_at: Some(fail_at),
                marker: Arc::clone(&marker),
                ..Input::default()
            };
            VALUE_CONSTRUCTORS.with(|n| n.set(0));
            let recovered = attempt(bytes, &mut input, &DeltaOpenBudget::default())
                .unwrap_err()
                .into_input_error()
                .ok()
                .unwrap();
            assert!(Arc::ptr_eq(&recovered, &marker));
            assert_eq!(VALUE_CONSTRUCTORS.with(Cell::get), 0);
        }
        let budget = DeltaOpenBudget {
            max_json_work: 1,
            ..DeltaOpenBudget::default()
        };
        VALUE_CONSTRUCTORS.with(|n| n.set(0));
        assert!(matches!(
            attempt(bytes, &mut Input::default(), &budget),
            Err(DeltaError::Json {
                error: JsonError::Limit {
                    axis: prisena_json::JsonLimit::WorkSteps,
                    ..
                },
                ..
            })
        ));
        assert_eq!(VALUE_CONSTRUCTORS.with(Cell::get), 0);
    }

    #[test]
    fn serde_reference_feature_branch_is_observable_but_does_not_control_admission() {
        let raw = br#"{"$serde_json::private::RawValue":"{}"}"#;
        let actual: Value = serde_json::from_slice(raw).unwrap();
        let raw_value_enabled = actual == serde_json::json!({});
        assert!(
            raw_value_enabled
                || actual
                    .get("$serde_json::private::RawValue")
                    .and_then(Value::as_str)
                    == Some("{}")
        );
        eprintln!("reference serde RawValue branch enabled: {raw_value_enabled}");
        let number_raw = br#"{"$serde_json::private::Number":"0"}"#;
        let actual_number: Value = serde_json::from_slice(number_raw).unwrap();
        let arbitrary_precision_enabled = actual_number == serde_json::json!(0);
        assert!(
            arbitrary_precision_enabled
                || actual_number
                    .get("$serde_json::private::Number")
                    .and_then(Value::as_str)
                    == Some("0")
        );
        eprintln!("reference serde Number branch enabled: {arbitrary_precision_enabled}");
        VALUE_CONSTRUCTORS.with(|n| n.set(0));
        assert!(matches!(
            attempt(raw, &mut Input::default(), &DeltaOpenBudget::default()),
            Err(DeltaError::Json {
                error: JsonError::KeyRejected { .. },
                ..
            })
        ));
        assert_eq!(VALUE_CONSTRUCTORS.with(Cell::get), 0);
    }
}
