use super::*;
use crate::actions;
use crate::budget::WorkingLedger;
use serde_json::{Value, json};
use std::sync::Arc;

struct Input;
impl DeltaInput for Input {
    type Error = &'static str;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        Err("no I/O")
    }
    fn capture(&mut self, _: &str, _: usize) -> Result<Arc<[u8]>, Self::Error> {
        Err("no I/O")
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
}
fn commit(version: u64) -> DeltaCommit {
    DeltaCommit {
        version,
        counts: Default::default(),
        commit_info: None,
        timestamp: None,
        operation: None,
        metadata_change: None,
        protocol_change: None,
        actions: Vec::new(),
        change_data: Vec::new(),
        cdf_configuration_change: None,
        cdf_enabled: DeltaCdfEnablement::Unknown,
    }
}
fn protocol() -> Value {
    json!({"minReaderVersion":1,"minWriterVersion":2})
}
fn metadata(id: &str) -> Value {
    json!({"id":id,"format":{"provider":"parquet","options":{}},"schemaString":"{\"type\":\"struct\",\"fields\":[{\"name\":\"id\",\"type\":\"long\",\"nullable\":true,\"metadata\":{}}]}","partitionColumns":[],"configuration":{}})
}
fn add(path: &str) -> Value {
    json!({"path":path,"size":1,"modificationTime":0,"dataChange":true,"partitionValues":{}})
}
fn action(
    kind: &str,
    value: Value,
    origin: DeltaActionOrigin,
    meter: &mut Meter<'_>,
) -> DeltaAction {
    actions::from_json(kind, value, origin, &mut Input, meter).unwrap()
}
fn cp() -> DeltaActionOrigin {
    DeltaActionOrigin::Checkpoint {
        version: 10,
        member: 0,
        row: 0,
    }
}
fn base(reducer: &mut Reducer, meter: &mut Meter<'_>) {
    for (kind, value) in [("protocol", protocol()), ("metaData", metadata("table"))] {
        reducer
            .apply_checkpoint::<&str>(action(kind, value, cp(), meter), meter)
            .unwrap();
    }
}
#[test]
fn checkpoint_state_permutations_never_make_fake_history_or_added_versions() {
    for order in [[0, 1, 2], [2, 0, 1], [1, 2, 0]] {
        let budget = DeltaOpenBudget::default();
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        let mut r = Reducer::new();
        for index in order {
            let (kind, value) = match index {
                0 => ("protocol", protocol()),
                1 => ("metaData", metadata("table")),
                _ => ("add", add("part.parquet")),
            };
            r.apply_checkpoint::<&str>(action(kind, value, cp(), &mut meter), &mut meter)
                .unwrap();
        }
        r.finish_checkpoint(&mut Input, &mut meter).unwrap();
        let file = r.active.values().next().unwrap();
        assert_eq!(file.added_version, None);
        assert!(matches!(
            file.origin,
            DeltaActionOrigin::Checkpoint { version: 10, .. }
        ));
        assert!(r.json_version.is_none());
    }
}
#[test]
fn conflicting_unordered_file_states_fail_in_both_orders_and_poison_the_reducer() {
    for remove_first in [false, true] {
        let budget = DeltaOpenBudget::default();
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        let mut r = Reducer::new();
        base(&mut r, &mut meter);
        let kinds = if remove_first {
            ["remove", "add"]
        } else {
            ["add", "remove"]
        };
        let mut results = Vec::new();
        for kind in kinds {
            let value = if kind == "add" {
                add("p.parquet")
            } else {
                json!({"path":"p.parquet","dataChange":true})
            };
            results.push(
                r.apply_checkpoint::<&str>(action(kind, value, cp(), &mut meter), &mut meter),
            );
        }
        assert!(results[0].is_ok());
        assert!(results[1].is_err());
        assert!(r.finish_checkpoint(&mut Input, &mut meter).is_err());
    }
}
#[test]
fn base_tombstones_and_transactions_are_retained_then_ordered_tail_updates_them() {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut r = Reducer::new();
    base(&mut r, &mut meter);
    for (kind, value) in [
        (
            "remove",
            json!({"path":"p.parquet","deletionTimestamp":4,"dataChange":true,"extendedFileMetadata":true,"size":8,"partitionValues":{"x":null}}),
        ),
        ("txn", json!({"appId":"app","version":4,"lastUpdated":5})),
        (
            "domainMetadata",
            json!({"domain":"domain","configuration":"base","removed":false}),
        ),
    ] {
        r.apply_checkpoint::<&str>(action(kind, value, cp(), &mut meter), &mut meter)
            .unwrap();
    }
    r.finish_checkpoint(&mut Input, &mut meter).unwrap();
    assert_eq!(r.tombstones.len(), 1);
    let mut tail = commit(11);
    for (kind, value) in [
        ("add", add("p.parquet")),
        ("txn", json!({"appId":"app","version":5})),
        (
            "domainMetadata",
            json!({"domain":"domain","configuration":"tail","removed":true}),
        ),
    ] {
        r.apply_json::<&str>(
            action(
                kind,
                value,
                DeltaActionOrigin::Json {
                    version: 11,
                    line: 1,
                },
                &mut meter,
            ),
            &mut tail,
            &mut meter,
        )
        .unwrap();
    }
    assert!(r.tombstones.is_empty());
    assert_eq!(r.active.values().next().unwrap().added_version, Some(11));
    assert_eq!(r.transactions["app"].version, 5);
    assert!(r.domains["domain"].removed);
    assert_eq!(tail.counts.add, 1);
}
#[test]
fn normalized_aliases_and_table_id_changes_fail_without_prefix_success() {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut r = Reducer::new();
    base(&mut r, &mut meter);
    r.apply_checkpoint::<&str>(
        action("add", add("part.parquet"), cp(), &mut meter),
        &mut meter,
    )
    .unwrap();
    assert!(matches!(
        r.apply_checkpoint::<&str>(
            action("add", add("part%2eparquet"), cp(), &mut meter),
            &mut meter
        ),
        Err(DeltaError::AmbiguousPath)
    ));
    assert!(r.finish_checkpoint(&mut Input, &mut meter).is_err());
    let mut r = Reducer::new();
    base(&mut r, &mut meter);
    r.finish_checkpoint(&mut Input, &mut meter).unwrap();
    assert!(
        r.apply_json::<&str>(
            action(
                "metaData",
                metadata("different"),
                DeltaActionOrigin::Json {
                    version: 11,
                    line: 1
                },
                &mut meter
            ),
            &mut commit(11),
            &mut meter
        )
        .is_err()
    );
}
#[test]
fn real_json_line_origins_include_blanks_and_default_recipe_is_not_a_checkpoint() {
    let mut input = Input;
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut r = Reducer::new();
    let bytes = b"\n{\"add\":{\"path\":\"p.parquet\",\"size\":1,\"modificationTime\":0,\"dataChange\":true,\"partitionValues\":{}}}\n";
    let result = crate::replay::apply_json_bytes(bytes, 0, &mut input, &mut meter, &mut r).unwrap();
    assert_eq!(result.counts.add, 1);
    assert_eq!(
        r.active.values().next().unwrap().origin,
        DeltaActionOrigin::Json {
            version: 0,
            line: 2
        }
    );
}

#[test]
fn checkpoint_add_with_old_dv_tombstone_is_not_removed_by_the_old_identity() {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut r = Reducer::new();
    base(&mut r, &mut meter);
    let vector = |offset, size, cardinality| json!({"storageType":"u","pathOrInlineDv":"vBn[lx{q8@P<9BNH/isA","offset":offset,"sizeInBytes":size,"cardinality":cardinality,"maxRowIndex":cardinality+2});
    let mut current = add("p.parquet");
    current["deletionVector"] = vector(4, 4, 1);
    r.apply_checkpoint::<&str>(action("add", current, cp(), &mut meter), &mut meter)
        .unwrap();
    r.apply_checkpoint::<&str>(
        action(
            "remove",
            json!({"path":"p.parquet","dataChange":true,"deletionVector":vector(0,4,1)}),
            cp(),
            &mut meter,
        ),
        &mut meter,
    )
    .unwrap();
    r.finish_checkpoint(&mut Input, &mut meter).unwrap();
    assert_eq!(r.active.len(), 1);
    assert_eq!(r.tombstones.len(), 1);
    r.apply_json::<&str>(
        action(
            "remove",
            json!({"path":"p.parquet","dataChange":true,"deletionVector":vector(0,99,7)}),
            DeltaActionOrigin::Json {
                version: 11,
                line: 1,
            },
            &mut meter,
        ),
        &mut commit(11),
        &mut meter,
    )
    .unwrap();
    r.finish_json_commit(&mut Input, &mut meter).unwrap();
    assert_eq!(r.active.len(), 1);
    assert_eq!(r.tombstones.len(), 1);
    assert_eq!(
        r.active
            .values()
            .next()
            .unwrap()
            .deletion_vector
            .as_ref()
            .unwrap()
            .identity
            .offset,
        Some(4)
    );
}
#[test]
fn final_audit_counts_new_actual_capacities_but_not_shared_raw_bodies_or_statistics() {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut r = Reducer::new();
    base(&mut r, &mut meter);
    r.finish_checkpoint(&mut Input, &mut meter).unwrap();
    let member = DeltaCheckpointMember {
        relative_path: "_delta_log/c.parquet".into(),
        bytes: Arc::from(b"raw".as_slice()),
        declared_size: 3,
        role: DeltaCheckpointMemberRole::Root,
        part: None,
        encoding: DeltaCheckpointEncoding::Parquet,
        action_count: 2,
        physical_stats: Some(DeltaCheckpointPhysicalStats::default()),
        unprojected_fields: Vec::new(),
    };
    let recipe = DeltaReplayRecipe {
        base: Some(DeltaCheckpointRecipe {
            version: 10,
            state: r.checkpoint_state(&mut Input, &mut meter).unwrap(),
            instance: DeltaCheckpointInstance::Classic,
            format: DeltaCheckpointFormat::V1,
            members: vec![member],
            sidecars: Vec::new(),
            checkpoint_metadata: Some(DeltaCheckpointMetadata {
                version: 10,
                tags: BTreeMap::new(),
            }),
            sidecar_declarations: Vec::new(),
        }),
        tail: None,
    };
    // This is a pure final-DTO audit fixture, never a physical admission claim.
    let mut inspection = r
        .finish(
            &mut Input,
            &mut meter,
            InspectionParts {
                version: 10,
                latest: 10,
                requested: None,
                recipe,
                history: Vec::new(),
                captured_logs: Vec::new(),
                last_checkpoint: None,
                checkpoint_versions: vec![10],
                coverage: DeltaCoverage::CompleteCheckpointReplay {
                    checkpoint_version: 10,
                },
            },
        )
        .unwrap();
    let before = inspection.semantic_retained_allowance().unwrap();
    let member = &mut inspection.recipe.base.as_mut().unwrap().members[0];
    member.bytes = Arc::from(vec![0; 4096]);
    member.physical_stats.as_mut().unwrap().decoded_bytes = 99999;
    assert_eq!(inspection.semantic_retained_allowance().unwrap(), before);
    let member = &mut inspection.recipe.base.as_mut().unwrap().members[0];
    let mut path = String::with_capacity(2048);
    path.push_str(&member.relative_path);
    let old = member.relative_path.capacity();
    member.relative_path = path;
    assert_eq!(
        inspection.semantic_retained_allowance().unwrap(),
        before + (2048 - old) as u64
    );
    inspection
        .recipe
        .base
        .as_mut()
        .unwrap()
        .sidecar_declarations
        .push(DeltaSidecarDeclaration {
            raw_path: "side.parquet".into(),
            relative_path: "_delta_log/_sidecars/side.parquet".into(),
            size_in_bytes: 1,
            modification_time: Some(2),
            tags: BTreeMap::from([("k".into(), Some("v".into()))]),
        });
    assert!(inspection.semantic_retained_allowance().unwrap() > before + 2048);
}

#[test]
fn duplicate_active_paths_fail_at_base_close_and_cannot_be_rescued_by_a_tail() {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut r = Reducer::new();
    base(&mut r, &mut meter);
    for offset in [0, 4] {
        let mut value = add("p.parquet");
        value["deletionVector"] = json!({"storageType":"u","pathOrInlineDv":"vBn[lx{q8@P<9BNH/isA","offset":offset,"sizeInBytes":4,"cardinality":1});
        r.apply_checkpoint::<&str>(action("add", value, cp(), &mut meter), &mut meter)
            .unwrap();
    }
    assert!(matches!(
        r.finish_checkpoint(&mut Input, &mut meter),
        Err(DeltaError::Invalid {
            subject: "snapshot",
            ..
        })
    ));
    assert!(
        r.apply_json::<&str>(
            action(
                "remove",
                json!({"path":"p.parquet","dataChange":true}),
                DeltaActionOrigin::Json {
                    version: 11,
                    line: 1
                },
                &mut meter
            ),
            &mut commit(11),
            &mut meter
        )
        .is_err()
    );
}
#[test]
fn shared_json_replay_rejects_a_completed_commit_with_two_active_dvs_for_one_path() {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut r = Reducer::new();
    base(&mut r, &mut meter);
    let vector = |offset| json!({"storageType":"u","pathOrInlineDv":"vBn[lx{q8@P<9BNH/isA","offset":offset,"sizeInBytes":4,"cardinality":1});
    let mut value = add("p.parquet");
    value["deletionVector"] = vector(0);
    r.apply_checkpoint::<&str>(action("add", value, cp(), &mut meter), &mut meter)
        .unwrap();
    r.finish_checkpoint(&mut Input, &mut meter).unwrap();
    let mut value = add("p.parquet");
    value["deletionVector"] = vector(4);
    let raw = json!({"add":value}).to_string();
    assert!(matches!(
        crate::replay::apply_json_bytes(raw.as_bytes(), 11, &mut Input, &mut meter, &mut r),
        Err(DeltaError::Invalid {
            subject: "snapshot",
            ..
        })
    ));
}
#[test]
fn signed_transactions_decrease_across_commits_but_duplicate_commit_keys_fail() {
    for kind in ["txn", "domainMetadata"] {
        let budget = DeltaOpenBudget::default();
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        let mut r = Reducer::new();
        base(&mut r, &mut meter);
        r.apply_checkpoint::<&str>(
            action("txn", json!({"appId":"app","version":5}), cp(), &mut meter),
            &mut meter,
        )
        .unwrap();
        r.finish_checkpoint(&mut Input, &mut meter).unwrap();
        let delta = crate::replay::apply_json_bytes(
            b"{\"txn\":{\"appId\":\"app\",\"version\":-1}}",
            11,
            &mut Input,
            &mut meter,
            &mut r,
        )
        .unwrap();
        assert_eq!(delta.counts.txn, 1);
        assert_eq!(r.transactions["app"].version, -1);
        let value = if kind == "txn" {
            json!({"appId":"app","version":-2})
        } else {
            json!({"domain":"domain","configuration":"v","removed":false})
        };
        let line = json!({(kind):value}).to_string();
        let raw = format!("{line}\n{line}\n");
        assert!(matches!(
            crate::replay::apply_json_bytes(raw.as_bytes(), 12, &mut Input, &mut meter, &mut r),
            Err(DeltaError::Invalid {
                subject: "commit",
                ..
            })
        ));
    }
}
#[test]
fn removed_domains_are_not_checkpoint_state_but_tail_removal_is_latest_action_evidence() {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut invalid_base = Reducer::new();
    base(&mut invalid_base, &mut meter);
    assert!(
        invalid_base
            .apply_checkpoint::<&str>(
                action(
                    "domainMetadata",
                    json!({"domain":"d","configuration":"v","removed":true}),
                    cp(),
                    &mut meter
                ),
                &mut meter
            )
            .is_err()
    );
    let mut r = Reducer::new();
    base(&mut r, &mut meter);
    r.apply_checkpoint::<&str>(
        action(
            "domainMetadata",
            json!({"domain":"d","configuration":"base","removed":false}),
            cp(),
            &mut meter,
        ),
        &mut meter,
    )
    .unwrap();
    r.finish_checkpoint(&mut Input, &mut meter).unwrap();
    crate::replay::apply_json_bytes(
        b"{\"domainMetadata\":{\"domain\":\"d\",\"configuration\":\"removed\",\"removed\":true}}",
        11,
        &mut Input,
        &mut meter,
        &mut r,
    )
    .unwrap();
    assert!(r.domains["d"].removed);
    assert_eq!(
        r.domains["d"].origin,
        DeltaActionOrigin::Json {
            version: 11,
            line: 1
        }
    );
}
#[test]
fn active_path_boundary_checks_charge_work_and_preserve_the_original_stop() {
    let run = |max_work| {
        let budget = DeltaOpenBudget {
            max_json_work: max_work,
            ..DeltaOpenBudget::default()
        };
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        let mut r = Reducer::new();
        base(&mut r, &mut meter);
        r.apply_checkpoint::<&str>(
            action("add", add("p.parquet"), cp(), &mut meter),
            &mut meter,
        )
        .unwrap();
        let result = r.finish_checkpoint(&mut Input, &mut meter);
        (result, meter.work)
    };
    let (result, work) = run(DeltaOpenBudget::default().max_json_work);
    result.unwrap();
    run(work).0.unwrap();
    assert!(matches!(
        run(work - 1).0,
        Err(DeltaError::Limit {
            axis: DeltaLimit::JsonWork,
            ..
        })
    ));
    struct Stop;
    impl DeltaInput for Stop {
        type Error = &'static str;
        fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
            Err("no I/O")
        }
        fn capture(&mut self, _: &str, _: usize) -> Result<Arc<[u8]>, Self::Error> {
            Err("no I/O")
        }
        fn checkpoint(&mut self) -> Result<(), Self::Error> {
            Err("boundary-stop")
        }
    }
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut r = Reducer::new();
    base(&mut r, &mut meter);
    assert!(matches!(
        r.finish_checkpoint(&mut Stop, &mut meter),
        Err(DeltaError::Input("boundary-stop"))
    ));
}

#[test]
fn base_metadata_subset_is_copied_before_tail_changes_with_its_original_invoice() {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut r = Reducer::new();
    let mut original = metadata("base-table");
    original["name"] = json!("base name not part of copied subset");
    original["configuration"] =
        json!({"delta.checkpointPolicy":"classic","user.setting":"original"});
    original["format"]["options"] = json!({"actual":"value"});
    for (kind, value) in [("protocol", protocol()), ("metaData", original)] {
        r.apply_checkpoint::<&str>(action(kind, value, cp(), &mut meter), &mut meter)
            .unwrap();
    }
    r.finish_checkpoint(&mut Input, &mut meter).unwrap();
    let invoice = crate::allowance::checkpoint_state_copy_allowance(
        r.protocol.as_ref().unwrap(),
        r.metadata.as_ref().unwrap(),
    )
    .unwrap();
    let before = meter.retained();
    let state = r.checkpoint_state(&mut Input, &mut meter).unwrap();
    assert_eq!(meter.retained() - before, invoice);
    assert_eq!(state.metadata.id, "base-table");
    assert_eq!(state.format_provider, "parquet");
    assert_eq!(state.format_options["actual"].as_str(), Some("value"));
    assert_eq!(
        state.configuration["user.setting"].as_deref(),
        Some("original")
    );
    let mut tail = commit(11);
    let mut current = metadata("base-table");
    current["configuration"] = json!({"user.setting":"tail"});
    r.apply_json::<&str>(
        action(
            "metaData",
            current,
            DeltaActionOrigin::Json {
                version: 11,
                line: 1,
            },
            &mut meter,
        ),
        &mut tail,
        &mut meter,
    )
    .unwrap();
    assert_eq!(
        state.configuration["user.setting"].as_deref(),
        Some("original")
    );
    assert_eq!(
        r.metadata.as_ref().unwrap().configuration["user.setting"].as_deref(),
        Some("tail")
    );
    assert_eq!(state.protocol.min_reader_version, 1);
}
