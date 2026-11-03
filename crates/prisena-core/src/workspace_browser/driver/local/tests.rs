use std::collections::HashMap;
use std::sync::atomic::AtomicU64;
use std::time::{Duration, Instant};

use super::*;

#[derive(Default)]
struct Authority {
    sequence: AtomicU64,
    tickets: Mutex<HashMap<u64, (OperationId, Tick, DirectoryBindingEpoch, CapabilityEpoch)>>,
    reject_completion: AtomicU64,
    stop_on_completion: Option<LocalStop>,
    panic_completion: bool,
    panic_cleanup: bool,
    refuse_cleanup: bool,
    settlement_budget: Option<Arc<LocalBudget>>,
    settled: Mutex<Vec<(SettlementFacts, LiveResources)>>,
}

impl OperationAuthority for Authority {
    fn admit_retained_delivery(&self, slice: &OperationSlice) -> Result<(), BrowserFailure> {
        if self.clock().now() >= slice.deadline {
            Err(fail(BrowserErrorCode::OperationExpired))
        } else {
            Ok(())
        }
    }
    fn clock(&self) -> &dyn crate::workspace_browser::contract::BrowserClock {
        &MonotonicBrowserClock
    }
    fn admit_delivery(&self, ticket: &DispatchTicket) -> Result<(), Box<RefusedResult>> {
        if self.tickets.lock().unwrap().contains_key(&ticket.id.0)
            && ticket.id.0 != self.reject_completion.load(Ordering::Acquire)
            && self.clock().now() < ticket.deadline
        {
            Ok(())
        } else {
            Err(Box::new(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure: crate::workspace_browser::policy::failure(BrowserErrorCode::Revoked),
                cost: WorkCost::default(),
            }))
        }
    }

    fn admit_request(
        &self,
        operation: &OperationSlice,
        _: RequestIntent,
    ) -> Result<DispatchTicket, BrowserFailure> {
        let id = self.sequence.fetch_add(1, Ordering::AcqRel) + 1;
        self.tickets.lock().unwrap().insert(
            id,
            (
                operation.id,
                operation.deadline,
                operation.directory.directory_epoch,
                operation.capability_epoch,
            ),
        );
        Ok(DispatchTicket {
            id: DispatchId(id),
            authority: AuthorityId(1),
            operation: operation.id,
            owner: operation.owner.clone(),
            directory_epoch: operation.directory.directory_epoch,
            capability_epoch: operation.capability_epoch,
            generation: None,
            dispatched_at: Tick(0),
            deadline: operation.deadline,
            rule: operation.completion_rule,
        })
    }
    fn complete_request(
        &self,
        ticket: DispatchTicket,
        outcome: RequestOutcome,
    ) -> CompletionDecision {
        let expected = self.tickets.lock().unwrap().remove(&ticket.id.0);
        assert_eq!(
            expected,
            Some((
                ticket.operation,
                ticket.deadline,
                ticket.directory_epoch,
                ticket.capability_epoch
            ))
        );
        assert!(!self.panic_completion, "injected completion panic");
        if let Some(stop) = &self.stop_on_completion {
            stop.request_stop(StopReason::Capacity);
        }
        let result = if outcome.completed_at > ticket.deadline
            || ticket.id.0 == self.reject_completion.load(Ordering::Acquire)
        {
            Err(fail(BrowserErrorCode::OperationExpired))
        } else {
            outcome.result
        };
        match result {
            Ok(()) => CompletionDecision::Observed(ObservedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                evidence: ObservationEvidence {
                    interval: ObservationInterval {
                        start: Tick(0),
                        end: outcome.completed_at,
                    },
                    native_sequence: NativeObservationSequence(ticket.id.0),
                    entry_generation: None,
                    directory_epoch: ticket.directory_epoch,
                    capability_epoch: ticket.capability_epoch,
                },
            }),
            Err(failure) => CompletionDecision::Refused(RefusedResult {
                operation: ticket.operation,
                dispatch: ticket.id,
                failure,
                cost: outcome.cost,
            }),
        }
    }
    fn admit_cleanup(
        &self,
        operation: OperationId,
        action: CleanupAction,
    ) -> Result<CleanupTicket, BrowserFailure> {
        assert!(!self.panic_cleanup, "injected cleanup panic");
        if self.refuse_cleanup {
            return Err(fail(BrowserErrorCode::OperationExpired));
        }
        Ok(CleanupTicket {
            id: CleanupDispatchId(self.sequence.fetch_add(1, Ordering::AcqRel)),
            authority: AuthorityId(1),
            operation,
            action,
            allowance: CleanupAllowance {
                calls: 4,
                bytes: 0,
                tasks: 1,
                deadline: Tick(u64::MAX),
            },
        })
    }
    fn complete_cleanup(&self, _: CleanupTicket, _: WorkCost) -> Result<(), TicketRefusal> {
        Ok(())
    }
    fn settle_operation(
        &self,
        operation: OperationId,
        facts: SettlementFacts,
        remaining: Option<Box<dyn RetainedOwnership>>,
    ) -> Settlement {
        self.settled.lock().unwrap().push((
            facts.clone(),
            self.settlement_budget
                .as_ref()
                .map_or_else(LiveResources::default, |budget| budget.snapshot().0),
        ));
        Settlement {
            operation,
            facts,
            remaining,
        }
    }
}

#[tokio::test]
async fn rejected_refill_never_transfers_unobserved_records() {
    let temp = temp();
    for n in 0..10 {
        std::fs::write(temp.path().join(format!("f{n}")), []).unwrap();
    }
    let driver = driver(temp.path()).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let stop = driver.new_stop_handle(OperationId(1));
    let prepared = driver
        .prepare(
            request(&driver, &directory, 1, NativeScope::Directory),
            stop.clone(),
        )
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    let authority = Arc::new(Authority::default());
    authority.reject_completion.store(1, Ordering::Release);
    let mut op = driver
        .begin(
            prepared,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            authority,
        )
        .unwrap();
    assert!(matches!(
        op.next(demand(&driver, 50)).await,
        DriverStep::Failed(BrowserFailure {
            code: BrowserErrorCode::OperationExpired,
            ..
        })
    ));
    for n in 0..10 {
        std::fs::remove_file(temp.path().join(format!("f{n}"))).unwrap();
    }
    let finished = op
        .finish(FinishReason::Partial {
            reason: BrowserLimitReason::Deadline,
            restart_required: false,
        })
        .await;
    assert!(
        finished.continuation.is_none(),
        "refused refill cannot acquire newer evidence in another Slice"
    );
}

#[tokio::test]
async fn proposed_v1_prepares_and_delivers_a_real_local_window() {
    let resolved = crate::workspace_browser::policy::Policy::resolve(&BrowserPolicy::proposed_v1(
        PolicyEpoch(1),
    ))
    .unwrap();
    let local = LocalLimits::proposed_v1(&resolved);
    assert!(
        local.locator.raw_name_bytes
            <= prisena_format_plugin_host::root_handle::MAX_LOCAL_NAME_BYTES
    );
    let temp = temp();
    std::fs::write(temp.path().join("a"), []).unwrap();
    let driver = LocalDriver::open(
        temp.path(),
        NativeOwner {
            window: OwnerId(1),
            document: OwnerDocumentEpoch(1),
        },
        BrowserRootId("local-test".into()),
        MountAuthorityEpoch(1),
        local,
        LocalBudget::new(resolved.scheduler.per_root),
        Arc::new(crate::workspace_browser::policy::directory_epoch),
        Arc::new(MonotonicBrowserClock::new()),
    )
    .await
    .unwrap();
    let root = driver.bind_directory(b"").await.unwrap();
    let mut requested = request(&driver, &root, 1, NativeScope::Directory);
    (requested.limits, requested.cleanup) = resolved.source_limits(EndpointKind::LocalVolume);
    let stop = driver.new_stop_handle(requested.id);
    let prepared = driver.prepare(requested, stop.clone()).await.unwrap();
    let mut op = driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            Arc::new(Authority::default()),
        )
        .unwrap();
    let DriverStep::Batch(batch) = op
        .next(BatchDemand {
            entries: resolved.projection.ui_window.count,
            retained_bytes: resolved.projection.ui_window.bytes,
            backpressure_budget: resolved.calibration.stream_backpressure,
        })
        .await
    else {
        panic!("local window")
    };
    assert_eq!(batch.entries[0].key.name.bytes(), b"a");
    op.finish(FinishReason::End).await;
}

#[tokio::test]
async fn backpressure_failure_preserves_cumulative_omissions() {
    let temp = temp();
    for name in ["a", "oversized"] {
        std::fs::write(temp.path().join(name), []).unwrap();
    }
    let mut driver = driver(temp.path()).await;
    driver.limits.locator.raw_name_bytes = 1;
    let directory = driver.bind_directory(b"").await.unwrap();
    let mut op = operation(
        &driver,
        &directory,
        1,
        NamespaceWork::Enumerate(EnumerationStart::Beginning),
    )
    .await;
    let demand = BatchDemand {
        backpressure_budget: Duration::from_millis(1),
        ..demand(&driver, 50)
    };
    let DriverStep::Batch(batch) = op.next(demand).await else {
        panic!("batch")
    };
    assert_eq!(batch.omissions.unrepresentable, 1);
    tokio::time::sleep(Duration::from_millis(5)).await;
    let DriverStep::Failed(failure) = op.next(demand).await else {
        panic!("backpressure")
    };
    assert_eq!(
        failure.limiting_axis,
        Some(BrowserLimitReason::Backpressure)
    );
    assert_eq!(failure.omissions.unrepresentable, 1);
    let settlement = op.finish(FinishReason::Failed(failure)).await.settlement;
    assert_eq!(settlement.facts.omissions.unrepresentable, 1);
}

#[tokio::test]
async fn oversized_entry_is_counted_without_losing_its_good_neighbors() {
    let temp = temp();
    for name in ["a", "b", "oversized", "c", "d", "e"] {
        std::fs::write(temp.path().join(name), []).unwrap();
    }
    let mut driver = driver(temp.path()).await;
    driver.limits.locator.raw_name_bytes = 1;
    let directory = driver.bind_directory(b"").await.unwrap();
    let mut work = NamespaceWork::Enumerate(EnumerationStart::Beginning);
    let mut names = std::collections::HashSet::new();
    for id in 1..10 {
        let mut op = operation(&driver, &directory, id, work).await;
        match op.next(demand(&driver, 2)).await {
            DriverStep::Batch(batch) => {
                for entry in batch.entries {
                    names.insert(entry.key.name.bytes().to_vec());
                }
            }
            DriverStep::End(end) => {
                assert_eq!(names.len(), 5);
                assert_eq!(end.omissions.unrepresentable, 1);
                assert_eq!(end.basis, CompletenessBasis::ServerReported);
                assert_eq!(
                    end.completed_basis(),
                    Some(CompletenessBasis::KnownTruncated)
                );
                op.finish(FinishReason::End).await;
                return;
            }
            DriverStep::Failed(error) => {
                panic!("one unrepresentable name must not lose a batch: {error:?}")
            }
            _ => panic!("unexpected step"),
        }
        let continuation = op
            .finish(FinishReason::Partial {
                reason: BrowserLimitReason::Entries,
                restart_required: false,
            })
            .await
            .continuation
            .unwrap();
        work = NamespaceWork::Enumerate(EnumerationStart::Continuation(continuation));
    }
    panic!("traversal did not end");
}

#[tokio::test]
async fn capacity_stop_after_a_batch_can_pause_into_another_slice() {
    let temp = temp();
    for name in ["a", "b"] {
        std::fs::write(temp.path().join(name), []).unwrap();
    }
    let driver = driver(temp.path()).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let mut op = operation(
        &driver,
        &directory,
        1,
        NamespaceWork::Enumerate(EnumerationStart::Beginning),
    )
    .await;
    assert!(matches!(
        op.next(demand(&driver, 1)).await,
        DriverStep::Batch(_)
    ));
    op.stop_handle().request_stop(StopReason::Capacity);
    assert!(matches!(
        op.next(demand(&driver, 1)).await,
        DriverStep::Stopped
    ));
    let finished = op
        .finish(FinishReason::Partial {
            reason: BrowserLimitReason::ResidentCapacity,
            restart_required: false,
        })
        .await;
    assert!(
        finished.continuation.is_some(),
        "Capacity is a pause only when finish explicitly requests transfer"
    );
}

fn temp() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(".wp4-local-")
        .tempdir_in(std::env::temp_dir().canonicalize().unwrap())
        .unwrap()
}

fn limits() -> LocalLimits {
    LocalLimits {
        directories: 32,
        scan_entries: BASELINE_SCAN_ENTRIES,
        probe_entries: 10_001,
        probes: ProbeLimits {
            per_operation: CountAndBytes {
                count: 64,
                bytes: 128 * 1024,
            },
        },
        watch_latency: Duration::from_millis(50),
        locator: LocatorLimits {
            raw_name_bytes: 765,
            locator_bytes: 4096,
            metadata_bytes: 1024,
            depth: 64,
        },
    }
}

async fn driver(path: &Path) -> LocalDriver {
    driver_with_clock(path, Arc::new(MonotonicBrowserClock::new())).await
}

async fn driver_with_clock(path: &Path, clock: Arc<dyn BrowserClock>) -> LocalDriver {
    LocalDriver::open(
        &path.canonicalize().unwrap(),
        NativeOwner {
            window: OwnerId(1),
            document: OwnerDocumentEpoch(1),
        },
        BrowserRootId("local-test".into()),
        MountAuthorityEpoch(1),
        limits(),
        LocalBudget::new(LiveResources {
            bytes: 32 * 1024 * 1024,
            file_descriptors: 64,
            tasks: 16,
            ..LiveResources::default()
        }),
        Arc::new(crate::workspace_browser::policy::directory_epoch),
        clock,
    )
    .await
    .unwrap()
}

fn request(
    driver: &LocalDriver,
    directory: &LocalDirectory,
    id: u64,
    scope: NativeScope,
) -> PreparationRequest {
    PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        id: OperationId(id),
        owner: directory.binding().owner.clone(),
        pass: PassId(1),
        binding: None,
        directory: directory.binding().clone(),
        scope,
        query: BrowserQuery {
            sort: BrowserSort::SourceOrder,
            name_filter: None,
        },
        purpose: OperationPurpose::InitialEnumeration,
        limits: SliceLimits {
            connect: std::time::Duration::from_secs(5),
            handshake_input_bytes: 8 * 1024 * 1024,
            logical_requests: 20_000,
            physical_attempts: 20_000,
            batches: 2000,
            entries: 10_001,
            source_bytes: 64 * 1024 * 1024,
            retained_bytes: 1024 * 1024,
            wall: Duration::from_secs(30),
        },
        cleanup: CleanupLimits {
            calls: 4,
            bytes: 1024,
            tasks: 1,
            grace: Duration::from_secs(5),
        },
        capability_epoch: driver.source_traits(directory.binding()).unwrap().epoch,
        policy_epoch: PolicyEpoch(1),
        completion_rule: CompletionRule::LocalOperationDeadline,
        acquisition: BrowserLeaseAcquisition::NoCredential,
        scheduling_class: BrowserInterest::VisibleDirectory,
        reservation_deadline: Tick(driver.clock.now().0 + 30_000),
    }
}

async fn operation(
    driver: &LocalDriver,
    directory: &LocalDirectory,
    id: u64,
    work: NamespaceWork<LocalContinuation>,
) -> LocalOperation {
    let scope = match &work {
        NamespaceWork::Probes(p) => p.scope(),
        _ => NativeScope::Directory,
    };
    let request = request(driver, directory, id, scope);
    let stop = driver.new_stop_handle(request.id);
    let prepared = driver
        .prepare(request, stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    driver
        .begin(prepared, work, stop, Arc::new(Authority::default()))
        .unwrap()
}

fn demand(_driver: &LocalDriver, entries: usize) -> BatchDemand {
    BatchDemand {
        entries,
        retained_bytes: 1024 * 1024,
        backpressure_budget: std::time::Duration::from_millis(30_000),
    }
}

#[tokio::test]
async fn binding_epoch_ignores_children_but_retires_replaced_directory_and_continuation() {
    let temp = temp();
    binding_checks(temp.path()).await;
}

async fn binding_checks(path: &Path) {
    std::fs::create_dir_all(path.join("child/grandchild")).unwrap();
    let driver = driver(path).await;
    let child = driver.bind_directory(b"child").await.unwrap();
    let grandchild = driver.bind_directory(b"child/grandchild").await.unwrap();
    let mut op = operation(
        &driver,
        &child,
        1,
        NamespaceWork::Enumerate(EnumerationStart::Beginning),
    )
    .await;
    assert!(matches!(
        op.next(demand(&driver, 1)).await,
        DriverStep::Batch(_)
    ));
    let continuation = op
        .finish(FinishReason::Partial {
            reason: BrowserLimitReason::Entries,
            restart_required: false,
        })
        .await
        .continuation
        .unwrap();
    std::fs::write(path.join("child/new"), b"x").unwrap();
    assert_eq!(
        driver.bind_directory(b"child").await.unwrap().binding(),
        child.binding()
    );
    std::fs::rename(path.join("child"), path.join("old")).unwrap();
    std::fs::create_dir(path.join("child")).unwrap();
    let replacement = driver.bind_directory(b"child").await.unwrap();
    assert!(replacement.binding().directory_epoch.get() > child.binding().directory_epoch.get());
    assert!(driver.source_traits(child.binding()).is_err());
    assert!(driver.source_traits(grandchild.binding()).is_err());
    let req = request(&driver, &replacement, 2, NativeScope::Directory);
    let stop = driver.new_stop_handle(req.id);
    let prepared = driver
        .prepare(req, stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    assert!(
        driver
            .begin(
                prepared,
                NamespaceWork::Enumerate(EnumerationStart::Continuation(continuation)),
                stop,
                Arc::new(Authority::default())
            )
            .is_err()
    );
}

#[tokio::test]
async fn forward_stream_reaches_ten_thousand_across_slices_and_releases_payment() {
    let temp = temp();
    forward_checks(temp.path()).await;
}

async fn forward_checks(path: &Path) {
    for n in 0..10_037 {
        std::fs::write(path.join(format!("f{n:05}")), []).unwrap();
    }
    let driver = driver(path).await;
    let budget = Arc::clone(&driver.budget);
    let directory = driver.bind_directory(b"").await.unwrap();
    let mut work = NamespaceWork::Enumerate(EnumerationStart::Beginning);
    let mut names = std::collections::HashSet::new();
    let mut id = 0;
    loop {
        id += 1;
        let mut op = operation(&driver, &directory, id, work).await;
        let mut limited = false;
        for _ in 0..4 {
            match op.next(demand(&driver, 113)).await {
                DriverStep::Batch(batch) => {
                    for entry in batch.entries {
                        assert!(names.insert(entry.key.name.bytes().to_vec()));
                    }
                }
                DriverStep::Failed(failure) => {
                    assert_eq!(failure.code, BrowserErrorCode::Limit);
                    limited = true;
                    break;
                }
                _ => panic!("large directory must remain a partial traversal"),
            }
        }
        let settled = op
            .finish(FinishReason::Partial {
                reason: BrowserLimitReason::Entries,
                restart_required: false,
            })
            .await;
        if limited {
            assert!(settled.continuation.is_none());
            break;
        }
        if names.len() == BASELINE_SCAN_ENTRIES {
            assert!(settled.continuation.is_none());
            break;
        }
        assert_eq!(
            settled.settlement.facts.resources,
            ResourceSettlement::TransferredToObservation
        );
        assert_eq!(settled.settlement.facts.live.file_descriptors, 1);
        work = NamespaceWork::Enumerate(EnumerationStart::Continuation(
            settled.continuation.unwrap(),
        ));
    }
    assert_eq!(names.len(), BASELINE_SCAN_ENTRIES);
    assert!(names.len() >= BASELINE_VISIBLE_ENTRIES);
    drop(directory);
    drop(driver);
    assert_eq!(budget.snapshot().0, LiveResources::default());
}

async fn exact_names(
    driver: &LocalDriver,
    directory: &LocalDirectory,
    names: &[&str],
) -> (Vec<ProbeFinding>, Settlement) {
    let probes = names
        .iter()
        .map(|name| NameBindingProbe {
            directory: directory.binding().clone(),
            key: RawKey {
                name: RawName::new(name.as_bytes().to_vec(), 765).unwrap(),
                comparator: BrowserComparator::NoGlobalOrder,
                facet: BrowserFacet::Name,
            },
            kind: ProbeKind::ExactName,
            expected_observation: ObservationGeneration(1),
        })
        .collect();
    let batch = NameBindingProbeBatch::new(probes, driver.limits.probes).unwrap();
    let mut op = operation(driver, directory, 40, NamespaceWork::Probes(batch)).await;
    let mut results = Vec::new();
    loop {
        match op.next(demand(driver, 100)).await {
            DriverStep::Probe { result, .. } => results.push(result.finding),
            DriverStep::ProbesFinished { completed } => {
                assert_eq!(completed, names.len());
                break;
            }
            DriverStep::Failed(failure) => panic!("probe failed: {failure:?}"),
            _ => panic!("unexpected probe step"),
        }
    }
    let settlement = op.finish(FinishReason::End).await.settlement;
    assert!(settlement.remaining.is_none());
    assert_eq!(settlement.facts.resources, ResourceSettlement::Released);
    assert_eq!(settlement.facts.live, LiveResources::default());
    (results, settlement)
}

async fn spelling_checks(path: &Path, expected_case: Option<bool>) {
    std::fs::write(path.join("CaseName"), b"case").unwrap();
    std::fs::write(path.join("\u{e9}"), b"normalization").unwrap();
    let driver = driver(path).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    if let Some(expected) = expected_case {
        assert_eq!(directory.0.handle.volume().case_sensitive, Some(expected));
    }
    std::fs::rename(path.join("CaseName"), path.join("casename")).unwrap();
    std::fs::rename(path.join("\u{e9}"), path.join("temporary-spelling")).unwrap();
    std::fs::rename(path.join("temporary-spelling"), path.join("e\u{301}")).unwrap();
    if expected_case == Some(false) {
        assert!(std::fs::symlink_metadata(path.join("CaseName")).is_ok());
    }
    // APFS normalization-insensitive lookup succeeds for the retired spelling.
    assert!(std::fs::symlink_metadata(path.join("\u{e9}")).is_ok());
    let (findings, _owner) = exact_names(
        &driver,
        &directory,
        &["CaseName", "casename", "\u{e9}", "e\u{301}"],
    )
    .await;
    assert!(matches!(
        findings[0],
        ProbeFinding::AbsentInAuthorizedViewAt
    ));
    assert!(matches!(findings[1], ProbeFinding::PresentAt { .. }));
    assert!(matches!(
        findings[2],
        ProbeFinding::AbsentInAuthorizedViewAt
    ));
    assert!(matches!(findings[3], ProbeFinding::PresentAt { .. }));
}

#[tokio::test]
async fn exact_probe_preserves_case_and_normalization_spelling() {
    spelling_checks(temp().path(), None).await;
}

#[tokio::test]
async fn cancelled_operation_drops_real_stream_and_reservations() {
    let temp = temp();
    std::fs::write(temp.path().join("file"), b"x").unwrap();
    let driver = driver(temp.path()).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let baseline = driver.budget.snapshot().0;
    let mut op = operation(
        &driver,
        &directory,
        1,
        NamespaceWork::Enumerate(EnumerationStart::Beginning),
    )
    .await;
    op.stop_handle().request_stop(StopReason::Cancelled);
    assert!(matches!(
        op.next(demand(&driver, 50)).await,
        DriverStep::Stopped
    ));
    op.finish(FinishReason::Stopped(StopReason::Cancelled))
        .await;
    assert_eq!(driver.budget.snapshot().0, baseline);
}

#[tokio::test]
async fn shared_root_alias_keeps_original_fd_payment_after_driver_drop() {
    let temp = temp();
    let driver = driver(temp.path()).await;
    let budget = Arc::clone(&driver.budget);
    let shared = driver.root_handle();
    drop(driver);
    assert_eq!(budget.snapshot().0.file_descriptors, 1);
    shared.validate().unwrap();
    drop(shared);
    assert_eq!(budget.snapshot().0, LiveResources::default());
}

fn watch_request(driver: &LocalDriver, directory: &LocalDirectory, id: u64) -> ChangeHintRequest {
    ChangeHintRequest {
        watch: OperationId(id),
        scope: ChangeHintScope::Subtree {
            root: directory.binding().clone(),
            bounds: SubtreeHintBounds {
                max_depth: 64,
                max_relative_path_bytes: 4096,
                max_observed_directories: 32,
            },
        },
        capability_epoch: driver.source_traits(directory.binding()).unwrap().epoch,
        limits: ChangeHintLimits {
            batch: CountAndBytes {
                count: 64,
                bytes: 128 * 1024,
            },
            pending_flushes: 2,
        },
        startup_deadline: Tick(driver.clock.now().0 + 10_000),
    }
}

async fn watch_checks(path: &Path) -> (f64, f64, LiveResources) {
    let driver = driver(path).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let request = watch_request(&driver, &directory, 50);
    let control = driver.new_control(request.watch);
    let started = Instant::now();
    let mut watch = driver.subscribe(request, control.clone()).await.unwrap();
    // Startup success precedes the very first enumeration.
    let mut op = operation(
        &driver,
        &directory,
        51,
        NamespaceWork::Enumerate(EnumerationStart::Beginning),
    )
    .await;
    assert!(matches!(
        op.next(demand(&driver, 50)).await,
        DriverStep::Batch(_) | DriverStep::End(_)
    ));
    let first_screen = started.elapsed().as_secs_f64() * 1000.0;
    op.finish(FinishReason::Partial {
        reason: BrowserLimitReason::Entries,
        restart_required: false,
    })
    .await;
    static WRITE_ID: AtomicU64 = AtomicU64::new(0);
    let written_name = format!(
        "watch-created-{}-{}",
        std::process::id(),
        WRITE_ID.fetch_add(1, Ordering::AcqRel)
    );
    let expected_path = HintPath::new(
        vec![RawName::new(written_name.as_bytes().to_vec(), 765).unwrap()],
        SubtreeHintBounds {
            max_depth: 64,
            max_relative_path_bytes: 4096,
            max_observed_directories: 32,
        },
    )
    .unwrap();
    assert!(!path.join(&written_name).exists());
    let changed = Instant::now();
    std::fs::write(path.join(&written_name), b"x").unwrap();
    control.request_flush(FlushId(1)).unwrap();
    let timeout_control = control.clone();
    let stopper = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(8)).await;
        timeout_control.request_stop(StopReason::Deadline);
    });
    let mut event_latency = None;
    let mut flushed = false;
    while event_latency.is_none() || !flushed {
        match watch.next().await {
            ChangeHintStep::Batch(batch) => {
                batch
                    .validate(watch_request(&driver, &directory, 50).limits)
                    .unwrap();
                for hint in &batch.hints {
                    if let ChangeHint::Subtree(hint) = hint
                        && hint.relative_path == expected_path
                    {
                        assert_eq!(hint.root, *directory.binding());
                        assert_eq!(hint.reason, InvalidationReason::Changed);
                        event_latency
                            .get_or_insert_with(|| changed.elapsed().as_secs_f64() * 1000.0);
                    }
                }
            }
            ChangeHintStep::FlushCompleted { id, receipt } => {
                assert_eq!(id, FlushId(1));
                // A zero/early receipt is legal: flush is not a write barrier.
                eprintln!(
                    "WP4 flush_ms={:.3} receipt={receipt:?}",
                    changed.elapsed().as_secs_f64() * 1000.0
                );
                flushed = true;
            }
            ChangeHintStep::Stopped => panic!("FSEvents delivery timed out"),
            ChangeHintStep::Failed(error) => panic!("FSEvents failed: {error:?}"),
        }
    }
    stopper.abort();
    let _ = stopper.await;
    let peak = driver.budget.snapshot().1;
    watch.finish().await;
    eprintln!(
        "WP4 exact_changed_path={written_name} first_window_ms={first_screen:.3} event_receipt_ms={:.3} configured_latency_ms={}",
        event_latency.unwrap(),
        driver.limits.watch_latency.as_millis()
    );
    (first_screen, event_latency.unwrap(), peak)
}

#[tokio::test]
#[ignore = "requires access to fseventsd; sandbox Start(false) is not success"]
async fn native_watcher_starts_before_scan_and_flush_completes() {
    let temp = temp();
    watch_checks(temp.path()).await;
}

/// Runs both APFS modes in disposable images under this worktree; the guard
/// detaches on success or assertion failure. No sudo or persistent image.
#[tokio::test]
#[ignore = "requires hdiutil create/attach permission; runs both APFS modes"]
async fn apfs_volume_matrix() {
    for (format, case_sensitive) in [("APFS", false), ("Case-sensitive APFS", true)] {
        let temp = tempfile::Builder::new()
            .prefix(".wp4-apfs-")
            .tempdir_in(std::env::current_dir().unwrap())
            .unwrap();
        let image = temp.path().join("volume.dmg");
        let mount = temp.path().join("mount");
        std::fs::create_dir(&mount).unwrap();
        let create = std::process::Command::new("hdiutil")
            .args([
                "create",
                "-size",
                "128m",
                "-fs",
                format,
                "-volname",
                "PrisenaWP4",
            ])
            .arg(&image)
            .output()
            .unwrap();
        assert!(
            create.status.success(),
            "hdiutil create: {}",
            String::from_utf8_lossy(&create.stderr)
        );
        let attach = std::process::Command::new("hdiutil")
            .arg("attach")
            .arg(&image)
            .arg("-mountpoint")
            .arg(&mount)
            .arg("-nobrowse")
            .output()
            .unwrap();
        assert!(
            attach.status.success(),
            "hdiutil attach: {}",
            String::from_utf8_lossy(&attach.stderr)
        );
        struct Mounted(std::path::PathBuf);
        impl Drop for Mounted {
            fn drop(&mut self) {
                let detached = std::process::Command::new("hdiutil")
                    .arg("detach")
                    .arg(&self.0)
                    .status()
                    .is_ok_and(|s| s.success());
                if !detached {
                    let _ = std::process::Command::new("hdiutil")
                        .args(["detach", "-force"])
                        .arg(&self.0)
                        .status();
                }
            }
        }
        let mounted = Mounted(mount.clone());
        spelling_checks(&mount, Some(case_sensitive)).await;
        for name in ["bindings", "stream", "watch-root"] {
            std::fs::create_dir(mount.join(name)).unwrap();
        }
        binding_checks(&mount.join("bindings")).await;
        forward_checks(&mount.join("stream")).await;
        root_changed_checks(&mount.join("watch-root")).await;
        let measured = watch_checks(&mount).await;
        eprintln!(
            "WP4 APFS case_sensitive={case_sensitive}: first_screen_ms={:.3}, event_ms={:.3}, paid_peak={:?}",
            measured.0, measured.1, measured.2
        );
        drop(mounted);
    }
}

#[tokio::test]
#[ignore = "repeatable native measurements; no SLA or application/UI acceptance"]
async fn local_measurements() {
    let temp = temp();
    for n in 0..10_000 {
        std::fs::write(temp.path().join(format!("f{n:05}")), []).unwrap();
    }
    let running = Arc::new(AtomicBool::new(true));
    let fd_peak = Arc::new(AtomicU64::new(0));
    let sampling = Arc::clone(&running);
    let peak_counter = Arc::clone(&fd_peak);
    let sampler = std::thread::spawn(move || {
        while sampling.load(Ordering::Acquire) {
            let count = std::fs::read_dir("/dev/fd").unwrap().count() as u64;
            peak_counter.fetch_max(count, Ordering::AcqRel);
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    for iteration in 0..5 {
        let started = Instant::now();
        let driver = driver(temp.path()).await;
        let directory = driver.bind_directory(b"").await.unwrap();
        let mut operation = operation(
            &driver,
            &directory,
            1,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
        )
        .await;
        let DriverStep::Batch(batch) = operation.next(demand(&driver, 50)).await else {
            panic!("expected first window");
        };
        let first = started.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(batch.entries.len(), 50);
        let peak = driver.budget.snapshot().1;
        eprintln!(
            "WP4 sample={iteration} entries=10000 window=50 first_screen_ms={first:.3} paid_peak_bytes={} reserved_peak_fds={} tasks={}",
            peak.bytes, peak.file_descriptors, peak.tasks
        );
        operation
            .finish(FinishReason::Partial {
                reason: BrowserLimitReason::Entries,
                restart_required: false,
            })
            .await;
    }
    running.store(false, Ordering::Release);
    sampler.join().unwrap();
    eprintln!(
        "WP4 process_peak_fds={} sample_interval_ms=1 includes_sampler_fd=true; event latency measured separately by native_watcher test",
        fd_peak.load(Ordering::Acquire)
    );
    eprintln!(
        "WP4 process_peak_rss_bytes={} (Darwin getrusage RUSAGE_SELF, includes fixture creation and test runtime)",
        peak_rss_bytes()
    );
}

fn peak_rss_bytes() -> i64 {
    #[repr(C)]
    struct TimeValue {
        seconds: i64,
        microseconds: i32,
    }
    #[repr(C)]
    struct Usage {
        user: TimeValue,
        system: TimeValue,
        maximum_resident: i64,
        remaining: [i64; 13],
    }
    unsafe extern "C" {
        fn getrusage(who: i32, usage: *mut Usage) -> i32;
    }
    let mut usage = std::mem::MaybeUninit::<Usage>::uninit();
    // SAFETY: Darwin's 64-bit rusage layout from sys/resource.h; RUSAGE_SELF
    // writes the complete struct. macOS ru_maxrss is bytes, not Linux KiB.
    assert_eq!(unsafe { getrusage(0, usage.as_mut_ptr()) }, 0);
    // SAFETY: getrusage succeeded and initialized the output.
    unsafe { usage.assume_init() }.maximum_resident
}

#[tokio::test]
async fn watcher_start_failure_or_finish_releases_all_reserved_work() {
    let temp = temp();
    let driver = driver_with_clock(temp.path(), Arc::new(|| Tick(0))).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let baseline = driver.budget.snapshot().0;
    for result in [Err(BrowserErrorCode::EndpointUnavailable), Ok(())] {
        let request = watch_request(&driver, &directory, 71);
        let control = driver.new_control(request.watch);
        control.test_start_result(result);
        match driver.subscribe(request, control.clone()).await {
            Ok(subscription) => {
                assert!(result.is_ok());
                assert!(driver.watch_active.load(Ordering::Acquire));
                assert!(driver.budget.snapshot().0.file_descriptors > baseline.file_descriptors);
                subscription.finish().await;
            }
            Err(failure) => {
                assert_eq!(result, Err(BrowserErrorCode::EndpointUnavailable));
                assert_eq!(failure.failure.code, BrowserErrorCode::EndpointUnavailable);
                assert!(failure.retained.is_none());
            }
        }
        assert_eq!(control.test_native_starts(), 0, "scripted startup only");
        assert!(!driver.watch_active.load(Ordering::Acquire));
        assert_eq!(driver.budget.snapshot().0, baseline);
        assert!(control.request_flush(FlushId(1)).is_err());
    }
}

#[tokio::test]
async fn ps_e_round2_real_watcher_start_and_finish_return_to_baseline() {
    let temp = temp();
    // Only the startup deadline is frozen. This variant really calls
    // FSEventStreamCreate/Start and, on success, native stop/fence/release.
    let driver = driver_with_clock(temp.path(), Arc::new(|| Tick(0))).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let baseline = driver.budget.snapshot().0;
    let request = watch_request(&driver, &directory, 71);
    let control = driver.new_control(request.watch);
    let native = async {
        match driver.subscribe(request, control.clone()).await {
            Ok(subscription) => {
                assert!(driver.watch_active.load(Ordering::Acquire));
                assert!(driver.budget.snapshot().0.file_descriptors > baseline.file_descriptors);
                subscription.finish().await;
                true
            }
            Err(failure) => {
                // Sandboxed fseventsd refusal is not a successful stream.
                assert_eq!(failure.failure.code, BrowserErrorCode::EndpointUnavailable);
                assert!(failure.retained.is_none());
                false
            }
        }
    };
    let started = tokio::time::timeout(Duration::from_secs(120), native)
        .await
        .unwrap_or_else(|_| {
            panic!(
                "real watcher watchdog expired: active={}, starts={}, budget={:?}",
                driver.watch_active.load(Ordering::Acquire),
                control.test_native_starts(),
                driver.budget.snapshot().0
            )
        });
    assert_eq!(
        control.test_native_starts(),
        1,
        "the default test must attempt real startup"
    );
    assert!(!driver.watch_active.load(Ordering::Acquire));
    assert_eq!(driver.budget.snapshot().0, baseline);
    assert!(control.request_flush(FlushId(1)).is_err());
    println!("PS-E real watcher: started={started}; native_attempts=1; budget_returned=true");
}

#[tokio::test]
async fn ps_e_retired_local_payment_wakes_collection_on_last_release() {
    use crate::workspace_browser::policy::Policy;
    use crate::workspace_browser::scheduler::{Account, Scheduler};
    use crate::workspace_browser::sim::exec::poll_once;
    use std::pin::pin;

    let temp = temp();
    let mut driver = driver_with_clock(temp.path(), Arc::new(|| Tick(0))).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let scheduler = Scheduler::new(policy, Tick(0));
    let wake = Arc::new(tokio::sync::Notify::new());
    driver.enable_sync(scheduler.clone(), wake.clone());
    let baseline = scheduler.usage();
    let resources = LiveResources {
        file_descriptors: 1,
        ..LiveResources::default()
    };
    let original = driver.budget.reserve(resources).unwrap();
    let last_owner = original.clone();
    let monitor = budget::PaymentWatch(Arc::downgrade(&original));
    let payment = scheduler
        .reserve(Account::observation(directory.binding(), None), resources)
        .unwrap();
    scheduler.retain_until_released(
        payment,
        Box::new(monitor),
        ResourceSettlement::TransferredToObservation,
    );
    let _ = poll_once(pin!(wake.notified()));
    drop(original);
    scheduler.collect_retired();
    assert_eq!(
        scheduler.usage().file_descriptors,
        baseline.file_descriptors + 1
    );
    assert!(poll_once(pin!(wake.notified())).is_pending());
    drop(last_owner);
    assert!(
        poll_once(pin!(wake.notified())).is_ready(),
        "actual Local release must wake a pump with no timer or queued work"
    );
    scheduler.collect_retired();
    assert_eq!(scheduler.usage(), baseline);
}

#[tokio::test]
async fn ancestor_replacement_with_same_leaf_advances_epoch() {
    let temp = temp();
    std::fs::create_dir_all(temp.path().join("a/leaf")).unwrap();
    let driver = driver(temp.path()).await;
    let before = driver.bind_directory(b"a/leaf").await.unwrap();
    std::fs::rename(temp.path().join("a"), temp.path().join("old")).unwrap();
    std::fs::create_dir(temp.path().join("a")).unwrap();
    std::fs::rename(temp.path().join("old/leaf"), temp.path().join("a/leaf")).unwrap();
    let after = driver.bind_directory(b"a/leaf").await.unwrap();
    assert_eq!(before.0.handle.identity(), after.0.handle.identity());
    assert!(after.binding().directory_epoch.get() > before.binding().directory_epoch.get());
    assert!(driver.source_traits(before.binding()).is_err());
}

#[tokio::test]
async fn buffered_entries_keep_source_interval_across_slices() {
    let temp = temp();
    for i in 0..10 {
        std::fs::write(temp.path().join(format!("file{i}")), []).unwrap();
    }
    let driver = driver(temp.path()).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let mut op = operation(
        &driver,
        &directory,
        1,
        NamespaceWork::Enumerate(EnumerationStart::Beginning),
    )
    .await;
    let DriverStep::Batch(first) = op.next(demand(&driver, 1)).await else {
        panic!("batch");
    };
    let continued = op
        .finish(FinishReason::Partial {
            reason: BrowserLimitReason::Entries,
            restart_required: false,
        })
        .await;
    tokio::time::sleep(Duration::from_millis(10)).await;
    let mut op = operation(
        &driver,
        &directory,
        2,
        NamespaceWork::Enumerate(EnumerationStart::Continuation(
            continued.continuation.unwrap(),
        )),
    )
    .await;
    let DriverStep::Batch(second) = op.next(demand(&driver, 1)).await else {
        panic!("batch");
    };
    assert_eq!(first.evidence, second.evidence);
    assert!(driver.clock.now() > second.evidence.interval.end);
    op.finish(FinishReason::End).await;
}

#[tokio::test]
async fn prepared_cannot_cross_driver_or_mutate_frozen_slice() {
    let temp = temp();
    let first = driver(temp.path()).await;
    let second = driver(temp.path()).await;
    let directory = first.bind_directory(b"").await.unwrap();
    let stop = first.new_stop_handle(OperationId(1));
    let prepared = first
        .prepare(
            request(&first, &directory, 1, NativeScope::Directory),
            stop.clone(),
        )
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    assert!(
        second
            .begin(
                prepared,
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                Arc::new(Authority::default())
            )
            .is_err()
    );
    let stop = first.new_stop_handle(OperationId(2));
    let mut prepared = first
        .prepare(
            request(&first, &directory, 2, NativeScope::Directory),
            stop.clone(),
        )
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    prepared.slice.deadline.0 += 1;
    assert!(
        first
            .begin(
                prepared,
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                Arc::new(Authority::default())
            )
            .is_err()
    );
}

#[test]
fn invalid_capacity_math_is_refused_before_reserving() {
    let mut invalid = limits();
    invalid.probes.per_operation.bytes = usize::MAX;
    assert!(invalid.operation_bytes().is_err());
    invalid.locator.locator_bytes = usize::MAX;
    assert!(invalid.binding_bytes().is_err());
}

#[test]
fn probe_repacking_checks_all_repeated_locator_bytes_before_cloning() {
    let binding = DirectoryBinding {
        expected_identity: None,
        owner: NativeOwner {
            window: OwnerId(1),
            document: OwnerDocumentEpoch(1),
        },
        root: BrowserRootId("root".into()),
        mount_epoch: MountAuthorityEpoch(1),
        directory_epoch: DirectoryBindingEpoch::after(0).unwrap(),
        locator: vec![b'a'; 4096],
    };
    let probes = (0..64)
        .map(|_| NameBindingProbe {
            directory: binding.clone(),
            key: RawKey {
                name: RawName::new(b"x".to_vec(), 765).unwrap(),
                comparator: BrowserComparator::NoGlobalOrder,
                facet: BrowserFacet::Name,
            },
            kind: ProbeKind::ExactName,
            expected_observation: ObservationGeneration(1),
        })
        .collect();
    let batch = NameBindingProbeBatch::new(
        probes,
        ProbeLimits {
            per_operation: CountAndBytes {
                count: 64,
                bytes: 1024 * 1024,
            },
        },
    )
    .unwrap();
    let result = operation::probe_copy_size(
        &batch,
        ProbeLimits {
            per_operation: CountAndBytes {
                count: 64,
                bytes: 4096,
            },
        },
    );
    assert_eq!(
        result.unwrap_err().limiting_axis,
        Some(BrowserLimitReason::Bytes)
    );
}

#[tokio::test]
#[ignore = "requires access to fseventsd and native WatchRoot delivery"]
async fn native_root_changed_is_explicit() {
    let temp = temp();
    root_changed_checks(temp.path()).await;
}

async fn root_changed_checks(path: &Path) {
    let root = path.join("root");
    std::fs::create_dir(&root).unwrap();
    let driver = driver(&root).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let request = watch_request(&driver, &directory, 77);
    let control = driver.new_control(request.watch);
    let mut subscription = driver.subscribe(request, control.clone()).await.unwrap();
    std::fs::rename(&root, path.join("moved")).unwrap();
    control.request_flush(FlushId(1)).unwrap();
    let timeout_control = control.clone();
    let stopper = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(8)).await;
        timeout_control.request_stop(StopReason::Deadline);
    });
    let mut found = false;
    while !found {
        match subscription.next().await {
            ChangeHintStep::Batch(batch) => {
                found = batch.hints.iter().any(|hint| match hint {
                    ChangeHint::Subtree(hint) => hint.reason == InvalidationReason::RootChanged,
                    ChangeHint::Directory(hint) => hint.reason == InvalidationReason::RootChanged,
                })
            }
            ChangeHintStep::FlushCompleted { .. } => {}
            _ => break,
        }
    }
    stopper.abort();
    let _ = stopper.await;
    subscription.finish().await;
    assert!(
        found,
        "WatchRoot must explicitly invalidate the old Root binding"
    );
}

#[tokio::test]
async fn stop_reasons_and_explicit_finish_control_transfer() {
    for reason in [
        StopReason::Capacity,
        StopReason::Deadline,
        StopReason::Cancelled,
        StopReason::OwnerReleased,
        StopReason::Revoked,
        StopReason::Rebinding,
    ] {
        for partial in [true, false] {
            let temp = temp();
            for name in ["a", "b"] {
                std::fs::write(temp.path().join(name), []).unwrap();
            }
            let driver = driver(temp.path()).await;
            let directory = driver.bind_directory(b"").await.unwrap();
            let baseline = driver.budget.snapshot().0;
            let mut op = operation(
                &driver,
                &directory,
                1,
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
            )
            .await;
            let DriverStep::Batch(first) = op.next(demand(&driver, 1)).await else {
                panic!("batch");
            };
            let first_name = first.entries[0].key.name.clone();
            drop(first);
            op.stop_handle().request_stop(reason);
            assert!(matches!(
                op.next(demand(&driver, 1)).await,
                DriverStep::Stopped
            ));
            let finish = if partial {
                FinishReason::Partial {
                    reason: BrowserLimitReason::ResidentCapacity,
                    restart_required: false,
                }
            } else {
                FinishReason::Stopped(reason)
            };
            let finished = op.finish(finish).await;
            let should_transfer =
                partial && matches!(reason, StopReason::Capacity | StopReason::Deadline);
            assert_eq!(
                finished.continuation.is_some(),
                should_transfer,
                "{reason:?}, partial={partial}"
            );
            if let Some(continuation) = finished.continuation {
                let mut next = operation(
                    &driver,
                    &directory,
                    2,
                    NamespaceWork::Enumerate(EnumerationStart::Continuation(continuation)),
                )
                .await;
                let DriverStep::Batch(second) = next.next(demand(&driver, 1)).await else {
                    panic!("batch");
                };
                assert_ne!(first_name, second.entries[0].key.name);
                drop(second);
                next.finish(FinishReason::End).await;
            }
            assert_eq!(driver.budget.snapshot().0, baseline);
        }
    }
}

#[test]
fn terminal_stop_cannot_be_weakened_into_pause() {
    let stop = LocalStop {
        operation: OperationId(1),
        reason: Arc::new(AtomicU8::new(0)),
    };
    stop.request_stop(StopReason::Capacity);
    stop.request_stop(StopReason::Revoked);
    stop.request_stop(StopReason::Deadline);
    assert_eq!(stop.reason(), Some(StopReason::Revoked));
    assert!(!stop.allows_transfer());
}

#[tokio::test]
async fn a_stop_inside_an_unpublished_batch_poisoned_the_stream() {
    let temp = temp();
    for n in 0..6 {
        std::fs::write(temp.path().join(format!("f{n}")), []).unwrap();
    }
    let driver = driver(temp.path()).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let stop = driver.new_stop_handle(OperationId(1));
    let prepared = driver
        .prepare(
            request(&driver, &directory, 1, NativeScope::Directory),
            stop.clone(),
        )
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    let authority = Arc::new(Authority {
        stop_on_completion: Some(stop.clone()),
        ..Authority::default()
    });
    let mut op = driver
        .begin(
            prepared,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            authority,
        )
        .unwrap();
    assert!(matches!(
        op.next(demand(&driver, 5)).await,
        DriverStep::Stopped
    ));
    assert!(
        op.finish(FinishReason::Partial {
            reason: BrowserLimitReason::ResidentCapacity,
            restart_required: false
        })
        .await
        .continuation
        .is_none()
    );
}

#[tokio::test]
async fn core_settles_returned_facts_after_activity_is_released() {
    for (panic_completion, panic_cleanup) in [(false, false), (true, false), (false, true)] {
        let temp = temp();
        std::fs::write(temp.path().join("a"), []).unwrap();
        let driver = driver(temp.path()).await;
        let directory = driver.bind_directory(b"").await.unwrap();
        let baseline = driver.budget.snapshot().0;
        let stop = driver.new_stop_handle(OperationId(1));
        let prepared = driver
            .prepare(
                request(&driver, &directory, 1, NativeScope::Directory),
                stop.clone(),
            )
            .await
            .unwrap()
            .into_operation()
            .unwrap();
        let authority = Arc::new(Authority {
            panic_completion,
            panic_cleanup,
            settlement_budget: Some(Arc::clone(&driver.budget)),
            ..Authority::default()
        });
        let mut op = driver
            .begin(
                prepared,
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                authority.clone(),
            )
            .unwrap();
        let step = op.next(demand(&driver, 1)).await;
        assert_eq!(matches!(step, DriverStep::Failed(_)), panic_completion);
        drop(step);
        let finished = op.finish(FinishReason::End).await;
        assert_eq!(
            finished.settlement.facts.resources,
            ResourceSettlement::Released
        );
        assert!(
            authority.settled.lock().unwrap().is_empty(),
            "Driver finish must not settle"
        );
        let raw = finished.settlement;
        let _ = authority.settle_operation(raw.operation, raw.facts, raw.remaining);
        let settled = authority.settled.lock().unwrap();
        assert_eq!(settled.len(), 1);
        assert_eq!(
            settled[0].1, baseline,
            "no idle activity alias may remain at settlement"
        );
    }
}

#[tokio::test]
async fn probe_partial_failure_preserves_positive_and_finish_returns_payment() {
    let temp = temp();
    for n in 0..600 {
        std::fs::write(temp.path().join(format!("entry-{n:04}")), []).unwrap();
    }
    let driver = driver(temp.path()).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let mut sample = directory.0.handle.stream().unwrap();
    sample.refill().unwrap();
    let prisena_format_plugin_host::root_handle::LocalRecord::Entry(first) =
        sample.pop().unwrap().unwrap()
    else {
        panic!("entry");
    };
    drop(sample);
    let names = [first.name, b"not-there".to_vec()];
    let probes = names
        .iter()
        .map(|name| NameBindingProbe {
            directory: directory.binding().clone(),
            key: RawKey {
                name: RawName::new(name.clone(), 765).unwrap(),
                comparator: BrowserComparator::NoGlobalOrder,
                facet: BrowserFacet::Name,
            },
            kind: ProbeKind::ExactName,
            expected_observation: ObservationGeneration(1),
        })
        .collect();
    let batch = NameBindingProbeBatch::new(probes, driver.limits.probes).unwrap();
    let mut request = request(&driver, &directory, 1, batch.scope());
    request.limits.physical_attempts = 1;
    let baseline = driver.budget.snapshot().0;
    let stop = driver.new_stop_handle(request.id);
    let prepared = driver
        .prepare(request, stop.clone())
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    let mut op = driver
        .begin(
            prepared,
            NamespaceWork::Probes(batch),
            stop,
            Arc::new(Authority::default()),
        )
        .unwrap();
    let DriverStep::Probe {
        result: positive, ..
    } = op.next(demand(&driver, 1)).await
    else {
        panic!("positive");
    };
    assert!(matches!(positive.finding, ProbeFinding::PresentAt { .. }));
    let DriverStep::Probe {
        result: unknown, ..
    } = op.next(demand(&driver, 1)).await
    else {
        panic!("indeterminate");
    };
    assert!(matches!(
        unknown.finding,
        ProbeFinding::Indeterminate { failure: Some(_) }
    ));
    let finished = op.finish(FinishReason::End).await;
    assert!(finished.settlement.remaining.is_none());
    assert_eq!(finished.settlement.facts.live, LiveResources::default());
    assert_eq!(driver.budget.snapshot().0, baseline);
    // The core's probe account now owns these still-live replies.
    drop((positive, unknown));
}

#[test]
fn qualification_is_scoped_to_volume_kind_and_locality() {
    for (name, local, expected) in [
        ("apfs", true, true),
        ("hfs", true, true),
        ("smbfs", false, false),
        ("afpfs", false, false),
        ("nfs", false, false),
        ("msdos", true, false),
        ("apfs", false, false),
    ] {
        let mut native_name = [0; 16];
        native_name[..name.len()].copy_from_slice(name.as_bytes());
        let kind = match name {
            "apfs" => VolumeKind::Apfs,
            "hfs" => VolumeKind::HfsPlus,
            _ => VolumeKind::Other(native_name),
        };
        let traits = traits_for_volume(
            VolumeFacts {
                device: 1,
                local,
                case_sensitive: Some(false),
                kind,
            },
            CapabilityEpoch(1),
        );
        assert_eq!(
            traits.identity.value == Some(CrossOperationIdentity::DevInoBirthtime),
            expected
        );
        assert_eq!(
            traits.containment.value == Some(NamespaceContainment::DescriptorRelativeNoFollow),
            expected
        );
        assert_eq!(
            traits.identity.qualification.server == BrowserQualificationState::Supported,
            expected
        );
        if !local {
            assert_eq!(traits.hints.value, Some(ChangeHints::None));
            assert_eq!(
                traits.enumeration.qualification.reason,
                Some(BrowserQualificationReason::LocalNetworkVolumePolling)
            );
            assert_eq!(
                traits.enumeration.qualification.server,
                BrowserQualificationState::Unknown
            );
            assert_eq!(
                traits.enumeration.qualification.application,
                BrowserQualificationState::NotQualified
            );
        }
    }
    for errno in [rustix::io::Errno::LOOP, rustix::io::Errno::NOTDIR] {
        assert_eq!(
            io_failure(std::io::Error::from_raw_os_error(errno.raw_os_error())).code,
            BrowserErrorCode::ContinuationInvalid
        );
    }
}

#[tokio::test]
async fn cr3_failed_watch_start_produces_persistent_polling_until_activation() {
    use crate::workspace_browser::{policy::Policy, scheduler::Scheduler};
    let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wp8-checks");
    std::fs::create_dir_all(&parent).unwrap();
    let fixture = tempfile::tempdir_in(parent).unwrap();
    let mut driver = driver(fixture.path()).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
    let sync = driver.enable_sync(
        Scheduler::new(policy, driver.clock.now()),
        Arc::new(tokio::sync::Notify::new()),
    );
    let mut expired = request(&driver, &directory, 90, NativeScope::Directory);
    expired.reservation_deadline = Tick(0);
    // Exercise the actual subscribe rejection without requiring fseventsd.
    sync.start(&driver, &expired).await;
    assert_eq!(
        sync.polling_reason(),
        Some(BrowserQualificationReason::LocalWatchUnavailablePolling)
    );
    sync.start(
        &driver,
        &request(&driver, &directory, 91, NativeScope::Directory),
    )
    .await;
    assert!(
        !driver.watch_active.load(Ordering::Acquire),
        "no automatic restart after failure"
    );
    assert_eq!(
        sync.polling_reason(),
        Some(BrowserQualificationReason::LocalWatchUnavailablePolling)
    );
    sync.activate();
    sync.start(&driver, &expired).await;
    assert_eq!(
        sync.polling_reason(),
        Some(BrowserQualificationReason::LocalWatchUnavailablePolling)
    );
}

#[tokio::test]
async fn capacity_refusals_are_limits_before_filesystem_or_watcher_startup() {
    let temp = temp();
    let driver = driver(temp.path()).await;
    assert_eq!(
        driver
            .bind_directory(&vec![b'x'; driver.limits.locator.locator_bytes + 1])
            .await
            .err()
            .unwrap()
            .code,
        BrowserErrorCode::Limit
    );
    let directory = driver.bind_directory(b"").await.unwrap();
    let mut request = watch_request(&driver, &directory, 1);
    request.limits.batch.count = 0;
    let control = driver.new_control(request.watch);
    assert_eq!(
        driver
            .subscribe(request, control)
            .await
            .err()
            .unwrap()
            .failure
            .code,
        BrowserErrorCode::Limit
    );
}

#[tokio::test]
async fn startup_fence_refuses_released_or_expired_watch_before_fsevents_start() {
    let temp = temp();
    let now = Arc::new(AtomicU64::new(1_000));
    let clock = Arc::clone(&now);
    let driver = driver_with_clock(
        temp.path(),
        Arc::new(move || Tick(clock.load(Ordering::Acquire))),
    )
    .await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let baseline = driver.budget.snapshot().0;
    // The owner releases the admitted watch while its startup waits, or the
    // startup deadline passes first: neither may reach fseventsd.
    for (id, expected) in [
        (70, BrowserErrorCode::Cancelled),
        (71, BrowserErrorCode::OperationExpired),
    ] {
        let request = watch_request(&driver, &directory, id);
        let control = driver.new_control(request.watch);
        let startup = driver.admit_hints(request, control.clone()).unwrap();
        assert!(driver.watch_active.load(Ordering::Acquire));
        if expected == BrowserErrorCode::Cancelled {
            control.request_stop(StopReason::OwnerReleased);
        } else {
            now.fetch_add(10_000, Ordering::AcqRel);
        }
        let refused = startup.start().await.err().unwrap();
        assert_eq!(refused.failure.code, expected);
        assert_eq!(control.test_native_starts(), 0, "no FSEventStreamStart");
        assert!(!driver.watch_active.load(Ordering::Acquire));
        assert_eq!(driver.budget.snapshot().0, baseline, "payment returned");
    }
}

#[tokio::test]
async fn local_close_needs_no_network_cleanup_ticket() {
    let temp = temp();
    std::fs::write(temp.path().join("a"), []).unwrap();
    let driver = driver(temp.path()).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let baseline = driver.budget.snapshot().0;
    let stop = driver.new_stop_handle(OperationId(1));
    let prepared = driver
        .prepare(
            request(&driver, &directory, 1, NativeScope::Directory),
            stop.clone(),
        )
        .await
        .unwrap()
        .into_operation()
        .unwrap();
    let mut op = driver
        .begin(
            prepared,
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            Arc::new(Authority {
                refuse_cleanup: true,
                ..Authority::default()
            }),
        )
        .unwrap();
    assert!(matches!(
        op.next(demand(&driver, 1)).await,
        DriverStep::Batch(_)
    ));
    let settled = op.finish(FinishReason::End).await.settlement;
    assert_eq!(settled.facts.cost.cleanup_calls, 0);
    assert_eq!(driver.budget.snapshot().0, baseline);
}

#[tokio::test]
async fn an_unprepared_cross_volume_child_has_conservative_traits_and_reports_discovery() {
    let driver = driver(Path::new("/")).await;
    let root = driver.bind_directory(b"").await.unwrap();
    let mut parent = operation(
        &driver,
        &root,
        700,
        NamespaceWork::Enumerate(EnumerationStart::Beginning),
    )
    .await;
    let DriverStep::Batch(batch) = parent.next(demand(&driver, 500)).await else {
        panic!("root listing")
    };
    let entry = batch
        .entries
        .iter()
        .find(|entry| entry.key.name.bytes() == b"dev")
        .unwrap();
    let child = DirectoryBinding {
        locator: driver
            .child_locator(root.binding(), entry)
            .unwrap()
            .into_bytes(),
        directory_epoch: crate::workspace_browser::policy::directory_epoch().unwrap(),
        expected_identity: entry.identity.clone(),
        ..root.binding().clone()
    };
    let before = driver.source_traits(&child).unwrap();
    assert_eq!(before.identity.value, Some(CrossOperationIdentity::None));
    assert_eq!(before.lookup.value, Some(NameLookup::Unknown));
    drop(batch);
    parent.finish(FinishReason::End).await;
    let mut requested = request(&driver, &root, 701, NativeScope::Directory);
    requested.directory = child.clone();
    let stop = driver.new_stop_handle(requested.id);
    let prepared = driver.prepare(requested, stop.clone()).await.unwrap();
    let after = driver.source_traits(&child).unwrap();
    assert_eq!(after.identity.value, Some(CrossOperationIdentity::None));
    assert_eq!(after.lookup.value, Some(NameLookup::VolumeCaseSensitive));
    let mut op = driver
        .begin(
            prepared.into_operation().unwrap(),
            NamespaceWork::Enumerate(EnumerationStart::Beginning),
            stop,
            Arc::new(Authority::default()),
        )
        .unwrap();
    // getattrlistbulk may describe the mount point on its parent volume.
    // The expected-identity fence still takes precedence over any rows; the
    // learned capability is also returned by finish on that failure path.
    let finding = CapabilityFinding {
        enumeration: after.enumeration.qualification.clone(),
        completion: after.completion.qualification.clone(),
    };
    let pending_finding = match op.next(demand(&driver, 1)).await {
        DriverStep::Capability(actual) => {
            assert_eq!(actual, finding);
            None
        }
        DriverStep::Directory(DirectoryObservation::IdentityChanged { previous, .. }) => {
            assert_eq!(Some(previous), child.expected_identity);
            Some(finding)
        }
        _ => panic!("capability or identity finding must precede rows"),
    };
    assert_eq!(
        op.finish(FinishReason::End)
            .await
            .settlement
            .facts
            .capability,
        pending_finding
    );
}

#[tokio::test]
async fn cr1_child_locator_carries_parent_identity_into_listing_and_probe() {
    let temp = temp();
    std::fs::create_dir(temp.path().join("child")).unwrap();
    let driver = driver(temp.path()).await;
    let root = driver.bind_directory(b"").await.unwrap();
    let mut parent = operation(
        &driver,
        &root,
        800,
        NamespaceWork::Enumerate(EnumerationStart::Beginning),
    )
    .await;
    let DriverStep::Batch(batch) = parent.next(demand(&driver, 50)).await else {
        panic!("parent listing");
    };
    let entry = batch
        .entries
        .iter()
        .find(|e| e.key.name.bytes() == b"child")
        .unwrap();
    let expected = entry.identity.clone().expect("qualified local identity");
    let child = DirectoryBinding {
        locator: driver
            .child_locator(root.binding(), entry)
            .unwrap()
            .into_bytes(),
        expected_identity: Some(expected.clone()),
        directory_epoch: crate::workspace_browser::policy::directory_epoch().unwrap(),
        ..root.binding().clone()
    };
    assert_eq!(child.locator, b"child");
    drop(batch);
    parent.finish(FinishReason::End).await;
    std::fs::rename(temp.path().join("child"), temp.path().join("old-child")).unwrap();
    std::fs::create_dir(temp.path().join("child")).unwrap();
    for probes in [false, true] {
        let work = if probes {
            NamespaceWork::Probes(
                NameBindingProbeBatch::new(
                    vec![NameBindingProbe {
                        directory: child.clone(),
                        key: RawKey {
                            name: RawName::new(b"absent".to_vec(), 765).unwrap(),
                            comparator: BrowserComparator::NoGlobalOrder,
                            facet: BrowserFacet::Name,
                        },
                        kind: ProbeKind::ExactName,
                        expected_observation: ObservationGeneration(1),
                    }],
                    limits().probes,
                )
                .unwrap(),
            )
        } else {
            NamespaceWork::Enumerate(EnumerationStart::Beginning)
        };
        let scope = match &work {
            NamespaceWork::Probes(batch) => batch.scope(),
            _ => NativeScope::Directory,
        };
        let mut req = request(&driver, &root, 801 + u64::from(probes), scope);
        req.directory = child.clone();
        let stop = driver.new_stop_handle(req.id);
        let prepared = driver
            .prepare(req, stop.clone())
            .await
            .unwrap()
            .into_operation()
            .unwrap();
        let mut op = driver
            .begin(prepared, work, stop, Arc::new(Authority::default()))
            .unwrap();
        assert!(
            matches!(op.next(demand(&driver, 1)).await, DriverStep::Directory(DirectoryObservation::IdentityChanged { previous, .. }) if previous == expected)
        );
        assert!(op.finish(FinishReason::End).await.continuation.is_none());
    }
    std::fs::remove_dir(temp.path().join("child")).unwrap();
    std::fs::write(temp.path().join("child"), b"file").unwrap();
    let mut req = request(&driver, &root, 803, NativeScope::Directory);
    req.directory = child;
    let error = driver
        .prepare(req, driver.new_stop_handle(OperationId(803)))
        .await
        .err()
        .unwrap();
    assert_eq!(
        error.directory_observation,
        Some(DirectoryObservation::ReplacedByNonDirectory)
    );
}

#[tokio::test]
async fn cr1_probe_result_keeps_its_original_payment_after_finish() {
    let temp = temp();
    std::fs::write(temp.path().join("name"), b"value").unwrap();
    let driver = driver(temp.path()).await;
    let directory = driver.bind_directory(b"").await.unwrap();
    let baseline = driver.budget.snapshot().0;
    let batch = NameBindingProbeBatch::new(
        vec![NameBindingProbe {
            directory: directory.binding().clone(),
            key: RawKey {
                name: RawName::new(b"name".to_vec(), 765).unwrap(),
                comparator: BrowserComparator::NoGlobalOrder,
                facet: BrowserFacet::Name,
            },
            kind: ProbeKind::ExactName,
            expected_observation: ObservationGeneration(1),
        }],
        limits().probes,
    )
    .unwrap();
    let mut op = operation(&driver, &directory, 804, NamespaceWork::Probes(batch)).await;
    let probe = op.next(demand(&driver, 1)).await;
    assert!(
        matches!(&probe, DriverStep::Probe { ownership, result } if ownership.live_resources().bytes > 0 && matches!(result.finding, ProbeFinding::PresentAt { .. }))
    );
    let finished = op.finish(FinishReason::End).await.settlement;
    assert_eq!(
        finished.facts.resources,
        ResourceSettlement::TransferredToObservation
    );
    assert!(driver.budget.snapshot().0.bytes > baseline.bytes);
    let monitor = finished.remaining.unwrap();
    drop(probe);
    assert_eq!(monitor.live_resources(), LiveResources::default());
    assert_eq!(driver.budget.snapshot().0, baseline);
}

/// WP-P regression: an unprepared child declares unknown volume traits, so
/// its first prepare always reports a finding. The core adopts it and retires
/// that Pass; it must restart under the adopted epoch rather than refuse the
/// operation's next batch and pause the first Expand on ContinuationInvalid.
#[tokio::test]
async fn core_first_child_observation_restarts_after_adopted_finding() {
    use crate::workspace_browser::browser::{Command, RootRegistration, StorageBrowser};
    let temp = temp();
    std::fs::create_dir(temp.path().join("child")).unwrap();
    for name in ["a", "b", "c"] {
        std::fs::write(temp.path().join("child").join(name), b"x").unwrap();
    }
    let driver = Arc::new(driver(temp.path()).await);
    let owner = driver.owner.clone();
    let root_id = driver.root_id.clone();
    let mut browser = StorageBrowser::new(
        driver.clone(),
        driver.clock.clone(),
        BrowserPolicy::proposed_v1(PolicyEpoch(1)),
    )
    .unwrap();
    browser.register_owner(owner.clone()).unwrap();
    browser
        .register_root(RootRegistration {
            window: owner.window,
            root: root_id.clone(),
            mount_epoch: driver.mount,
            locator: Vec::new(),
            binding: None,
            acquisition: BrowserLeaseAcquisition::NoCredential,
            calibration: BrowserCalibrationMode::ExplicitAndManualOnly,
            activated: true,
        })
        .unwrap();
    let observe = |sequence, directory| {
        Command::Observe(Box::new(BrowserObserveRequest {
            request_sequence: sequence,
            existing: None,
            root: root_id.clone(),
            directory,
            interest: BrowserInterest::ForegroundDirect,
            activation: BrowserActivationIntent::ActivateForBrowsing,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            freshness: BrowserFreshnessDemand::CachedAllowed,
            window_rows: 50,
            pins: BrowserPins {
                focus: None,
                selected: Vec::new(),
                expanded: Vec::new(),
                range: None,
            },
        }))
    };
    let observed = |receipt| match receipt {
        BrowserCommandReceipt::Sequenced {
            outcome: BrowserReceiptOutcome::Observed { view },
            ..
        } => view,
        other => panic!("observation refused: {other:?}"),
    };
    let root = observed(browser.command(&owner, observe(1, BrowserDirectoryRef::Root)));
    let mut child_row = None;
    for _ in 0..2000 {
        browser.poll().unwrap();
        child_row = browser
            .view(&owner, &root)
            .unwrap()
            .0
            .rows
            .iter()
            .find_map(|row| {
                (row.wire.name.display == "child")
                    .then_some(row.wire.directory_binding_epoch)
                    .flatten()
                    .map(|epoch| (row.wire.display_id.clone(), epoch))
            });
        if child_row.is_some() && browser.stats().running == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let (display_id, epoch) = child_row.expect("navigable child row");
    let child = observed(browser.command(
        &owner,
        observe(
            2,
            BrowserDirectoryRef::Entry {
                view: root,
                display_id,
                directory_binding_epoch: Some(epoch),
            },
        ),
    ));
    let before = browser.view_traits(&owner, &child).unwrap().epoch;
    for _ in 0..2000 {
        browser.poll().unwrap();
        let (projection, reconcile, _) = browser.view(&owner, &child).unwrap();
        if projection.rows.len() == 3
            && matches!(
                reconcile.coverage.traversal,
                BrowserTraversal::CompletedTraversal { .. }
            )
            && browser.stats().running == 0
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let (projection, reconcile, _) = browser.view(&owner, &child).unwrap();
    assert_ne!(
        browser.view_traits(&owner, &child).unwrap().epoch,
        before,
        "the child's first prepare reports and the core adopts a finding"
    );
    assert!(
        matches!(
            reconcile.coverage.traversal,
            BrowserTraversal::CompletedTraversal { .. }
        ),
        "first child observation restarted and completed: {:?}",
        reconcile.coverage
    );
    let mut names: Vec<_> = projection
        .rows
        .iter()
        .map(|row| row.wire.name.display.clone())
        .collect();
    names.sort();
    assert_eq!(names, ["a", "b", "c"]);
}

#[tokio::test]
async fn core_adopts_cross_volume_traits_after_local_finding() {
    use crate::workspace_browser::browser::{Command, RootRegistration, StorageBrowser};
    let driver = Arc::new(driver(Path::new("/")).await);
    let owner = driver.owner.clone();
    let root_id = driver.root_id.clone();
    let mut browser = StorageBrowser::new(
        driver.clone(),
        driver.clock.clone(),
        BrowserPolicy::proposed_v1(PolicyEpoch(1)),
    )
    .unwrap();
    browser.register_owner(owner.clone()).unwrap();
    // /dev crosses from the root APFS volume to devfs. Use its native root
    // binding without a parent inode witness: mount-point identity replacement
    // is covered separately and must not obscure capability adoption here.
    browser
        .register_root(RootRegistration {
            window: owner.window,
            root: root_id.clone(),
            mount_epoch: driver.mount,
            locator: b"dev".to_vec(),
            binding: None,
            acquisition: BrowserLeaseAcquisition::NoCredential,
            calibration: BrowserCalibrationMode::ExplicitAndManualOnly,
            activated: true,
        })
        .unwrap();
    let receipt = browser.command(
        &owner,
        Command::Observe(Box::new(BrowserObserveRequest {
            request_sequence: 1,
            existing: None,
            root: root_id,
            directory: BrowserDirectoryRef::Root,
            interest: BrowserInterest::ForegroundDirect,
            activation: BrowserActivationIntent::PreserveActivation,
            query: BrowserQuery {
                sort: BrowserSort::SourceOrder,
                name_filter: None,
            },
            freshness: BrowserFreshnessDemand::Reconcile,
            window_rows: 50,
            pins: BrowserPins {
                focus: None,
                selected: Vec::new(),
                expanded: Vec::new(),
                range: None,
            },
        })),
    );
    let BrowserCommandReceipt::Sequenced {
        outcome: BrowserReceiptOutcome::Observed { view },
        ..
    } = receipt
    else {
        panic!("native observation: {receipt:?}");
    };
    let before = browser.view_traits(&owner, &view).unwrap().clone();
    assert_eq!(before.lookup.value, Some(NameLookup::Unknown));
    for _ in 0..200 {
        browser.poll().unwrap();
        if browser.view_traits(&owner, &view).unwrap().epoch != before.epoch {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    let adopted = browser.view_traits(&owner, &view).unwrap().clone();
    assert_eq!(adopted.identity.value, Some(CrossOperationIdentity::None));
    assert_eq!(adopted.lookup.value, Some(NameLookup::VolumeCaseSensitive));
    assert_ne!(adopted.epoch, before.epoch);
    let directory = browser.view(&owner, &view).unwrap().0.directory.clone();
    let actual = driver.source_traits(&directory).unwrap();
    assert_eq!(adopted.identity, actual.identity);
    assert_eq!(adopted.lookup, actual.lookup);
    assert_eq!(adopted.comparator, actual.comparator);
    // The finish handoff must not undo facts learned from the live volume.
    for _ in 0..200 {
        browser.poll().unwrap();
        if browser.stats().running == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(browser.stats().running, 0);
    assert_eq!(browser.view_traits(&owner, &view).unwrap(), &adopted);
}

/// WP-P guard: every `getattrlistbulk` refill of a Local rescan is one
/// admitted BackgroundCalibration request. With the 32 KiB buffer and the
/// fixture's 20-byte names a refill held 315 entries (measured), so a rescan
/// at the 10,000-entry ceiling is 32 requests and dirty follow-ups run at most
/// once per `local_dirty_interval`. The class rate must cover that, or a
/// burst of changes cuts rescans with Limit(Requests) and the no-progress rule
/// freezes the live view (measured at 32/s: 4 of 40 changes shown).
#[test]
fn local_rescans_fit_the_background_calibration_rate() {
    let policy = crate::workspace_browser::policy::Policy::resolve(&BrowserPolicy::proposed_v1(
        PolicyEpoch(1),
    ))
    .unwrap();
    let entries_per_refill = 315;
    let refills = baseline::LOCAL_SCANNED_PER_DIRECTORY.div_ceil(entries_per_refill) as u128;
    let rescans_per_interval =
        policy.scheduler.rate_interval.as_millis() / policy.local_dirty_interval().as_millis();
    assert!(
        u128::from(
            policy
                .scheduler
                .background_calibration
                .requests_per_interval
        ) >= refills * rescans_per_interval,
        "a ceiling-sized rescan per dirty interval must fit the class rate"
    );
}

/// C1: real Local capture of a 100k directory reaches the 10k scan ceiling;
/// native ExplicitRetry starts a new foreground Pass before the 600 s gate.
#[tokio::test]
#[ignore = "PS-A acceptance fixture: creates 100k hard links; run explicitly outside the normal unit suite"]
async fn ps_a_explicit_retry_of_100k_local_directory_starts_before_requalification() {
    use crate::workspace_browser::browser::{Command, RootRegistration, StorageBrowser};
    let checks = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/PS-A-checks");
    std::fs::create_dir_all(&checks).unwrap();
    let temp = tempfile::Builder::new()
        .prefix("100k-local-")
        .tempdir_in(checks)
        .unwrap();
    let items = temp.path().join("items");
    std::fs::create_dir(&items).unwrap();
    for group in 0..10 {
        let seed = temp.path().join(format!("seed-{group}"));
        std::fs::write(&seed, b"PAR1PAR1").unwrap();
        for index in 0..10_000 {
            std::fs::hard_link(&seed, items.join(format!("item-{group}-{index:05}"))).unwrap();
        }
    }
    let now = Arc::new(AtomicU64::new(0));
    let time = now.clone();
    let driver = Arc::new(
        driver_with_clock(&items, Arc::new(move || Tick(time.load(Ordering::Acquire)))).await,
    );
    let owner = driver.owner.clone();
    let root = driver.root_id.clone();
    let mut browser = StorageBrowser::new(
        driver.clone(),
        driver.clock.clone(),
        BrowserPolicy::proposed_v1(PolicyEpoch(1)),
    )
    .unwrap();
    browser.register_owner(owner.clone()).unwrap();
    browser
        .register_root(RootRegistration {
            window: owner.window,
            root: root.clone(),
            mount_epoch: driver.mount,
            locator: Vec::new(),
            binding: None,
            acquisition: BrowserLeaseAcquisition::NoCredential,
            calibration: BrowserCalibrationMode::BudgetedWhileActivated,
            activated: true,
        })
        .unwrap();
    let mut request = BrowserObserveRequest {
        request_sequence: 1,
        existing: None,
        root,
        directory: BrowserDirectoryRef::Root,
        interest: BrowserInterest::ForegroundDirect,
        activation: BrowserActivationIntent::PreserveActivation,
        query: BrowserQuery {
            sort: BrowserSort::SourceOrder,
            name_filter: None,
        },
        freshness: BrowserFreshnessDemand::Reconcile,
        window_rows: 50,
        pins: BrowserPins {
            focus: None,
            selected: Vec::new(),
            expanded: Vec::new(),
            range: None,
        },
    };
    let BrowserCommandReceipt::Sequenced {
        outcome: BrowserReceiptOutcome::Observed { view },
        ..
    } = browser.command(&owner, Command::Observe(Box::new(request.clone())))
    else {
        panic!("observe");
    };
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            browser.poll().unwrap();
            if browser.stats().running == 0
                && matches!(
                    browser.view(&owner, &view).unwrap().1.coverage.progress,
                    BrowserProgress::CoverageLimited { .. }
                )
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("100k Local capture reaches scan ceiling");
    let state = browser.view(&owner, &view).unwrap().1;
    assert_eq!(
        state.coverage.observed_entries,
        baseline::LOCAL_SCANNED_PER_DIRECTORY as u64
    );
    assert_eq!(state.requalification_at, Tick(600_000));
    let original = state.enumeration;
    now.store(599_999, Ordering::Release);
    browser.poll().unwrap();
    assert_eq!(
        browser.stats().running,
        0,
        "automatic calibration still waits 600 s"
    );
    assert_eq!(browser.view(&owner, &view).unwrap().1.enumeration, original);
    request.request_sequence = 2;
    request.existing = Some(view.clone());
    request.directory = BrowserDirectoryRef::ExistingObservation;
    request.freshness = BrowserFreshnessDemand::ExplicitRetry;
    browser.command(&owner, Command::Observe(Box::new(request)));
    assert_ne!(browser.view(&owner, &view).unwrap().1.enumeration, original);
    browser.poll().unwrap();
    assert_eq!(
        browser.stats().running,
        1,
        "foreground retry starts immediately"
    );
    browser.retire_owner(&owner);
    tokio::time::timeout(Duration::from_secs(5), async {
        while browser.stats().running > 0 {
            browser.poll().unwrap();
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .expect("retry drain");
}
