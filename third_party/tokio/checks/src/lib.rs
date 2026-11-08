#![cfg(test)]
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, IpcCharge, ScopeRef,
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::{
        Arc,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};
static WANT_SIZE: AtomicUsize = AtomicUsize::new(0);
static WANT_ALIGN: AtomicUsize = AtomicUsize::new(0);
static TARGET: AtomicUsize = AtomicUsize::new(0);
static EXISTING_TASK: AtomicUsize = AtomicUsize::new(0);
static GEN: AtomicU64 = AtomicU64::new(1);
static FREED: AtomicU64 = AtomicU64::new(0);
static MPSC_LAYOUTS: [(AtomicUsize, AtomicUsize); 2] = [
    (AtomicUsize::new(0), AtomicUsize::new(0)),
    (AtomicUsize::new(0), AtomicUsize::new(0)),
];
static MPSC_POINTERS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
static MPSC_FREED: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
struct Observed;
// SAFETY: unchanged System allocator; token is captured before actual free and
// only that same generation can be reported after the real deallocation.
unsafe impl GlobalAlloc for Observed {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if l.size() == WANT_SIZE.load(Ordering::Acquire)
            && l.align() == WANT_ALIGN.load(Ordering::Acquire)
        {
            let _ = TARGET.compare_exchange(0, p as usize, Ordering::AcqRel, Ordering::Acquire);
        }
        for i in 0..2 {
            if l.size() == MPSC_LAYOUTS[i].0.load(Ordering::Acquire)
                && l.align() == MPSC_LAYOUTS[i].1.load(Ordering::Acquire)
            {
                let _ = MPSC_POINTERS[i].compare_exchange(
                    0,
                    p as usize,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            }
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let g = GEN.load(Ordering::Acquire);
        let observed = TARGET.load(Ordering::Acquire) == p as usize;
        let mpsc_observed = [
            MPSC_POINTERS[0].load(Ordering::Acquire) == p as usize,
            MPSC_POINTERS[1].load(Ordering::Acquire) == p as usize,
        ];
        unsafe { System.dealloc(p, l) };
        for i in 0..2 {
            if mpsc_observed[i] {
                MPSC_FREED[i].store(1, Ordering::Release);
            }
        }
        if observed {
            FREED.fetch_max(g, Ordering::AcqRel);
        }
    }
}
#[global_allocator]
static ALLOCATOR: Observed = Observed;
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());
struct State {
    live: AtomicUsize,
    calls: AtomicUsize,
    faults: AtomicUsize,
}
struct Paid {
    state: Arc<State>,
    bytes: usize,
    generation: u64,
}
// SAFETY: isolated finite source fixture, not an application payer/profile or
// source/native qualification. It validates actual allocator event ordering.
unsafe impl AllocationOwner for Paid {
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        fn unbox(value: Box<Paid>) -> Paid {
            *value
        }
        let Paid {
            state,
            bytes,
            generation,
        } = unbox(self);
        assert_eq!(
            FREED.load(Ordering::Acquire),
            generation,
            "original charge cannot retire before actual complete outer allocation free"
        );
        state.live.fetch_sub(bytes, Ordering::AcqRel);
    }
}
// SAFETY: component-only exact-source scope, never a production issuer. The
// charge owner records live before the tested source constructor executes.
unsafe impl AllocationScope for State {
    fn mark_source_fault(&self) -> Result<(), Error> {
        self.faults.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }
    fn reserve(&self, _actual: &[bytes::native_funding::RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        assert_eq!(
            request.total_ipc_bytes()?,
            0,
            "these control fixtures use explicit Control"
        );
        let total = request
            .actual
            .iter()
            .try_fold(0usize, |a, x| a.checked_add(x.layout.size()))
            .ok_or(Error::Capacity)?;
        let first = request.actual.first().ok_or(Error::Refused)?.layout;
        self.live.fetch_add(total, Ordering::AcqRel);
        self.calls.fetch_add(1, Ordering::AcqRel);
        WANT_SIZE.store(first.size(), Ordering::Release);
        WANT_ALIGN.store(first.align(), Ordering::Release);
        TARGET.store(EXISTING_TASK.swap(0, Ordering::AcqRel), Ordering::Release);
        FREED.store(0, Ordering::Release);
        // Move this SAME canonical source Arc into the actual charge owner.
        // No self-Weak/raw extraction or second scope allocation is needed.
        let state = self.clone();
        // SAFETY: original fixture debit is committed above, before this source's
        // actual native allocation; concrete owner Box is consumed before return.
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(Paid {
                state,
                bytes: total,
                generation: GEN.load(Ordering::Acquire),
            }))
        })
    }
}
fn scope() -> (Arc<State>, ScopeRef) {
    GEN.fetch_add(1, Ordering::AcqRel);
    WANT_SIZE.store(0, Ordering::Release);
    TARGET.store(0, Ordering::Release);
    FREED.store(0, Ordering::Release);
    let actual = Arc::new(State {
        live: AtomicUsize::new(0),
        calls: AtomicUsize::new(0),
        faults: AtomicUsize::new(0),
    });
    // SAFETY: isolated source/component fixture; concrete Arc is kept outside.
    let reference = unsafe { ScopeRef::from_prepaid_scope(actual.clone()) };
    (actual, reference)
}
#[test]
fn actual_native_oneshot_arc_frees_after_both_handles_before_its_original_charge() {
    let _serial = SERIAL.lock().unwrap();
    let (actual, scope) = scope();
    let (tx, rx) = tokio::sync::oneshot::channel_native::<u64>(&scope, IpcCharge::Control).unwrap();
    assert!(actual.live.load(Ordering::Acquire) > 0);
    assert_ne!(TARGET.load(Ordering::Acquire), 0);
    drop(tx);
    assert!(actual.live.load(Ordering::Acquire) > 0);
    drop(rx);
    assert_eq!(actual.live.load(Ordering::Acquire), 0);
    assert_eq!(actual.calls.load(Ordering::Acquire), 1);
}
#[test]
fn actual_boxed_future_keeps_original_fee_after_ready_until_outer_pin_box_destruction() {
    let _serial = SERIAL.lock().unwrap();
    let (actual, scope) = scope();
    let body = [5u8; 128];
    let future = async move {
        std::hint::black_box(body);
        17u64
    };
    let mut future =
        tokio::native_current_funding::NativeBoxFuture::try_new(future, &scope, IpcCharge::Control)
            .unwrap();
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    assert!(matches!(
        std::future::Future::poll(std::pin::Pin::new(&mut future), &mut cx),
        std::task::Poll::Ready(17)
    ));
    assert!(actual.live.load(Ordering::Acquire) > 0);
    drop(future);
    assert_eq!(actual.live.load(Ordering::Acquire), 0);
}
#[test]
fn actual_last_task_waker_outlives_ready_join_before_task_cell_original_credit() {
    let _serial = SERIAL.lock().unwrap();
    let (actual, scope) = scope();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let kept = Arc::new(std::sync::Mutex::new(None));
    let captured = kept.clone();
    runtime.block_on(async move {
        let task = tokio::spawn(async move {
            // Actual Tokio source RawWaker data is its live Header at offset
            // zero in Cell<T,S>; capture that real source pointer before adopt,
            // not an allocation selected by coincidental layout or task ID.
            let header =
                std::future::poll_fn(|cx| std::task::Poll::Ready(cx.waker().data() as usize)).await;
            EXISTING_TASK.store(header, Ordering::Release);
            // SAFETY: this actual task was created ordinary/non-native, and this
            // is its first native-owned use in the isolated selected-source test.
            unsafe {
                tokio::native_current_funding::adopt_current_task(&scope, IpcCharge::Control)
            }
            .unwrap();
            std::future::poll_fn(|cx| {
                *captured.lock().unwrap() = Some(cx.waker().clone());
                std::task::Poll::Ready(())
            })
            .await;
        });
        task.await.unwrap();
    });
    assert!(
        actual.live.load(Ordering::Acquire) > 0,
        "TaskEnded/ready JoinHandle is not task Cell free"
    );
    drop(kept.lock().unwrap().take());
    assert_eq!(actual.live.load(Ordering::Acquire), 0);
}

struct MpscState {
    live: AtomicUsize,
    refuse: AtomicUsize,
}
struct MpscPaid {
    state: Arc<MpscState>,
    total: usize,
    family: usize,
}
unsafe impl AllocationOwner for MpscPaid {
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        fn unbox(value: Box<MpscPaid>) -> MpscPaid {
            *value
        }
        let value = unbox(self);
        assert_eq!(
            MPSC_FREED[value.family].load(Ordering::Acquire),
            1,
            "charge before actual original Chan Arc/Block Box free"
        );
        value.state.live.fetch_sub(value.total, Ordering::AcqRel);
    }
}
unsafe impl AllocationScope for MpscState {
    fn reserve(&self, _: &[bytes::native_funding::RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        if self.refuse.load(Ordering::Acquire) != 0 {
            return Err(Error::Refused);
        }
        if request.total_ipc_bytes()? != 0 {
            return Err(Error::InvalidRequest);
        }
        assert!(tokio::sync::mpsc::Sender::<u64>::matches_native_requested_layouts(request.actual));
        let families = tokio::sync::mpsc::Sender::<u64>::native_requested_layouts()?;
        let family = usize::from(request.actual[0].layout == families[1][0].layout);
        let total = request
            .actual
            .iter()
            .map(|r| r.layout.size())
            .sum::<usize>();
        self.live.fetch_add(total, Ordering::AcqRel);
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(MpscPaid {
                state: self,
                total,
                family,
            }))
        })
    }
}
#[test]
fn actual_mpsc_original_blocks_and_arc_outlive_receive_and_last_logical_weak_sender() {
    let _serial = SERIAL.lock().unwrap();
    let layouts = tokio::sync::mpsc::Sender::<u64>::native_requested_layouts().unwrap();
    for i in 0..2 {
        MPSC_LAYOUTS[i]
            .0
            .store(layouts[i][0].layout.size(), Ordering::Release);
        MPSC_LAYOUTS[i]
            .1
            .store(layouts[i][0].layout.align(), Ordering::Release);
        MPSC_POINTERS[i].store(0, Ordering::Release);
        MPSC_FREED[i].store(0, Ordering::Release);
    }
    let (tx, mut rx) = tokio::sync::mpsc::channel::<u64>(2);
    assert!(MPSC_POINTERS.iter().all(|p| p.load(Ordering::Acquire) != 0));
    let weak = tx.downgrade();
    let actual = Arc::new(MpscState {
        live: AtomicUsize::new(0),
        refuse: AtomicUsize::new(0),
    });
    let scope = unsafe { ScopeRef::from_prepaid_scope(actual.clone()) };
    unsafe { tx.try_send_native(17, &scope, IpcCharge::Control) }.unwrap();
    assert_eq!(rx.try_recv().unwrap(), 17);
    assert!(actual.live.load(Ordering::Acquire) > 0);
    drop(tx);
    drop(rx);
    assert!(
        actual.live.load(Ordering::Acquire) > 0,
        "logical WeakSender holds actual source Arc strong reference"
    );
    drop(weak);
    assert_eq!(actual.live.load(Ordering::Acquire), 0);
    for l in &MPSC_LAYOUTS {
        l.0.store(0, Ordering::Release);
    }
}
#[test]
fn actual_mpsc_quota_refusal_before_tail_claim_preserves_capacity_and_fifo() {
    let _serial = SERIAL.lock().unwrap();
    let actual = Arc::new(MpscState {
        live: AtomicUsize::new(0),
        refuse: AtomicUsize::new(1),
    });
    let scope = unsafe { ScopeRef::from_prepaid_scope(actual.clone()) };
    let (tx, mut rx) = tokio::sync::mpsc::channel::<u64>(1);
    assert!(matches!(
        unsafe { tx.try_send_native(19, &scope, IpcCharge::Control) },
        Err(tokio::native_current_funding::NativeTrySendError::Funding(
            Error::Refused,
            19
        ))
    ));
    tx.try_send(23).unwrap();
    assert_eq!(rx.try_recv().unwrap(), 23);
    assert_eq!(actual.live.load(Ordering::Acquire), 0);
}

// Finite isolated pointer-queue fixtures. These are neither an application
// issuer nor an independently selected production connection profile.
struct PointerState {
    live: AtomicUsize,
    calls: AtomicUsize,
    blocks: AtomicUsize,
    refuse: AtomicUsize,
}
struct PointerPaid {
    state: Arc<PointerState>,
    total: usize,
    family: usize,
    physical_observed: bool,
}
// SAFETY: finite test-only original debit. The actual observed source shell is
// required physically freed before its first corresponding owner returns
// credit. Later blocks retain the same real source finalizer, without claiming
// this two-pointer allocator probe watches every growth generation.
unsafe impl AllocationOwner for PointerPaid {
    fn destroy(self: Box<Self>) {
        #[allow(clippy::boxed_local)]
        fn unbox(value: Box<PointerPaid>) -> PointerPaid {
            *value
        }
        let value = unbox(self);
        if value.physical_observed {
            assert_eq!(MPSC_FREED[value.family].load(Ordering::Acquire), 1);
        }
        value.state.live.fetch_sub(value.total, Ordering::AcqRel);
    }
}
// SAFETY: fixture only; validates the exact non-generic source families and
// explicit zero IPC. Genuine application provenance remains unavailable.
unsafe impl AllocationScope for PointerState {
    fn reserve(&self, _: &[bytes::native_funding::RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        use tokio::sync::mpsc::NativeMessagePtr;
        if self.refuse.load(Ordering::Acquire) != 0 {
            return Err(Error::Refused);
        }
        if request.total_ipc_bytes()? != 0
            || !(NativeMessagePtr::matches_connection_control_layouts(request.actual)
                || NativeMessagePtr::matches_unbounded_connection_control_layouts(request.actual))
        {
            return Err(Error::InvalidRequest);
        }
        let families = NativeMessagePtr::connection_control_requested_layouts()?;
        let family = usize::from(request.actual[0].layout == families[1][0].layout);
        let total = request.actual.iter().map(|x| x.layout.size()).sum();
        self.live.fetch_add(total, Ordering::AcqRel);
        self.calls.fetch_add(1, Ordering::AcqRel);
        let previous_blocks = self.blocks.fetch_add(family, Ordering::AcqRel);
        let physical_observed = family == 0 || previous_blocks == 0;
        // SAFETY: this same fixture debit is already held before the source
        // constructs its invoice/new Block; owner consumes its actual Box first.
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(PointerPaid {
                state: self,
                total,
                family,
                physical_observed,
            }))
        })
    }
}
struct PointerMessage {
    number: usize,
    destroyed: Arc<AtomicUsize>,
}
fn pointer_message(
    number: usize,
    destroyed: &Arc<AtomicUsize>,
) -> tokio::sync::mpsc::NativeMessagePtr {
    unsafe fn destroy(pointer: std::ptr::NonNull<()>) {
        // SAFETY: the sole source constructor below transfers this actual Box;
        // source extraction retains its concrete type and cannot clone custody.
        let value = unsafe { Box::from_raw(pointer.cast::<PointerMessage>().as_ptr()) };
        value.destroyed.fetch_add(1, Ordering::AcqRel);
        drop(value);
    }
    let boxed = Box::new(PointerMessage {
        number,
        destroyed: destroyed.clone(),
    });
    let pointer = std::ptr::NonNull::new(Box::into_raw(boxed)).unwrap().cast();
    // SAFETY: finite ordinary fixture Box is Send and destroy consumes exactly
    // it. No real current money or native source qualification is advertised.
    unsafe { tokio::sync::mpsc::NativeMessagePtr::from_source_raw(pointer, destroy) }
}
fn pointer_number(pointer: &tokio::sync::mpsc::NativeMessagePtr) -> usize {
    // SAFETY: fixture knows the same PointerMessage type and borrows its live
    // Box only until this affine link drops; it never clones/destroys custody.
    unsafe {
        pointer
            .as_source_raw()
            .cast::<PointerMessage>()
            .as_ref()
            .number
    }
}
fn pointer_fixture() -> (
    Arc<PointerState>,
    bytes::native_funding::ConnectionControlScopeRef,
) {
    let state = Arc::new(PointerState {
        live: AtomicUsize::new(0),
        calls: AtomicUsize::new(0),
        blocks: AtomicUsize::new(0),
        refuse: AtomicUsize::new(0),
    });
    // SAFETY: isolated exact source-layout fixture, not an application issuer.
    let scope = unsafe { ScopeRef::from_prepaid_scope(state.clone()) };
    // SAFETY: fixture structural scope accepts only the exact pointer families;
    // this supplies no production identity, profile or Worker currency.
    let base =
        unsafe { bytes::native_funding::ConnectionControlScopeRef::from_prepaid_scope(scope) };
    (state, base)
}
fn watch_pointer_queue() {
    let families =
        tokio::sync::mpsc::NativeMessagePtr::connection_control_requested_layouts().unwrap();
    for (index, family) in families.iter().enumerate() {
        MPSC_LAYOUTS[index]
            .0
            .store(family[0].layout.size(), Ordering::Release);
        MPSC_LAYOUTS[index]
            .1
            .store(family[0].layout.align(), Ordering::Release);
        MPSC_POINTERS[index].store(0, Ordering::Release);
        MPSC_FREED[index].store(0, Ordering::Release);
    }
}
fn stop_pointer_watch() {
    for layout in &MPSC_LAYOUTS {
        layout.0.store(0, Ordering::Release);
    }
}
#[test]
fn actual_pointer_base_all_warm_blocks_fifo_and_final_weak_shell() {
    let _serial = SERIAL.lock().unwrap();
    watch_pointer_queue();
    let (tx, mut rx) = tokio::sync::mpsc::channel(128);
    let weak = tx.downgrade();
    let destroyed = Arc::new(AtomicUsize::new(0));
    // Populate multiple REAL blocks before structural adoption. Payload remains
    // separately boxed, not inline generic T/F storage selected by base money.
    for n in 0..96 {
        tx.try_send(pointer_message(n, &destroyed)).unwrap();
    }
    let (state, base) = pointer_fixture();
    tx.try_adopt_connection_base(&base).unwrap();
    rx.try_adopt_connection_base(&base).unwrap();
    assert!(
        state.blocks.load(Ordering::Acquire) >= 3,
        "must adopt earlier blocks, not just tail"
    );
    for n in 0..96 {
        let value = rx.try_recv().unwrap();
        assert_eq!(pointer_number(&value), n);
        drop(value);
    }
    for n in 96..256 {
        let permit = tx.clone().try_reserve_owned().unwrap();
        let sent = permit
            .send_native(pointer_message(n, &destroyed), &base)
            .unwrap();
        drop(sent);
        let value = rx.try_recv().unwrap();
        assert_eq!(pointer_number(&value), n);
        drop(value);
    }
    assert_eq!(destroyed.load(Ordering::Acquire), 256);
    drop(tx);
    drop(rx);
    assert!(
        state.live.load(Ordering::Acquire) > 0,
        "actual WeakSender shell remains live"
    );
    drop(weak);
    assert_eq!(state.live.load(Ordering::Acquire), 0);
    stop_pointer_watch();
}
#[test]
fn actual_pointer_base_growth_refusal_returns_same_reserved_permit_and_value() {
    let _serial = SERIAL.lock().unwrap();
    watch_pointer_queue();
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    let (state, base) = pointer_fixture();
    tx.try_adopt_connection_base(&base).unwrap();
    let destroyed = Arc::new(AtomicUsize::new(0));
    // At the last slot of the real first block, the SAME next-close slot must
    // be prepaid before tail claim. No hidden ordinary grow occurs on refusal.
    let slots = if cfg!(target_pointer_width = "64") {
        32
    } else {
        16
    };
    for n in 0..slots - 1 {
        let sent = tx
            .clone()
            .try_reserve_owned()
            .unwrap()
            .send_native(pointer_message(n, &destroyed), &base)
            .unwrap();
        drop(sent);
        drop(rx.try_recv().unwrap());
    }
    state.refuse.store(1, Ordering::Release);
    let permit = tx.clone().try_reserve_owned().unwrap();
    let value = pointer_message(777, &destroyed);
    // SAFETY: same fixture concrete Box borrow for identity comparison only.
    let original = unsafe { value.as_source_raw() };
    let (error, permit, value) = permit.send_native(value, &base).unwrap_err();
    assert_eq!(error, Error::Refused);
    assert_eq!(tx.capacity(), 0, "refusal must retain SAME reserved permit");
    // SAFETY: the returned affine value still owns the same known fixture Box.
    assert_eq!(unsafe { value.as_source_raw() }, original);
    assert!(rx.try_recv().is_err(), "refusal must not claim a tail slot");
    state.refuse.store(0, Ordering::Release);
    drop(permit.send_native(value, &base).unwrap());
    let got = rx.try_recv().unwrap();
    assert_eq!(pointer_number(&got), 777);
    drop(got);
    assert_eq!(tx.capacity(), 1);
    drop(tx);
    drop(rx);
    assert_eq!(state.live.load(Ordering::Acquire), 0);
    stop_pointer_watch();
}
#[test]
fn actual_pointer_base_foreign_scope_and_old_current_invoice_are_refused() {
    let _serial = SERIAL.lock().unwrap();
    watch_pointer_queue();
    let (tx, mut rx) = tokio::sync::mpsc::channel(2);
    let (state, base) = pointer_fixture();
    tx.try_adopt_connection_base(&base).unwrap();
    let (foreign, other) = pointer_fixture();
    assert_eq!(
        tx.try_adopt_connection_base(&other),
        Err(Error::ScopeMismatch)
    );
    assert_eq!(foreign.calls.load(Ordering::Acquire), 0);
    let destroyed = Arc::new(AtomicUsize::new(0));
    let permit = tx.clone().try_reserve_owned().unwrap();
    let (_, permit, value) = permit
        .send_native(pointer_message(41, &destroyed), &other)
        .unwrap_err();
    assert_eq!(tx.capacity(), 1);
    drop(permit.send_native(value, &base).unwrap());
    drop(rx.try_recv().unwrap());
    drop(tx);
    drop(rx);
    assert_eq!(state.live.load(Ordering::Acquire), 0);
    // A prior current invoice on the actual SAME pointer channel cannot be
    // silently replaced by a new structural base, even if its layout matches.
    watch_pointer_queue();
    let (tx, mut rx) = tokio::sync::mpsc::channel(2);
    let (current_state, current) = pointer_fixture();
    // SAFETY: fixture source proves original ordinary queue and exact pointer
    // control classification; this deliberately models prior current custody.
    let current_scope = unsafe { current.as_source_scope() };
    // SAFETY: the finite fixture boxed message has ordinary origin and same
    // exact current scope; this path intentionally runs before any base adopts.
    unsafe {
        tx.try_send_native(
            pointer_message(42, &destroyed),
            current_scope,
            IpcCharge::Control,
        )
    }
    .unwrap();
    let (new_state, new_base) = pointer_fixture();
    assert_eq!(
        tx.try_adopt_connection_base(&new_base),
        Err(Error::ScopeMismatch)
    );
    assert_eq!(new_state.calls.load(Ordering::Acquire), 0);
    drop(rx.try_recv().unwrap());
    drop(tx);
    drop(rx);
    assert_eq!(current_state.live.load(Ordering::Acquire), 0);
    stop_pointer_watch();
}

fn exercise_actual_send_task_origin(panic_after_release: bool) {
    let _serial = SERIAL.lock().unwrap();
    let (original, scope) = scope();
    let generation = GEN.load(Ordering::Acquire);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (publish, receive) = tokio::sync::oneshot::channel();
        let (release, held) = tokio::sync::oneshot::channel();
        // This is the EXACT default TokioExecutor source Future shape; unlike
        // an arbitrary inline F it contains a pointer to separately owned work.
        let boxed: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'static>> =
            Box::pin(async move {
                std::future::poll_fn(|cx| {
                    // Same actual source waker vtable used by the existing original
                    // task test: test-only allocator address observation, never a
                    // public identity, source qualifier, payer or pointer export.
                    EXISTING_TASK.store(cx.waker().data() as usize, Ordering::Release);
                    std::task::Poll::Ready(())
                })
                .await;
                // SAFETY: exact test source Future is explicitly boxed Send and its
                // output is unit. This is NOT a native application issuer/profile.
                let origin =
                    unsafe { tokio::native_current_funding::capture_current_send_task_origin() }
                        .unwrap();
                publish.send(origin).unwrap();
                held.await.unwrap();
                assert!(
                    !panic_after_release,
                    "intentional source task panic after publication"
                );
            });
        let task = tokio::spawn(boxed);
        let origin = receive.await.unwrap();
        let actual = origin.requested_layouts();
        let complete_original_bytes = actual.iter().map(|part| part.layout.size()).sum::<usize>();
        assert!(
            tokio::native_current_funding::unit_pointer_task_requested_layouts()
                .iter()
                .any(|family| {
                    actual
                        .iter()
                        .zip(family)
                        .all(|(a, b)| a.role == b.role && a.layout == b.layout)
                })
        );
        assert!(!origin.check_original(&scope).unwrap());
        let fee = scope
            .reserve_request(AllocationRequest {
                actual: &actual,
                ipc: IpcCharge::Control,
            })
            .unwrap();
        // SAFETY: finite component fixture prepaid this ACTUAL retained task
        // Cell/invoice; no extra driver Box, application base or native profile
        // is advertised. Real source deallocator controls its original credit.
        unsafe { origin.attach_prepaid_owner(&scope, fee) }.unwrap();
        assert!(origin.check_original(&scope).unwrap());
        let alias = origin.clone();
        assert!(origin.is_same_task(&alias));
        let foreign_state = Arc::new(State {
            live: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
            faults: AtomicUsize::new(0),
        });
        // SAFETY: distinct finite no-credit component scope, not native authority.
        let foreign = unsafe { ScopeRef::from_prepaid_scope(foreign_state) };
        assert_eq!(
            origin.check_original(&foreign),
            Err(Error::ScopeMismatch),
            "no current/foreign refinancing"
        );
        release.send(()).unwrap();
        let outcome = task.await;
        assert_eq!(outcome.is_err(), panic_after_release);
        assert_eq!(original.faults.load(Ordering::Acquire) > 0, panic_after_release,
            "owning poll panic faults the SAME original before join returns and before either late source alias frees");
        assert_eq!(original.live.load(Ordering::Acquire), complete_original_bytes);
        assert!(
            original.live.load(Ordering::Acquire) > 0,
            "ready/join/panic is not physical task Cell free"
        );
        assert_ne!(FREED.load(Ordering::Acquire), generation);
        drop(origin);
        assert!(
            original.live.load(Ordering::Acquire) > 0,
            "actual cloned source ref still owns Task Cell"
        );
        assert_ne!(FREED.load(Ordering::Acquire), generation);
        drop(alias);
        assert_eq!(
            FREED.load(Ordering::Acquire),
            generation,
            "System physically deallocated actual source task"
        );
        if panic_after_release {
            assert!(original.faults.load(Ordering::Acquire) > 0,
                "the actual owning poll panic faults its SAME source invoice");
            assert_eq!(original.live.load(Ordering::Acquire), complete_original_bytes,
                "physical Cell free is distinct from clean ownership: owning panic preserves the WHOLE original debt");
        } else {
            assert_eq!(original.faults.load(Ordering::Acquire), 0);
            assert_eq!(original.live.load(Ordering::Acquire), 0,
                "clean final ref/System free returns the original credit");
        }
    });
    WANT_SIZE.store(0, Ordering::Release);
    TARGET.store(0, Ordering::Release);
    EXISTING_TASK.store(0, Ordering::Release);
}
#[test]
fn actual_send_task_origin_alias_outlives_ready_until_real_system_cell_free() {
    exercise_actual_send_task_origin(false);
}
#[test]
fn actual_send_task_origin_owning_panic_frees_cell_and_preserves_whole_original_debt() {
    exercise_actual_send_task_origin(true);
}

fn watch_unbounded_pointer_queue() {
    let families =
        tokio::sync::mpsc::NativeMessagePtr::unbounded_connection_control_requested_layouts()
            .unwrap();
    for (index, family) in families.iter().enumerate() {
        MPSC_LAYOUTS[index]
            .0
            .store(family[0].layout.size(), Ordering::Release);
        MPSC_LAYOUTS[index]
            .1
            .store(family[0].layout.align(), Ordering::Release);
        MPSC_POINTERS[index].store(0, Ordering::Release);
        MPSC_FREED[index].store(0, Ordering::Release);
    }
}
#[test]
fn actual_unbounded_pointer_source_same_fifo_all_old_clones_growth_and_final_weak_system_free() {
    let _serial = SERIAL.lock().unwrap();
    watch_unbounded_pointer_queue();
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let old = sender.clone();
    let weak = sender.downgrade();
    let (state, base) = pointer_fixture();
    sender.try_adopt_connection_base(&base).unwrap();
    receiver.try_adopt_connection_base(&base).unwrap();
    let destroyed = Arc::new(AtomicUsize::new(0));
    for number in 0..257 {
        let item = pointer_message(number, &destroyed);
        if number % 2 == 0 {
            sender.send_native_pointer(item).unwrap();
        } else {
            old.send_source_pointer(item).unwrap();
        }
    }
    assert!(
        state.blocks.load(Ordering::Acquire) > 2,
        "real same FIFO grows beyond64 via independently paid pointer Blocks"
    );
    drop(sender);
    drop(old);
    for expected in 0..257 {
        let item = receiver.try_recv().unwrap();
        assert_eq!(pointer_number(&item), expected);
        drop(item);
    }
    assert_eq!(destroyed.load(Ordering::Acquire), 257);
    assert!(receiver.try_recv().is_err());
    drop(receiver);
    assert!(
        state.live.load(Ordering::Acquire) > 0,
        "real weak still owns actual Chan allocation envelope"
    );
    assert_eq!(MPSC_FREED[0].load(Ordering::Acquire), 0);
    drop(weak);
    assert_eq!(MPSC_FREED[0].load(Ordering::Acquire), 1);
    assert_eq!(MPSC_FREED[1].load(Ordering::Acquire), 1);
    assert_eq!(state.live.load(Ordering::Acquire), 0);
    stop_pointer_watch();
}
#[test]
fn actual_unbounded_pointer_quota_refusal_returns_same_value_rolls_counter_back_and_retries_once() {
    let _serial = SERIAL.lock().unwrap();
    watch_unbounded_pointer_queue();
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let (state, base) = pointer_fixture();
    sender.try_adopt_connection_base(&base).unwrap();
    let destroyed = Arc::new(AtomicUsize::new(0));
    state.refuse.store(1, Ordering::Release);
    let mut accepted = 0usize;
    let refused = loop {
        let value = pointer_message(accepted, &destroyed);
        match sender.send_native_pointer(value) {
            Ok(()) => accepted += 1,
            Err((error, value)) => {
                assert_eq!(error, Error::Refused);
                break value;
            }
        }
        assert!(
            accepted < 1024,
            "a future physical Block must eventually need original payment"
        );
    };
    assert_eq!(pointer_number(&refused), accepted);
    assert_eq!(
        receiver.len(),
        accepted,
        "refused send claims no tail/counter item"
    );
    state.refuse.store(0, Ordering::Release);
    sender.send_native_pointer(refused).unwrap();
    drop(sender);
    for expected in 0..=accepted {
        let value = receiver.try_recv().unwrap();
        assert_eq!(pointer_number(&value), expected);
        drop(value);
    }
    assert!(
        matches!(
            receiver.try_recv(),
            Err(tokio::sync::mpsc::error::TryRecvError::Disconnected)
        ),
        "failed unpublished message count was genuinely rolled back, close drains exactly once"
    );
    drop(receiver);
    assert_eq!(state.live.load(Ordering::Acquire), 0);
    assert_eq!(destroyed.load(Ordering::Acquire), accepted + 1);
    stop_pointer_watch();
}
#[test]
fn actual_unbounded_pointer_foreign_and_unadopted_native_refuse_before_queue_publication() {
    let _serial = SERIAL.lock().unwrap();
    watch_unbounded_pointer_queue();
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let destroyed = Arc::new(AtomicUsize::new(0));
    let value = pointer_message(7, &destroyed);
    let (_, value) = sender.send_native_pointer(value).unwrap_err();
    assert!(receiver.try_recv().is_err());
    let (original, base) = pointer_fixture();
    sender.try_adopt_connection_base(&base).unwrap();
    let (foreign, other) = pointer_fixture();
    assert_eq!(
        sender.try_adopt_connection_base(&other),
        Err(Error::ScopeMismatch)
    );
    assert_eq!(foreign.calls.load(Ordering::Acquire), 0);
    sender.send_native_pointer(value).unwrap();
    assert_eq!(pointer_number(&receiver.try_recv().unwrap()), 7);
    drop(sender);
    drop(receiver);
    assert_eq!(original.live.load(Ordering::Acquire), 0);
    stop_pointer_watch();
}

mod native_spawn_tests;
