//! Round-two regressions: fictitious identities and in-process peers only.
use super::*;
use crate::hdfs_account::NnChannelClass;

#[test]
fn hdfs_round2_browse_hold_precedes_competing_priority_checks() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let mut fixture = Fixture::new();
        // These user gestures were accepted before the browse hold existed.
        let [mut a, mut b, mut c, mut d] = std::array::from_fn(|_| fixture.operation("alice"));
        let (runtime, _, mut request) = setup(&host, fixture, usize::MAX, peer::Case::Normal);
        let runtime = Arc::new(runtime);
        request.reservation_deadline = Tick(runtime.now().0 + 200);
        let driver = native_driver(runtime.clone(), &request);
        let aggregate = ledger::HdfsAggregate::global();
        let mut unrelated = Vec::new();
        for _ in 0..4 {
            unrelated.push(
                aggregate
                    .reserve_nn_channel(
                        NnChannelClass::Foreground,
                        Instant::now() + Duration::from_secs(2),
                    )
                    .await
                    .unwrap(),
            );
        }
        let mut browse =
            Box::pin(driver.prepare(request.clone(), driver.new_stop_handle(request.id)));
        assert!(poll(browse.as_mut()).is_pending());
        assert!(
            runtime
                .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
                .unwrap()
                .unwrap()
                .waits_for_acquisition()
        );
        let peers = std::array::from_fn::<_, 4, _>(|_| peer::Peer::new("alice"));
        let nn = super::super::super::tests::TestNameNode::default();
        let (browse, c1, c2, c3, c4) = {
            let mut runs = [
                Box::pin(a.run_with(&peers[0], &nn)),
                Box::pin(b.run_with(&peers[1], &nn)),
                Box::pin(c.run_with(&peers[2], &nn)),
                Box::pin(d.run_with(&peers[3], &nn)),
            ];
            for run in &mut runs {
                assert!(poll(run.as_mut()).is_pending());
            }
            drop(unrelated);
            let [r1, r2, r3, r4] = runs;
            tokio::time::timeout(Duration::from_secs(2), async {
                tokio::join!(browse, r1, r2, r3, r4)
            })
            .await
            .expect("bounded requests must all finish")
        };
        let browse_ok = browse.is_ok();
        let checks_ok = [c1.is_ok(), c2.is_ok(), c3.is_ok(), c4.is_ok()];
        drop((browse, c1, c2, c3, c4));
        a.drain().await;
        b.drain().await;
        c.drain().await;
        d.drain().await;
        for _ in 0..5 {
            tokio::task::yield_now().await;
            runtime
                .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
                .unwrap();
        }
        assert!(
            browse_ok,
            "a granted browse hold must not wait for Checks holding NN channels"
        );
        assert!(checks_ok.into_iter().all(|ok| ok));
    })
    .unwrap();
}

#[test]
fn hdfs_round2_check_drain_releases_hold_before_vault_owner_retires() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let mut fixture = Fixture::new();
        fixture.vault.hold.store(true, Ordering::Release);
        let mut operation = fixture.operation("alice");
        let original = operation.account();
        let io = peer::Peer::new("alice");
        let nn = super::super::super::tests::TestNameNode::default();
        let cancel = operation.cancel_handle();
        let mut run = Box::pin(operation.run_with(&io, &nn));
        assert!(poll(run.as_mut()).is_pending());
        cancel.cancel();
        assert_eq!(run.await.err(), Some(HdfsAccessFailure::Canceled));
        drop(cancel);
        let mut drain = Box::pin(operation.drain());
        assert!(poll(drain.as_mut()).is_pending());
        let snapshot = fixture
            .authority
            .hdfs_kdc_budget(
                "alice",
                "revision.alice",
                HdfsAcquisitionKind::ForegroundDirect,
            )
            .unwrap();
        let still_live = original.snapshot().live.tasks > 0;
        fixture.vault.gate.release();
        let report = drain.await;
        drop(operation);
        assert_retired(&original);
        assert!(still_live && report.vault_owner_retired);
        assert_eq!(
            snapshot.refusal, None,
            "drain must release pre-vault synchronization without waiting for the producer"
        );
        assert_eq!(io.calls.load(Ordering::SeqCst), 0);
    })
    .unwrap();
}

#[test]
fn hdfs_round2_full_preparation_slots_wait_and_conversion_notifies() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let mut fixture = Fixture::new();
        let nn = super::super::super::tests::TestNameNode::default();
        let mut warm = fixture.operation("alice");
        drop(warm.run_with(&peer::Peer::new("alice"), &nn).await.unwrap());
        warm.drain().await;
        drop(warm);
        // This Check was accepted before other callers occupied the slots.
        // New requests may still be refused by their entry-time budget query.
        let mut check = fixture.operation("alice");
        let mut holds = (0..12)
            .map(|_| {
                fixture
                    .authority
                    .reserve_hdfs_acquisition(
                        "alice",
                        "revision.alice",
                        HdfsAcquisitionKind::ForegroundDirect,
                        Instant::now() + Duration::from_secs(10),
                    )
                    .unwrap()
            })
            .collect::<Vec<_>>();
        let binding = binding(&fixture).binding;
        let io = peer::Peer::new("alice");
        let reads_before = fixture.vault.reads.load(Ordering::SeqCst);
        let dispatch = dispatch::DispatchState::default();
        let (queued, conversion_notified, result, debit) = {
            let mut run = Box::pin(check.run_with(&io, &nn));
            let immediate = match poll(run.as_mut()) {
                std::task::Poll::Pending => None,
                std::task::Poll::Ready(result) => Some(result),
            };
            let queued = immediate.is_none();
            let mut watch = Box::pin(HdfsKdcBudgetWatch::capture().changed());
            assert!(poll(watch.as_mut()).is_pending());
            let debit = budget::debit(
                &binding,
                HdfsAcquisitionKind::ForegroundDirect,
                Instant::now() + Duration::from_secs(10),
                &dispatch,
                &mut holds[0],
            )
            .unwrap();
            let conversion_notified = poll(watch.as_mut()).is_ready();
            let result = if let Some(result) = immediate {
                result
            } else {
                tokio::time::timeout(Duration::from_secs(1), run)
                    .await
                    .expect("free preparation slot must wake Check")
            };
            (queued, conversion_notified, result, debit)
        };
        let check_ok = result.is_ok();
        drop(result);
        debit.record(None).unwrap();
        drop(holds);
        check.drain().await;
        drop(check);
        assert!(queued, "slot capacity must queue an accepted Check");
        assert!(
            conversion_notified,
            "hold-to-flight transition must notify before settlement"
        );
        assert!(check_ok);
        assert_eq!(fixture.vault.reads.load(Ordering::SeqCst), reads_before + 1);
    })
    .unwrap();
}

#[test]
fn hdfs_round2_child_state_does_not_pin_the_first_slice_owner() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    use crate::workspace_browser::{
        policy::Policy,
        scheduler::{Account, Scheduler},
    };
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let (runtime, registry, root) =
            setup(&host, Fixture::new(), usize::MAX, peer::Case::Normal);
        let runtime = Arc::new(runtime);
        let driver = native_driver(runtime.clone(), &root);
        let mut child = root.clone();
        child.directory.locator = b"/warehouse/child".to_vec();
        child.directory.directory_epoch =
            DirectoryBindingEpoch::after(root.directory.directory_epoch.get()).unwrap();
        let stop = driver.new_stop_handle(child.id);
        let prepared = driver
            .prepare(child.clone(), stop.clone())
            .await
            .unwrap_or_else(|e| panic!("prepare: {:?}", e.failure.code));
        let original = registry.last_account.lock().unwrap().take().unwrap();
        let mut operation = driver
            .begin(
                prepared.into_operation().unwrap(),
                NamespaceWork::Enumerate(EnumerationStart::Beginning),
                stop,
                runtime::test_authority::TestAuthority::new(runtime.clone()),
            )
            .unwrap_or_else(|e| panic!("begin: {:?}", e.failure.code));
        let batch = match operation
            .next(BatchDemand {
                entries: 500,
                retained_bytes: 1024 * 1024,
                backpressure_budget: Duration::from_secs(1),
            })
            .await
        {
            DriverStep::Batch(batch) => batch,
            _ => panic!("expected directory observation"),
        };
        let settlement = operation.finish(FinishReason::End).await.settlement;
        let owner = settlement.remaining.expect("retained batch owner");
        let scheduler = Scheduler::new(
            Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap(),
            runtime.now(),
        );
        let payment = scheduler
            .reserve(
                Account::directory(&child.directory, child.binding.as_ref(), child.pass),
                LiveResources {
                    permits: 1,
                    ..Default::default()
                },
            )
            .unwrap();
        scheduler.retain_until_released(payment, owner, settlement.facts.resources);
        drop(batch);
        scheduler.collect_retired();
        let count_while_root_alive = scheduler.retired_count();
        assert_eq!(
            count_while_root_alive, 0,
            "Root cache must not pin a retired Slice"
        );
        assert_retired(&original);
        drop(driver);
    })
    .unwrap();
}

#[test]
fn hdfs_round2_short_stream_is_refused_before_any_kdc_request() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        let (runtime, registry, mut request) =
            setup(&host, Fixture::new(), usize::MAX, peer::Case::Normal);
        // Slightly above the old minimum, but below two complete existing KDC quotes.
        request.limits.source_bytes = 2 * (64 * 1024 + 1 + 8) + 1;
        let stop = runtime::tests::stop();
        let reservation = runtime
            .reserve(&request, &stop)
            .await
            .unwrap_or_else(|_| panic!("reservation"));
        let result = runtime
            .acquire(
                &request,
                Tick(15_000),
                Duration::from_secs(5),
                &reservation.account,
                &stop,
            )
            .await;
        let reason = result.as_ref().err().map(|e| e.error.browser());
        drop(result);
        for _ in 0..5 {
            tokio::task::yield_now().await;
            runtime
                .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
                .unwrap();
        }
        assert!(reason.is_some_and(|e| e.limiting_axis == Some(BrowserLimitReason::Bytes)));
        assert_eq!(registry.begins.load(Ordering::SeqCst), 0);
        assert_eq!(registry.backend.io.calls.load(Ordering::SeqCst), 0);
    })
    .unwrap();
}
