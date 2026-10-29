//! Source-only OWNERSHIP drafts: real Mor payloads, original CaptureRuntime and
//! actual generic covered Session admission. No test fabricates a native source,
//! FrozenTableInput, Job, HudiSession, snapshot or row authorization.
use super::*;
use prisena_capture::{CaptureLimits, ResourceDelta, RetainedAudit};
use prisena_format_worker_runtime::AdapterReadPolicy;
use prisena_plugin_sdk::{
    session_admission::SessionAdmission,
    session_store::{CoveredSession, SessionStore},
};
use std::{mem::size_of, sync::Arc};
const MIB: u64 = 1024 * 1024;
fn policy() -> AdapterReadPolicy {
    AdapterReadPolicy {
        session_retained_mib: 2,
        process_retained_mib: 4,
        process_sessions: 2,
        open_deadline_seconds: 30,
        evidence_window_rows: 100,
    }
}
fn runtime() -> CaptureRuntime {
    CaptureRuntime::new(
        "mor-open-owner-unit",
        CaptureLimits {
            retained_bytes: 2 * MIB,
            accounted_high_water_bytes: high_water_quote().unwrap() + 2 * MIB,
            metadata_source_read_bytes: 1,
            witnessed_subjects: 1,
            provider_paths: 1,
            opaque_handles: 1,
            deadline_millis: 30_000,
            max_blocking_tasks: 1,
            max_open_subjects: 1,
        },
    )
    .unwrap()
}
fn native(runtime: &CaptureRuntime) -> CapturedSources {
    from_mor(mor::ownership_fixture(runtime).unwrap())
}
fn meta() -> CowScope {
    CowScope::MetadataOnly {
        reason: "unit declarations only",
        observed_digest: None,
    }
}
// Actual source candidate payloads are the fields. The final ZST is a probe
// after their real destructors; no payload/credit stand-in is measured.
struct Payloads {
    cow: CowScope,
    mor: Option<FrozenMorCandidate>,
    _after_payloads: crate::drop_observers::AfterPayloads,
}
#[test]
fn ordinary_open_source_component_is_maximum_of_disjoint_cow_and_mor_paths() {
    assert_eq!(
        high_water_quote().unwrap(),
        cow_capture::high_water_quote()
            .unwrap()
            .max(mor::high_water_quote().unwrap())
    );
}
#[test]
fn actual_mor_payload_fields_drop_while_original_construction_c_is_still_paid() {
    let runtime = runtime();
    let admission = Arc::new(SessionAdmission::default());
    crate::drop_observers::start();
    crate::drop_observers::actual_open(&runtime, &admission, policy());
    let captured = native(&runtime);
    let paid = runtime.progress().working_bytes;
    assert!(paid > 0);
    assert!(captured.mor.as_ref().unwrap().heap_bytes().unwrap() > 0);
    drop(captured);
    let events = crate::drop_observers::finish();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].stage, crate::drop_observers::Stage::Construction);
    assert_eq!(events[0].working, paid);
    assert_eq!(runtime.progress().working_bytes, 0);
}
#[test]
fn actual_payload_and_original_c_guard_drop_order_survives_error_and_unwind() {
    for panic in [false, true] {
        let runtime = runtime();
        let admission = Arc::new(SessionAdmission::default());
        crate::drop_observers::start();
        crate::drop_observers::actual_open(&runtime, &admission, policy());
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _captured = native(&runtime);
            if panic {
                panic!("ownership unwind draft");
            }
            Err::<(), _>(prisena_format_worker_runtime::AdapterFailure::canceled())
        }));
        if panic {
            assert!(result.is_err());
        } else {
            assert_eq!(result.unwrap().unwrap_err().code, "canceled");
        }
        let events = crate::drop_observers::finish();
        assert_eq!(events.len(), 1);
        assert!(events[0].working > 0);
        assert_eq!(runtime.progress().working_bytes, 0);
    }
}
#[test]
fn independent_mor_heap_is_added_to_existing_cow_family_without_double_shell() {
    let runtime = runtime();
    let captured = native(&runtime);
    let mor = captured.mor.as_ref().unwrap();
    let bytes = mor.heap_bytes().unwrap();
    assert_eq!(captured_heap(&captured.cow, Some(mor)), Some(bytes));
    assert_eq!(captured_heap(&meta(), None), Some(0));
    // HudiSession's actual size_of<Self> audits every inline shell once; this
    // helper reports only real Vec/String capacities of the retained families.
    assert!(bytes >= mor.physical.capacity() * size_of::<cow_capture::PhysicalEvidence>());
}
#[test]
fn owned_mor_candidate_payload_never_constructs_a_cow_base_recipe() {
    let runtime = runtime();
    let captured = native(&runtime);
    let candidate = captured.mor.as_ref().unwrap();
    assert!(!candidate.physical.is_empty());
    // Candidate capture never manufactures a COW recipe. The actual Query
    // binder must choose its full MOR path; any later admission error aborts.
    assert!(matches!(captured.cow, CowScope::MetadataOnly { .. }));
}

#[test]
fn real_sdk_covered_last_alias_keeps_actual_payload_under_its_original_admission() {
    let runtime = runtime();
    let admission = Arc::new(SessionAdmission::default());
    let baseline = admission.retained_headroom(policy()).unwrap();
    let store = SessionStore::<CoveredSession<Payloads>>::new(admission.clone());
    crate::drop_observers::start();
    crate::drop_observers::actual_open(&runtime, &admission, policy());
    let captured = native(&runtime);
    let payload = Payloads {
        cow: captured.cow,
        mor: captured.mor,
        _after_payloads: captured._after_payloads.into_session(),
    };
    let audit = RetainedAudit {
        retained_bytes: (size_of::<Payloads>()
            + captured_heap(&payload.cow, payload.mor.as_ref()).unwrap())
            as u64,
        ..RetainedAudit::default()
    };
    runtime
        .reserve(ResourceDelta::default().retained_bytes(audit.retained_bytes))
        .unwrap()
        .commit()
        .unwrap();
    let publication = store
        .prepare_covered(&runtime, "mor-unit", "window", audit, policy(), payload)
        .unwrap();
    let audit = publication.retained_audit(audit).unwrap();
    drop(captured.working);
    assert_eq!(runtime.progress().working_bytes, 0);
    runtime.seal(audit).unwrap();
    store.publish_covered(publication).unwrap();
    let last = store.get("mor-unit", "unit").unwrap();
    store.release_session("mor-unit");
    assert!(admission.retained_headroom(policy()).unwrap() < baseline);
    drop(last);
    let events = crate::drop_observers::finish();
    assert_eq!(
        events.len(),
        1,
        "the original after-payload probe moves to Session; no phantom Construction event remains"
    );
    let event = events
        .iter()
        .find(|e| e.stage == crate::drop_observers::Stage::Session)
        .unwrap();
    assert_eq!(event.working, 0);
    assert!(event.retained > 0);
    assert!(
        event.admission_headroom.unwrap() < baseline,
        "real global bill is present AFTER actual payload destructors, before CoveredSession token Drop"
    );
    assert_eq!(admission.retained_headroom(policy()).unwrap(), baseline);
}
#[test]
fn real_sdk_unpublished_failure_drops_payload_before_working_and_admission_guards() {
    let runtime = runtime();
    let admission = Arc::new(SessionAdmission::default());
    let baseline = admission.retained_headroom(policy()).unwrap();
    let store = SessionStore::<CoveredSession<Payloads>>::new(admission.clone());
    crate::drop_observers::start();
    crate::drop_observers::actual_open(&runtime, &admission, policy());
    let captured = native(&runtime);
    let payload = Payloads {
        cow: captured.cow,
        mor: captured.mor,
        _after_payloads: captured._after_payloads.into_session(),
    };
    let audit = RetainedAudit {
        retained_bytes: (size_of::<Payloads>()
            + captured_heap(&payload.cow, payload.mor.as_ref()).unwrap())
            as u64,
        ..RetainedAudit::default()
    };
    runtime
        .reserve(ResourceDelta::default().retained_bytes(audit.retained_bytes))
        .unwrap()
        .commit()
        .unwrap();
    let publication = store
        .prepare_covered(
            &runtime,
            "mor-unpublished",
            "window",
            audit,
            policy(),
            payload,
        )
        .unwrap();
    drop(publication);
    let events = crate::drop_observers::finish();
    let event = events
        .iter()
        .find(|e| e.stage == crate::drop_observers::Stage::Session)
        .unwrap();
    assert!(event.working > 0);
    assert!(event.admission_headroom.unwrap() < baseline);
    drop(captured.working);
    assert_eq!(runtime.progress().working_bytes, 0);
    assert_eq!(admission.retained_headroom(policy()).unwrap(), baseline);
}
#[test]
fn candidate_revision_has_distinct_truthful_domain_and_never_changes_the_cow_none_path() {
    let runtime = runtime();
    let captured = native(&runtime);
    let timeline = crate::timeline_capture::ActiveTimeline {
        scope: crate::timeline_capture::Scope::Captured,
        profile: Some(prisena_hudi::timeline::TimelineProfile::Table6Layout1),
        directory: ".hoodie",
        namespace_witness: None,
        entries: Vec::new(),
        payload_bytes: 0,
        payloads: 0,
        digest: [9; 32],
    };
    let mor = crate::metadata_revision(
        "properties",
        &timeline,
        &captured.cow,
        captured.mor.as_ref(),
    );
    let old = crate::metadata_revision("properties", &timeline, &captured.cow, None);
    assert!(mor.starts_with("hudi-mor-candidate-sha256:"));
    assert!(old.starts_with("hudi-metadata-sha256:"));
    assert_ne!(mor, old);
    assert_eq!(mor.len(), "hudi-mor-candidate-sha256:".len() + 64);
    assert!(mor.len() <= 96);
}
#[test]
fn mor_document_keeps_candidate_evidence_and_offers_separate_rows_without_inventing_columns() {
    let bytes = b"hoodie.table.type=MERGE_ON_READ\n";
    let properties =
        prisena_hudi::inspect_properties(bytes, &Default::default(), || Ok::<_, ()>(())).unwrap();
    let overview = prisena_model::document::DocumentOverviewV1 {
        session_id: "unit".into(),
        source_name: "unit".into(),
        source_path: "/unit".into(),
        source_revision: "hudi-mor-candidate-sha256:unit".into(),
        file_size: None,
        modified_at: None,
        warnings: vec![crate::FROZEN.into()],
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: None,
    };
    // Pure Document projection inputs, not a fabricated source/held member or
    // permission token. Ordinary Open derives this affordance from real origins;
    // the common row binder independently admits all source/schema/P/W gates.
    for has_bases in [false, true] {
        let mut document = crate::document::open(&properties, bytes, &overview);
        let pages = document.pages.len();
        let outlines = document.outline.len();
        crate::document::append_mor(&mut document, has_bases, || Ok(())).unwrap();
        assert_eq!(
            (document.pages.len(), document.outline.len()),
            (pages, outlines)
        );
        let rows = document
            .pages
            .iter()
            .flat_map(|p| &p.blocks)
            .filter(|b| matches!(b, prisena_model::document::Block::Rows { .. }))
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), usize::from(has_bases));
        for row in rows {
            assert!(matches!(
                row,
                prisena_model::document::Block::Rows {
                    columns_hint: None,
                    provenance: None,
                    ..
                }
            ));
        }
        assert!(document.pages[0].blocks.iter().any(|b| matches!(b,
            prisena_model::document::Block::KeyValues { rows, .. } if rows.iter().any(|row|
                row.label == "Snapshot" && matches!(row.value, prisena_model::document::Value::Absent { .. })
            )
        )));
        assert!(document.pages[0].blocks.iter().any(|b| matches!(b,
            prisena_model::document::Block::Warnings { items, scope, .. }
                if items == &overview.warnings && scope.as_deref() == Some("Open Attempt")
        )));
    }
}

/// These are declaration/allocator unit drafts, not actual source/Open tests.
/// The adjacent hosted draft uses the real existing generated factory path.
#[test]
fn only_exact_declared_v6_layout1_mor_selects_candidate_without_heap_or_source() {
    let cases: &[(&[u8], bool)] = &[
        (b"hoodie.table.version=6\nhoodie.timeline.layout.version=1\nhoodie.table.type=MERGE_ON_READ\n", true),
        (b"hoodie.table.version=8\nhoodie.timeline.layout.version=2\nhoodie.table.type=MERGE_ON_READ\n", false),
        (b"hoodie.table.version=9\nhoodie.timeline.layout.version=2\nhoodie.table.type=MERGE_ON_READ\n", false),
        (b"hoodie.table.version=6\nhoodie.timeline.layout.version=2\nhoodie.table.type=MERGE_ON_READ\n", false),
        (b"hoodie.table.version=7\nhoodie.timeline.layout.version=1\nhoodie.table.type=MERGE_ON_READ\n", false),
        (b"hoodie.timeline.layout.version=2\nhoodie.table.type=MERGE_ON_READ\n", false),
        (b"hoodie.table.version=6\nhoodie.table.type=MERGE_ON_READ\n", false),
        (b"hoodie.table.version=6\nhoodie.timeline.layout.version=1\n", false),
        (b"hoodie.table.version=6\nhoodie.timeline.layout.version=1\nhoodie.table.type=COPY_ON_WRITE\n", false),
        (b"hoodie.table.version=6\nhoodie.table.version=8\nhoodie.timeline.layout.version=1\nhoodie.table.type=MERGE_ON_READ\n", false),
        (b"hoodie.table.version=8\nhoodie.table.version=6\nhoodie.timeline.layout.version=1\nhoodie.table.type=MERGE_ON_READ\n", true),
        (b"hoodie.table.version=6\nhoodie.timeline.layout.version=1\nhoodie.table.ty\\u0070e=MERGE_ON_READ\n", true),
    ];
    for &(bytes, expected) in cases {
        let inspection =
            prisena_hudi::inspect_properties(bytes, &Default::default(), || Ok::<_, ()>(()))
                .unwrap();
        let (actual, peak, reallocations) =
            crate::test_alloc::measure(|| eligible_mor(&inspection));
        assert_eq!(actual, expected);
        assert_eq!((peak, reallocations), (0, 0));
    }
}
