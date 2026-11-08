//! Pure financial mechanism. The receipt fixtures assert no native physical
//! facts; production receipt construction remains sealed in the source bridge.
use super::*;
use crate::connection_registry::hdfs_access::tests::TEST_LOCK;

fn install(original: &OperationAccount) {
    original
        .install_native_job_event_future(NativeJobEventFuturePlan {
            capacity: Layout::from_size_align(4096, 1).unwrap(),
            ipc_bytes: 2048,
        })
        .unwrap();
}
fn original() -> OperationAccount {
    HdfsAggregate::global()
        .begin_host_operation(Instant::now() + Duration::from_secs(15))
        .unwrap()
}
fn event_gone(original: &OperationAccount) {
    original
        .native_job_event_controls_gone(crate::host::native_job_event_accounting_test_receipt());
}
fn raw_gone(original: &OperationAccount) {
    original.native_job_channel_controls_gone(crate::host::native_job_channel_accounting_test_receipt());
}

#[test]
fn unregistered_potential_raw_storage_retires_with_event_without_faking_a_raw_receipt() {
    let _serial = TEST_LOCK.blocking_lock();
    let original = original();
    let baseline = original.snapshot().live;
    install(&original);
    assert!(matches!(
        original.reserve_native_job_channel_future(Layout::new::<u64>(), 0),
        Err(BudgetFailure::Closed)
    ));
    event_gone(&original);
    assert_eq!(original.snapshot().live, baseline);
    assert!(original.register_native_job_channel_future().is_err());
    assert!(!original.snapshot().accounting_fault);
}

#[test]
fn registration_is_once_current_and_never_adds_a_parent_or_reopens_after_close() {
    let _serial = TEST_LOCK.blocking_lock();
    let original = original();
    install(&original);
    let held = original.snapshot().live;
    original.register_native_job_channel_future().unwrap();
    assert_eq!(original.snapshot().live, held);
    assert!(original.register_native_job_channel_future().is_err());
    assert_eq!(original.snapshot().live, held);
    original.close_admission();
    assert!(original.register_native_job_channel_future().is_err());
    raw_gone(&original);
    event_gone(&original);
    assert!(!original.snapshot().accounting_fault);
    let closed = super::raw_domain_tests::original();
    let baseline = closed.snapshot().live;
    install(&closed);
    closed.close_admission();
    assert!(closed.register_native_job_channel_future().is_err());
    event_gone(&closed);
    assert_eq!(closed.snapshot().live, baseline);
}

#[test]
fn registered_raw_uses_same_root_parent_after_event_close_and_waits_for_both_facts_and_last_loan() {
    let _serial = TEST_LOCK.blocking_lock();
    let aggregate = HdfsAggregate::global();
    let root = aggregate.begin_root().unwrap();
    let original = aggregate
        .begin_discovery_operation(&root, Instant::now() + Duration::from_secs(15))
        .unwrap();
    let foreign = super::raw_domain_tests::original();
    let baseline = original.snapshot().live;
    install(&original);
    let held = original.snapshot().live;
    original.register_native_job_channel_future().unwrap();
    let event = original
        .reserve_native_job_event_future(Layout::new::<[u8; 64]>(), 64)
        .unwrap();
    original.close_admission();
    event_gone(&original);
    assert!(
        original
            .reserve_native_job_event_future(Layout::new::<u8>(), 0)
            .is_err()
    );
    let raw = original
        .reserve_native_job_channel_future(Layout::new::<[u8; 128]>(), 128)
        .unwrap();
    assert!(raw.belongs_to(&original));
    assert!(!raw.belongs_to(&foreign));
    assert!(
        foreign
            .reserve_native_job_channel_future(Layout::new::<u8>(), 0)
            .is_err()
    );
    assert_eq!(
        original.snapshot().live,
        held,
        "raw borrowing uses existing held parent, no new credit"
    );
    drop(event);
    assert_eq!(original.snapshot().live, held);
    raw_gone(&original);
    assert_eq!(
        original.snapshot().live,
        held,
        "real raw controls alone do not release remaining raw loan"
    );
    assert!(
        original
            .reserve_native_job_channel_future(Layout::new::<u8>(), 0)
            .is_err()
    );
    drop(raw);
    assert_eq!(original.snapshot().live, baseline);
    assert!(!original.snapshot().accounting_fault);
}

#[test]
fn raw_retirement_never_refunds_live_event_controls() {
    let _serial = TEST_LOCK.blocking_lock();
    let original = original();
    let baseline = original.snapshot().live;
    install(&original);
    let held = original.snapshot().live;
    original.register_native_job_channel_future().unwrap();
    raw_gone(&original);
    assert_eq!(original.snapshot().live, held);
    original.close_admission();
    let event = original
        .reserve_native_job_event_future(Layout::new::<[u8; 32]>(), 32)
        .unwrap();
    event_gone(&original);
    assert_eq!(original.snapshot().live, held);
    drop(event);
    assert_eq!(original.snapshot().live, baseline);
}

#[test]
fn unknown_or_duplicate_raw_receipt_faults_and_retains_whole_parent_in_fresh_process() {
    const KEY: &str = "PRISENA_RAW_DOMAIN_FAULT_MECHANISM";
    let case = std::env::var(KEY).ok();
    if let Some(case) = case {
        let _serial = TEST_LOCK.blocking_lock();
        let original = original();
        install(&original);
        let held = original.snapshot().live;
        if case == "duplicate" {
            original.register_native_job_channel_future().unwrap();
            raw_gone(&original);
        }
        raw_gone(&original);
        assert!(original.snapshot().accounting_fault);
        assert_eq!(original.snapshot().live, held);
        assert!(matches!(
            original.reserve_native_job_event_future(Layout::new::<u8>(), 0),
            Err(BudgetFailure::Accounting)
        ));
        return;
    }
    let test = "hdfs_account::native_job_event_future::raw_domain_tests::unknown_or_duplicate_raw_receipt_faults_and_retains_whole_parent_in_fresh_process";
    for case in ["unknown", "duplicate"] {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--test-threads=1"])
            .env(KEY, case)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{case}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
    }
}
