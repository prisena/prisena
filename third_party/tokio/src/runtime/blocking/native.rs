//! Source-owned storage and startup for the SAME BlockingPool worker role.
//! No Source qualification, arbitrary task grant, cap increase or second pool.
use super::{
    pool::{Task, WorkerHandle},
    shutdown,
};
use crate::runtime::Handle;
use bytes::native_funding::{
    AllocationRequest, Charge, Error, IpcCharge, RequestedLayout, Role, ScopeRef,
    SourceAllocationRequest, SourceOperation,
};
use std::{
    alloc::{alloc, dealloc, Layout},
    mem::{ManuallyDrop, MaybeUninit},
    ptr::NonNull,
};

#[cfg(target_os = "macos")]
mod thread;
mod tls;
#[cfg(target_os = "macos")]
pub(super) use thread::{prepay, spawn, ThreadHandle, ThreadPrepayment};
#[cfg(not(target_os = "macos"))]
mod unsupported {
    use super::*;
    pub(crate) struct ThreadHandle;
    pub(crate) struct ThreadPrepayment;
    pub(crate) fn prepay(_: &ScopeRef) -> Result<ThreadPrepayment, Error> {
        Err(Error::ScopeMismatch)
    }
    pub(crate) fn spawn(_: ThreadWork, _: ThreadPrepayment) -> Result<ThreadHandle, Error> {
        Err(Error::ScopeMismatch)
    }
    impl ThreadHandle {
        pub(crate) fn observation(
            &self,
        ) -> Option<crate::native_current_funding::NativeBlockingWorkerObservation> {
            None
        }
        pub(crate) fn join(self) -> Result<Option<Charge>, Error> {
            Err(Error::ScopeMismatch)
        }
    }
}
#[cfg(not(target_os = "macos"))]
pub(super) use unsupported::{prepay, spawn, ThreadHandle, ThreadPrepayment};

/// Inline affine invoice. Its charge owner is NEVER returned during unwind.
/// The enclosing source free path calls Drop only after its real backing free.
pub(super) struct Fee {
    scope: ManuallyDrop<ScopeRef>,
    payment: ManuallyDrop<Charge>,
    faulted: std::sync::atomic::AtomicBool,
}
impl Fee {
    fn reserve(
        scope: &ScopeRef,
        actual: &[RequestedLayout],
        operation: SourceOperation,
    ) -> Result<Self, Error> {
        let payment = scope.reserve_source_request(unsafe {
            SourceAllocationRequest::from_source(
                operation,
                AllocationRequest {
                    actual,
                    ipc: IpcCharge::Control,
                },
            )
        })?;
        let bytes = actual
            .iter()
            .try_fold(0usize, |n, p| n.checked_add(p.layout.size()))
            .ok_or(Error::Capacity)?;
        crate::native_current_funding::observe_native_blocking_source(
            if operation == SourceOperation::TokioBlockingPool {
                10
            } else {
                11
            },
            bytes,
            actual.len(),
            0,
            0,
        );
        Ok(Self {
            scope: ManuallyDrop::new(scope.clone()),
            payment: ManuallyDrop::new(payment),
            faulted: std::sync::atomic::AtomicBool::new(false),
        })
    }
    pub(super) fn pool(scope: &ScopeRef, actual: &[RequestedLayout]) -> Result<Self, Error> {
        Self::reserve(scope, actual, SourceOperation::TokioBlockingPool)
    }
    fn worker(scope: &ScopeRef, actual: &[RequestedLayout]) -> Result<Self, Error> {
        Self::reserve(scope, actual, SourceOperation::TokioBlockingWorker)
    }
    pub(super) fn scope(&self) -> &ScopeRef {
        &self.scope
    }
    pub(super) fn fault(&self) {
        self.faulted
            .store(true, std::sync::atomic::Ordering::Release);
        let _ = self.scope.mark_source_fault();
    }
}
impl Drop for Fee {
    fn drop(&mut self) {
        if std::thread::panicking() || self.faulted.load(std::sync::atomic::Ordering::Acquire) {
            self.fault();
            return;
        }
        // Actual source backing AND any invoice Box already freed by caller.
        // Erased source alias precedes its paired concrete charge owner.
        drop(unsafe { ManuallyDrop::take(&mut self.scope) });
        drop(unsafe { ManuallyDrop::take(&mut self.payment) });
    }
}

// Private allocation helper. Only the exact Task/registry factories below use
// it; no public generic T/F or caller-supplied layout gains source authority.
struct Slots<T> {
    pointer: NonNull<MaybeUninit<T>>,
    count: usize,
    fee: ManuallyDrop<Fee>,
    kind: u32,
}
unsafe impl<T: Send> Send for Slots<T> {}
impl<T> Slots<T> {
    fn new(scope: &ScopeRef, count: usize, kind: u32) -> Result<Self, Error> {
        if count == 0 {
            return Err(Error::Capacity);
        }
        let layout = Layout::array::<MaybeUninit<T>>(count).map_err(|_| Error::Capacity)?;
        let fee = Fee::pool(
            scope,
            &[RequestedLayout {
                role: Role::Backing,
                layout,
            }],
        )?;
        // Financial refusal happens before the first System allocation.
        let pointer = NonNull::new(unsafe { alloc(layout) }.cast()).ok_or(Error::Capacity)?;
        let slots = Self {
            pointer,
            count,
            fee: ManuallyDrop::new(fee),
            kind,
        };
        crate::native_current_funding::observe_native_blocking_source(
            kind,
            slots.pointer.as_ptr() as usize,
            layout.size(),
            0,
            0,
        );
        Ok(slots)
    }
    unsafe fn read(&mut self, index: usize) -> T {
        unsafe { self.pointer.as_ptr().add(index).read().assume_init() }
    }
    unsafe fn write(&mut self, index: usize, value: T) {
        unsafe {
            self.pointer
                .as_ptr()
                .add(index)
                .write(MaybeUninit::new(value));
        }
    }
}
impl<T> Drop for Slots<T> {
    fn drop(&mut self) {
        // Values are owned/dropped by the fixed source container, not Slots.
        // An owning destructor unwind never reaches this successful finalizer.
        if std::thread::panicking() {
            self.fee.fault();
            return;
        }
        let layout = Layout::array::<MaybeUninit<T>>(self.count).expect("constructed layout");
        unsafe {
            dealloc(self.pointer.as_ptr().cast(), layout);
        }
        crate::native_current_funding::observe_native_blocking_source(
            self.kind + 1,
            self.pointer.as_ptr() as usize,
            layout.size(),
            0,
            0,
        );
        drop(unsafe { ManuallyDrop::take(&mut self.fee) });
    }
}
/// This64 is the existing original submitted-job ceiling, not new headroom.
/// The real caller still enforces any smaller original remaining headroom.
const FIFO_CAPACITY: usize = 64;
pub(super) struct TaskFifo {
    slots: ManuallyDrop<Slots<Task>>,
    front: usize,
    len: usize,
}
impl TaskFifo {
    pub(super) fn new(scope: &ScopeRef) -> Result<Self, Error> {
        Ok(Self {
            slots: ManuallyDrop::new(Slots::new(scope, FIFO_CAPACITY, 20)?),
            front: 0,
            len: 0,
        })
    }
    pub(super) fn len(&self) -> usize {
        self.len
    }
    pub(super) fn capacity(&self) -> usize {
        self.slots.count
    }
    pub(super) fn push_back(&mut self, task: Task) {
        assert!(self.len < self.capacity(), "source FIFO preflight");
        let index = (self.front + self.len) % self.capacity();
        unsafe {
            self.slots.write(index, task);
        }
        self.len += 1;
    }
    pub(super) fn pop_front(&mut self) -> Option<Task> {
        if self.len == 0 {
            return None;
        }
        let index = self.front;
        self.front = (self.front + 1) % self.capacity();
        self.len -= 1;
        Some(unsafe { self.slots.read(index) })
    }
}
impl Drop for TaskFifo {
    fn drop(&mut self) {
        while let Some(task) = self.pop_front() {
            drop(task);
        }
        if std::thread::panicking() {
            self.slots.fee.fault();
            return;
        }
        drop(unsafe { ManuallyDrop::take(&mut self.slots) });
    }
}
type Entry = Option<(usize, WorkerHandle)>;
pub(super) struct WorkerSlots {
    slots: ManuallyDrop<Slots<Entry>>,
}
impl WorkerSlots {
    pub(super) fn new(scope: &ScopeRef, thread_cap: usize) -> Result<Self, Error> {
        let mut slots = Slots::new(scope, thread_cap, 22)?;
        for index in 0..thread_cap {
            unsafe {
                slots.write(index, None);
            }
        }
        Ok(Self {
            slots: ManuallyDrop::new(slots),
        })
    }
    pub(super) fn insert(&mut self, id: usize, handle: WorkerHandle) {
        // Real IDs are monotonically increasing across idle timeouts. Slot
        // location is independent of ID; no HashMap growth/entropy constructor.
        for index in 0..self.slots.count {
            let slot = unsafe { &mut *self.slots.pointer.as_ptr().add(index).cast::<Entry>() };
            if slot.is_none() {
                *slot = Some((id, handle));
                return;
            }
        }
        panic!("same pool thread cap preflight");
    }
    pub(super) fn remove(&mut self, id: usize) -> Option<WorkerHandle> {
        for index in 0..self.slots.count {
            let slot = unsafe { &mut *self.slots.pointer.as_ptr().add(index).cast::<Entry>() };
            if slot.as_ref().is_some_and(|(actual, _)| *actual == id) {
                return slot.take().map(|(_, handle)| handle);
            }
        }
        None
    }
    pub(super) fn is_empty(&self) -> bool {
        (0..self.slots.count).all(|index| {
            // SAFETY: new() initialized every fixed slot to None before this
            // source registry was published; the pool mutex guards mutation.
            unsafe { &*self.slots.pointer.as_ptr().add(index).cast::<Entry>() }.is_none()
        })
    }
    pub(super) fn take_next(&mut self) -> Option<WorkerHandle> {
        for index in 0..self.slots.count {
            let slot = unsafe { &mut *self.slots.pointer.as_ptr().add(index).cast::<Entry>() };
            if let Some((_, handle)) = slot.take() {
                return Some(handle);
            }
        }
        None
    }
}
impl Drop for WorkerSlots {
    fn drop(&mut self) {
        while let Some(handle) = self.take_next() {
            drop(handle);
        }
        if std::thread::panicking() {
            self.slots.fee.fault();
            return;
        }
        drop(unsafe { ManuallyDrop::take(&mut self.slots) });
    }
}

pub(super) struct ThreadWork {
    pub(super) rt: Handle,
    pub(super) shutdown_tx: shutdown::Sender,
    pub(super) id: usize,
}
fn run_thread_work(work: Option<ThreadWork>) {
    if let Some(work) = work {
        let _enter = work.rt.enter();
        work.rt.inner.blocking_spawner().run_source_worker(work.id);
        drop(work.shutdown_tx);
    }
}

/// Private concrete source shapes, independently interpreted by the closed
/// application factory. These descriptive layouts mint no scope/profile/grant.
pub(crate) fn storage_layouts(thread_cap: usize) -> Result<[RequestedLayout; 2], Error> {
    Ok([
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::array::<MaybeUninit<Task>>(FIFO_CAPACITY)
                .map_err(|_| Error::Capacity)?,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::array::<MaybeUninit<Entry>>(thread_cap).map_err(|_| Error::Capacity)?,
        },
    ])
}
pub(crate) fn worker_layouts() -> Result<[RequestedLayout; 8], Error> {
    #[cfg(target_os = "macos")]
    {
        thread::requested_layouts()
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(Error::ScopeMismatch)
    }
}

impl TaskFifo {
    pub(super) fn observation(&self) -> (usize, Layout) {
        (
            self.slots.pointer.as_ptr() as usize,
            Layout::array::<MaybeUninit<Task>>(self.capacity()).expect("source layout"),
        )
    }
}
impl WorkerSlots {
    pub(super) fn observation(&self) -> (usize, Layout) {
        (
            self.slots.pointer.as_ptr() as usize,
            Layout::array::<MaybeUninit<Entry>>(self.slots.count).expect("source layout"),
        )
    }
    pub(super) fn worker_observation(
        &self,
        index: usize,
    ) -> Option<crate::native_current_funding::NativeBlockingWorkerObservation> {
        if index >= self.slots.count {
            return None;
        }
        let slot = unsafe { &*self.slots.pointer.as_ptr().add(index).cast::<Entry>() };
        slot.as_ref().and_then(|(_, worker)| worker.observation())
    }
}
