//! Native actor rejection: real task ownership, fictitious in-process peers.
use super::*;
use crate::workspace_browser::{
    policy::Policy,
    scheduler::{Account, Scheduler},
};

#[derive(Clone, Copy, Debug)]
enum RejectAt {
    Explicit,
    Arithmetic,
    Begin,
}

#[test]
fn hdfs_ready_rejection_keeps_actor_quarantined_until_actual_join() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let host = supervisor::process::HdfsHostRuntime::new().unwrap();
    host.block_on(async {
        for at in [RejectAt::Explicit, RejectAt::Arithmetic, RejectAt::Begin] {
            let (runtime, registry, request) =
                setup(&host, Fixture::new(), usize::MAX, peer::Case::Normal);
            registry.backend.retire_hold.store(true, Ordering::Release);
            let runtime = Arc::new(runtime);
            let driver = native_driver(runtime.clone(), &request);
            let stop = driver.new_stop_handle(request.id);
            let policy = Policy::resolve(&BrowserPolicy::proposed_v1(PolicyEpoch(1))).unwrap();
            let scheduler = Scheduler::new(policy, runtime.now());
            let payment = scheduler
                .reserve(
                    Account::directory(&request.directory, request.binding.as_ref(), request.pass),
                    policy.scheduler.per_pass,
                )
                .unwrap();
            let mut ready = driver
                .prepare(request.clone(), stop.clone())
                .await
                .unwrap_or_else(|e| panic!("prepare: {:?}", e.failure.code));
            let original = registry.last_account.lock().unwrap().take().unwrap();
            let preparation_cost = ready.preparation_cost;
            let calls_at_ready = registry.backend.calls.load(Ordering::SeqCst);
            let mut error = match at {
                RejectAt::Explicit => ready.into_operation().unwrap().reject(
                    crate::workspace_browser::policy::failure(BrowserErrorCode::Revoked),
                ),
                RejectAt::Arithmetic => {
                    ready.started_at = Tick(u64::MAX);
                    ready
                        .into_operation()
                        .err()
                        .expect("overflow refuses Ready")
                }
                RejectAt::Begin => {
                    let mut prepared = ready.into_operation().unwrap();
                    prepared.slice.policy_epoch = PolicyEpoch(2);
                    driver
                        .begin(
                            prepared,
                            NamespaceWork::Enumerate(EnumerationStart::Beginning),
                            stop,
                            runtime::test_authority::TestAuthority::new(runtime.clone()),
                        )
                        .err()
                        .expect("begin refuses changed policy")
                }
            };
            let retained = error.retained.take();
            let reported_live = retained.as_ref().map(|owner| owner.live_resources());
            if let Some(retained) = retained {
                scheduler.retain_until_released(payment, retained, ResourceSettlement::Quarantined);
            } else {
                drop(payment);
            }
            // Do not assert until cleanup completes: the old bug must leave no
            // blocked actor behind when this regression intentionally goes red.
            tokio::time::timeout(Duration::from_secs(2), async {
                while registry.backend.reached.load(Ordering::Acquire) != 5 {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .expect("actor reaches its real retirement gate");
            let original_while_held = original.snapshot().live;
            scheduler.collect_retired();
            let quarantined_while_held = scheduler.retired_count();
            let calls_after_rejection = registry.backend.calls.load(Ordering::SeqCst);
            registry.backend.retire_gate.release();
            tokio::time::timeout(Duration::from_secs(2), async {
                loop {
                    runtime
                        .hdfs_kdc_budget(BrowserInterest::ForegroundDirect)
                        .unwrap();
                    scheduler.collect_retired();
                    if original.snapshot().live.tasks == 0 && scheduler.retired_count() == 0 {
                        break;
                    }
                    tokio::task::yield_now().await;
                }
            })
            .await
            .expect("actual join retires the original task");
            assert_eq!(error.operation, request.id);
            assert_eq!(error.binding, request.binding);
            assert_eq!(
                error.cost, preparation_cost,
                "rejection never charges preparation twice"
            );
            assert_eq!(
                calls_after_rejection, calls_at_ready,
                "rejection dispatches no RPC"
            );
            assert!(original_while_held.tasks > 0);
            assert_eq!(
                original_while_held.nn_channels, 0,
                "closed transport does not pin its channel"
            );
            assert_retired(&original);
            assert!(
                reported_live.is_some_and(|live| live.tasks > 0),
                "{at:?}: rejected Ready must report its actual unfinished actor"
            );
            assert_eq!(
                quarantined_while_held, 1,
                "{at:?}: Scheduler cannot release the actor's payer early"
            );
        }
    })
    .unwrap();
}
