//! Pure-leaf acceptance over P1-inventoried upstream metadata bytes. Native
//! source closure and application checkpoint Open are separately gated.
use super::*;
use crate::budget::{Meter, WorkingLedger};
use crate::checkpoint_rows;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

#[derive(Clone, Default)]
struct Memory {
    files: BTreeMap<String, Arc<[u8]>>,
    reads: Vec<String>,
    checks: usize,
    stop_at: Option<usize>,
    shorten: Option<String>,
}
impl Memory {
    fn official(name: &str) -> Self {
        // Read only the immutable P1 inventory, never unrelated local files.
        let fixture_root =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spikes/delta-plugin-reintroduction");
        let inventory: serde_json::Value = serde_json::from_str(include_str!(
            "../../../spikes/delta-plugin-reintroduction/fixtures/inventory.json"
        ))
        .unwrap();
        let prefix = format!("fixtures/{name}/");
        let mut memory = Self::default();
        for item in inventory["files"].as_array().unwrap() {
            let relative = item["path"].as_str().unwrap();
            let Some(member) = relative.strip_prefix(&prefix) else {
                continue;
            };
            if !member.starts_with("_delta_log/") {
                continue;
            }
            let bytes = std::fs::read(fixture_root.join(relative)).unwrap();
            assert_eq!(bytes.len() as u64, item["bytes"].as_u64().unwrap());
            memory.files.insert(member.to_owned(), Arc::from(bytes));
        }
        memory
    }
    fn read(&mut self, path: &str, max: usize) -> Result<Arc<[u8]>, &'static str> {
        self.reads.push(path.to_owned());
        let bytes = self.files.get(path).ok_or("missing source member")?;
        if bytes.len() > max {
            return Err("input byte limit");
        }
        if self.shorten.as_deref() == Some(path) {
            return Ok(Arc::from(&bytes[..bytes.len() - 1]));
        }
        Ok(Arc::clone(bytes))
    }
}
impl DeltaInput for Memory {
    type Error = &'static str;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        let mut out = BTreeMap::new();
        for (path, bytes) in &self.files {
            let rest = path.strip_prefix("_delta_log/").ok_or("bad test fixture")?;
            if let Some((directory, _)) = rest.split_once('/') {
                out.insert(
                    directory.to_owned(),
                    DeltaLogEntry {
                        name: directory.to_owned(),
                        kind: DeltaLogEntryKind::Directory,
                        bytes: 0,
                    },
                );
            } else {
                out.insert(
                    rest.to_owned(),
                    DeltaLogEntry {
                        name: rest.to_owned(),
                        kind: DeltaLogEntryKind::File,
                        bytes: bytes.len() as u64,
                    },
                );
            }
        }
        Ok(out.into_values().collect())
    }
    fn capture(&mut self, relative: &str, max: usize) -> Result<Arc<[u8]>, Self::Error> {
        self.read(relative, max)
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        self.checks += 1;
        if self.stop_at == Some(self.checks) {
            Err("exact checkpoint stop marker")
        } else {
            Ok(())
        }
    }
}
impl DeltaCheckpointInput for Memory {
    fn capture_checkpoint_member(
        &mut self,
        request: &DeltaCheckpointMemberRequest,
    ) -> Result<Arc<[u8]>, Self::Error> {
        self.read(&request.relative_path, request.max_bytes)
    }
}
fn inspect_cp(memory: &mut Memory) -> DeltaInspection {
    inspect_with_checkpoint_replay(memory, &DeltaOpenBudget::default()).unwrap()
}
fn classic() -> Memory {
    Memory::official("simple_table_with_checkpoint")
}
fn v2() -> Memory {
    Memory::official("checkpoint-v2-table")
}

#[test]
fn real_classic_checkpoint_reconstructs_base_without_fabricated_commit_history() {
    let mut memory = classic();
    // The checkpoint itself must establish state when all old JSON is absent.
    memory.files.retain(|path, _| !path.ends_with(".json"));
    let inspection = inspect_cp(&mut memory);
    assert_eq!(inspection.version, 10);
    assert_eq!(inspection.active_files.len(), 11);
    assert!(inspection.history.is_empty());
    assert!(inspection.captured_logs.is_empty());
    assert!(inspection.recipe.tail.is_none());
    let base = inspection.recipe.base.as_ref().unwrap();
    assert_eq!(base.version, 10);
    assert_eq!(base.instance, DeltaCheckpointInstance::Classic);
    assert_eq!(base.format, DeltaCheckpointFormat::V1);
    assert_eq!(base.members.len(), 1);
    assert!(base.sidecars.is_empty());
    assert_eq!(base.members[0].physical_stats.as_ref().unwrap().rows, 13);
    assert_eq!(
        inspection.metadata.id,
        "cf3741a3-5f93-434f-99ac-9a4bebcdf06c"
    );
    for file in &inspection.active_files {
        assert_eq!(file.added_version, None);
        assert!(matches!(
            file.origin,
            DeltaActionOrigin::Checkpoint {
                version: 10,
                member: 0,
                ..
            }
        ));
    }
    assert_eq!(
        inspection.coverage,
        DeltaCoverage::CompleteCheckpointReplay {
            checkpoint_version: 10
        }
    );
    assert_eq!(
        memory.reads,
        vec![
            "_delta_log/_last_checkpoint",
            "_delta_log/00000000000000000010.checkpoint.parquet"
        ]
    );
    assert!(
        inspection.semantic_retained_allowance().unwrap() <= inspection.retained_bytes_upper_bound
    );
}
#[test]
fn historical_selection_before_checkpoint_uses_real_contiguous_json() {
    let mut memory = classic();
    let inspection =
        inspect_with_checkpoint_replay_at_version(&mut memory, &DeltaOpenBudget::default(), 6)
            .unwrap();
    assert_eq!(inspection.version, 6);
    assert_eq!(inspection.latest_observed_version, 10);
    assert!(inspection.recipe.base.is_none());
    assert_eq!(
        inspection.recipe.tail,
        Some(DeltaJsonRecipe {
            first_version: 0,
            last_version: 6
        })
    );
    assert_eq!(inspection.history.len(), 7);
    assert_eq!(inspection.active_files.len(), 7);
    assert!(
        memory
            .reads
            .iter()
            .all(|path| !path.contains(".checkpoint."))
    );
    assert!(
        inspection
            .active_files
            .iter()
            .all(|file| file.added_version.is_some())
    );
}
#[test]
fn real_v2_manifest_sidecar_and_tail_reconstruct_one_fixed_version() {
    let mut memory = v2();
    let inspection = inspect_cp(&mut memory);
    assert_eq!(inspection.version, 9);
    let base = inspection.recipe.base.as_ref().unwrap();
    assert_eq!(base.version, 8);
    assert_eq!(base.format, DeltaCheckpointFormat::V2Json);
    assert_eq!(base.checkpoint_metadata.as_ref().unwrap().version, 8);
    assert_eq!(base.members.len(), 1);
    assert_eq!(base.sidecars.len(), 1);
    assert_eq!(base.sidecar_declarations.len(), 1);
    assert_eq!(base.sidecars[0].physical_stats.as_ref().unwrap().rows, 7);
    assert!(
        base.sidecars[0]
            .unprojected_fields
            .iter()
            .any(|p| p.starts_with("add.stats_parsed."))
    );
    assert_eq!(base.sidecar_declarations[0].size_in_bytes, 14972);
    assert_eq!(
        base.sidecar_declarations[0].modification_time,
        Some(1754751133000)
    );
    assert_eq!(
        inspection.recipe.tail,
        Some(DeltaJsonRecipe {
            first_version: 9,
            last_version: 9
        })
    );
    assert_eq!(inspection.history.len(), 1);
    assert_eq!(inspection.history[0].version, 9);
    assert_eq!(inspection.history[0].timestamp, Some(1754751134954));
    assert_eq!(inspection.active_files.len(), 8);
    assert_eq!(
        inspection
            .active_files
            .iter()
            .filter(|f| f.added_version.is_none())
            .count(),
        7
    );
    let added = inspection
        .active_files
        .iter()
        .find(|f| f.added_version == Some(9))
        .unwrap();
    assert_eq!(added.tags.as_ref().unwrap().len(), 4);
    assert_eq!(added.declared_records, Some(1));
    assert!(
        inspection
            .protocol
            .reader_features
            .iter()
            .any(|f| f == "v2Checkpoint")
    );
    assert!(
        memory
            .reads
            .iter()
            .all(|p| !p.ends_with("00000000000000000008.json"))
    );
    assert!(memory.reads.iter().all(|p| !p.contains("1a1516f4")));
    let expected_bytes = memory
        .reads
        .iter()
        .map(|p| memory.files[p].len() as u64)
        .sum::<u64>();
    assert_eq!(inspection.metadata_source_bytes, expected_bytes);
    assert_eq!(
        memory.reads.iter().collect::<BTreeSet<_>>().len(),
        memory.reads.len()
    );
    assert!(
        inspection.semantic_retained_allowance().unwrap() <= inspection.retained_bytes_upper_bound
    );
}
#[test]
fn historical_v2_uses_its_own_five_row_sidecar_despite_the_higher_discovery_hint() {
    let mut memory = v2();
    let inspection =
        inspect_with_checkpoint_replay_at_version(&mut memory, &DeltaOpenBudget::default(), 6)
            .unwrap();
    assert_eq!(inspection.version, 6);
    assert_eq!(inspection.latest_observed_version, 9);
    assert_eq!(inspection.last_checkpoint.as_ref().unwrap().version, 8);
    let base = inspection.recipe.base.as_ref().unwrap();
    assert_eq!(base.version, 6);
    assert_eq!(base.checkpoint_metadata.as_ref().unwrap().version, 6);
    assert_eq!(base.sidecars.len(), 1);
    assert_eq!(base.sidecars[0].physical_stats.as_ref().unwrap().rows, 5);
    assert_eq!(inspection.active_files.len(), 5);
    assert!(inspection.recipe.tail.is_none());
    assert!(inspection.history.is_empty());
    assert!(inspection.active_files.iter().all(|file| matches!(
        file.origin,
        DeltaActionOrigin::Checkpoint {
            version: 6,
            member: 1,
            ..
        }
    )));
    assert!(
        memory
            .reads
            .iter()
            .all(|path| path.ends_with("_last_checkpoint")
                || path.contains("00000000000000000006.checkpoint."))
    );
}

#[test]
fn selected_bad_checkpoint_is_not_replaced_by_complete_older_json_history() {
    let mut memory = classic();
    let path = "_delta_log/00000000000000000010.checkpoint.parquet";
    memory
        .files
        .insert(path.into(), Arc::from(&b"PAR1invalidPAR1"[..]));
    let error =
        inspect_with_checkpoint_replay(&mut memory, &DeltaOpenBudget::default()).unwrap_err();
    assert!(!matches!(error, DeltaError::Input(_)));
    assert_eq!(memory.reads, vec!["_delta_log/_last_checkpoint", path]);
    // The separate, explicitly JSON-only API retains its original scope.
    assert_eq!(
        inspect(&mut memory, &DeltaOpenBudget::default())
            .unwrap()
            .version,
        10
    );
}
#[test]
fn member_length_change_remains_source_changed_before_physical_materialization() {
    let mut memory = classic();
    memory.shorten = Some("_delta_log/00000000000000000010.checkpoint.parquet".into());
    assert!(matches!(
        inspect_with_checkpoint_replay(&mut memory, &DeltaOpenBudget::default()),
        Err(DeltaError::SourceChanged)
    ));
}
fn visit_classic(
    memory: &mut Memory,
    budget: &DeltaOpenBudget,
) -> (
    Result<checkpoint_rows::MemberRead, DeltaError<&'static str>>,
    u64,
    u64,
) {
    let bytes = Arc::clone(
        memory
            .files
            .get("_delta_log/00000000000000000010.checkpoint.parquet")
            .unwrap(),
    );
    let ledger = WorkingLedger::new(budget);
    let mut meter = Meter::new(budget, &ledger);
    meter.source::<&'static str>(bytes.len()).unwrap();
    let result = checkpoint_rows::visit(&bytes, 10, 0, memory, &mut meter, |_, _, _| Ok(()));
    (result, meter.peak_working(), meter.temporary_bytes())
}
#[test]
fn checked_row_bridge_preserves_every_observed_stop_and_drains_live_permits() {
    let budget = DeltaOpenBudget::default();
    let template = classic();
    let mut baseline = template.clone();
    let (result, _, temporary) = visit_classic(&mut baseline, &budget);
    assert_eq!(result.unwrap().physical.rows, 13);
    assert_eq!(temporary, 0);
    let observed = baseline.checks;
    assert!(observed > 10);
    for stop_at in 1..=observed {
        let mut memory = template.clone();
        memory.stop_at = Some(stop_at);
        let (result, _, temporary) = visit_classic(&mut memory, &budget);
        assert!(
            matches!(
                result,
                Err(DeltaError::Input("exact checkpoint stop marker"))
            ),
            "at {stop_at}: {:?}",
            result.err()
        );
        assert_eq!(temporary, 0, "temporary permit at {stop_at}");
    }
}
#[test]
fn physical_and_semantic_overlap_shares_one_exact_working_ceiling() {
    let mut memory = classic();
    let (result, peak, temporary) = visit_classic(&mut memory, &DeltaOpenBudget::default());
    result.unwrap();
    assert_eq!(temporary, 0);
    assert!(peak > 0);
    let exact = DeltaOpenBudget {
        max_working_bytes: peak,
        ..DeltaOpenBudget::default()
    };
    let (result, exact_peak, temporary) = visit_classic(&mut classic(), &exact);
    result.unwrap();
    assert_eq!(exact_peak, peak);
    assert_eq!(temporary, 0);
    let smaller = DeltaOpenBudget {
        max_working_bytes: peak - 1,
        ..DeltaOpenBudget::default()
    };
    let (result, _, temporary) = visit_classic(&mut classic(), &smaller);
    assert!(matches!(
        result,
        Err(DeltaError::Limit {
            axis: DeltaLimit::WorkingBytes,
            ..
        })
    ));
    assert_eq!(temporary, 0);
}
#[test]
fn aggregate_source_and_member_bounds_refuse_before_the_extra_capture() {
    let mut memory = v2();
    let baseline = inspect_cp(&mut memory);
    let exact_bytes = baseline.metadata_source_bytes;
    let exact_members = memory.reads.len();
    let exact = DeltaOpenBudget {
        max_source_bytes: exact_bytes,
        max_metadata_members: exact_members,
        ..DeltaOpenBudget::default()
    };
    assert_eq!(
        inspect_with_checkpoint_replay(&mut v2(), &exact)
            .unwrap()
            .version,
        9
    );
    let smaller = DeltaOpenBudget {
        max_source_bytes: exact_bytes - 1,
        ..exact.clone()
    };
    assert!(matches!(
        inspect_with_checkpoint_replay(&mut v2(), &smaller),
        Err(DeltaError::Limit {
            axis: DeltaLimit::SourceBytes,
            ..
        })
    ));
    let smaller = DeltaOpenBudget {
        max_metadata_members: exact_members - 1,
        ..exact
    };
    assert!(matches!(
        inspect_with_checkpoint_replay(&mut v2(), &smaller),
        Err(DeltaError::Limit {
            axis: DeltaLimit::MetadataMembers,
            ..
        })
    ));
}

#[path = "checkpoint_generated_tests.rs"]
mod generated;
