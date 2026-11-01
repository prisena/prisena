//! Defensive regressions for the independent HD-1 review. All peer material is
//! fictitious and process-local; no socket or real KDC is used.
use super::*;

#[tokio::test]
async fn refuses_parallel_unproven_binding_acquisitions_before_one_authentication_result() {
    let _serial = TEST_LOCK.lock().await;
    let mut fixture = Fixture::new();
    let mut operations: Vec<_> = (0..12).map(|_| fixture.operation("alice")).collect();
    use krb5::host::{ExchangeAllowance, HostIo, HostResult};
    struct CountedPeer<'a> {
        io: peer::Peer,
        total: &'a AtomicUsize,
    }
    impl HostIo for CountedPeer<'_> {
        type Reply = Vec<u8>;
        fn checkpoint(&self) -> HostResult<CheckedTime> {
            self.io.checkpoint()
        }
        async fn exchange(
            &self,
            request: &[u8],
            allowance: ExchangeAllowance,
        ) -> HostResult<Vec<u8>> {
            self.total.fetch_add(1, Ordering::SeqCst);
            self.io.exchange(request, allowance).await
        }
    }
    let total = AtomicUsize::new(0);
    let peers: Vec<_> = (0..12)
        .map(|_| {
            let mut io = peer::Peer::new("alice");
            io.case = peer::Case::Error(24);
            io.hold_at = 1;
            CountedPeer { io, total: &total }
        })
        .collect();
    let nn = TestNameNode::default();
    let accounts: Vec<_> = operations.iter().map(HdfsCheckOperation::account).collect();
    let mut runs: Vec<_> = operations
        .iter_mut()
        .zip(&peers)
        .map(|(operation, io)| Box::pin(operation.run_with(io, &nn)))
        .collect();
    let mut pending = Vec::new();
    let mut refused = Vec::new();
    for mut run in runs.drain(..) {
        match poll(run.as_mut()) {
            Poll::Pending => pending.push(run),
            Poll::Ready(result) => refused.push(result),
        }
    }
    assert_eq!(
        total.load(Ordering::SeqCst),
        1,
        "only one unproven acquisition may reach the peers"
    );
    let snapshot = fixture
        .authority
        .hdfs_kdc_budget(
            "alice",
            "revision.alice",
            HdfsAcquisitionKind::ConnectionCheck,
        )
        .unwrap();
    assert_eq!(snapshot.refusal, Some(HdfsKdcRefusal::RateLimited));
    assert!(snapshot.retry_at.is_some());
    for peer in &peers {
        peer.io.gate.release();
    }
    assert_eq!(refused.len(), 11);
    assert!(refused.iter().all(|result| matches!(
        result,
        Err(HdfsAccessFailure::KdcBudget(HdfsKdcRefusal::RateLimited))
    )));
    for run in pending {
        assert!(run.await.is_err());
    }
    drop(runs);
    for operation in &mut operations {
        operation.drain().await;
    }
    drop(operations);
    for account in &accounts {
        assert_retired(account);
    }
}

#[tokio::test]
async fn refuses_repeated_authentication_after_a_matching_noncanonical_error() {
    let _serial = TEST_LOCK.lock().await;
    let mut fixture = Fixture::new();
    let mut operation = fixture.operation("alice");
    let account = operation.account();
    let mut io = peer::Peer::new("alice");
    io.case = peer::Case::NoncanonicalError(24, None);
    let failure = operation
        .run_with(&io, &TestNameNode::default())
        .await
        .err()
        .unwrap();
    assert_eq!(failure.class(), HdfsFailureClass::Authentication);
    assert_eq!(io.calls.load(Ordering::SeqCst), 1);
    assert!(
        fixture
            .authority
            .hdfs_kdc_budget(
                "alice",
                "revision.alice",
                HdfsAcquisitionKind::ForegroundDirect
            )
            .unwrap()
            .auth_paused
    );
    assert!(
        !fixture
            .authority
            .hdfs_kdc_budget("bob", "revision.bob", HdfsAcquisitionKind::ForegroundDirect)
            .unwrap()
            .auth_paused
    );
    operation.drain().await;
    drop(operation);
    assert_retired(&account);
    let mut bob = fixture.operation("bob");
    let bob_account = bob.account();
    let bob_io = peer::Peer::new("bob");
    assert!(
        bob.run_with(&bob_io, &TestNameNode::default())
            .await
            .is_ok()
    );
    assert_eq!(bob_io.calls.load(Ordering::SeqCst), 2);
    assert!(
        fixture
            .authority
            .hdfs_kdc_budget(
                "alice",
                "revision.alice",
                HdfsAcquisitionKind::ForegroundDirect
            )
            .unwrap()
            .auth_paused
    );
    bob.drain().await;
    drop(bob);
    assert_retired(&bob_account);
}

#[tokio::test]
async fn refuses_a_panicked_vault_adapter_and_retires_an_unwound_hold() {
    let _serial = TEST_LOCK.lock().await;
    let mut fixture = Fixture::new();
    fixture.vault.panic.store(true, Ordering::Release);
    let mut operation = fixture.operation("alice");
    let account = operation.account();
    let io = peer::Peer::new("alice");
    assert_eq!(
        operation
            .run_with(&io, &TestNameNode::default())
            .await
            .err(),
        Some(HdfsAccessFailure::TaskFailed)
    );
    assert_eq!(io.calls.load(Ordering::SeqCst), 0);
    let report = operation.drain().await;
    assert!(report.vault_owner_retired && report.vault_future_completed);
    drop(operation);
    assert_retired(&account);
}

#[tokio::test]
async fn refuses_failed_or_canceled_second_as_round_without_an_extra_acquisition() {
    let _serial = TEST_LOCK.lock().await;
    for canceled in [false, true] {
        let mut fixture = Fixture::new();
        let mut operation = fixture.operation("alice");
        let account = operation.account();
        let cancel = operation.cancel_handle();
        let mut io = peer::Peer::new("alice");
        io.preauth = true;
        io.case = peer::Case::Error(24);
        io.case_at = 2;
        io.hold_at = 2;
        let nn = TestNameNode::default();
        let mut run = Box::pin(operation.run_with(&io, &nn));
        assert!(poll(run.as_mut()).is_pending());
        assert_eq!(io.calls.load(Ordering::SeqCst), 2);
        assert_eq!(io.timestamp_requests.load(Ordering::SeqCst), 1);
        if canceled {
            cancel.cancel();
        } else {
            io.gate.release();
        }
        let error = run.await.err().unwrap();
        assert_eq!(
            error.class(),
            if canceled {
                HdfsFailureClass::Canceled
            } else {
                HdfsFailureClass::Authentication
            }
        );
        assert_eq!(io.calls.load(Ordering::SeqCst), 2);
        let snapshot = fixture
            .authority
            .hdfs_kdc_budget(
                "alice",
                "revision.alice",
                HdfsAcquisitionKind::ForegroundDirect,
            )
            .unwrap();
        assert_eq!(snapshot.used, 1);
        assert_eq!(snapshot.auth_paused, !canceled);
        assert_eq!(nn.calls.load(Ordering::SeqCst), 0);
        operation.drain().await;
        drop(operation);
        drop(cancel);
        assert_retired(&account);
    }
}

#[tokio::test]
async fn refuses_caller_reported_connection_check_kind_before_debiting() {
    let _serial = TEST_LOCK.lock().await;
    let mut fixture = Fixture::new();
    assert_eq!(
        fixture
            .authority
            .debit_hdfs_kdc_budget(
                "alice",
                "revision.alice",
                HdfsAcquisitionKind::ConnectionCheck
            )
            .err(),
        Some(HdfsAccessFailure::Authority)
    );
    assert_eq!(
        fixture
            .authority
            .hdfs_kdc_budget(
                "alice",
                "revision.alice",
                HdfsAcquisitionKind::ConnectionCheck
            )
            .unwrap()
            .used,
        0
    );
    let debit = fixture
        .authority
        .debit_hdfs_kdc_budget(
            "alice",
            "revision.alice",
            HdfsAcquisitionKind::ForegroundDirect,
        )
        .unwrap();
    assert_eq!(
        fixture
            .authority
            .hdfs_kdc_budget(
                "alice",
                "revision.alice",
                HdfsAcquisitionKind::ForegroundDirect
            )
            .unwrap()
            .refusal,
        Some(HdfsKdcRefusal::RateLimited)
    );
    drop(debit); // cancellation retires only the in-flight hold, not the attempt
    let snapshot = fixture
        .authority
        .hdfs_kdc_budget(
            "alice",
            "revision.alice",
            HdfsAcquisitionKind::ForegroundDirect,
        )
        .unwrap();
    assert_eq!(snapshot.used, 1);
    assert_eq!(snapshot.refusal, None);
    // Only the native Check constructor may issue ConnectionCheck work.
    let operation = fixture.operation("alice");
    drop(operation);
}
