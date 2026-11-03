use super::*;

fn numbered_batch(start: usize, count: usize, remaining: usize) -> Event {
    Event::Batch {
        entries: (start..start + count)
            .map(|i| {
                entry(
                    &format!("item{i:04}"),
                    EntryKind::RegularFileHint,
                    Some(i as u64 + 1),
                )
            })
            .collect(),
        remaining: remaining as u32,
        delay: 0,
        bytes: 100,
    }
}

/// Script the leaf's actual visible-count refusal, rather than assigning an
/// impossible 10,000 inspected entries before the first response.
fn directory_events(total: usize, batch_size: usize) -> Vec<Event> {
    let mut events = vec![opened()];
    let mut visible = 0;
    while visible < total {
        let count = batch_size.min(total - visible);
        if visible + count > HDFS_DISCOVERY_CEILINGS.visible_per_directory {
            events.push(Event::LimitAfterInspection(
                count as u64,
                NnLimit::VisibleEntries,
            ));
            break;
        }
        events.push(numbered_batch(visible, count, total - visible - count));
        visible += count;
    }
    events
}

#[tokio::test]
async fn six_thousand_entries_stop_at_the_last_batch_that_fits_without_restarting_the_prefix() {
    // 1000 is Hadoop's default dfs.ls.limit; the others do not divide 5000.
    for batch_size in [1000, 4096, 2000, 3000] {
        let fitting = 5000 / batch_size;
        let delivered_cap = fitting * batch_size;
        let h = harness(directory_events(6000, batch_size));
        let mut op = start(&h, request(1)).await;
        let mut delivered = 0;
        let error = loop {
            match op.next(demand()).await {
                DriverStep::Batch(page) => delivered += page.entries.len(),
                DriverStep::Failed(error) => break error,
                _ => panic!("the directory cannot be completed within the visible ceiling"),
            }
        };
        assert_eq!(error.limiting_axis, Some(BrowserLimitReason::Entries));
        assert_eq!(delivered, delivered_cap, "batch size {batch_size}");
        assert_eq!(
            h.runtime.fixture.calls.lock().unwrap().len(),
            1 + fitting,
            "no doomed continuation RPC for batch size {batch_size}"
        );
        let settled = op.finish(FinishReason::Failed(error)).await;
        assert_eq!(settled.settlement.facts.cost.entries, delivered_cap as u64);
        assert_eq!(
            settled.settlement.facts.resources,
            ResourceSettlement::Released
        );
        let refused = h
            .driver
            .prepare(request(2), h.driver.new_stop_handle(OperationId(2)))
            .await
            .err()
            .unwrap();
        assert_eq!(
            refused.failure.limiting_axis,
            Some(BrowserLimitReason::Entries)
        );
        assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 1);
        assert_eq!(h.runtime.fixture.calls.lock().unwrap().len(), 1 + fitting);
    }
}

#[tokio::test]
async fn exactly_five_thousand_entries_remain_completable_for_each_batch_size() {
    for batch_size in [1000, 4096, 2000, 3000] {
        let h = harness(directory_events(5000, batch_size));
        let mut op = start(&h, request(1)).await;
        assert_eq!(collect(&mut op).await.len(), 5000);
        assert_eq!(
            h.runtime.fixture.calls.lock().unwrap().len(),
            1 + 5000_usize.div_ceil(batch_size)
        );
        op.finish(FinishReason::End).await;
    }
}

#[tokio::test]
async fn growth_between_batches_maps_leaf_limit_using_the_visible_ceiling() {
    // The first remaining count fits 5000; growth makes the next leaf batch
    // exceed it. Every inspected status is charged by the mock transport.
    let h = harness(vec![
        opened(),
        numbered_batch(0, 4096, 904),
        Event::LimitAfterInspection(1904, NnLimit::VisibleEntries),
    ]);
    let mut op = start(&h, request(1)).await;
    let error = loop {
        match op.next(demand()).await {
            DriverStep::Batch(_) => {}
            DriverStep::Failed(error) => break error,
            _ => panic!("growth exceeds the visible ceiling"),
        }
    };
    assert_eq!(error.limiting_axis, Some(BrowserLimitReason::Entries));
    let settled = op.finish(FinishReason::Failed(error)).await;
    assert_eq!(settled.settlement.facts.cost.entries, 6000);
    assert_eq!(h.runtime.fixture.calls.lock().unwrap().len(), 3);
    assert!(
        h.driver
            .prepare(request(2), h.driver.new_stop_handle(OperationId(2)))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_protobuf_limit_at_exactly_the_visible_ceiling_is_not_entry_overflow() {
    let h = harness(vec![
        opened(),
        numbered_batch(0, 4096, 904),
        Event::LimitAfterInspection(904, NnLimit::Protobuf),
    ]);
    let mut op = start(&h, request(1)).await;
    let error = loop {
        match op.next(demand()).await {
            DriverStep::Batch(_) => {}
            DriverStep::Failed(error) => break error,
            _ => panic!("the scripted protobuf failure must retain its cause"),
        }
    };
    assert_eq!(error.limiting_axis, Some(BrowserLimitReason::ProtocolInput));
    op.finish(FinishReason::Failed(error)).await;
    drop(
        h.driver
            .prepare(request(2), h.driver.new_stop_handle(OperationId(2)))
            .await
            .unwrap(),
    );
}

#[test]
fn missing_jitter_entropy_uses_finite_maximum_backoff_without_permanent_pause() {
    let budget = BindingBudget::for_fixture(
        binding(),
        3,
        Duration::from_secs(60),
        Duration::from_secs(1),
    );
    budget.failed_with_entropy(
        &failure(BrowserErrorCode::EndpointUnavailable),
        Tick(0),
        None,
    );
    assert_eq!(
        budget
            .preflight(Tick(999), BrowserInterest::ForegroundDirect)
            .unwrap_err()
            .code,
        BrowserErrorCode::EndpointUnavailable
    );
    budget
        .preflight(Tick(1000), BrowserInterest::ForegroundDirect)
        .unwrap();
    budget
        .preflight(Tick(1000), BrowserInterest::BackgroundCalibration)
        .unwrap();
    assert_eq!(budget.recovery_epoch().unwrap(), Some(1));
}

#[tokio::test]
async fn automatic_requalification_can_recheck_permission_when_both_states_are_present() {
    let h = harness(vec![
        opened(),
        batch(&["a"], 1),
        opened(),
        Event::Error(NnFailure::AccessDenied),
        opened(),
        batch(&["recovered"], 0),
    ]);
    let mut req = request(1);
    req.limits.entries = 1;
    let mut limited_op = start(&h, req).await;
    let mut denied_op = start(&h, request(2)).await;
    assert!(matches!(
        limited_op.next(demand()).await,
        DriverStep::Batch(_)
    ));
    let DriverStep::Failed(limit) = limited_op.next(demand()).await else {
        panic!("limit");
    };
    limited_op.finish(FinishReason::Failed(limit)).await;
    let DriverStep::Failed(denied) = denied_op.next(demand()).await else {
        panic!("permission refusal");
    };
    denied_op.finish(FinishReason::Failed(denied)).await;
    let requalify = PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        purpose: OperationPurpose::RequalifyLimitedScope,
        scheduling_class: BrowserInterest::BackgroundCalibration,
        ..request(3)
    };
    assert!(
        h.driver
            .prepare(requalify.clone(), h.driver.new_stop_handle(OperationId(3)))
            .await
            .is_err()
    );
    assert_eq!(h.runtime.fixture.acquisitions.load(Ordering::SeqCst), 2);
    h.runtime.clock.advance(60_000);
    let mut recovered = start(&h, requalify).await;
    assert_eq!(collect(&mut recovered).await, ["recovered"]);
    recovered.finish(FinishReason::End).await;
    h.runtime.clock.advance(20_000);
    let ordinary = PreparationRequest {
        native_retry_origin: PreparationRetryOrigin::None,
        purpose: OperationPurpose::Reconcile,
        scheduling_class: BrowserInterest::BackgroundCalibration,
        ..request(4)
    };
    drop(
        h.driver
            .prepare(ordinary, h.driver.new_stop_handle(OperationId(4)))
            .await
            .unwrap(),
    );
}
