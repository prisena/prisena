// Real original-paid Node/JobStore mechanism only. Fixture record children are
// ordinary test-owned values; this does not qualify native admission or rows.
std::thread_local! {
    static STORE_NODE_BYTES:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
    static STORE_NODE_CREDITS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
}
struct StoreCreditWatch;
impl Drop for StoreCreditWatch {
    fn drop(&mut self) {
        crate::hdfs_bootstrap::set_subloan_credit_observer(None);
    }
}
fn observe_store_node_credit(live: usize, ipc: usize) {
    if ipc == 16 && STORE_NODE_BYTES.with(|n| n.get()) == live {
        assert!(
            crate::hdfs_execution::tests::sender_deallocation::both_freed(),
            "actual original Node System.free precedes its exact node fee"
        );
        STORE_NODE_CREDITS.with(|n| n.set(n.get() + 1));
    }
}
#[test]
fn actual_native_job_store_keeps_same_paid_node_merges_order_and_frees_before_node_credit() {
    let info = crate::hdfs_execution::tests::info();
    let (fd, frame) = crate::source_metadata::tests::pregrant_fixture();
    let predecoded = crate::source_metadata::Plan::predecode(
        fd,
        frame,
        &info.worker_epoch,
        crate::source_metadata::tests::compiled_predecode,
        CancellationToken::new(),
        CancellationToken::new(),
    )
    .unwrap();
    let handle = predecoded.original();
    let mut store = native_store::JobStore::default();
    store.native_prejobs.insert(predecoded).unwrap();
    let address = store
        .native_prejobs
        .test_node_address(&frame.ticket)
        .unwrap();
    let layout = store.native_prejobs.test_node_layout();
    let prepared = store
        .native_prejobs
        .claim_for_submit(std::str::from_utf8(&frame.ticket).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!(
        store.native_prejobs.test_node_address(&frame.ticket),
        Some(address),
        "claim cannot unlink/free Node"
    );
    // SAME already-created real scope; never call bootstrap_scope again.
    let scope = prepared.bootstrap.clone();
    let admitted = prepared
        .bind(
            &info.source_reference,
            &info.window,
            &info.worker_epoch,
            "fixture.open",
            crate::hdfs_execution::tests::profile(),
            "job-2",
        )
        .unwrap();
    let crate::source_metadata::AdmittedPlan {
        plan,
        execution,
        cancellation_control,
        native_events,
    } = admitted;
    let (event, mut keeper) = native_events.unwrap().into_owners();
    let mut record = widest_result_record(WidestResult::Generation);
    record.id = "job-2".into();
    record.class = ScheduleClass::Open;
    record.source_reference = Some(info.source_reference.clone());
    record.process_epoch = info.worker_epoch.clone();
    record.reader = Some(crate::reader_job::ReaderJob {
        retirement_group: 0,
        plan: Some(plan),
        execution,
        gate: None,
        native_events: Some(event.clone()),
        readiness: None,
        readiness_payment: None,
    });
    store.insert("job-2".into(), record).unwrap();
    assert_eq!(
        store.test_ordinary_len(),
        0,
        "native accepted record never allocates/inserts a BTree node"
    );
    assert_eq!(
        store.native_prejobs.test_node_address(&frame.ticket),
        Some(address),
        "accepted uses SAME Box"
    );
    for id in ["job-1", "job-3"] {
        let mut ordinary = widest_result_record(WidestResult::Generation);
        ordinary.id = id.into();
        store.insert(id.into(), ordinary).unwrap();
    }
    assert_eq!(
        store.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
        ["job-1", "job-2", "job-3"]
    );
    for record in store.values_mut() {
        record.owner_released = true;
    }
    assert!(store.values().all(|record| record.owner_released));
    let parent = handle.usage().bootstrap_values_bytes;
    let before = scope.observed_source_subloans().0;
    STORE_NODE_BYTES.with(|n| n.set(layout.size()));
    STORE_NODE_CREDITS.with(|n| n.set(0));
    let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(address, address);
    crate::hdfs_bootstrap::set_subloan_credit_observer(Some(observe_store_node_credit));
    let _credit_watch = StoreCreditWatch;
    let record = store.remove("job-2").unwrap();
    crate::hdfs_bootstrap::set_subloan_credit_observer(None);
    assert_eq!(STORE_NODE_CREDITS.with(|n| n.get()), 1);
    assert_eq!(scope.observed_source_subloans().0, before - layout.size());
    assert_eq!(
        record.id, "job-2",
        "actual record moved out and remains alive after Node free"
    );
    assert!(store.get("job-2").is_none());
    assert_eq!(store.test_ordinary_len(), 2);
    assert_eq!(
        handle.usage().bootstrap_values_bytes,
        parent,
        "Node subcredit never returns prior parent escrow"
    );
    drop(record);
    drop(cancellation_control);
    drop(scope);
    event.close_if_never_started();
    drop(event);
    assert_eq!(
        handle.usage().bootstrap_values_bytes,
        parent,
        "outside canonical keeper still owns prior parent"
    );
    assert!(keeper.try_retire());
    assert_eq!(handle.usage().bootstrap_values_bytes, 0);
    assert!(!handle.usage().fault);
}
