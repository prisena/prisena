//! Actual generic SDK consuming code with a genuinely validated Reading
//! original and real original-paid Node/Arc/model/admission. The private test
//! node constructor is a component boundary, not a source/publication fixture.
use super::*;
use prisena_format_worker_runtime::{
    NativeHdfsBaseOwner, NativeHdfsBaseRoot, NativeHdfsBaseTracker, NativeHdfsReadingTestOriginal,
    NativeHdfsSessionReleaseError as Error,
};
use std::{
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering},
};
thread_local! {
    static EXPECT_ORIGINAL:Cell<usize>=const{Cell::new(0)};
    static CREDITS:Cell<usize>=const{Cell::new(0)};
}
fn before_credit(original: usize, _bytes: usize) {
    if EXPECT_ORIGINAL.with(Cell::get) == original {
        assert_eq!(
            crate::funding_test_alloc::system_parts_freed(),
            [true; 3],
            "actual Node, Arc shell and model must System-free before ANY own original value credit"
        );
        CREDITS.with(|value| value.set(value.get() + 1));
    }
}
struct CreditObserver;
impl CreditObserver {
    fn arm(original: &NativeHdfsReadingTestOriginal) -> Self {
        EXPECT_ORIGINAL.with(|value| value.set(original.original_identity()));
        CREDITS.with(|value| value.set(0));
        NativeHdfsReadingTestOriginal::set_value_credit_observer(Some(before_credit));
        Self
    }
}
impl Drop for CreditObserver {
    fn drop(&mut self) {
        NativeHdfsReadingTestOriginal::set_value_credit_observer(None);
        EXPECT_ORIGINAL.with(|value| value.set(0));
    }
}
struct Model {
    // Rust frees this exact Box before the following original constructor fee.
    bytes: Box<[u8; 32]>,
    payment: HdfsAllocationLoan,
    drops: Arc<AtomicUsize>,
}
impl Drop for Model {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::AcqRel);
    }
}
struct Root {
    tracker: NativeHdfsBaseTracker,
    store: HdfsSessionStore<Model>,
}
impl NativeHdfsBaseRoot for Root {
    fn native_hdfs_tracker(&self) -> &NativeHdfsBaseTracker {
        &self.tracker
    }
    fn native_hdfs_tracker_mut(&mut self) -> &mut NativeHdfsBaseTracker {
        &mut self.tracker
    }
    fn native_hdfs_components(
        &self,
        census: &mut NativeHdfsBaseCensus,
    ) -> Result<(), prisena_format_worker_runtime::HdfsExecutionError> {
        self.store.native_base_components(census)
    }
}
fn policy() -> AdapterReadPolicy {
    let p = prisena_format_plugin_contract::WorkerOpenReadPolicyV1::default();
    AdapterReadPolicy {
        session_retained_mib: p.session_retained_mib,
        process_retained_mib: p.process_retained_mib,
        process_sessions: p.process_sessions,
        open_deadline_seconds: p.open_deadline_seconds,
        evidence_window_rows: p.evidence_window_rows,
    }
}
struct AliasWake {
    root: std::sync::Weak<Root>,
    original: HdfsExecutionHandle,
    debt: usize,
    seen: AtomicUsize,
}
impl AliasWake {
    fn observe(&self) {
        let root = self.root.upgrade().unwrap();
        let state = root.store.state.lock().unwrap();
        assert_eq!(
            Arc::strong_count(state.head.as_ref().unwrap().value.0.as_ref().unwrap()),
            1,
            "wake must follow the REAL strong alias decrement"
        );
        let usage = self.original.usage();
        assert_eq!(usage.values_bytes, self.debt);
        assert!(
            !usage.producer_joined && !usage.never_started_retired,
            "a wake alone grants no work/source retirement fact"
        );
        self.seen.fetch_add(1, Ordering::AcqRel);
    }
}
impl std::task::Wake for AliasWake {
    fn wake(self: Arc<Self>) {
        self.observe();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.observe();
    }
}
/// Complete finite source quantities, read before the original is imported.
/// Every type below is the actual named constructor/owner used by this source.
fn sdk_source_layouts() -> ([Layout; 4], Layout) {
    let arc = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<Inner<Model>>())
        .unwrap()
        .0
        .pad_to_align();
    let owned = [
        Layout::new::<[u8; 32]>(),
        arc,
        Layout::new::<Node<Model>>(),
        SessionAdmission::hdfs_index_source_layout(),
    ];
    let mut working = Layout::new::<Model>();
    for part in [
        Layout::new::<Inner<Model>>(),
        Layout::new::<Node<Model>>(),
        Layout::new::<HdfsSessionAdmission>(),
        Layout::new::<Option<Box<Node<Model>>>>(),
        Layout::new::<HdfsUnpublishedSession<Model>>(),
        Layout::new::<HdfsSessionPublication<'static>>(),
        Layout::new::<[SessionId; 2]>(),
        owned[3],
        prisena_format_worker_runtime::hdfs_session_alias_drop_working_layout().unwrap(),
    ] {
        working = working.extend(part).unwrap().0.pad_to_align();
    }
    (owned, working)
}
/// Constructors and index admission are the actual source-paid components of
/// publish; only the application completion/publication boundary is excluded.
fn install_actual_paid_node(
    root: &Root,
    admission: &Arc<SessionAdmission>,
    base: &NativeHdfsBaseUse,
    original: &HdfsExecutionHandle,
    drops: Arc<AtomicUsize>,
) -> [(usize, Layout); 3] {
    let _constructor_work = original.reserve_working(sdk_source_layouts().1).unwrap();
    let model_payment = original
        .reserve_retained(Layout::new::<[u8; 32]>())
        .unwrap();
    let model = Model {
        bytes: Box::new([17; 32]),
        payment: model_payment,
        drops,
    };
    let model_pointer = model.bytes.as_ptr() as usize;
    assert!(model.payment.is_for_original(original));
    let arc_layout = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<Inner<Model>>())
        .unwrap()
        .0
        .pad_to_align();
    let arc_payment = original.reserve_retained(arc_layout).unwrap();
    let node_payment = original
        .reserve_retained(Layout::new::<Node<Model>>())
        .unwrap();
    let id = SessionId::parse("session-job-physical").unwrap();
    let window = SessionId::parse("window-physical").unwrap();
    let admission = admission
        .reserve_hdfs(
            original,
            base,
            id,
            (32 + arc_layout.size() + size_of::<Node<Model>>()) as u64,
            policy(),
        )
        .unwrap();
    let value = HdfsSession(Some(Arc::new(Inner {
        value: model,
        admission,
        payment: arc_payment,
    })));
    let offset = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<Inner<Model>>())
        .unwrap()
        .1;
    let arc_pointer = Arc::as_ptr(value.0.as_ref().unwrap()) as usize - offset;
    let node = Box::new(Node {
        next: None,
        id,
        window,
        value,
        payment: node_payment,
    });
    let node_pointer = (&*node as *const Node<Model>) as usize;
    let mut state = root.store.state.lock().unwrap();
    assert!(state.head.is_none());
    state.head = Some(node);
    root.store.initialized.store(true, Ordering::SeqCst);
    root.store.ever_published.store(true, Ordering::SeqCst);
    [
        (node_pointer, Layout::new::<Node<Model>>()),
        (arc_pointer, arc_layout),
        (model_pointer, Layout::new::<[u8; 32]>()),
    ]
}
#[test]
fn genuine_original_foreign_window_and_strong_weak_aliases_keep_same_paid_node_then_consuming_system_free_precedes_credit()
 {
    let admission_owner = NativeHdfsBaseOwner::new_non_hdfs(SessionAdmission::default()).unwrap();
    let admission = admission_owner.alias();
    let root_owner = NativeHdfsBaseOwner::new_non_hdfs(Root {
        tracker: NativeHdfsBaseTracker::default(),
        store: HdfsSessionStore::new(admission.clone()),
    })
    .unwrap();
    let root = root_owner.alias();
    // BEFORE original import, read the SAME actual two factory source quotes
    // used by adopt, plus actual SDK constructor/owner shapes and peak overlap.
    let bases = [
        admission.native_hdfs_source_layouts().unwrap(),
        root.native_hdfs_source_layouts().unwrap(),
    ];
    let (owned, working) = sdk_source_layouts();
    let original = NativeHdfsReadingTestOriginal::for_sdk_session_consuming_source(
        "job-physical",
        "window-physical",
        bases,
        owned,
        working,
    )
    .unwrap();
    let foreign = NativeHdfsReadingTestOriginal::for_sdk_session_consuming_source(
        "job-physical",
        "window-physical",
        bases,
        owned,
        working,
    )
    .unwrap();
    let handle = original.handle();
    // The old leaf family remains at its original 256 output-IPC/4096 format
    // limit. Its inadequate SAME original refuses before any base constructor.
    let leaf = NativeHdfsReadingTestOriginal::new("job-physical", "window-physical").unwrap();
    let (_, refused) = crate::funding_test_alloc::measure(|| {
        assert!(matches!(
            admission.adopt_current_native_base(&leaf.handle()),
            Err(prisena_format_worker_runtime::HdfsExecutionError::Capacity)
        ));
    });
    assert_eq!(refused.calls, 0);
    assert_eq!(refused.requested, 0);
    assert_eq!(leaf.handle().usage().values_bytes, 0);
    assert!(!leaf.handle().usage().fault);
    let admission_work = handle
        .reserve_working(bases[0].constructor_working)
        .unwrap();
    let admission_base = admission.adopt_current_native_base(&handle).unwrap();
    drop(admission_work);
    let root_work = handle
        .reserve_working(bases[1].constructor_working)
        .unwrap();
    let root_base = root.adopt_current_native_base(&handle).unwrap();
    drop(root_work);
    root_base
        .validate_mutex(&handle, &root.store.state)
        .unwrap();
    let base_debt = handle.usage().values_bytes;
    assert_eq!(
        base_debt,
        bases.iter().map(|part| part.retained.size()).sum::<usize>()
    );
    let drops = Arc::new(AtomicUsize::new(0));
    let parts =
        install_actual_paid_node(&root, &admission, &admission_base, &handle, drops.clone());
    let debt = handle.usage().values_bytes;
    assert!(debt > 0);
    let _watch = crate::funding_test_alloc::watch_system_parts(parts);
    assert_eq!(
        root.store
            .release_native_session("session-job-physical", &foreign.handle()),
        Err(Error::Identity)
    );
    assert_eq!(handle.usage().values_bytes, debt);
    {
        let mut state = root.store.state.lock().unwrap();
        let node = state.head.as_mut().unwrap();
        node.window = SessionId::parse("window-foreign").unwrap();
    }
    assert_eq!(
        root.store
            .release_native_session("session-job-physical", &handle),
        Err(Error::Identity)
    );
    root.store
        .state
        .lock()
        .unwrap()
        .head
        .as_mut()
        .unwrap()
        .window = SessionId::parse("window-physical").unwrap();
    let generation = admission.set_native_generation_for_test("session-job-physical", None);
    assert_eq!(
        root.store
            .release_native_session("session-job-physical", &handle),
        Err(Error::Invariant),
        "actual admission generation failure refuses before store unlink/model destruction"
    );
    assert!(root.store.state.lock().unwrap().head.is_some());
    assert_eq!(handle.usage().values_bytes, debt);
    assert_eq!(drops.load(Ordering::Acquire), 0);
    admission.set_native_generation_for_test("session-job-physical", Some(generation));
    let (alias, weak) = {
        let state = root.store.state.lock().unwrap();
        let value = &state.head.as_ref().unwrap().value;
        (value.clone(), Arc::downgrade(value.0.as_ref().unwrap()))
    };
    assert_eq!(
        root.store
            .release_native_session("session-job-physical", &handle),
        Err(Error::Busy)
    );
    assert_eq!(handle.usage().values_bytes, debt);
    assert_eq!(drops.load(Ordering::Acquire), 0);
    {
        let changed = original.changed_signal();
        let mut notified = std::pin::pin!(changed.notified());
        let observed = Arc::new(AliasWake {
            root: Arc::downgrade(&root),
            original: handle.clone(),
            debt,
            seen: AtomicUsize::new(0),
        });
        let waker = std::task::Waker::from(observed.clone());
        let mut cx = std::task::Context::from_waker(&waker);
        assert!(std::future::Future::poll(notified.as_mut(), &mut cx).is_pending());
        drop(alias);
        assert!(std::future::Future::poll(notified.as_mut(), &mut cx).is_ready());
        assert_eq!(observed.seen.load(Ordering::Acquire), 1);
        assert_eq!(
            handle.usage().values_bytes,
            debt,
            "2-to-1 strong alias drop only wakes, never returns a loan"
        );
    }
    assert_eq!(
        root.store
            .release_native_session("session-job-physical", &handle),
        Err(Error::Busy),
        "strong1 with live Weak is not physical Arc retirement"
    );
    assert_eq!(handle.usage().values_bytes, debt);
    assert_eq!(crate::funding_test_alloc::system_parts_freed(), [false; 3]);
    drop(weak);
    {
        let _credit = CreditObserver::arm(&original);
        assert_eq!(
            root.store
                .release_native_session("session-job-physical", &handle),
            Ok(())
        );
    }
    assert!(root.store.state.lock().unwrap().head.is_none());
    assert_eq!(crate::funding_test_alloc::system_parts_freed(), [true; 3]);
    assert_eq!(drops.load(Ordering::Acquire), 1);
    assert_eq!(handle.usage().values_bytes, base_debt);
    assert_eq!(
        CREDITS.with(Cell::get),
        4,
        "model, Arc, logical-admission index and Node each return their actual own fee only after physical free"
    );
    assert_eq!(
        root.store
            .release_native_session("session-job-physical", &handle),
        Err(Error::Unknown),
        "lookup absence cannot manufacture a second retirement receipt"
    );
    drop(root_base);
    drop(root);
    root_owner.into_retirement().retire_after_join().unwrap();
    drop(admission_base);
    drop(admission);
    admission_owner
        .into_retirement()
        .retire_after_join()
        .unwrap();
    assert_eq!(handle.usage().values_bytes, 0);
    assert!(!handle.usage().fault);
    original.stop();
    foreign.stop();
    leaf.stop();
}

#[test]
fn actual_native_sdk_publish_then_real_callback_join_keeps_control_lifetime_without_restoring_io_and_consumes_session()
 {
    let admission_owner = NativeHdfsBaseOwner::new_non_hdfs(SessionAdmission::default()).unwrap();
    let admission = admission_owner.alias();
    let root_owner = NativeHdfsBaseOwner::new_non_hdfs(Root {
        tracker: NativeHdfsBaseTracker::default(),
        store: HdfsSessionStore::new(admission.clone()),
    })
    .unwrap();
    let root = root_owner.alias();
    let bases = [
        admission.native_hdfs_source_layouts().unwrap(),
        root.native_hdfs_source_layouts().unwrap(),
    ];
    let (owned, sdk_work) = sdk_source_layouts();
    let range_work = NativeHdfsReadingTestOriginal::range_component_working_layout().unwrap();
    let working = sdk_work.extend(range_work).unwrap().0.pad_to_align();
    let drops = Arc::new(AtomicUsize::new(0));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let root_for_callback = root.clone();
    let admission_for_callback = admission.clone();
    let drops_for_callback = drops.clone();
    let (mut original, (fence, admission_base, root_base)) = runtime
        .block_on(NativeHdfsReadingTestOriginal::run_native_sdk_component(
            "job-published",
            "window-published",
            bases,
            owned,
            working,
            move |original| {
                let handle = original.handle();
                let fence = original.complete_through_range_component().unwrap();
                // True serial FD/ReaderDone/private receipt are complete. Source
                // objects below are the actual SDK constructors and commit path.
                let admission_work = handle
                    .reserve_working(bases[0].constructor_working)
                    .unwrap();
                let admission_base = admission_for_callback
                    .adopt_current_native_base(&handle)
                    .unwrap();
                drop(admission_work);
                let root_work = handle
                    .reserve_working(bases[1].constructor_working)
                    .unwrap();
                let root_base = root_for_callback
                    .adopt_current_native_base(&handle)
                    .unwrap();
                drop(root_work);
                let _working = handle.reserve_working(sdk_work).unwrap();
                let payment = handle.reserve_retained(Layout::new::<[u8; 32]>()).unwrap();
                let value = Model {
                    bytes: Box::new([23; 32]),
                    payment,
                    drops: drops_for_callback,
                };
                root_for_callback
                    .store
                    .publish(
                        HdfsSessionPublication {
                            execution: &handle,
                            completion: &fence,
                            native_base: &root_base,
                            admission_base: &admission_base,
                            session_id: "session-job-published",
                            window_id: "window-published",
                            retained_bytes: 32,
                            policy: policy(),
                        },
                        value,
                    )
                    .unwrap();
                (fence, admission_base, root_base)
            },
        ))
        .unwrap();
    let handle = original.handle();
    assert!(
        handle.usage().producer_joined,
        "recorded only by actual callback Join consumer"
    );
    assert!(
        original.retire_native_control(),
        "actual same native token/Notify/owner keeper consumed after Join"
    );
    assert!(
        handle.check_current().is_err(),
        "new I/O/account acquisition stays permanently closed after Join"
    );
    assert!(
        handle.reserve_retained(Layout::new::<u8>()).is_err(),
        "logical control lifetime cannot mint an old Open loan"
    );
    assert!(
        handle.validate_completion_fence(&fence).is_err(),
        "live I/O-token fence stays closed after token physical retirement"
    );
    assert!(
        original.joined_publication_valid(&fence),
        "separate real joined Published/source/correlation fence permits actual result publication"
    );
    assert!(
        original.native_control_live(),
        "valid Fetch/ACK controls may use prior control escrow after producer end"
    );
    assert_eq!(
        root.store
            .state
            .lock()
            .unwrap()
            .head
            .as_ref()
            .unwrap()
            .id
            .as_str(),
        "session-job-published"
    );
    original.stop();
    assert!(!original.native_control_live());
    assert!(!original.joined_publication_valid(&fence));
    assert_eq!(
        root.store
            .release_native_session("session-job-published", &handle),
        Ok(()),
        "actual consumed Session cleanup remains valid after source stop"
    );
    assert_eq!(drops.load(Ordering::Acquire), 1);
    assert!(root.store.state.lock().unwrap().head.is_none());
    drop(fence);
    drop(root_base);
    drop(root);
    root_owner.into_retirement().retire_after_join().unwrap();
    drop(admission_base);
    drop(admission);
    admission_owner
        .into_retirement()
        .retire_after_join()
        .unwrap();
    assert_eq!(handle.usage().values_bytes, 0);
    assert!(!handle.usage().fault);
    // This finite stage does not claim Host Reader process reap, raw same-Job
    // Fetch/ACK, Source8, application NativeAccepted or native qualification.
}
