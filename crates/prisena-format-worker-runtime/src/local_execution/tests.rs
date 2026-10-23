use super::*;

fn account(limit: u64) -> (LocalExecutionOwner, LocalExecutionHandle, CancellationToken) {
    let shutdown = CancellationToken::new();
    let owner = LocalExecutionOwner::new(
        LocalExecutionResourceProfile::new(limit, 1).unwrap(),
        "job-1",
        "worker",
        "epoch",
        shutdown.clone(),
    );
    let handle = owner.launch().unwrap();
    (owner, handle, shutdown)
}

#[test]
fn finite_profiles_reject_zero_and_unrepresentable_aggregate() {
    for (memory, active) in [(0, 1), (1, 0), (u64::MAX, 2)] {
        assert_eq!(
            LocalExecutionResourceProfile::new(memory, active),
            Err(LocalExecutionError::Invariant)
        );
    }
}

#[test]
fn exact_capacity_rollback_and_original_identity_then_unique_retirement() {
    let (owner, handle, shutdown) = account(8);
    assert!(handle.belongs_to("job-1", "worker", "epoch"));
    assert!(!handle.belongs_to("job-2", "worker", "epoch"));
    assert!(!handle.belongs_to("job-1", "other", "epoch"));
    assert!(!handle.belongs_to("job-1", "worker", "next"));
    handle.register(1).unwrap();
    handle.grow(1, 8, true).unwrap();
    let before = handle.usage();
    assert_eq!(handle.grow(1, 1, true), Err(LocalExecutionError::Capacity));
    assert_eq!(handle.usage(), before);
    handle.shrink(1, 3).unwrap();
    handle.shrink(1, 5).unwrap();
    handle.unregister(1).unwrap();
    owner.seal_zero().unwrap();
    owner.close().unwrap();
    assert_eq!(
        handle.usage(),
        LocalExecutionUsage {
            peak: 8,
            ..Default::default()
        }
    );
    assert!(!shutdown.is_cancelled());
    assert_eq!(owner.close(), Err(LocalExecutionError::Invariant));
    assert!(shutdown.is_cancelled());
}

#[test]
fn a_zero_byte_registration_blocks_sealing_and_preserves_the_original_book() {
    let (owner, handle, shutdown) = account(8);
    handle.register(1).unwrap();
    assert_eq!(owner.seal_zero(), Err(LocalExecutionError::Invariant));
    assert!(shutdown.is_cancelled());
    assert_eq!(handle.usage().reserved, 0);
    assert_eq!(handle.usage().registrations, 1);
    assert_eq!(owner.close(), Err(LocalExecutionError::Invariant));
}

#[test]
fn unlaunched_retirement_needs_no_fictitious_execution_or_handle() {
    let shutdown = CancellationToken::new();
    let owner = LocalExecutionOwner::new(
        LocalExecutionResourceProfile::new(8, 1).unwrap(),
        "job",
        "worker",
        "epoch",
        shutdown.clone(),
    );
    owner.close().unwrap();
    drop(owner);
    assert!(!shutdown.is_cancelled());
}

#[test]
fn infallible_overrun_is_recorded_before_fencing_without_capacity_refund() {
    let (owner, handle, shutdown) = account(8);
    handle.register(1).unwrap();
    handle.grow(1, 9, false).unwrap();
    assert!(shutdown.is_cancelled());
    assert_eq!(
        handle.usage(),
        LocalExecutionUsage {
            reserved: 9,
            peak: 9,
            registrations: 1,
            overcommitted: true,
            fault: true
        }
    );
    assert_eq!(owner.seal_zero(), Err(LocalExecutionError::Invariant));
    assert_eq!(owner.close(), Err(LocalExecutionError::Invariant));
}

#[test]
fn corruption_never_changes_last_trustworthy_counts_or_reopens_the_owner() {
    for trigger in 0..6 {
        let (owner, handle, shutdown) = account(u64::MAX);
        handle.register(1).unwrap();
        handle.grow(1, 7, true).unwrap();
        let before = handle.usage();
        let result = match trigger {
            0 => handle.register(1),
            1 => handle.unregister(1),
            2 => handle.grow(2, 1, true),
            3 => handle.grow(1, u64::MAX, false),
            4 => handle.shrink(1, 8),
            _ => handle.unregister(2),
        };
        assert_eq!(result, Err(LocalExecutionError::Invariant));
        assert_eq!(
            handle.usage(),
            LocalExecutionUsage {
                fault: true,
                ..before
            }
        );
        assert!(shutdown.is_cancelled());
        assert!(owner.close().is_err());
    }
}

#[test]
fn late_writes_after_seal_or_close_cannot_renew_credit() {
    for close in [false, true] {
        let (owner, handle, shutdown) = account(8);
        owner.seal_zero().unwrap();
        if close {
            owner.close().unwrap();
        }
        assert_eq!(handle.register(1), Err(LocalExecutionError::Invariant));
        assert_eq!(
            handle.grow(1, 1, false),
            Err(LocalExecutionError::Invariant)
        );
        assert_eq!(handle.usage().reserved, 0);
        assert_eq!(handle.usage().registrations, 0);
        assert!(shutdown.is_cancelled());
    }
}

#[test]
fn seal_and_concurrent_registration_share_one_irreversible_transaction() {
    for _ in 0..32 {
        let (owner, handle, shutdown) = account(8);
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let other = Arc::clone(&barrier);
        let task = std::thread::spawn(move || {
            other.wait();
            handle.register(1)
        });
        barrier.wait();
        let sealed = owner.seal_zero();
        let registered = task.join().unwrap();
        assert!(sealed.is_err() || registered.is_err());
        assert!(shutdown.is_cancelled());
        assert!(owner.close().is_err());
    }
}

#[test]
fn a_poisoned_lock_or_unclosed_unique_owner_fences_the_actual_epoch() {
    let (owner, handle, shutdown) = account(8);
    let state = Arc::clone(&handle.account);
    assert!(
        std::thread::spawn(move || {
            let _lock = state.state.lock().unwrap();
            panic!("controlled local account lock poison");
        })
        .join()
        .is_err()
    );
    assert_eq!(handle.register(1), Err(LocalExecutionError::Invariant));
    assert!(shutdown.is_cancelled());
    assert!(owner.close().is_err());
    let (owner, handle, shutdown) = account(8);
    drop(owner);
    assert!(shutdown.is_cancelled());
    assert_eq!(handle.register(1), Err(LocalExecutionError::Invariant));
    assert_eq!(handle.usage().reserved, 0);
}
