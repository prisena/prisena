//! Source-only unit drafts for controls/declarations, NOT native source proof.
use super::*;
use prisena_capture::{CaptureLimits, ResourceDelta};
use prisena_hudi::timeline::TimelineProfile;
use std::cell::Cell;

fn runtime(high: u64) -> CaptureRuntime {
    CaptureRuntime::new(
        "mor-unit-controls",
        CaptureLimits {
            retained_bytes: 1,
            accounted_high_water_bytes: high,
            metadata_source_read_bytes: 1,
            witnessed_subjects: 1,
            provider_paths: 1,
            opaque_handles: 1,
            deadline_millis: 60_000,
            max_blocking_tasks: 1,
            max_open_subjects: 1,
        },
    )
    .unwrap()
}
fn witness(n: u64) -> LocalSourceWitness {
    LocalSourceWitness {
        device: 1,
        inode: n,
        length: n,
        modified_seconds: 2,
        modified_nanoseconds: 3,
        changed_seconds: 4,
        changed_nanoseconds: 5,
    }
}
fn tree(paths: &[&str]) -> Tree {
    // Plain private Tree values exercise matching only; none is SDK authority.
    let mut tree = Tree::new().unwrap();
    for (n, path) in paths.iter().enumerate() {
        tree.physical.push(PhysicalEvidence {
            relative: (*path).into(),
            kind: LocalSourceEntryKind::File,
            witness: witness(n as u64 + 1),
        });
    }
    tree
}
fn timeline(names: &[&str]) -> ActiveTimeline {
    let entries = names
        .iter()
        .enumerate()
        .map(|(ordinal, name)| timeline_capture::Entry {
            ordinal,
            name: (*name).into(),
            kind: LocalSourceEntryKind::File,
            witness: witness(ordinal as u64 + 1),
            canonical: true,
            completed: name.ends_with(".deltacommit"),
            payload: None,
        })
        .collect();
    ActiveTimeline {
        scope: timeline_capture::Scope::Captured,
        profile: Some(TimelineProfile::Table6Layout1),
        directory: ".hoodie",
        namespace_witness: None,
        entries,
        payload_bytes: 0,
        payloads: 0,
        digest: [0; 32],
    }
}
#[test]
fn actual_native_arena_constructors_fit_prior_layout_without_growth_and_keep_original_c() {
    let quote = native_quote().unwrap();
    let runtime = runtime(quote);
    assert_eq!(runtime.progress().working_bytes, 0);
    // Issue the real original C before observing this native component.
    // Issuance's cold Runtime controls are outside this component measurement,
    // not prewarmed or qualified here. The same reservation moves into Arenas;
    // no second allowance is created.
    let original = runtime
        .reserve(ResourceDelta::default().working_bytes(quote))
        .unwrap();
    assert!(original.belongs_to(&runtime));
    let ((value, requests), peak, growth) = crate::test_alloc::measure(|| {
        let value = construct_arenas("12345678901234567890123456789012", original);
        (value, crate::test_alloc::requests())
    });
    let value = value.unwrap();
    assert_eq!(requests, 3, "origins Vec, held Vec and latest String only");
    assert!(value._original.belongs_to(&runtime));
    assert_eq!(value.origins.capacity(), MAX_GROUPS);
    assert_eq!(value.held.capacity(), MAX_HELD);
    assert_eq!(value.latest.len(), 32);
    assert!(peak as u64 <= quote);
    assert_eq!(growth, 0);
    assert_eq!(runtime.progress().working_bytes, quote);
    drop(value);
    assert_eq!(runtime.progress().working_bytes, 0);
}
#[test]
fn one_less_original_c_refuses_before_any_native_arena_can_escape() {
    let quote = native_quote().unwrap();
    let runtime = runtime(quote - 1);
    assert!(arenas(&runtime, "1").is_err());
    assert_eq!(runtime.progress().working_bytes, 0);
    for input in ["", "a", "123456789012345678901234567890123"] {
        assert!(arenas(&runtime, input).is_err());
        assert_eq!(runtime.progress().working_bytes, 0);
    }
}
#[test]
fn each_native_allocation_failure_drops_partial_arrays_before_original_c() {
    let quote = native_quote().unwrap();
    for fail in 1..=3 {
        let runtime = runtime(quote);
        // Inject only native constructors after their real original C was
        // issued. Measuring arenas() itself first hits macOS's cold Notify
        // mutex Box in CaptureRuntime::reserve and aborts before Vec admission.
        let original = runtime
            .reserve(ResourceDelta::default().working_bytes(quote))
            .unwrap();
        assert!(original.belongs_to(&runtime));
        assert_eq!(runtime.progress().working_bytes, quote);
        let ((result, requests), peak, growth) =
            crate::test_alloc::measure_with_failure(fail, || {
                let result = construct_arenas("1", original);
                (result, crate::test_alloc::requests())
            });
        let error = result.err().expect("each native request must be fallible");
        // Shared reserve() keeps its original COW capture error/diagnostic;
        // String reservation keeps the original MOR error. Neither is remapped.
        let expected = if fail < 3 {
            super::super::budget()
        } else {
            budget()
        };
        assert_eq!(error.code, expected.code);
        assert_eq!(error.subject, expected.subject);
        assert_eq!(error.diagnostic(), expected.diagnostic());
        // The observer fails once. The original fixed ASCII code/subject use
        // two Strings, plus one public diagnostic String for shared reserve().
        // No later native constructor, recovery buffer or SDK control occurs.
        assert_eq!(requests, fail + if fail < 3 { 3 } else { 2 });
        let progress = runtime.progress();
        assert_eq!(progress.working_bytes, 0);
        assert_eq!(progress.outstanding_reservations, 0);
        assert_eq!(growth, 0);
        assert!(peak as u64 <= quote + crate::error_working_quote());
    }
}
#[test]
fn original_error_and_work_cap_are_not_reset_by_declaration_or_file_loops() {
    let mut work = Work {
        used: SEMANTIC_WORK - 2,
    };
    let calls = Cell::new(0);
    work.charge(2, &mut || {
        calls.set(calls.get() + 1);
        Ok(())
    })
    .unwrap();
    assert_eq!(work.remaining(), 0);
    assert!(
        work.charge(1, &mut || {
            calls.set(calls.get() + 1);
            Ok(())
        })
        .is_err()
    );
    assert_eq!(calls.get(), 1);
    let original = AdapterFailure::new("originalFailure", "native-mor");
    let ptr = original.code.as_ptr();
    let mut original = Some(original);
    let mut work = Work { used: 0 };
    let returned = work
        .charge(1, &mut || Err(original.take().unwrap()))
        .unwrap_err();
    assert_eq!(returned.code.as_ptr(), ptr);
    assert_eq!(returned.subject, "native-mor");
}
#[test]
fn original_callback_error_survives_json_bridge_without_clone_or_source_excerpt() {
    for json in [false, true] {
        let original = AdapterFailure::new("originalFailure", "native-mor");
        let ptr = original.code.as_ptr();
        let error = if json {
            prisena_hudi::commit::Error::Json(prisena_json::JsonError::Interrupted(original))
        } else {
            prisena_hudi::commit::Error::Interrupted(original)
        };
        let returned = declaration_failure(error);
        assert_eq!(returned.code.as_ptr(), ptr);
    }
}
#[test]
fn completed_positive_state_wins_over_its_retained_pending_markers_without_history_fallback() {
    let active = timeline(&[
        "100.deltacommit.requested",
        "200.deltacommit.inflight",
        "200.deltacommit",
        "100.deltacommit",
    ]);
    let (names, latest) = completed(&active, &mut Work { used: 0 }, &mut || Ok(())).unwrap();
    let TimelineNameDeclaration::Instant(v) = names.entries()[latest].declaration() else {
        panic!("actual completed declaration")
    };
    assert_eq!(v.requested().as_str(), "200");
    for names in [
        vec!["100.deltacommit.inflight"],
        vec!["100.deltacommit", "150.deltacommit.inflight"],
        vec!["100.deltacommit", "999.rollback"],
        vec!["100.deltacommit", "999.replacecommit"],
    ] {
        assert!(completed(&timeline(&names), &mut Work { used: 0 }, &mut || Ok(())).is_err());
    }
}
#[test]
fn basename_and_complete_physical_lookup_reuse_the_frozen_profile_without_a_provider() {
    let tree = tree(&[
        "p/f_0-0-1_100.parquet",
        "p/.f_100.log.2_0-0-1",
        "p/.f_100.log.10_0-0-1",
    ]);
    let mut w = Work { used: 0 };
    assert_eq!(
        lookup(&tree, "p/.f_100.log.10_0-0-1", &mut w, &mut || Ok(())).unwrap(),
        2
    );
    for (path, kind) in [
        ("p/f_0-0-1_100.parquet", WrittenMemberKind::Base),
        ("p/.f_100.log.10_0-0-1", WrittenMemberKind::Log),
    ] {
        let (partition, member) = named(path, &mut w, &mut || Ok(())).unwrap();
        assert_eq!(partition, "p");
        assert_eq!(member.kind, kind);
        assert_eq!(member.base_instant, "100");
    }
    for path in [
        "p/.f_100.log.01_0-0-1",
        "p/g_invalid.parquet",
        "p/unknown.bin",
    ] {
        assert!(named(path, &mut w, &mut || Ok(())).is_err());
    }
}
#[test]
fn component_c_quote_uses_current_exact_layouts_and_keeps_sdk_and_publish_costs_separate() {
    let total = high_water_quote().unwrap();
    assert!(total >= super::super::builder_quote().unwrap() + native_quote().unwrap());
    const { assert!(MAX_HELD <= super::super::MAX_SELECTED) };
    assert_eq!(MAX_GROUPS + MAX_LOGS, MAX_HELD);
    let runtime = runtime(total);
    let grant = runtime
        .reserve(ResourceDelta::default().working_bytes(total))
        .unwrap();
    assert_eq!(runtime.progress().working_bytes, total);
    drop(grant);
    assert_eq!(runtime.progress().working_bytes, 0);
}

// Observe actual payload destruction against the real CaptureRuntime ledger.
// No assertion runs in Drop: an ordering regression during unwind is recorded
// and asserted only after catch_unwind, rather than causing a double panic.
struct PayloadDrop<'a, T> {
    payload: Option<T>,
    runtime: &'a CaptureRuntime,
    expected: &'a Cell<u64>,
    violations: &'a Cell<usize>,
    dropped: &'a Cell<u8>,
    bit: u8,
}
impl<T> Drop for PayloadDrop<'_, T> {
    fn drop(&mut self) {
        drop(self.payload.take());
        if self.runtime.progress().working_bytes != self.expected.get() {
            self.violations.set(self.violations.get() + 1);
        }
        self.dropped.set(self.dropped.get() | self.bit);
    }
}
#[test]
fn failure_and_cancel_prefixes_destroy_actual_tree_and_arenas_before_refunding_original_c() {
    let tree_quote = super::super::builder_quote().unwrap();
    let total = tree_quote + native_quote().unwrap();
    for canceled in [false, true] {
        for prefix in 0..3 {
            let runtime = runtime(total);
            let expected = Cell::new(tree_quote);
            let violations = Cell::new(0);
            let dropped = Cell::new(0);
            let mut original = Some(if canceled {
                AdapterFailure::canceled()
            } else {
                AdapterFailure::new("trustedFailure", "mor-drop-prefix")
            });
            let original_code = original.as_ref().unwrap().code.as_ptr();
            let result = (|| -> Result<(), AdapterFailure> {
                // Same earlier original owner and immediate, infallible moves
                // as production capture; this is not merely a final-zero check.
                let mut working = MorWorking {
                    _tree: None,
                    _native: None,
                };
                let (tree, tree_original) = begin(&runtime)?;
                working._tree = Some(tree_original);
                let _tree_payload = PayloadDrop {
                    payload: Some(tree),
                    runtime: &runtime,
                    expected: &expected,
                    violations: &violations,
                    dropped: &dropped,
                    bit: 1,
                };
                if prefix == 0 {
                    return Err(original.take().unwrap());
                }
                let Arenas {
                    origins,
                    held,
                    latest,
                    _original: native_original,
                } = arenas(&runtime, "100")?;
                working._native = Some(native_original);
                expected.set(total);
                let _arena_payload = PayloadDrop {
                    payload: Some((origins, held, latest)),
                    runtime: &runtime,
                    expected: &expected,
                    violations: &violations,
                    dropped: &dropped,
                    bit: 2,
                };
                if prefix == 1 {
                    return Err(original.take().unwrap());
                }
                Work { used: 0 }.charge(1, &mut || Err(original.take().unwrap()))?;
                Ok(())
            })();
            assert_eq!(result.unwrap_err().code.as_ptr(), original_code);
            assert_eq!(dropped.get(), if prefix == 0 { 1 } else { 3 });
            assert_eq!(violations.get(), 0);
            assert_eq!(runtime.progress().working_bytes, 0);
        }
    }
}
#[test]
fn unwinding_prefixes_destroy_actual_payloads_while_both_original_guards_remain_live() {
    let tree_quote = super::super::builder_quote().unwrap();
    let total = tree_quote + native_quote().unwrap();
    for after_native in [false, true] {
        let runtime = runtime(total);
        let expected = Cell::new(tree_quote);
        let violations = Cell::new(0);
        let dropped = Cell::new(0);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut working = MorWorking {
                _tree: None,
                _native: None,
            };
            let (tree, tree_original) = begin(&runtime).unwrap();
            working._tree = Some(tree_original);
            let _tree_payload = PayloadDrop {
                payload: Some(tree),
                runtime: &runtime,
                expected: &expected,
                violations: &violations,
                dropped: &dropped,
                bit: 1,
            };
            if !after_native {
                panic!("trusted tree-prefix unwind");
            }
            let Arenas {
                origins,
                held,
                latest,
                _original: native_original,
            } = arenas(&runtime, "100").unwrap();
            working._native = Some(native_original);
            expected.set(total);
            let _arena_payload = PayloadDrop {
                payload: Some((origins, held, latest)),
                runtime: &runtime,
                expected: &expected,
                violations: &violations,
                dropped: &dropped,
                bit: 2,
            };
            panic!("trusted arena-prefix unwind");
        }));
        assert!(result.is_err());
        assert_eq!(dropped.get(), if after_native { 3 } else { 1 });
        assert_eq!(violations.get(), 0);
        assert_eq!(runtime.progress().working_bytes, 0);
    }
}
