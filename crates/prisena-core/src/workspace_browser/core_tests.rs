//! Private fixtures, not the WP1 simulation harness or production defaults.
use super::authority::Authority;
use super::browser::{Command, RootRegistration, StorageBrowser};
use super::contract::*;
use super::delivery::{Delivery, Receipts};
use super::policy::{Policy, directory_epoch};
use super::projection::{Applied, Projection};
use super::reconcile::{Reconcile, RestartAccounting};
use super::scheduler::{Account, Scheduler};
use super::wire::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

mod layout;
mod ready_rejection;
mod resident_ring;
mod scheduling;

#[derive(Default)]
struct TestClock(AtomicU64);
impl BrowserClock for TestClock {
    fn now(&self) -> Tick {
        Tick(self.0.load(Ordering::SeqCst))
    }
}
impl TestClock {
    fn set(&self, n: u64) {
        self.0.store(n, Ordering::SeqCst);
    }
    fn advance(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
fn caps(count: usize) -> CountAndBytes {
    CountAndBytes {
        count,
        bytes: 1_000_000,
    }
}
fn resources() -> LiveResources {
    LiveResources {
        bytes: 1_000_000_000,
        tasks: 64,
        permits: 32,
        sockets: 32,
        file_descriptors: 32,
    }
}
pub(super) fn fixture_policy() -> BrowserPolicy {
    let fairness = FairnessReservation {
        permits: 1,
        max_wait: Duration::from_millis(20),
        requests_per_interval: 1000,
    };
    let slice = SliceLimits {
        connect: std::time::Duration::from_secs(5),
        handshake_input_bytes: 8 * 1024 * 1024,
        logical_requests: 1000,
        physical_attempts: 1000,
        batches: 1000,
        entries: 1000,
        source_bytes: 1_000_000,
        retained_bytes: 1_000_000,
        wall: Duration::from_millis(10000),
    };
    BrowserPolicy {
        version: BROWSER_POLICY_VERSION,
        epoch: PolicyEpoch(1),
        projection: PolicyValue::Decided(ProjectionLimits {
            ui_window: caps(4),
            native_batch: caps(4),
            resident: caps(4),
            pinned: caps(2),
            directories: caps(16),
            cursors: caps(4),
            snapshot_staging_bytes: 1_000_000,
            acknowledged_baseline_bytes: 1_000_000,
            pass_baseline_bytes: 1_000_000,
        }),
        locators: PolicyValue::Decided(LocatorLimits {
            raw_name_bytes: 1024,
            locator_bytes: 4096,
            metadata_bytes: 1024,
            depth: 16,
        }),
        protocol: PolicyValue::Decided(ProtocolInputLimits {
            body_bytes: 1_000_000,
            packet_bytes: 1_000_000,
            line_bytes: 4096,
            collection_items: 1000,
            decoded_bytes: 1_000_000,
            native_continuation_bytes: 4096,
            read_ahead: caps(8),
        }),
        slice: PolicyValue::Decided(slice),
        cleanup: PolicyValue::Decided(CleanupLimits {
            calls: 4,
            bytes: 4096,
            tasks: 4,
            grace: Duration::from_millis(10),
        }),
        ipc: PolicyValue::Decided(IpcLimits {
            unconfirmed_per_owner: 8,
            confirmation_timeout: Duration::from_secs(30),
            event: caps(4),
            in_flight: caps(8),
            unacknowledged: caps(8),
            reset_control: caps(2),
            request_receipts: caps(3),
            request_payload_bytes: 8192,
            snapshot_total: caps(8),
            snapshot_chunks: 6,
        }),
        queues: PolicyValue::Decided(QueueLimits {
            dirty: caps(2),
            probes: caps(2),
            negative_cache: caps(2),
            negative_ttl: Duration::from_millis(20),
        }),
        probes: PolicyValue::Decided(ProbeLimits {
            per_operation: caps(2),
        }),
        change_hints: PolicyValue::Decided(ChangeHintLimits {
            batch: caps(2),
            pending_flushes: 2,
        }),
        quarantine: PolicyValue::Decided(QuarantineLimits {
            per_endpoint: LiveResources {
                tasks: 2,
                ..resources()
            },
            process: resources(),
        }),
        scheduler: PolicyValue::Decided(SchedulerLimits {
            foreground_direct: fairness,
            visible_directory: fairness,
            expanded_directory: fairness,
            background_calibration: fairness,
            background_recognition: fairness,
            rate_interval: Duration::from_millis(100),
            credential_interval: Duration::from_secs(60),
            per_connection: resources(),
            per_root: resources(),
            per_pass: LiveResources {
                tasks: 1,
                sockets: 1,
                file_descriptors: 1,
                ..resources()
            },
            per_window: resources(),
            process: resources(),
            foreground_read_reserved: LiveResources::default(),
            credential_acquisitions_per_binding: 4,
        }),
        calibration: PolicyValue::Decided(CalibrationLimits {
            visible_interval: Duration::from_millis(50),
            expanded_interval: Duration::from_millis(100),
            background_interval: Duration::from_millis(200),
            permission_recheck_interval: Duration::from_millis(500),
            limited_scope_requalification_interval: Duration::from_millis(1000),
            backoff_max: Duration::from_millis(1000),
            restart_attempts: 2,
            restart_cost: slice,
            stream_backpressure: Duration::from_millis(100),
        }),
    }
}
fn owner(n: u64) -> NativeOwner {
    NativeOwner {
        window: OwnerId(n),
        document: OwnerDocumentEpoch(1),
    }
}
pub(super) fn directory() -> DirectoryBinding {
    DirectoryBinding {
        expected_identity: None,
        owner: owner(1),
        root: BrowserRootId("root".into()),
        mount_epoch: MountAuthorityEpoch(1),
        directory_epoch: directory_epoch().unwrap(),
        locator: b"/root".to_vec(),
    }
}
fn query() -> BrowserQuery {
    BrowserQuery {
        sort: BrowserSort::SourceOrder,
        name_filter: None,
    }
}
fn pins() -> BrowserPins {
    BrowserPins {
        focus: None,
        selected: vec![],
        expanded: vec![],
        range: None,
    }
}
fn entry(name: &str) -> NativeEntry {
    NativeEntry {
        key: RawKey {
            name: RawName::new(name.as_bytes().to_vec(), 1024).unwrap(),
            comparator: BrowserComparator::Utf8UnsignedBytes,
            facet: BrowserFacet::Name,
        },
        kind: BrowserEntryKind::File,
        identity: None,
        size: None,
        modified: None,
        etag: None,
    }
}
fn evidence(directory: &DirectoryBinding, start: u64, end: u64) -> ObservationEvidence {
    ObservationEvidence {
        interval: ObservationInterval {
            start: Tick(start),
            end: Tick(end),
        },
        native_sequence: NativeObservationSequence(end),
        entry_generation: None,
        directory_epoch: directory.directory_epoch,
        capability_epoch: CapabilityEpoch(1),
    }
}
fn supported<T>(value: T) -> Capability<T> {
    Capability {
        value: Some(value),
        qualification: qualification(),
    }
}
fn qualification() -> BrowserQualification {
    BrowserQualification {
        reason: None,
        client: BrowserQualificationState::Supported,
        server: BrowserQualificationState::Supported,
        configuration: BrowserQualificationState::Supported,
        application: BrowserQualificationState::Supported,
    }
}
fn traits() -> SourceTraits {
    SourceTraits {
        epoch: CapabilityEpoch(1),
        endpoint: EndpointKind::LocalVolume,
        binding: None,
        enumeration: supported(EnumerationMode::BoundedComplete),
        comparator: supported(BrowserComparator::Utf8UnsignedBytes),
        continuation: supported(CrossOperationContinuation::RestartOnly),
        positioning: supported(Positioning::ForwardOnly),
        consistency: supported(PageConsistency::TraversalObservation),
        completion: supported(CompletionSignal::BoundedResponseEnd),
        probe: supported(ProbeSupport::None),
        identity: supported(CrossOperationIdentity::None),
        lookup: supported(NameLookup::ByteExact),
        hints: supported(ChangeHints::None),
        containment: supported(NamespaceContainment::DescriptorRelativeNoFollow),
        metadata: supported(NaturalMetadata {
            size: false,
            modified: false,
            etag: false,
            native_identity: false,
        }),
        completion_rule: CompletionRule::LocalOperationDeadline,
    }
}
fn pass(directory: &DirectoryBinding, id: u64, cut: u64) -> EnumerationPass {
    EnumerationPass {
        id: PassId(id),
        view: BrowserViewRef {
            lease: BrowserLeaseId("lease".into()),
            epoch: 1,
        },
        directory: directory.clone(),
        query: query(),
        capability_epoch: CapabilityEpoch(1),
        baseline_cut: NativeObservationSequence(cut),
        scope: NativeScope::Directory,
    }
}
fn end(directory: &DirectoryBinding, id: u64, basis: CompletenessBasis) -> EnumerationEndEvidence {
    EnumerationEndEvidence {
        pass: PassId(id),
        directory_epoch: directory.directory_epoch,
        capability_epoch: CapabilityEpoch(1),
        scope: NativeScope::Directory,
        interval: ObservationInterval {
            start: Tick(10),
            end: Tick(20),
        },
        signal: CompletionSignal::BoundedResponseEnd,
        legal_protocol_end: true,
        all_dispatched_results_processed: true,
        binding_and_query_still_applicable: true,
        consistency: PageConsistency::TraversalObservation,
        basis,
        omissions: OmissionCounts::default(),
    }
}
fn status() -> BrowserViewStatus {
    BrowserViewStatus {
        layout_hint: None,
        root: BrowserRootState::Active,
        coverage: Reconcile::new(Policy::resolve(&fixture_policy()).unwrap()).coverage,
        freshness: BrowserFreshness {
            state: BrowserFreshnessState::Observed,
            last_calibration: None,
            lease_acquisition: BrowserLeaseAcquisition::NoCredential,
            calibration_mode: BrowserCalibrationMode::ExplicitAndManualOnly,
        },
        navigation: BrowserNavigation {
            mode: BrowserProjectionMode::ResidentWindow,
            relocation: BrowserRelocation::RetainedOnly,
            comparator: BrowserComparator::Utf8UnsignedBytes,
            capability_epoch: 1,
            qualification: qualification(),
            next: None,
            anchor: None,
        },
    }
}

#[test]
fn cr5_layout_hint_status_omits_absence_and_round_trips_positive_facts() {
    let mut state = status();
    let absent = serde_json::to_value(&state).unwrap();
    assert!(absent.get("layoutHint").is_none());
    assert_eq!(
        serde_json::from_value::<BrowserViewStatus>(absent).unwrap(),
        state
    );
    state.layout_hint = Some(
        BrowserLayoutHint::try_new(vec![BrowserFormatCandidate {
            format_id: "delta".into(),
            callability: BrowserQualificationState::Unsupported,
        }])
        .unwrap(),
    );
    let encoded = serde_json::to_value(&state).unwrap();
    assert_eq!(encoded["layoutHint"]["formats"][0]["formatId"], "delta");
    assert_eq!(
        serde_json::from_value::<BrowserViewStatus>(encoded).unwrap(),
        state
    );
}
fn wire_entries(n: usize) -> Vec<BrowserEntry> {
    let d = directory();
    let mut p = Projection::new(d.clone(), Policy::resolve(&fixture_policy()).unwrap());
    for i in 0..n {
        p.apply(
            entry(&format!("{i}")),
            evidence(&d, i as u64, i as u64),
            None,
            Tick(i as u64),
        )
        .unwrap();
    }
    p.window(n, &query())
}
pub(super) fn slice(directory: &DirectoryBinding, rule: CompletionRule) -> OperationSlice {
    OperationSlice {
        id: OperationId(1),
        owner: directory.owner.clone(),
        pass: PassId(1),
        binding: None,
        directory: directory.clone(),
        scope: NativeScope::Directory,
        query: query(),
        purpose: OperationPurpose::InitialEnumeration,
        limits: Policy::resolve(&fixture_policy()).unwrap().slice,
        deadline: Tick(100),
        generation: Some(Generation {
            id: GenerationId(1),
            expires: Some(Tick(20)),
        }),
        capability_epoch: CapabilityEpoch(1),
        policy_epoch: PolicyEpoch(1),
        completion_rule: rule,
        cleanup: CleanupAllowance {
            calls: 2,
            bytes: 100,
            tasks: 1,
            deadline: Tick(110),
        },
    }
}
fn intent() -> RequestIntent {
    RequestIntent {
        action: AccessAction::Enumerate,
        scope: NativeScope::Directory,
        attempt: 1,
        requested_deadline: Tick(100),
        reserved_input_bytes: 10,
    }
}

#[test]
fn pending_d8_is_not_a_runnable_default() {
    assert!(Policy::resolve(&BrowserPolicy::pending_d8(PolicyEpoch(1))).is_err());
}
#[test]
fn b01_b02_resident_identity_is_bounded_full_key_and_facet_based() {
    let d = directory();
    let mut p = Projection::new(d.clone(), Policy::resolve(&fixture_policy()).unwrap());
    let mut unknown = entry("same");
    unknown.kind = BrowserEntryKind::Unknown;
    p.apply(unknown, evidence(&d, 1, 1), None, Tick(1)).unwrap();
    let id = p.rows[0].wire.display_id.clone();
    p.apply(entry("same"), evidence(&d, 2, 2), None, Tick(2))
        .unwrap();
    assert_eq!(p.rows[0].wire.display_id, id);
    let mut object = entry("same");
    object.key.facet = BrowserFacet::Object;
    p.apply(object, evidence(&d, 3, 3), None, Tick(3)).unwrap();
    assert_eq!(p.rows.len(), 2);
    p.pin(&BrowserPins {
        focus: Some(id.clone()),
        ..pins()
    })
    .unwrap();
    for n in 4..100_000 {
        p.apply(
            entry(&format!("name-{n}")),
            evidence(&d, n, n),
            None,
            Tick(n),
        )
        .unwrap();
        assert!(p.rows.len() <= 4);
    }
    assert_eq!(p.by_id(&id).unwrap().wire.name.display, "same");
    assert_eq!(p.counts(), (4, 1, 0));
    let selected = p.rows.iter().map(|r| r.wire.display_id.clone()).collect();
    assert_eq!(
        p.pin(&BrowserPins { selected, ..pins() }),
        Err(BrowserCommandRefusal::PinLimit)
    );
    assert!(p.by_id(&id).unwrap().pinned);
}
#[test]
fn b05_negative_and_positive_use_intervals_in_both_directions() {
    let d = directory();
    let mut p = Projection::new(d.clone(), Policy::resolve(&fixture_policy()).unwrap());
    p.apply(entry("a"), evidence(&d, 1, 2), None, Tick(2))
        .unwrap();
    let old = p.rows[0].evidence.clone();
    let mut negative = old.clone();
    negative.interval = ObservationInterval {
        start: Tick(5),
        end: Tick(6),
    };
    p.apply(entry("a"), evidence(&d, 8, 9), None, Tick(9))
        .unwrap();
    assert!(
        !p.withdraw(
            &entry("a").key,
            negative,
            BrowserRemovalReason::AbsentInAuthorizedView,
            Tick(10)
        )
        .unwrap()
    );
    let mut negative = p.rows[0].evidence.clone();
    negative.interval = ObservationInterval {
        start: Tick(11),
        end: Tick(12),
    };
    assert!(
        p.withdraw(
            &entry("a").key,
            negative,
            BrowserRemovalReason::AbsentInAuthorizedView,
            Tick(12)
        )
        .unwrap()
    );
    assert_eq!(
        p.apply(entry("a"), evidence(&d, 3, 4), None, Tick(13))
            .unwrap(),
        Applied::Ignored
    );
    assert_eq!(
        p.apply(entry("a"), evidence(&d, 10, 13), None, Tick(14))
            .unwrap(),
        Applied::Uncertain
    );
    assert_eq!(
        p.apply(entry("a"), evidence(&d, 14, 15), None, Tick(15))
            .unwrap(),
        Applied::Updated
    );
    assert!(p.rows[0].visible);
}
#[test]
fn b04_failure_truncation_and_server_reported_have_distinct_effects() {
    for basis in [
        CompletenessBasis::KnownTruncated,
        CompletenessBasis::Unknown,
        CompletenessBasis::ServerReported,
    ] {
        let d = directory();
        let policy = Policy::resolve(&fixture_policy()).unwrap();
        let mut p = Projection::new(d.clone(), policy);
        let mut r = Reconcile::new(policy);
        p.apply(entry("old"), evidence(&d, 1, 2), None, Tick(2))
            .unwrap();
        r.begin(pass(&d, 1, 2), &p).unwrap();
        r.end(end(&d, 1, basis.clone()), &mut p, &traits(), Tick(21))
            .unwrap();
        assert_eq!(
            p.rows[0].visible,
            basis != CompletenessBasis::ServerReported
        );
        if basis == CompletenessBasis::ServerReported {
            assert_eq!(
                p.rows[0].removal,
                Some(BrowserRemovalReason::ServerReportedWithdrawal)
            );
        } else if basis == CompletenessBasis::Unknown {
            assert!(matches!(
                r.coverage.traversal,
                BrowserTraversal::CompletedTraversal {
                    basis: BrowserCompletenessBasis::Unknown
                }
            ));
            assert_eq!(r.coverage.progress, BrowserProgress::Available);
        } else {
            assert!(matches!(
                r.coverage.traversal,
                BrowserTraversal::Partial { .. }
            ));
        }
    }
}
#[test]
fn b07_same_position_deadlines_exhaust_restart_budget_and_timer_does_not_clear_capacity() {
    let d = directory();
    let policy = Policy::resolve(&fixture_policy()).unwrap();
    let p = Projection::new(d.clone(), policy);
    let mut r = Reconcile::new(policy);
    for n in 1..=3 {
        r.begin(pass(&d, n, 0), &p).unwrap();
        r.batch(
            &evidence(&d, 1, 2),
            &NativeScope::Directory,
            3,
            OmissionCounts::default(),
        );
        r.partial(BrowserLimitReason::Deadline, true, Tick(3));
        r.finished_slice(
            WorkCost {
                entries: 3,
                ..WorkCost::default()
            },
            true,
            RestartAccounting::Bounded,
        );
    }
    assert!(matches!(
        r.coverage.progress,
        BrowserProgress::ProgressLimited { .. }
    ));
    assert!(!r.can_restart(Tick(99999), true));
    r.verified_scope_change();
    r.partial(BrowserLimitReason::ResidentCapacity, true, Tick(3));
    assert!(!r.can_restart(Tick(99999), false));
    assert!(matches!(
        r.coverage.progress,
        BrowserProgress::CoverageLimited { .. }
    ));
}
#[test]
fn b11_lock_expiry_and_revocation_are_separate_fences() {
    for rule in [
        CompletionRule::S3DispatchedBeforeExpiry,
        CompletionRule::HdfsGenerationClamped,
    ] {
        let c = Arc::new(TestClock::default());
        let p = Policy::resolve(&fixture_policy()).unwrap();
        let a = Authority::new(Scheduler::new(p, Tick(0)), c.clone()).unwrap();
        let s = slice(&directory(), rule);
        a.register(&s, BrowserInterest::VisibleDirectory, WorkCost::default())
            .unwrap();
        c.set(10);
        let ticket = a.admit_request(&s, intent()).unwrap();
        a.set_vault_locked(true);
        assert!(
            a.acquisition_allowed(BrowserLeaseAcquisition::FreshPerOperation)
                .is_err()
        );
        c.set(21);
        assert_eq!(
            a.admit_request(&s, intent()).unwrap_err().code,
            BrowserErrorCode::Expired
        );
        let decision = a.complete_request(
            ticket,
            RequestOutcome {
                completed_at: Tick(21),
                result: Ok(()),
                cost: WorkCost {
                    source_bytes: 9,
                    ..WorkCost::default()
                },
            },
        );
        assert_eq!(
            matches!(decision, CompletionDecision::Observed(_)),
            rule == CompletionRule::S3DispatchedBeforeExpiry
        );
        assert_eq!(a.cost(s.id).unwrap().source_bytes, 9);
    }
    let c = Arc::new(TestClock::default());
    let a = Authority::new(
        Scheduler::new(Policy::resolve(&fixture_policy()).unwrap(), Tick(0)),
        c.clone(),
    )
    .unwrap();
    let s = slice(&directory(), CompletionRule::S3DispatchedBeforeExpiry);
    a.register(&s, BrowserInterest::VisibleDirectory, WorkCost::default())
        .unwrap();
    let ticket = a.admit_request(&s, intent()).unwrap();
    a.stop(s.id, BrowserErrorCode::Revoked);
    assert!(matches!(
        a.complete_request(
            ticket,
            RequestOutcome {
                completed_at: Tick(0),
                result: Ok(()),
                cost: WorkCost::default()
            }
        ),
        CompletionDecision::Refused(_)
    ));
    let cleanup = a
        .admit_cleanup(s.id, CleanupAction::CloseOwnedChannel)
        .unwrap();
    assert!(a.complete_cleanup(cleanup, WorkCost::default()).is_ok());
}
#[test]
fn b12_quarantine_pauses_only_its_endpoint_until_actual_last_owner_release() {
    let mut p = Policy::resolve(&fixture_policy()).unwrap();
    p.quarantine.per_endpoint.tasks = 1;
    let scheduler = Scheduler::new(p, Tick(0));
    let d = directory();
    let a = Account::directory(&d, None, PassId(1));
    let reservation = scheduler
        .reserve(
            a.clone(),
            LiveResources {
                tasks: 1,
                permits: 1,
                ..LiveResources::default()
            },
        )
        .unwrap();
    let alias = reservation.clone();
    reservation.quarantine();
    assert!(scheduler.quarantined(&a));
    drop(reservation);
    assert_eq!(scheduler.usage().tasks, 1);
    let mut b = a.clone();
    b.endpoint = "other".into();
    assert!(!scheduler.quarantined(&b));
    drop(alias);
    assert_eq!(scheduler.usage().tasks, 0);
    assert!(!scheduler.quarantined(&a));
}
#[test]
fn b09_ack_boundaries_segmented_snapshot_reset_and_pass_independence() {
    let mut p = Policy::resolve(&fixture_policy()).unwrap();
    p.ipc.event.count = 1;
    let view = BrowserViewRef {
        lease: BrowserLeaseId("lease".into()),
        epoch: 1,
    };
    let mut delivery = Delivery::new(view.clone(), p);
    delivery
        .publish(wire_entries(3), status(), |_| {
            BrowserRemovalReason::WindowEvicted
        })
        .unwrap();
    let begin = delivery.next_event().unwrap().unwrap();
    assert!(matches!(
        begin.body,
        BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Begin { .. }
        }
    ));
    assert_eq!(
        delivery.ack(1, begin.sequence),
        Err(BrowserCommandRefusal::SnapshotIncomplete)
    );
    let mut last = begin.sequence;
    while let Some(event) = delivery.next_event().unwrap() {
        last = event.sequence;
    }
    assert_eq!(
        delivery.ack(1, last + 1),
        Err(BrowserCommandRefusal::AckBeyondLastSent)
    );
    assert_eq!(
        delivery.ack(1, 2),
        Err(BrowserCommandRefusal::SnapshotIncomplete)
    );
    delivery.ack(1, last).unwrap();
    delivery
        .require_reset(BrowserResetReason::SlowConsumer)
        .unwrap();
    delivery
        .require_reset(BrowserResetReason::SlowConsumer)
        .unwrap();
    let reset = delivery.next_event().unwrap().unwrap();
    let BrowserEventBody::ResetRequired { reset } = reset.body else {
        panic!("control event")
    };
    assert!(delivery.next_event().unwrap().is_none());
    let new = delivery
        .reset(&BrowserResetRequest {
            request_sequence: 1,
            view,
            last_applied_sequence: last,
            reason: BrowserResetReason::SlowConsumer,
            reset_id: Some(reset.reset_id),
        })
        .unwrap();
    assert_eq!(new.epoch, 2);
    assert_eq!(
        delivery.ack(1, last),
        Err(BrowserCommandRefusal::StaleViewEpoch)
    );
}
#[test]
fn b10_receipts_never_recreate_evicted_sequences() {
    let p = Policy::resolve(&fixture_policy()).unwrap();
    let mut receipts = Receipts::new(p.ipc);
    for n in 1..=10 {
        assert!(receipts.check(n, b"command").unwrap().is_none());
        receipts.record(
            n,
            b"command".to_vec(),
            BrowserCommandReceipt::for_request(n, BrowserReceiptOutcome::Released),
        );
    }
    assert_eq!(receipts.len(), 3);
    assert_eq!(
        receipts.check(1, b"command"),
        Err(BrowserCommandRefusal::RetryWindowExpired)
    );
    assert_eq!(
        receipts.check(10, b"different"),
        Err(BrowserCommandRefusal::PayloadConflict)
    );
    assert!(receipts.check(10, b"command").unwrap().is_some());
}

struct Empty;
impl RetainedOwnership for Empty {
    fn live_resources(&self) -> LiveResources {
        LiveResources::default()
    }
}
#[derive(Clone)]
struct Stop(Arc<AtomicBool>, Arc<tokio::sync::Notify>);
impl StopHandle for Stop {
    fn request_stop(&self, _: StopReason) {
        self.0.store(true, Ordering::SeqCst);
        self.1.notify_one();
    }
}
struct Fake {
    reject_first_locator: AtomicBool,
    reject_second_locator: AtomicBool,
    reported_traits: std::sync::Mutex<Option<SourceTraits>>,
    spontaneous_cancel: AtomicBool,
    omissions: AtomicU64,
    finishes: AtomicUsize,
    finish_owner: std::sync::Mutex<Option<Box<dyn RetainedOwnership>>>,
    clock: Arc<TestClock>,
    prepares: AtomicUsize,
    requests: std::sync::Mutex<Vec<PreparationRequest>>,
    blocked: AtomicBool,
    prepare_blocked: AtomicBool,
    entered: AtomicUsize,
    gate: tokio::sync::Notify,
    total: usize,
    binding: std::sync::Mutex<Option<BindingRevision>>,
    directories: AtomicBool,
    incarnation: AtomicU64,
    resumable: AtomicBool,
    same_name: AtomicBool,
    probes: AtomicBool,
    fail_probes: AtomicBool,
    relative_deadline: AtomicBool,
    panic_in_next: AtomicBool,
    forced_limit: std::sync::Mutex<Option<BrowserLimitReason>>,
}
struct FakeOperation {
    driver: Arc<Fake>,
    stop: Stop,
    slice: OperationSlice,
    authority: Arc<dyn OperationAuthority>,
    index: usize,
    probes: Option<NameBindingProbeBatch>,
}
// Arc<Fake> is itself the injected Driver; this keeps fixtures and operations
// on one controllable object without copying or serializing native authority.
impl NamespaceDriver for Arc<Fake> {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = FakeOperation;
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 256,
            },
        )
    }
    fn entry_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        if self.reject_first_locator.load(Ordering::SeqCst) && entry.key.name.bytes() == b"name-0" {
            return Err(super::policy::failure(BrowserErrorCode::UnsupportedPath));
        }
        if self.reject_second_locator.load(Ordering::SeqCst) && entry.key.name.bytes() == b"name-1"
        {
            return Err(super::policy::failure(BrowserErrorCode::UnsupportedPath));
        }
        self.child_locator(parent, entry)
    }
    fn source_traits(&self, _: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        if let Some(traits) = self.reported_traits.lock().unwrap().clone() {
            return Ok(traits);
        }
        let mut traits = traits();
        traits.binding = self.binding.lock().unwrap().clone();
        if self.probes.load(Ordering::SeqCst) {
            traits.probe = supported(ProbeSupport::Name(ProbeKind::ExactName));
        }
        if self.resumable.load(Ordering::SeqCst) {
            traits.continuation = supported(CrossOperationContinuation::ValidatedToken);
        }
        Ok(traits)
    }
    fn new_stop_handle(&self, _: OperationId) -> Stop {
        Stop(
            Arc::new(AtomicBool::new(false)),
            Arc::new(tokio::sync::Notify::new()),
        )
    }
    async fn prepare(
        &self,
        request: PreparationRequest,
        stop: Stop,
    ) -> PreparationResult<Prepared<()>> {
        self.prepares.fetch_add(1, Ordering::SeqCst);
        self.requests.lock().unwrap().push(request.clone());
        if request.purpose == OperationPurpose::Probe && self.fail_probes.load(Ordering::SeqCst) {
            return Err(Box::new(PreparationFailure {
                directory_observation: None,
                operation: request.id,
                binding: request.binding,
                failure: super::policy::failure(BrowserErrorCode::EndpointUnavailable),
                cost: WorkCost::default(),
                retained: None,
            }));
        }
        if self.prepare_blocked.load(Ordering::SeqCst) {
            while !stop.0.load(Ordering::SeqCst) {
                stop.1.notified().await;
            }
            return Err(Box::new(PreparationFailure {
                directory_observation: None,
                operation: request.id,
                binding: request.binding,
                failure: super::policy::failure(BrowserErrorCode::Cancelled),
                cost: WorkCost::default(),
                retained: None,
            }));
        }
        Ok(Prepared {
            reject_grant: crate::workspace_browser::contract::release_idle_prepared,
            request,
            started_at: self.clock.now(),
            generation: None,
            grant: (),
            reservations: Box::new(Empty),
            preparation_cost: WorkCost::default(),
        })
    }
    fn begin(
        &self,
        prepared: PreparedOperation<()>,
        work: NamespaceWork<usize>,
        stop: Stop,
        authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<FakeOperation> {
        let (index, probes) = match work {
            NamespaceWork::Enumerate(EnumerationStart::Continuation(index)) => (index, None),
            NamespaceWork::Probes(batch) => (0, Some(batch)),
            _ => (0, None),
        };
        Ok(FakeOperation {
            driver: self.clone(),
            stop,
            slice: prepared.slice,
            authority,
            index,
            probes,
        })
    }
}
impl NamespaceOperation for FakeOperation {
    type Continuation = usize;
    type Stop = Stop;
    fn stop_handle(&self) -> Stop {
        self.stop.clone()
    }
    async fn next(&mut self, _: BatchDemand) -> DriverStep {
        assert!(
            !self.driver.panic_in_next.load(Ordering::SeqCst),
            "injected runner exit"
        );
        self.driver.entered.fetch_add(1, Ordering::SeqCst);
        if self.driver.blocked.load(Ordering::SeqCst) {
            self.driver.gate.notified().await;
        }
        if self.stop.0.load(Ordering::SeqCst)
            || (self.index > 0 && self.driver.spontaneous_cancel.load(Ordering::SeqCst))
        {
            return DriverStep::Stopped;
        }
        if let Some(probes) = self.probes.take() {
            return DriverStep::ProbesFinished {
                completed: probes.probes().len(),
            };
        }
        if self.index >= 2
            && let Some(axis) = *self.driver.forced_limit.lock().unwrap()
        {
            return DriverStep::Failed(super::policy::limited(axis));
        }
        if self.index >= self.driver.total {
            let mut end = end(
                &self.slice.directory,
                self.slice.pass.0,
                CompletenessBasis::ServerReported,
            );
            end.capability_epoch = self.slice.capability_epoch;
            end.omissions.unrepresentable = self.driver.omissions.load(Ordering::SeqCst);
            end.interval = ObservationInterval {
                start: Tick(0),
                end: self.driver.clock.now(),
            };
            return DriverStep::End(end);
        }
        let mut request = intent();
        if self.driver.relative_deadline.load(Ordering::SeqCst) {
            request.requested_deadline = self.slice.deadline;
        }
        let ticket = match self.authority.admit_request(&self.slice, request) {
            Ok(ticket) => ticket,
            Err(error) => return DriverStep::Failed(error),
        };
        self.driver.clock.advance();
        let decision = self.authority.complete_request(
            ticket,
            RequestOutcome {
                completed_at: self.driver.clock.now(),
                result: Ok(()),
                cost: WorkCost {
                    physical_attempts: 1,
                    entries: 1,
                    ..WorkCost::default()
                },
            },
        );
        match decision {
            CompletionDecision::Observed(result) => {
                let mut entry = entry(&format!(
                    "name-{}",
                    if self.driver.same_name.load(Ordering::SeqCst) {
                        0
                    } else {
                        self.index
                    }
                ));
                if self.driver.directories.load(Ordering::SeqCst) {
                    entry.kind = BrowserEntryKind::Directory;
                    entry.identity = Some(NativeObjectIdentity::Local {
                        device: 1,
                        inode: self.driver.incarnation.load(Ordering::SeqCst),
                        birth_seconds: 1,
                        birth_nanos: 0,
                    });
                }
                self.index += 1;
                DriverStep::Batch(NativeBatch {
                    entries: vec![entry],
                    scope: NativeScope::Directory,
                    evidence: result.evidence,
                    basis: CompletenessBasis::ServerReported,
                    omissions: OmissionCounts {
                        unrepresentable: if self.index == 1 {
                            self.driver.omissions.load(Ordering::SeqCst)
                        } else {
                            0
                        },
                        ..OmissionCounts::default()
                    },
                    directory: DirectoryObservation::Unchanged,
                    ownership: Box::new(Empty),
                })
            }
            CompletionDecision::Refused(result) => DriverStep::Failed(result.failure),
            CompletionDecision::InvalidTicket(_) => panic!("registered ticket"),
        }
    }
    async fn finish(self, reason: FinishReason) -> DriverSettlement<usize> {
        let continuation = (self.driver.resumable.load(Ordering::SeqCst)
            && matches!(
                reason,
                FinishReason::Partial {
                    restart_required: false,
                    ..
                }
            ))
        .then_some(self.index);
        self.driver.finishes.fetch_add(1, Ordering::SeqCst);
        let remaining = self.driver.finish_owner.lock().unwrap().take();
        let live = remaining
            .as_ref()
            .map_or(LiveResources::default(), |owner| owner.live_resources());
        let resources = if remaining.is_some() {
            ResourceSettlement::Quarantined
        } else {
            ResourceSettlement::Released
        };
        DriverSettlement {
            continuation,
            settlement: Settlement::unsettled(
                self.slice.id,
                SettlementFacts {
                    omissions: OmissionCounts {
                        unrepresentable: if self.slice.purpose == OperationPurpose::Probe {
                            0
                        } else {
                            self.driver.omissions.load(Ordering::SeqCst)
                        },
                        ..OmissionCounts::default()
                    },
                    capability: None,
                    enumeration: None,
                    projection: ProjectionSettlement::Pending,
                    resources,
                    live,
                    cost: WorkCost::default(),
                },
                remaining,
            ),
        }
    }
}
fn fake(blocked: bool) -> Arc<Fake> {
    Arc::new(Fake {
        reject_first_locator: AtomicBool::new(false),
        reject_second_locator: AtomicBool::new(false),
        reported_traits: std::sync::Mutex::new(None),
        spontaneous_cancel: AtomicBool::new(false),
        omissions: AtomicU64::new(0),
        finishes: AtomicUsize::new(0),
        finish_owner: std::sync::Mutex::new(None),
        clock: Arc::new(TestClock::default()),
        prepares: AtomicUsize::new(0),
        requests: std::sync::Mutex::new(Vec::new()),
        blocked: AtomicBool::new(blocked),
        prepare_blocked: AtomicBool::new(false),
        entered: AtomicUsize::new(0),
        gate: tokio::sync::Notify::new(),
        total: 3,
        binding: std::sync::Mutex::new(None),
        directories: AtomicBool::new(false),
        incarnation: AtomicU64::new(1),
        resumable: AtomicBool::new(false),
        same_name: AtomicBool::new(false),
        probes: AtomicBool::new(false),
        fail_probes: AtomicBool::new(false),
        relative_deadline: AtomicBool::new(false),
        panic_in_next: AtomicBool::new(false),
        forced_limit: std::sync::Mutex::new(None),
    })
}
fn registration(window: u64, active: bool) -> RootRegistration {
    RootRegistration {
        window: OwnerId(window),
        root: BrowserRootId("root".into()),
        mount_epoch: MountAuthorityEpoch(1),
        locator: b"/root".to_vec(),
        binding: None,
        acquisition: BrowserLeaseAcquisition::NoCredential,
        calibration: BrowserCalibrationMode::ExplicitAndManualOnly,
        activated: active,
    }
}
fn observe(sequence: u64) -> Command {
    Command::Observe(Box::new(BrowserObserveRequest {
        request_sequence: sequence,
        existing: None,
        root: BrowserRootId("root".into()),
        directory: BrowserDirectoryRef::Root,
        interest: BrowserInterest::ForegroundDirect,
        activation: BrowserActivationIntent::PreserveActivation,
        query: query(),
        freshness: BrowserFreshnessDemand::Reconcile,
        window_rows: 3,
        pins: pins(),
    }))
}
fn observed(receipt: BrowserCommandReceipt) -> BrowserViewRef {
    match receipt {
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Observed { view },
            ..
        } => view,
        other => panic!("observe: {other:?}"),
    }
}
async fn pump(browser: &mut StorageBrowser<Arc<Fake>>, n: usize) {
    for _ in 0..n {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
}
#[tokio::test]
async fn index_projection_stays_refused_until_d9_triggers() {
    let fake = fake(false);
    let mut browser =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let Command::Observe(mut indexed) = observe(1) else {
        unreachable!()
    };
    indexed.query.sort = BrowserSort::NameWithinQualifiedIndex;
    assert!(matches!(
        browser.command(&owner(1), Command::Observe(indexed)),
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Refused {
                refusal: BrowserCommandRefusal::UnsupportedProjection
            },
            ..
        }
    ));
    pump(&mut browser, 8).await;
    assert_eq!(browser.stats().leases, 0);
    assert_eq!(fake.prepares.load(Ordering::SeqCst), 0);

    let view = observed(browser.command(&owner(1), observe(2)));
    pump(&mut browser, 40).await;
    let mut sequence = 3;
    let status = next_page(
        &mut browser,
        &view,
        &mut sequence,
        &["name-0", "name-1", "name-2"],
    );
    assert_eq!(
        status.navigation.mode,
        BrowserProjectionMode::ResidentWindow
    );
    assert!(matches!(
        status.navigation.relocation,
        BrowserRelocation::RetainedOnly | BrowserRelocation::Unavailable
    ));
}
#[tokio::test]
async fn b13_independent_leases_owners_replay_and_document_retirement() {
    let fake = fake(false);
    let mut b =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_owner(owner(2)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    b.register_root(registration(2, true)).unwrap();
    let a = observed(b.command(&owner(1), observe(1)));
    let replay = observed(b.command(&owner(1), observe(1)));
    assert_eq!(a, replay);
    let second = observed(b.command(&owner(1), observe(2)));
    let other = observed(b.command(&owner(2), observe(1)));
    assert_eq!(
        b.view(&owner(2), &a).err(),
        Some(BrowserCommandRefusal::WrongOwner)
    );
    b.command(
        &owner(1),
        Command::Release(BrowserReleaseRequest {
            request_sequence: 3,
            view: a,
        }),
    );
    pump(&mut b, 30).await;
    assert_eq!(b.stats().leases, 2);
    assert!(!b.view(&owner(1), &second).unwrap().0.rows.is_empty());
    assert!(!b.view(&owner(2), &other).unwrap().0.rows.is_empty());
    b.register_owner(NativeOwner {
        window: OwnerId(1),
        document: OwnerDocumentEpoch(2),
    })
    .unwrap();
    assert!(matches!(
        b.command(&owner(1), observe(4)),
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Refused {
                refusal: BrowserCommandRefusal::OwnerEpochGone
            },
            ..
        }
    ));
}
#[tokio::test]
async fn b12_cancel_does_not_drop_pending_next_or_refund_before_join() {
    let fake = fake(true);
    let mut b =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    let view = observed(b.command(&owner(1), observe(1)));
    pump(&mut b, 8).await;
    assert_eq!(fake.entered.load(Ordering::SeqCst), 1);
    b.command(
        &owner(1),
        Command::Release(BrowserReleaseRequest {
            request_sequence: 2,
            view,
        }),
    );
    fake.clock.set(20000);
    pump(&mut b, 8).await;
    assert_eq!(b.stats().resources.tasks, 1);
    assert_eq!(b.stats().running, 1);
    fake.blocked.store(false, Ordering::SeqCst);
    fake.gate.notify_one();
    pump(&mut b, 15).await;
    assert_eq!(b.stats().running, 0);
    assert_eq!(b.stats().resources.tasks, 0);
}
#[tokio::test]
async fn d4_not_activated_and_rebinding_do_not_acquire_on_render() {
    let fake = fake(false);
    let mut b =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, false)).unwrap();
    observed(b.command(&owner(1), observe(1)));
    pump(&mut b, 4).await;
    assert_eq!(fake.prepares.load(Ordering::SeqCst), 0);
    let Command::Observe(mut request) = observe(2) else {
        unreachable!()
    };
    request.activation = BrowserActivationIntent::ActivateForBrowsing;
    observed(b.command(&owner(1), Command::Observe(request)));
    pump(&mut b, 30).await;
    assert_eq!(fake.prepares.load(Ordering::SeqCst), 1);
    b.rebind_root(registration(1, true)).unwrap();
    observed(b.command(&owner(1), observe(3)));
    pump(&mut b, 8).await;
    assert_eq!(fake.prepares.load(Ordering::SeqCst), 1);
}

#[test]
fn ack_coalescing_rebases_removals_after_in_flight_addition() {
    let p = Policy::resolve(&fixture_policy()).unwrap();
    let mut d = Delivery::new(
        BrowserViewRef {
            lease: BrowserLeaseId("view".into()),
            epoch: 1,
        },
        p,
    );
    d.publish(vec![], status(), |_| BrowserRemovalReason::WindowEvicted)
        .unwrap();
    let initial = d.next_event().unwrap().unwrap();
    d.ack(1, initial.sequence).unwrap();
    let rows = wire_entries(1);
    let id = rows[0].display_id.clone();
    d.publish(rows, status(), |_| BrowserRemovalReason::WindowEvicted)
        .unwrap();
    let addition = d.next_event().unwrap().unwrap();
    d.publish(vec![], status(), |_| {
        BrowserRemovalReason::AbsentInAuthorizedView
    })
    .unwrap();
    d.ack(1, addition.sequence).unwrap();
    let removal = d.next_event().unwrap().unwrap();
    let BrowserEventBody::Patch { patch } = removal.body else {
        panic!("patch")
    };
    assert_eq!(patch.base_sequence, addition.sequence);
    assert_eq!(
        patch.removals,
        vec![BrowserRemoval {
            display_id: id,
            reason: BrowserRemovalReason::AbsentInAuthorizedView
        }]
    );
    assert!(patch.order.is_empty());
}
#[test]
fn tight_negative_byte_limits_never_panic_or_reanimate_retired_evidence() {
    for bytes in 0..512 {
        let mut policy = Policy::resolve(&fixture_policy()).unwrap();
        policy.queues.negative_cache.bytes = bytes;
        let d = directory();
        let mut p = Projection::new(d.clone(), policy);
        for n in 1..5 {
            let name = format!("{n}");
            p.apply(
                entry(&name),
                evidence(&d, n * 10, n * 10),
                None,
                Tick(n * 10),
            )
            .unwrap();
            let mut negative = p.find(&entry(&name).key).unwrap().evidence.clone();
            negative.interval = ObservationInterval {
                start: Tick(n * 10 + 1),
                end: Tick(n * 10 + 2),
            };
            p.withdraw(
                &entry(&name).key,
                negative,
                BrowserRemovalReason::AbsentInAuthorizedView,
                Tick(n * 10 + 2),
            )
            .unwrap();
        }
        assert!(p.counts().2 <= 2);
        assert_ne!(
            p.apply(entry("1"), evidence(&d, 1, 2), None, Tick(50))
                .unwrap(),
            Applied::Inserted
        );
    }
}
#[test]
fn metadata_growth_rechecks_pinned_bytes_without_losing_focus() {
    let d = directory();
    let policy = Policy::resolve(&fixture_policy()).unwrap();
    let mut p = Projection::new(d.clone(), policy);
    p.apply(entry("a"), evidence(&d, 1, 1), None, Tick(1))
        .unwrap();
    let cap = super::projection::row_bytes(&p.rows[0]) + 16;
    let mut policy = policy;
    policy.projection.pinned.bytes = cap;
    let mut p = Projection::new(d.clone(), policy);
    p.apply(entry("a"), evidence(&d, 1, 1), None, Tick(1))
        .unwrap();
    let id = p.rows[0].wire.display_id.clone();
    p.pin(&BrowserPins {
        focus: Some(id.clone()),
        ..pins()
    })
    .unwrap();
    let mut larger = entry("a");
    larger.etag = Some("x".repeat(512));
    assert_eq!(
        p.apply(larger, evidence(&d, 2, 2), None, Tick(2))
            .unwrap_err()
            .limiting_axis,
        Some(BrowserLimitReason::PinCapacity)
    );
    assert!(p.by_id(&id).unwrap().pinned);
    assert!(p.by_id(&id).unwrap().wire.etag.is_none());
}
/// WP-P review F5: the raised background rates are Local-only. A remote
/// account (every remote Driver reports a Binding) gets at most the
/// visible-directory rate from either background class, in the cap and in
/// actual admission; a Local account keeps each class's own rate.
#[test]
fn background_rates_above_visible_apply_to_local_accounts_only() {
    let p = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let scheduler = Scheduler::new(p, Tick(0));
    let visible = p.scheduler.visible_directory.requests_per_interval;
    assert!(
        p.scheduler.background_calibration.requests_per_interval > visible,
        "premise: the Local rescan budget is above the visible rate"
    );
    let binding = BindingRevision {
        connection: "c".into(),
        revision: "r".into(),
        binding: "b".into(),
        endpoint: "endpoint".into(),
        trust_epoch: 1,
    };
    let local = Account::directory(&directory(), None, PassId(1));
    let remote = Account::directory(&directory(), Some(&binding), PassId(2));
    assert!(local.local && !remote.local);
    for (class, rate) in [
        (
            BrowserInterest::BackgroundCalibration,
            p.scheduler.background_calibration.requests_per_interval,
        ),
        (
            BrowserInterest::BackgroundRecognition,
            p.scheduler.background_recognition.requests_per_interval,
        ),
    ] {
        assert_eq!(scheduler.requests_per_interval(&local, class), rate);
        assert_eq!(
            scheduler.requests_per_interval(&remote, class),
            rate.min(visible)
        );
        let mut admitted = 0u32;
        while admitted <= rate && scheduler.admit_rate(&remote, class, false, Tick(0)).is_ok() {
            admitted += 1;
        }
        assert_eq!(admitted, rate.min(visible), "{class:?} on a remote account");
    }
}
#[test]
fn fairness_selects_aged_background_and_rate_history_is_bounded() {
    let p = Policy::resolve(&fixture_policy()).unwrap();
    let scheduler = Scheduler::new(p, Tick(0));
    let a = Account::directory(&directory(), None, PassId(1));
    scheduler
        .enqueue(
            OperationId(1),
            a.clone(),
            BrowserInterest::BackgroundCalibration,
            LiveResources {
                permits: 1,
                ..LiveResources::default()
            },
            Tick(0),
        )
        .unwrap();
    scheduler
        .enqueue(
            OperationId(2),
            a.clone(),
            BrowserInterest::ForegroundDirect,
            LiveResources {
                permits: 1,
                ..LiveResources::default()
            },
            Tick(21),
        )
        .unwrap();
    assert_eq!(scheduler.next(Tick(21)).unwrap().unwrap().0, OperationId(1));
    for _ in 0..p.scheduler.foreground_direct.requests_per_interval {
        scheduler
            .admit_rate(&a, BrowserInterest::ForegroundDirect, false, Tick(0))
            .unwrap();
    }
    assert!(
        scheduler
            .admit_rate(&a, BrowserInterest::ForegroundDirect, false, Tick(0))
            .is_err()
    );
    assert!(
        scheduler
            .admit_rate(&a, BrowserInterest::ForegroundDirect, false, Tick(101))
            .is_ok()
    );
}
#[tokio::test]
async fn reset_leaves_a_valid_enumeration_pass_and_in_flight_next_intact() {
    let fake = fake(true);
    let mut b =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    let view = observed(b.command(&owner(1), observe(1)));
    pump(&mut b, 6).await;
    let pass = b
        .view(&owner(1), &view)
        .unwrap()
        .1
        .pass
        .as_ref()
        .unwrap()
        .id;
    let receipt = b.command(
        &owner(1),
        Command::Reset(BrowserResetRequest {
            request_sequence: 2,
            view,
            last_applied_sequence: 0,
            reason: BrowserResetReason::DeliveryReconnect,
            reset_id: None,
        }),
    );
    let BrowserCommandReceipt::Sequenced {
        outcome: BrowserReceiptOutcome::ResetAccepted { view },
        ..
    } = receipt
    else {
        panic!("reset")
    };
    assert_eq!(
        b.view(&owner(1), &view)
            .unwrap()
            .1
            .pass
            .as_ref()
            .unwrap()
            .id,
        pass
    );
    assert_eq!(fake.prepares.load(Ordering::SeqCst), 1);
    fake.blocked.store(false, Ordering::SeqCst);
    fake.gate.notify_one();
    pump(&mut b, 30).await;
    assert_eq!(fake.prepares.load(Ordering::SeqCst), 1);
    assert_eq!(b.view(&owner(1), &view).unwrap().0.rows.len(), 3);
}

#[test]
fn individual_attempt_timeout_is_network_failure_not_credential_expiry() {
    let clock = Arc::new(TestClock::default());
    let authority = Authority::new(
        Scheduler::new(Policy::resolve(&fixture_policy()).unwrap(), Tick(0)),
        clock.clone(),
    )
    .unwrap();
    let mut slice = slice(&directory(), CompletionRule::S3DispatchedBeforeExpiry);
    slice.generation = None;
    authority
        .register(
            &slice,
            BrowserInterest::VisibleDirectory,
            WorkCost::default(),
        )
        .unwrap();
    let mut request = intent();
    request.requested_deadline = Tick(10);
    let ticket = authority.admit_request(&slice, request).unwrap();
    clock.set(11);
    let CompletionDecision::Refused(result) = authority.complete_request(
        ticket,
        RequestOutcome {
            completed_at: Tick(11),
            result: Ok(()),
            cost: WorkCost::default(),
        },
    ) else {
        panic!("timeout")
    };
    assert_eq!(result.failure.code, BrowserErrorCode::EndpointUnavailable);
}
#[test]
fn oversubscribed_fairness_guarantees_remain_work_conserving() {
    let mut p = Policy::resolve(&fixture_policy()).unwrap();
    p.scheduler.process.permits = 1;
    let scheduler = Scheduler::new(p, Tick(0));
    let a = Account::directory(&directory(), None, PassId(1));
    for (id, class) in [
        (1, BrowserInterest::ForegroundDirect),
        (2, BrowserInterest::BackgroundCalibration),
    ] {
        scheduler
            .enqueue(
                OperationId(id),
                a.clone(),
                class,
                LiveResources {
                    permits: 1,
                    ..LiveResources::default()
                },
                Tick(0),
            )
            .unwrap();
    }
    let (_, permit) = scheduler
        .next(Tick(100))
        .unwrap()
        .expect("one eligible operation");
    drop(permit);
    assert!(scheduler.next(Tick(101)).unwrap().is_some());
}
#[test]
fn dirty_hints_coarsen_large_scopes_before_retaining_and_keep_three_watermarks_separate() {
    let d = directory();
    let mut p = Policy::resolve(&fixture_policy()).unwrap();
    p.queues.dirty = CountAndBytes {
        count: 1,
        bytes: 1024,
    };
    let mut r = Reconcile::new(p);
    let scope = NativeScope::NameBindings {
        keys: (0..1000).map(|n| entry(&format!("key-{n}")).key).collect(),
    };
    r.invalidate(&SourceInvalidation {
        directory: d,
        scope,
        extent: HintInvalidationExtent::Directory,
        reason: InvalidationReason::Changed,
        checkpoint: SourceCheckpoint::Fsevents {
            stream_incarnation: 1,
            event_id: 3,
        },
    });
    assert_eq!(r.dirty_count(), 1);
    assert_eq!(r.source_applied, SourceCheckpoint::None);
    assert!(r.applied.is_none());
}
#[tokio::test]
async fn query_change_while_running_is_applied_after_the_original_operation_drains() {
    let fake = fake(true);
    let mut b =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    let view = observed(b.command(&owner(1), observe(1)));
    pump(&mut b, 6).await;
    let Command::Observe(mut update) = observe(2) else {
        unreachable!()
    };
    update.existing = Some(view.clone());
    update.directory = BrowserDirectoryRef::ExistingObservation;
    update.query.name_filter = Some("name-2".into());
    let view = observed(b.command(&owner(1), Command::Observe(update)));
    fake.blocked.store(false, Ordering::SeqCst);
    fake.gate.notify_one();
    pump(&mut b, 40).await;
    assert_eq!(fake.prepares.load(Ordering::SeqCst), 2);
    assert_eq!(
        b.view(&owner(1), &view)
            .unwrap()
            .0
            .window(
                4,
                &BrowserQuery {
                    sort: BrowserSort::SourceOrder,
                    name_filter: Some("name-2".into())
                }
            )
            .len(),
        1
    );
}

#[tokio::test]
async fn blocked_prepare_gets_stop_at_the_reservation_deadline() {
    let fake = fake(false);
    fake.prepare_blocked.store(true, Ordering::SeqCst);
    let mut b =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    observed(b.command(&owner(1), observe(1)));
    pump(&mut b, 5).await;
    assert_eq!(fake.prepares.load(Ordering::SeqCst), 1);
    assert_eq!(fake.entered.load(Ordering::SeqCst), 0);
    fake.clock.set(20000);
    pump(&mut b, 15).await;
    assert_eq!(b.stats().running, 0);
    assert_eq!(b.stats().resources.tasks, 0);
}
#[tokio::test]
async fn revoked_root_cannot_mint_fresh_leases_on_the_old_binding() {
    let fake = fake(false);
    let binding = BindingRevision {
        connection: "c".into(),
        revision: "r".into(),
        binding: "b".into(),
        endpoint: "endpoint".into(),
        trust_epoch: 1,
    };
    *fake.binding.lock().unwrap() = Some(binding.clone());
    let mut b =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    b.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.binding = Some(binding.clone());
    b.register_root(root).unwrap();
    observed(b.command(&owner(1), observe(1)));
    pump(&mut b, 30).await;
    b.revoke(&binding);
    let count = fake.prepares.load(Ordering::SeqCst);
    assert!(matches!(
        b.command(&owner(1), observe(2)),
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Refused { .. },
            ..
        }
    ));
    pump(&mut b, 5).await;
    assert_eq!(fake.prepares.load(Ordering::SeqCst), count);
}
#[tokio::test]
async fn child_navigation_rejects_cross_root_and_parent_replacement_retires_descendants() {
    let fake = fake(false);
    fake.directories.store(true, Ordering::SeqCst);
    let mut b =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    let mut other = registration(1, true);
    other.root = BrowserRootId("other".into());
    b.register_root(other).unwrap();
    let parent = observed(b.command(&owner(1), observe(1)));
    pump(&mut b, 30).await;
    let row = b.view(&owner(1), &parent).unwrap().0.rows[0].wire.clone();
    let epoch = row.directory_binding_epoch.unwrap();
    let Command::Observe(mut request) = observe(2) else {
        unreachable!()
    };
    request.directory = BrowserDirectoryRef::Entry {
        view: parent.clone(),
        display_id: row.display_id.clone(),
        directory_binding_epoch: Some(epoch),
    };
    let child = observed(b.command(&owner(1), Command::Observe(request.clone())));
    pump(&mut b, 30).await;
    request.request_sequence = 3;
    request.root = BrowserRootId("other".into());
    assert!(matches!(
        b.command(&owner(1), Command::Observe(request)),
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Refused {
                refusal: BrowserCommandRefusal::StaleDirectoryBinding
            },
            ..
        }
    ));
    let anchor = b.view(&owner(1), &child).unwrap().0.rows[0]
        .wire
        .projection_anchor
        .clone()
        .unwrap();
    fake.incarnation.store(2, Ordering::SeqCst);
    let Command::Observe(mut refresh) = observe(4) else {
        unreachable!()
    };
    refresh.existing = Some(parent);
    refresh.directory = BrowserDirectoryRef::ExistingObservation;
    observed(b.command(&owner(1), Command::Observe(refresh)));
    pump(&mut b, 30).await;
    assert!(matches!(
        b.command(
            &owner(1),
            Command::Advance(BrowserAdvanceRequest {
                request_sequence: 5,
                view: child.clone(),
                intent: BrowserAdvanceIntent::AtAnchor {
                    view_epoch: child.epoch,
                    anchor
                }
            })
        ),
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Refused {
                refusal: BrowserCommandRefusal::StaleDirectoryBinding
            },
            ..
        }
    ));
}
#[test]
fn failed_snapshot_reservation_keeps_content_and_emits_capacity_status() {
    let mut p = Policy::resolve(&fixture_policy()).unwrap();
    p.projection.snapshot_staging_bytes = 2000;
    let mut delivery = Delivery::new(
        BrowserViewRef {
            lease: BrowserLeaseId("lease".into()),
            epoch: 1,
        },
        p,
    );
    delivery
        .publish(wire_entries(1), status(), |_| {
            BrowserRemovalReason::WindowEvicted
        })
        .unwrap();
    let initial = delivery.next_event().unwrap().unwrap();
    delivery.ack(1, initial.sequence).unwrap();
    let mut big = wire_entries(4);
    for row in &mut big {
        row.etag = Some("x".repeat(512));
    }
    let error = delivery
        .publish(big, status(), |_| BrowserRemovalReason::WindowEvicted)
        .unwrap_err();
    delivery.report_capacity(error);
    let event = delivery.next_event().unwrap().unwrap();
    let BrowserEventBody::Status { status } = event.body else {
        panic!("capacity status")
    };
    assert_eq!(
        status.committed_view,
        Some(BrowserViewVersion {
            epoch: 1,
            sequence: initial.sequence
        })
    );
    assert!(matches!(
        status.state.coverage.progress,
        BrowserProgress::CoverageLimited { .. }
    ));
}

#[tokio::test]
async fn finite_slices_transfer_continuation_payment_and_preserve_one_pass() {
    let fake = fake(false);
    fake.resumable.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.batches = 1;
    }
    let mut b = StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), policy).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    let view = observed(b.command(&owner(1), observe(1)));
    pump(&mut b, 20).await;
    let original = b
        .view(&owner(1), &view)
        .unwrap()
        .1
        .pass
        .as_ref()
        .unwrap()
        .id;
    for sequence in 2..=4 {
        let mut cursor = None;
        while let Some(event) = b.next_event(&owner(1), &view).unwrap() {
            if let BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Complete { window },
            } = &event.body
            {
                cursor = window.status.navigation.next.clone();
            }
            if let BrowserEventBody::Patch { patch } = &event.body {
                cursor = patch.status.navigation.next.clone();
            }
            if let BrowserEventBody::Status { status } = &event.body {
                cursor = status.state.navigation.next.clone();
            }
            // Pure delivery ACK here keeps control request sequences reserved
            // for advance; use command ACK in integration tests above.
            if cursor.is_some() {
                break;
            }
        }
        // Native snapshot/navigation cursor stays in the latest target; first
        // transaction is ACKed through the command ledger before advancing.
        let watermark = b.view(&owner(1), &view).unwrap().2;
        let ack_seq = sequence * 2 - 2;
        b.command(
            &owner(1),
            Command::Ack(BrowserAckRequest {
                request_sequence: ack_seq,
                view: view.clone(),
                sequence: watermark.last_sent,
            }),
        );
        if cursor.is_none()
            && let Some(event) = b.next_event(&owner(1), &view).unwrap()
        {
            cursor = match event.body {
                BrowserEventBody::Patch { patch } => patch.status.navigation.next,
                BrowserEventBody::Status { status } => status.state.navigation.next,
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { window },
                } => window.status.navigation.next,
                _ => None,
            };
        }
        let receipt = b.command(
            &owner(1),
            Command::Advance(BrowserAdvanceRequest {
                request_sequence: ack_seq + 1,
                view: view.clone(),
                intent: BrowserAdvanceIntent::Next {
                    cursor: cursor.expect("continuation cursor"),
                },
            }),
        );
        assert!(matches!(
            receipt,
            BrowserCommandReceipt::Sequenced {
                outcome: BrowserReceiptOutcome::Advanced { .. },
                ..
            }
        ));
        pump(&mut b, 20).await;
        if let Some(pass) = &b.view(&owner(1), &view).unwrap().1.pass {
            assert_eq!(pass.id, original);
        }
    }
    assert_eq!(fake.prepares.load(Ordering::SeqCst), 4);
    assert!(matches!(
        b.view(&owner(1), &view).unwrap().1.coverage.traversal,
        BrowserTraversal::CompletedTraversal { .. }
    ));
    assert_eq!(b.stats().resources.tasks, 0);
}

#[tokio::test]
async fn probes_beside_a_retained_continuation_get_their_own_budget() {
    let fake = fake(false);
    fake.resumable.store(true, Ordering::SeqCst);
    fake.same_name.store(true, Ordering::SeqCst);
    fake.probes.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.batches = 2;
    }
    let mut b = StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), policy).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    let view = observed(b.command(&owner(1), observe(1)));
    pump(&mut b, 25).await;
    assert!(b.view(&owner(1), &view).unwrap().1.has_probes());
    assert_eq!(b.stats().resources.tasks, 1);
    let event = b.next_event(&owner(1), &view).unwrap().unwrap();
    let BrowserEventBody::Snapshot {
        snapshot: BrowserSnapshot::Complete { window },
    } = event.body
    else {
        panic!("snapshot")
    };
    fake.blocked.store(true, Ordering::SeqCst);
    let receipt = b.command(
        &owner(1),
        Command::Advance(BrowserAdvanceRequest {
            request_sequence: 2,
            view: view.clone(),
            intent: BrowserAdvanceIntent::Next {
                cursor: window.status.navigation.next.unwrap(),
            },
        }),
    );
    assert!(matches!(
        receipt,
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Advanced { .. },
            ..
        }
    ));
    pump(&mut b, 8).await;
    assert_eq!(b.stats().resources.tasks, 2);
    b.remove_root(OwnerId(1), &BrowserRootId("root".into()));
    fake.blocked.store(false, Ordering::SeqCst);
    fake.gate.notify_one();
    pump(&mut b, 20).await;
    assert_eq!(b.stats().resources.tasks, 0);
}

#[test]
fn retained_quarantine_owner_callbacks_run_outside_scheduler_lock_until_actual_zero() {
    struct LateOwner {
        live: Arc<AtomicBool>,
        scheduler: Scheduler,
    }
    impl RetainedOwnership for LateOwner {
        fn live_resources(&self) -> LiveResources {
            let _usage = self.scheduler.usage();
            if self.live.load(Ordering::SeqCst) {
                LiveResources {
                    tasks: 1,
                    ..LiveResources::default()
                }
            } else {
                LiveResources::default()
            }
        }
    }
    let mut policy = Policy::resolve(&fixture_policy()).unwrap();
    policy.quarantine.per_endpoint.tasks = 1;
    let scheduler = Scheduler::new(policy, Tick(0));
    let account = Account::directory(&directory(), None, PassId(1));
    let payment = scheduler
        .reserve(
            account.clone(),
            LiveResources {
                tasks: 1,
                permits: 1,
                ..LiveResources::default()
            },
        )
        .unwrap();
    let live = Arc::new(AtomicBool::new(true));
    scheduler.retain_until_released(
        payment,
        Box::new(LateOwner {
            live: live.clone(),
            scheduler: scheduler.clone(),
        }),
        ResourceSettlement::Quarantined,
    );
    scheduler.collect_retired();
    assert_eq!(scheduler.retired_count(), 1);
    assert!(scheduler.quarantined(&account));
    live.store(false, Ordering::SeqCst);
    scheduler.collect_retired();
    assert_eq!(scheduler.retired_count(), 0);
    assert_eq!(scheduler.usage(), LiveResources::default());
}
#[test]
fn cleanup_allowance_is_separate_finite_and_cannot_zero_unreleased_work() {
    let clock = Arc::new(TestClock::default());
    let authority = Authority::new(
        Scheduler::new(Policy::resolve(&fixture_policy()).unwrap(), Tick(0)),
        clock.clone(),
    )
    .unwrap();
    let mut slice = slice(&directory(), CompletionRule::S3DispatchedBeforeExpiry);
    slice.cleanup.calls = 1;
    authority
        .register(
            &slice,
            BrowserInterest::VisibleDirectory,
            WorkCost::default(),
        )
        .unwrap();
    authority.stop(slice.id, BrowserErrorCode::Revoked);
    let cleanup = authority
        .admit_cleanup(slice.id, CleanupAction::CloseOwnedChannel)
        .unwrap();
    authority
        .complete_cleanup(
            cleanup,
            WorkCost {
                cleanup_calls: 1,
                ..WorkCost::default()
            },
        )
        .unwrap();
    assert!(
        authority
            .admit_cleanup(slice.id, CleanupAction::CloseOwnedChannel)
            .is_err()
    );
    clock.set(111);
    let settlement = authority.settle_operation(
        slice.id,
        SettlementFacts {
            omissions: Default::default(),
            capability: None,
            enumeration: None,
            projection: ProjectionSettlement::Refused,
            resources: ResourceSettlement::Released,
            live: LiveResources {
                tasks: 1,
                ..LiveResources::default()
            },
            cost: WorkCost::default(),
        },
        None,
    );
    assert_eq!(settlement.facts.resources, ResourceSettlement::Quarantined);
    assert_eq!(settlement.facts.live.tasks, 1);
}

#[tokio::test]
async fn failed_probe_preparation_preserves_the_pass_owned_by_a_continuation() {
    let fake = fake(false);
    fake.resumable.store(true, Ordering::SeqCst);
    fake.same_name.store(true, Ordering::SeqCst);
    fake.probes.store(true, Ordering::SeqCst);
    fake.fail_probes.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.batches = 2;
    }
    let mut b = StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), policy).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    let view = observed(b.command(&owner(1), observe(1)));
    pump(&mut b, 25).await;
    let pass = b
        .view(&owner(1), &view)
        .unwrap()
        .1
        .pass
        .as_ref()
        .unwrap()
        .id;
    let event = b.next_event(&owner(1), &view).unwrap().unwrap();
    let BrowserEventBody::Snapshot {
        snapshot: BrowserSnapshot::Complete { window },
    } = event.body
    else {
        panic!("snapshot")
    };
    b.command(
        &owner(1),
        Command::Advance(BrowserAdvanceRequest {
            request_sequence: 2,
            view: view.clone(),
            intent: BrowserAdvanceIntent::Next {
                cursor: window.status.navigation.next.unwrap(),
            },
        }),
    );
    pump(&mut b, 20).await;
    assert_eq!(
        b.view(&owner(1), &view)
            .unwrap()
            .1
            .pass
            .as_ref()
            .unwrap()
            .id,
        pass
    );
    assert_eq!(b.stats().resources.tasks, 1);
    b.remove_root(OwnerId(1), &BrowserRootId("root".into()));
    pump(&mut b, 5).await;
    assert_eq!(b.stats().resources.tasks, 0);
}

struct ReviewBasisDriver {
    inner: Arc<Fake>,
    truncated: AtomicBool,
}
struct ReviewBasisOperation {
    inner: FakeOperation,
    truncated: bool,
    start: Tick,
}
impl NamespaceDriver for ReviewBasisDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = ReviewBasisOperation;
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 256,
            },
        )
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.inner.source_traits(d)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        self.inner.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<usize>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<ReviewBasisOperation> {
        Ok(ReviewBasisOperation {
            start: self.inner.clock.now(),
            truncated: self.truncated.load(Ordering::SeqCst),
            inner: self.inner.begin(p, w, s, a)?,
        })
    }
}
impl NamespaceOperation for ReviewBasisOperation {
    type Continuation = usize;
    type Stop = Stop;
    fn stop_handle(&self) -> Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, d: BatchDemand) -> DriverStep {
        let step = self.inner.next(d).await;
        match step {
            DriverStep::Batch(mut b) if self.truncated => {
                // The driver explicitly discloses a known incomplete range.
                b.entries.clear();
                b.basis = CompletenessBasis::KnownTruncated;
                DriverStep::Batch(b)
            }
            DriverStep::End(mut e) => {
                e.interval.start = self.start;
                DriverStep::End(e)
            }
            other => other,
        }
    }
    async fn finish(self, r: FinishReason) -> DriverSettlement<usize> {
        self.inner.finish(r).await
    }
}
#[tokio::test]
async fn review_batch_known_truncated_must_not_withdraw_old_rows() {
    let inner = fake(false);
    let driver = Arc::new(ReviewBasisDriver {
        inner: inner.clone(),
        truncated: AtomicBool::new(false),
    });
    let mut browser =
        StorageBrowser::new(driver.clone(), inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(
        browser
            .view(&owner(1), &view)
            .unwrap()
            .0
            .rows
            .iter()
            .filter(|r| r.visible)
            .count(),
        3
    );
    inner.clock.advance();
    driver.truncated.store(true, Ordering::SeqCst);
    let Command::Observe(mut request) = observe(2) else {
        unreachable!()
    };
    request.existing = Some(view.clone());
    request.directory = BrowserDirectoryRef::ExistingObservation;
    observed(browser.command(&owner(1), Command::Observe(request)));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let (projection, reconcile, _) = browser.view(&owner(1), &view).unwrap();
    assert_eq!(
        projection.rows.iter().filter(|r| r.visible).count(),
        3,
        "known-truncated batch was lost: coverage = {:?}",
        reconcile.coverage
    );
    assert!(matches!(
        reconcile.coverage.traversal,
        BrowserTraversal::Partial { .. }
    ));
}

#[test]
fn review_retired_windows_do_not_permanently_consume_owner_capacity() {
    let fake = fake(false);
    let mut b =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    for n in 1..=16 {
        b.register_owner(owner(n)).unwrap();
        b.retire_owner(&owner(n));
    }
    assert_eq!(b.stats().leases, 0);
    assert!(
        b.register_owner(owner(17)).is_ok(),
        "all 16 former owners retired, but no capacity for a new live window"
    );
}

struct ReviewFailureDriver {
    code: BrowserErrorCode,
    prepare_failure: bool,
    clock: Arc<TestClock>,
    prepares: AtomicUsize,
    fail: AtomicBool,
}
struct ReviewFailureOperation {
    driver: Arc<ReviewFailureDriver>,
    slice: OperationSlice,
    stop: Stop,
}
impl NamespaceDriver for Arc<ReviewFailureDriver> {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = ReviewFailureOperation;
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 256,
            },
        )
    }
    fn source_traits(&self, _: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        Ok(traits())
    }
    fn new_stop_handle(&self, _: OperationId) -> Stop {
        Stop(
            Arc::new(AtomicBool::new(false)),
            Arc::new(tokio::sync::Notify::new()),
        )
    }
    async fn prepare(
        &self,
        request: PreparationRequest,
        _: Stop,
    ) -> PreparationResult<Prepared<()>> {
        self.prepares.fetch_add(1, Ordering::SeqCst);
        if self.prepare_failure && self.fail.load(Ordering::SeqCst) {
            return Err(Box::new(PreparationFailure {
                directory_observation: None,
                operation: request.id,
                binding: request.binding,
                failure: super::policy::failure(self.code),
                cost: WorkCost::default(),
                retained: None,
            }));
        }
        Ok(Prepared {
            reject_grant: crate::workspace_browser::contract::release_idle_prepared,
            request,
            started_at: self.clock.now(),
            generation: None,
            grant: (),
            reservations: Box::new(Empty),
            preparation_cost: WorkCost::default(),
        })
    }
    fn begin(
        &self,
        prepared: PreparedOperation<()>,
        _: NamespaceWork<usize>,
        stop: Stop,
        _authority: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<ReviewFailureOperation> {
        Ok(ReviewFailureOperation {
            driver: self.clone(),
            slice: prepared.slice,
            stop,
        })
    }
}
impl NamespaceOperation for ReviewFailureOperation {
    type Continuation = usize;
    type Stop = Stop;
    fn stop_handle(&self) -> Stop {
        self.stop.clone()
    }
    async fn next(&mut self, _: BatchDemand) -> DriverStep {
        if self.driver.fail.load(Ordering::SeqCst) {
            return DriverStep::Failed(super::policy::failure(self.driver.code));
        }
        let mut evidence = end(
            &self.slice.directory,
            self.slice.pass.0,
            CompletenessBasis::ServerReported,
        );
        evidence.capability_epoch = self.slice.capability_epoch;
        evidence.interval = ObservationInterval {
            start: self.driver.clock.now(),
            end: self.driver.clock.now(),
        };
        DriverStep::End(evidence)
    }
    async fn finish(self, _: FinishReason) -> DriverSettlement<usize> {
        DriverSettlement {
            continuation: None,
            settlement: Settlement::unsettled(
                self.slice.id,
                SettlementFacts {
                    omissions: Default::default(),
                    capability: None,
                    enumeration: None,
                    projection: ProjectionSettlement::Pending,
                    resources: ResourceSettlement::Released,
                    live: LiveResources::default(),
                    cost: WorkCost::default(),
                },
                None,
            ),
        }
    }
}
async fn review_failure_pump(b: &mut StorageBrowser<Arc<ReviewFailureDriver>>) {
    for _ in 0..30 {
        b.poll().unwrap();
        tokio::task::yield_now().await;
    }
}
fn review_failure_browser() -> (
    Arc<ReviewFailureDriver>,
    StorageBrowser<Arc<ReviewFailureDriver>>,
    BrowserViewRef,
) {
    review_failure_browser_with(BrowserErrorCode::PermissionDenied, false)
}
fn review_failure_browser_with(
    code: BrowserErrorCode,
    prepare_failure: bool,
) -> (
    Arc<ReviewFailureDriver>,
    StorageBrowser<Arc<ReviewFailureDriver>>,
    BrowserViewRef,
) {
    let driver = Arc::new(ReviewFailureDriver {
        code,
        prepare_failure,
        clock: Arc::new(TestClock::default()),
        prepares: AtomicUsize::new(0),
        fail: AtomicBool::new(true),
    });
    let mut b = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    b.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    b.register_root(root).unwrap();
    let view = observed(b.command(&owner(1), observe(1)));
    (driver, b, view)
}
#[tokio::test]
async fn review_permission_recheck_respects_configured_interval() {
    let (driver, mut b, _) = review_failure_browser();
    review_failure_pump(&mut b).await;
    assert_eq!(driver.prepares.load(Ordering::SeqCst), 1);
    driver.clock.set(50); // visible interval 50; permission_recheck_interval is 500.
    review_failure_pump(&mut b).await;
    assert_eq!(
        driver.prepares.load(Ordering::SeqCst),
        1,
        "permission failure must not retry at ordinary visible calibration interval"
    );
}
#[tokio::test]
async fn review_permission_recovery_is_not_permanently_progress_limited() {
    let (driver, mut b, view) = review_failure_browser();
    review_failure_pump(&mut b).await;
    driver.clock.set(500);
    review_failure_pump(&mut b).await;
    assert_eq!(driver.prepares.load(Ordering::SeqCst), 2);
    driver.fail.store(false, Ordering::SeqCst);
    driver.clock.set(10_000);
    review_failure_pump(&mut b).await;
    assert!(
        driver.prepares.load(Ordering::SeqCst) > 2,
        "server permission recovered, but two failures permanently exhausted traversal restart budget: {:?}",
        b.view(&owner(1), &view).unwrap().1.coverage.progress
    );
}

#[tokio::test]
async fn review_resident_prefix_remains_reachable_after_scan() {
    let fake = fake(false);
    let mut browser =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let Command::Observe(mut request) = observe(1) else {
        unreachable!()
    };
    request.window_rows = 1;
    let view = observed(browser.command(&owner(1), Command::Observe(request)));
    pump(&mut browser, 80).await;
    assert_eq!(browser.view(&owner(1), &view).unwrap().0.rows.len(), 3);
    let event = browser.next_event(&owner(1), &view).unwrap().unwrap();
    let BrowserEventBody::Snapshot {
        snapshot: BrowserSnapshot::Complete { window },
    } = event.body
    else {
        panic!("expected complete window")
    };
    assert_eq!(window.entries.len(), 1);
    assert!(
        window.entries[0].name.display == "name-0" || window.status.navigation.anchor.is_some(),
        "first two resident entries were never delivered and no relocation anchor is available"
    );
}

struct ReviewRangeDriver {
    inner: Arc<Fake>,
    range_only: AtomicBool,
    omissions: OmissionCounts,
}
struct ReviewRangeOperation {
    inner: FakeOperation,
    range_only: bool,
    omissions: OmissionCounts,
}
impl NamespaceDriver for ReviewRangeDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = ReviewRangeOperation;
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 256,
            },
        )
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        let mut t = self.inner.source_traits(d)?;
        t.consistency = supported(PageConsistency::NamespaceConsistentRange);
        Ok(t)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        self.inner.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<usize>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<ReviewRangeOperation> {
        Ok(ReviewRangeOperation {
            range_only: self.range_only.load(Ordering::SeqCst),
            omissions: self.omissions,
            inner: self.inner.begin(p, w, s, a)?,
        })
    }
}
impl NamespaceOperation for ReviewRangeOperation {
    type Continuation = usize;
    type Stop = Stop;
    fn stop_handle(&self) -> Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, d: BatchDemand) -> DriverStep {
        let step = self.inner.next(d).await;
        match step {
            DriverStep::Batch(mut b)
                if self.range_only
                    && b.entries
                        .first()
                        .is_some_and(|e| e.key == entry("name-0").key) =>
            {
                b.entries.clear();
                b.scope = NativeScope::KeyRange {
                    after: None,
                    through: Some(entry("name-0").key),
                };
                b.basis = CompletenessBasis::Qualified {
                    profile: "review-consistent-range".into(),
                    scope: b.scope.clone(),
                };
                b.omissions = self.omissions;
                DriverStep::Batch(b)
            }
            // A later network failure does not undo a previously qualified range.
            DriverStep::End(_) if self.range_only => DriverStep::Failed(super::policy::failure(
                BrowserErrorCode::EndpointUnavailable,
            )),
            other => other,
        }
    }
    async fn finish(self, r: FinishReason) -> DriverSettlement<usize> {
        self.inner.finish(r).await
    }
}
#[tokio::test]
async fn review_qualified_range_must_reconcile_its_retained_baseline() {
    let inner = fake(false);
    let driver = Arc::new(ReviewRangeDriver {
        inner: inner.clone(),
        range_only: AtomicBool::new(false),
        omissions: OmissionCounts::default(),
    });
    let mut browser =
        StorageBrowser::new(driver.clone(), inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(
        browser
            .view(&owner(1), &view)
            .unwrap()
            .0
            .rows
            .iter()
            .filter(|r| r.visible)
            .count(),
        3
    );
    inner.clock.advance();
    driver.range_only.store(true, Ordering::SeqCst);
    let Command::Observe(mut request) = observe(2) else {
        unreachable!()
    };
    request.existing = Some(view.clone());
    request.directory = BrowserDirectoryRef::ExistingObservation;
    observed(browser.command(&owner(1), Command::Observe(request)));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let (projection, reconcile, _) = browser.view(&owner(1), &view).unwrap();
    assert!(matches!(
        reconcile.coverage.traversal,
        BrowserTraversal::Partial { .. }
    ));
    let old = projection.find(&entry("name-0").key).unwrap();
    assert!(
        !old.visible,
        "qualified range proving name-0 missing was ignored"
    );
    assert_eq!(
        old.removal,
        Some(BrowserRemovalReason::NotObservedInQualifiedRange)
    );
}

struct ReviewBulkDriver {
    inner: Arc<Fake>,
    unordered: bool,
}
struct ReviewBulkOperation {
    inner: FakeOperation,
    first: bool,
    unordered: bool,
}
impl NamespaceDriver for ReviewBulkDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = ReviewBulkOperation;
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 256,
            },
        )
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        let mut traits = self.inner.source_traits(d)?;
        if self.unordered {
            traits.comparator = supported(BrowserComparator::NoGlobalOrder);
        }
        Ok(traits)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        self.inner.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<usize>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<ReviewBulkOperation> {
        Ok(ReviewBulkOperation {
            inner: self.inner.begin(p, w, s, a)?,
            first: true,
            unordered: self.unordered,
        })
    }
}
impl NamespaceOperation for ReviewBulkOperation {
    type Continuation = usize;
    type Stop = Stop;
    fn stop_handle(&self) -> Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, d: BatchDemand) -> DriverStep {
        if !self.first {
            return self.inner.next(d).await;
        }
        self.first = false;
        let DriverStep::Batch(mut first) = self.inner.next(d).await else {
            panic!("first batch");
        };
        for _ in 0..2 {
            let DriverStep::Batch(next) = self.inner.next(d).await else {
                panic!("batch");
            };
            first.entries.extend(next.entries);
            first.evidence.interval.end = next.evidence.interval.end;
            first.evidence.native_sequence = next.evidence.native_sequence;
        }
        if self.unordered {
            for entry in &mut first.entries {
                entry.key.comparator = BrowserComparator::NoGlobalOrder;
            }
        }
        DriverStep::Batch(first)
    }
    async fn finish(self, r: FinishReason) -> DriverSettlement<usize> {
        self.inner.finish(r).await
    }
}
#[tokio::test]
async fn review_one_native_batch_can_be_split_into_ui_windows() {
    let inner = fake(false);
    let driver = Arc::new(ReviewBulkDriver {
        inner: inner.clone(),
        unordered: false,
    });
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let Command::Observe(mut request) = observe(1) else {
        unreachable!()
    };
    request.window_rows = 1;
    let view = observed(browser.command(&owner(1), Command::Observe(request)));
    // Receive and ACK every atomic event immediately; no slow consumer involved.
    let mut request_sequence = 2;
    let mut names = Vec::new();
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
        if let Some(event) = browser.next_event(&owner(1), &view).unwrap() {
            let entries = match &event.body {
                BrowserEventBody::Snapshot {
                    snapshot: BrowserSnapshot::Complete { window },
                } => window.entries.clone(),
                BrowserEventBody::Patch { patch } => patch.upserts.clone(),
                _ => Vec::new(),
            };
            names.extend(entries.into_iter().map(|e| e.name.display));
            browser.command(
                &owner(1),
                Command::Ack(BrowserAckRequest {
                    request_sequence,
                    view: view.clone(),
                    sequence: event.sequence,
                }),
            );
            request_sequence += 1;
        }
    }
    assert!(
        names.iter().any(|n| n == "name-0"),
        "batch prefix was never delivered despite immediate event consumption"
    );
}

#[test]
fn review_unknown_type_is_not_directory_replacement_evidence() {
    let d = directory();
    let mut p = Projection::new(d.clone(), Policy::resolve(&fixture_policy()).unwrap());
    let mut child = entry("child");
    child.kind = BrowserEntryKind::Directory;
    p.apply(child, evidence(&d, 1, 2), None, Tick(2)).unwrap();
    let old_epoch = p.rows[0].wire.directory_binding_epoch;
    assert!(old_epoch.is_some());
    let mut unknown = entry("child");
    unknown.kind = BrowserEntryKind::Unknown;
    p.apply(unknown, evidence(&d, 3, 4), None, Tick(4)).unwrap();
    assert_eq!(
        p.rows[0].wire.directory_binding_epoch, old_epoch,
        "Unknown supplies no evidence of replacement"
    );
}

#[test]
fn review_missing_optional_identity_does_not_erase_replacement_witness() {
    let d = directory();
    let mut p = Projection::new(d.clone(), Policy::resolve(&fixture_policy()).unwrap());
    let mut first = entry("child");
    first.kind = BrowserEntryKind::Directory;
    first.identity = Some(NativeObjectIdentity::Local {
        device: 1,
        inode: 10,
        birth_seconds: 1,
        birth_nanos: 0,
    });
    p.apply(first, evidence(&d, 1, 2), None, Tick(2)).unwrap();
    let old_epoch = p.rows[0].wire.directory_binding_epoch;
    let mut no_identity = entry("child");
    no_identity.kind = BrowserEntryKind::Directory;
    p.apply(no_identity, evidence(&d, 3, 4), None, Tick(4))
        .unwrap();
    let mut replaced = entry("child");
    replaced.kind = BrowserEntryKind::Directory;
    replaced.identity = Some(NativeObjectIdentity::Local {
        device: 1,
        inode: 20,
        birth_seconds: 2,
        birth_nanos: 0,
    });
    p.apply(replaced, evidence(&d, 5, 6), None, Tick(6))
        .unwrap();
    assert_ne!(
        p.rows[0].wire.directory_binding_epoch, old_epoch,
        "later known inode 20 conflicts with previously witnessed inode 10"
    );
}

struct ReviewIdentityDriver {
    inner: Arc<Fake>,
    mode: AtomicUsize,
}
struct ReviewIdentityOperation {
    inner: FakeOperation,
    mode: usize,
}
impl NamespaceDriver for ReviewIdentityDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = ReviewIdentityOperation;
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 256,
            },
        )
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        let mut t = self.inner.source_traits(d)?;
        t.identity = supported(CrossOperationIdentity::DevInoBirthtime);
        t.metadata.value.as_mut().unwrap().native_identity = true;
        Ok(t)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        self.inner.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<usize>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<ReviewIdentityOperation> {
        Ok(ReviewIdentityOperation {
            mode: self.mode.load(Ordering::SeqCst),
            inner: self.inner.begin(p, w, s, a)?,
        })
    }
}
impl NamespaceOperation for ReviewIdentityOperation {
    type Continuation = usize;
    type Stop = Stop;
    fn stop_handle(&self) -> Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, d: BatchDemand) -> DriverStep {
        let step = self.inner.next(d).await;
        match step {
            DriverStep::Batch(mut b) => {
                for entry in &mut b.entries {
                    if self.mode == 1 {
                        entry.kind = BrowserEntryKind::Unknown;
                    }
                    if self.mode == 2 {
                        entry.identity = None;
                    }
                }
                DriverStep::Batch(b)
            }
            other => other,
        }
    }
    async fn finish(self, r: FinishReason) -> DriverSettlement<usize> {
        self.inner.finish(r).await
    }
}
async fn review_identity_core(unknown: bool) {
    let inner = fake(false);
    inner.directories.store(true, Ordering::SeqCst);
    let driver = Arc::new(ReviewIdentityDriver {
        inner: inner.clone(),
        mode: AtomicUsize::new(0),
    });
    let mut browser =
        StorageBrowser::new(driver.clone(), inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let parent = observed(browser.command(&owner(1), observe(1)));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let row = browser.view(&owner(1), &parent).unwrap().0.rows[0]
        .wire
        .clone();
    let epoch = row.directory_binding_epoch.unwrap();
    let Command::Observe(mut child_request) = observe(2) else {
        unreachable!()
    };
    child_request.directory = BrowserDirectoryRef::Entry {
        view: parent.clone(),
        display_id: row.display_id.clone(),
        directory_binding_epoch: Some(epoch),
    };
    let child = observed(browser.command(&owner(1), Command::Observe(child_request)));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    driver
        .mode
        .store(if unknown { 1 } else { 2 }, Ordering::SeqCst);
    let Command::Observe(mut refresh) = observe(3) else {
        unreachable!()
    };
    refresh.existing = Some(parent.clone());
    refresh.directory = BrowserDirectoryRef::ExistingObservation;
    observed(browser.command(&owner(1), Command::Observe(refresh.clone())));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    if !unknown {
        driver.mode.store(0, Ordering::SeqCst);
        inner.incarnation.store(2, Ordering::SeqCst);
        refresh.request_sequence = 4;
        observed(browser.command(&owner(1), Command::Observe(refresh)));
        for _ in 0..80 {
            browser.poll().unwrap();
            tokio::task::yield_now().await;
        }
    }
    let Command::Observe(mut check) = observe(if unknown { 4 } else { 5 }) else {
        unreachable!()
    };
    check.existing = Some(child);
    check.directory = BrowserDirectoryRef::ExistingObservation;
    check.freshness = BrowserFreshnessDemand::CachedAllowed;
    let result = browser.command(&owner(1), Command::Observe(check));
    let is_stale = matches!(
        result,
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Refused {
                refusal: BrowserCommandRefusal::StaleDirectoryBinding
            },
            ..
        }
    );
    if unknown {
        assert!(
            matches!(
                result,
                BrowserCommandReceipt::Sequenced {
                    outcome: BrowserReceiptOutcome::Observed { .. },
                    ..
                }
            ),
            "Same native identity with Unknown type incorrectly retired child: {result:?}"
        );
    } else {
        assert!(
            is_stale,
            "identity1 -> missing optional identity -> identity2 failed to retire child: {result:?}"
        );
    }
}
#[tokio::test]
async fn review_core_unknown_type_must_not_retire_bound_child() {
    review_identity_core(true).await;
}
#[tokio::test]
async fn review_core_missing_identity_must_not_hide_replacement() {
    review_identity_core(false).await;
}

fn next_page<D: NamespaceDriver + 'static>(
    browser: &mut StorageBrowser<D>,
    view: &BrowserViewRef,
    request: &mut u64,
    names: &[&str],
) -> BrowserViewStatus {
    let event = browser
        .next_event(&owner(1), view)
        .unwrap()
        .expect("page event");
    let (entries, status) = match event.body {
        BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Complete { window },
        } => (window.entries, window.status),
        BrowserEventBody::Patch { patch } => (patch.upserts, patch.status),
        other => panic!("expected changed page, got {other:?}"),
    };
    assert_eq!(
        entries
            .iter()
            .map(|e| e.name.display.as_str())
            .collect::<Vec<_>>(),
        names
    );
    let receipt = browser.command(
        &owner(1),
        Command::Ack(BrowserAckRequest {
            request_sequence: *request,
            view: view.clone(),
            sequence: event.sequence,
        }),
    );
    *request += 1;
    assert!(matches!(
        receipt,
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Acknowledged { .. },
            ..
        }
    ));
    status
}
fn page_next<D: NamespaceDriver + 'static>(
    browser: &mut StorageBrowser<D>,
    view: &BrowserViewRef,
    sequence: &mut u64,
    cursor: BrowserViewCursor,
) {
    let receipt = browser.command(
        &owner(1),
        Command::Advance(BrowserAdvanceRequest {
            request_sequence: *sequence,
            view: view.clone(),
            intent: BrowserAdvanceIntent::Next { cursor },
        }),
    );
    *sequence += 1;
    assert!(matches!(
        receipt,
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Advanced { .. },
            ..
        }
    ));
}
#[tokio::test]
async fn resident_pages_have_forward_cursors_and_only_backward_navigation_anchors() {
    for unordered in [false, true] {
        let inner = fake(false);
        let driver = Arc::new(ReviewBulkDriver {
            inner: inner.clone(),
            unordered,
        });
        let mut browser =
            StorageBrowser::new(driver, inner.clock.clone(), fixture_policy()).unwrap();
        browser.register_owner(owner(1)).unwrap();
        browser.register_root(registration(1, true)).unwrap();
        let Command::Observe(mut request) = observe(1) else {
            unreachable!()
        };
        request.window_rows = 1;
        let view = observed(browser.command(&owner(1), Command::Observe(request)));
        for _ in 0..40 {
            browser.poll().unwrap();
            tokio::task::yield_now().await;
        }
        let mut sequence = 2;
        let first = next_page(&mut browser, &view, &mut sequence, &["name-0"]);
        assert!(first.navigation.anchor.is_none());
        page_next(
            &mut browser,
            &view,
            &mut sequence,
            first.navigation.next.unwrap(),
        );
        let second = next_page(&mut browser, &view, &mut sequence, &["name-1"]);
        assert!(second.navigation.anchor.is_some());
        page_next(
            &mut browser,
            &view,
            &mut sequence,
            second.navigation.next.unwrap(),
        );
        let third = next_page(&mut browser, &view, &mut sequence, &["name-2"]);
        assert!(third.navigation.next.is_none());
        assert_eq!(third.navigation.relocation, BrowserRelocation::RetainedOnly);
        let receipt = browser.command(
            &owner(1),
            Command::Advance(BrowserAdvanceRequest {
                request_sequence: sequence,
                view: view.clone(),
                intent: BrowserAdvanceIntent::AtAnchor {
                    view_epoch: view.epoch,
                    anchor: third.navigation.anchor.unwrap(),
                },
            }),
        );
        sequence += 1;
        assert!(matches!(
            receipt,
            BrowserCommandReceipt::Sequenced {
                outcome: BrowserReceiptOutcome::Advanced { .. },
                ..
            }
        ));
        let previous = next_page(&mut browser, &view, &mut sequence, &["name-1"]);
        browser.command(
            &owner(1),
            Command::Advance(BrowserAdvanceRequest {
                request_sequence: sequence,
                view: view.clone(),
                intent: BrowserAdvanceIntent::AtAnchor {
                    view_epoch: view.epoch,
                    anchor: previous.navigation.anchor.unwrap(),
                },
            }),
        );
        sequence += 1;
        assert!(
            next_page(&mut browser, &view, &mut sequence, &["name-0"])
                .navigation
                .anchor
                .is_none()
        );
        assert_eq!(
            inner.prepares.load(Ordering::SeqCst),
            1,
            "cached paging must not reacquire a source operation"
        );
    }
}
#[tokio::test]
async fn sent_cursor_keeps_its_window_boundary_while_the_native_target_grows() {
    let inner = fake(false);
    let mut browser = StorageBrowser::new(
        Arc::new(inner.clone()),
        inner.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let Command::Observe(mut request) = observe(1) else {
        unreachable!()
    };
    request.window_rows = 2;
    let view = observed(browser.command(&owner(1), Command::Observe(request)));
    for _ in 0..30 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
        if browser.view(&owner(1), &view).unwrap().0.rows.len() == 1 {
            break;
        }
    }
    let event = browser.next_event(&owner(1), &view).unwrap().unwrap();
    let BrowserEventBody::Snapshot {
        snapshot: BrowserSnapshot::Complete { window },
    } = event.body
    else {
        panic!("snapshot")
    };
    assert_eq!(window.entries.len(), 1);
    pump(&mut browser, 40).await;
    let mut sequence = 2;
    page_next(
        &mut browser,
        &view,
        &mut sequence,
        window.status.navigation.next.unwrap(),
    );
    browser.command(
        &owner(1),
        Command::Ack(BrowserAckRequest {
            request_sequence: sequence,
            view: view.clone(),
            sequence: event.sequence,
        }),
    );
    sequence += 1;
    next_page(&mut browser, &view, &mut sequence, &["name-1", "name-2"]);
    assert_eq!(inner.prepares.load(Ordering::SeqCst), 1);
}
#[tokio::test]
async fn full_resident_capacity_keeps_the_current_prefix_and_reports_partial_coverage() {
    let inner = fake(false);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(limits) = &mut policy.projection {
        limits.resident.count = 2;
    }
    let driver = Arc::new(ReviewBulkDriver {
        inner: inner.clone(),
        unordered: false,
    });
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let Command::Observe(mut request) = observe(1) else {
        unreachable!()
    };
    request.window_rows = 1;
    let view = observed(browser.command(&owner(1), Command::Observe(request)));
    for _ in 0..40 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let mut sequence = 2;
    let first = next_page(&mut browser, &view, &mut sequence, &["name-0"]);
    assert!(matches!(
        first.coverage.traversal,
        BrowserTraversal::Partial {
            reason: BrowserLimitReason::ResidentCapacity,
            ..
        }
    ));
    page_next(
        &mut browser,
        &view,
        &mut sequence,
        first.navigation.next.unwrap(),
    );
    assert!(
        next_page(&mut browser, &view, &mut sequence, &["name-1"])
            .navigation
            .next
            .is_none()
    );
}

#[tokio::test]
async fn qualified_batches_with_any_disclosed_omission_do_not_remove_a_name() {
    for omissions in [
        OmissionCounts {
            unrepresentable: 1,
            ..OmissionCounts::default()
        },
        OmissionCounts {
            client_skipped: 1,
            ..OmissionCounts::default()
        },
        OmissionCounts {
            server_skipped: Some(1),
            ..OmissionCounts::default()
        },
        OmissionCounts {
            known_truncated: true,
            ..OmissionCounts::default()
        },
    ] {
        let inner = fake(false);
        let driver = Arc::new(ReviewRangeDriver {
            inner: inner.clone(),
            range_only: AtomicBool::new(false),
            omissions,
        });
        let mut browser =
            StorageBrowser::new(driver.clone(), inner.clock.clone(), fixture_policy()).unwrap();
        browser.register_owner(owner(1)).unwrap();
        browser.register_root(registration(1, true)).unwrap();
        let view = observed(browser.command(&owner(1), observe(1)));
        for _ in 0..40 {
            browser.poll().unwrap();
            tokio::task::yield_now().await;
        }
        inner.clock.advance();
        driver.range_only.store(true, Ordering::SeqCst);
        let Command::Observe(mut refresh) = observe(2) else {
            unreachable!()
        };
        refresh.existing = Some(view.clone());
        refresh.directory = BrowserDirectoryRef::ExistingObservation;
        observed(browser.command(&owner(1), Command::Observe(refresh)));
        for _ in 0..40 {
            browser.poll().unwrap();
            tokio::task::yield_now().await;
        }
        assert!(
            browser
                .view(&owner(1), &view)
                .unwrap()
                .0
                .find(&entry("name-0").key)
                .unwrap()
                .visible,
            "omission-qualified absence: {omissions:?}"
        );
    }
}
#[tokio::test]
async fn network_recovery_uses_capped_backoff_then_returns_to_normal_calibration() {
    for prepare_failure in [false, true] {
        let (driver, mut browser, view) =
            review_failure_browser_with(BrowserErrorCode::EndpointUnavailable, prepare_failure);
        review_failure_pump(&mut browser).await;
        for (time, count) in [
            (49, 1),
            (50, 2),
            (149, 2),
            (150, 3),
            (349, 3),
            (350, 4),
            (749, 4),
            (750, 5),
            (1549, 5),
            (1550, 6),
            (2549, 6),
            (2550, 7),
        ] {
            driver.clock.set(time);
            review_failure_pump(&mut browser).await;
            assert_eq!(
                driver.prepares.load(Ordering::SeqCst),
                count,
                "attempt at {time}, prepare failure={prepare_failure}"
            );
        }
        assert!(!matches!(
            browser.view(&owner(1), &view).unwrap().1.coverage.progress,
            BrowserProgress::ProgressLimited { .. }
        ));
        driver.fail.store(false, Ordering::SeqCst);
        driver.clock.set(3550);
        review_failure_pump(&mut browser).await;
        assert_eq!(driver.prepares.load(Ordering::SeqCst), 8);
        driver.clock.set(3599);
        review_failure_pump(&mut browser).await;
        assert_eq!(driver.prepares.load(Ordering::SeqCst), 8);
        driver.clock.set(3600);
        review_failure_pump(&mut browser).await;
        assert_eq!(driver.prepares.load(Ordering::SeqCst), 9);
    }
}
#[tokio::test]
async fn preparation_permission_failures_use_the_permission_recheck_budget() {
    let (driver, mut browser, _) =
        review_failure_browser_with(BrowserErrorCode::PermissionDenied, true);
    review_failure_pump(&mut browser).await;
    driver.clock.set(499);
    review_failure_pump(&mut browser).await;
    assert_eq!(driver.prepares.load(Ordering::SeqCst), 1);
    driver.clock.set(500);
    review_failure_pump(&mut browser).await;
    assert_eq!(driver.prepares.load(Ordering::SeqCst), 2);
}
#[tokio::test]
async fn destroying_a_window_reclaims_control_state_but_keeps_unjoined_work_paid() {
    let inner = fake(true);
    let mut browser = StorageBrowser::new(
        Arc::new(inner.clone()),
        inner.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 8).await;
    browser.destroy_window(OwnerId(1));
    assert_eq!(browser.stats().leases, 0);
    assert_eq!(browser.stats().receipts, 0);
    assert_eq!(browser.stats().resident, 0);
    assert_eq!(
        browser.stats().resources.bytes,
        Policy::resolve(&fixture_policy())
            .unwrap()
            .slice
            .retained_bytes
    );
    assert_eq!(browser.stats().resources.tasks, 1);
    assert_eq!(
        browser.view(&owner(1), &view).err(),
        Some(BrowserCommandRefusal::OwnerEpochGone)
    );
    for window in 2..=32 {
        browser.register_owner(owner(window)).unwrap();
        browser.destroy_window(OwnerId(window));
    }
    inner.clock.set(20000);
    pump(&mut browser, 5).await;
    assert_eq!(browser.stats().resources.tasks, 1);
    assert_eq!(browser.stats().quarantined, 1);
    inner.blocked.store(false, Ordering::SeqCst);
    inner.gate.notify_one();
    pump(&mut browser, 20).await;
    assert_eq!(browser.stats().resources, LiveResources::default());
}
#[tokio::test]
async fn document_replacement_keeps_root_activation_and_cannot_be_destroyed_by_old_epoch() {
    let inner = fake(true);
    let mut browser = StorageBrowser::new(
        Arc::new(inner.clone()),
        inner.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 8).await;
    let replacement = NativeOwner {
        window: OwnerId(1),
        document: OwnerDocumentEpoch(2),
    };
    browser.register_owner(replacement.clone()).unwrap();
    browser.retire_owner(&owner(1));
    let view = observed(browser.command(&replacement, observe(1)));
    pump(&mut browser, 8).await;
    assert_eq!(inner.prepares.load(Ordering::SeqCst), 2);
    assert_eq!(browser.stats().leases, 1);
    assert_eq!(browser.stats().resources.tasks, 2);
    inner.blocked.store(false, Ordering::SeqCst);
    inner.gate.notify_waiters();
    pump(&mut browser, 40).await;
    assert_eq!(browser.view(&replacement, &view).unwrap().0.rows.len(), 3);
    browser.destroy_window(OwnerId(1));
    assert_eq!(browser.stats().resources, LiveResources::default());
}

#[test]
fn snapshot_chunk_totals_match_compact_wire_events_and_an_abort_reset_needs_no_latch_id() {
    let mut policy = Policy::resolve(&fixture_policy()).unwrap();
    policy.ipc.event.count = 1;
    let view = BrowserViewRef {
        lease: BrowserLeaseId("wire-view".into()),
        epoch: 1,
    };
    let mut delivery = Delivery::new(view, policy);
    let mut rows = wire_entries(3);
    rows[0].etag = Some("quote\" / 中\n".into());
    delivery
        .publish(rows.clone(), status(), |_| {
            BrowserRemovalReason::WindowEvicted
        })
        .unwrap();
    let begin = delivery.next_event().unwrap().unwrap();
    let BrowserEventBody::Snapshot {
        snapshot:
            BrowserSnapshot::Begin {
                chunks,
                total_encoded_bytes,
                ..
            },
    } = begin.body
    else {
        panic!("Begin")
    };
    let mut bytes = 0;
    for ordinal in 0..chunks {
        let chunk = delivery.next_event().unwrap().unwrap();
        bytes += serde_json::to_vec(&chunk).unwrap().len() as u64;
        assert!(
            matches!(chunk.body,BrowserEventBody::Snapshot { snapshot: BrowserSnapshot::Chunk { ordinal: actual, .. } } if actual == ordinal)
        );
    }
    assert_eq!(bytes, total_encoded_bytes);
    let end = delivery.next_event().unwrap().unwrap();
    delivery.ack(1, end.sequence).unwrap();
    let view = delivery
        .reset(&BrowserResetRequest {
            request_sequence: 1,
            view: delivery.view.clone(),
            last_applied_sequence: end.sequence,
            reason: BrowserResetReason::DeliveryReconnect,
            reset_id: None,
        })
        .unwrap();
    assert!(matches!(
        delivery.next_event().unwrap().unwrap().body,
        BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Begin { .. }
        }
    ));
    delivery
        .require_reset(BrowserResetReason::SlowConsumer)
        .unwrap();
    let aborted = delivery.next_event().unwrap().unwrap();
    assert!(matches!(
        aborted.body,
        BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Aborted { .. }
        }
    ));
    assert!(matches!(
        delivery.next_event().unwrap().unwrap().body,
        BrowserEventBody::ResetRequired { .. }
    ));
    assert!(delivery.next_event().unwrap().is_none());
    let reset = delivery
        .reset(&BrowserResetRequest {
            request_sequence: 2,
            view,
            last_applied_sequence: aborted.sequence,
            reason: BrowserResetReason::SnapshotAborted,
            reset_id: None,
        })
        .unwrap();
    assert_eq!(
        delivery.watermark.acknowledged, 0,
        "diagnostic sequence is not ACK"
    );
    let first = delivery.next_event().unwrap().unwrap();
    assert_eq!(first.epoch, reset.epoch);
    assert_eq!(first.sequence, 1);
    assert!(matches!(
        first.body,
        BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Begin { .. }
        }
    ));
}
#[test]
fn no_ack_is_needed_before_a_first_snapshot_when_no_content_has_committed() {
    let mut delivery = Delivery::new(
        BrowserViewRef {
            lease: BrowserLeaseId("empty-view".into()),
            epoch: 1,
        },
        Policy::resolve(&fixture_policy()).unwrap(),
    );
    delivery.report_capacity(super::policy::limited(BrowserLimitReason::Bytes));
    assert!(delivery.next_event().unwrap().is_none());
    delivery
        .publish(wire_entries(1), status(), |_| {
            BrowserRemovalReason::WindowEvicted
        })
        .unwrap();
    assert_eq!(delivery.watermark.acknowledged, 0);
    assert!(matches!(
        delivery.next_event().unwrap().unwrap().body,
        BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Complete { .. }
        }
    ));
}
#[tokio::test]
async fn an_observe_query_update_starts_its_new_epoch_with_a_snapshot() {
    let inner = fake(false);
    let mut browser = StorageBrowser::new(
        Arc::new(inner.clone()),
        inner.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let old = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 30).await;
    let event = browser.next_event(&owner(1), &old).unwrap().unwrap();
    browser.command(
        &owner(1),
        Command::Ack(BrowserAckRequest {
            request_sequence: 2,
            view: old.clone(),
            sequence: event.sequence,
        }),
    );
    let Command::Observe(mut request) = observe(3) else {
        unreachable!()
    };
    request.existing = Some(old.clone());
    request.directory = BrowserDirectoryRef::ExistingObservation;
    request.query.name_filter = Some("name-1".into());
    let new = observed(browser.command(&owner(1), Command::Observe(request)));
    assert!(new.epoch > old.epoch);
    let first = browser.next_event(&owner(1), &new).unwrap().unwrap();
    assert_eq!(first.sequence, 1);
    assert!(matches!(
        first.body,
        BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Complete { .. } | BrowserSnapshot::Begin { .. }
        }
    ));
}

struct RereviewStrictFinishDriver {
    inner: Arc<Fake>,
    finishes: Arc<std::sync::Mutex<Vec<FinishReason>>>,
}
struct RereviewStrictFinishOperation {
    inner: FakeOperation,
    finishes: Arc<std::sync::Mutex<Vec<FinishReason>>>,
}
impl NamespaceDriver for RereviewStrictFinishDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = RereviewStrictFinishOperation;
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 256,
            },
        )
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.inner.source_traits(d)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        self.inner.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<usize>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation> {
        Ok(RereviewStrictFinishOperation {
            inner: self.inner.begin(p, w, s, a)?,
            finishes: self.finishes.clone(),
        })
    }
}
impl NamespaceOperation for RereviewStrictFinishOperation {
    type Stop = Stop;
    type Continuation = usize;
    fn stop_handle(&self) -> Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, d: BatchDemand) -> DriverStep {
        self.inner.next(d).await
    }
    async fn finish(self, r: FinishReason) -> DriverSettlement<usize> {
        let transfer = matches!(
            r,
            FinishReason::Partial {
                restart_required: false,
                ..
            }
        );
        self.finishes.lock().unwrap().push(r.clone());
        let mut result = self.inner.finish(r).await;
        if !transfer {
            result.continuation = None;
        }
        result
    }
}
#[tokio::test]
async fn rereview_capacity_stop_requests_partial_transfer_from_driver() {
    let inner = fake(false);
    inner.resumable.store(true, Ordering::SeqCst);
    let finishes = Arc::new(std::sync::Mutex::new(Vec::new()));
    let driver = Arc::new(RereviewStrictFinishDriver {
        inner: inner.clone(),
        finishes: finishes.clone(),
    });
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(s) = &mut policy.slice {
        s.batches = 1;
    }
    let mut b = StorageBrowser::new(driver, inner.clock.clone(), policy).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    let view = observed(b.command(&owner(1), observe(1)));
    for _ in 0..80 {
        b.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let fs = finishes.lock().unwrap();
    assert_eq!(fs.len(), 1);
    assert!(
        matches!(
            fs[0],
            FinishReason::Partial {
                restart_required: false,
                ..
            }
        ),
        "driver was told {:?}; no continuation, core coverage {:?}",
        fs[0],
        b.view(&owner(1), &view).unwrap().1.coverage
    );
}
#[tokio::test]
async fn rereview_consumed_cursor_is_not_accepted_as_a_new_advance() {
    let inner = fake(false);
    let driver = Arc::new(ReviewBulkDriver {
        inner: inner.clone(),
        unordered: false,
    });
    let mut b = StorageBrowser::new(driver, inner.clock.clone(), fixture_policy()).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    let Command::Observe(mut r) = observe(1) else {
        unreachable!()
    };
    r.window_rows = 1;
    let v = observed(b.command(&owner(1), Command::Observe(r)));
    for _ in 0..80 {
        b.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let mut seq = 2;
    let first = next_page(&mut b, &v, &mut seq, &["name-0"]);
    let cursor = first.navigation.next.unwrap();
    page_next(&mut b, &v, &mut seq, cursor.clone());
    let duplicate = b.command(
        &owner(1),
        Command::Advance(BrowserAdvanceRequest {
            request_sequence: seq,
            view: v,
            intent: BrowserAdvanceIntent::Next { cursor },
        }),
    );
    assert!(
        matches!(
            duplicate,
            BrowserCommandReceipt::Sequenced {
                outcome: BrowserReceiptOutcome::Refused {
                    refusal: BrowserCommandRefusal::InvalidCursor
                },
                ..
            }
        ),
        "same consumed cursor accepted under new request seq: {duplicate:?}"
    );
}
#[tokio::test]
async fn rereview_navigation_does_not_reannounce_spent_back_anchor() {
    let inner = fake(false);
    let driver = Arc::new(ReviewBulkDriver {
        inner: inner.clone(),
        unordered: false,
    });
    let mut b = StorageBrowser::new(driver, inner.clock.clone(), fixture_policy()).unwrap();
    b.register_owner(owner(1)).unwrap();
    b.register_root(registration(1, true)).unwrap();
    let Command::Observe(mut r) = observe(1) else {
        unreachable!()
    };
    r.window_rows = 1;
    let v = observed(b.command(&owner(1), Command::Observe(r)));
    for _ in 0..80 {
        b.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let mut seq = 2;
    let first = next_page(&mut b, &v, &mut seq, &["name-0"]);
    page_next(&mut b, &v, &mut seq, first.navigation.next.unwrap());
    let second = next_page(&mut b, &v, &mut seq, &["name-1"]);
    let spent = second.navigation.anchor.unwrap();
    let receipt = b.command(
        &owner(1),
        Command::Advance(BrowserAdvanceRequest {
            request_sequence: seq,
            view: v.clone(),
            intent: BrowserAdvanceIntent::AtAnchor {
                view_epoch: v.epoch,
                anchor: spent.clone(),
            },
        }),
    );
    seq += 1;
    assert!(matches!(
        receipt,
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Advanced { .. },
            ..
        }
    ));
    let back = next_page(&mut b, &v, &mut seq, &["name-0"]);
    page_next(&mut b, &v, &mut seq, back.navigation.next.unwrap());
    let again = next_page(&mut b, &v, &mut seq, &["name-1"]);
    assert_ne!(
        again.navigation.anchor,
        Some(spent),
        "a consumed backward token was reannounced in a later view"
    );
}

struct ReReviewKindDriver {
    inner: Arc<Fake>,
    phase: AtomicUsize,
}
struct ReReviewKindOperation {
    inner: FakeOperation,
    phase: usize,
}
impl NamespaceDriver for ReReviewKindDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = ReReviewKindOperation;
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 256,
            },
        )
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        let mut traits = self.inner.source_traits(d)?;
        traits.identity = supported(CrossOperationIdentity::DevInoBirthtime);
        traits.metadata.value.as_mut().unwrap().native_identity = true;
        Ok(traits)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        self.inner.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<usize>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<ReReviewKindOperation> {
        Ok(ReReviewKindOperation {
            phase: self.phase.load(Ordering::SeqCst),
            inner: self.inner.begin(p, w, s, a)?,
        })
    }
}
impl NamespaceOperation for ReReviewKindOperation {
    type Continuation = usize;
    type Stop = Stop;
    fn stop_handle(&self) -> Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, d: BatchDemand) -> DriverStep {
        match self.inner.next(d).await {
            DriverStep::Batch(mut batch) => {
                for entry in &mut batch.entries {
                    match self.phase {
                        0 => entry.kind = BrowserEntryKind::File,
                        1 => entry.identity = None,
                        _ => {}
                    }
                }
                DriverStep::Batch(batch)
            }
            other => other,
        }
    }
    async fn finish(self, r: FinishReason) -> DriverSettlement<usize> {
        self.inner.finish(r).await
    }
}
#[tokio::test]
async fn rereview_new_incarnation_identity_supplement_must_not_retire_its_child() {
    let inner = fake(false);
    inner.directories.store(true, Ordering::SeqCst);
    let driver = Arc::new(ReReviewKindDriver {
        inner: inner.clone(),
        phase: AtomicUsize::new(0),
    });
    let mut browser =
        StorageBrowser::new(driver.clone(), inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let parent = observed(browser.command(&owner(1), observe(1)));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(
        browser.view(&owner(1), &parent).unwrap().0.rows[0]
            .wire
            .kind,
        BrowserEntryKind::File
    );

    // One real replacement: file(identity=1) becomes directory, identity not yet supplied.
    driver.phase.store(1, Ordering::SeqCst);
    inner.incarnation.store(2, Ordering::SeqCst);
    let Command::Observe(mut refresh) = observe(2) else {
        unreachable!()
    };
    refresh.existing = Some(parent.clone());
    refresh.directory = BrowserDirectoryRef::ExistingObservation;
    observed(browser.command(&owner(1), Command::Observe(refresh.clone())));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let row = browser.view(&owner(1), &parent).unwrap().0.rows[0]
        .wire
        .clone();
    assert_eq!(row.kind, BrowserEntryKind::Directory);
    let epoch = row.directory_binding_epoch.unwrap();
    let Command::Observe(mut child_request) = observe(3) else {
        unreachable!()
    };
    child_request.directory = BrowserDirectoryRef::Entry {
        view: parent.clone(),
        display_id: row.display_id.clone(),
        directory_binding_epoch: Some(epoch),
    };
    let child = observed(browser.command(&owner(1), Command::Observe(child_request)));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }

    // Same directory now supplies its identity=2; there has been no second replacement.
    driver.phase.store(2, Ordering::SeqCst);
    refresh.request_sequence = 4;
    observed(browser.command(&owner(1), Command::Observe(refresh)));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let Command::Observe(mut check) = observe(5) else {
        unreachable!()
    };
    check.existing = Some(child);
    check.directory = BrowserDirectoryRef::ExistingObservation;
    check.freshness = BrowserFreshnessDemand::CachedAllowed;
    let receipt = browser.command(&owner(1), Command::Observe(check));
    assert!(
        matches!(
            receipt,
            BrowserCommandReceipt::Sequenced {
                outcome: BrowserReceiptOutcome::Observed { .. },
                ..
            }
        ),
        "new incarnation inherited previous file's identity and falsely replaced again: {receipt:?}"
    );
}

/// WP11b review F2 (shared core): on every source, a name the client could
/// not represent or a line it could not parse ends the Pass as
/// `UnrepresentableEntries`; only the source's own notice (a truncation
/// basis, server-reported skips) is a `ServerTruncation`, which also wins
/// when both happen. S3, Local and SFTP report client omissions; HDFS
/// reports none, so its coverage is unchanged. Scheduling is unchanged too:
/// both reasons are coverage-limited.
#[test]
fn client_omissions_are_unrepresentable_entries_and_only_server_notices_truncate() {
    let unrepresentable = OmissionCounts {
        unrepresentable: 1,
        ..OmissionCounts::default()
    };
    let skipped = OmissionCounts {
        client_skipped: 2,
        ..OmissionCounts::default()
    };
    let server_skipped = OmissionCounts {
        server_skipped: Some(1),
        ..OmissionCounts::default()
    };
    let noticed = OmissionCounts {
        known_truncated: true,
        ..OmissionCounts::default()
    };
    let both = OmissionCounts {
        unrepresentable: 1,
        known_truncated: true,
        ..OmissionCounts::default()
    };
    let cases = [
        (
            unrepresentable,
            CompletenessBasis::ServerReported,
            BrowserLimitReason::UnrepresentableEntries,
        ),
        (
            skipped,
            CompletenessBasis::ServerReported,
            BrowserLimitReason::UnrepresentableEntries,
        ),
        (
            server_skipped,
            CompletenessBasis::ServerReported,
            BrowserLimitReason::ServerTruncation,
        ),
        (
            noticed,
            CompletenessBasis::KnownTruncated,
            BrowserLimitReason::ServerTruncation,
        ),
        (
            both,
            CompletenessBasis::KnownTruncated,
            BrowserLimitReason::ServerTruncation,
        ),
    ];
    for endpoint in [
        EndpointKind::LocalVolume,
        EndpointKind::S3GeneralBucket,
        EndpointKind::S3DirectoryBucket,
        EndpointKind::S3Compatible,
        EndpointKind::Hdfs,
        EndpointKind::Sftp,
        EndpointKind::Ftps,
    ] {
        for (omissions, basis, expected) in cases.clone() {
            let directory = directory();
            let policy = Policy::resolve(&fixture_policy()).unwrap();
            let mut projection = Projection::new(directory.clone(), policy);
            let mut reconcile = Reconcile::new(policy);
            reconcile
                .begin(pass(&directory, 1, 2), &projection)
                .unwrap();
            let mut traits = traits();
            traits.endpoint = endpoint;
            reconcile.batch(
                &evidence(&directory, 3, 4),
                &NativeScope::Directory,
                1,
                omissions,
            );
            let mut evidence = end(&directory, 1, basis.clone());
            evidence.omissions = omissions;
            reconcile
                .end(evidence, &mut projection, &traits, Tick(21))
                .unwrap();
            assert_eq!(
                reconcile.coverage.traversal,
                BrowserTraversal::Partial {
                    reason: expected,
                    restart_required: true,
                },
                "{endpoint:?} {omissions:?}"
            );
            assert!(
                matches!(
                    reconcile.coverage.progress,
                    BrowserProgress::CoverageLimited { reason, .. } if reason == expected
                ),
                "{endpoint:?}: both reasons keep the coverage-limited schedule"
            );
        }
    }
}

#[test]
fn rereview_unknown_completion_is_not_evidence_of_server_truncation() {
    let directory = directory();
    let policy = Policy::resolve(&fixture_policy()).unwrap();
    let mut projection = Projection::new(directory.clone(), policy);
    let mut reconcile = Reconcile::new(policy);
    projection
        .apply(entry("old"), evidence(&directory, 1, 2), None, Tick(2))
        .unwrap();
    reconcile
        .begin(pass(&directory, 1, 2), &projection)
        .unwrap();
    reconcile
        .end(
            end(&directory, 1, CompletenessBasis::Unknown),
            &mut projection,
            &traits(),
            Tick(21),
        )
        .unwrap();
    assert!(
        projection.rows[0].visible,
        "unknown completeness cannot infer absence"
    );
    assert!(
        !matches!(
            reconcile.coverage.traversal,
            BrowserTraversal::Partial {
                reason: BrowserLimitReason::ServerTruncation,
                ..
            }
        ),
        "unknown completeness is not a known server truncation: {:?}",
        reconcile.coverage
    );
    assert!(
        !matches!(
            reconcile.coverage.progress,
            BrowserProgress::CoverageLimited { .. }
        ),
        "unknown completeness alone cannot latch a capacity limit"
    );
}

#[tokio::test]
async fn rereview_source_hints_do_not_bypass_permission_recheck_interval() {
    let (driver, mut browser, view) = review_failure_browser();
    review_failure_pump(&mut browser).await;
    assert_eq!(driver.prepares.load(Ordering::SeqCst), 1);
    let directory = browser.view(&owner(1), &view).unwrap().0.directory.clone();
    // Repeated ordinary entry changes, not an explicit user activation or a
    // native proof that directory permissions have changed.
    for time in [1, 2, 3] {
        driver.clock.set(time);
        browser.invalidate(SourceInvalidation {
            directory: directory.clone(),
            scope: NativeScope::Directory,
            extent: HintInvalidationExtent::Directory,
            reason: InvalidationReason::Changed,
            checkpoint: SourceCheckpoint::None,
        });
        review_failure_pump(&mut browser).await;
    }
    assert_eq!(
        driver.prepares.load(Ordering::SeqCst),
        1,
        "ordinary Changed hints bypassed the configured 500 ms permission retry cooldown"
    );
}
#[test]
fn rereview_delayed_positive_in_qualified_batch_is_never_inferred_missing() {
    let directory = directory();
    let policy = Policy::resolve(&fixture_policy()).unwrap();
    let mut projection = Projection::new(directory.clone(), policy);
    let mut reconcile = Reconcile::new(policy);
    projection
        .apply(entry("a"), evidence(&directory, 1, 2), None, Tick(2))
        .unwrap();
    projection
        .apply(entry("b"), evidence(&directory, 1, 2), None, Tick(2))
        .unwrap();
    reconcile
        .begin(pass(&directory, 1, 2), &projection)
        .unwrap();
    let mut source = traits();
    source.consistency = supported(PageConsistency::NamespaceConsistentRange);
    let b_scope = NativeScope::NameBinding {
        key: entry("b").key,
    };
    let b_evidence = evidence(&directory, 10, 11);
    reconcile
        .range_evidence(
            &CompletenessBasis::Qualified {
                profile: "review-range".into(),
                scope: b_scope.clone(),
            },
            &b_evidence,
            &b_scope,
            &mut projection,
            &source,
            Tick(11),
        )
        .unwrap();
    assert!(!projection.find(&entry("b").key).unwrap().visible);

    // Disjoint range a was read earlier and contains a. Its delayed delivery
    // outlives the unrelated b negative witness TTL, but never says a absent.
    let a_scope = NativeScope::NameBinding {
        key: entry("a").key,
    };
    let a_evidence = evidence(&directory, 3, 4);
    let applied = projection
        .apply_reclaiming(
            entry("a"),
            a_evidence.clone(),
            Some(PassId(1)),
            Tick(40),
            Some(&[]),
        )
        .unwrap();
    assert_eq!(applied, Applied::Uncertain);
    reconcile.batch(&a_evidence, &a_scope, 1, OmissionCounts::default());
    reconcile
        .range_evidence(
            &CompletenessBasis::Qualified {
                profile: "review-range".into(),
                scope: a_scope.clone(),
            },
            &a_evidence,
            &a_scope,
            &mut projection,
            &source,
            Tick(40),
        )
        .unwrap();
    assert!(
        projection.find(&entry("a").key).unwrap().visible,
        "a was explicitly present in the qualified batch, but its ignored positive became a false NotObserved negative"
    );
}

struct ReReviewDelayedRangeDriver {
    inner: Arc<Fake>,
    reorder: AtomicBool,
}
struct ReReviewDelayedRangeOperation {
    inner: FakeOperation,
    reorder: bool,
    delayed: Option<NativeBatch>,
}
impl NamespaceDriver for ReReviewDelayedRangeDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = ReReviewDelayedRangeOperation;
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 256,
            },
        )
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        let mut traits = self.inner.source_traits(d)?;
        traits.consistency = supported(PageConsistency::NamespaceConsistentRange);
        Ok(traits)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        self.inner.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<usize>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<ReReviewDelayedRangeOperation> {
        Ok(ReReviewDelayedRangeOperation {
            reorder: self.reorder.load(Ordering::SeqCst),
            delayed: None,
            inner: self.inner.begin(p, w, s, a)?,
        })
    }
}
impl NamespaceOperation for ReReviewDelayedRangeOperation {
    type Continuation = usize;
    type Stop = Stop;
    fn stop_handle(&self) -> Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, d: BatchDemand) -> DriverStep {
        if let Some(delayed) = self.delayed.take() {
            self.inner
                .driver
                .clock
                .set(self.inner.driver.clock.now().0 + 25);
            return DriverStep::Batch(delayed);
        }
        if self.reorder && self.inner.index == 0 {
            // Both batches use actual authority admit/complete tickets and
            // original intervals. Buffer the earlier positive before returning
            // the later disjoint negative; no clocks or evidence run backwards.
            let DriverStep::Batch(mut a) = self.inner.next(d).await else {
                panic!("first batch")
            };
            a.scope = NativeScope::NameBinding {
                key: entry("name-0").key,
            };
            a.basis = CompletenessBasis::Qualified {
                profile: "review-range".into(),
                scope: a.scope.clone(),
            };
            let DriverStep::Batch(mut b) = self.inner.next(d).await else {
                panic!("second batch")
            };
            b.entries.clear();
            b.scope = NativeScope::NameBinding {
                key: entry("name-1").key,
            };
            b.basis = CompletenessBasis::Qualified {
                profile: "review-range".into(),
                scope: b.scope.clone(),
            };
            self.delayed = Some(a);
            return DriverStep::Batch(b);
        }
        self.inner.next(d).await
    }
    async fn finish(self, r: FinishReason) -> DriverSettlement<usize> {
        self.inner.finish(r).await
    }
}
#[tokio::test]
async fn rereview_core_delayed_qualified_positive_must_not_become_absence() {
    let inner = fake(false);
    let driver = Arc::new(ReReviewDelayedRangeDriver {
        inner: inner.clone(),
        reorder: AtomicBool::new(false),
    });
    let mut browser =
        StorageBrowser::new(driver.clone(), inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(
        browser
            .view(&owner(1), &view)
            .unwrap()
            .0
            .rows
            .iter()
            .filter(|row| row.visible)
            .count(),
        3
    );
    driver.reorder.store(true, Ordering::SeqCst);
    let Command::Observe(mut refresh) = observe(2) else {
        unreachable!()
    };
    refresh.existing = Some(view.clone());
    refresh.directory = BrowserDirectoryRef::ExistingObservation;
    observed(browser.command(&owner(1), Command::Observe(refresh)));
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let (projection, _, _) = browser.view(&owner(1), &view).unwrap();
    assert!(
        !projection.find(&entry("name-1").key).unwrap().visible,
        "later qualified range should withdraw missing name-1"
    );
    let a = projection.find(&entry("name-0").key).unwrap();
    assert!(
        a.visible,
        "name-0 was explicitly positive in the delayed qualified batch; got removal {:?}",
        a.removal
    );
}

#[test]
fn pass_membership_does_not_revive_a_name_with_newer_negative_evidence() {
    let d = directory();
    let policy = Policy::resolve(&fixture_policy()).unwrap();
    let mut p = Projection::new(d.clone(), policy);
    p.apply(entry("a"), evidence(&d, 1, 2), None, Tick(2))
        .unwrap();
    let mut negative = p.rows[0].evidence.clone();
    negative.interval = ObservationInterval {
        start: Tick(10),
        end: Tick(11),
    };
    p.withdraw(
        &entry("a").key,
        negative.clone(),
        BrowserRemovalReason::AbsentInAuthorizedView,
        Tick(11),
    )
    .unwrap();
    assert_eq!(
        p.apply(entry("a"), evidence(&d, 3, 4), Some(PassId(7)), Tick(12))
            .unwrap(),
        Applied::Ignored
    );
    assert_eq!(p.rows[0].seen, Some(PassId(7)));
    assert!(!p.rows[0].visible);
    assert_eq!(p.rows[0].evidence, negative);
    assert_eq!(
        p.apply(entry("a"), evidence(&d, 3, 4), Some(PassId(8)), Tick(40))
            .unwrap(),
        Applied::Uncertain
    );
    assert_eq!(p.rows[0].seen, Some(PassId(8)));
    assert!(!p.rows[0].visible);
}
#[test]
fn returned_key_membership_keeps_full_names_facets_and_binding_fences() {
    let d = directory();
    let mut p = Projection::new(d.clone(), Policy::resolve(&fixture_policy()).unwrap());
    let mut object = entry("a");
    object.key.facet = BrowserFacet::Object;
    for e in [entry("a"), entry("a-suffix"), object.clone()] {
        p.apply(e, evidence(&d, 10, 11), None, Tick(11)).unwrap();
    }
    // Attribute order rejects this old update, but only its exact key is seen.
    assert_eq!(
        p.apply(entry("a"), evidence(&d, 1, 2), Some(PassId(1)), Tick(12))
            .unwrap(),
        Applied::Ignored
    );
    assert_eq!(p.find(&entry("a").key).unwrap().seen, Some(PassId(1)));
    assert_eq!(p.find(&entry("a-suffix").key).unwrap().seen, None);
    assert_eq!(p.find(&object.key).unwrap().seen, None);
    let other = directory();
    assert!(
        p.apply(
            object.clone(),
            evidence(&other, 12, 13),
            Some(PassId(2)),
            Tick(13)
        )
        .is_err()
    );
    let mut wrong_cap = evidence(&d, 12, 13);
    wrong_cap.capability_epoch = CapabilityEpoch(2);
    assert!(
        p.apply(object.clone(), wrong_cap, Some(PassId(2)), Tick(13))
            .is_err()
    );
    assert_eq!(p.find(&object.key).unwrap().seen, None);
}
#[test]
fn a_new_incarnation_retains_its_own_witness_for_a_later_real_replacement() {
    let d = directory();
    let mut p = Projection::new(d.clone(), Policy::resolve(&fixture_policy()).unwrap());
    let identity = |inode| NativeObjectIdentity::Local {
        device: 1,
        inode,
        birth_seconds: 1,
        birth_nanos: 0,
    };
    let mut first = entry("slot");
    first.identity = Some(identity(1));
    p.apply(first, evidence(&d, 1, 2), None, Tick(2)).unwrap();
    let mut directory_entry = entry("slot");
    directory_entry.kind = BrowserEntryKind::Directory;
    p.apply(directory_entry.clone(), evidence(&d, 3, 4), None, Tick(4))
        .unwrap();
    let second = p.rows[0].wire.directory_binding_epoch;
    directory_entry.identity = Some(identity(2));
    p.apply(directory_entry.clone(), evidence(&d, 5, 6), None, Tick(6))
        .unwrap();
    assert_eq!(p.rows[0].wire.directory_binding_epoch, second);
    directory_entry.identity = None;
    p.apply(directory_entry.clone(), evidence(&d, 7, 8), None, Tick(8))
        .unwrap();
    directory_entry.identity = Some(identity(3));
    p.apply(directory_entry, evidence(&d, 9, 10), None, Tick(10))
        .unwrap();
    assert_ne!(p.rows[0].wire.directory_binding_epoch, second);
}
#[test]
fn unknown_end_preserves_a_preexisting_limit_but_does_not_create_one() {
    let d = directory();
    let policy = Policy::resolve(&fixture_policy()).unwrap();
    let mut p = Projection::new(d.clone(), policy);
    let mut r = Reconcile::new(policy);
    r.begin(pass(&d, 1, 0), &p).unwrap();
    r.partial(BrowserLimitReason::ResidentCapacity, true, Tick(2));
    let limit = r.coverage.progress.clone();
    r.begin(pass(&d, 2, 0), &p).unwrap();
    r.end(
        end(&d, 2, CompletenessBasis::Unknown),
        &mut p,
        &traits(),
        Tick(21),
    )
    .unwrap();
    assert_eq!(r.coverage.progress, limit);
    assert!(matches!(
        r.coverage.traversal,
        BrowserTraversal::CompletedTraversal {
            basis: BrowserCompletenessBasis::Unknown
        }
    ));
}
#[tokio::test]
async fn hint_floods_respect_permission_and_network_recovery_and_success_reopens_calibration() {
    for (code, due) in [
        (BrowserErrorCode::PermissionDenied, 500),
        (BrowserErrorCode::EndpointUnavailable, 50),
        (BrowserErrorCode::Throttled, 50),
    ] {
        let (driver, mut browser, view) = review_failure_browser_with(code, false);
        review_failure_pump(&mut browser).await;
        let directory = browser.view(&owner(1), &view).unwrap().0.directory.clone();
        for time in [1, 2, 3, due - 1] {
            driver.clock.set(time);
            browser.invalidate(SourceInvalidation {
                directory: directory.clone(),
                scope: NativeScope::Directory,
                extent: HintInvalidationExtent::Directory,
                reason: InvalidationReason::Changed,
                checkpoint: SourceCheckpoint::None,
            });
            review_failure_pump(&mut browser).await;
            assert_eq!(driver.prepares.load(Ordering::SeqCst), 1);
        }
        driver.fail.store(false, Ordering::SeqCst);
        driver.clock.set(due);
        review_failure_pump(&mut browser).await;
        assert_eq!(driver.prepares.load(Ordering::SeqCst), 2);
        driver.clock.set(due + 1);
        browser.invalidate(SourceInvalidation {
            directory,
            scope: NativeScope::Directory,
            extent: HintInvalidationExtent::Directory,
            reason: InvalidationReason::Changed,
            checkpoint: SourceCheckpoint::None,
        });
        review_failure_pump(&mut browser).await;
        assert_eq!(driver.prepares.load(Ordering::SeqCst), 3);
    }
}

#[test]
fn consumed_navigation_is_filtered_from_later_status_and_reissued_with_a_fresh_token() {
    use super::navigation::NavigationTargets;
    let mut delivery = Delivery::new(
        BrowserViewRef {
            lease: BrowserLeaseId("navigation".into()),
            epoch: 1,
        },
        Policy::resolve(&fixture_policy()).unwrap(),
    );
    let rows = wire_entries(1);
    let targets = NavigationTargets {
        next: Some(rows[0].display_id.clone()),
        earlier: None,
    };
    delivery
        .publish_navigation(rows.clone(), status(), targets.clone(), |_| {
            BrowserRemovalReason::WindowEvicted
        })
        .unwrap();
    let event = delivery.next_event().unwrap().unwrap();
    let BrowserEventBody::Snapshot {
        snapshot: BrowserSnapshot::Complete { window },
    } = event.body
    else {
        panic!("snapshot")
    };
    let spent = window.status.navigation.next.unwrap();
    delivery.ack(1, event.sequence).unwrap();
    delivery.prepare_next(&spent).unwrap().consume().unwrap();
    assert!(matches!(
        delivery.prepare_next(&spent),
        Err(BrowserCommandRefusal::InvalidCursor)
    ));
    delivery.report_capacity(super::policy::limited(BrowserLimitReason::Bytes));
    let event = delivery.next_event().unwrap().unwrap();
    let BrowserEventBody::Status { status: capacity } = event.body else {
        panic!("status")
    };
    assert!(capacity.state.navigation.next.is_none());
    delivery.ack(1, event.sequence).unwrap();
    delivery
        .publish_navigation(rows, status(), targets, |_| {
            BrowserRemovalReason::WindowEvicted
        })
        .unwrap();
    let event = delivery.next_event().unwrap().unwrap();
    let BrowserEventBody::Status { status: renewed } = event.body else {
        panic!("status")
    };
    let fresh = renewed.state.navigation.next.unwrap();
    assert_ne!(fresh, spent);
    assert!(delivery.prepare_next(&fresh).is_ok());
}
#[tokio::test]
async fn navigation_replay_is_idempotent_but_new_requests_cannot_reuse_a_consumed_token() {
    let inner = fake(false);
    let driver = Arc::new(ReviewBulkDriver {
        inner: inner.clone(),
        unordered: false,
    });
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let Command::Observe(mut request) = observe(1) else {
        unreachable!()
    };
    request.window_rows = 1;
    let view = observed(browser.command(&owner(1), Command::Observe(request)));
    for _ in 0..40 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let mut sequence = 2;
    let first = next_page(&mut browser, &view, &mut sequence, &["name-0"]);
    let request = BrowserAdvanceRequest {
        request_sequence: sequence,
        view: view.clone(),
        intent: BrowserAdvanceIntent::Next {
            cursor: first.navigation.next.unwrap(),
        },
    };
    let accepted = browser.command(&owner(1), Command::Advance(request.clone()));
    assert_eq!(
        browser.command(&owner(1), Command::Advance(request.clone())),
        accepted
    );
    let mut duplicate = request;
    duplicate.request_sequence += 1;
    assert!(matches!(
        browser.command(&owner(1), Command::Advance(duplicate)),
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Refused {
                refusal: BrowserCommandRefusal::InvalidCursor
            },
            ..
        }
    ));
}
#[tokio::test]
async fn back_navigation_records_stay_bounded_and_spent_anchors_never_return() {
    let inner = fake(false);
    let driver = Arc::new(ReviewBulkDriver {
        inner: inner.clone(),
        unordered: false,
    });
    let policy = fixture_policy();
    let limit = Policy::resolve(&policy).unwrap().projection.cursors.count;
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let Command::Observe(mut request) = observe(1) else {
        unreachable!()
    };
    request.window_rows = 1;
    let view = observed(browser.command(&owner(1), Command::Observe(request)));
    for _ in 0..40 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let mut sequence = 2;
    let mut current = next_page(&mut browser, &view, &mut sequence, &["name-0"]);
    let mut last_anchor = None;
    for _ in 0..500 {
        page_next(
            &mut browser,
            &view,
            &mut sequence,
            current.navigation.next.unwrap(),
        );
        current = next_page(&mut browser, &view, &mut sequence, &["name-1"]);
        let anchor = current.navigation.anchor.unwrap();
        assert_ne!(Some(anchor.clone()), last_anchor);
        let receipt = browser.command(
            &owner(1),
            Command::Advance(BrowserAdvanceRequest {
                request_sequence: sequence,
                view: view.clone(),
                intent: BrowserAdvanceIntent::AtAnchor {
                    view_epoch: view.epoch,
                    anchor: anchor.clone(),
                },
            }),
        );
        sequence += 1;
        assert!(matches!(
            receipt,
            BrowserCommandReceipt::Sequenced {
                outcome: BrowserReceiptOutcome::Advanced { .. },
                ..
            }
        ));
        last_anchor = Some(anchor);
        current = next_page(&mut browser, &view, &mut sequence, &["name-0"]);
        assert!(browser.stats().navigation_records <= limit);
    }
    assert_eq!(inner.prepares.load(Ordering::SeqCst), 1);
}
#[tokio::test]
async fn an_evicted_back_window_refuses_its_anchor_with_retained_only_relocation() {
    let mut inner = fake(false);
    Arc::get_mut(&mut inner).unwrap().total = 6;
    inner.resumable.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.batches = 1;
    }
    let mut browser =
        StorageBrowser::new(Arc::new(inner.clone()), inner.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let Command::Observe(mut request) = observe(1) else {
        unreachable!()
    };
    request.window_rows = 1;
    let view = observed(browser.command(&owner(1), Command::Observe(request)));
    pump(&mut browser, 25).await;
    let old_id = browser.view(&owner(1), &view).unwrap().0.rows[0]
        .wire
        .display_id
        .clone();
    let mut sequence = 2;
    let mut current = next_page(&mut browser, &view, &mut sequence, &["name-0"]);
    let mut old_anchor = None;
    for name in ["name-1", "name-2", "name-3", "name-4"] {
        page_next(
            &mut browser,
            &view,
            &mut sequence,
            current.navigation.next.unwrap(),
        );
        pump(&mut browser, 25).await;
        current = next_page(&mut browser, &view, &mut sequence, &[name]);
        if old_anchor.is_none() {
            old_anchor = current.navigation.anchor.clone();
        }
    }
    assert!(
        browser
            .view(&owner(1), &view)
            .unwrap()
            .0
            .by_id(&old_id)
            .is_none()
    );
    let receipt = browser.command(
        &owner(1),
        Command::Advance(BrowserAdvanceRequest {
            request_sequence: sequence,
            view: view.clone(),
            intent: BrowserAdvanceIntent::AtAnchor {
                view_epoch: view.epoch,
                anchor: old_anchor.unwrap(),
            },
        }),
    );
    assert!(matches!(
        receipt,
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Refused {
                refusal: BrowserCommandRefusal::AnchorEvicted {
                    relocation: BrowserRelocation::RetainedOnly
                }
            },
            ..
        }
    ));
    browser.destroy_window(OwnerId(1));
    pump(&mut browser, 10).await;
}
#[tokio::test]
async fn hard_stops_never_request_continuation_transfer_even_from_a_resumable_driver() {
    for reason in [
        StopReason::OwnerReleased,
        StopReason::Cancelled,
        StopReason::Revoked,
        StopReason::Rebinding,
    ] {
        let inner = fake(true);
        inner.resumable.store(true, Ordering::SeqCst);
        let binding = BindingRevision {
            connection: "c".into(),
            revision: "r".into(),
            binding: "b".into(),
            endpoint: "endpoint".into(),
            trust_epoch: 1,
        };
        *inner.binding.lock().unwrap() = Some(binding.clone());
        let finishes = Arc::new(std::sync::Mutex::new(Vec::new()));
        let driver = Arc::new(RereviewStrictFinishDriver {
            inner: inner.clone(),
            finishes: finishes.clone(),
        });
        let mut browser =
            StorageBrowser::new(driver, inner.clock.clone(), fixture_policy()).unwrap();
        browser.register_owner(owner(1)).unwrap();
        let mut root = registration(1, true);
        root.binding = Some(binding.clone());
        browser.register_root(root).unwrap();
        let view = observed(browser.command(&owner(1), observe(1)));
        for _ in 0..10 {
            browser.poll().unwrap();
            tokio::task::yield_now().await;
        }
        match reason {
            StopReason::OwnerReleased => {
                browser.command(
                    &owner(1),
                    Command::Release(BrowserReleaseRequest {
                        request_sequence: 2,
                        view,
                    }),
                );
            }
            StopReason::Cancelled => {
                let Command::Observe(mut update) = observe(2) else {
                    unreachable!()
                };
                update.existing = Some(view);
                update.directory = BrowserDirectoryRef::ExistingObservation;
                update.query.name_filter = Some("name-2".into());
                browser.command(&owner(1), Command::Observe(update));
            }
            StopReason::Revoked => browser.revoke(&binding),
            StopReason::Rebinding => {
                let mut root = registration(1, true);
                root.binding = Some(binding);
                browser.rebind_root(root).unwrap();
            }
            _ => unreachable!(),
        }
        inner.blocked.store(false, Ordering::SeqCst);
        inner.gate.notify_waiters();
        for _ in 0..60 {
            browser.poll().unwrap();
            tokio::task::yield_now().await;
        }
        assert_eq!(
            finishes.lock().unwrap().first(),
            Some(&FinishReason::Stopped(reason))
        );
        browser.destroy_window(OwnerId(1));
        for _ in 0..10 {
            browser.poll().unwrap();
            tokio::task::yield_now().await;
        }
        assert_eq!(browser.stats().resources.tasks, 0);
    }
}
#[tokio::test]
async fn a_drained_deadline_pause_requests_partial_transfer() {
    let inner = fake(true);
    inner.resumable.store(true, Ordering::SeqCst);
    let finishes = Arc::new(std::sync::Mutex::new(Vec::new()));
    let driver = Arc::new(RereviewStrictFinishDriver {
        inner: inner.clone(),
        finishes: finishes.clone(),
    });
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.wall = Duration::from_millis(10);
    }
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    observed(browser.command(&owner(1), observe(1)));
    for _ in 0..10 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    inner.clock.set(11);
    browser.poll().unwrap();
    inner.blocked.store(false, Ordering::SeqCst);
    inner.gate.notify_one();
    for _ in 0..30 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(
        finishes.lock().unwrap().first(),
        Some(&FinishReason::Partial {
            reason: BrowserLimitReason::Deadline,
            restart_required: false
        })
    );
    browser.destroy_window(OwnerId(1));
    assert_eq!(browser.stats().resources.tasks, 0);
}

struct Review3TransferredCursor {
    index: usize,
    live: Arc<AtomicBool>,
}
impl Drop for Review3TransferredCursor {
    fn drop(&mut self) {
        self.live.store(false, Ordering::SeqCst);
    }
}
struct Review3CursorWatch(Arc<AtomicBool>);
impl RetainedOwnership for Review3CursorWatch {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: u64::from(self.0.load(Ordering::SeqCst)),
            ..LiveResources::default()
        }
    }
}
struct Review3CursorDriver {
    inner: Arc<Fake>,
}
struct Review3CursorOperation {
    inner: FakeOperation,
}
impl NamespaceDriver for Review3CursorDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = Review3TransferredCursor;
    type Operation = Review3CursorOperation;
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 256,
            },
        )
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.inner.source_traits(d)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        self.inner.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<Self::Continuation>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation> {
        let w = match w {
            NamespaceWork::Enumerate(EnumerationStart::Beginning) => {
                NamespaceWork::Enumerate(EnumerationStart::Beginning)
            }
            NamespaceWork::Enumerate(EnumerationStart::StartAfter(key)) => {
                NamespaceWork::Enumerate(EnumerationStart::StartAfter(key))
            }
            NamespaceWork::Enumerate(EnumerationStart::Continuation(cursor)) => {
                NamespaceWork::Enumerate(EnumerationStart::Continuation(cursor.index))
            }
            NamespaceWork::Probes(batch) => NamespaceWork::Probes(batch),
        };
        Ok(Review3CursorOperation {
            inner: self.inner.begin(p, w, s, a)?,
        })
    }
}
impl NamespaceOperation for Review3CursorOperation {
    type Stop = Stop;
    type Continuation = Review3TransferredCursor;
    fn stop_handle(&self) -> Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, d: BatchDemand) -> DriverStep {
        self.inner.next(d).await
    }
    async fn finish(self, reason: FinishReason) -> DriverSettlement<Self::Continuation> {
        let inner = self.inner;
        let transfer = inner.driver.spontaneous_cancel.load(Ordering::SeqCst)
            || matches!(
                reason,
                FinishReason::Partial {
                    restart_required: false,
                    ..
                }
            );
        let live = Arc::new(AtomicBool::new(transfer));
        let continuation = transfer.then(|| Review3TransferredCursor {
            index: inner.index,
            live: live.clone(),
        });
        // Exactly S3's input to authority: no unfinished task/socket; only the
        // observation's paid token remains. Preserve authority's returned facts.
        let mut settlement = Settlement::unsettled(
            inner.slice.id,
            SettlementFacts {
                omissions: Default::default(),
                capability: None,
                enumeration: None,
                projection: ProjectionSettlement::Pending,
                resources: if transfer {
                    ResourceSettlement::TransferredToObservation
                } else {
                    ResourceSettlement::Released
                },
                live: LiveResources {
                    bytes: u64::from(transfer),
                    ..LiveResources::default()
                },
                cost: WorkCost::default(),
            },
            None,
        );
        if transfer {
            settlement.remaining = Some(Box::new(Review3CursorWatch(live)));
        }
        DriverSettlement {
            settlement,
            continuation,
        }
    }
}
#[tokio::test]
async fn review3_legal_transferred_cursor_does_not_quarantine_its_endpoint() {
    let inner = fake(false);
    inner.resumable.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.batches = 1;
    }
    let driver = Arc::new(Review3CursorDriver {
        inner: inner.clone(),
    });
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    browser.register_root(root).unwrap();
    observed(browser.command(&owner(1), observe(1)));
    for _ in 0..40 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(inner.prepares.load(Ordering::SeqCst), 1);
    assert_eq!(browser.stats().running, 0);
    assert_eq!(browser.stats().quarantined, 0);
    assert!(browser.stats().resources.bytes > 0);
    inner.clock.set(500);
    for _ in 0..40 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert!(
        inner.prepares.load(Ordering::SeqCst) > 1,
        "a transferred cursor, with no unfinished task/socket, permanently blocks its next Slice as quarantine: {:?}",
        browser.stats()
    );
    assert_eq!(browser.stats().quarantined, 0);
    browser.destroy_window(OwnerId(1));
    for _ in 0..10 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(browser.stats().resources, LiveResources::default());
}
struct Review3DeadlineDriver {
    inner: Arc<Fake>,
    finishes: Arc<std::sync::Mutex<Vec<FinishReason>>>,
}
struct Review3DeadlineOperation {
    inner: FakeOperation,
    finishes: Arc<std::sync::Mutex<Vec<FinishReason>>>,
}
impl NamespaceDriver for Review3DeadlineDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = Review3DeadlineOperation;
    fn child_locator(
        &self,
        parent: &DirectoryBinding,
        entry: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        path_child_locator(
            parent,
            entry,
            LocatorLimits {
                raw_name_bytes: MAX_BROWSER_RAW_NAME_BYTES,
                locator_bytes: 4096,
                metadata_bytes: 4096,
                depth: 256,
            },
        )
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.inner.source_traits(d)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        self.inner.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<usize>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation> {
        Ok(Review3DeadlineOperation {
            inner: self.inner.begin(p, w, s, a)?,
            finishes: self.finishes.clone(),
        })
    }
}
impl NamespaceOperation for Review3DeadlineOperation {
    type Stop = Stop;
    type Continuation = usize;
    fn stop_handle(&self) -> Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, d: BatchDemand) -> DriverStep {
        if self.inner.index == 1 && !self.inner.stop.0.load(Ordering::SeqCst) {
            self.inner.driver.blocked.store(true, Ordering::SeqCst);
        }
        match self.inner.next(d).await {
            DriverStep::Stopped if self.inner.driver.clock.now() >= self.inner.slice.deadline => {
                DriverStep::Failed(super::policy::failure(BrowserErrorCode::OperationExpired))
            }
            step => step,
        }
    }
    async fn finish(self, r: FinishReason) -> DriverSettlement<usize> {
        self.finishes.lock().unwrap().push(r.clone());
        self.inner.finish(r).await
    }
}
#[tokio::test]
async fn review3_s3_shaped_deadline_failure_can_still_request_pause_transfer() {
    let inner = fake(false);
    inner.resumable.store(true, Ordering::SeqCst);
    let finishes = Arc::new(std::sync::Mutex::new(Vec::new()));
    let driver = Arc::new(Review3DeadlineDriver {
        inner: inner.clone(),
        finishes: finishes.clone(),
    });
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(s) = &mut policy.slice {
        s.wall = Duration::from_millis(10);
    }
    let mut b = StorageBrowser::new(driver, inner.clock.clone(), policy).unwrap();
    b.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    b.register_root(root).unwrap();
    let view = observed(b.command(&owner(1), observe(1)));
    for _ in 0..10 {
        b.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let pass = b
        .view(&owner(1), &view)
        .unwrap()
        .1
        .pass
        .as_ref()
        .unwrap()
        .id;
    inner.clock.set(11);
    b.poll().unwrap();
    inner.blocked.store(false, Ordering::SeqCst);
    inner.gate.notify_one();
    for _ in 0..30 {
        b.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(
        finishes.lock().unwrap().first(),
        Some(&FinishReason::Partial {
            reason: BrowserLimitReason::Deadline,
            restart_required: false
        })
    );
    assert_eq!(
        b.view(&owner(1), &view)
            .unwrap()
            .1
            .pass
            .as_ref()
            .unwrap()
            .id,
        pass
    );
    assert!(matches!(
        b.view(&owner(1), &view).unwrap().1.coverage.traversal,
        BrowserTraversal::Partial {
            reason: BrowserLimitReason::Deadline,
            restart_required: false
        }
    ));
    inner.clock.set(500);
    for _ in 0..10 {
        b.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(
        inner.prepares.load(Ordering::SeqCst),
        2,
        "the saved checkpoint can start a new Slice"
    );
    assert_eq!(
        b.view(&owner(1), &view)
            .unwrap()
            .1
            .pass
            .as_ref()
            .unwrap()
            .id,
        pass
    );
    b.destroy_window(OwnerId(1));
    inner.blocked.store(false, Ordering::SeqCst);
    inner.gate.notify_one();
    for _ in 0..30 {
        b.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(b.stats().resources, LiveResources::default());
}
#[tokio::test]
async fn review3_revocation_of_a_queued_completed_batch_is_not_downgraded_to_capacity() {
    let inner = fake(false);
    inner.resumable.store(true, Ordering::SeqCst);
    let binding = BindingRevision {
        connection: "c".into(),
        revision: "r".into(),
        binding: "b".into(),
        endpoint: "endpoint".into(),
        trust_epoch: 1,
    };
    *inner.binding.lock().unwrap() = Some(binding.clone());
    let finishes = Arc::new(std::sync::Mutex::new(Vec::new()));
    let driver = Arc::new(RereviewStrictFinishDriver {
        inner: inner.clone(),
        finishes: finishes.clone(),
    });
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(s) = &mut policy.slice {
        s.batches = 1;
    }
    let mut b = StorageBrowser::new(driver, inner.clock.clone(), policy).unwrap();
    b.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.binding = Some(binding.clone());
    b.register_root(root).unwrap();
    let view = observed(b.command(&owner(1), observe(1)));
    b.poll().unwrap();
    // Run the producer only: Ready fills the handoff channel, then next() has
    // completed its bounded batch before the core is allowed to consume it.
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    assert_eq!(inner.entered.load(Ordering::SeqCst), 1);
    assert_eq!(b.view(&owner(1), &view).unwrap().0.rows.len(), 0);
    b.revoke(&binding);
    for _ in 0..60 {
        b.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(
        b.view(&owner(1), &view).unwrap().0.rows.len(),
        0,
        "late projection must remain refused"
    );
    assert_eq!(
        finishes.lock().unwrap().first(),
        Some(&FinishReason::Stopped(StopReason::Revoked)),
        "late commit refusal must not replace the hard revoke fence with capacity pause"
    );
}

#[test]
fn observation_transfer_preserves_live_payment_but_pending_tickets_still_drain() {
    for (pending, now, unfinished) in [
        (false, 0, ResourceSettlement::Draining),
        (true, 0, ResourceSettlement::Draining),
        (false, 111, ResourceSettlement::Quarantined),
        (true, 111, ResourceSettlement::Quarantined),
    ] {
        let clock = Arc::new(TestClock::default());
        let authority = Authority::new(
            Scheduler::new(Policy::resolve(&fixture_policy()).unwrap(), Tick(0)),
            clock.clone(),
        )
        .unwrap();
        let slice = slice(&directory(), CompletionRule::S3DispatchedBeforeExpiry);
        authority
            .register(
                &slice,
                BrowserInterest::VisibleDirectory,
                WorkCost::default(),
            )
            .unwrap();
        let ticket = pending.then(|| authority.admit_request(&slice, intent()).unwrap());
        let live = LiveResources {
            bytes: 1,
            ..LiveResources::default()
        };
        clock.set(now);
        let settlement = authority.settle_operation(
            slice.id,
            SettlementFacts {
                omissions: Default::default(),
                capability: None,
                enumeration: None,
                projection: ProjectionSettlement::Pending,
                resources: ResourceSettlement::TransferredToObservation,
                live,
                cost: WorkCost::default(),
            },
            None,
        );
        assert_eq!(
            settlement.facts.resources,
            if pending {
                unfinished
            } else {
                ResourceSettlement::TransferredToObservation
            }
        );
        assert_eq!(settlement.facts.live, live);
        if let Some(ticket) = ticket {
            assert!(authority.retire(slice.id).is_err());
            let _ = authority.complete_request(
                ticket,
                RequestOutcome {
                    completed_at: clock.now(),
                    result: Err(super::policy::failure(BrowserErrorCode::OperationExpired)),
                    cost: WorkCost::default(),
                },
            );
        }
        authority.retire(slice.id).unwrap();
    }
}

#[test]
fn observation_watch_is_paid_without_quarantine_until_last_owner_release() {
    let scheduler = Scheduler::new(Policy::resolve(&fixture_policy()).unwrap(), Tick(0));
    let account = Account::directory(&directory(), None, PassId(1));
    let live = Arc::new(AtomicBool::new(true));
    let paid = LiveResources {
        bytes: 1,
        ..LiveResources::default()
    };
    let payment = scheduler.reserve(account.clone(), paid).unwrap();
    scheduler.retain_until_released(
        payment,
        Box::new(Review3CursorWatch(live.clone())),
        ResourceSettlement::TransferredToObservation,
    );
    scheduler.collect_retired();
    assert_eq!(scheduler.usage(), paid);
    assert_eq!(scheduler.retired_count(), 0);
    assert!(!scheduler.quarantined(&account));
    live.store(false, Ordering::SeqCst);
    scheduler.collect_retired();
    assert_eq!(scheduler.usage(), LiveResources::default());
}

#[tokio::test]
async fn completed_transfer_leaves_quarantine_only_after_the_runner_exits() {
    let inner = fake(true);
    inner.resumable.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.wall = Duration::from_millis(10);
    }
    let driver = Arc::new(Review3CursorDriver {
        inner: inner.clone(),
    });
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    observed(browser.command(&owner(1), observe(1)));
    for _ in 0..10 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(inner.entered.load(Ordering::SeqCst), 1);
    inner.clock.set(30);
    browser.poll().unwrap();
    assert_eq!(browser.stats().quarantined, 1);
    assert_eq!(browser.stats().resources.tasks, 1);
    inner.blocked.store(false, Ordering::SeqCst);
    inner.gate.notify_one();
    for _ in 0..40 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(browser.stats().running, 0);
    assert_eq!(browser.stats().quarantined, 0);
    assert_eq!(
        browser.stats().resources.tasks,
        1,
        "continuation retains its original payment"
    );
    browser.destroy_window(OwnerId(1));
    browser.poll().unwrap();
    assert_eq!(browser.stats().resources, LiveResources::default());
}

#[test]
fn transferred_ownership_cannot_clear_an_exceeded_resource_envelope() {
    let scheduler = Scheduler::new(Policy::resolve(&fixture_policy()).unwrap(), Tick(0));
    let account = Account::directory(&directory(), None, PassId(1));
    let live = Arc::new(AtomicBool::new(true));
    let payment = scheduler
        .reserve(account.clone(), LiveResources::default())
        .unwrap();
    scheduler.retain_until_released(
        payment.clone(),
        Box::new(Review3CursorWatch(live.clone())),
        ResourceSettlement::TransferredToObservation,
    );
    payment.finish_transfer();
    assert_eq!(scheduler.usage().bytes, 1);
    assert_eq!(scheduler.retired_count(), 1);
    drop(payment);
    live.store(false, Ordering::SeqCst);
    scheduler.collect_retired();
    assert_eq!(scheduler.usage(), LiveResources::default());
}

#[tokio::test]
async fn revocation_after_a_pending_deadline_remains_the_final_hard_stop() {
    let inner = fake(true);
    inner.resumable.store(true, Ordering::SeqCst);
    let binding = BindingRevision {
        connection: "c".into(),
        revision: "r".into(),
        binding: "b".into(),
        endpoint: "endpoint".into(),
        trust_epoch: 1,
    };
    *inner.binding.lock().unwrap() = Some(binding.clone());
    let finishes = Arc::new(std::sync::Mutex::new(Vec::new()));
    let driver = Arc::new(RereviewStrictFinishDriver {
        inner: inner.clone(),
        finishes: finishes.clone(),
    });
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.wall = Duration::from_millis(10);
    }
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.binding = Some(binding.clone());
    browser.register_root(root).unwrap();
    observed(browser.command(&owner(1), observe(1)));
    for _ in 0..10 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    inner.clock.set(11);
    browser.poll().unwrap();
    browser.revoke(&binding);
    inner.blocked.store(false, Ordering::SeqCst);
    inner.gate.notify_one();
    for _ in 0..30 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    assert_eq!(
        finishes.lock().unwrap().first(),
        Some(&FinishReason::Stopped(StopReason::Revoked))
    );
    assert_eq!(browser.stats().resources.tasks, 0);
}

#[tokio::test]
async fn request_budget_exhaustion_keeps_a_resumable_pass() {
    // Final WP2 review: the actual admission gate, as in S3 fetch, ends this
    // Slice after its first request while batch and entry ceilings are larger.
    let inner = fake(false);
    inner.resumable.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.logical_requests = 1;
        slice.physical_attempts = 1;
        slice.batches = 1000;
        slice.entries = 1000;
    }
    let mut browser =
        StorageBrowser::new(Arc::new(inner.clone()), inner.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    let original_pass = browser
        .view(&owner(1), &view)
        .unwrap()
        .1
        .pass
        .as_ref()
        .unwrap()
        .id;
    pump(&mut browser, 50).await;
    let (projection, reconcile, _) = browser.view(&owner(1), &view).unwrap();
    assert_eq!(projection.rows.len(), 1);
    assert_eq!(
        reconcile.pass.as_ref().map(|pass| pass.id),
        Some(original_pass),
        "a per-Slice request budget discarded a valid checkpoint: {:?}",
        reconcile.coverage
    );
    // The view reports a resumable pause; the core names a Capacity pause
    // Entries, while the Driver's finish carries the Requests axis.
    assert!(
        matches!(
            reconcile.coverage.traversal,
            BrowserTraversal::Partial {
                restart_required: false,
                ..
            }
        ),
        "{:?}",
        reconcile.coverage.traversal
    );
}

#[test]
fn cr1_stream_delivery_fence_never_spends_another_request_and_revoke_rejects_a_cut() {
    let clock = Arc::new(TestClock::default());
    let authority = Authority::new(
        Scheduler::new(Policy::resolve(&fixture_policy()).unwrap(), Tick(0)),
        clock.clone(),
    )
    .unwrap();
    let mut operation = slice(&directory(), CompletionRule::S3DispatchedBeforeExpiry);
    operation.limits.physical_attempts = 1;
    authority
        .register(
            &operation,
            BrowserInterest::ForegroundDirect,
            WorkCost::default(),
        )
        .unwrap();
    let ticket = authority.admit_request(&operation, intent()).unwrap();
    for _ in 0..20 {
        authority.admit_delivery(&ticket).unwrap();
    }
    assert_eq!(authority.cost(operation.id).unwrap().physical_attempts, 0);
    assert!(authority.admit_request(&operation, intent()).is_err());
    authority.stop(operation.id, BrowserErrorCode::Revoked);
    assert_eq!(
        authority.admit_delivery(&ticket).unwrap_err().failure.code,
        BrowserErrorCode::Revoked
    );
    assert!(matches!(
        authority.complete_request(
            ticket,
            RequestOutcome {
                completed_at: clock.now(),
                result: Ok(()),
                cost: WorkCost {
                    physical_attempts: 1,
                    source_bytes: 17,
                    ..WorkCost::default()
                }
            }
        ),
        CompletionDecision::Refused(_)
    ));
    assert_eq!(authority.cost(operation.id).unwrap().physical_attempts, 1);
    assert_eq!(authority.cost(operation.id).unwrap().source_bytes, 17);
}

#[test]
fn cr1_cleanup_task_waits_are_independent_of_protocol_messages() {
    let clock = Arc::new(TestClock::default());
    let authority = Authority::new(
        Scheduler::new(Policy::resolve(&fixture_policy()).unwrap(), Tick(0)),
        clock,
    )
    .unwrap();
    let mut operation = slice(&directory(), CompletionRule::LocalOperationDeadline);
    operation.cleanup.calls = 1;
    operation.cleanup.tasks = 1;
    authority
        .register(
            &operation,
            BrowserInterest::ForegroundDirect,
            WorkCost::default(),
        )
        .unwrap();
    let task = authority
        .admit_cleanup(operation.id, CleanupAction::JoinOwnedTask)
        .unwrap();
    assert_eq!((task.allowance.calls, task.allowance.tasks), (0, 1));
    authority
        .complete_cleanup(task, WorkCost::default())
        .unwrap();
    assert!(
        authority
            .admit_cleanup(operation.id, CleanupAction::JoinOwnedTask)
            .is_err()
    );
    let close = authority
        .admit_cleanup(operation.id, CleanupAction::CloseOwnedChannel)
        .unwrap();
    assert_eq!((close.allowance.calls, close.allowance.tasks), (1, 0));
    authority
        .complete_cleanup(
            close,
            WorkCost {
                cleanup_calls: 1,
                ..WorkCost::default()
            },
        )
        .unwrap();
    assert!(
        authority
            .admit_cleanup(operation.id, CleanupAction::CloseOwnedChannel)
            .is_err()
    );
}

#[tokio::test]
async fn cr1_proposed_v1_runs_and_core_settles_once_after_projection() {
    let proposal = BrowserPolicy::proposed_v1(PolicyEpoch(1));
    let policy = Policy::resolve(&proposal).unwrap();
    assert_eq!(policy.projection.ui_window.count, baseline::UI_MAX_ROWS);
    assert!(policy.projection.resident.count >= baseline::ROOT_ENTRIES);
    assert!(policy.slice.entries >= baseline::LOCAL_SCANNED_PER_DIRECTORY as u64);
    let (hdfs, cleanup) = policy.source_limits(EndpointKind::Hdfs);
    assert_eq!(hdfs.wall, HDFS_DISCOVERY_CEILINGS.wall);
    assert_eq!(hdfs.connect, HDFS_DISCOVERY_CEILINGS.connect);
    assert_eq!(
        hdfs.handshake_input_bytes,
        HDFS_DISCOVERY_CEILINGS.socket_bytes
    );
    assert_eq!(
        hdfs.entries,
        HDFS_DISCOVERY_CEILINGS.visible_per_directory as u64
    );
    assert_eq!(hdfs.batches, u64::from(HDFS_DISCOVERY_CEILINGS.batches));
    assert_eq!(cleanup.grace, HDFS_DISCOVERY_CEILINGS.cleanup_grace);
    let driver = fake(false);
    let mut browser =
        StorageBrowser::new(Arc::new(driver.clone()), driver.clock.clone(), proposal).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 80).await;
    assert_eq!(browser.view(&owner(1), &view).unwrap().0.rows.len(), 3);
    let facts = browser.authority.settled_facts.lock().unwrap();
    assert_eq!(facts.len(), 1, "the Driver and core must not both settle");
    assert!(matches!(
        facts[0].projection,
        ProjectionSettlement::Committed { .. }
    ));
}

#[test]
fn cr1_capacity_and_omission_totals_preserve_their_exact_meaning() {
    let mut bytes = Vec::with_capacity(1024);
    bytes.extend_from_slice(b"x");
    let mut entry = entry("x");
    entry.key.name = RawName::new(bytes, 4096).unwrap();
    assert_eq!(entry.key.name.capacity(), 1024);
    assert!(super::projection::native_bytes(&entry) >= 1024 + std::mem::size_of::<NativeEntry>());
    let mut counts = OmissionCounts::default();
    counts.add(OmissionCounts {
        server_skipped: Some(2),
        ..OmissionCounts::default()
    });
    counts.add(OmissionCounts::default());
    counts.add(OmissionCounts {
        server_skipped: Some(3),
        ..OmissionCounts::default()
    });
    assert_eq!(counts.server_skipped, Some(5));
    let limits = LocatorLimits {
        raw_name_bytes: 4096,
        locator_bytes: 4,
        metadata_bytes: 0,
        depth: 1,
    };
    assert!(BoundedLocator::joined(b"abcd", b"/", b"x", limits).is_err());
    assert_eq!(
        BoundedLocator::joined(b"", b"", b"x", limits)
            .unwrap()
            .into_bytes(),
        b"x"
    );
    let profiles = [
        completion_profiles::LOCAL,
        completion_profiles::S3,
        completion_profiles::HDFS,
        completion_profiles::SFTP_V3,
        completion_profiles::FTPS_MLSD,
    ];
    assert_eq!(profiles, [1, 2, 3, 4, 5]);
}

#[test]
fn cr1_local_visible_baseline_fits_with_full_raw_display_and_hex_capacity() {
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let d = directory();
    let mut projection = Projection::new(d.clone(), policy);
    for i in 0..baseline::LOCAL_VISIBLE_PER_DIRECTORY {
        let mut name = vec![0xff; 765];
        name[..8].copy_from_slice(&(i as u64).to_be_bytes());
        let mut row = entry("fixture");
        row.key.name = RawName::new(name, 4096).unwrap();
        row.key.comparator = BrowserComparator::NoGlobalOrder;
        projection
            .apply(row, evidence(&d, i as u64, i as u64), None, Tick(i as u64))
            .unwrap();
    }
    assert_eq!(projection.rows.len(), baseline::LOCAL_VISIBLE_PER_DIRECTORY);
    let mut reconcile = Reconcile::new(policy);
    reconcile
        .begin(pass(&d, 1, u64::MAX), &projection)
        .expect("the complete Local visible baseline can be refreshed");
}

struct Cr1FindingDriver(Arc<Fake>);
struct Cr1FindingOperation(FakeOperation);
impl NamespaceDriver for Cr1FindingDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = Cr1FindingOperation;
    fn child_locator(
        &self,
        p: &DirectoryBinding,
        e: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.0.child_locator(p, e)
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.0.source_traits(d)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.0.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        self.0.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<usize>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Cr1FindingOperation> {
        self.0.begin(p, w, s, a).map(Cr1FindingOperation)
    }
}
impl NamespaceOperation for Cr1FindingOperation {
    type Continuation = usize;
    type Stop = Stop;
    fn stop_handle(&self) -> Stop {
        self.0.stop_handle()
    }
    async fn next(&mut self, demand: BatchDemand) -> DriverStep {
        self.0.next(demand).await
    }
    async fn finish(self, reason: FinishReason) -> DriverSettlement<usize> {
        let clearing = self.0.driver.prepares.load(Ordering::SeqCst) > 1;
        let mut result = self.0.finish(reason).await;
        let mut learned = qualification();
        learned.server = BrowserQualificationState::NotQualified;
        learned.reason = Some(BrowserQualificationReason::MachineListingUnavailable);
        if clearing {
            learned = qualification();
        }
        result.settlement.facts.capability = Some(CapabilityFinding {
            enumeration: learned.clone(),
            completion: learned,
        });
        result
    }
}
#[tokio::test]
async fn cr1_core_mints_capability_epoch_from_a_driver_finding_and_delivers_its_reason() {
    fn status(event: BrowserEvent) -> BrowserViewStatus {
        match event.body {
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Complete { window },
            } => window.status,
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Begin { status, .. },
            } => status,
            BrowserEventBody::Patch { patch } => patch.status,
            BrowserEventBody::Status { status } => status.state,
            _ => panic!("expected a view boundary"),
        }
    }
    let inner = fake(false);
    let driver = Arc::new(Cr1FindingDriver(inner.clone()));
    let mut browser =
        StorageBrowser::new(driver.clone(), inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    let first = browser.next_event(&owner(1), &view).unwrap().unwrap();
    let sequence = first.sequence;
    let before = status(first).navigation.capability_epoch;
    browser.command(
        &owner(1),
        Command::Ack(BrowserAckRequest {
            request_sequence: 2,
            view: view.clone(),
            sequence,
        }),
    );
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
    }
    let after = status(browser.next_event(&owner(1), &view).unwrap().unwrap());
    assert!(after.navigation.capability_epoch > before);
    assert_eq!(
        after.navigation.qualification.reason,
        Some(BrowserQualificationReason::MachineListingUnavailable)
    );
    assert_eq!(
        driver.source_traits(&directory()).unwrap().epoch,
        CapabilityEpoch(1),
        "the Driver did not mint the new epoch"
    );
}

#[tokio::test]
async fn cr1_dropping_core_with_a_queued_finish_settles_once_and_keeps_live_ownership() {
    struct PendingValue(Arc<AtomicBool>);
    impl RetainedOwnership for PendingValue {
        fn live_resources(&self) -> LiveResources {
            LiveResources {
                bytes: u64::from(self.0.load(Ordering::SeqCst)),
                ..LiveResources::default()
            }
        }
    }
    let mut driver = fake(false);
    Arc::get_mut(&mut driver).unwrap().total = 0;
    let live = Arc::new(AtomicBool::new(true));
    *driver.finish_owner.lock().unwrap() = Some(Box::new(PendingValue(live.clone())));
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let _view = observed(browser.command(&owner(1), observe(1)));
    let authority = browser.authority.clone();
    let scheduler = browser.scheduler.clone();
    for _ in 0..80 {
        browser.poll().unwrap();
        tokio::task::yield_now().await;
        if driver.finishes.load(Ordering::SeqCst) > 0 {
            break;
        }
    }
    assert_eq!(driver.finishes.load(Ordering::SeqCst), 1);
    assert!(
        authority.settled_facts.lock().unwrap().is_empty(),
        "finish is queued, not applied"
    );
    drop(browser);
    let facts = authority.settled_facts.lock().unwrap();
    assert_eq!(facts.len(), 1);
    assert!(
        matches!(facts[0].projection, ProjectionSettlement::Committed { .. }),
        "End already committed before finish was queued"
    );
    assert_eq!(facts[0].resources, ResourceSettlement::Quarantined);
    drop(facts);
    assert!(
        scheduler.usage().bytes > 0,
        "the queued owner still pays after core destruction"
    );
    live.store(false, Ordering::SeqCst);
    scheduler.collect_retired();
    assert_eq!(scheduler.usage(), LiveResources::default());
}

// CR-1 core review regressions. The fake replaces only the namespace boundary.
struct RejectedDeliveryDriver {
    inner: Arc<Fake>,
    reject: AtomicBool,
    oversized: u64,
}
struct RejectedDeliveryOperation {
    inner: FakeOperation,
    reject: bool,
    oversized: u64,
    started: Tick,
}
struct ReportedBytes(u64);
impl RetainedOwnership for ReportedBytes {
    fn live_resources(&self) -> LiveResources {
        LiveResources {
            bytes: self.0,
            ..LiveResources::default()
        }
    }
}
impl NamespaceDriver for RejectedDeliveryDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = RejectedDeliveryOperation;
    fn child_locator(
        &self,
        p: &DirectoryBinding,
        e: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.inner.child_locator(p, e)
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.inner.source_traits(d)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        self.inner.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<usize>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation> {
        Ok(RejectedDeliveryOperation {
            started: self.inner.clock.now(),
            inner: self.inner.begin(p, w, s, a)?,
            reject: self.reject.load(Ordering::SeqCst),
            oversized: self.oversized,
        })
    }
}
impl NamespaceOperation for RejectedDeliveryOperation {
    type Stop = Stop;
    type Continuation = usize;
    fn stop_handle(&self) -> Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, d: BatchDemand) -> DriverStep {
        match self.inner.next(d).await {
            DriverStep::Batch(mut batch) if self.reject && self.inner.index == 2 => {
                batch.ownership = Box::new(ReportedBytes(self.oversized));
                DriverStep::Batch(batch)
            }
            DriverStep::End(mut end) => {
                end.interval.start = self.started;
                DriverStep::End(end)
            }
            other => other,
        }
    }
    async fn finish(self, r: FinishReason) -> DriverSettlement<usize> {
        self.inner.finish(r).await
    }
}
/// WP-P regression: the application pump polls on notification, with only
/// a slow fallback timer. Every runner message must wake it after the message
/// is enqueued, so a first observation completes on wakes alone; before, a
/// Driver-side notification could precede the enqueue and the handoff then
/// waited for the timer (S3 first windows of 125 ms or 225 ms).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runner_messages_wake_the_pump_only_after_enqueue() {
    let driver = fake(false);
    let wake = Arc::new(tokio::sync::Notify::new());
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.set_wake(wake.clone());
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    browser.poll().unwrap();
    let mut wakes = 0;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let (projection, reconcile, _) = browser.view(&owner(1), &view).unwrap();
            if projection.rows.len() == 3
                && matches!(
                    reconcile.coverage.traversal,
                    BrowserTraversal::CompletedTraversal { .. }
                )
            {
                break;
            }
            wake.notified().await;
            wakes += 1;
            browser.poll().unwrap();
        }
    })
    .await
    .expect("every runner handoff wakes the pump after its message is enqueued");
    assert!(wakes > 0);
}

async fn pump_review<D: NamespaceDriver + 'static>(b: &mut StorageBrowser<D>, count: usize) {
    for _ in 0..count {
        b.poll().unwrap();
        tokio::task::yield_now().await;
    }
}
fn refresh_review(sequence: u64, view: &BrowserViewRef) -> Command {
    let Command::Observe(mut request) = observe(sequence) else {
        unreachable!()
    };
    request.existing = Some(view.clone());
    request.directory = BrowserDirectoryRef::ExistingObservation;
    Command::Observe(request)
}
fn reject_fixture(
    initially_reject: bool,
) -> (
    Arc<RejectedDeliveryDriver>,
    StorageBrowser<RejectedDeliveryDriver>,
) {
    let inner = fake(false);
    inner.resumable.store(true, Ordering::SeqCst);
    let driver = Arc::new(RejectedDeliveryDriver {
        inner,
        reject: AtomicBool::new(initially_reject),
        oversized: 2_000_000,
    });
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(q) = &mut policy.quarantine {
        q.per_endpoint = resources();
    }
    let mut browser =
        StorageBrowser::new(driver.clone(), driver.inner.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    (driver, browser)
}
#[tokio::test]
async fn review_p0_rejected_batch_cannot_resume_past_undelivered_entries() {
    let (_driver, mut browser) = reject_fixture(true);
    let view = observed(browser.command(&owner(1), observe(1)));
    pump_review(&mut browser, 40).await;
    assert!(
        matches!(
            browser.view(&owner(1), &view).unwrap().1.coverage.traversal,
            BrowserTraversal::Partial {
                reason: BrowserLimitReason::ResourceCapacity,
                restart_required: true
            }
        ),
        "a rejected delivery must destroy its pass and its continuation"
    );
    observed(browser.command(&owner(1), refresh_review(2, &view)));
    pump_review(&mut browser, 40).await;
    assert!(!matches!(
        browser.view(&owner(1), &view).unwrap().1.coverage.traversal,
        BrowserTraversal::CompletedTraversal { .. }
    ));
}
#[tokio::test]
async fn review_p0_rejected_refresh_never_withdraws_an_unseen_baseline_row() {
    let (driver, mut browser) = reject_fixture(false);
    let view = observed(browser.command(&owner(1), observe(1)));
    pump_review(&mut browser, 40).await;
    assert_eq!(browser.view(&owner(1), &view).unwrap().0.rows.len(), 3);
    driver.reject.store(true, Ordering::SeqCst);
    driver.inner.clock.advance();
    observed(browser.command(&owner(1), refresh_review(2, &view)));
    pump_review(&mut browser, 40).await;
    driver.inner.clock.advance();
    observed(browser.command(&owner(1), refresh_review(3, &view)));
    pump_review(&mut browser, 40).await;
    let (projection, reconcile, _) = browser.view(&owner(1), &view).unwrap();
    let row = projection
        .rows
        .iter()
        .find(|r| r.native.key.name.bytes() == b"name-1")
        .unwrap();
    assert!(
        row.visible && row.removal.is_none(),
        "rejected name-1 must not become a server-reported withdrawal: {:?}",
        row.removal
    );
    assert!(!matches!(
        reconcile.coverage.traversal,
        BrowserTraversal::CompletedTraversal { .. }
    ));
}

#[test]
fn review_p1_500_rows_are_deliverable_under_proposed_v1() {
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let prototype = wire_entries(1).pop().unwrap();
    let entries = (0..500)
        .map(|n| BrowserEntry {
            display_id: BrowserDisplayId(format!("row-{n}")),
            ..prototype.clone()
        })
        .collect();
    let mut delivery = Delivery::new(
        BrowserViewRef {
            lease: BrowserLeaseId("window".into()),
            epoch: 1,
        },
        policy,
    );
    delivery
        .publish(entries, status(), |_| BrowserRemovalReason::WindowEvicted)
        .unwrap();
    let mut rows = 0;
    let mut ended = false;
    while let Some(event) = delivery.next_event().unwrap() {
        match event.body {
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Complete { window },
            } => {
                rows = window.entries.len();
                ended = true;
            }
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::Chunk { entries, .. },
            } => rows += entries.len(),
            BrowserEventBody::Snapshot {
                snapshot: BrowserSnapshot::End { .. },
            } => ended = true,
            _ => {}
        }
    }
    assert!(ended);
    assert_eq!(rows, 500);
}

#[test]
fn review_p1_root_twenty_thousand_long_names_can_begin_another_pass() {
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let d = directory();
    let mut projection = Projection::new(d.clone(), policy);
    for i in 0..20_000 {
        projection
            .apply(
                entry(&format!("{i:0128}")),
                evidence(&d, i as u64, i as u64),
                None,
                Tick(i as u64),
            )
            .unwrap();
    }
    assert_eq!(projection.rows.len(), 20_000);
    Reconcile::new(policy)
        .begin(pass(&d, 1, u64::MAX), &projection)
        .expect("all 20k reachable resident rows fit the next pass baseline");
}

#[tokio::test]
async fn review_p1_capability_finding_and_clear_allow_fresh_passes() {
    let inner = fake(false);
    let driver = Arc::new(Cr1FindingDriver(inner.clone()));
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump_review(&mut browser, 40).await;
    let first: Vec<_> = browser
        .view(&owner(1), &view)
        .unwrap()
        .0
        .rows
        .iter()
        .map(|r| r.evidence.capability_epoch)
        .collect();
    for sequence in [2, 3] {
        inner.clock.advance();
        observed(browser.command(&owner(1), refresh_review(sequence, &view)));
        pump_review(&mut browser, 40).await;
        let (projection, reconcile, _) = browser.view(&owner(1), &view).unwrap();
        assert!(
            matches!(
                reconcile.coverage.traversal,
                BrowserTraversal::CompletedTraversal { .. }
            ),
            "pass after finding/clear failed: {:?}",
            reconcile.coverage
        );
        assert_eq!(projection.rows.len(), 3);
        assert!(
            projection
                .rows
                .iter()
                .zip(&first)
                .all(|(row, old)| row.evidence.capability_epoch != *old)
        );
    }
}

#[tokio::test]
async fn review_p1_probe_settlement_cannot_erase_enumeration_omissions() {
    let driver = fake(false);
    driver.same_name.store(true, Ordering::SeqCst);
    driver.probes.store(true, Ordering::SeqCst);
    driver.omissions.store(1, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    browser.register_root(root).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump_review(&mut browser, 40).await;
    assert_eq!(
        browser
            .view(&owner(1), &view)
            .unwrap()
            .1
            .coverage
            .unrepresentable_entries,
        1
    );
    driver.clock.set(10_000);
    pump_review(&mut browser, 80).await;
    assert!(driver.prepares.load(Ordering::SeqCst) > 1, "probe ran");
    let coverage = &browser.view(&owner(1), &view).unwrap().1.coverage;
    assert_eq!(
        coverage.unrepresentable_entries, 1,
        "probe's empty omission report is not the enumeration total"
    );
    // A name the client could not represent is its own limit, never a
    // server truncation (WP11b review F2, the shared core fix).
    assert!(matches!(
        coverage.traversal,
        BrowserTraversal::Partial {
            reason: BrowserLimitReason::UnrepresentableEntries,
            ..
        }
    ));
}

struct WideTreeDriver {
    inner: Arc<Fake>,
    children: usize,
}
struct WideTreeOperation {
    inner: FakeOperation,
    children: usize,
}
impl NamespaceDriver for WideTreeDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = WideTreeOperation;
    fn child_locator(
        &self,
        p: &DirectoryBinding,
        e: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.inner.child_locator(p, e)
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.inner.source_traits(d)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        self.inner.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<usize>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation> {
        let root = p.slice.directory.locator == b"/root";
        let mut inner = self.inner.begin(p, w, s, a)?;
        if !root {
            inner.index = inner.driver.total;
        }
        Ok(WideTreeOperation {
            inner,
            children: self.children,
        })
    }
}
impl NamespaceOperation for WideTreeOperation {
    type Stop = Stop;
    type Continuation = usize;
    fn stop_handle(&self) -> Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, d: BatchDemand) -> DriverStep {
        match self.inner.next(d).await {
            DriverStep::Batch(mut b) => {
                b.entries = (0..self.children)
                    .map(|n| NativeEntry {
                        kind: BrowserEntryKind::Directory,
                        ..entry(&format!("dir-{n}"))
                    })
                    .collect();
                DriverStep::Batch(b)
            }
            other => other,
        }
    }
    async fn finish(self, r: FinishReason) -> DriverSettlement<usize> {
        self.inner.finish(r).await
    }
}
#[tokio::test]
async fn review_p1_256_directory_leases_per_root_survive_two_windows_and_roots() {
    let policy = BrowserPolicy::proposed_v1(PolicyEpoch(1));
    let count = Policy::resolve(&policy)
        .unwrap()
        .projection
        .directories
        .count;
    let mut inner = fake(false);
    Arc::get_mut(&mut inner).unwrap().total = 1;
    let driver = Arc::new(WideTreeDriver {
        inner: inner.clone(),
        children: count - 1,
    });
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), policy).unwrap();
    for window in [1, 2] {
        browser.register_owner(owner(window)).unwrap();
        let mut sequence = 1;
        for root_name in ["root", "second-root"] {
            let mut root = registration(window, true);
            root.root = BrowserRootId(root_name.into());
            browser.register_root(root).unwrap();
            let Command::Observe(mut request) = observe(sequence) else {
                unreachable!()
            };
            sequence += 1;
            request.root = BrowserRootId(root_name.into());
            request.window_rows = 500;
            request.interest = BrowserInterest::ForegroundDirect;
            let parent = observed(browser.command(&owner(window), Command::Observe(request)));
            pump_review(&mut browser, 30).await;
            let rows: Vec<_> = browser
                .view(&owner(window), &parent)
                .unwrap()
                .0
                .rows
                .iter()
                .map(|r| r.wire.clone())
                .collect();
            assert_eq!(rows.len(), count - 1);
            for (n, row) in rows.into_iter().enumerate() {
                let Command::Observe(mut request) = observe(sequence) else {
                    unreachable!()
                };
                sequence += 1;
                request.root = BrowserRootId(root_name.into());
                request.interest = BrowserInterest::ForegroundDirect;
                request.directory = BrowserDirectoryRef::Entry {
                    view: parent.clone(),
                    display_id: row.display_id,
                    directory_binding_epoch: row.directory_binding_epoch,
                };
                observed(browser.command(&owner(window), Command::Observe(request)));
                if n % 4 == 3 {
                    pump_review(&mut browser, 12).await;
                }
            }
            pump_review(&mut browser, 12).await;
        }
    }
    assert_eq!(browser.stats().leases, 4 * count);
    assert_eq!(browser.stats().running, 0);
}

#[tokio::test]
async fn review_p2_cancelled_driver_cursor_is_dropped_before_settlement() {
    let inner = fake(false);
    inner.resumable.store(true, Ordering::SeqCst);
    inner.spontaneous_cancel.store(true, Ordering::SeqCst);
    let driver = Arc::new(Review3CursorDriver {
        inner: inner.clone(),
    });
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump_review(&mut browser, 40).await;
    assert!(matches!(
        browser.view(&owner(1), &view).unwrap().1.coverage.traversal,
        BrowserTraversal::Partial {
            restart_required: true,
            ..
        }
    ));
    let facts = browser.authority.settled_facts.lock().unwrap();
    assert_eq!(facts.len(), 1);
    assert_eq!(
        facts[0].resources,
        ResourceSettlement::Released,
        "rejected cursor is dropped before authority observes owners"
    );
    assert_eq!(facts[0].live, LiveResources::default());
}
#[tokio::test]
async fn review_p2_probe_without_commit_is_not_the_previous_enumeration() {
    let driver = fake(false);
    driver.same_name.store(true, Ordering::SeqCst);
    driver.probes.store(true, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    browser.register_root(root).unwrap();
    observed(browser.command(&owner(1), observe(1)));
    pump_review(&mut browser, 40).await;
    driver.clock.set(1000);
    pump_review(&mut browser, 40).await;
    let facts = browser.authority.settled_facts.lock().unwrap();
    assert_eq!(facts.len(), 2);
    assert!(matches!(
        facts[0].projection,
        ProjectionSettlement::Committed { .. }
    ));
    assert_eq!(
        facts[1].projection,
        ProjectionSettlement::Refused,
        "probe returned no evidence"
    );
}
#[tokio::test]
async fn review_p2_hard_stop_preserves_this_operations_earlier_commit() {
    let driver = fake(false);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    for _ in 0..20 {
        browser.poll().unwrap();
        if !browser.view(&owner(1), &view).unwrap().0.rows.is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    let sequence = browser.view(&owner(1), &view).unwrap().0.rows[0]
        .evidence
        .native_sequence;
    browser.command(
        &owner(1),
        Command::Release(BrowserReleaseRequest {
            request_sequence: 2,
            view,
        }),
    );
    pump_review(&mut browser, 40).await;
    let facts = browser.authority.settled_facts.lock().unwrap();
    assert_eq!(facts.len(), 1);
    assert_eq!(
        facts[0].projection,
        ProjectionSettlement::Committed {
            native_sequence: sequence
        }
    );
}
#[tokio::test]
async fn review_p1_idle_core_stops_driver_without_another_poll() {
    for handoff_space in [false, true] {
        let inner = fake(false);
        inner.resumable.store(true, Ordering::SeqCst);
        let finishes = Arc::new(std::sync::Mutex::new(Vec::new()));
        let driver = Arc::new(RereviewStrictFinishDriver {
            inner: inner.clone(),
            finishes: finishes.clone(),
        });
        let mut policy = fixture_policy();
        if let PolicyValue::Decided(c) = &mut policy.calibration {
            c.stream_backpressure = Duration::from_millis(20);
        }
        let mut browser = StorageBrowser::new(driver, inner.clock.clone(), policy).unwrap();
        browser.register_owner(owner(1)).unwrap();
        browser.register_root(registration(1, true)).unwrap();
        let view = observed(browser.command(&owner(1), observe(1)));
        browser.poll().unwrap();
        tokio::task::yield_now().await;
        if handoff_space {
            browser.poll().unwrap();
            tokio::task::yield_now().await;
        }
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert_eq!(
            finishes.lock().unwrap().len(),
            1,
            "idle runner must stop and finish without UI polling"
        );
        pump_review(&mut browser, 40).await;
        assert!(matches!(
            browser.view(&owner(1), &view).unwrap().1.coverage.traversal,
            BrowserTraversal::Partial {
                reason: BrowserLimitReason::Backpressure,
                ..
            }
        ));
        browser.destroy_window(OwnerId(1));
        pump_review(&mut browser, 10).await;
        assert_eq!(browser.stats().resources.tasks, 0);
    }
}

struct BoundaryDriver {
    inner: Arc<Fake>,
    observation: std::sync::Mutex<Option<DirectoryObservation>>,
    prepare_failure: AtomicBool,
}
struct BoundaryOperation {
    inner: FakeOperation,
    observation: Option<DirectoryObservation>,
}
impl NamespaceDriver for BoundaryDriver {
    type Grant = ();
    type Stop = Stop;
    type Continuation = usize;
    type Operation = BoundaryOperation;
    fn child_locator(
        &self,
        p: &DirectoryBinding,
        e: &NativeEntry,
    ) -> Result<BoundedLocator, BrowserFailure> {
        self.inner.child_locator(p, e)
    }
    fn source_traits(&self, d: &DirectoryBinding) -> Result<SourceTraits, BrowserFailure> {
        self.inner.source_traits(d)
    }
    fn new_stop_handle(&self, id: OperationId) -> Stop {
        self.inner.new_stop_handle(id)
    }
    async fn prepare(&self, r: PreparationRequest, s: Stop) -> PreparationResult<Prepared<()>> {
        if self.prepare_failure.load(Ordering::SeqCst) {
            return Err(Box::new(PreparationFailure {
                operation: r.id,
                binding: r.binding,
                directory_observation: self.observation.lock().unwrap().clone(),
                failure: super::policy::failure(BrowserErrorCode::ContinuationInvalid),
                cost: WorkCost::default(),
                retained: None,
            }));
        }
        self.inner.prepare(r, s).await
    }
    fn begin(
        &self,
        p: PreparedOperation<()>,
        w: NamespaceWork<usize>,
        s: Stop,
        a: Arc<dyn OperationAuthority>,
    ) -> PreparationResult<Self::Operation> {
        Ok(BoundaryOperation {
            inner: self.inner.begin(p, w, s, a)?,
            observation: self.observation.lock().unwrap().clone(),
        })
    }
}
impl NamespaceOperation for BoundaryOperation {
    type Stop = Stop;
    type Continuation = usize;
    fn stop_handle(&self) -> Stop {
        self.inner.stop_handle()
    }
    async fn next(&mut self, d: BatchDemand) -> DriverStep {
        if let Some(observation) = self.observation.take() {
            return DriverStep::Directory(observation);
        }
        match self.inner.next(d).await {
            DriverStep::Batch(mut b) => {
                for e in &mut b.entries {
                    if e.kind == BrowserEntryKind::Directory {
                        e.identity = Some(NativeObjectIdentity::Hdfs {
                            file_id: std::num::NonZeroU64::new(42).unwrap(),
                        });
                    }
                }
                DriverStep::Batch(b)
            }
            other => other,
        }
    }
    async fn finish(self, r: FinishReason) -> DriverSettlement<usize> {
        self.inner.finish(r).await
    }
}
fn entry_observe(sequence: u64, parent: &BrowserViewRef, row: &BrowserEntry) -> Command {
    let Command::Observe(mut r) = observe(sequence) else {
        unreachable!()
    };
    r.directory = BrowserDirectoryRef::Entry {
        view: parent.clone(),
        display_id: row.display_id.clone(),
        directory_binding_epoch: row.directory_binding_epoch,
    };
    Command::Observe(r)
}
fn stale_binding(receipt: BrowserCommandReceipt) {
    assert!(
        matches!(
            receipt,
            BrowserCommandReceipt::Sequenced {
                outcome: BrowserReceiptOutcome::Refused {
                    refusal: BrowserCommandRefusal::StaleDirectoryBinding
                },
                ..
            }
        ),
        "{receipt:?}"
    );
}
#[test]
fn review_p2_missing_identity_is_not_evidence_of_unchanged_binding() {
    let mut d = directory();
    let id = NativeObjectIdentity::Hdfs {
        file_id: std::num::NonZeroU64::new(42).unwrap(),
    };
    assert_eq!(
        d.observe_identity(Some(id.clone())),
        DirectoryObservation::NotObservable
    );
    d.expected_identity = Some(id);
    assert!(!matches!(
        d.observe_identity(None),
        DirectoryObservation::Unchanged | DirectoryObservation::NotObservable
    ));
}
#[tokio::test]
async fn review_p2_identity_observations_and_preparation_failures_rebind() {
    for preparation in [false, true] {
        for observation in [
            DirectoryObservation::IdentityChanged {
                previous: NativeObjectIdentity::Hdfs {
                    file_id: std::num::NonZeroU64::new(42).unwrap(),
                },
                current: NativeObjectIdentity::Hdfs {
                    file_id: std::num::NonZeroU64::new(43).unwrap(),
                },
            },
            DirectoryObservation::NotObservable,
            DirectoryBinding {
                expected_identity: Some(NativeObjectIdentity::Hdfs {
                    file_id: std::num::NonZeroU64::new(42).unwrap(),
                }),
                ..directory()
            }
            .observe_identity(None),
        ] {
            let inner = fake(false);
            inner.directories.store(true, Ordering::SeqCst);
            let driver = Arc::new(BoundaryDriver {
                inner: inner.clone(),
                observation: std::sync::Mutex::new(None),
                prepare_failure: AtomicBool::new(false),
            });
            let mut browser =
                StorageBrowser::new(driver.clone(), inner.clock.clone(), fixture_policy()).unwrap();
            browser.register_owner(owner(1)).unwrap();
            browser.register_root(registration(1, true)).unwrap();
            let parent = observed(browser.command(&owner(1), observe(1)));
            pump_review(&mut browser, 40).await;
            let row = browser.view(&owner(1), &parent).unwrap().0.rows[0]
                .wire
                .clone();
            *driver.observation.lock().unwrap() = Some(observation);
            driver.prepare_failure.store(preparation, Ordering::SeqCst);
            let child = observed(browser.command(&owner(1), entry_observe(2, &parent, &row)));
            pump_review(&mut browser, 40).await;
            stale_binding(browser.command(&owner(1), refresh_review(3, &child)));
        }
    }
}
#[tokio::test]
async fn review_p2_not_observable_without_expected_identity_can_enumerate() {
    let inner = fake(false);
    let driver = Arc::new(BoundaryDriver {
        inner: inner.clone(),
        observation: std::sync::Mutex::new(Some(DirectoryObservation::NotObservable)),
        prepare_failure: AtomicBool::new(false),
    });
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump_review(&mut browser, 40).await;
    assert!(matches!(
        browser.view(&owner(1), &view).unwrap().1.coverage.traversal,
        BrowserTraversal::CompletedTraversal { .. }
    ));
}
#[tokio::test]
async fn review_p2_rebound_parent_rejects_entry_observe_immediately() {
    let inner = fake(false);
    inner.directories.store(true, Ordering::SeqCst);
    let driver = Arc::new(BoundaryDriver {
        inner: inner.clone(),
        observation: std::sync::Mutex::new(None),
        prepare_failure: AtomicBool::new(false),
    });
    let mut browser =
        StorageBrowser::new(driver.clone(), inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump_review(&mut browser, 40).await;
    let row = browser.view(&owner(1), &view).unwrap().0.rows[0]
        .wire
        .clone();
    *driver.observation.lock().unwrap() = Some(DirectoryObservation::ReplacedByNonDirectory);
    observed(browser.command(&owner(1), refresh_review(2, &view)));
    pump_review(&mut browser, 40).await;
    stale_binding(browser.command(&owner(1), entry_observe(3, &view, &row)));
}
#[tokio::test]
async fn review_p2_core_rechecks_child_locator_depth() {
    let inner = fake(false);
    inner.directories.store(true, Ordering::SeqCst);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(l) = &mut policy.locators {
        l.depth = 1;
    }
    let mut browser =
        StorageBrowser::new(Arc::new(inner.clone()), inner.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump_review(&mut browser, 40).await;
    let row = browser.view(&owner(1), &view).unwrap().0.rows[0]
        .wire
        .clone();
    assert!(matches!(
        browser.command(&owner(1), entry_observe(2, &view, &row)),
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Refused { .. },
            ..
        }
    ));
}
#[test]
fn review_p2_reset_diagnostic_cannot_exceed_last_sent() {
    let view = BrowserViewRef {
        lease: BrowserLeaseId("lease".into()),
        epoch: 1,
    };
    let mut d = Delivery::new(view.clone(), Policy::resolve(&fixture_policy()).unwrap());
    d.publish(wire_entries(1), status(), |_| {
        BrowserRemovalReason::WindowEvicted
    })
    .unwrap();
    let last = d.next_event().unwrap().unwrap().sequence;
    assert_eq!(
        d.reset(&BrowserResetRequest {
            request_sequence: 1,
            view,
            last_applied_sequence: last + 1,
            reason: BrowserResetReason::SequenceGap,
            reset_id: None
        }),
        Err(BrowserCommandRefusal::InvalidReset)
    );
}
#[tokio::test]
async fn review_p2_manual_only_requires_foreground_command_for_discovery() {
    for active in [false, true] {
        let inner = fake(false);
        let mut browser = StorageBrowser::new(
            Arc::new(inner.clone()),
            inner.clock.clone(),
            fixture_policy(),
        )
        .unwrap();
        browser.register_owner(owner(1)).unwrap();
        browser.register_root(registration(1, active)).unwrap();
        for (n, interest) in [
            BrowserInterest::VisibleDirectory,
            BrowserInterest::ExpandedDirectory,
        ]
        .into_iter()
        .enumerate()
        {
            let Command::Observe(mut request) = observe(n as u64 + 1) else {
                unreachable!()
            };
            request.interest = interest;
            request.activation = BrowserActivationIntent::ActivateForBrowsing;
            request.freshness = BrowserFreshnessDemand::ExplicitRetry;
            let view = observed(browser.command(&owner(1), Command::Observe(request)));
            pump_review(&mut browser, 30).await;
            assert_eq!(
                inner.prepares.load(Ordering::SeqCst),
                0,
                "restored/rendered lease cannot discover or requalify"
            );
            assert!(browser.view(&owner(1), &view).unwrap().0.rows.is_empty());
        }
        let Command::Observe(mut request) = observe(3) else {
            unreachable!()
        };
        request.interest = BrowserInterest::ForegroundDirect;
        request.activation = BrowserActivationIntent::ActivateForBrowsing;
        let view = observed(browser.command(&owner(1), Command::Observe(request)));
        pump_review(&mut browser, 40).await;
        assert_eq!(inner.prepares.load(Ordering::SeqCst), 1);
        assert_eq!(browser.view(&owner(1), &view).unwrap().0.rows.len(), 3);
        inner.clock.set(1000);
        pump_review(&mut browser, 40).await;
        assert_eq!(
            inner.prepares.load(Ordering::SeqCst),
            1,
            "retained foreground interest is not another native gesture"
        );
    }
}
#[test]
fn review_p2_authentication_attempts_share_binding_acquisition_budget() {
    for profile in [completion_profiles::SFTP_V3, completion_profiles::FTPS_MLSD] {
        let clock = Arc::new(TestClock::default());
        let p = Policy::resolve(&fixture_policy()).unwrap();
        let a = Authority::new(Scheduler::new(p, Tick(0)), clock).unwrap();
        let op = slice(
            &directory(),
            CompletionRule::QualifiedSource {
                profile,
                clamp_to_generation: false,
            },
        );
        a.register(&op, BrowserInterest::ForegroundDirect, WorkCost::default())
            .unwrap();
        for _ in 0..p.scheduler.credential_acquisitions_per_binding {
            let ticket = a
                .admit_request(
                    &op,
                    RequestIntent {
                        action: AccessAction::Authenticate,
                        ..intent()
                    },
                )
                .unwrap();
            assert!(matches!(
                a.complete_request(
                    ticket,
                    RequestOutcome {
                        completed_at: Tick(0),
                        result: Ok(()),
                        cost: WorkCost::default()
                    }
                ),
                CompletionDecision::Observed(_)
            ));
        }
        assert!(
            a.admit_request(
                &op,
                RequestIntent {
                    action: AccessAction::Authenticate,
                    ..intent()
                }
            )
            .is_err(),
            "a fifth login must be refused"
        );
    }
}
/// WP10b review (owner-accepted 2026-10-31): SFTP recovery backs off
/// exponentially from the interest's calibration floor, capped at
/// max(floor, 30 min); the first failure waits the floor itself.
#[test]
fn sftp_recovery_backs_off_exponentially_from_the_calibration_floor() {
    let p = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let visible = |failures| {
        p.sftp_recovery_interval(BrowserInterest::VisibleDirectory, failures)
            .as_secs()
    };
    assert_eq!(
        [1, 2, 3, 4, 5, 6, 7, 40].map(visible),
        [60, 120, 240, 480, 960, 1_800, 1_800, 1_800]
    );
    assert_eq!(visible(0), 60, "a success resets the count to the floor");
    let background = |failures| {
        p.sftp_recovery_interval(BrowserInterest::BackgroundCalibration, failures)
            .as_secs()
    };
    assert_eq!([1, 2, 3, 9].map(background), [600, 1_200, 1_800, 1_800]);
    assert_eq!(
        p.sftp_recovery_interval(BrowserInterest::ExpandedDirectory, 1)
            .as_secs(),
        300
    );
}

/// WP10b review P2-2: the SFTP foreground login reserve holds at the actual
/// login debit (the Authenticate dispatch), not only at launch admission:
/// two background calibrations admitted in one pump cannot both sign in and
/// leave an explicit gesture or Mounted Root Check without a login.
#[test]
fn sftp_background_logins_cannot_spend_the_foreground_login_reserve() {
    let clock = Arc::new(TestClock::default());
    let p = Policy::resolve(&fixture_policy()).unwrap();
    let scheduler = Scheduler::new(p, Tick(0));
    let a = Authority::new(scheduler.clone(), clock).unwrap();
    let rule = CompletionRule::QualifiedSource {
        profile: completion_profiles::SFTP_V3,
        clamp_to_generation: false,
    };
    let operation = |id: u64| OperationSlice {
        id: OperationId(id),
        pass: PassId(id),
        ..slice(&directory(), rule)
    };
    let login = || RequestIntent {
        action: AccessAction::Authenticate,
        ..intent()
    };
    let complete = |ticket| {
        assert!(matches!(
            a.complete_request(
                ticket,
                RequestOutcome {
                    completed_at: Tick(0),
                    result: Ok(()),
                    cost: WorkCost::default(),
                }
            ),
            CompletionDecision::Observed(_)
        ));
    };
    let cap = p.scheduler.credential_acquisitions_per_binding;
    assert_eq!(cap, 4);
    // Two logins already happened in this interval (cap − 2).
    let foreground = operation(1);
    a.register(
        &foreground,
        BrowserInterest::ForegroundDirect,
        WorkCost::default(),
    )
    .unwrap();
    for _ in 0..cap - 2 {
        complete(a.admit_request(&foreground, login()).unwrap());
    }
    // Two background calibrations are admitted before either signs in.
    let background = [operation(2), operation(3)];
    for (slice, class) in background.iter().zip([
        BrowserInterest::VisibleDirectory,
        BrowserInterest::ExpandedDirectory,
    ]) {
        let account = Account::directory(&slice.directory, slice.binding.as_ref(), slice.pass);
        scheduler
            .admit_sftp_operation(&account, class, Tick(0))
            .unwrap();
        a.register(slice, class, WorkCost::default()).unwrap();
    }
    // Each reaches its Authenticate dispatch: only one may take a login.
    complete(a.admit_request(&background[0], login()).unwrap());
    assert!(
        a.admit_request(&background[1], login()).is_err(),
        "background work spent the foreground login reserve"
    );
    assert_eq!(
        a.request_limit(background[1].id),
        Some(super::authority::RequestLimit::Authentication)
    );
    // The reserve promised one login for explicit work in this interval.
    complete(a.admit_request(&foreground, login()).unwrap());
}
/// WP11b: FTPS follows the owner-accepted SFTP recovery rule (exponential
/// from the calibration floor, capped at max(floor, 30 min)) with its own
/// D8-proposed floors, and its Mounted Root Check is one batch of names.
#[test]
fn ftps_recovery_backs_off_exponentially_from_the_calibration_floor() {
    let p = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let visible = |failures| {
        p.ftps_recovery_interval(BrowserInterest::VisibleDirectory, failures)
            .as_secs()
    };
    assert_eq!(
        [1, 2, 3, 4, 5, 6, 7, 40].map(visible),
        [60, 120, 240, 480, 960, 1_800, 1_800, 1_800]
    );
    assert_eq!(visible(0), 60, "a success resets the count to the floor");
    let background = |failures| {
        p.ftps_recovery_interval(BrowserInterest::BackgroundCalibration, failures)
            .as_secs()
    };
    assert_eq!([1, 2, 3, 9].map(background), [600, 1_200, 1_800, 1_800]);
    assert_eq!(
        p.ftps_calibration_interval(BrowserInterest::ExpandedDirectory)
            .as_secs(),
        300
    );
    let (check, _) = p.ftps_root_check_limits();
    assert_eq!(check.wall, Duration::from_secs(20));
    assert_eq!(
        check.entries,
        p.projection.native_batch.count as u64 + 1,
        "one batch plus a look-ahead name (WP11b review F1b)"
    );
    assert_eq!(
        check.batches, 2,
        "how the listing goes on after one full window is observable"
    );
}

/// WP11b (the WP10b review P2-2 rule): the FTPS foreground attempt reserve
/// holds at the actual connection-attempt debit (the Authenticate dispatch,
/// before DNS, TCP and TLS), not only at launch admission.
#[test]
fn ftps_background_attempts_cannot_spend_the_foreground_reserve() {
    let clock = Arc::new(TestClock::default());
    let p = Policy::resolve(&fixture_policy()).unwrap();
    let scheduler = Scheduler::new(p, Tick(0));
    let a = Authority::new(scheduler.clone(), clock).unwrap();
    let rule = CompletionRule::QualifiedSource {
        profile: completion_profiles::FTPS_MLSD,
        clamp_to_generation: false,
    };
    let operation = |id: u64| OperationSlice {
        id: OperationId(id),
        pass: PassId(id),
        ..slice(&directory(), rule)
    };
    let attempt = || RequestIntent {
        action: AccessAction::Authenticate,
        ..intent()
    };
    let complete = |ticket| {
        assert!(matches!(
            a.complete_request(
                ticket,
                RequestOutcome {
                    completed_at: Tick(0),
                    result: Ok(()),
                    cost: WorkCost::default(),
                }
            ),
            CompletionDecision::Observed(_)
        ));
    };
    let cap = p.scheduler.credential_acquisitions_per_binding;
    assert_eq!(cap, 4);
    let foreground = operation(1);
    a.register(
        &foreground,
        BrowserInterest::ForegroundDirect,
        WorkCost::default(),
    )
    .unwrap();
    for _ in 0..cap - 2 {
        complete(a.admit_request(&foreground, attempt()).unwrap());
    }
    let background = [operation(2), operation(3)];
    for (slice, class) in background.iter().zip([
        BrowserInterest::VisibleDirectory,
        BrowserInterest::ExpandedDirectory,
    ]) {
        let account = Account::directory(&slice.directory, slice.binding.as_ref(), slice.pass);
        scheduler
            .admit_ftps_operation(&account, class, Tick(0))
            .unwrap();
        a.register(slice, class, WorkCost::default()).unwrap();
    }
    complete(a.admit_request(&background[0], attempt()).unwrap());
    assert!(
        a.admit_request(&background[1], attempt()).is_err(),
        "background work spent the foreground attempt reserve"
    );
    assert_eq!(
        a.request_limit(background[1].id),
        Some(super::authority::RequestLimit::Authentication)
    );
    complete(a.admit_request(&foreground, attempt()).unwrap());
    // The minute is spent: even a gesture's attempt is refused now.
    assert!(a.admit_request(&foreground, attempt()).is_err());
}

#[test]
fn review_p2_credential_rate_does_not_reset_with_request_rate() {
    let p = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let s = Scheduler::new(p, Tick(0));
    let a = Account::directory(&directory(), None, PassId(1));
    for _ in 0..p.scheduler.credential_acquisitions_per_binding {
        s.admit_rate(&a, BrowserInterest::ForegroundDirect, true, Tick(0))
            .unwrap();
    }
    assert!(
        s.admit_rate(&a, BrowserInterest::ForegroundDirect, true, Tick(1_001))
            .is_err()
    );
    assert!(
        s.admit_rate(&a, BrowserInterest::ForegroundDirect, false, Tick(1_001))
            .is_ok()
    );
    assert!(
        s.admit_rate(&a, BrowserInterest::ForegroundDirect, true, Tick(60_001))
            .is_ok()
    );
}
#[test]
fn review_p2_proposed_snapshot_chunks_are_reachable_and_abortable() {
    let p = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let mut d = Delivery::new(
        BrowserViewRef {
            lease: BrowserLeaseId("lease".into()),
            epoch: 1,
        },
        p,
    );
    let prototype = wire_entries(1).pop().unwrap();
    let entries = (0..500)
        .map(|n| BrowserEntry {
            display_id: BrowserDisplayId(format!("row-{n}")),
            ..prototype.clone()
        })
        .collect();
    d.publish(entries, status(), |_| BrowserRemovalReason::WindowEvicted)
        .unwrap();
    assert!(
        matches!(d.next_event().unwrap().unwrap().body,BrowserEventBody::Snapshot{snapshot:BrowserSnapshot::Begin{chunks,..}} if chunks as usize == p.ipc.snapshot_chunks)
    );
    d.require_reset(BrowserResetReason::SlowConsumer).unwrap();
    assert!(matches!(
        d.next_event().unwrap().unwrap().body,
        BrowserEventBody::Snapshot {
            snapshot: BrowserSnapshot::Aborted { .. }
        }
    ));
    assert!(matches!(
        d.next_event().unwrap().unwrap().body,
        BrowserEventBody::ResetRequired { .. }
    ));
}
#[test]
fn review_p2_single_quarantined_operation_does_not_pause_endpoint() {
    let p = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let s = Scheduler::new(p, Tick(0));
    let a = Account::directory(&directory(), None, PassId(1));
    let payment = s
        .reserve(
            a.clone(),
            LiveResources {
                bytes: 40 * 1024 * 1024,
                ..p.scheduler.per_pass
            },
        )
        .unwrap();
    payment.quarantine();
    assert!(!s.quarantined(&a));
}
#[test]
fn review_p2_policy_rejects_incoherent_cross_field_limits() {
    let mutations: [fn(&mut BrowserPolicy); 9] = [
        |p| {
            if let PolicyValue::Decided(v) = &mut p.ipc {
                v.snapshot_chunks = 500;
            }
        },
        |p| {
            if let PolicyValue::Decided(v) = &mut p.ipc {
                v.reset_control.count = 1;
            }
        },
        |p| {
            if let PolicyValue::Decided(v) = &mut p.quarantine {
                v.per_endpoint.tasks = 4;
            }
        },
        |p| {
            if let PolicyValue::Decided(v) = &mut p.scheduler {
                v.per_root.bytes = 1024;
            }
        },
        |p| {
            if let PolicyValue::Decided(v) = &mut p.scheduler {
                v.per_window.bytes = 1024;
            }
        },
        |p| {
            if let PolicyValue::Decided(v) = &mut p.scheduler {
                v.process.bytes = 1024;
            }
        },
        |p| {
            if let PolicyValue::Decided(v) = &mut p.scheduler {
                v.per_pass = v.per_root;
            }
        },
        |p| {
            if let PolicyValue::Decided(v) = &mut p.ipc {
                v.unacknowledged.count = 64;
            }
        },
        |p| {
            if let PolicyValue::Decided(v) = &mut p.projection {
                v.pass_baseline_bytes = 4 * 1024 * 1024;
            }
        },
    ];
    for (i, mutate) in mutations.into_iter().enumerate() {
        let mut p = BrowserPolicy::proposed_v1(PolicyEpoch(1));
        mutate(&mut p);
        assert!(
            Policy::resolve(&p).is_err(),
            "invalid relation {i} accepted"
        );
    }
}
#[tokio::test]
async fn review_p0_proposed_oversize_can_restart_instead_of_quarantine_deadlock() {
    let inner = fake(false);
    inner.resumable.store(true, Ordering::SeqCst);
    let driver = Arc::new(RejectedDeliveryDriver {
        inner: inner.clone(),
        reject: AtomicBool::new(true),
        oversized: 40 * 1024 * 1024,
    });
    let mut browser = StorageBrowser::new(
        driver.clone(),
        inner.clock.clone(),
        BrowserPolicy::proposed_v1(PolicyEpoch(1)),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump_review(&mut browser, 40).await;
    driver.reject.store(false, Ordering::SeqCst);
    observed(browser.command(&owner(1), refresh_review(2, &view)));
    pump_review(&mut browser, 40).await;
    assert_eq!(inner.prepares.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn review_p2_late_finish_after_core_drop_keeps_its_committed_sequence() {
    let inner = fake(false);
    let mut browser = StorageBrowser::new(
        Arc::new(inner.clone()),
        inner.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    for _ in 0..20 {
        browser.poll().unwrap();
        if !browser.view(&owner(1), &view).unwrap().0.rows.is_empty() {
            break;
        }
        tokio::task::yield_now().await;
    }
    let sequence = browser.view(&owner(1), &view).unwrap().0.rows[0]
        .evidence
        .native_sequence;
    inner.blocked.store(true, Ordering::SeqCst);
    pump_review(&mut browser, 3).await;
    let authority = browser.authority.clone();
    drop(browser);
    inner.blocked.store(false, Ordering::SeqCst);
    inner.gate.notify_one();
    for _ in 0..20 {
        tokio::task::yield_now().await;
    }
    let facts = authority.settled_facts.lock().unwrap();
    assert_eq!(facts.len(), 1);
    assert_eq!(
        facts[0].projection,
        ProjectionSettlement::Committed {
            native_sequence: sequence
        }
    );
}

#[tokio::test]
async fn finding_compares_complete_traits_but_ignores_driver_epoch() {
    for changed in [false, true] {
        let inner = fake(false);
        let mut declared = traits();
        let mut learned = qualification();
        learned.server = BrowserQualificationState::NotQualified;
        learned.reason = Some(BrowserQualificationReason::MachineListingUnavailable);
        declared.enumeration.qualification = learned.clone();
        declared.completion.qualification = learned;
        *inner.reported_traits.lock().unwrap() = Some(declared.clone());
        let driver = Arc::new(Cr1FindingDriver(inner.clone()));
        let mut browser =
            StorageBrowser::new(driver, inner.clock.clone(), fixture_policy()).unwrap();
        browser.register_owner(owner(1)).unwrap();
        browser.register_root(registration(1, true)).unwrap();
        let view = observed(browser.command(&owner(1), observe(1)));
        let before = browser.view_traits(&owner(1), &view).unwrap().clone();
        declared.epoch = CapabilityEpoch(MAX_BROWSER_SEQUENCE);
        if changed {
            declared.identity = supported(CrossOperationIdentity::DevInoBirthtime);
            declared.lookup = supported(NameLookup::VolumeCaseSensitive);
            declared.comparator = supported(BrowserComparator::NoGlobalOrder);
            declared.metadata.value.as_mut().unwrap().native_identity = true;
            declared.continuation = supported(CrossOperationContinuation::ValidatedToken);
        }
        *inner.reported_traits.lock().unwrap() = Some(declared.clone());
        pump_review(&mut browser, 40).await;
        let after = browser.view_traits(&owner(1), &view).unwrap();
        assert_eq!(after.epoch != before.epoch, changed);
        assert_ne!(after.epoch, declared.epoch, "Driver cannot mint the epoch");
        declared.epoch = after.epoch;
        assert_eq!(after, &declared);
        if changed {
            assert!(browser.view(&owner(1), &view).unwrap().1.pass.is_none());
        }
    }
}

#[tokio::test]
async fn settlement_finding_rejects_a_different_binding() {
    let inner = fake(false);
    let driver = Arc::new(Cr1FindingDriver(inner.clone()));
    let mut browser = StorageBrowser::new(driver, inner.clock.clone(), fixture_policy()).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    let before = browser.view_traits(&owner(1), &view).unwrap().clone();
    *inner.binding.lock().unwrap() = Some(BindingRevision {
        revision: "different-revision".into(),
        trust_epoch: 1,
        connection: "different-connection".into(),
        endpoint: "different-endpoint".into(),
        binding: "different-binding".into(),
    });
    pump_review(&mut browser, 40).await;
    assert_eq!(browser.view_traits(&owner(1), &view).unwrap(), &before);
    let event = browser.next_event(&owner(1), &view).unwrap().unwrap();
    let BrowserEventBody::Snapshot {
        snapshot: BrowserSnapshot::Complete { window },
    } = event.body
    else {
        panic!("complete view");
    };
    assert!(
        matches!(window.status.freshness.state, BrowserFreshnessState::Paused { issue } if issue.code == BrowserErrorCode::ContinuationInvalid)
    );
    stale_binding(browser.command(&owner(1), refresh_review(2, &view)));
}

#[test]
fn cr2_prepared_limits_only_narrow_and_refusals_keep_their_causes() {
    let policy = Policy::resolve(&fixture_policy()).unwrap();
    let original = PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        id: OperationId(1),
        owner: owner(1),
        pass: PassId(1),
        binding: None,
        directory: directory(),
        scope: NativeScope::Directory,
        query: query(),
        purpose: OperationPurpose::InitialEnumeration,
        limits: policy.slice,
        cleanup: policy.cleanup,
        capability_epoch: CapabilityEpoch(1),
        policy_epoch: policy.epoch,
        completion_rule: CompletionRule::LocalOperationDeadline,
        acquisition: BrowserLeaseAcquisition::NoCredential,
        scheduling_class: BrowserInterest::ForegroundDirect,
        reservation_deadline: Tick(100),
    };
    // A Driver may narrow limits, but cannot add or erase native provenance.
    for (from, to) in [
        (
            PreparationRetryOrigin::None,
            PreparationRetryOrigin::NativeExplicitRetry,
        ),
        (
            PreparationRetryOrigin::NativeExplicitRetry,
            PreparationRetryOrigin::None,
        ),
    ] {
        let mut submitted = original.clone();
        submitted.native_retry_origin = from;
        let mut returned = submitted.clone();
        super::settle::admit_preparation(&submitted, &returned).unwrap();
        returned.native_retry_origin = to;
        assert_eq!(
            super::settle::admit_preparation(&submitted, &returned)
                .unwrap_err()
                .code,
            BrowserErrorCode::Protocol
        );
    }
    let mut narrowed = original.clone();
    narrowed.limits.entries /= 2;
    narrowed.limits.connect /= 2;
    narrowed.cleanup.grace /= 2;
    narrowed.reservation_deadline = Tick(90);
    super::settle::admit_preparation(&original, &narrowed).unwrap();
    let mut invalid = original.clone();
    invalid.limits.retained_bytes += 1;
    assert_eq!(
        super::settle::admit_preparation(&original, &invalid)
            .unwrap_err()
            .code,
        BrowserErrorCode::Limit
    );
    let mut invalid = original.clone();
    invalid.directory.expected_identity = Some(NativeObjectIdentity::Local {
        device: 1,
        inode: 2,
        birth_seconds: 3,
        birth_nanos: 4,
    });
    assert_eq!(
        super::settle::admit_preparation(&original, &invalid)
            .unwrap_err()
            .code,
        BrowserErrorCode::ContinuationInvalid
    );
    let mut invalid = original.clone();
    invalid.purpose = OperationPurpose::Recognition;
    assert_eq!(
        super::settle::admit_preparation(&original, &invalid)
            .unwrap_err()
            .code,
        BrowserErrorCode::Protocol
    );
    let mut invalid = original.clone();
    invalid.reservation_deadline = Tick(101);
    assert_eq!(
        super::settle::admit_preparation(&original, &invalid)
            .unwrap_err()
            .code,
        BrowserErrorCode::Limit
    );
}

#[test]
fn cr2_new_observation_invalidates_recognition_even_at_the_same_display_path() {
    let d = directory();
    let mut projection = Projection::new(d.clone(), Policy::resolve(&fixture_policy()).unwrap());
    let mut file = entry("same.parquet");
    file.size = Some(8);
    projection
        .apply(file.clone(), evidence(&d, 1, 1), None, Tick(1))
        .unwrap();
    projection.rows[0].wire.recognition = BrowserRecognition::Candidates {
        candidates: vec![BrowserFormatCandidate {
            format_id: "parquet".into(),
            callability: BrowserQualificationState::Unknown,
        }],
    };
    file.size = Some(12);
    projection
        .apply(file, evidence(&d, 3, 3), None, Tick(3))
        .unwrap();
    assert_eq!(
        projection.rows[0].wire.recognition,
        BrowserRecognition::Unknown
    );
    assert_eq!(projection.rows[0].wire.size, Some(12));
}

#[tokio::test]
async fn review_recognition_bad_locator_does_not_block_later_rows() {
    let driver = fake(false);
    driver.directories.store(true, Ordering::SeqCst);
    driver.reject_first_locator.store(true, Ordering::SeqCst);
    let mut browser = StorageBrowser::new(
        Arc::new(driver.clone()),
        driver.clock.clone(),
        fixture_policy(),
    )
    .unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    pump(&mut browser, 40).await;
    let mut found = None;
    for _ in 0..3 {
        if let Some(work) = browser
            .next_recognition(&owner(1), &view)
            .expect("one bad locator does not poison recognition")
        {
            found = Some(work);
            break;
        }
    }
    assert_ne!(
        found
            .expect("later row reaches recognition")
            .entry
            .native
            .key
            .name
            .bytes(),
        b"name-0"
    );
    assert!(matches!(
        browser.view(&owner(1), &view).unwrap().0.rows[0]
            .wire
            .recognition,
        BrowserRecognition::Unavailable { .. }
    ));
}

#[tokio::test]
async fn wp9_non_s3_reservation_expiry_waits_for_recovery_and_uses_a_new_slice() {
    let fake = fake(false);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.wall = Duration::from_millis(10);
    }
    if let PolicyValue::Decided(calibration) = &mut policy.calibration {
        calibration.backoff_max = Duration::from_millis(20);
    }
    let resolved = Policy::resolve(&policy).unwrap();
    let mut browser =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    let mut root = registration(1, true);
    root.calibration = BrowserCalibrationMode::BudgetedWhileActivated;
    browser.register_root(root).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    assert_eq!(
        browser.view_traits(&owner(1), &view).unwrap().endpoint,
        EndpointKind::LocalVolume
    );
    let expired_at = u64::try_from(resolved.slice.wall.as_millis()).unwrap();
    fake.clock.0.store(expired_at, Ordering::SeqCst);
    pump(&mut browser, 5).await;
    assert_eq!(
        fake.prepares.load(Ordering::SeqCst),
        0,
        "an expired queued slice must not start or spin"
    );
    fake.clock.0.store(
        expired_at + u64::try_from(resolved.calibration.backoff_max.as_millis()).unwrap() + 1,
        Ordering::SeqCst,
    );
    pump(&mut browser, 50).await;
    assert_eq!(fake.prepares.load(Ordering::SeqCst), 1);
    assert!(!browser.view(&owner(1), &view).unwrap().0.rows.is_empty());
}

#[tokio::test]
async fn wp9_non_s3_manual_only_deadline_does_not_authorize_automatic_retry() {
    let fake = fake(false);
    let mut policy = fixture_policy();
    if let PolicyValue::Decided(slice) = &mut policy.slice {
        slice.wall = Duration::from_millis(10);
    }
    if let PolicyValue::Decided(calibration) = &mut policy.calibration {
        calibration.backoff_max = Duration::from_millis(20);
    }
    let mut browser =
        StorageBrowser::new(Arc::new(fake.clone()), fake.clock.clone(), policy).unwrap();
    browser.register_owner(owner(1)).unwrap();
    browser.register_root(registration(1, true)).unwrap();
    let view = observed(browser.command(&owner(1), observe(1)));
    fake.clock.set(10);
    pump(&mut browser, 5).await;
    fake.clock.set(40);
    pump(&mut browser, 30).await;
    assert_eq!(
        fake.prepares.load(Ordering::SeqCst),
        0,
        "ManualOnly still needs another explicit gesture"
    );
    let Command::Observe(mut retry) = observe(2) else {
        unreachable!()
    };
    retry.existing = Some(view.clone());
    retry.directory = BrowserDirectoryRef::ExistingObservation;
    browser.command(&owner(1), Command::Observe(retry));
    pump(&mut browser, 50).await;
    assert!(!browser.view(&owner(1), &view).unwrap().0.rows.is_empty());
}
