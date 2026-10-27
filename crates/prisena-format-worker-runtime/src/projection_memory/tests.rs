use super::*;
use crate::AdapterPayload;

fn ledger(bytes: u64, operations: usize) -> Arc<ProjectionMemoryLedger> {
    ProjectionMemoryLedger::new(
        bytes,
        operations,
        CancellationToken::new(),
        Arc::new(Notify::new()),
    )
}

#[test]
fn exact_capacity_q_minus_one_rollback_and_foreign_original_permits() {
    let ledger = ledger(7, 3);
    let first = ledger.open(CancellationToken::new()).unwrap();
    let second = ledger.open(CancellationToken::new()).unwrap();
    let current = first.context();
    let original = current.reserve(7).unwrap();
    assert_eq!(original.bytes(), 7);
    current.validate_permit(&original).unwrap();
    assert_eq!(
        second.context().validate_permit(&original),
        Err(ProjectionMemoryError::Foreign)
    );
    let foreign_ledger =
        ProjectionMemoryLedger::new(7, 1, CancellationToken::new(), Arc::new(Notify::new()));
    let foreign = foreign_ledger.open(CancellationToken::new()).unwrap();
    assert_eq!(
        foreign.context().validate_permit(&original),
        Err(ProjectionMemoryError::Foreign)
    );
    assert!(matches!(
        current.reserve(1),
        Err(ProjectionMemoryError::Capacity)
    ));
    assert!(matches!(
        second.context().reserve(1),
        Err(ProjectionMemoryError::Capacity)
    ));
    assert!(matches!(
        current.reserve(u64::MAX),
        Err(ProjectionMemoryError::Capacity)
    ));
    assert_eq!(ledger.usage().reserved, 7);
    assert_eq!(ledger.usage().leases, 1);
    drop(original);
    let retry = second.context().reserve(7).unwrap();
    assert_eq!(ledger.usage().reserved, 7);
    drop(retry);
    drop(first);
    drop(second);
    drop(foreign);
    assert_eq!(ledger.usage().operations, 0);
    assert_eq!(ledger.usage().reserved, 0);
    assert!(!ledger.usage().fault);
    let too_small =
        ProjectionMemoryLedger::new(6, 1, CancellationToken::new(), Arc::new(Notify::new()));
    let current = too_small.open(CancellationToken::new()).unwrap();
    assert!(matches!(
        current.context().reserve(7),
        Err(ProjectionMemoryError::Capacity)
    ));
    assert_eq!(too_small.usage().reserved, 0);
    assert_eq!(too_small.usage().leases, 0);
}

#[test]
fn zero_byte_last_leases_keep_exact_outstanding_slots_after_callback_close() {
    let ledger = ledger(1, 2);
    let first = ledger.open(CancellationToken::new()).unwrap();
    let stale = first.context();
    let zero_a = stale.reserve(0).unwrap();
    let zero_b = stale.reserve(0).unwrap();
    drop(first);
    assert_eq!(stale.checkpoint(), Err(ProjectionMemoryError::Closed));
    assert!(matches!(
        stale.reserve(0),
        Err(ProjectionMemoryError::Closed)
    ));
    let second = ledger.open(CancellationToken::new()).unwrap();
    let zero_c = second.context().reserve(0).unwrap();
    drop(second);
    assert_eq!(ledger.usage().reserved, 0);
    assert_eq!(ledger.usage().operations, 2);
    assert_eq!(ledger.usage().leases, 3);
    assert!(matches!(
        ledger.open(CancellationToken::new()),
        Err(ProjectionMemoryError::Capacity)
    ));
    drop(zero_a);
    assert_eq!(ledger.usage().operations, 2);
    drop(zero_b);
    assert_eq!(ledger.usage().operations, 1);
    let retry = ledger.open(CancellationToken::new()).unwrap();
    drop(retry);
    drop(zero_c);
    assert_eq!(ledger.usage().operations, 0);
    assert_eq!(ledger.usage().leases, 0);
    assert!(!ledger.usage().fault);
}

struct EncodedOwner {
    bytes: Vec<u8>,
    _original: RetainedProjectionPermit,
}
impl AsRef<[u8]> for EncodedOwner {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

#[test]
fn closed_callback_and_shutdown_deny_growth_while_last_payload_alias_remains_charged() {
    let ledger = ledger(8, 2);
    let owner = ledger.open(CancellationToken::new()).unwrap();
    let context = owner.context();
    let permit = context.reserve(8).unwrap();
    // This fixture's Vec/Arc setup is framework-owned. The test exercises the
    // original lease lifetime, not qualification of a native allocation quote.
    let payload = AdapterPayload::from_shared_owner(Arc::new(EncodedOwner {
        bytes: b"original".to_vec(),
        _original: permit,
    }));
    let alias = payload.clone();
    drop(owner);
    assert!(matches!(
        context.reserve(1),
        Err(ProjectionMemoryError::Closed)
    ));
    assert_eq!(ledger.usage().reserved, 8);
    ledger.stop();
    assert!(matches!(
        context.reserve(0),
        Err(ProjectionMemoryError::Shutdown)
    ));
    assert!(matches!(
        ledger.open(CancellationToken::new()),
        Err(ProjectionMemoryError::Shutdown)
    ));
    drop(payload);
    assert_eq!(ledger.usage().reserved, 8);
    assert_eq!(ledger.usage().operations, 1);
    assert_eq!(alias.as_slice(), b"original");
    drop(alias);
    assert_eq!(ledger.usage().reserved, 0);
    assert_eq!(ledger.usage().operations, 0);
}

#[test]
fn canceled_current_call_keeps_original_bytes_and_cannot_reopen_or_grow() {
    let ledger = ledger(9, 2);
    let canceled = CancellationToken::new();
    let owner = ledger.open(canceled.clone()).unwrap();
    let context = owner.context();
    let payment = context.reserve(9).unwrap();
    canceled.cancel();
    assert_eq!(context.checkpoint(), Err(ProjectionMemoryError::Canceled));
    assert!(matches!(
        context.reserve(0),
        Err(ProjectionMemoryError::Canceled)
    ));
    assert!(matches!(
        ledger.open(canceled),
        Err(ProjectionMemoryError::Canceled)
    ));
    drop(owner);
    assert_eq!(ledger.usage().reserved, 9);
    assert_eq!(ledger.usage().operations, 1);
    drop(payment);
    assert_eq!(ledger.usage().reserved, 0);
    assert_eq!(ledger.usage().operations, 0);
    let recovery = ledger.open(CancellationToken::new()).unwrap();
    let recovered = recovery.context().reserve(9).unwrap();
    drop(recovered);
    drop(recovery);
    assert_eq!(ledger.usage().operations, 0);
}

#[test]
fn original_panic_lease_drops_before_callback_owner_and_account_recovers() {
    let ledger = ledger(4, 1);
    let owner = ledger.open(CancellationToken::new()).unwrap();
    let context = owner.context();
    let original = context.reserve(4).unwrap();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        std::panic::panic_any(original)
    }));
    assert_eq!(ledger.usage().reserved, 4);
    drop(outcome);
    assert_eq!(ledger.usage().reserved, 0);
    assert_eq!(
        ledger.usage().operations,
        1,
        "the actual callback has not closed yet"
    );
    drop(owner);
    assert_eq!(ledger.usage().operations, 0);
    assert!(!ledger.usage().fault);
}

#[tokio::test]
async fn usage_and_checkpoints_do_not_self_wake_shutdown_waiters() {
    use futures_util::FutureExt;
    let changed = Arc::new(Notify::new());
    let ledger = ProjectionMemoryLedger::new(1, 1, CancellationToken::new(), changed.clone());
    let owner = ledger.open(CancellationToken::new()).unwrap();
    let notified = changed.notified();
    tokio::pin!(notified);
    notified.as_mut().enable();
    owner.context().checkpoint().unwrap();
    assert_eq!(ledger.usage().operations, 1);
    assert!(notified.as_mut().now_or_never().is_none());
    drop(owner);
    assert!(notified.as_mut().now_or_never().is_some());
}

#[tokio::test]
async fn fault_transition_wakes_once_but_faulted_usage_and_checkpoints_do_not_self_wake() {
    use futures_util::FutureExt;
    let changed = Arc::new(Notify::new());
    let shutdown = CancellationToken::new();
    let ledger = ProjectionMemoryLedger::new(3, 1, shutdown.clone(), changed.clone());
    let owner = ledger.open(CancellationToken::new()).unwrap();
    let current = owner.context();
    let original = current.reserve(3).unwrap();
    let first = changed.notified();
    tokio::pin!(first);
    first.as_mut().enable();
    assert_eq!(
        ledger.update::<()>(|_| Err(ProjectionMemoryError::Invariant)),
        Err(ProjectionMemoryError::Invariant)
    );
    assert!(
        first.as_mut().now_or_never().is_some(),
        "the first actual accounting fault wakes the drain waiter"
    );
    assert!(shutdown.is_cancelled());
    let repeated = changed.notified();
    tokio::pin!(repeated);
    repeated.as_mut().enable();
    for _ in 0..3 {
        assert!(ledger.usage().fault);
        assert_eq!(ledger.usage().reserved, 3);
        assert_eq!(current.checkpoint(), Err(ProjectionMemoryError::Invariant));
        assert!(matches!(
            current.reserve(0),
            Err(ProjectionMemoryError::Invariant)
        ));
    }
    assert!(
        repeated.as_mut().now_or_never().is_none(),
        "already-faulted reads cannot wake themselves"
    );
    drop(owner);
    assert!(
        repeated.as_mut().now_or_never().is_some(),
        "actual callback close still notifies"
    );
    let released = changed.notified();
    tokio::pin!(released);
    released.as_mut().enable();
    assert_eq!(ledger.usage().reserved, 3);
    drop(original);
    assert!(
        released.as_mut().now_or_never().is_some(),
        "actual original lease cleanup still notifies"
    );
    assert_eq!(ledger.usage().reserved, 0);
    assert_eq!(ledger.usage().operations, 0);
}

#[tokio::test]
async fn first_poison_observation_wakes_once_and_repeated_poisoned_reads_do_not_self_wake() {
    use futures_util::FutureExt;
    let changed = Arc::new(Notify::new());
    let shutdown = CancellationToken::new();
    let ledger = ProjectionMemoryLedger::new(1, 1, shutdown.clone(), changed.clone());
    let owner = ledger.open(CancellationToken::new()).unwrap();
    let current = owner.context();
    let original = current.reserve(1).unwrap();
    let poisoned = ledger.clone();
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _state = poisoned.state.lock().unwrap();
        panic!("controlled projection ledger Mutex poison");
    }));
    let first = changed.notified();
    tokio::pin!(first);
    first.as_mut().enable();
    assert!(ledger.usage().fault);
    assert!(
        first.as_mut().now_or_never().is_some(),
        "first poison detection is a real fault transition"
    );
    assert!(shutdown.is_cancelled());
    let repeated = changed.notified();
    tokio::pin!(repeated);
    repeated.as_mut().enable();
    assert_eq!(ledger.usage().reserved, 1);
    assert_eq!(current.checkpoint(), Err(ProjectionMemoryError::Invariant));
    assert!(ledger.usage().fault);
    assert!(repeated.as_mut().now_or_never().is_none());
    drop(owner);
    drop(original);
    assert_eq!(ledger.usage().reserved, 0);
    assert_eq!(ledger.usage().operations, 0);
}

#[test]
fn actual_open_receiver_is_nominally_distinct_and_shares_only_the_original_bounded_ledger() {
    let ledger = ledger(7, 3);
    let projection = ledger.open(CancellationToken::new()).unwrap();
    let original_projection = projection.context().reserve(7).unwrap();
    let origin = Arc::new(crate::timing::WorkerStageTiming::default());
    let foreign_origin = Arc::new(crate::timing::WorkerStageTiming::default());
    let (open_owner, receiver) = ledger
        .open_result_receiver(CancellationToken::new(), origin.clone())
        .unwrap();
    assert!(receiver.same_execution(&origin));
    assert!(!receiver.same_execution(&foreign_origin));
    assert!(matches!(
        receiver.reserve(1),
        Err(PayloadMemoryError::Capacity)
    ));
    drop(original_projection);
    let original_receiver = receiver.reserve(7).unwrap();
    receiver.validate_permit(&original_receiver).unwrap();
    let (foreign_owner, foreign_receiver) = ledger
        .open_result_receiver(CancellationToken::new(), foreign_origin)
        .unwrap();
    assert_eq!(
        foreign_receiver.validate_permit(&original_receiver),
        Err(PayloadMemoryError::Foreign)
    );
    drop(open_owner);
    assert!(matches!(
        receiver.reserve(0),
        Err(PayloadMemoryError::Closed)
    ));
    assert_eq!(receiver.memory_usage().reserved, 7);
    drop(original_receiver);
    drop(foreign_owner);
    drop(projection);
    assert_eq!(ledger.usage().reserved, 0);
    assert_eq!(ledger.usage().operations, 0);
}
