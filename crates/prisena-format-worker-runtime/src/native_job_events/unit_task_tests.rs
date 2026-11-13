// Actual Tokio unit Task source with the genuine prior original/bootstrap.
// Runtime and instrumentation captures are ordinary test owners: this is a
// financial/physical component, never cold Source8 or native accepted admission.
use super::*;
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, IpcCharge, RequestedLayout,
    ScopeRef, SourceAllocationRequest, SourceOperation,
};
use std::{
    future::Future,
    pin::Pin,
    sync::{Mutex, atomic::AtomicUsize},
    task::{Context, Poll, Waker},
};
use tokio::native_current_funding::{
    NativeSendTaskOrigin, spawn_unit_native, unit_task_requested_layouts,
};
#[derive(Clone, Copy, PartialEq, Eq)]
enum Fault {
    None,
    Poll,
    Drop,
}
struct Captured {
    waker: Waker,
    task: NativeSendTaskOrigin,
    future: usize,
}
struct Signal {
    ready: bool,
    capture: Option<Captured>,
}
#[repr(C)]
struct UnitFuture<const N: usize> {
    signal: Arc<Mutex<Signal>>,
    polls: Arc<AtomicUsize>,
    fault: Fault,
    padding: [u8; N],
}
impl<const N: usize> Future for UnitFuture<N> {
    type Output = ();
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        self.polls.fetch_add(1, Ordering::AcqRel);
        let mut signal = self.signal.lock().unwrap();
        if signal.capture.is_none() {
            signal.capture = Some(Captured {
                waker: cx.waker().clone(),
                task: unsafe {
                    tokio::native_current_funding::capture_current_send_task_origin().unwrap()
                },
                future: self.as_ref().get_ref() as *const Self as usize,
            });
        }
        let ready = signal.ready;
        drop(signal);
        if ready {
            assert!(
                self.fault != Fault::Poll,
                "actual native unit Future poll panic"
            );
            Poll::Ready(())
        } else {
            Poll::Pending
        }
    }
}
impl<const N: usize> Drop for UnitFuture<N> {
    fn drop(&mut self) {
        assert!(
            !(self.fault == Fault::Drop && self.signal.lock().unwrap().ready),
            "actual native unit Future owning Drop panic"
        );
    }
}
fn future<const N: usize>(fault: Fault) -> (UnitFuture<N>, Arc<Mutex<Signal>>, Arc<AtomicUsize>) {
    let signal = Arc::new(Mutex::new(Signal {
        ready: false,
        capture: None,
    }));
    let polls = Arc::new(AtomicUsize::new(0));
    (
        UnitFuture {
            signal: signal.clone(),
            polls: polls.clone(),
            fault,
            padding: [0; N],
        },
        signal,
        polls,
    )
}
fn reference_bank(reference: &NativeJobEventOriginal) -> HdfsBootstrapScope {
    reference.state().escrow.as_ref().expect("same canonical prior bootstrap").clone()
}

struct TaskScope {
    original: NativeJobEventOriginal,
    bank: HdfsBootstrapScope,
    shell: ManuallyDrop<Option<HdfsBootstrapLoan>>,
    refuse: AtomicBool,
    calls: AtomicUsize,
    owner: AtomicUsize,
    observe: AtomicBool,
    credits: AtomicUsize,
}
fn shell_layout() -> Layout {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<TaskScope>())
        .unwrap()
        .0
        .pad_to_align()
}
struct TaskOwner {
    scope: Arc<TaskScope>,
    payment: ManuallyDrop<Option<HdfsBootstrapLoan>>,
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox_task_owner(owner: Box<TaskOwner>) -> TaskOwner {
    *owner
}
unsafe impl AllocationOwner for TaskOwner {
    fn destroy(self: Box<Self>) {
        let mut owner = unbox_task_owner(self);
        if owner.scope.observe.load(Ordering::Acquire) {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(0),
                "actual Task Cell/invoice must System-free before original credit"
            );
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(1),
                "actual optional Future Box and this owner Box must System-free before credit"
            );
        }
        owner.scope.credits.fetch_add(1, Ordering::AcqRel);
        drop(owner.scope);
        drop(unsafe { ManuallyDrop::take(&mut owner.payment) });
    }
}
fn same(actual: &[RequestedLayout], expected: &[RequestedLayout]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.role == b.role && a.layout == b.layout)
}
fn matches_unit<const N: usize>(actual: &[RequestedLayout]) -> bool {
    let expected = unit_task_requested_layouts::<UnitFuture<N>>();
    let parts = [
        expected.cell,
        expected.invoice,
        expected.future_box.unwrap_or(expected.invoice),
    ];
    same(
        actual,
        &parts[..if expected.future_box.is_some() { 3 } else { 2 }],
    )
}
unsafe impl AllocationScope for TaskScope {
    fn mark_source_fault(&self) -> Result<(), Error> {
        self.original.state().original.poison_account();
        Ok(())
    }
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, _: AllocationRequest<'_>) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_source_request(
        self: Arc<Self>,
        source: SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        if source.operation() != SourceOperation::TokioUnitTask {
            return Err(Error::ScopeMismatch);
        }
        let request = source.request();
        if request.ipc != IpcCharge::Control
            || !(matches_unit::<0>(request.actual) || matches_unit::<4096>(request.actual))
        {
            return Err(Error::ScopeMismatch);
        }
        self.original
            .check_request_current()
            .map_err(|_| Error::Refused)?;
        self.calls.fetch_add(1, Ordering::AcqRel);
        if self.refuse.load(Ordering::Acquire) {
            return Err(Error::Refused);
        }
        let bytes = request
            .actual
            .iter()
            .map(|part| part.layout.size())
            .sum::<usize>()
            + Layout::new::<TaskOwner>().size();
        let align = request
            .actual
            .iter()
            .fold(Layout::new::<TaskOwner>().align(), |a, p| {
                a.max(p.layout.align())
            });
        let payment = self
            .bank
            .reserve(Layout::from_size_align(bytes, align).unwrap(), 0)
            .map_err(|_| Error::Refused)?;
        let owner = Box::new(TaskOwner {
            scope: self.clone(),
            payment: ManuallyDrop::new(Some(payment)),
        });
        self.owner
            .store((&*owner as *const TaskOwner) as usize, Ordering::Release);
        Ok(unsafe { Charge::from_prepaid_owner(owner) })
    }
}
struct ScopeKeeper(Option<Arc<TaskScope>>);
impl ScopeKeeper {
    fn new(original: &NativeJobEventOriginal, handle: &HdfsExecutionHandle) -> (Self, ScopeRef) {
        let bank = reference_bank(original);
        assert!(bank.belongs_to_original(handle));
        let payment = bank.reserve(shell_layout(), 0).unwrap();
        let scope = Arc::new(TaskScope {
            original: original.clone(),
            bank,
            shell: ManuallyDrop::new(Some(payment)),
            refuse: AtomicBool::new(false),
            calls: AtomicUsize::new(0),
            owner: AtomicUsize::new(0),
            observe: AtomicBool::new(false),
            credits: AtomicUsize::new(0),
        });
        let erased = unsafe { ScopeRef::from_prepaid_scope(scope.clone()) };
        (Self(Some(scope)), erased)
    }
    fn get(&self) -> &TaskScope {
        self.0.as_ref().unwrap()
    }
    fn retire(mut self) {
        let state = self.0.take().unwrap();
        let mut state = Arc::try_unwrap(state)
            .unwrap_or_else(|_| panic!("actual Task source retains an alias"));
        let payment = unsafe { ManuallyDrop::take(&mut state.shell) };
        drop(state);
        drop(payment);
    }
}
impl Drop for ScopeKeeper {
    fn drop(&mut self) {
        if let Some(state) = self.0.take() {
            std::mem::forget(state);
        }
    }
}
fn case<const N: usize>(fault: Fault) {
    let (_owner, handle, reference, mut event_keeper) = original();
    let (keeper, scope) = ScopeKeeper::new(&reference, &handle);
    let bank = reference_bank(&reference);
    let baseline = bank.observed_source_subloans();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(async {
        let (future, signal, polls) = future::<N>(fault);
        let task = unsafe { spawn_unit_native(future, &scope) }
            .unwrap_or_else(|_| panic!("actual source beforeCtor"));
        tokio::task::yield_now().await;
        assert_eq!(polls.load(Ordering::Acquire), 1);
        let Captured {
            waker,
            task: origin,
            future,
        } = signal.lock().unwrap().capture.take().unwrap();
        let actual = origin.allocation_observations().unwrap();
        let selected = unit_task_requested_layouts::<UnitFuture<N>>();
        assert_eq!(actual[0].1, selected.cell.layout);
        assert_eq!(actual[1].1, selected.invoice.layout);
        let boxed = selected
            .future_box
            .map_or(actual[0], |part| (future, part.layout));
        assert_eq!(selected.future_box.is_some(), N > 2048);
        let owner = (
            keeper.get().owner.load(Ordering::Acquire),
            Layout::new::<TaskOwner>(),
        );
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_exact_four([
            actual[0], actual[1], boxed, owner,
        ]);
        keeper.get().observe.store(true, Ordering::Release);
        drop(origin);
        signal.lock().unwrap().ready = true;
        waker.wake_by_ref();
        let result = task.await;
        assert_eq!(result.is_err(), fault != Fault::None);
        assert_eq!(
            keeper.get().credits.load(Ordering::Acquire),
            0,
            "late genuine task Waker still holds the SAME whole invoice"
        );
        assert!(bank.observed_source_subloans().0 > baseline.0);
        assert!(!crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(0));
        drop(waker);
        // Future recreated a capture on its second poll; retire that actual
        // source ref/Waker too, rather than treating Ready as final ownership.
        drop(signal.lock().unwrap().capture.take());
        assert!(crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(0));
        if fault == Fault::None {
            assert!(crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(1));
            assert_eq!(keeper.get().credits.load(Ordering::Acquire), 1);
            assert_eq!(bank.observed_source_subloans(), baseline);
        } else {
            assert!(
                !crate::hdfs_execution::tests::sender_deallocation::source_pair_freed(1),
                "whole typed owner remains retained after owning panic"
            );
            assert_eq!(
                keeper.get().credits.load(Ordering::Acquire),
                0,
                "caught owning panic cannot return whole original charge"
            );
            assert!(handle.usage().fault);
            assert!(bank.observed_source_subloans().0 > baseline.0);
        }
    });
    drop(runtime);
    drop(scope);
    if fault == Fault::None {
        keeper.retire();
        reference.close_if_never_started();
        drop(reference);
        assert!(event_keeper.try_retire());
        drop(bank);
        assert_eq!(handle.usage().bootstrap_values_bytes, 0);
        assert!(!handle.usage().fault);
    }
}
#[test]
fn actual_unit_task_small_large_and_late_waker_system_free_before_same_original_credit() {
    case::<0>(Fault::None);
    case::<4096>(Fault::None);
}
#[test]
fn actual_unit_task_poll_and_owning_drop_panic_preserve_the_whole_same_original_debt() {
    case::<0>(Fault::Poll);
    case::<4096>(Fault::Drop);
}
#[test]
fn actual_unit_task_refusal_returns_same_unpolled_future_before_task_or_invoice_constructors() {
    let (_owner, handle, reference, mut event_keeper) = original();
    let (keeper, scope) = ScopeKeeper::new(&reference, &handle);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let (future, signal, polls) = future::<4096>(Fault::None);
    let before = keeper.get().bank.observed_source_subloans();
    keeper.get().refuse.store(true, Ordering::Release);
    let (returned,) = runtime.block_on(async {
        match unsafe { spawn_unit_native(future, &scope) } {
            Ok(_) => panic!("closed original must refuse beforeCtor"),
            Err((error, future)) => {
                assert_eq!(error, Error::Refused);
                (future,)
            }
        }
    });
    assert!(Arc::ptr_eq(&returned.signal, &signal));
    assert_eq!(polls.load(Ordering::Acquire), 0);
    assert_eq!(keeper.get().owner.load(Ordering::Acquire), 0);
    assert_eq!(keeper.get().credits.load(Ordering::Acquire), 0);
    assert_eq!(keeper.get().bank.observed_source_subloans(), before);
    drop(returned);
    drop(runtime);
    drop(scope);
    keeper.retire();
    reference.close_if_never_started();
    drop(reference);
    assert!(event_keeper.try_retire());
    assert_eq!(handle.usage().bootstrap_values_bytes, 0);
}
