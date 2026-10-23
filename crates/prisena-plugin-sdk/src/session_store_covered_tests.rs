//! Ownership/accounting cases, separate from actual submitted-Job acceptance.
use super::*;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

const MIB: u64 = 1024 * 1024;

fn policy(slots: u64) -> AdapterReadPolicy {
    AdapterReadPolicy {
        session_retained_mib: 1,
        process_retained_mib: 2,
        process_sessions: slots,
        open_deadline_seconds: 30,
        evidence_window_rows: 100,
    }
}
fn capture(retained_bytes: u64) -> CaptureRuntime {
    let capture = CaptureRuntime::new(
        "covered-session-test",
        prisena_capture::CaptureLimits {
            retained_bytes,
            accounted_high_water_bytes: retained_bytes + MIB,
            metadata_source_read_bytes: MIB,
            witnessed_subjects: 100,
            provider_paths: 100,
            opaque_handles: 100,
            deadline_millis: 30_000,
            max_blocking_tasks: 1,
            max_open_subjects: 1,
        },
    )
    .unwrap();
    // Initialize the existing epoch/capture lock outside isolated layout probes.
    capture.progress();
    capture
}
fn payload<S>() -> RetainedAudit {
    RetainedAudit {
        retained_bytes: size_of::<S>() as u64,
        ..RetainedAudit::default()
    }
}
fn prepare<S>(
    store: &SessionStore<CoveredSession<S>>,
    id: &str,
    window: &str,
    slots: u64,
    value: S,
) -> (CaptureRuntime, CoveredSessionPublication<S>) {
    let capture = capture(MIB);
    let audit = payload::<S>();
    capture
        .reserve(ResourceDelta::default().retained_bytes(audit.retained_bytes))
        .unwrap()
        .commit()
        .unwrap();
    let publication = store
        .prepare_covered(&capture, id, window, audit, policy(slots), value)
        .unwrap();
    let measured = publication.retained_audit(audit).unwrap();
    capture.seal(measured).unwrap();
    (capture, publication)
}
fn owner(kind: OwnerKind, window: &str, id: &str) -> OwnerReference {
    OwnerReference {
        kind: kind as i32,
        window_id: Some(window.into()),
        owner_id: Some(id.into()),
    }
}

#[test]
fn covered_lookup_removal_keeps_one_original_bill_through_last_arc() {
    let admission = Arc::new(SessionAdmission::default());
    let store = SessionStore::new(admission.clone());
    let (_, publication) = prepare(&store, "held", "window", 1, 42_u64);
    let bill = publication.admitted_audit.retained_bytes;
    store.publish_covered(publication).unwrap();
    let first = store.owned("held", Some("window"), "read").unwrap();
    let second = first.clone();
    assert_eq!(**first, 42);
    store.release_session("held");
    store.release_session("held");
    admission.release("held");
    assert!(store.get("held", "read").is_err());
    assert_eq!(store.retained_headroom(policy(1)).unwrap(), 2 * MIB - bill);
    assert_eq!(
        admission.reserve("next", 1, policy(1)).err().unwrap().code,
        "workerSessionLimit"
    );
    drop(first);
    assert_eq!(store.retained_headroom(policy(1)).unwrap(), 2 * MIB - bill);
    drop(second);
    assert_eq!(store.retained_headroom(policy(1)).unwrap(), 2 * MIB);
    drop(admission.reserve("next", 1, policy(1)).unwrap());
}

#[test]
fn covered_process_release_is_window_scoped_and_legacy_mode_remains_compatible() {
    let admission = Arc::new(SessionAdmission::default());
    let legacy = SessionStore::new(admission.clone());
    legacy.publish("legacy", "a", 100, policy(4), ()).unwrap();
    let store = SessionStore::new(admission.clone());
    let (_, a) = prepare(&store, "owned-a", "a", 4, ());
    let (_, b) = prepare(&store, "owned-b", "b", 4, ());
    let a_bill = a.admitted_audit.retained_bytes;
    let b_bill = b.admitted_audit.retained_bytes;
    store.publish_covered(a).unwrap();
    store.publish_covered(b).unwrap();
    let held = store.get("owned-a", "projection").unwrap();
    store.release_owner(&owner(OwnerKind::Process, "a", "a"));
    store.release_owner(&owner(OwnerKind::Process, "a", "a"));
    legacy.release_owner(&owner(OwnerKind::Process, "a", "a"));
    assert!(store.get("owned-a", "read").is_err());
    assert!(store.owned("owned-b", Some("b"), "read").is_ok());
    assert!(store.owned("owned-b", Some("a"), "read").is_err());
    assert_eq!(
        store.retained_headroom(policy(4)).unwrap(),
        2 * MIB - a_bill - b_bill
    );
    drop(held);
    assert_eq!(
        store.retained_headroom(policy(4)).unwrap(),
        2 * MIB - b_bill
    );
    store.release_owner(&owner(OwnerKind::Session, "b", "owned-b"));
    assert_eq!(store.retained_headroom(policy(4)).unwrap(), 2 * MIB);
}

#[test]
fn duplicate_refusal_abandoned_publication_and_wrong_store_return_original_bill() {
    let admission = Arc::new(SessionAdmission::default());
    let store = SessionStore::new(admission.clone());
    let (_, held) = prepare(&store, "id", "w", 2, ());
    let bill = held.admitted_audit.retained_bytes;
    let refusal = store
        .prepare_covered(&capture(MIB), "id", "w", payload::<()>(), policy(2), ())
        .err()
        .unwrap();
    assert!(
        matches!(refusal, CoveredSessionError::Admission(ref e) if e.code == "duplicateSession")
    );
    assert_eq!(
        admission.retained_headroom(policy(2)).unwrap(),
        2 * MIB - bill
    );
    drop(held);
    assert_eq!(admission.retained_headroom(policy(2)).unwrap(), 2 * MIB);
    let (_, publication) = prepare(&store, "other", "w", 2, ());
    let unrelated = SessionStore::new(Arc::new(SessionAdmission::default()));
    assert_eq!(
        unrelated.publish_covered(publication).err().unwrap().code,
        "sessionAdmissionMismatch"
    );
    assert_eq!(admission.retained_headroom(policy(2)).unwrap(), 2 * MIB);
}

#[test]
fn final_audit_remeasures_payload_and_all_actual_prepared_key_capacities() {
    let admission = Arc::new(SessionAdmission::default());
    let store = SessionStore::new(admission.clone());
    let (_, publication) = prepare(&store, "session-1234567890", "window-long", 1, 11_u64);
    let expected = arc_layout::<CoveredSession<u64>>().unwrap() as u64
        + (3 * "session-1234567890".len() + "window-long".len()) as u64;
    assert_eq!(publication.admitted_audit.retained_bytes, expected);
    let mut changed = payload::<u64>();
    changed.retained_bytes += 1;
    assert_eq!(
        publication.retained_audit(changed).err().unwrap().code,
        "sessionRetentionAuditMismatch"
    );
    drop(publication);
    assert_eq!(admission.retained_headroom(policy(1)).unwrap(), 2 * MIB);
    assert!(covered_storage::<()>(usize::MAX, 1, 1, 1).is_err());
    assert!(
        add_storage(
            RetainedAudit {
                retained_bytes: u64::MAX,
                ..RetainedAudit::default()
            },
            1
        )
        .is_err()
    );
}

#[test]
fn one_less_original_capture_refuses_before_new_strings_arc_or_process_reserve() {
    let admission = Arc::new(SessionAdmission::default());
    admission.retained_headroom(policy(1)).unwrap();
    let store = SessionStore::new(admission.clone());
    let storage = covered_storage::<()>(2, 1, 2, 2).unwrap();
    let capture = capture(storage - 1);
    let (refused, stats) = crate::funding_test_alloc::measure(|| {
        store.prepare_covered(&capture, "id", "w", payload::<()>(), policy(1), ())
    });
    assert!(matches!(
        refused,
        Err(CoveredSessionError::Capture(
            CaptureFailure::LimitExceeded { .. }
        ))
    ));
    assert_eq!(
        stats.calls, 0,
        "no new source-owned constructor ran before prior admission"
    );
    assert_eq!(admission.retained_headroom(policy(1)).unwrap(), 2 * MIB);
    let capture = self::capture(storage);
    let publication = store
        .prepare_covered(&capture, "id", "w", payload::<()>(), policy(1), ())
        .unwrap();
    let measured = publication.retained_audit(payload::<()>()).unwrap();
    assert_eq!(measured.retained_bytes, storage);
    capture.seal(measured).unwrap();
    drop(publication);
}

#[test]
fn selected_exact_arc_and_string_layout_has_no_second_arc_or_native_lock() {
    let admission = Arc::new(SessionAdmission::default());
    let token = admission
        .reserve_owned("id".into(), "id".into(), 100, policy(1))
        .unwrap()
        .commit_owned();
    let (held, arc_stats) = crate::funding_test_alloc::measure(|| {
        Arc::new(CoveredSession {
            value: 7_u64,
            admission: token,
        })
    });
    assert_eq!(arc_stats.calls, 1);
    assert_eq!(
        arc_stats.requested,
        arc_layout::<CoveredSession<u64>>().unwrap()
    );
    let (key, key_stats) =
        crate::funding_test_alloc::measure(|| exact_string("bounded-key").unwrap());
    assert_eq!(key_stats.calls, 1);
    assert_eq!(key_stats.requested, "bounded-key".len());
    assert_eq!(key.capacity(), "bounded-key".len());
    drop((held, key));
}

struct DropProbe {
    admission: Arc<SessionAdmission>,
    observed_headroom: Arc<AtomicU64>,
    drops: Arc<AtomicUsize>,
    store: std::sync::Weak<SessionStore<CoveredSession<DropProbe>>>,
}
impl Drop for DropProbe {
    fn drop(&mut self) {
        self.observed_headroom.store(
            self.admission.retained_headroom(policy(2)).unwrap(),
            Ordering::Release,
        );
        if let Some(store) = self.store.upgrade() {
            assert!(
                store.sessions.try_lock().is_ok(),
                "format Drop must run outside the store lock"
            );
        }
        self.drops.fetch_add(1, Ordering::AcqRel);
    }
}

#[test]
fn payload_drop_precedes_refund_and_runs_outside_store_lock() {
    let admission = Arc::new(SessionAdmission::default());
    let store = Arc::new(SessionStore::new(admission.clone()));
    let observed = Arc::new(AtomicU64::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let (_, publication) = prepare(
        &store,
        "drop",
        "w",
        2,
        DropProbe {
            admission: admission.clone(),
            observed_headroom: observed.clone(),
            drops: drops.clone(),
            store: Arc::downgrade(&store),
        },
    );
    let bill = publication.admitted_audit.retained_bytes;
    store.publish_covered(publication).unwrap();
    store.release_owner(&owner(OwnerKind::Process, "w", "w"));
    assert_eq!(drops.load(Ordering::Acquire), 1);
    assert_eq!(observed.load(Ordering::Acquire), 2 * MIB - bill);
    assert_eq!(admission.retained_headroom(policy(2)).unwrap(), 2 * MIB);
}

#[test]
fn store_drop_and_poisoned_publication_do_not_detach_or_disarm_token() {
    let admission = Arc::new(SessionAdmission::default());
    let store = Arc::new(SessionStore::new(admission.clone()));
    let (_, publication) = prepare(&store, "held", "w", 2, ());
    store.publish_covered(publication).unwrap();
    let held = store.get("held", "read").unwrap();
    drop(store);
    assert!(admission.retained_headroom(policy(2)).unwrap() < 2 * MIB);
    drop(held);
    assert_eq!(admission.retained_headroom(policy(2)).unwrap(), 2 * MIB);

    let store = Arc::new(SessionStore::new(admission.clone()));
    let (_, publication) = prepare(&store, "poison", "w", 2, ());
    let poison = store.clone();
    assert!(
        std::thread::spawn(move || {
            let _guard = poison.sessions.lock().unwrap();
            panic!("test poisoned publication registry");
        })
        .join()
        .is_err()
    );
    assert_eq!(
        store.publish_covered(publication).err().unwrap().code,
        "adapterState"
    );
    assert_eq!(admission.retained_headroom(policy(2)).unwrap(), 2 * MIB);
}

#[test]
fn publication_requires_its_same_original_capture_sealed_at_exact_final_audit() {
    let admission = Arc::new(SessionAdmission::default());
    let store = SessionStore::new(admission.clone());
    let original = capture(MIB);
    let publication = store
        .prepare_covered(&original, "pending", "w", payload::<()>(), policy(1), ())
        .unwrap();
    // A different account/report cannot authorize this publication.
    let foreign = capture(MIB);
    foreign.seal(RetainedAudit::default()).unwrap();
    assert_eq!(
        store.publish_covered(publication).err().unwrap().code,
        "sessionPublicationUnsealed"
    );
    assert_eq!(admission.retained_headroom(policy(1)).unwrap(), 2 * MIB);

    let original = capture(MIB);
    let publication = store
        .prepare_covered(&original, "mismatch", "w", payload::<()>(), policy(1), ())
        .unwrap();
    let mut actual = publication.retained_audit(payload::<()>()).unwrap();
    original
        .reserve(ResourceDelta::default().retained_bytes(1))
        .unwrap()
        .commit()
        .unwrap();
    actual.retained_bytes += 1;
    original.seal(actual).unwrap();
    assert_eq!(
        store.publish_covered(publication).err().unwrap().code,
        "sessionPublicationUnsealed"
    );
    assert_eq!(admission.retained_headroom(policy(1)).unwrap(), 2 * MIB);
}

#[test]
fn sealed_original_account_cannot_construct_another_publication_after_the_fact() {
    let admission = Arc::new(SessionAdmission::default());
    let store = SessionStore::new(admission.clone());
    let capture = capture(MIB);
    capture.seal(RetainedAudit::default()).unwrap();
    let (refused, stats) = crate::funding_test_alloc::measure(|| {
        store.prepare_covered(&capture, "late", "w", payload::<()>(), policy(1), ())
    });
    assert!(matches!(
        refused,
        Err(CoveredSessionError::Capture(CaptureFailure::RuntimeSealed))
    ));
    assert_eq!(stats.calls, 0);
    assert_eq!(admission.retained_headroom(policy(1)).unwrap(), 2 * MIB);
}

struct OriginalKeyDropProbe {
    address: Arc<AtomicUsize>,
    observed: Arc<AtomicUsize>,
}
impl Drop for OriginalKeyDropProbe {
    fn drop(&mut self) {
        let live =
            crate::funding_test_alloc::allocation_is_live(self.address.load(Ordering::Acquire));
        self.observed
            .store(if live { 2 } else { 1 }, Ordering::Release);
    }
}

#[test]
fn original_store_key_is_freed_before_final_value_for_every_removal_path() {
    #[derive(Clone, Copy, Debug)]
    enum Removal {
        Session,
        SessionOwner,
        ProcessOwner,
        StoreDrop,
        PoisonedStoreDrop,
    }
    for removal in [
        Removal::Session,
        Removal::SessionOwner,
        Removal::ProcessOwner,
        Removal::StoreDrop,
        Removal::PoisonedStoreDrop,
    ] {
        let admission = Arc::new(SessionAdmission::default());
        let store = Arc::new(SessionStore::new(admission.clone()));
        let capture = capture(MIB);
        let audit = payload::<OriginalKeyDropProbe>();
        capture
            .reserve(ResourceDelta::default().retained_bytes(audit.retained_bytes))
            .unwrap()
            .commit()
            .unwrap();
        let address = Arc::new(AtomicUsize::new(0));
        let observed = Arc::new(AtomicUsize::new(0));
        let value = OriginalKeyDropProbe {
            address: address.clone(),
            observed: observed.clone(),
        };
        let (_, stats) = crate::funding_test_alloc::measure(|| {
            let publication = store
                .prepare_covered(&capture, "original-store-key", "w", audit, policy(1), value)
                .unwrap();
            address.store(publication.store_key.as_ptr() as usize, Ordering::Release);
            assert!(crate::funding_test_alloc::allocation_is_live(
                address.load(Ordering::Acquire)
            ));
            capture
                .seal(publication.retained_audit(audit).unwrap())
                .unwrap();
            store.publish_covered(publication).unwrap();
            match removal {
                Removal::Session => store.release_session("original-store-key"),
                Removal::SessionOwner => {
                    store.release_owner(&owner(OwnerKind::Session, "w", "original-store-key"))
                }
                Removal::ProcessOwner => store.release_owner(&owner(OwnerKind::Process, "w", "w")),
                Removal::StoreDrop => {}
                Removal::PoisonedStoreDrop => {
                    let poison = store.clone();
                    assert!(
                        std::thread::spawn(move || {
                            let _guard = poison.sessions.lock().unwrap();
                            panic!("trusted test poisoned store before explicit last destruction");
                        })
                        .join()
                        .is_err()
                    );
                }
            }
            drop(store);
        });
        assert!(!stats.overflow);
        assert_eq!(
            observed.load(Ordering::Acquire),
            1,
            "{removal:?}: the original paid store-key allocation must already be freed when final S Drop begins"
        );
        assert_eq!(admission.retained_headroom(policy(1)).unwrap(), 2 * MIB);
    }
}
