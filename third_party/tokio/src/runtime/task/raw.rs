// It doesn't make sense to enforce `unsafe_op_in_unsafe_fn` for this module because
//
// * This module is doing the low-level task management that requires tons of unsafe
//   operations.
// * Excessive `unsafe {}` blocks hurt readability significantly.
// TODO: replace with `#[expect(unsafe_op_in_unsafe_fn)]` after bumpping
// the MSRV to 1.81.0.
#![allow(unsafe_op_in_unsafe_fn)]

use crate::future::Future;
use crate::runtime::task::core::{Core, Trailer};
use crate::runtime::task::{Cell, Harness, Header, Id, Schedule, State};
#[cfg(tokio_unstable)]
use std::panic::Location;
use std::ptr::NonNull;
use std::task::{Poll, Waker};

/// Raw task handle
#[derive(Clone)]
pub(crate) struct RawTask {
    ptr: NonNull<Header>,
}

pub(super) struct Vtable {
    #[cfg(feature = "native-current-funding")]
    pub(super) native_layout: fn() -> std::alloc::Layout,
    /// Polls the future.
    pub(super) poll: unsafe fn(NonNull<Header>),

    /// Schedules the task for execution on the runtime.
    pub(super) schedule: unsafe fn(NonNull<Header>),

    /// Deallocates the memory.
    pub(super) dealloc: unsafe fn(NonNull<Header>),

    /// Reads the task output, if complete.
    pub(super) try_read_output: unsafe fn(NonNull<Header>, *mut (), &Waker),

    /// The join handle has been dropped.
    pub(super) drop_join_handle_slow: unsafe fn(NonNull<Header>),

    /// An abort handle has been dropped.
    pub(super) drop_abort_handle: unsafe fn(NonNull<Header>),

    /// Scheduler is being shutdown.
    pub(super) shutdown: unsafe fn(NonNull<Header>),

    /// The number of bytes that the `trailer` field is offset from the header.
    pub(super) trailer_offset: usize,

    /// The number of bytes that the `scheduler` field is offset from the header.
    pub(super) scheduler_offset: usize,

    /// The number of bytes that the `id` field is offset from the header.
    pub(super) id_offset: usize,

    /// The number of bytes that the `spawned_at` field is offset from the header.
    #[cfg(tokio_unstable)]
    pub(super) spawn_location_offset: usize,
}

/// Get the vtable for the requested `T` and `S` generics.
pub(super) fn vtable<T: Future, S: Schedule>() -> &'static Vtable {
    &Vtable {
        #[cfg(feature = "native-current-funding")]
        native_layout: native_layout::<T, S>,
        poll: poll::<T, S>,
        schedule: schedule::<S>,
        dealloc: dealloc::<T, S>,
        try_read_output: try_read_output::<T, S>,
        drop_join_handle_slow: drop_join_handle_slow::<T, S>,
        drop_abort_handle: drop_abort_handle::<T, S>,
        shutdown: shutdown::<T, S>,
        trailer_offset: OffsetHelper::<T, S>::TRAILER_OFFSET,
        scheduler_offset: OffsetHelper::<T, S>::SCHEDULER_OFFSET,
        id_offset: OffsetHelper::<T, S>::ID_OFFSET,
        #[cfg(tokio_unstable)]
        spawn_location_offset: OffsetHelper::<T, S>::SPAWN_LOCATION_OFFSET,
    }
}

/// Calling `get_trailer_offset` directly in vtable doesn't work because it
/// prevents the vtable from being promoted to a static reference.
///
/// See this thread for more info:
/// <https://users.rust-lang.org/t/custom-vtables-with-integers/78508>
struct OffsetHelper<T, S>(T, S);
impl<T: Future, S: Schedule> OffsetHelper<T, S> {
    // Pass `size_of`/`align_of` as arguments rather than calling them directly
    // inside `get_trailer_offset` because trait bounds on generic parameters
    // of const fn are unstable on our MSRV.
    const TRAILER_OFFSET: usize = get_trailer_offset(
        std::mem::size_of::<Header>(),
        std::mem::size_of::<Core<T, S>>(),
        std::mem::align_of::<Core<T, S>>(),
        std::mem::align_of::<Trailer>(),
    );

    // The `scheduler` is the first field of `Core`, so it has the same
    // offset as `Core`.
    const SCHEDULER_OFFSET: usize = get_core_offset(
        std::mem::size_of::<Header>(),
        std::mem::align_of::<Core<T, S>>(),
    );

    const ID_OFFSET: usize = get_id_offset(
        std::mem::size_of::<Header>(),
        std::mem::align_of::<Core<T, S>>(),
        std::mem::size_of::<S>(),
        std::mem::align_of::<Id>(),
    );

    #[cfg(tokio_unstable)]
    const SPAWN_LOCATION_OFFSET: usize = get_spawn_location_offset(
        std::mem::size_of::<Header>(),
        std::mem::align_of::<Core<T, S>>(),
        std::mem::size_of::<S>(),
        std::mem::align_of::<Id>(),
        std::mem::size_of::<Id>(),
        std::mem::align_of::<&'static Location<'static>>(),
    );
}

/// Compute the offset of the `Trailer` field in `Cell<T, S>` using the
/// `#[repr(C)]` algorithm.
///
/// Pseudo-code for the `#[repr(C)]` algorithm can be found here:
/// <https://doc.rust-lang.org/reference/type-layout.html#reprc-structs>
const fn get_trailer_offset(
    header_size: usize,
    core_size: usize,
    core_align: usize,
    trailer_align: usize,
) -> usize {
    let mut offset = header_size;

    let core_misalign = offset % core_align;
    if core_misalign > 0 {
        offset += core_align - core_misalign;
    }
    offset += core_size;

    let trailer_misalign = offset % trailer_align;
    if trailer_misalign > 0 {
        offset += trailer_align - trailer_misalign;
    }

    offset
}

/// Compute the offset of the `Core<T, S>` field in `Cell<T, S>` using the
/// `#[repr(C)]` algorithm.
///
/// Pseudo-code for the `#[repr(C)]` algorithm can be found here:
/// <https://doc.rust-lang.org/reference/type-layout.html#reprc-structs>
const fn get_core_offset(header_size: usize, core_align: usize) -> usize {
    let mut offset = header_size;

    let core_misalign = offset % core_align;
    if core_misalign > 0 {
        offset += core_align - core_misalign;
    }

    offset
}

/// Compute the offset of the `Id` field in `Cell<T, S>` using the
/// `#[repr(C)]` algorithm.
///
/// Pseudo-code for the `#[repr(C)]` algorithm can be found here:
/// <https://doc.rust-lang.org/reference/type-layout.html#reprc-structs>
const fn get_id_offset(
    header_size: usize,
    core_align: usize,
    scheduler_size: usize,
    id_align: usize,
) -> usize {
    let mut offset = get_core_offset(header_size, core_align);
    offset += scheduler_size;

    let id_misalign = offset % id_align;
    if id_misalign > 0 {
        offset += id_align - id_misalign;
    }

    offset
}

/// Compute the offset of the `&'static Location<'static>` field in `Cell<T, S>`
/// using the `#[repr(C)]` algorithm.
///
/// Pseudo-code for the `#[repr(C)]` algorithm can be found here:
/// <https://doc.rust-lang.org/reference/type-layout.html#reprc-structs>
#[cfg(tokio_unstable)]
const fn get_spawn_location_offset(
    header_size: usize,
    core_align: usize,
    scheduler_size: usize,
    id_align: usize,
    id_size: usize,
    spawn_location_align: usize,
) -> usize {
    let mut offset = get_id_offset(header_size, core_align, scheduler_size, id_align);
    offset += id_size;

    let spawn_location_misalign = offset % spawn_location_align;
    if spawn_location_misalign > 0 {
        offset += spawn_location_align - spawn_location_misalign;
    }

    offset
}

impl RawTask {
    pub(super) fn new<T, S>(
        task: T,
        scheduler: S,
        id: Id,
        _spawned_at: super::SpawnLocation,
    ) -> RawTask
    where
        T: Future,
        S: Schedule,
    {
        let ptr = Box::into_raw(Cell::<_, S>::new(
            task,
            scheduler,
            State::new(),
            id,
            #[cfg(tokio_unstable)]
            _spawned_at.0,
        ));
        let ptr = unsafe { NonNull::new_unchecked(ptr.cast()) };

        RawTask { ptr }
    }

    #[cfg(all(feature = "native-current-funding", not(loom)))]
    pub(super) fn new_native_prepaid<T, S>(
        task: T,
        scheduler: S,
        id: Id,
        spawned_at: super::SpawnLocation,
        prepaid: crate::native_current_funding::TaskPrepayment,
    ) -> RawTask
    where
        T: Future,
        S: Schedule,
    {
        // Money and the actual complete invoice Box already exist before this
        // Cell constructor. No TLS birth-slot or post-native cold adoption is
        // used. Attach within this unpublished constructor before any scheduler,
        // Notified, JoinHandle, task hook or poll can observe the actual Cell.
        let invoice = prepaid.into_raw();
        let raw = Self::new::<T, S>(task, scheduler, id, spawned_at);
        raw.header()
            .native_invoices
            .store(invoice, std::sync::atomic::Ordering::Release);
        raw
    }

    /// # Safety
    ///
    /// `ptr` must be a valid pointer to a [`Header`].
    pub(super) unsafe fn from_raw(ptr: NonNull<Header>) -> RawTask {
        RawTask { ptr }
    }

    pub(super) fn header_ptr(&self) -> NonNull<Header> {
        self.ptr
    }

    cfg_taskdump! {
        pub(super) fn header_ptr_ref(&self) -> &NonNull<Header> {
            &self.ptr
        }
    }

    pub(super) fn trailer_ptr(&self) -> NonNull<Trailer> {
        unsafe { Header::get_trailer(self.ptr) }
    }

    /// Returns a reference to the task's header.
    pub(super) fn header(&self) -> &Header {
        unsafe { self.ptr.as_ref() }
    }

    /// Returns a reference to the task's trailer.
    pub(super) fn trailer(&self) -> &Trailer {
        unsafe { &*self.trailer_ptr().as_ptr() }
    }

    /// Returns a reference to the task's state.
    pub(super) fn state(&self) -> &State {
        &self.header().state
    }

    /// Safety: mutual exclusion is required to call this function.
    pub(crate) fn poll(self) {
        let vtable = self.header().vtable;
        unsafe { (vtable.poll)(self.ptr) }
    }

    pub(super) fn schedule(self) {
        let vtable = self.header().vtable;
        unsafe { (vtable.schedule)(self.ptr) }
    }

    pub(super) fn dealloc(self) {
        let vtable = self.header().vtable;
        unsafe {
            (vtable.dealloc)(self.ptr);
        }
    }

    /// Safety: `dst` must be a `*mut Poll<super::Result<T::Output>>` where `T`
    /// is the future stored by the task.
    pub(super) unsafe fn try_read_output<O>(self, dst: *mut Poll<super::Result<O>>, waker: &Waker) {
        let vtable = self.header().vtable;
        (vtable.try_read_output)(self.ptr, dst as *mut _, waker);
    }

    pub(super) fn drop_join_handle_slow(self) {
        let vtable = self.header().vtable;
        unsafe { (vtable.drop_join_handle_slow)(self.ptr) }
    }

    pub(super) fn drop_abort_handle(self) {
        let vtable = self.header().vtable;
        unsafe { (vtable.drop_abort_handle)(self.ptr) }
    }

    pub(super) fn shutdown(self) {
        let vtable = self.header().vtable;
        unsafe { (vtable.shutdown)(self.ptr) }
    }

    /// Increment the task's reference count.
    ///
    /// Currently, this is used only when creating an `AbortHandle`.
    pub(super) fn ref_inc(self) {
        self.header().state.ref_inc();
    }

    /// Get the queue-next pointer
    ///
    /// This is for usage by the injection queue
    ///
    /// Safety: make sure only one queue uses this and access is synchronized.
    pub(crate) unsafe fn get_queue_next(self) -> Option<RawTask> {
        self.header()
            .queue_next
            .with(|ptr| *ptr)
            .map(|p| RawTask::from_raw(p))
    }

    /// Sets the queue-next pointer
    ///
    /// This is for usage by the injection queue
    ///
    /// Safety: make sure only one queue uses this and access is synchronized.
    pub(crate) unsafe fn set_queue_next(self, val: Option<RawTask>) {
        self.header().set_next(val.map(|task| task.ptr));
    }
}

impl Copy for RawTask {}

#[cfg(feature = "native-current-funding")]
pub(crate) fn native_layout<T: Future, S: Schedule>() -> std::alloc::Layout {
    std::alloc::Layout::new::<Cell<T, S>>()
}
#[cfg(feature = "native-current-funding")]
std::thread_local! {static CURRENT_NATIVE_TASK:std::cell::Cell<Option<NonNull<Header>>>=const{std::cell::Cell::new(None)};}
#[cfg(feature = "native-current-funding")]
struct NativeTaskPollGuard(Option<NonNull<Header>>);
#[cfg(feature = "native-current-funding")]
impl Drop for NativeTaskPollGuard {
    fn drop(&mut self) {
        CURRENT_NATIVE_TASK.with(|slot| slot.set(self.0));
    }
}
#[cfg(feature = "native-current-funding")]
pub(crate) fn current_native_layout() -> Result<std::alloc::Layout, bytes::native_funding::Error> {
    let pointer = CURRENT_NATIVE_TASK
        .with(std::cell::Cell::get)
        .ok_or(bytes::native_funding::Error::Refused)?;
    // SAFETY: source poll guard borrows this actual live task; its source
    // deallocator clears this TLS before the allocation can physically free.
    Ok(unsafe { (pointer.as_ref().vtable.native_layout)() })
}
#[cfg(feature = "native-current-funding")]
pub(crate) fn adopt_current_native(
    scope: &bytes::native_funding::ScopeRef,
    ipc: bytes::native_funding::IpcCharge<'_>,
) -> Result<(), bytes::native_funding::Error> {
    use std::sync::atomic::Ordering::{AcqRel, Acquire};
    let pointer = CURRENT_NATIVE_TASK
        .with(std::cell::Cell::get)
        .ok_or(bytes::native_funding::Error::Refused)?;
    // SAFETY: same actual poll guard/source deallocator lifetime as above;
    // this task is exclusively executing on this thread while being adopted.
    let header = unsafe { pointer.as_ref() };
    let mut cursor = header.native_invoices.load(Acquire);
    while !cursor.is_null() {
        // SAFETY: live current task owns the published invoice list. This
        // exclusive poll cannot race its own final task/waker deallocation.
        let node = unsafe { &*cursor };
        if node.same(scope) {
            return Ok(());
        }
        cursor = node.next;
    }
    let mut invoice = crate::native_current_funding::TaskInvoice::new(
        (header.vtable.native_layout)(),
        scope,
        ipc,
    )?;
    let mut head = header.native_invoices.load(Acquire);
    loop {
        invoice.next = head;
        let raw = Box::into_raw(invoice);
        match header
            .native_invoices
            .compare_exchange(head, raw, AcqRel, Acquire)
        {
            Ok(_) => return Ok(()),
            Err(actual) => {
                // SAFETY: failed CAS never published this exact newly owned
                // allocation. Recover its same Box without creating a loan.
                invoice = unsafe { Box::from_raw(raw) };
                head = actual;
            }
        }
    }
}
#[cfg(feature = "native-current-funding")]
pub(crate) fn clear_deallocating_native_task(pointer: NonNull<Header>) {
    CURRENT_NATIVE_TASK.with(|slot| {
        if slot.get() == Some(pointer) {
            slot.set(None);
        }
    });
}

unsafe fn poll<T: Future, S: Schedule>(ptr: NonNull<Header>) {
    #[cfg(feature = "native-current-funding")]
    let _native_task_guard =
        NativeTaskPollGuard(CURRENT_NATIVE_TASK.with(|slot| slot.replace(Some(ptr))));
    let harness = Harness::<T, S>::from_raw(ptr);
    harness.poll();
}

unsafe fn schedule<S: Schedule>(ptr: NonNull<Header>) {
    use crate::runtime::task::{Notified, Task};

    let scheduler = Header::get_scheduler::<S>(ptr);
    scheduler
        .as_ref()
        .schedule(Notified(Task::from_raw(ptr.cast())));
}

unsafe fn dealloc<T: Future, S: Schedule>(ptr: NonNull<Header>) {
    let harness = Harness::<T, S>::from_raw(ptr);
    harness.dealloc();
}

unsafe fn try_read_output<T: Future, S: Schedule>(
    ptr: NonNull<Header>,
    dst: *mut (),
    waker: &Waker,
) {
    let out = &mut *(dst as *mut Poll<super::Result<T::Output>>);

    let harness = Harness::<T, S>::from_raw(ptr);
    harness.try_read_output(out, waker);
}

unsafe fn drop_join_handle_slow<T: Future, S: Schedule>(ptr: NonNull<Header>) {
    let harness = Harness::<T, S>::from_raw(ptr);
    harness.drop_join_handle_slow();
}

unsafe fn drop_abort_handle<T: Future, S: Schedule>(ptr: NonNull<Header>) {
    let harness = Harness::<T, S>::from_raw(ptr);
    harness.drop_reference();
}

unsafe fn shutdown<T: Future, S: Schedule>(ptr: NonNull<Header>) {
    let harness = Harness::<T, S>::from_raw(ptr);
    harness.shutdown();
}

/// Actual existing Send task source identity, not a new task/carrier or payer.
#[cfg(all(feature = "native-current-funding", not(loom)))]
pub struct NativeSendTaskOrigin {
    actual: Option<RawTask>,
}
// SAFETY: the only constructor requires the real current task Future/output to
// be Send; the source task refcount is atomic and retains the actual Cell.
#[cfg(all(feature = "native-current-funding", not(loom)))]
unsafe impl Send for NativeSendTaskOrigin {}
// SAFETY: same constructor proof; shared methods use only immutable vtable and
// atomically published immutable invoices under a real retained task reference.
#[cfg(all(feature = "native-current-funding", not(loom)))]
unsafe impl Sync for NativeSendTaskOrigin {}
#[cfg(all(feature = "native-current-funding", not(loom)))]
pub(crate) unsafe fn capture_current_send_native_origin()
-> Result<NativeSendTaskOrigin, bytes::native_funding::Error> {
    let ptr = CURRENT_NATIVE_TASK
        .with(std::cell::Cell::get)
        .ok_or(bytes::native_funding::Error::Refused)?;
    // SAFETY: the actual source poll guard already owns this live task; caller
    // independently proves the real Future/output Send before crossing threads.
    let actual = unsafe { RawTask::from_raw(ptr) };
    actual.clone().ref_inc();
    Ok(NativeSendTaskOrigin {
        actual: Some(actual),
    })
}
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl NativeSendTaskOrigin {
    /// Compare actual source refs, never numeric IDs/epochs/layout equality.
    pub fn is_same_task(&self, other: &Self) -> bool {
        self.actual.as_ref().expect("source task").ptr
            == other.actual.as_ref().expect("source task").ptr
    }
    /// Actual real vtable Cell and existing source invoice shape; no authority.
    pub fn requested_layouts(&self) -> [bytes::native_funding::RequestedLayout; 2] {
        use bytes::native_funding::{RequestedLayout, Role};
        [
            RequestedLayout {
                role: Role::Shared,
                layout: (self
                    .actual
                    .as_ref()
                    .expect("source task")
                    .header()
                    .vtable
                    .native_layout)(),
            },
            RequestedLayout {
                role: Role::Invoice,
                layout: std::alloc::Layout::new::<crate::native_current_funding::TaskInvoice>(),
            },
        ]
    }
    /// Read only this retained actual source Cell and its single real invoice.
    /// Address/Layout are transient observations, no ownership/Scope/source or
    /// free proof. Retaining this origin prevents their physical destruction.
    pub fn allocation_observations(&self) -> Result<[(usize,std::alloc::Layout);2],bytes::native_funding::Error> {
        let actual=self.actual.as_ref().expect("source task");
        let pointer=actual.header().native_invoices.load(std::sync::atomic::Ordering::Acquire);
        if pointer.is_null() { return Err(bytes::native_funding::Error::UnknownOwnership); }
        // SAFETY: this real task ref excludes deallocation; published immutable
        // invoice nodes remain owned by its exact header until actual last Drop.
        if !unsafe { &*pointer }.next.is_null() { return Err(bytes::native_funding::Error::ScopeMismatch); }
        Ok([(actual.ptr.as_ptr() as usize,(actual.header().vtable.native_layout)()),
            (pointer as usize,std::alloc::Layout::new::<crate::native_current_funding::TaskInvoice>())])
    }
    /// Check only an already attached SAME original; no current/foreign invoice
    /// is refinanced or exchanged for this source's structural payment.
    pub fn check_original(
        &self,
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<bool, bytes::native_funding::Error> {
        let pointer = self
            .actual
            .as_ref()
            .expect("source task")
            .header()
            .native_invoices
            .load(std::sync::atomic::Ordering::Acquire);
        if pointer.is_null() {
            return Ok(false);
        }
        // SAFETY: this real retained task ref excludes its actual deallocator;
        // published invoice nodes and next links are immutable until then.
        let node = unsafe { &*pointer };
        if node.next.is_null() && node.same(scope) {
            Ok(true)
        } else {
            Err(bytes::native_funding::Error::ScopeMismatch)
        }
    }
    /// Attach ONLY already paid original ownership; no extraLayouts/F/T/Role,
    /// amount or base payer is accepted or inferred by this source primitive.
    ///
    /// # Safety
    /// Independently qualified named source prepaid this real Cell/invoice and
    /// exact driver Box backings from the SAME original. This actual task owns
    /// and physically frees those Boxes before its Cell deallocator. Default
    /// executor/type/caller provenance is a separate mandatory source proof;
    /// a ref, quote or Charge is not itself structural eligibility. Unknown
    /// custody retains the ENTIRE fee; refusal returns the SAME unsent owner.
    pub unsafe fn attach_prepaid_owner(
        &self,
        scope: &bytes::native_funding::ScopeRef,
        charge: bytes::native_funding::Charge,
    ) -> Result<(), (bytes::native_funding::Error, bytes::native_funding::Charge)> {
        use bytes::native_funding::Error;
        use std::sync::atomic::Ordering::{AcqRel, Acquire};
        let header = self.actual.as_ref().expect("source task").header();
        if !header.native_invoices.load(Acquire).is_null() {
            return Err((Error::ScopeMismatch, charge));
        }
        let pointer = Box::into_raw(crate::native_current_funding::TaskInvoice::from_prepaid(
            scope, charge,
        ));
        match header.native_invoices.compare_exchange(
            std::ptr::null_mut(),
            pointer,
            AcqRel,
            Acquire,
        ) {
            Ok(_) => Ok(()),
            Err(_) => {
                // SAFETY: losing source node was never linked; free its actual
                // complete Box before returning SAME already-paid owner.
                let node = unsafe { Box::from_raw(pointer) };
                Err((
                    Error::ScopeMismatch,
                    crate::native_current_funding::TaskInvoice::recover_prepaid(node),
                ))
            }
        }
    }
}
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Clone for NativeSendTaskOrigin {
    fn clone(&self) -> Self {
        let actual = self.actual.as_ref().expect("source task").clone();
        actual.clone().ref_inc();
        Self {
            actual: Some(actual),
        }
    }
}
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Drop for NativeSendTaskOrigin {
    fn drop(&mut self) {
        if let Some(actual) = self.actual.take() {
            if actual.state().ref_dec() {
                actual.dealloc();
            }
        }
    }
}
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl std::fmt::Debug for NativeSendTaskOrigin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeSendTaskOrigin { .. }")
    }
}
