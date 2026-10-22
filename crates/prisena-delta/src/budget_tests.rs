use super::*;
use crate::{DeltaInput, DeltaListingLimits, DeltaLogEntry};
use std::sync::Arc;

fn budget(working: u64) -> DeltaOpenBudget {
    DeltaOpenBudget {
        max_working_bytes: working,
        ..DeltaOpenBudget::default()
    }
}

#[test]
fn retained_growth_and_live_temporary_scopes_share_exact_one_smaller_ceiling() {
    for (ceiling, succeeds) in [(100, true), (99, false)] {
        let budget = budget(ceiling);
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        meter.retain::<&str>(30).unwrap();
        let first = meter.working::<&str>(17).unwrap();
        let second = meter.working::<&str>(23).unwrap();
        assert_eq!(meter.temporary_bytes(), 40);
        let result = meter.retain::<&str>(30);
        if succeeds {
            result.unwrap();
            assert_eq!(meter.retained(), 60);
            assert_eq!(meter.peak_working(), 100);
        } else {
            assert!(matches!(
                result,
                Err(DeltaError::Limit {
                    axis: DeltaLimit::WorkingBytes,
                    limit: 99,
                    attempted: 100
                })
            ));
            assert_eq!(meter.retained(), 30);
            assert_eq!(meter.peak_working(), 70);
        }
        // Releasing in either order removes only that scope; cumulative
        // semantic ownership is never refunded when temporary owners drain.
        drop(first);
        assert_eq!(meter.temporary_bytes(), 23);
        drop(second);
        assert_eq!(meter.temporary_bytes(), 0);
    }
}

#[test]
fn failed_reservations_and_arithmetic_overflow_leave_the_live_ledger_unchanged() {
    let budget = budget(100);
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    meter.retain::<&str>(1).unwrap();
    let held = meter.working::<&str>(99).unwrap();
    assert!(matches!(
        meter.working::<&str>(1),
        Err(DeltaError::Limit {
            axis: DeltaLimit::WorkingBytes,
            attempted: 101,
            ..
        })
    ));
    assert!(matches!(
        meter.working::<&str>(u64::MAX),
        Err(DeltaError::Allocation)
    ));
    assert!(matches!(
        meter.retain::<&str>(u64::MAX),
        Err(DeltaError::Allocation)
    ));
    assert_eq!(meter.retained(), 1);
    assert_eq!(meter.temporary_bytes(), 99);
    assert_eq!(meter.peak_working(), 100);
    drop(held);
    assert_eq!(meter.temporary_bytes(), 0);
}

#[test]
fn a_retained_ceiling_failure_does_not_change_temporary_or_peak_accounts() {
    let budget = DeltaOpenBudget {
        max_retained_bytes: 30,
        max_working_bytes: 100,
        ..DeltaOpenBudget::default()
    };
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    meter.retain::<&str>(30).unwrap();
    let held = meter.working::<&str>(40).unwrap();
    assert!(matches!(
        meter.retain::<&str>(1),
        Err(DeltaError::Limit {
            axis: DeltaLimit::RetainedBytes,
            limit: 30,
            attempted: 31
        })
    ));
    assert_eq!(meter.retained(), 30);
    assert_eq!(meter.temporary_bytes(), 40);
    assert_eq!(meter.peak_working(), 70);
    drop(held);
    assert_eq!(meter.temporary_bytes(), 0);
}

#[test]
fn source_precharges_count_members_and_raw_body_once_before_mutating_provenance() {
    let budget = DeltaOpenBudget {
        max_metadata_members: 2,
        max_source_bytes: 3,
        ..budget(200)
    };
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    meter.source::<&str>(1).unwrap();
    meter.source::<&str>(2).unwrap();
    assert_eq!(meter.metadata_members, 2);
    assert_eq!(meter.source, 3);
    assert_eq!(meter.retained(), 3 + 2 * 64);
    assert!(matches!(
        meter.source::<&str>(0),
        Err(DeltaError::Limit {
            axis: DeltaLimit::MetadataMembers,
            limit: 2,
            attempted: 3
        })
    ));
    assert_eq!(meter.metadata_members, 2);
    assert_eq!(meter.source, 3);
    assert_eq!(meter.retained(), 131);

    let held = meter.working::<&str>(69).unwrap();
    assert!(matches!(
        meter.source::<&str>(1),
        Err(DeltaError::Limit {
            axis: DeltaLimit::MetadataMembers,
            ..
        })
    ));
    drop(held);
    assert_eq!(meter.temporary_bytes(), 0);
}

#[test]
fn source_byte_or_joint_working_refusal_rolls_back_all_source_precharges() {
    for (source_limit, working_limit, axis) in [
        (0, 100, DeltaLimit::SourceBytes),
        (1, 64, DeltaLimit::WorkingBytes),
    ] {
        let budget = DeltaOpenBudget {
            max_source_bytes: source_limit,
            ..budget(working_limit)
        };
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        let error = meter.source::<&str>(1).unwrap_err();
        assert!(matches!(error, DeltaError::Limit { axis: actual, .. } if actual == axis));
        assert_eq!(meter.metadata_members, 0);
        assert_eq!(meter.source, 0);
        assert_eq!(meter.retained(), 0);
        assert_eq!(meter.temporary_bytes(), 0);
        assert_eq!(meter.peak_working(), 0);
    }
}

#[test]
fn zero_ceiling_admits_only_empty_scopes_and_no_captured_member() {
    let budget = DeltaOpenBudget {
        max_retained_bytes: 0,
        max_working_bytes: 0,
        max_metadata_members: 0,
        ..DeltaOpenBudget::default()
    };
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    meter.retain::<&str>(0).unwrap();
    let empty = meter.working::<&str>(0).unwrap();
    assert_eq!(meter.peak_working(), 0);
    assert!(matches!(
        meter.working::<&str>(1),
        Err(DeltaError::Limit {
            axis: DeltaLimit::WorkingBytes,
            ..
        })
    ));
    assert!(matches!(
        meter.source::<&str>(0),
        Err(DeltaError::Limit {
            axis: DeltaLimit::MetadataMembers,
            ..
        })
    ));
    drop(empty);
    assert_eq!(meter.temporary_bytes(), 0);
}

#[test]
fn new_checkpoint_ceilings_can_only_narrow_the_shipped_policy() {
    let default = DeltaOpenBudget::default();
    assert_eq!(default.max_checkpoint_bytes, 1024 * 1024);
    assert_eq!(default.max_checkpoint_parts, 32);
    assert_eq!(default.max_sidecars, 32);
    assert_eq!(default.max_metadata_members, 128);
    for enlarged in [
        DeltaOpenBudget {
            max_checkpoint_bytes: default.max_checkpoint_bytes + 1,
            ..default.clone()
        },
        DeltaOpenBudget {
            max_checkpoint_parts: default.max_checkpoint_parts + 1,
            ..default.clone()
        },
        DeltaOpenBudget {
            max_sidecars: default.max_sidecars + 1,
            ..default.clone()
        },
        DeltaOpenBudget {
            max_metadata_members: default.max_metadata_members + 1,
            ..default.clone()
        },
    ] {
        assert!(matches!(
            enlarged.validate::<&str>(),
            Err(DeltaError::InvalidBudget)
        ));
    }
}

struct CheckedInput<'a> {
    ledger: &'a WorkingLedger,
    temporary_at_check: Vec<u64>,
    fail_at: Option<usize>,
}
impl<'a> CheckedInput<'a> {
    fn new(ledger: &'a WorkingLedger) -> Self {
        Self {
            ledger,
            temporary_at_check: Vec::new(),
            fail_at: None,
        }
    }
}
impl DeltaInput for CheckedInput<'_> {
    type Error = &'static str;
    fn list_log(&mut self, _: DeltaListingLimits) -> Result<Vec<DeltaLogEntry>, Self::Error> {
        Err("JSON parsing cannot request a listing")
    }
    fn capture(&mut self, _: &str, _: usize) -> Result<Arc<[u8]>, Self::Error> {
        Err("JSON parsing cannot capture another source")
    }
    fn checkpoint(&mut self) -> Result<(), Self::Error> {
        let ordinal = self.temporary_at_check.len();
        self.temporary_at_check.push(self.ledger.temporary.get());
        if self.fail_at == Some(ordinal) {
            Err("original joint-parse stop")
        } else {
            Ok(())
        }
    }
}

fn statistics_json() -> Vec<u8> {
    // Real JSON with bounded whitespace makes lexical scratch dominate its
    // tree, so retaining lexical scratch into Value construction would fail.
    format!("{:>256}", r#"{"numRecords":3}"#).into_bytes()
}

#[test]
fn json_lexical_scratch_overlaps_outer_permits_and_drains_before_value_construction() {
    let raw = statistics_json();
    let lexical = raw.len() as u64 * 256;
    let exact = 19 + 37 + lexical;
    for (ceiling, succeeds) in [(exact, true), (exact - 1, false)] {
        let budget = budget(ceiling);
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        meter.retain::<&str>(19).unwrap();
        let physical = meter.working::<&str>(37).unwrap();
        let mut input = CheckedInput::new(&ledger);
        let result = crate::json::parse(&raw, "statistics JSON", &mut input, &mut meter);
        if succeeds {
            assert_eq!(result.unwrap()["numRecords"].as_u64(), Some(3));
            assert!(input.temporary_at_check.contains(&(37 + lexical)));
            assert_eq!(input.temporary_at_check.last(), Some(&37));
            assert_eq!(meter.peak_working(), exact);
            assert!(meter.retained() > 19);
        } else {
            assert!(matches!(
                result,
                Err(DeltaError::Limit {
                    axis: DeltaLimit::WorkingBytes,
                    attempted,
                    ..
                }) if attempted == exact
            ));
            // Refuse before lexical parsing or its first checkpoint runs.
            assert!(input.temporary_at_check.is_empty());
            assert_eq!(meter.retained(), 19);
            assert_eq!(meter.peak_working(), 56);
        }
        assert_eq!(meter.temporary_bytes(), 37);
        drop(physical);
        assert_eq!(meter.temporary_bytes(), 0);
    }
}

#[test]
fn json_value_ownership_checks_the_same_outer_scope_before_serde_construction() {
    // A number's tree allowance exceeds its one-byte lexical allowance.
    let raw = b"0";
    let exact = 19 + 37 + 2048;
    for (ceiling, succeeds) in [(exact, true), (exact - 1, false)] {
        let budget = budget(ceiling);
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        meter.retain::<&str>(19).unwrap();
        let physical = meter.working::<&str>(37).unwrap();
        let mut input = CheckedInput::new(&ledger);
        let result = crate::json::parse(raw, "real number", &mut input, &mut meter);
        if succeeds {
            assert_eq!(result.unwrap().as_u64(), Some(0));
            assert_eq!(meter.retained(), 19 + 2048);
            assert_eq!(meter.peak_working(), exact);
            assert_eq!(input.temporary_at_check.last(), Some(&37));
        } else {
            assert!(matches!(
                result,
                Err(DeltaError::Limit {
                    axis: DeltaLimit::WorkingBytes,
                    attempted,
                    ..
                }) if attempted == exact
            ));
            assert_eq!(meter.retained(), 19);
            // Every reached checkpoint was still in lexical preflight; the
            // pre-serde checkpoint occurs only after ownership admission.
            assert!(input.temporary_at_check.iter().all(|&n| n == 37 + 256));
        }
        assert_eq!(meter.temporary_bytes(), 37);
        drop(physical);
        assert_eq!(meter.temporary_bytes(), 0);
    }
}

#[test]
fn every_joint_json_checkpoint_preserves_its_error_and_releases_lexical_scope() {
    let raw = statistics_json();
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let physical = meter.working::<&str>(37).unwrap();
    let mut baseline = CheckedInput::new(&ledger);
    crate::json::parse(&raw, "statistics JSON", &mut baseline, &mut meter).unwrap();
    let checkpoints = baseline.temporary_at_check.len();
    assert!(checkpoints >= 4);
    assert_eq!(meter.temporary_bytes(), 37);
    drop(physical);
    assert_eq!(meter.temporary_bytes(), 0);
    for fail_at in 0..checkpoints {
        let ledger = WorkingLedger::new(&budget);
        let mut meter = Meter::new(&budget, &ledger);
        let physical = meter.working::<&str>(37).unwrap();
        let mut input = CheckedInput::new(&ledger);
        input.fail_at = Some(fail_at);
        let error =
            crate::json::parse(&raw, "statistics JSON", &mut input, &mut meter).unwrap_err();
        assert_eq!(
            error.into_input_error().unwrap(),
            "original joint-parse stop"
        );
        assert_eq!(meter.temporary_bytes(), 37);
        drop(physical);
        assert_eq!(meter.temporary_bytes(), 0);
    }
}

#[test]
fn malformed_json_drops_only_its_temporary_scope() {
    let budget = DeltaOpenBudget::default();
    let ledger = WorkingLedger::new(&budget);
    let mut meter = Meter::new(&budget, &ledger);
    let physical = meter.working::<&str>(37).unwrap();
    let mut input = CheckedInput::new(&ledger);
    assert!(matches!(
        crate::json::parse(b"{", "broken JSON", &mut input, &mut meter),
        Err(DeltaError::Json { .. })
    ));
    assert_eq!(meter.temporary_bytes(), 37);
    assert_eq!(meter.retained(), 0);
    drop(physical);
    assert_eq!(meter.temporary_bytes(), 0);
}
