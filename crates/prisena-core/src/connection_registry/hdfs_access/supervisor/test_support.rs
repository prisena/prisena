//! T-N3 exercises the real process task and its sole JoinHandle. Native network
//! legs are replaced only by in-process peers over fictitious keys.
use super::super::tests::{Backend, Fixture, Gate, TestNameNode, assert_retired, peer, poll};
use super::*;
use process::{DriverJoinOutcome, DriverTaskQualification, HdfsProcessDriver};
use std::sync::atomic::{AtomicUsize, Ordering};

pub(in crate::connection_registry::hdfs_access) async fn exercise(
    host_runtime: &process::HdfsHostRuntime,
) {
    let qualification = DriverTaskQualification::selected(host_runtime).unwrap();
    let measured = process::selected_driver_future_requested_layout();
    assert!(measured.0 > 0 && measured.1.is_power_of_two());
    let (submitter, driver) =
        HdfsProcessDriver::start(&tokio::runtime::Handle::current(), &qualification).unwrap();
    assert!(HdfsProcessDriver::start(&tokio::runtime::Handle::current(), &qualification).is_err());
    let runtime = Arc::new(crate::ProcessWorkbenchRuntime::default());
    let owner = Arc::new(runtime.create_workbench("hdfs.tests").unwrap());
    let mut fixture = Fixture::new();
    fixture.vault.locked.store(true, Ordering::Release);
    // Isolate the mailbox's own fixed32 check from the equal aggregate queue
    // cap. This one test-only extra owner carries no queue claim and never runs.
    let mut overflow = fixture.operation("alice");
    drop(overflow.queue_payment.take());
    let overflow_account = overflow.account();
    let mut requests = Vec::new();
    let mut accounts = Vec::new();
    for _ in 0..SLOTS {
        let operation = fixture.operation("alice");
        accounts.push(operation.account());
        let mut request = Box::pin(submitter.check(Arc::clone(&owner), operation));
        assert!(poll(request.as_mut()).is_pending());
        requests.push(request);
    }
    assert!(matches!(
        fixture
            .authority
            .begin_hdfs_check("alice", "revision.alice"),
        Err(HdfsAccessFailure::Funding)
    ));
    let refusal = submitter
        .check(Arc::clone(&owner), overflow)
        .await
        .err()
        .unwrap();
    assert_eq!(refusal, HdfsAccessFailure::Funding);
    assert_retired(&overflow_account);
    for request in requests {
        assert!(matches!(
            request.await,
            Err(HdfsAccessFailure::Credential(
                crate::connection_registry::ConnectionAvailability::Locked
            ))
        ));
    }
    for account in &accounts {
        assert_retired(account);
    }

    fixture.vault.locked.store(false, Ordering::Release);
    let backend = Arc::new(Backend {
        io: peer::Peer::new("alice"),
        nn: TestNameNode::default(),
    });
    let mut operation = fixture.operation("alice");
    let account = operation.account();
    operation.backend = Some(Arc::clone(&backend));
    let completion = submitter
        .check(Arc::clone(&owner), operation)
        .await
        .unwrap();
    let observed = AtomicUsize::new(0);
    completion
        .publish(&fixture.authority, |published| {
            assert!(published.proof().auth_conf_selected);
            assert!(published.close().stream_owner_released);
            observed.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
        .unwrap();
    assert_eq!(observed.load(Ordering::SeqCst), 1);
    assert_retired(&account);

    // Publication rechecks cancellation and issuer expiry after actual drain.
    for expired in [false, true] {
        let mut operation = fixture.operation("alice");
        let account = operation.account();
        let cancel = operation.cancel_handle();
        operation.backend = Some(Arc::new(Backend {
            io: peer::Peer::new("alice"),
            nn: TestNameNode::default(),
        }));
        let completion = submitter
            .check(Arc::clone(&owner), operation)
            .await
            .unwrap();
        if expired {
            *fixture.clock.lock().unwrap() =
                std::time::UNIX_EPOCH + std::time::Duration::from_secs(peer::NOW + 60);
        } else {
            cancel.cancel();
        }
        let error = completion
            .publish(&fixture.authority, |_| {
                observed.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .unwrap_err();
        assert!(matches!(
            (expired, error),
            (false, HdfsAccessFailure::Canceled)
                | (
                    true,
                    HdfsAccessFailure::Credential(
                        crate::connection_registry::ConnectionAvailability::Expired
                    )
                )
        ));
        drop(cancel);
        assert_retired(&account);
        *fixture.clock.lock().unwrap() =
            std::time::UNIX_EPOCH + std::time::Duration::from_secs(peer::NOW);
    }

    // A fully drained result still cannot publish under a different Revision.
    let mut operation = fixture.operation("alice");
    let account = operation.account();
    operation.backend = Some(Arc::new(Backend {
        io: peer::Peer::new("alice"),
        nn: TestNameNode::default(),
    }));
    let completion = submitter
        .check(Arc::clone(&owner), operation)
        .await
        .unwrap();
    let connection = fixture
        .authority
        .require_connection("alice")
        .unwrap()
        .clone();
    fixture
        .authority
        .settings
        .apply(
            0,
            crate::application_settings::SettingsMutation::ReplaceConnectionAccess {
                connection_id: "alice".into(),
                expected_connection_revision: "revision.alice".into(),
                connection_revision: "revision.replaced".into(),
                access: connection.access,
                credential_binding: crate::application_settings::CredentialBinding {
                    binding_id: "binding.replaced.alice".into(),
                    source: crate::application_settings::CredentialSource::VaultStatic {},
                },
            },
        )
        .unwrap();
    assert_eq!(
        completion
            .publish(&fixture.authority, |_| {
                observed.fetch_add(1, Ordering::SeqCst);
                Ok(())
            })
            .unwrap_err(),
        HdfsAccessFailure::Authority
    );
    assert_eq!(observed.load(Ordering::SeqCst), 1);
    assert_retired(&account);

    // An injected native-adapter panic terminalizes its operation; the same
    // actual driver is stopped and joined, with no per-operation detached task.
    let mut operation = fixture.operation("bob");
    let account = operation.account();
    operation.backend = Some(Arc::new(Backend {
        io: peer::Peer::new("bob"),
        nn: TestNameNode {
            panic: true,
            ..TestNameNode::default()
        },
    }));
    assert_eq!(
        submitter
            .check(Arc::clone(&owner), operation)
            .await
            .err()
            .unwrap(),
        HdfsAccessFailure::TaskFailed
    );
    assert_retired(&account);
    super::super::observation::tests::exercise_submission(&submitter, &owner).await;
    // N4: bounded shutdown must return while quarantine still owns a blocked
    // native producer. A later wait must join the same original task/driver.
    let exit_gate = Arc::new(Gate::default());
    let producer = Arc::new(std::sync::Mutex::new(None));
    fixture.authority.native_credential_store = Some(delayed_vault_panic_store(
        Arc::clone(&exit_gate),
        Arc::clone(&producer),
    ));
    let operation = fixture.operation("bob");
    let delayed_account = operation.account();
    let binding = operation.identity.credential_binding_id.clone();
    assert_eq!(
        submitter.check(Arc::clone(&owner), operation).await.err(),
        Some(HdfsAccessFailure::Authority)
    );
    assert!(fixture.authority.binding_has_active_lease(&binding));
    assert_eq!(
        driver.shutdown_until(std::time::Instant::now()).await.err(),
        Some(HdfsAccessFailure::Deadline)
    );
    assert!(fixture.authority.binding_has_active_lease(&binding));
    let mut shutdown = Box::pin(driver.shutdown());
    assert!(poll(shutdown.as_mut()).is_pending());
    drop(shutdown); // sole-join waiter cancellation must not lose the handle
    exit_gate.release();
    let join = producer.lock().unwrap().take().unwrap();
    join.await.unwrap();
    let (first, second) = tokio::join!(driver.shutdown(), driver.shutdown());
    let first = first.unwrap();
    assert_eq!(first, second.unwrap());
    assert!(first.actual_join_completed && first.process_task_debit_retained);
    assert_eq!(first.outcome, DriverJoinOutcome::Completed(Ok(())));
    assert!(!fixture.authority.binding_has_active_lease(&binding));
    assert_retired(&delayed_account);
    drop(submitter);
    drop(driver);
    assert!(!ledger::HdfsAggregate::global().snapshot().accounting_fault);
}

/// Global exact-baseline proof runs alone because unrelated tests share the one
/// production HdfsAggregate and may intentionally retain their own payments.
/// TEST_LOCK serializes only these Host fixtures, not other ledger modules; an
/// exact process-wide baseline is therefore not deterministic in the default suite.
#[test]
#[ignore = "run alone: cargo test -p prisena-core --locked --lib hdfs_process_aggregate_baseline -- --ignored --test-threads=1"]
fn hdfs_process_aggregate_baseline() {
    let host_runtime = process::HdfsHostRuntime::new().unwrap();
    host_runtime
        .block_on(async {
            let fixture = Fixture::new();
            fixture
                .authority
                .hdfs_kdc_budget(
                    "alice",
                    "revision.alice",
                    super::super::HdfsAcquisitionKind::ConnectionCheck,
                )
                .unwrap();
            drop(fixture);
            let qualification = DriverTaskQualification::selected(&host_runtime).unwrap();
            // Synthetic aggregate pressure tests the original256MiB refusal without
            // allocating that amount or changing any production quote or ceiling.
            let aggregate = ledger::HdfsAggregate::global();
            let available = 256 * 1024 * 1024 - aggregate.snapshot().live.bytes;
            let mut pressure = aggregate
                .reserve_persistent_owned(
                    std::alloc::Layout::from_size_align(available, 1).unwrap(),
                )
                .unwrap();
            assert!(
                HdfsProcessDriver::start(&tokio::runtime::Handle::current(), &qualification)
                    .is_err()
            );
            pressure.retired_after_owned_drop();
            drop(pressure);
            let before = ledger::HdfsAggregate::global().snapshot().live;
            let bytes = process::selected_task_debit_bytes(&host_runtime);
            exercise(&host_runtime).await;
            exercise_vault_panic_quarantine().await;
            exercise_owner_cancellation().await;
            let mut expected = before;
            expected.bytes += bytes;
            expected.tasks += 1;
            assert_eq!(ledger::HdfsAggregate::global().snapshot().live, expected);
        })
        .unwrap();
}

fn delayed_vault_panic_store(
    gate: Arc<Gate>,
    producer: Arc<std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>>,
) -> crate::connection_registry::NativeCredentialStore {
    use crate::connection_registry::{NativeCredentialStore, NativeCredentialStoreError};
    NativeCredentialStore::new(
        |_, _| async { Ok(()) },
        |_| async { Err(NativeCredentialStoreError::Unavailable) },
        |_| async { Ok(()) },
    )
    .with_hdfs_read(move |hold| {
        let gate = Arc::clone(&gate);
        let producer = Arc::clone(&producer);
        async move {
            *producer.lock().unwrap() = Some(tokio::spawn(async move {
                gate.wait().await;
                drop(hold);
            }));
            fn fail_outer() -> Result<super::super::HdfsVaultReadResult, NativeCredentialStoreError>
            {
                panic!("fictitious outer vault failure");
            }
            fail_outer()
        }
    })
}

/// F6/F7: an outer vault future panics after moving its hold into a blocked
/// producer. The failure is immediate; the original lease must retire later
/// when that producer releases the hold, without any KDC call or retry.
#[tokio::test]
async fn refuses_vault_panic_output_and_releases_the_quarantined_lease_after_retirement() {
    exercise_vault_panic_quarantine().await;
}

async fn exercise_vault_panic_quarantine() {
    use super::super::tests::{Gate, TEST_LOCK};
    use std::task::{Context, Wake, Waker};
    let _serial = TEST_LOCK.lock().await;
    let mut fixture = Fixture::new();
    let gate = Arc::new(Gate::default());
    let producer = Arc::new(std::sync::Mutex::new(None));
    fixture.authority.native_credential_store = Some(delayed_vault_panic_store(
        Arc::clone(&gate),
        Arc::clone(&producer),
    ));
    let operation = fixture.operation("alice");
    let binding = operation.identity.credential_binding_id.clone();
    let account = operation.account();
    let workbenches = Arc::new(crate::ProcessWorkbenchRuntime::default());
    let owner = Arc::new(workbenches.create_workbench("hdfs.quarantine").unwrap());
    let (submitter, mut driver, controller) = HdfsCheckDriver::<AggregateDriverPayment>::prepare(
        &AggregatePersistentDriverFunding::selected().unwrap(),
    )
    .unwrap();
    let grant = PersistentDriverRunGrant { _private: () };
    let mut run = Box::pin(driver.run(&grant));
    let mut request = Box::pin(submitter.check(owner, operation));
    assert!(poll(request.as_mut()).is_pending());
    struct WakeCount(AtomicUsize);
    impl Wake for WakeCount {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let wakes = Arc::new(WakeCount(AtomicUsize::new(0)));
    let waker = Waker::from(Arc::clone(&wakes));
    assert!(
        run.as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    assert_eq!(request.await.err(), Some(HdfsAccessFailure::Authority));
    assert!(fixture.authority.binding_has_active_lease(&binding));
    let before = wakes.0.load(Ordering::SeqCst);
    gate.release();
    let join = producer.lock().unwrap().take().unwrap();
    join.await.unwrap();
    assert!(
        run.as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    assert!(
        !fixture.authority.binding_has_active_lease(&binding),
        "retired quarantine must release the operation's original lease"
    );
    assert!(
        wakes.0.load(Ordering::SeqCst) > before,
        "retirement must wake the supervised driver"
    );
    assert_retired(&account);
    submitter.stop();
    assert!(matches!(poll(run.as_mut()), Poll::Ready(Ok(()))));
    drop(run);
    drop(submitter);
    drop(driver);
    drop(controller);
}

/// Closing the Workbench and dropping the requester must both cancel the owned
/// operation, keep draining the original vault future and deliver no KDC bytes.
#[tokio::test]
async fn refuses_workbench_close_and_requester_drop_without_abandoning_vault_drain() {
    exercise_owner_cancellation().await;
}

async fn exercise_owner_cancellation() {
    use super::super::tests::TEST_LOCK;
    let _serial = TEST_LOCK.lock().await;
    for close_window in [true, false] {
        let mut fixture = Fixture::new();
        fixture.vault.hold.store(true, Ordering::Release);
        let mut operation = fixture.operation("alice");
        let binding = operation.identity.credential_binding_id.clone();
        let account = operation.account();
        let backend = Arc::new(Backend {
            io: peer::Peer::new("alice"),
            nn: TestNameNode::default(),
        });
        operation.backend = Some(Arc::clone(&backend));
        let workbenches = Arc::new(crate::ProcessWorkbenchRuntime::default());
        let owner = Arc::new(workbenches.create_workbench("hdfs.cancel").unwrap());
        let (submitter, mut driver, controller) =
            HdfsCheckDriver::<AggregateDriverPayment>::prepare(
                &AggregatePersistentDriverFunding::selected().unwrap(),
            )
            .unwrap();
        let grant = PersistentDriverRunGrant { _private: () };
        let mut run = Box::pin(driver.run(&grant));
        let mut request = Some(Box::pin(submitter.check(Arc::clone(&owner), operation)));
        assert!(poll(request.as_mut().unwrap().as_mut()).is_pending());
        assert!(poll(run.as_mut()).is_pending());
        assert_eq!(fixture.vault.reads.load(Ordering::SeqCst), 1);
        if close_window {
            owner.fence();
        } else {
            drop(request.take());
        }
        assert!(poll(run.as_mut()).is_pending());
        assert!(fixture.authority.binding_has_active_lease(&binding));
        assert!(account.snapshot().live.tasks > 0);
        assert_eq!(backend.io.calls.load(Ordering::SeqCst), 0);
        fixture.vault.gate.release();
        assert!(poll(run.as_mut()).is_pending());
        if let Some(request) = request.take() {
            assert_eq!(request.await.err(), Some(HdfsAccessFailure::Canceled));
        }
        drop(request);
        assert_eq!(fixture.vault.late.load(Ordering::SeqCst), 1);
        assert_eq!(backend.io.calls.load(Ordering::SeqCst), 0);
        assert!(!fixture.authority.binding_has_active_lease(&binding));
        assert_retired(&account);
        submitter.stop();
        assert!(matches!(poll(run.as_mut()), Poll::Ready(Ok(()))));
        drop(run);
        drop(submitter);
        drop(driver);
        drop(controller);
    }
}
