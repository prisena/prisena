use super::*;
use crate::budget::WorkingLedger;
use crate::{DeltaListingLimits, DeltaOpenBudget};
use serde_json::json;

#[derive(Default)]
struct Input {
    checkpoints: usize,
    cancel_at: Option<usize>,
}
impl DeltaInput for Input {
    type Error = usize;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, usize> {
        Err(usize::MAX)
    }
    fn capture(&mut self, _: &str, _: usize) -> Result<Arc<[u8]>, usize> {
        Err(usize::MAX)
    }
    fn checkpoint(&mut self) -> Result<(), usize> {
        self.checkpoints += 1;
        if self.cancel_at == Some(self.checkpoints) {
            Err(self.checkpoints)
        } else {
            Ok(())
        }
    }
}
fn file(name: impl Into<String>) -> DeltaLogEntry {
    DeltaLogEntry {
        name: name.into(),
        kind: DeltaLogEntryKind::File,
        bytes: 10,
    }
}
fn commit(version: u64) -> DeltaLogEntry {
    file(format!("{version:020}.json"))
}
fn classic(version: u64) -> DeltaLogEntry {
    file(format!("{version:020}.checkpoint.parquet"))
}
fn part(version: u64, part: u32, total: u32) -> DeltaLogEntry {
    file(format!(
        "{version:020}.checkpoint.{part:010}.{total:010}.parquet"
    ))
}
fn uuid(version: u64, id: u8, extension: &str) -> DeltaLogEntry {
    file(format!(
        "{version:020}.checkpoint.00000000-0000-0000-0000-{id:012x}.{extension}"
    ))
}
fn plan(
    entries: Vec<DeltaLogEntry>,
    hint: Option<Value>,
    requested: Option<u64>,
    budget: &DeltaOpenBudget,
) -> Result<CheckpointPlan, DeltaError<usize>> {
    let ledger = WorkingLedger::new(budget);
    let mut meter = Meter::new(budget, &ledger);
    let mut input = Input::default();
    let inventory = inventory(entries, &mut input, &mut meter)?;
    let hint = hint
        .map(|value| parse_hint_identity(&value, &mut input, &mut meter))
        .transpose()?;
    select(inventory, hint.as_ref(), requested, &mut input, &mut meter)
}

#[test]
fn json_only_plan_requires_every_actual_commit_from_zero() {
    let plan = plan(
        vec![commit(2), commit(0), commit(1)],
        None,
        None,
        &DeltaOpenBudget::default(),
    )
    .unwrap();
    assert!(plan.base.is_none());
    assert_eq!(plan.version, 2);
    assert_eq!(
        plan.tail.iter().map(|(v, _)| *v).collect::<Vec<_>>(),
        [0, 1, 2]
    );
}

#[test]
fn missing_json_never_changes_selected_version_or_uses_an_older_recipe() {
    let budget = DeltaOpenBudget::default();
    assert!(matches!(
        plan(vec![commit(0), commit(2)], None, None, &budget),
        Err(DeltaError::MissingHistory {
            selected: 2,
            missing: 1
        })
    ));
    assert!(matches!(
        plan(vec![classic(8), commit(10)], None, Some(10), &budget),
        Err(DeltaError::MissingHistory {
            selected: 10,
            missing: 9
        })
    ));
    assert!(matches!(
        plan(vec![classic(8), commit(10)], None, Some(11), &budget),
        Err(DeltaError::VersionNotFound { version: 11 })
    ));
}

#[test]
fn checkpoint_version_does_not_spend_the_json_tail_count() {
    let budget = DeltaOpenBudget {
        max_commits: 0,
        ..DeltaOpenBudget::default()
    };
    let result = plan(vec![classic(8_000_000)], None, None, &budget).unwrap();
    assert_eq!(result.version, 8_000_000);
    assert!(result.tail.is_empty());
    let base = result.base.unwrap();
    assert_eq!(base.instance, DeltaCheckpointInstance::Classic);
    assert_eq!(base.members[0].encoding, DeltaCheckpointEncoding::Parquet);
    // A classic name deliberately leaves V1/V2 content classification to decode.
    let two = DeltaOpenBudget {
        max_commits: 2,
        ..budget
    };
    let result = plan(
        vec![classic(8_000_000), commit(8_000_001), commit(8_000_002)],
        None,
        None,
        &two,
    )
    .unwrap();
    assert_eq!(result.tail.len(), 2);
    let one = DeltaOpenBudget {
        max_commits: 1,
        ..two
    };
    assert!(matches!(
        plan(
            vec![classic(8_000_000), commit(8_000_001), commit(8_000_002)],
            None,
            None,
            &one
        ),
        Err(DeltaError::Limit {
            axis: DeltaLimit::Commits,
            ..
        })
    ));
}

#[test]
fn historical_selection_ignores_later_versions_without_retargeting() {
    let result = plan(
        vec![classic(3), commit(4), classic(8), commit(9)],
        None,
        Some(4),
        &DeltaOpenBudget::default(),
    )
    .unwrap();
    assert_eq!(result.version, 4);
    assert_eq!(result.latest_observed_version, 9);
    assert_eq!(result.requested_version, Some(4));
    assert_eq!(result.base.unwrap().version, 3);
    assert_eq!(result.tail[0].0, 4);
    assert_eq!(result.checkpoint_versions, [3, 8]);
}

#[test]
fn complete_multipart_instances_are_ordered_without_mixing_parts() {
    let budget = DeltaOpenBudget::default();
    let result = plan(
        vec![
            part(7, 3, 3),
            part(7, 2, 2),
            classic(7),
            part(7, 1, 2),
            part(7, 1, 3),
            part(7, 2, 3),
        ],
        None,
        None,
        &budget,
    )
    .unwrap();
    let base = result.base.unwrap();
    assert_eq!(
        base.instance,
        DeltaCheckpointInstance::Multipart { parts: 3 }
    );
    assert_eq!(
        base.members
            .iter()
            .map(|m| m.part.unwrap())
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert!(
        base.members
            .iter()
            .all(|m| m.role == DeltaCheckpointMemberRole::Part)
    );
    assert!(matches!(
        plan(
            vec![part(7, 1, 2), part(7, 2, 3), part(7, 3, 3)],
            None,
            None,
            &budget
        ),
        Err(DeltaError::Invalid {
            subject: "checkpoint instance",
            ..
        })
    ));
}

#[test]
fn incomplete_same_version_alternative_does_not_displace_a_complete_instance() {
    let result = plan(
        vec![classic(7), part(7, 1, 2)],
        None,
        None,
        &DeltaOpenBudget::default(),
    )
    .unwrap();
    assert_eq!(
        result.base.unwrap().instance,
        DeltaCheckpointInstance::Classic
    );
}

#[test]
fn actual_incomplete_higher_checkpoint_refuses_even_when_tail_could_cover_it() {
    assert!(matches!(
        plan(
            vec![classic(6), part(7, 1, 2), commit(7), commit(8)],
            None,
            None,
            &DeltaOpenBudget::default()
        ),
        Err(DeltaError::Invalid {
            subject: "checkpoint instance",
            ..
        })
    ));
}

#[test]
fn uuid_instances_outrank_parts_and_the_greater_literal_filename_wins() {
    let earlier = uuid(7, 1, "parquet");
    let json = uuid(7, 2, "json");
    let later = uuid(7, 2, "parquet");
    let expected = later.name.clone();
    let result = plan(
        vec![later, part(7, 1, 1), json, classic(7), earlier],
        None,
        None,
        &DeltaOpenBudget::default(),
    )
    .unwrap();
    let base = result.base.unwrap();
    assert_eq!(
        base.instance,
        DeltaCheckpointInstance::Uuid {
            filename: expected.clone()
        }
    );
    assert_eq!(base.members.len(), 1);
    assert_eq!(
        base.members[0].relative_path,
        format!("_delta_log/{expected}")
    );
    assert_eq!(base.members[0].encoding, DeltaCheckpointEncoding::Parquet);
    let json_only = plan(
        vec![uuid(7, 1, "json")],
        None,
        None,
        &DeltaOpenBudget::default(),
    )
    .unwrap();
    assert_eq!(
        json_only.base.unwrap().members[0].encoding,
        DeltaCheckpointEncoding::Json
    );
}

#[test]
fn stale_and_different_identity_hints_do_not_replace_actual_reads() {
    let budget = DeltaOpenBudget::default();
    let mut entries = vec![
        classic(5),
        commit(6),
        commit(7),
        commit(8),
        file("_last_checkpoint"),
    ];
    let result = plan(entries.clone(), Some(json!({"version":8})), None, &budget).unwrap();
    assert_eq!(result.version, 8);
    assert_eq!(result.base.unwrap().version, 5);
    assert_eq!(result.tail.len(), 3);
    let absent_name = uuid(5, 9, "json").name;
    let result = plan(
        entries.clone(),
        Some(json!({"version":5,"v2Checkpoint":{"path":absent_name,"sizeInBytes":999}})),
        None,
        &budget,
    )
    .unwrap();
    assert_eq!(
        result.base.unwrap().instance,
        DeltaCheckpointInstance::Classic
    );
    entries.push(classic(9));
    let result = plan(entries, Some(json!({"version":3})), None, &budget).unwrap();
    assert_eq!(result.version, 9);
    assert_eq!(result.base.unwrap().version, 9);
}

#[test]
fn a_hint_cannot_invent_a_newer_checkpoint_head() {
    let entries = vec![classic(5), commit(6), file("_last_checkpoint")];
    let hint = json!({"version":7});
    assert!(matches!(
        plan(
            entries.clone(),
            Some(hint.clone()),
            None,
            &DeltaOpenBudget::default()
        ),
        Err(DeltaError::Invalid {
            subject: "last checkpoint",
            ..
        })
    ));
    let result = plan(entries, Some(hint), Some(6), &DeltaOpenBudget::default()).unwrap();
    assert_eq!(result.version, 6);
    assert_eq!(result.latest_observed_version, 7);
}

#[test]
fn matching_v2_hint_checks_the_actual_selected_root_length() {
    let member = uuid(9, 3, "json");
    let hint = json!({"version":9,"size":123,"sizeInBytes":456,"v2Checkpoint":{"path":member.name,"sizeInBytes":10}});
    let result = plan(
        vec![member.clone(), file("_last_checkpoint")],
        Some(hint.clone()),
        None,
        &DeltaOpenBudget::default(),
    )
    .unwrap();
    assert_eq!(result.base.unwrap().members[0].declared_size, 10);
    let mut bad = hint;
    bad["v2Checkpoint"]["sizeInBytes"] = json!(11);
    assert!(matches!(
        plan(
            vec![member, file("_last_checkpoint")],
            Some(bad),
            None,
            &DeltaOpenBudget::default()
        ),
        Err(DeltaError::Invalid {
            subject: "last checkpoint",
            ..
        })
    ));
}

#[test]
fn malformed_or_outside_hint_identity_never_becomes_an_input_request() {
    for hint in [
        json!({"version":-1}),
        json!({"version":1,"parts":0}),
        json!({"version":1,"v2Checkpoint":{"path":"../x"}}),
        json!({"version":1,"v2Checkpoint":{"path":"https://host/x"}}),
        json!({"version":1,"v2Checkpoint":{"path":uuid(2,1,"json").name}}),
        json!({"version":1,"v2Checkpoint":{"path":classic(1).name}}),
        json!({"version":1,"size":-1}),
    ] {
        assert!(
            plan(
                vec![classic(1)],
                Some(hint),
                None,
                &DeltaOpenBudget::default()
            )
            .is_err()
        );
    }
}

#[test]
fn malformed_names_duplicate_names_and_non_regular_selected_members_refuse() {
    let budget = DeltaOpenBudget::default();
    for name in [
        "00000000000000000001.checkpoint.0000000000.0000000001.parquet",
        "00000000000000000001.checkpoint.0000000002.0000000001.parquet",
        "00000000000000000001.checkpoint.0000000001.0000000000.parquet",
        "00000000000000000001.checkpoint.9999999999.9999999999.parquet",
        "00000000000000000001.checkpoint.00000000-0000-0000-0000-zzzzzzzzzzzz.json",
        "00000000000000000001.checkpoint.unknown.parquet",
        "99999999999999999999.json",
        "../00000000000000000000.json",
    ] {
        assert!(
            plan(vec![file(name)], None, None, &budget).is_err(),
            "{name}"
        );
    }
    assert!(plan(vec![classic(1), classic(1)], None, None, &budget).is_err());
    let mut directory = classic(1);
    directory.kind = DeltaLogEntryKind::Directory;
    assert!(plan(vec![directory], None, None, &budget).is_err());
    let mut hint_directory = file("_last_checkpoint");
    hint_directory.kind = DeltaLogEntryKind::Directory;
    assert!(plan(vec![classic(1), hint_directory], None, None, &budget).is_err());
}

#[test]
fn irrelevant_regular_files_and_directory_names_are_not_version_members() {
    let mut directory = file("_sidecars");
    directory.kind = DeltaLogEntryKind::Directory;
    let result = plan(
        vec![
            directory,
            file("README"),
            file("00000000000000000001.crc"),
            commit(0),
        ],
        None,
        None,
        &DeltaOpenBudget::default(),
    )
    .unwrap();
    assert_eq!(result.version, 0);
    assert!(result.base.is_none());
    assert!(matches!(
        plan(
            vec![file("README")],
            None,
            None,
            &DeltaOpenBudget::default()
        ),
        Err(DeltaError::NoVersion)
    ));
}

#[test]
fn member_parts_and_capture_size_limits_accept_exact_and_refuse_one_smaller() {
    let entries = vec![
        part(8, 1, 2),
        part(8, 2, 2),
        commit(9),
        commit(10),
        file("_last_checkpoint"),
    ];
    let budget = DeltaOpenBudget {
        max_checkpoint_parts: 2,
        max_metadata_members: 5,
        max_checkpoint_bytes: 10,
        ..DeltaOpenBudget::default()
    };
    let result = plan(
        entries.clone(),
        Some(json!({"version":8,"parts":2})),
        None,
        &budget,
    )
    .unwrap();
    assert_eq!(result.base.unwrap().members.len(), 2);
    assert_eq!(result.tail.len(), 2);
    let narrow = DeltaOpenBudget {
        max_checkpoint_parts: 1,
        ..budget.clone()
    };
    assert!(matches!(
        plan(entries.clone(), None, None, &narrow),
        Err(DeltaError::Limit {
            axis: DeltaLimit::CheckpointParts,
            ..
        })
    ));
    let narrow = DeltaOpenBudget {
        max_metadata_members: 4,
        ..budget.clone()
    };
    assert!(matches!(
        plan(entries.clone(), None, None, &narrow),
        Err(DeltaError::Limit {
            axis: DeltaLimit::MetadataMembers,
            ..
        })
    ));
    let narrow = DeltaOpenBudget {
        max_checkpoint_bytes: 9,
        ..budget
    };
    assert!(matches!(
        plan(entries, None, None, &narrow),
        Err(DeltaError::Limit {
            axis: DeltaLimit::CheckpointBytes,
            ..
        })
    ));
}

#[test]
fn inventory_precharge_and_listing_limits_precede_derived_allocations() {
    let entries = vec![commit(0)];
    let exact = 4096 + 8 * entries[0].name.len() as u64 + 2048;
    let budget = DeltaOpenBudget {
        max_retained_bytes: exact,
        max_working_bytes: exact,
        ..DeltaOpenBudget::default()
    };
    assert!(plan(entries.clone(), None, None, &budget).is_ok());
    let narrow = DeltaOpenBudget {
        max_retained_bytes: exact - 1,
        ..budget.clone()
    };
    assert!(matches!(
        plan(entries.clone(), None, None, &narrow),
        Err(DeltaError::Limit {
            axis: DeltaLimit::RetainedBytes,
            ..
        })
    ));
    let narrow = DeltaOpenBudget {
        max_log_entries: 0,
        ..budget
    };
    assert!(matches!(
        plan(entries, None, None, &narrow),
        Err(DeltaError::Limit {
            axis: DeltaLimit::LogEntries,
            ..
        })
    ));
}

#[test]
fn sidecar_resolution_is_once_under_the_fixed_directory_and_preserves_spelling() {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut input = Input::default();
    let request =
        resolve_sidecar("nested/file%20name.parquet", 10, 0, &mut input, &mut meter).unwrap();
    assert_eq!(
        request.relative_path,
        "_delta_log/_sidecars/nested/file name.parquet"
    );
    assert_eq!(request.role, DeltaCheckpointMemberRole::Sidecar);
    assert_eq!(request.part, None);
    assert_eq!(request.encoding, DeltaCheckpointEncoding::Parquet);
    assert_eq!(request.max_bytes, 1024 * 1024);
    let literal = resolve_sidecar("_sidecars/file.parquet", 10, 1, &mut input, &mut meter).unwrap();
    assert_eq!(
        literal.relative_path,
        "_delta_log/_sidecars/_sidecars/file.parquet"
    );
    // No guessed parent is stripped; the caller detects normalized duplicates.
    for raw in [
        "",
        "../x",
        "%2e%2e/x",
        "/x",
        "file:///x",
        "s3://bucket/x",
        "x\\y",
        "x%2520y",
        "x?y",
        "x#y",
        "x\0y",
        "x//y",
        "./x",
    ] {
        assert!(
            resolve_sidecar(raw, 10, 0, &mut input, &mut meter).is_err(),
            "{raw:?}"
        );
    }
}

#[test]
fn sidecar_count_size_and_complete_path_limits_accept_exact_and_refuse_one_smaller() {
    let raw = "a.parquet";
    let full = "_delta_log/_sidecars/a.parquet";
    let budget = DeltaOpenBudget {
        max_sidecars: 1,
        max_checkpoint_bytes: 10,
        max_path_bytes: full.len(),
        ..DeltaOpenBudget::default()
    };
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut input = Input::default();
    assert!(resolve_sidecar(raw, 10, 0, &mut input, &mut meter).is_ok());
    assert!(matches!(
        resolve_sidecar(raw, 10, 1, &mut input, &mut meter),
        Err(DeltaError::Limit {
            axis: DeltaLimit::Sidecars,
            ..
        })
    ));
    assert!(matches!(
        resolve_sidecar(raw, 11, 0, &mut input, &mut meter),
        Err(DeltaError::Limit {
            axis: DeltaLimit::CheckpointBytes,
            ..
        })
    ));
    let narrow = DeltaOpenBudget {
        max_path_bytes: full.len() - 1,
        ..budget
    };
    let ledger = WorkingLedger::new(&narrow);
    let mut meter = Meter::new(&narrow, &ledger);
    assert!(matches!(
        resolve_sidecar(raw, 10, 0, &mut input, &mut meter),
        Err(DeltaError::Limit {
            axis: DeltaLimit::PathBytes,
            ..
        })
    ));
}

#[test]
fn every_observed_selection_checkpoint_preserves_original_cancellation() {
    let entries = vec![classic(3), commit(4), commit(5), file("_last_checkpoint")];
    let hint = json!({"version":3});
    let run = |cancel_at| {
        let budget = DeltaOpenBudget::default();
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        let mut input = Input {
            cancel_at,
            ..Input::default()
        };
        let result = (|| {
            let inventory = inventory(entries.clone(), &mut input, &mut meter)?;
            let hint = parse_hint_identity(&hint, &mut input, &mut meter)?;
            select(inventory, Some(&hint), None, &mut input, &mut meter)
        })();
        assert_eq!(meter.temporary_bytes(), 0);
        (result, input.checkpoints)
    };
    let (result, count) = run(None);
    assert!(result.is_ok());
    for marker in 1..=count {
        let (result, _) = run(Some(marker));
        assert!(matches!(result,Err(DeltaError::Input(error)) if error == marker));
    }
}

#[test]
fn sidecar_depth_includes_both_fixed_scope_components() {
    let budget = DeltaOpenBudget {
        max_path_depth: 3,
        ..DeltaOpenBudget::default()
    };
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let mut input = Input::default();
    assert!(resolve_sidecar("a.parquet", 1, 0, &mut input, &mut meter).is_ok());
    assert!(matches!(
        resolve_sidecar("d/a.parquet", 1, 0, &mut input, &mut meter),
        Err(DeltaError::Limit {
            axis: DeltaLimit::PathDepth,
            ..
        })
    ));
}
