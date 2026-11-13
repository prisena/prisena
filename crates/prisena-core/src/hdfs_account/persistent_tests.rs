//! Normal storage-ledger coverage only; no source or physical qualification.
//!
//! Other tests may use the same real process aggregate concurrently. Assertions
//! therefore cover these exact claims and global-safe bounds, not an exclusive
//! global baseline or unchanged aggregate spending. A serialized observation is
//! needed to establish those exact before/after aggregate values.

use super::*;
use std::alloc::Layout;

fn assert_aggregate_covers(aggregate: &HdfsAggregate, owned: Live) {
    let state = lock(&aggregate.state);
    assert!(!state.fault);
    assert!(state.live.fits(AGGREGATE_LIMITS));
    assert!(state.live.bytes >= GLOBAL_CONTROL.bytes + owned.bytes);
}

fn spent_values(spent: SpendingSnapshot) -> [u64; 10] {
    [
        spent.kdc_sent,
        spent.kdc_received,
        spent.kdc_logical_request,
        spent.kdc_logical_reply,
        spent.nn_sent,
        spent.nn_received,
        spent.nn_calls,
        spent.nn_logical_admitted,
        spent.nn_logical_delivered,
        spent.inspected_entries,
    ]
}

fn spending_numbers(spent: SpendingSnapshot) -> String {
    spent_values(spent).map(|value| value.to_string()).join(",")
}

#[test]
fn normal_persistent_storage_retains_two_backings_until_owned_drop() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let aggregate = HdfsAggregate::global();
    let before = aggregate.snapshot();
    assert!(!before.accounting_fault);

    let first_layout = Layout::new::<[u8; 4096]>();
    let mut first = aggregate
        .reserve_persistent_owned(first_layout)
        .expect("first original aggregate storage payment");
    let first_backing = std::hint::black_box(Box::new([0_u8; 4096]));
    assert_eq!(
        std::mem::size_of_val(first_backing.as_ref()),
        first_layout.size()
    );
    let first_claim = Live {
        bytes: first_layout.size(),
        ..Live::default()
    };
    assert_eq!(first.claim(), first_claim);
    assert_eq!(first.checkpoint(), Ok(()));
    assert_aggregate_covers(aggregate, first_claim);

    let second_layout = Layout::new::<[u64; 128]>();
    let mut second = aggregate
        .reserve_persistent_owned(second_layout)
        .expect("second original aggregate storage payment");
    let second_backing = std::hint::black_box(Box::new([0_u64; 128]));
    assert_eq!(
        std::mem::size_of_val(second_backing.as_ref()),
        second_layout.size()
    );
    let second_claim = Live {
        bytes: second_layout.size(),
        ..Live::default()
    };
    assert_eq!(second.claim(), second_claim);
    let simultaneous = first_claim
        .add(second_claim)
        .expect("two finite storage claims");
    assert_eq!(first.checkpoint(), Ok(()));
    assert_eq!(second.checkpoint(), Ok(()));
    assert_aggregate_covers(aggregate, simultaneous);
    let paid = aggregate.snapshot();

    // The exact first native backing is destroyed before its private retirement
    // acknowledgement. The debit remains present until the reservation drops.
    drop(first_backing);
    assert_aggregate_covers(aggregate, simultaneous);
    first.retired_after_owned_drop();
    drop(first);
    assert_eq!(second.checkpoint(), Ok(()));
    assert_aggregate_covers(aggregate, second_claim);

    drop(second_backing);
    assert_aggregate_covers(aggregate, second_claim);
    second.retired_after_owned_drop();
    drop(second);
    assert_aggregate_covers(aggregate, Live::default());

    let after = aggregate.snapshot();
    assert!(!after.accounting_fault);
    // These storage-only operations emit no spending event. Concurrent genuine
    // operations may add spending; none of their original spending is refunded.
    for (before, after) in spent_values(before.spent)
        .into_iter()
        .zip(spent_values(after.spent))
    {
        assert!(after >= before);
    }
    // Numeric spending columns follow spent_values. This observation permits a
    // separately serialized unit run to record its exact baseline; it grants no
    // source, allocator, task-join or native physical qualification.
    println!(
        "storage-unit observation: before_bytes={} before_tasks={} before_spent={} paid_bytes={} paid_tasks={} paid_spent={} after_bytes={} after_tasks={} after_spent={}",
        before.live.bytes,
        before.live.tasks,
        spending_numbers(before.spent),
        paid.live.bytes,
        paid.live.tasks,
        spending_numbers(paid.spent),
        after.live.bytes,
        after.live.tasks,
        spending_numbers(after.spent),
    );
}

#[test]
fn persistent_control_marks_ipc_subset_without_double_counting_or_new_allowance() {
    let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
    let aggregate = HdfsAggregate::global();
    let layout = Layout::new::<[u8; 4096]>();
    assert!(matches!(
        aggregate.reserve_persistent_control_owned(layout, layout.size() + 1),
        Err(BudgetFailure::Limit)
    ));
    let mut payment = aggregate
        .reserve_persistent_control_owned(layout, 3072)
        .expect("same original byte and IPC axes before control backing");
    let backing = std::hint::black_box(Box::new([0u8; 4096]));
    assert_eq!(
        payment.claim(),
        Live {
            bytes: 4096,
            ipc_bytes: 3072,
            ..Live::default()
        }
    );
    assert_eq!(payment.checkpoint(), Ok(()));
    assert_aggregate_covers(aggregate, payment.claim());
    // This is ordinary ledger/source-backing coverage, not a native send or
    // ControlRetired proof. Destroy the actual allocated backing first.
    drop(backing);
    assert_eq!(payment.checkpoint(), Ok(()));
    payment.retired_after_owned_drop();
    drop(payment);
    assert!(!aggregate.snapshot().accounting_fault);
}
