use super::*;

async fn prepare_next(h: &Harness, id: u64) -> PreparationResult<Prepared<HdfsGrant<MockRuntime>>> {
    h.driver
        .prepare(request(id), h.driver.new_stop_handle(OperationId(id)))
        .await
}

#[tokio::test]
async fn pending_d3_permits_explicit_activation_and_only_refuses_automatic_work() {
    let mut h = harness(vec![]);
    h.driver.binding = Arc::new(BindingBudget::from_browser(
        binding(),
        &BrowserPolicy::pending_d8(PolicyEpoch(1)),
    ));
    drop(prepare_next(&h, 1).await.expect("explicit user activation"));
    let mut automatic = request(2);
    automatic.scheduling_class = BrowserInterest::BackgroundCalibration;
    assert!(
        h.driver
            .prepare(automatic, h.driver.new_stop_handle(OperationId(2)))
            .await
            .is_err()
    );
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn explicit_expansions_do_not_spend_the_automatic_acquisition_budget() {
    let h = harness(vec![]);
    for id in 1..=8 {
        drop(prepare_next(&h, id).await.expect("explicit expansion"));
    }
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 8);
}

#[tokio::test]
async fn expiry_funding_and_backpressure_allow_a_fresh_explicit_slice() {
    for cause in [
        BrowserLimitReason::Authorization,
        BrowserLimitReason::ResourceCapacity,
        BrowserLimitReason::Backpressure,
    ] {
        let h = harness(vec![opened(), Event::Error(NnFailure::Funding)]);
        h.runtime
            .fixture
            .logins
            .lock()
            .unwrap()
            .push_back(Login::Ready {
                life: 1000,
                delay: 0,
            });
        let mut op = start(&h, request(1)).await;
        let demand = if cause == BrowserLimitReason::Backpressure {
            BatchDemand {
                backpressure_budget: std::time::Duration::from_millis(0),
                ..demand()
            }
        } else {
            demand()
        };
        if cause == BrowserLimitReason::Authorization {
            h.runtime.clock.advance(1000);
        }
        assert!(matches!(op.next(demand).await, DriverStep::Failed(_)));
        op.finish(FinishReason::Partial {
            reason: cause,
            restart_required: true,
        })
        .await;
        drop(
            prepare_next(&h, 2)
                .await
                .expect("fresh explicit authorization after transient failure"),
        );
    }
}

#[tokio::test]
async fn wall_deadline_without_observed_remaining_does_not_limit_the_directory() {
    let h = harness(vec![]);
    let mut op = start(&h, request(1)).await;
    h.runtime.clock.advance(15_000);
    assert!(matches!(op.next(demand()).await, DriverStep::Failed(_)));
    op.finish(FinishReason::Partial {
        reason: BrowserLimitReason::Deadline,
        restart_required: true,
    })
    .await;
    drop(
        prepare_next(&h, 2)
            .await
            .expect("no evidence that the directory exceeds a Slice"),
    );
}

#[tokio::test]
async fn generation_expiring_first_stays_recoverable_even_after_both_deadlines() {
    let h = harness(vec![opened(), batch(&["a"], 1)]);
    h.runtime
        .fixture
        .logins
        .lock()
        .unwrap()
        .push_back(Login::Ready {
            life: 1000,
            delay: 0,
        });
    let mut op = start(&h, request(1)).await;
    assert!(matches!(op.next(demand()).await, DriverStep::Batch(_)));
    h.runtime.clock.advance(16_000);
    let DriverStep::Failed(error) = op.next(demand()).await else {
        panic!("expired");
    };
    assert_eq!(error.code, BrowserErrorCode::Expired);
    op.finish(FinishReason::Failed(error)).await;
    drop(prepare_next(&h, 2).await.unwrap());
}

#[tokio::test]
async fn any_admitted_complete_traversal_clears_a_reachability_limit() {
    let h = harness(vec![opened(), batch(&["a"], 1), opened(), batch(&["b"], 0)]);
    let mut narrow = request(1);
    narrow.limits.batches = 1;
    let mut limited_op = start(&h, narrow).await;
    let mut ordinary_op = start(&h, request(2)).await;
    assert!(matches!(
        limited_op.next(demand()).await,
        DriverStep::Batch(_)
    ));
    let DriverStep::Failed(error) = limited_op.next(demand()).await else {
        panic!("limit");
    };
    limited_op.finish(FinishReason::Failed(error)).await;
    assert_eq!(collect(&mut ordinary_op).await, ["b"]);
    ordinary_op.finish(FinishReason::End).await;
    drop(
        prepare_next(&h, 3)
            .await
            .expect("ordinary completion restores scheduling"),
    );
}

#[tokio::test]
async fn permission_pause_allows_foreground_retry_and_success_clears_it() {
    let h = harness(vec![
        opened(),
        Event::Error(NnFailure::AccessDenied),
        opened(),
        batch(&["a"], 0),
    ]);
    let mut op = start(&h, request(1)).await;
    let DriverStep::Failed(error) = op.next(demand()).await else {
        panic!("permission refusal");
    };
    op.finish(FinishReason::Failed(error)).await;
    let mut automatic = request(2);
    automatic.scheduling_class = BrowserInterest::BackgroundCalibration;
    assert!(
        h.driver
            .prepare(automatic.clone(), h.driver.new_stop_handle(automatic.id))
            .await
            .is_err()
    );
    let mut explicit = start(&h, request(3)).await;
    assert_eq!(collect(&mut explicit).await, ["a"]);
    explicit.finish(FinishReason::End).await;
    automatic.id = OperationId(4);
    drop(
        h.driver
            .prepare(automatic, h.driver.new_stop_handle(OperationId(4)))
            .await
            .expect("permission recovered"),
    );
}

#[tokio::test]
async fn automatic_permission_recheck_is_interval_and_acquisition_budgeted() {
    let h = harness(vec![
        opened(),
        Event::Error(NnFailure::AccessDenied),
        opened(),
        batch(&["a"], 0),
    ]);
    let mut op = start(&h, request(1)).await;
    let DriverStep::Failed(error) = op.next(demand()).await else {
        panic!("permission refusal");
    };
    op.finish(FinishReason::Failed(error)).await;
    let mut retry = request(2);
    retry.purpose = OperationPurpose::Reconcile;
    retry.scheduling_class = BrowserInterest::BackgroundCalibration;
    assert!(
        h.driver
            .prepare(retry.clone(), h.driver.new_stop_handle(retry.id))
            .await
            .is_err()
    );
    h.runtime.clock.advance(60_000);
    let mut op = start(&h, retry).await;
    assert_eq!(collect(&mut op).await, ["a"]);
    op.finish(FinishReason::End).await;
}

#[tokio::test]
async fn paused_binding_is_refused_before_waiting_for_a_channel() {
    let h = harness(vec![]);
    h.runtime
        .fixture
        .logins
        .lock()
        .unwrap()
        .push_back(Login::Fail(AcquisitionError::Preauthentication));
    assert!(prepare_next(&h, 1).await.is_err());
    h.runtime.pool.state.lock().unwrap().channels = 4;
    let stop = h.driver.new_stop_handle(OperationId(2));
    let future = h.driver.prepare(request(2), stop.clone());
    tokio::pin!(future);
    let first = std::future::poll_fn(|cx| std::task::Poll::Ready(future.as_mut().poll(cx))).await;
    let was_ready = first.is_ready();
    if first.is_pending() {
        stop.request_stop(StopReason::Cancelled);
        let _ = future.await;
    }
    assert!(
        was_ready,
        "paused Binding must not enter the reservation queue"
    );
}

#[tokio::test]
async fn directory_file_id_change_is_unknown_observation_without_listing() {
    let h = harness(vec![Event::Open(Ok(NonZeroU64::new(2)))]);
    let mut op = start(&h, request(1)).await;
    let DriverStep::Batch(batch) = op.next(demand()).await else {
        panic!("identity observation");
    };
    assert!(matches!(
        batch.directory,
        DirectoryObservation::IdentityChanged { .. }
    ));
    assert_eq!(batch.basis, CompletenessBasis::Unknown);
    assert!(batch.entries.is_empty());
    drop(batch);
    op.finish(FinishReason::Failed(failure(
        BrowserErrorCode::ContinuationInvalid,
    )))
    .await;
    assert_eq!(h.runtime.fixture.calls.lock().unwrap().len(), 1);
}

#[test]
fn protobuf_limit_is_distinct_from_temporary_funding_pressure() {
    assert_eq!(
        nn_failure(NnFailure::Funding).limiting_axis,
        Some(BrowserLimitReason::ResourceCapacity)
    );
    assert_eq!(
        nn_failure(NnFailure::Limit(NnLimit::Protobuf)).limiting_axis,
        Some(BrowserLimitReason::ProtocolInput)
    );
    assert_eq!(
        nn_failure(NnFailure::InvalidScope).code,
        BrowserErrorCode::UnsupportedPath
    );
    assert_eq!(
        nn_failure(NnFailure::InvalidBinding).code,
        BrowserErrorCode::UnsupportedPath
    );
}

fn leaf_limit_axes() -> [(NnLimit, BrowserLimitReason); 15] {
    use BrowserLimitReason as B;
    use NnLimit as N;
    [
        (N::InspectedEntries, B::Entries),
        (N::VisibleEntries, B::Entries),
        (N::Batches, B::Requests),
        (N::StatusesPerBatch, B::ProtocolInput),
        (N::Frame, B::ProtocolInput),
        (N::Protobuf, B::ProtocolInput),
        (N::PrivateRecords, B::ProtocolInput),
        (N::ConnectionCalls, B::Requests),
        (N::ConnectionStreamBytes, B::Bytes),
        (N::ConnectionLogicalBytes, B::Bytes),
        (N::ConnectionResources, B::ResourceCapacity),
        (N::RetainedBytes, B::ResourceCapacity),
        (N::ChildNameBytes, B::ProtocolInput),
        (N::PathDepth, B::ProtocolInput),
        (N::PathBytes, B::ProtocolInput),
    ]
}

/// D-H4/B-HD8: fixed leaf reasons map to the frozen Browser vocabulary without
/// using peer text or inferring a different cause from unrelated counters.
#[test]
fn every_leaf_limit_has_an_exact_browser_axis() {
    for (reason, axis) in leaf_limit_axes() {
        assert_eq!(nn_failure(NnFailure::Limit(reason)), limited(axis));
    }
    assert_eq!(
        nn_failure(NnFailure::InvalidChildName),
        failure(BrowserErrorCode::Protocol)
    );
}

#[tokio::test]
async fn typed_leaf_limits_retain_their_reason_and_only_traversal_limits_pause_coverage() {
    for (reason, axis) in leaf_limit_axes() {
        let h = harness(vec![opened(), Event::Error(NnFailure::Limit(reason))]);
        let mut op = start(&h, request(1)).await;
        let DriverStep::Failed(error) = op.next(demand()).await else {
            panic!("the leaf limit must refuse the batch");
        };
        assert_eq!(error, limited(axis));
        let result = op.finish(FinishReason::Failed(error)).await;
        assert_eq!(result.settlement.facts.live, LiveResources::default());
        assert_eq!(
            prepare_next(&h, 2).await.is_err(),
            matches!(
                axis,
                BrowserLimitReason::Entries
                    | BrowserLimitReason::Requests
                    | BrowserLimitReason::Bytes
            )
        );
    }
}

#[tokio::test]
async fn invalid_leaf_child_is_protocol_failure_without_directory_replacement() {
    let h = harness(vec![opened(), Event::Error(NnFailure::InvalidChildName)]);
    let mut op = start(&h, request(1)).await;
    let DriverStep::Failed(error) = op.next(demand()).await else {
        panic!("an invalid child must not become a directory observation or row");
    };
    assert_eq!(error, failure(BrowserErrorCode::Protocol));
    op.finish(FinishReason::Failed(error)).await;
    drop(prepare_next(&h, 2).await.unwrap());
}

#[tokio::test]
async fn projection_capacity_failure_does_not_claim_directory_reachability() {
    for allocation_refused in [false, true] {
        let h = harness(vec![opened(), batch(&["a"], 0)]);
        let mut op = start(&h, request(1)).await;
        h.runtime.fixture.accounts.lock().unwrap()[0]
            .0
            .lock()
            .unwrap()
            .refuse_projection = allocation_refused;
        let demand = BatchDemand {
            retained_bytes: if allocation_refused { 1 << 20 } else { 0 },
            ..demand()
        };
        let DriverStep::Failed(error) = op.next(demand).await else {
            panic!("projection refused");
        };
        assert_eq!(
            error.limiting_axis,
            Some(BrowserLimitReason::ResourceCapacity)
        );
        op.finish(FinishReason::Failed(error)).await;
        drop(prepare_next(&h, 2).await.expect("capacity can recover"));
    }
}

#[tokio::test]
async fn wall_limit_requires_actual_remaining_and_allows_requalification() {
    for remaining in [0, 1] {
        let h = harness(vec![opened(), batch(&["a"], remaining)]);
        let mut op = start(&h, request(1)).await;
        assert!(matches!(op.next(demand()).await, DriverStep::Batch(_)));
        h.runtime.clock.advance(15_000);
        assert!(matches!(
            op.next(demand()).await,
            DriverStep::Failed(BrowserFailure {
                code: BrowserErrorCode::OperationExpired,
                ..
            })
        ));
        op.finish(FinishReason::Partial {
            reason: BrowserLimitReason::Deadline,
            restart_required: true,
        })
        .await;
        assert_eq!(prepare_next(&h, 2).await.is_err(), remaining > 0);
    }
}

#[tokio::test]
async fn known_traversal_limits_are_distinct_from_protobuf_limits() {
    for limit in [
        policy::TraversalLimit::Entries,
        policy::TraversalLimit::Batches,
        policy::TraversalLimit::SourceBytes,
    ] {
        let h = harness(vec![opened(), Event::TraversalError(limit)]);
        let mut op = start(&h, request(1)).await;
        let DriverStep::Failed(error) = op.next(demand()).await else {
            panic!("known traversal bound");
        };
        assert_eq!(error, NnError::Traversal(limit).browser());
        op.finish(FinishReason::Failed(error)).await;
        assert!(prepare_next(&h, 2).await.is_err());
    }
    let h = harness(vec![
        opened(),
        Event::Error(NnFailure::Limit(NnLimit::Protobuf)),
    ]);
    let mut op = start(&h, request(1)).await;
    let DriverStep::Failed(error) = op.next(demand()).await else {
        panic!("protobuf bound");
    };
    assert_eq!(error.limiting_axis, Some(BrowserLimitReason::ProtocolInput));
    op.finish(FinishReason::Failed(error)).await;
    drop(prepare_next(&h, 2).await.unwrap());
}

#[tokio::test]
async fn invalid_nn_scope_does_not_pause_other_directories_of_the_binding() {
    for error in [NnFailure::InvalidScope, NnFailure::InvalidBinding] {
        let h = harness(vec![Event::Open(Err(error))]);
        let mut op = start(&h, request(1)).await;
        assert!(matches!(
            op.next(demand()).await,
            DriverStep::Failed(BrowserFailure {
                code: BrowserErrorCode::UnsupportedPath,
                ..
            })
        ));
        op.finish(FinishReason::Failed(nn_failure(error))).await;
        let mut other_directory = directory();
        other_directory.locator = b"/other".to_vec();
        other_directory.directory_epoch = DirectoryBindingEpoch::after(1).unwrap();
        let other = HdfsDriver::new(
            Arc::clone(&h.runtime),
            Arc::clone(&h.driver.binding),
            other_directory.clone(),
            CapabilityEpoch(1),
            PolicyEpoch(1),
        );
        let req = PreparationRequest {
            native_retry_origin: PreparationRetryOrigin::None,
            directory: other_directory,
            ..request(2)
        };
        drop(
            other
                .prepare(req, other.new_stop_handle(OperationId(2)))
                .await
                .unwrap(),
        );
    }
}

#[tokio::test]
async fn protobuf_limit_keeps_its_cause_at_an_exhausted_original_counter() {
    for axis in [BrowserLimitReason::Requests, BrowserLimitReason::Bytes] {
        let h = harness(vec![
            opened(),
            Event::Error(NnFailure::Limit(NnLimit::Protobuf)),
        ]);
        let mut req = request(1);
        if axis == BrowserLimitReason::Requests {
            req.limits.logical_requests = 2;
        }
        if axis == BrowserLimitReason::Bytes {
            req.limits.source_bytes = 300;
        }
        let mut op = start(&h, req).await;
        let DriverStep::Failed(error) = op.next(demand()).await else {
            panic!("known exhausted counter");
        };
        assert_eq!(error.limiting_axis, Some(BrowserLimitReason::ProtocolInput));
        op.finish(FinishReason::Failed(error)).await;
        drop(prepare_next(&h, 2).await.unwrap());
    }
}

#[test]
fn automatic_rate_has_no_double_burst_at_a_window_boundary_and_preflight_is_free() {
    let budget = BindingBudget::for_fixture(
        binding(),
        3,
        Duration::from_secs(60),
        Duration::from_secs(1),
    );
    let class = BrowserInterest::BackgroundCalibration;
    for _ in 0..10 {
        budget.preflight(Tick(59_000), class).unwrap();
    }
    budget.admit(Tick(59_000), class).unwrap();
    for now in [59_999, 60_000, 60_001, 78_999] {
        assert!(budget.admit(Tick(now), class).is_err());
    }
    let mut starts = vec![59_000];
    for now in 59_001..=181_000 {
        if budget.admit(Tick(now), class).is_ok() {
            starts.push(now);
        }
    }
    for start in &starts {
        assert!(
            starts
                .iter()
                .filter(|time| **time >= *start && **time < start + 60_000)
                .count()
                <= 3
        );
    }
    // Explicit gestures remain outside that automatic debit.
    for _ in 0..8 {
        budget
            .admit(Tick(181_000), BrowserInterest::ForegroundDirect)
            .unwrap();
    }
}

#[test]
fn network_backoff_grows_exponentially_is_jittered_capped_and_applies_to_foreground() {
    let budget = BindingBudget::for_fixture(
        binding(),
        3,
        Duration::from_secs(60),
        Duration::from_millis(3200),
    );
    let unavailable = failure(BrowserErrorCode::EndpointUnavailable);
    let mut now = 0;
    for cap in [100, 200, 400, 800, 1600, 3200, 3200] {
        budget.failed_with_sample(&unavailable, Tick(now), 0);
        assert!(
            budget
                .preflight(Tick(now + cap / 2 - 1), BrowserInterest::ForegroundDirect)
                .is_err()
        );
        budget
            .preflight(Tick(now + cap / 2), BrowserInterest::ForegroundDirect)
            .unwrap();
        now += cap;
    }
    let other = BindingBudget::for_fixture(
        binding(),
        3,
        Duration::from_secs(60),
        Duration::from_millis(3200),
    );
    other.failed_with_sample(&unavailable, Tick(0), 50); // upper end of initial jitter
    assert!(
        other
            .preflight(Tick(99), BrowserInterest::ForegroundDirect)
            .is_err()
    );
    other
        .preflight(Tick(100), BrowserInterest::ForegroundDirect)
        .unwrap();
}

#[tokio::test]
async fn pending_d3_keeps_authentication_pause_and_network_backoff_for_explicit_work() {
    for error in [
        AcquisitionError::Preauthentication,
        AcquisitionError::Timeout,
    ] {
        let mut h = harness(vec![]);
        h.driver.binding = Arc::new(BindingBudget::from_browser(
            binding(),
            &BrowserPolicy::pending_d8(PolicyEpoch(1)),
        ));
        h.runtime
            .fixture
            .logins
            .lock()
            .unwrap()
            .push_back(Login::Fail(error));
        assert_eq!(
            prepare_next(&h, 1).await.err().unwrap().failure.code,
            error.browser().code
        );
        assert_eq!(
            prepare_next(&h, 2).await.err().unwrap().failure.code,
            error.browser().code
        );
        assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
    }
}

#[tokio::test]
async fn old_successful_finish_does_not_erase_another_operations_new_network_backoff() {
    let h = harness(vec![opened(), batch(&["a"], 0)]);
    let mut earlier = start(&h, request(1)).await;
    collect(&mut earlier).await;
    h.runtime
        .fixture
        .logins
        .lock()
        .unwrap()
        .push_back(Login::Fail(AcquisitionError::Timeout));
    assert_eq!(
        prepare_next(&h, 2).await.err().unwrap().failure.code,
        BrowserErrorCode::EndpointUnavailable
    );
    earlier.finish(FinishReason::End).await;
    assert_eq!(
        prepare_next(&h, 3).await.err().unwrap().failure.code,
        BrowserErrorCode::EndpointUnavailable
    );
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn old_generations_later_nn_success_cannot_clear_a_new_kdc_outage() {
    let h = harness(vec![opened(), batch(&["a"], 1), batch(&["b"], 0)]);
    let mut earlier = start(&h, request(1)).await;
    assert!(matches!(earlier.next(demand()).await, DriverStep::Batch(_)));
    h.runtime
        .fixture
        .logins
        .lock()
        .unwrap()
        .push_back(Login::Fail(AcquisitionError::Timeout));
    assert_eq!(
        prepare_next(&h, 2).await.err().unwrap().failure.code,
        BrowserErrorCode::EndpointUnavailable
    );
    assert_eq!(collect(&mut earlier).await, ["b"]);
    earlier.finish(FinishReason::End).await;
    assert_eq!(
        prepare_next(&h, 3).await.err().unwrap().failure.code,
        BrowserErrorCode::EndpointUnavailable
    );
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn old_successful_finish_does_not_erase_a_new_scope_permission_pause() {
    let h = harness(vec![
        opened(),
        batch(&["a"], 0),
        opened(),
        Event::Error(NnFailure::AccessDenied),
    ]);
    let mut earlier = start(&h, request(1)).await;
    collect(&mut earlier).await;
    let mut later = start(&h, request(2)).await;
    let DriverStep::Failed(error) = later.next(demand()).await else {
        panic!("permission refusal");
    };
    later.finish(FinishReason::Failed(error)).await;
    earlier.finish(FinishReason::End).await;
    let automatic = PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        purpose: OperationPurpose::Reconcile,
        scheduling_class: BrowserInterest::BackgroundCalibration,
        ..request(3)
    };
    assert_eq!(
        h.driver
            .prepare(automatic, h.driver.new_stop_handle(OperationId(3)))
            .await
            .err()
            .unwrap()
            .failure
            .code,
        BrowserErrorCode::PermissionDenied
    );
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn success_observed_after_a_network_failure_resets_its_exponential_backoff() {
    let h = harness(vec![opened(), batch(&["a"], 0)]);
    h.runtime
        .fixture
        .logins
        .lock()
        .unwrap()
        .push_back(Login::Fail(AcquisitionError::Timeout));
    assert!(prepare_next(&h, 1).await.is_err());
    h.runtime.clock.advance(1000);
    let mut op = start(&h, request(2)).await;
    collect(&mut op).await;
    op.finish(FinishReason::End).await;
    h.driver.binding.failed_with_sample(
        &failure(BrowserErrorCode::EndpointUnavailable),
        Tick(1000),
        0,
    );
    h.driver
        .binding
        .preflight(Tick(1016), BrowserInterest::ForegroundDirect)
        .unwrap();
}

#[tokio::test]
async fn missing_expected_directory_file_id_refuses_listing() {
    let h = harness(vec![
        Event::Open(Ok(None)),
        batch(&["must-not-be-listed"], 0),
    ]);
    let expected = directory().expected_identity.expect("bound fileId");
    let mut op = start(&h, request(1)).await;
    let DriverStep::Batch(batch) = op.next(demand()).await else {
        panic!("directory identity observation");
    };
    assert_eq!(
        batch.directory,
        DirectoryObservation::IdentityUnverifiable { expected }
    );
    assert!(batch.entries.is_empty());
    assert_eq!(batch.basis, CompletenessBasis::Unknown);
    drop(batch);
    assert!(matches!(op.next(demand()).await, DriverStep::Failed(error)
        if error.code == BrowserErrorCode::ContinuationInvalid));
    let result = op
        .finish(FinishReason::Failed(failure(
            BrowserErrorCode::ContinuationInvalid,
        )))
        .await;
    assert!(
        result
            .settlement
            .facts
            .enumeration
            .unwrap()
            .completed_basis()
            .is_none()
    );
    let calls: Vec<_> = h
        .runtime
        .fixture
        .calls
        .lock()
        .unwrap()
        .iter()
        .map(|(rpc, _)| rpc.clone())
        .collect();
    assert_eq!(calls, vec![Rpc::GetFileInfo]);
}

#[test]
fn native_file_locator_is_offline_and_keeps_directory_navigation_separate() {
    let h = harness(vec![]);
    let file = listing::project(&entry(
        "part-λ.parquet",
        EntryKind::RegularFileHint,
        Some(2),
    ))
    .unwrap();
    let locator = h.driver.entry_locator(&directory(), &file).unwrap();
    assert_eq!(locator.bytes(), "/warehouse/part-λ.parquet".as_bytes());
    assert!(h.driver.child_locator(&directory(), &file).is_err());
    let child = listing::project(&entry("child", EntryKind::Directory, Some(3))).unwrap();
    assert_eq!(
        h.driver
            .entry_locator(&directory(), &child)
            .unwrap()
            .bytes(),
        h.driver
            .child_locator(&directory(), &child)
            .unwrap()
            .bytes()
    );
    let mut root = directory();
    root.locator = b"/".to_vec();
    let root_driver = HdfsDriver::new(
        Arc::clone(&h.runtime),
        Arc::clone(&h.driver.binding),
        root.clone(),
        CapabilityEpoch(1),
        PolicyEpoch(1),
    );
    assert_eq!(
        root_driver.entry_locator(&root, &file).unwrap().bytes(),
        "/part-λ.parquet".as_bytes()
    );
    assert!(h.runtime.fixture.calls.lock().unwrap().is_empty());
}

#[test]
fn native_file_locator_refuses_unsafe_names_kinds_and_foreign_parent_before_io() {
    let h = harness(vec![]);
    let file =
        listing::project(&entry("part.parquet", EntryKind::RegularFileHint, Some(2))).unwrap();
    for name in [
        b".".as_slice(),
        b"..",
        b".snapshot",
        b".reserved",
        b"a/b",
        b"a\0b",
        b"a\nb",
        b"\xff",
    ] {
        let mut invalid = file.clone();
        invalid.key.name = RawName::new(name.to_vec(), 255).unwrap();
        assert_eq!(
            h.driver
                .entry_locator(&directory(), &invalid)
                .err()
                .unwrap()
                .code,
            BrowserErrorCode::UnsupportedPath
        );
    }
    for kind in [
        BrowserEntryKind::Symlink,
        BrowserEntryKind::Unsupported,
        BrowserEntryKind::Prefix,
    ] {
        let mut invalid = file.clone();
        invalid.kind = kind;
        assert!(h.driver.entry_locator(&directory(), &invalid).is_err());
    }
    let mut foreign = directory();
    foreign.mount_epoch = MountAuthorityEpoch(2);
    assert!(h.driver.entry_locator(&foreign, &file).is_err());
    foreign = directory();
    foreign.locator = b"/outside".to_vec();
    assert!(h.driver.entry_locator(&foreign, &file).is_err());
    let mut object = file.clone();
    object.key.facet = BrowserFacet::Object;
    assert!(h.driver.entry_locator(&directory(), &object).is_err());
    assert!(h.runtime.fixture.calls.lock().unwrap().is_empty());
}
