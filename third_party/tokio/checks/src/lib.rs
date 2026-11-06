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
