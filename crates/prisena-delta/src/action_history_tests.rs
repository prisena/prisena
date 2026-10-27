//! Source-only P7-A regressions. These tests exercise the real bounded leaf
//! entry points; they neither read CDC payloads nor qualify CDF row execution.

use crate::allowance::allocation_tests::count_allocations;
use crate::budget::{Meter, WorkingLedger};
use crate::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::mem::size_of;
use std::sync::Arc;

#[derive(Clone, Default)]
struct Memory {
    files: BTreeMap<String, Arc<[u8]>>,
    checks: usize,
    stop_at: Option<usize>,
    shorten: bool,
}
impl Memory {
    fn raw_commit(&mut self, version: u64, bytes: Vec<u8>) {
        self.files
            .insert(format!("{version:020}.json"), Arc::from(bytes));
    }
    fn commit(&mut self, version: u64, actions: &[Value]) {
        self.raw_commit(version, encode(actions));
    }
}
impl DeltaInput for Memory {
    type Error = &'static str;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        Ok(self
            .files
            .iter()
            .map(|(name, bytes)| DeltaLogEntry {
                name: name.clone(),
                kind: DeltaLogEntryKind::File,
                bytes: bytes.len() as u64,
            })
            .collect())
    }
    fn capture(&mut self, relative: &str, max: usize) -> Result<Arc<[u8]>, Self::Error> {
        let bytes = self
            .files
            .get(relative.strip_prefix("_delta_log/").ok_or("scope")?)
            .ok_or("missing original member")?;
        if bytes.len() > max {
            return Err("original input byte limit");
        }
        if self.shorten {
            return Ok(Arc::from(&bytes[..bytes.len() - 1]));
        }
        Ok(Arc::clone(bytes))
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        self.checks += 1;
        if self.stop_at == Some(self.checks) {
            Err("original action-history stop")
        } else {
            Ok(())
        }
    }
}
fn encode(actions: &[Value]) -> Vec<u8> {
    (actions
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n")
        .into_bytes()
}
fn protocol() -> Value {
    json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}})
}
fn metadata(configuration: Value) -> Value {
    json!({"metaData":{"id":"action-history-table","format":{"provider":"parquet","options":{}},
        "schemaString":"{\"type\":\"struct\",\"fields\":[{\"name\":\"id\",\"type\":\"long\",\"nullable\":true,\"metadata\":{}}]}",
        "partitionColumns":[],"configuration":configuration}})
}
fn add(path: &str, size: u64) -> Value {
    json!({"add":{"path":path,"size":size,"modificationTime":7,"dataChange":true,"partitionValues":{}}})
}
fn cdc(path: &str, size: u64, partitions: Value) -> Value {
    json!({"cdc":{"path":path,"size":size,"partitionValues":partitions,"dataChange":false}})
}
fn demo() -> Memory {
    let mut memory = Memory::default();
    memory.commit(0, &[protocol(), metadata(json!({})), add("old.parquet", 3)]);
    memory
}
fn inspect_default(memory: &mut Memory) -> DeltaInspection {
    inspect(memory, &DeltaOpenBudget::default()).unwrap()
}

#[test]
fn action_ordinals_index_original_lines_and_untrimmed_raw_byte_spans() {
    let actions = [
        protocol(),
        metadata(json!({})),
        add("active.parquet", 3),
        json!({"remove":{"path":"already-removed.parquet","dataChange":true}}),
        json!({"commitInfo":{"operation":"写入"}}),
        json!({"txn":{"appId":"writer","version":-4}}),
        json!({"domainMetadata":{"domain":"inspection","configuration":"original","removed":false}}),
        cdc("changes/one.parquet", 9, json!({})),
    ];
    let mut raw = b"\n \t\r\n".to_vec();
    let mut expected = Vec::new();
    let mut line = 3usize;
    for (ordinal, action) in actions.iter().enumerate() {
        let text = format!(" \t{action} \r");
        expected.push((line, raw.len(), text.len()));
        raw.extend_from_slice(text.as_bytes());
        // Last action intentionally has no LF terminator.
        if ordinal + 1 != actions.len() {
            raw.extend_from_slice(b"\n\n");
            line += 2;
        }
    }
    let mut memory = Memory::default();
    memory.raw_commit(0, raw);
    let original = Arc::clone(&memory.files["00000000000000000000.json"]);
    let inspection = inspect_default(&mut memory);
    let commit = &inspection.history[0];
    assert_eq!(commit.actions.len(), actions.len());
    assert_eq!(inspection.action_count, actions.len());
    assert_eq!(inspection.captured_logs[0].action_count, actions.len());
    assert!(Arc::ptr_eq(&original, &inspection.captured_logs[0].bytes));
    let kinds = [
        "protocol",
        "metaData",
        "add",
        "remove",
        "commitInfo",
        "txn",
        "domainMetadata",
        "cdc",
    ];
    for (ordinal, occurrence) in commit.actions.iter().enumerate() {
        let (line, offset, len) = expected[ordinal];
        assert_eq!(
            (occurrence.line, occurrence.offset, occurrence.len),
            (line, offset, len)
        );
        assert_eq!(occurrence.kind.as_str(), kinds[ordinal]);
        if [DeltaActionKind::Add, DeltaActionKind::Remove].contains(&occurrence.kind) {
            assert_eq!(occurrence.data_change, Some(true));
            assert_eq!(occurrence.deletion_vector, Some(false));
        } else {
            assert_eq!(occurrence.data_change, None);
            assert_eq!(occurrence.deletion_vector, None);
        }
        let bytes = &inspection.captured_logs[0].bytes[offset..offset + len];
        assert_eq!(bytes.first(), Some(&b' '));
        assert_eq!(bytes.last(), Some(&b'\r'));
        assert_eq!(
            serde_json::from_slice::<Value>(bytes).unwrap(),
            actions[ordinal]
        );
    }
}

#[test]
fn later_replacements_and_removals_preserve_every_original_action_occurrence() {
    let mut memory = demo();
    memory.commit(
        1,
        &[json!({"remove":{"path":"old.parquet","dataChange":true}})],
    );
    memory.commit(2, &[add("old.parquet", 99)]);
    memory.commit(3, &[add("old.parquet", 123)]);
    let inspection = inspect_default(&mut memory);
    assert_eq!(inspection.active_files.len(), 1);
    assert_eq!(inspection.active_files[0].size, 123);
    assert_eq!(inspection.active_files[0].added_version, Some(3));
    assert!(inspection.tombstones.is_empty());
    assert_eq!(
        inspection
            .history
            .iter()
            .map(|v| v.actions.len())
            .collect::<Vec<_>>(),
        [3, 1, 1, 1]
    );
    assert_eq!(
        inspection.history[1].actions[0].kind,
        DeltaActionKind::Remove
    );
    for version in [0, 2, 3] {
        let commit = &inspection.history[version];
        let occurrence = commit.actions.last().unwrap();
        assert_eq!(occurrence.kind, DeltaActionKind::Add);
        let raw = &inspection.captured_logs[version].bytes;
        let action: Value =
            serde_json::from_slice(&raw[occurrence.offset..occurrence.offset + occurrence.len])
                .unwrap();
        assert_eq!(
            action["add"]["size"].as_u64(),
            Some([3, 99, 123][if version == 0 { 0 } else { version - 1 }])
        );
    }
}

#[test]
fn historical_file_flags_survive_dv_removal_and_later_current_no_dv_replacements() {
    let dv = json!({"storageType":"i","pathOrInlineDv":"AAAAA","sizeInBytes":4,"cardinality":1});
    let mut original = add("same.parquet", 3);
    original["add"]["dataChange"] = json!(false);
    original["add"]["deletionVector"] = dv.clone();
    let mut memory = Memory::default();
    memory.commit(0, &[protocol(), metadata(json!({})), original]);
    memory.commit(
        1,
        &[
            json!({"remove":{"path":"same.parquet","deletionVector":dv,"dataChange":false}}),
            add("same.parquet", 7),
        ],
    );
    let mut replacement = add("same.parquet", 99);
    replacement["add"]["dataChange"] = json!(false);
    memory.commit(2, &[replacement]);
    let inspection = inspect_default(&mut memory);
    assert_eq!(inspection.active_files.len(), 1);
    assert_eq!(inspection.active_files[0].size, 99);
    assert!(inspection.active_files[0].deletion_vector.is_none());
    assert_eq!(inspection.active_files[0].added_version, Some(2));
    assert_eq!(inspection.tombstones.len(), 1);
    let original = &inspection.history[0].actions[2];
    assert_eq!(original.kind, DeltaActionKind::Add);
    assert_eq!(original.data_change, Some(false));
    assert_eq!(original.deletion_vector, Some(true));
    let removed = &inspection.history[1].actions[0];
    assert_eq!(removed.kind, DeltaActionKind::Remove);
    assert_eq!(removed.data_change, Some(false));
    assert_eq!(removed.deletion_vector, Some(true));
    let first_no_dv = &inspection.history[1].actions[1];
    assert_eq!(first_no_dv.data_change, Some(true));
    assert_eq!(first_no_dv.deletion_vector, Some(false));
    let current = &inspection.history[2].actions[0];
    assert_eq!(current.data_change, Some(false));
    assert_eq!(current.deletion_vector, Some(false));
    assert!(
        inspection
            .rows_unadmitted
            .contains(&DeltaRowUnadmitted::DeletionVectors)
    );
}

#[test]
fn repeated_cdc_paths_keep_each_original_declaration_size_partitions_and_provenance() {
    let mut memory = demo();
    let first = cdc(
        "changes/first%20file.parquet",
        4,
        json!({"region":"西", "nullable":null}),
    );
    let second = cdc("changes/first%20file.parquet", 77, json!({"region":"east"}));
    memory.raw_commit(1, format!("\n{first}\n \t\r\n{second}\n").into_bytes());
    let inspection = inspect_default(&mut memory);
    let commit = &inspection.history[1];
    assert_eq!(commit.counts.cdc, 2);
    assert_eq!(commit.actions.len(), 2);
    assert_eq!(commit.change_data.len(), 2);
    assert_eq!(commit.change_data[0].size, 4);
    assert_eq!(commit.change_data[1].size, 77);
    assert_eq!(
        commit.change_data[0].raw_path,
        "changes/first%20file.parquet"
    );
    assert_eq!(
        commit.change_data[0].relative_path,
        "changes/first file.parquet"
    );
    assert_eq!(
        commit.change_data[0]
            .partition_values
            .get("region")
            .unwrap()
            .as_deref(),
        Some("西")
    );
    assert_eq!(
        commit.change_data[0].partition_values.get("nullable"),
        Some(&None)
    );
    assert_eq!(
        commit.change_data[1]
            .partition_values
            .get("region")
            .unwrap()
            .as_deref(),
        Some("east")
    );
    for (declaration, line) in commit.change_data.iter().zip([2, 4]) {
        assert_eq!(
            declaration.origin,
            DeltaActionOrigin::Json { version: 1, line }
        );
    }
    assert_eq!(
        inspection
            .referenced_files
            .iter()
            .filter(|r| r.kind == DeltaReferenceKind::ChangeData)
            .count(),
        1
    );
    assert_eq!(inspection.active_files.len(), 1);
    assert_eq!(commit.cdf_enabled, DeltaCdfEnablement::Disabled);
    assert_eq!(commit.cdf_configuration_change, None);
    assert!(
        inspection
            .rows_unadmitted
            .contains(&DeltaRowUnadmitted::ChangeData)
    );
}

#[test]
fn metadata_toggles_keep_effective_commit_state_separate_from_actual_configuration_changes() {
    use DeltaCdfEnablement::{Disabled, Enabled, Unknown, Unrecognized};
    let mut memory = Memory::default();
    memory.commit(0, &[protocol()]);
    memory.commit(1, &[metadata(json!({"delta.enableChangeDataFeed":"TrUe"}))]);
    memory.commit(2, &[json!({"commitInfo":{"operation":"unchanged"}})]);
    memory.commit(
        3,
        &[metadata(json!({"delta.enableChangeDataFeed":"FALSE"}))],
    );
    memory.commit(
        4,
        &[metadata(json!({"delta.enableChangeDataFeed":" future "}))],
    );
    memory.commit(
        5,
        &[metadata(json!({"delta.enableChangeDataFeed":" true "}))],
    );
    memory.commit(6, &[metadata(json!({}))]);
    let inspection = inspect_default(&mut memory);
    assert_eq!(
        inspection
            .history
            .iter()
            .map(|c| c.cdf_enabled)
            .collect::<Vec<_>>(),
        [
            Unknown,
            Enabled,
            Enabled,
            Disabled,
            Unrecognized,
            Unrecognized,
            Disabled
        ]
    );
    assert_eq!(
        inspection
            .history
            .iter()
            .map(|c| c.cdf_configuration_change)
            .collect::<Vec<_>>(),
        [
            None,
            Some(Enabled),
            None,
            Some(Disabled),
            Some(Unrecognized),
            Some(Unrecognized),
            Some(Disabled)
        ]
    );
    assert_eq!(
        DeltaCdfEnablement::from_configuration(&inspection.metadata.configuration),
        Disabled
    );
    let historical = inspect_at_version(&mut memory, &DeltaOpenBudget::default(), 2).unwrap();
    assert_eq!(historical.version, 2);
    assert_eq!(historical.history.last().unwrap().cdf_enabled, Enabled);
    assert_eq!(
        historical.history[1].cdf_configuration_change,
        Some(Enabled)
    );
    assert!(
        historical
            .rows_unadmitted
            .contains(&DeltaRowUnadmitted::MetadataOnly)
    );
    assert!(historical.active_files.is_empty());
}

#[test]
fn null_cdf_map_has_a_pure_classification_but_real_capture_preserves_null_refusal() {
    let configuration = BTreeMap::from([("delta.enableChangeDataFeed".to_owned(), None)]);
    assert_eq!(
        DeltaCdfEnablement::from_configuration(&configuration),
        DeltaCdfEnablement::Unrecognized
    );
    let mut memory = demo();
    memory.commit(1, &[metadata(json!({"delta.enableChangeDataFeed":null}))]);
    assert!(matches!(
        inspect(&mut memory, &DeltaOpenBudget::default()),
        Err(DeltaError::Invalid {
            subject: "metadata",
            reason: "null configuration value"
        })
    ));
    // A separate retry publishes only genuinely admitted non-null Metadata.
    memory.commit(
        1,
        &[metadata(json!({"delta.enableChangeDataFeed":"future"}))],
    );
    let recovered = inspect_default(&mut memory);
    assert_eq!(recovered.history.len(), 2);
    assert_eq!(
        recovered.history[1].cdf_enabled,
        DeltaCdfEnablement::Unrecognized
    );
}

#[test]
fn final_semantic_audit_includes_both_new_capacities_and_owned_cdc_strings_and_maps() {
    let mut memory = demo();
    memory.commit(
        1,
        &[cdc("changes/西.parquet", 7, json!({"a":"value", "n":null}))],
    );
    let mut inspection = inspect_default(&mut memory);
    let with = inspection.semantic_retained_allowance().unwrap();
    let actions = std::mem::take(&mut inspection.history[1].actions);
    let changes = std::mem::take(&mut inspection.history[1].change_data);
    let without = inspection.semantic_retained_allowance().unwrap();
    let mut expected = actions.capacity() * size_of::<DeltaActionOccurrence>()
        + changes.capacity() * size_of::<DeltaChangeData>();
    for change in &changes {
        expected += change.raw_path.capacity() + change.relative_path.capacity();
        expected += 2048 + 2048 * change.partition_values.len();
        for (key, value) in &change.partition_values {
            expected += key.capacity() + value.as_ref().map_or(0, String::capacity);
        }
    }
    assert_eq!(with - without, expected as u64);
}

#[test]
fn exact_capture_policy_q_and_q_minus_one_preserve_limits_with_retained_actions_and_cdc() {
    let mut memory = demo();
    let changes = (0..9)
        .map(|n| cdc("changes/repeated.parquet", n, json!({"p":"retained"})))
        .collect::<Vec<_>>();
    memory.commit(1, &changes);
    let successful = inspect_default(&mut memory);
    let q = successful.retained_bytes_upper_bound;
    let w = successful.peak_working_bytes_upper_bound;
    let budget = DeltaOpenBudget {
        max_retained_bytes: q,
        max_working_bytes: w,
        ..Default::default()
    };
    assert_eq!(
        inspect(&mut memory, &budget)
            .unwrap()
            .retained_bytes_upper_bound,
        q
    );
    for working in [false, true] {
        let mut narrow = budget.clone();
        if working {
            narrow.max_working_bytes = w - 1;
        } else {
            narrow.max_retained_bytes = q - 1;
        }
        assert!(
            matches!(inspect(&mut memory, &narrow), Err(DeltaError::Limit { axis, attempted, .. })
            if axis == (if working { DeltaLimit::WorkingBytes } else { DeltaLimit::RetainedBytes })
                && attempted == if working { w } else { q })
        );
    }
    let actions = successful.action_count;
    assert_eq!(
        inspect(
            &mut memory,
            &DeltaOpenBudget {
                max_actions: actions,
                ..Default::default()
            }
        )
        .unwrap()
        .action_count,
        actions
    );
    assert!(matches!(
        inspect(
            &mut memory,
            &DeltaOpenBudget {
                max_actions: actions - 1,
                ..Default::default()
            }
        ),
        Err(DeltaError::Limit {
            axis: DeltaLimit::Actions,
            ..
        })
    ));
}

#[test]
fn each_new_vector_growth_prepays_full_typed_request_and_denial_allocates_nothing() {
    fn refused<T>() {
        for working in [false, true] {
            let q_minus_one = (size_of::<T>() - 1) as u64;
            let mut budget = DeltaOpenBudget::default();
            if working {
                budget.max_working_bytes = q_minus_one;
            } else {
                budget.max_retained_bytes = q_minus_one;
            }
            let ledger = WorkingLedger::new(&budget);
            let mut meter = Meter::new(&budget, &ledger);
            let mut values = Vec::<T>::new();
            let (result, allocations) = count_allocations(|| {
                crate::action_history::reserve_next::<T, &str>(&mut values, &mut meter)
            });
            assert!(
                matches!(result, Err(DeltaError::Limit { axis, attempted, .. })
                if axis == (if working { DeltaLimit::WorkingBytes } else { DeltaLimit::RetainedBytes })
                    && attempted == size_of::<T>() as u64)
            );
            assert_eq!(allocations.calls, 0);
            assert_eq!(values.capacity(), 0);
            assert_eq!(meter.retained(), 0);
        }
    }
    refused::<DeltaActionOccurrence>();
    refused::<DeltaChangeData>();
    let budget = DeltaOpenBudget {
        max_actions: 5,
        ..Default::default()
    };
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut values = Vec::new();
    for (index, capacity) in [1, 2, 4, 4, 5].into_iter().enumerate() {
        crate::action_history::reserve_next::<_, &str>(&mut values, &mut meter).unwrap();
        values.push(DeltaActionOccurrence {
            kind: DeltaActionKind::Add,
            data_change: Some(true),
            deletion_vector: Some(false),
            line: index + 1,
            offset: 0,
            len: 1,
        });
        assert_eq!(values.capacity(), capacity);
    }
    assert_eq!(
        meter.retained(),
        ((1 + 2 + 4 + 5) * size_of::<DeltaActionOccurrence>()) as u64
    );
    let (denied, allocations) = count_allocations(|| {
        crate::action_history::reserve_next::<_, &str>(&mut values, &mut meter)
    });
    assert!(matches!(
        denied,
        Err(DeltaError::Limit {
            axis: DeltaLimit::Actions,
            ..
        })
    ));
    assert_eq!(allocations.calls, 0);
}

#[test]
fn cdf_configuration_comparison_is_prepaid_in_the_original_cumulative_work_meter() {
    let raw = encode(&[
        protocol(),
        metadata(json!({"delta.enableChangeDataFeed":"TrUe"})),
    ]);
    let run = |budget: &DeltaOpenBudget| {
        let ledger = WorkingLedger::new(budget);
        let mut meter = Meter::new(budget, &ledger);
        let result = crate::replay::apply_json_bytes(
            &raw,
            0,
            &mut Memory::default(),
            &mut meter,
            &mut crate::reconcile::Reducer::new(),
        );
        (result, meter.work)
    };
    let (complete, q) = run(&DeltaOpenBudget::default());
    assert_eq!(complete.unwrap().cdf_enabled, DeltaCdfEnablement::Enabled);
    let budget = DeltaOpenBudget {
        max_json_work: q,
        ..Default::default()
    };
    assert!(run(&budget).0.is_ok());
    let budget = DeltaOpenBudget {
        max_json_work: q - 1,
        ..Default::default()
    };
    assert!(
        matches!(run(&budget).0, Err(DeltaError::Limit { axis: DeltaLimit::JsonWork, attempted, .. }) if attempted == q as u64)
    );
}

#[test]
fn cancellation_source_change_and_malformed_tail_never_publish_partial_action_history() {
    let mut memory = demo();
    memory.commit(
        1,
        &[
            cdc("changes/one.parquet", 7, json!({})),
            json!({"commitInfo":{"operation":"done"}}),
        ],
    );
    let mut complete = memory.clone();
    inspect_default(&mut complete);
    for stop in 1..=complete.checks {
        let mut canceled = memory.clone();
        canceled.stop_at = Some(stop);
        let error = inspect(&mut canceled, &DeltaOpenBudget::default()).unwrap_err();
        assert_eq!(
            error.into_input_error().unwrap(),
            "original action-history stop"
        );
        canceled.stop_at = None;
        assert_eq!(
            inspect_default(&mut canceled).history[1].change_data.len(),
            1
        );
    }
    memory.shorten = true;
    assert!(matches!(
        inspect(&mut memory, &DeltaOpenBudget::default()),
        Err(DeltaError::SourceChanged)
    ));
    memory.shorten = false;
    let mut malformed = encode(&[cdc("changes/one.parquet", 7, json!({}))]);
    malformed.extend_from_slice(b"{\"add\":");
    memory.raw_commit(1, malformed);
    assert!(matches!(
        inspect(&mut memory, &DeltaOpenBudget::default()),
        Err(DeltaError::Json { .. })
    ));
    memory.commit(1, &[cdc("changes/recovered.parquet", 8, json!({}))]);
    let recovered = inspect_default(&mut memory);
    assert_eq!(recovered.history[1].actions.len(), 1);
    assert_eq!(
        recovered.history[1].change_data[0].relative_path,
        "changes/recovered.parquet"
    );
}

#[cfg(feature = "checkpoints")]
impl DeltaCheckpointInput for Memory {
    fn capture_checkpoint_member(
        &mut self,
        request: &DeltaCheckpointMemberRequest,
    ) -> Result<Arc<[u8]>, Self::Error> {
        self.capture(&request.relative_path, request.max_bytes)
    }
}

#[cfg(feature = "checkpoints")]
#[test]
fn checkpoint_only_state_has_no_json_history_and_tail_uses_base_cdf_without_fake_origins() {
    let mut memory = Memory::default();
    let mut raw = b"\n".to_vec();
    raw.extend_from_slice(&encode(&[
        json!({"checkpointMetadata":{"version":8}}),
        json!({"protocol":{"minReaderVersion":3,"minWriterVersion":7,"readerFeatures":["v2Checkpoint"],"writerFeatures":["v2Checkpoint"]}}),
        metadata(json!({"delta.enableChangeDataFeed":"TRUE"})),
        add("base.parquet", 6),
    ]));
    memory.files.insert(
        "00000000000000000008.checkpoint.00000000-0000-0000-0000-000000000001.json".into(),
        Arc::from(raw),
    );
    let base = inspect_with_checkpoint_replay(&mut memory, &DeltaOpenBudget::default()).unwrap();
    assert_eq!(base.version, 8);
    assert!(base.history.is_empty());
    assert!(base.captured_logs.is_empty());
    assert_eq!(base.active_files[0].added_version, None);
    assert_eq!(
        base.active_files[0].origin,
        DeltaActionOrigin::Checkpoint {
            version: 8,
            member: 0,
            row: 4
        }
    );
    memory.raw_commit(
        9,
        format!("\n{}\n", cdc("changes/tail.parquet", 2, json!({}))).into_bytes(),
    );
    let tail = inspect_with_checkpoint_replay(&mut memory, &DeltaOpenBudget::default()).unwrap();
    assert_eq!(tail.history.len(), 1);
    let commit = &tail.history[0];
    assert_eq!(commit.version, 9);
    assert_eq!(commit.actions[0].line, 2);
    assert_eq!(commit.actions[0].kind, DeltaActionKind::ChangeData);
    assert_eq!(commit.cdf_enabled, DeltaCdfEnablement::Enabled);
    assert_eq!(commit.cdf_configuration_change, None);
    assert_eq!(
        commit.change_data[0].origin,
        DeltaActionOrigin::Json {
            version: 9,
            line: 2
        }
    );
    assert_eq!(tail.active_files[0].added_version, None);
}
