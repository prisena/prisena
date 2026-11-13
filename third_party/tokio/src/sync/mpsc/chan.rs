use crate::loom::cell::UnsafeCell;
use crate::loom::future::AtomicWaker;
use crate::loom::sync::Arc;
use crate::loom::sync::atomic::AtomicUsize;
use crate::runtime::park::CachedParkThread;
use crate::sync::mpsc::error::TryRecvError;
use crate::sync::mpsc::{bounded, list, unbounded};
use crate::sync::notify::Notify;
use crate::util::cacheline::CachePadded;

use std::fmt;
use std::panic;
use std::process;
use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed, Release};
use std::task::Poll::{Pending, Ready};
use std::task::{Context, Poll, ready};

#[cfg(not(all(feature = "native-current-funding", not(loom))))]
pub(super) type ChanRef<T, S> = Arc<Chan<T, S>>;

#[cfg(all(feature = "native-current-funding", not(loom)))]
pub(super) struct ChanRef<T, S>(Option<Arc<Chan<T, S>>>);
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl<T, S> ChanRef<T, S> {
    fn new(value: Chan<T, S>) -> Self {
        Self(Some(Arc::new(value)))
    }
    fn ptr_eq(a: &Self, b: &Self) -> bool {
        Arc::ptr_eq(
            a.0.as_ref().expect("live chan"),
            b.0.as_ref().expect("live chan"),
        )
    }
}
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl<T, S> Clone for ChanRef<T, S> {
    fn clone(&self) -> Self {
        Self(Some(self.0.as_ref().expect("live chan").clone()))
    }
}
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl<T, S> std::ops::Deref for ChanRef<T, S> {
    type Target = Chan<T, S>;
    fn deref(&self) -> &Self::Target {
        self.0.as_ref().expect("live chan")
    }
}
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl<T, S: fmt::Debug> fmt::Debug for ChanRef<T, S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (**self).fmt(f)
    }
}
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl<T, S> Drop for ChanRef<T, S> {
    fn drop(&mut self) {
        let arc = match self.0.take() {
            Some(arc) => arc,
            None => return,
        };
        if arc.native_source_fault.load(Acquire) {
            std::mem::forget(arc);
            return;
        }
        let mut value = match Arc::into_inner(arc) {
            Some(value) => value,
            None => return,
        };
        let head = std::mem::replace(value.native_invoices.get_mut(), std::ptr::null_mut());
        // Arc::into_inner physically freed the actual Arc shell; destroy all
        // inner queue blocks, wakers and controls before its original fee.
        drop(value);
        unsafe { crate::native_current_funding::AllocationInvoice::after_actual_free(head) };
    }
}

/// Channel sender.
pub(crate) struct Tx<T, S> {
    inner: ChanRef<T, S>,
}

impl<T, S: fmt::Debug> fmt::Debug for Tx<T, S> {
    fn fmt(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt.debug_struct("Tx").field("inner", &self.inner).finish()
    }
}

/// Channel receiver.
pub(crate) struct Rx<T, S: Semaphore> {
    inner: ChanRef<T, S>,
}

impl<T, S: Semaphore + fmt::Debug> fmt::Debug for Rx<T, S> {
    fn fmt(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt.debug_struct("Rx").field("inner", &self.inner).finish()
    }
}

pub(crate) trait Semaphore {
    fn is_idle(&self) -> bool;

    fn add_permit(&self);

    fn add_permits(&self, n: usize);

    fn close(&self);

    fn is_closed(&self) -> bool;
}

pub(super) struct Chan<T, S> {
    /// Handle to the push half of the lock-free list.
    tx: CachePadded<list::Tx<T>>,

    /// Receiver waker. Notified when a value is pushed into the channel.
    rx_waker: CachePadded<AtomicWaker>,

    /// Notifies all tasks listening for the receiver being dropped.
    notify_rx_closed: Notify,

    /// Coordinates access to channel's capacity.
    semaphore: S,

    /// Tracks the number of outstanding sender handles.
    ///
    /// When this drops to zero, the send half of the channel is closed.
    tx_count: AtomicUsize,

    /// Tracks the number of outstanding weak sender handles.
    tx_weak_count: AtomicUsize,

    /// Only accessed by `Rx` handle.
    rx_fields: UnsafeCell<RxFields<T>>,

    #[cfg(all(feature = "native-current-funding", not(loom)))]
    native_invoices: std::cell::UnsafeCell<*mut crate::native_current_funding::AllocationInvoice>,
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    native_gate: crate::native_current_funding::NativeGate,
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    native_connection_base: std::sync::OnceLock<bytes::native_funding::ConnectionControlScopeRef>,
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    native_connection_ready: std::sync::atomic::AtomicBool,
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    native_source_scope: Option<bytes::native_funding::ScopeRef>,
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    native_source_limit: usize,
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    native_source_fault: std::sync::atomic::AtomicBool,
}

impl<T, S> fmt::Debug for Chan<T, S>
where
    S: fmt::Debug,
{
    fn fmt(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt.debug_struct("Chan")
            .field("tx", &*self.tx)
            .field("semaphore", &self.semaphore)
            .field("rx_waker", &*self.rx_waker)
            .field("tx_count", &self.tx_count)
            .field("rx_fields", &"...")
            .finish()
    }
}

/// Fields only accessed by `Rx` handle.
struct RxFields<T> {
    /// Channel receiver. This field is only accessed by the `Receiver` type.
    list: list::Rx<T>,

    /// `true` if `Rx::close` is called.
    rx_closed: bool,
}

impl<T> fmt::Debug for RxFields<T> {
    fn fmt(&self, fmt: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt.debug_struct("RxFields")
            .field("list", &self.list)
            .field("rx_closed", &self.rx_closed)
            .finish()
    }
}

unsafe impl<T: Send, S: Send> Send for Chan<T, S> {}
unsafe impl<T: Send, S: Sync> Sync for Chan<T, S> {}
impl<T, S> panic::RefUnwindSafe for Chan<T, S> {}
impl<T, S> panic::UnwindSafe for Chan<T, S> {}

pub(crate) fn channel<T, S: Semaphore>(semaphore: S) -> (Tx<T, S>, Rx<T, S>) {
    let (tx, rx) = list::channel();

    let chan = ChanRef::new(Chan {
        notify_rx_closed: Notify::new(),
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        native_invoices: std::cell::UnsafeCell::new(std::ptr::null_mut()),
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        native_gate: crate::native_current_funding::NativeGate::new(),
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        native_connection_base: std::sync::OnceLock::new(),
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        native_connection_ready: std::sync::atomic::AtomicBool::new(false),
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        native_source_scope: None,
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        native_source_limit: 0,
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        native_source_fault: std::sync::atomic::AtomicBool::new(false),
        tx: CachePadded::new(tx),
        semaphore,
        rx_waker: CachePadded::new(AtomicWaker::new()),
        tx_count: AtomicUsize::new(1),
        tx_weak_count: AtomicUsize::new(0),
        rx_fields: UnsafeCell::new(RxFields {
            list: rx,
            rx_closed: false,
        }),
    });

    (Tx::new(chan.clone()), Rx::new(chan))
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
pub(crate) fn channel_source_native<T, S: Semaphore>(
    semaphore: S,
    scope: &bytes::native_funding::ScopeRef,
    limit: usize,
) -> Result<(Tx<T, S>, Rx<T, S>), bytes::native_funding::Error> {
    use bytes::native_funding::{Error, IpcCharge, SourceOperation};
    if limit == 0 {
        return Err(Error::InvalidRequest);
    }
    let layout = std::alloc::Layout::new::<[usize; 2]>()
        .extend(std::alloc::Layout::new::<Chan<T, S>>())
        .map_err(|_| Error::Capacity)?
        .0
        .pad_to_align();
    let invoice = crate::native_current_funding::AllocationInvoice::new_source(
        layout,
        scope,
        IpcCharge::Control,
        SourceOperation::TokioMpscChannel,
    )?;
    let (tx, rx) = match list::channel_source_native(scope) {
        Ok(pair) => pair,
        Err(error) => {
            unsafe {
                crate::native_current_funding::AllocationInvoice::after_actual_free(Box::into_raw(
                    invoice,
                ))
            };
            return Err(error);
        }
    };
    // SAFETY: complete actual Chan layout and native inline Notify were paid
    // by independently admitted fixed caller before any source constructor.
    let chan = ChanRef::new(Chan {
        tx: CachePadded::new(tx),
        rx_waker: CachePadded::new(AtomicWaker::new()),
        notify_rx_closed: unsafe { Notify::from_prepaid_native_control() },
        semaphore,
        tx_count: AtomicUsize::new(1),
        tx_weak_count: AtomicUsize::new(0),
        rx_fields: UnsafeCell::new(RxFields {
            list: rx,
            rx_closed: false,
        }),
        native_invoices: std::cell::UnsafeCell::new(Box::into_raw(invoice)),
        native_gate: crate::native_current_funding::NativeGate::new(),
        native_connection_base: std::sync::OnceLock::new(),
        native_connection_ready: std::sync::atomic::AtomicBool::new(false),
        native_source_scope: Some(scope.clone()),
        native_source_limit: limit,
        native_source_fault: std::sync::atomic::AtomicBool::new(false),
    });
    Ok((Tx::new(chan.clone()), Rx::new(chan)))
}
// ===== impl Tx =====

impl<T, S> Tx<T, S> {
    fn new(chan: ChanRef<T, S>) -> Tx<T, S> {
        Tx { inner: chan }
    }

    #[cfg(all(feature = "native-current-funding", not(loom)))]
    pub(crate) fn native_requested_layouts()
    -> Result<[[bytes::native_funding::RequestedLayout; 2]; 2], bytes::native_funding::Error> {
        use bytes::native_funding::{Error, RequestedLayout, Role};
        use std::alloc::Layout;
        let chan = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Chan<T, S>>())
            .map_err(|_| Error::Capacity)?
            .0
            .pad_to_align();
        let invoice = RequestedLayout {
            role: Role::Invoice,
            layout: Layout::new::<crate::native_current_funding::AllocationInvoice>(),
        };
        Ok([
            [
                RequestedLayout {
                    role: Role::Shared,
                    layout: chan,
                },
                invoice,
            ],
            [
                RequestedLayout {
                    role: Role::Shared,
                    layout: Layout::new::<super::block::Block<T>>(),
                },
                invoice,
            ],
        ])
    }

    pub(super) fn strong_count(&self) -> usize {
        self.inner.tx_count.load(Acquire)
    }

    pub(super) fn weak_count(&self) -> usize {
        self.inner.tx_weak_count.load(Relaxed)
    }

    pub(super) fn downgrade(&self) -> ChanRef<T, S> {
        self.inner.increment_weak_count();

        self.inner.clone()
    }

    // Returns the upgraded channel or None if the upgrade failed.
    pub(super) fn upgrade(chan: ChanRef<T, S>) -> Option<Self> {
        let mut tx_count = chan.tx_count.load(Acquire);

        loop {
            if tx_count == 0 {
                // channel is closed
                return None;
            }

            match chan
                .tx_count
                .compare_exchange_weak(tx_count, tx_count + 1, AcqRel, Acquire)
            {
                Ok(_) => return Some(Tx { inner: chan }),
                Err(prev_count) => tx_count = prev_count,
            }
        }
    }

    pub(super) fn semaphore(&self) -> &S {
        &self.inner.semaphore
    }

    /// Send a message and notify the receiver.
    pub(crate) fn send(&self, value: T) {
        self.inner.send(value);
    }

    #[cfg(all(feature = "native-current-funding", not(loom)))]
    pub(crate) fn try_send_native(
        &self,
        value: T,
        scope: &bytes::native_funding::ScopeRef,
        ipc: bytes::native_funding::IpcCharge<'_>,
    ) -> Result<(), (bytes::native_funding::Error, T)> {
        let gate = self.inner.native_gate.lock();
        if self.inner.native_connection_base.get().is_some() {
            return Err((bytes::native_funding::Error::ScopeMismatch, value));
        }
        // SAFETY: this actual source gate excludes all other invoice writers.
        let head = unsafe { &mut *self.inner.native_invoices.get() };
        let layout = match std::alloc::Layout::new::<[usize; 2]>()
            .extend(std::alloc::Layout::new::<Chan<T, S>>())
        {
            Ok((layout, _)) => layout.pad_to_align(),
            Err(_) => return Err((bytes::native_funding::Error::Capacity, value)),
        };
        let mut cursor = *head;
        let mut same = false;
        while !cursor.is_null() {
            let node = unsafe { &*cursor };
            same |= match node.matches(scope, layout, bytes::native_funding::IpcCharge::Control) {
                Ok(same) => same,
                Err(error) => return Err((error, value)),
            };
            cursor = node.next;
        }
        if !same {
            // Chan is only a control shell. Its queue Block storage has the
            // separately explicit IPC classification supplied by actual caller.
            let mut node = match crate::native_current_funding::AllocationInvoice::new(
                layout,
                scope,
                bytes::native_funding::IpcCharge::Control,
            ) {
                Ok(node) => node,
                Err(error) => return Err((error, value)),
            };
            node.next = *head;
            *head = Box::into_raw(node);
        }
        drop(gate);
        self.inner.tx.try_push_native(value, scope, ipc)?;
        self.inner.rx_waker.wake();
        Ok(())
    }

    #[cfg(all(feature = "native-current-funding", not(loom)))]
    pub(crate) fn source_limit(&self) -> usize {
        self.inner.native_source_limit
    }
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    pub(crate) fn try_send_source_native(
        &self,
        value: T,
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<(), (bytes::native_funding::Error, T)> {
        if self.inner.native_source_fault.load(Acquire)
            || !self
                .inner
                .native_source_scope
                .as_ref()
                .is_some_and(|actual| actual.is_same_scope(scope))
        {
            return Err((bytes::native_funding::Error::ScopeMismatch, value));
        }
        self.inner.tx.try_push_source_native(value, scope)?;
        self.inner.rx_waker.wake();
        Ok(())
    }
    /// Wake the receive half
    pub(crate) fn wake_rx(&self) {
        self.inner.rx_waker.wake();
    }

    /// Returns `true` if senders belong to the same channel.
    pub(crate) fn same_channel(&self, other: &Self) -> bool {
        ChanRef::ptr_eq(&self.inner, &other.inner)
    }
}

impl<T, S: Semaphore> Tx<T, S> {
    pub(crate) fn is_closed(&self) -> bool {
        self.inner.semaphore.is_closed()
    }

    pub(crate) async fn closed(&self) {
        // In order to avoid a race condition, we first request a notification,
        // **then** check whether the semaphore is closed. If the semaphore is
        // closed the notification request is dropped.
        let notified = self.inner.notify_rx_closed.notified();

        if self.inner.semaphore.is_closed() {
            return;
        }
        notified.await;
    }
}

impl<T, S> Clone for Tx<T, S> {
    fn clone(&self) -> Tx<T, S> {
        // Using a Relaxed ordering here is sufficient as the caller holds a
        // strong ref to `self`, preventing a concurrent decrement to zero.
        self.inner.tx_count.fetch_add(1, Relaxed);

        Tx {
            inner: self.inner.clone(),
        }
    }
}

impl<T, S> Drop for Tx<T, S> {
    fn drop(&mut self) {
        if self.inner.tx_count.fetch_sub(1, AcqRel) != 1 {
            return;
        }

        // The source-only path prepaid the next closing slot before every
        // real item. Unknown missing capacity poisons and retains WHOLE Arc.
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        if let Some(scope) = self.inner.native_source_scope.as_ref() {
            if self.inner.tx.close_source_prepaid(scope).is_err() {
                let _ = scope.mark_source_fault();
                self.inner.native_source_fault.store(true, Release);
            }
            self.wake_rx();
            return;
        }
        // Close the list, which sends a `Close` message
        self.inner.tx.close();

        // Notify the receiver
        self.wake_rx();
    }
}

// ===== impl Rx =====

impl<T, S: Semaphore> Rx<T, S> {
    fn new(chan: ChanRef<T, S>) -> Rx<T, S> {
        Rx { inner: chan }
    }

    pub(crate) fn close(&mut self) {
        self.inner.rx_fields.with_mut(|rx_fields_ptr| {
            let rx_fields = unsafe { &mut *rx_fields_ptr };

            if rx_fields.rx_closed {
                return;
            }

            rx_fields.rx_closed = true;
        });

        self.inner.semaphore.close();
        self.inner.notify_rx_closed.notify_waiters();
    }

    pub(crate) fn is_closed(&self) -> bool {
        // There two internal states that can represent a closed channel
        //
        //  1. When `close` is called.
        //  In this case, the inner semaphore will be closed.
        //
        //  2. When all senders are dropped.
        //  In this case, the semaphore remains unclosed, and the `index` in the list won't
        //  reach the tail position. It is necessary to check the list if the last block is
        //  `closed`.
        self.inner.semaphore.is_closed() || self.inner.tx_count.load(Acquire) == 0
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.inner.rx_fields.with(|rx_fields_ptr| {
            let rx_fields = unsafe { &*rx_fields_ptr };
            rx_fields.list.is_empty(&self.inner.tx)
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.inner.rx_fields.with(|rx_fields_ptr| {
            let rx_fields = unsafe { &*rx_fields_ptr };
            rx_fields.list.len(&self.inner.tx)
        })
    }

    /// Receive the next value
    pub(crate) fn recv(&mut self, cx: &mut Context<'_>) -> Poll<Option<T>> {
        use super::block::Read;

        ready!(crate::trace::trace_leaf());

        // Keep track of task budget
        let coop = ready!(crate::task::coop::poll_proceed(cx));

        self.inner.rx_fields.with_mut(|rx_fields_ptr| {
            let rx_fields = unsafe { &mut *rx_fields_ptr };

            macro_rules! try_recv {
                () => {
                    match rx_fields.list.pop(&self.inner.tx) {
                        Some(Read::Value(value)) => {
                            self.inner.semaphore.add_permit();
                            coop.made_progress();
                            return Ready(Some(value));
                        }
                        Some(Read::Closed) => {
                            // A channel is closed when all tx handles are
                            // dropped. Dropping a tx handle releases memory,
                            // which ensures that if dropping the tx handle is
                            // visible, then all messages sent are also visible.
                            debug_assert!(self.inner.semaphore.is_idle());
                            coop.made_progress();
                            return Ready(None);
                        }
                        None => {} // fall through
                    }
                };
            }

            try_recv!();

            self.inner.rx_waker.register_by_ref(cx.waker());

            // It is possible that a value was pushed between attempting to read
            // and registering the task, so we have to check the channel a
            // second time here.
            try_recv!();

            if rx_fields.rx_closed && self.inner.semaphore.is_idle() {
                coop.made_progress();
                Ready(None)
            } else {
                Pending
            }
        })
    }

    /// Receives up to `limit` values into `buffer`
    ///
    /// For `limit > 0`, receives up to limit values into `buffer`.
    /// For `limit == 0`, immediately returns Ready(0).
    pub(crate) fn recv_many(
        &mut self,
        cx: &mut Context<'_>,
        buffer: &mut Vec<T>,
        limit: usize,
    ) -> Poll<usize> {
        use super::block::Read;

        ready!(crate::trace::trace_leaf());

        // Keep track of task budget
        let coop = ready!(crate::task::coop::poll_proceed(cx));

        if limit == 0 {
            coop.made_progress();
            return Ready(0usize);
        }

        let mut remaining = limit;
        let initial_length = buffer.len();

        self.inner.rx_fields.with_mut(|rx_fields_ptr| {
            let rx_fields = unsafe { &mut *rx_fields_ptr };
            macro_rules! try_recv {
                () => {
                    while remaining > 0 {
                        match rx_fields.list.pop(&self.inner.tx) {
                            Some(Read::Value(value)) => {
                                remaining -= 1;
                                buffer.push(value);
                            }

                            Some(Read::Closed) => {
                                let number_added = buffer.len() - initial_length;
                                if number_added > 0 {
                                    self.inner.semaphore.add_permits(number_added);
                                }
                                // A channel is closed when all tx handles are
                                // dropped. Dropping a tx handle releases memory,
                                // which ensures that if dropping the tx handle is
                                // visible, then all messages sent are also visible.
                                debug_assert!(self.inner.semaphore.is_idle());
                                coop.made_progress();
                                return Ready(number_added);
                            }

                            None => {
                                break; // fall through
                            }
                        }
                    }
                    let number_added = buffer.len() - initial_length;
                    if number_added > 0 {
                        self.inner.semaphore.add_permits(number_added);
                        coop.made_progress();
                        return Ready(number_added);
                    }
                };
            }

            try_recv!();

            self.inner.rx_waker.register_by_ref(cx.waker());

            // It is possible that a value was pushed between attempting to read
            // and registering the task, so we have to check the channel a
            // second time here.
            try_recv!();

            if rx_fields.rx_closed && self.inner.semaphore.is_idle() {
                debug_assert_eq!(buffer.len(), initial_length);
                coop.made_progress();
                Ready(0usize)
            } else {
                Pending
            }
        })
    }

    /// Try to receive the next value.
    pub(crate) fn try_recv(&mut self) -> Result<T, TryRecvError> {
        use super::list::TryPopResult;

        self.inner.rx_fields.with_mut(|rx_fields_ptr| {
            let rx_fields = unsafe { &mut *rx_fields_ptr };

            macro_rules! try_recv {
                () => {
                    match rx_fields.list.try_pop(&self.inner.tx) {
                        TryPopResult::Ok(value) => {
                            self.inner.semaphore.add_permit();
                            return Ok(value);
                        }
                        TryPopResult::Closed => return Err(TryRecvError::Disconnected),
                        // If close() was called, an empty queue should report Disconnected.
                        TryPopResult::Empty
                            if rx_fields.rx_closed && self.inner.semaphore.is_idle() =>
                        {
                            return Err(TryRecvError::Disconnected)
                        }
                        TryPopResult::Empty => return Err(TryRecvError::Empty),
                        TryPopResult::Busy => {} // fall through
                    }
                };
            }

            try_recv!();

            // If a previous `poll_recv` call has set a waker, we wake it here.
            // This allows us to put our own CachedParkThread waker in the
            // AtomicWaker slot instead.
            //
            // This is not a spurious wakeup to `poll_recv` since we just got a
            // Busy from `try_pop`, which only happens if there are messages in
            // the queue.
            self.inner.rx_waker.wake();

            // Park the thread until the problematic send has completed.
            let mut park = CachedParkThread::new();
            let waker = park.waker().unwrap();
            loop {
                self.inner.rx_waker.register_by_ref(&waker);
                // It is possible that the problematic send has now completed,
                // so we have to check for messages again.
                try_recv!();
                park.park();
            }
        })
    }

    pub(super) fn semaphore(&self) -> &S {
        &self.inner.semaphore
    }

    pub(super) fn sender_strong_count(&self) -> usize {
        self.inner.tx_count.load(Acquire)
    }

    pub(super) fn sender_weak_count(&self) -> usize {
        self.inner.tx_weak_count.load(Relaxed)
    }
}

impl<T, S: Semaphore> Drop for Rx<T, S> {
    fn drop(&mut self) {
        use super::block::Read::Value;

        self.close();

        self.inner.rx_fields.with_mut(|rx_fields_ptr| {
            let rx_fields = unsafe { &mut *rx_fields_ptr };
            struct Guard<'a, T, S: Semaphore> {
                list: &'a mut list::Rx<T>,
                tx: &'a list::Tx<T>,
                sem: &'a S,
            }

            impl<'a, T, S: Semaphore> Guard<'a, T, S> {
                fn drain(&mut self) {
                    // call T's destructor.
                    while let Some(Value(_)) = self.list.pop(self.tx) {
                        self.sem.add_permit();
                    }
                }
            }

            impl<'a, T, S: Semaphore> Drop for Guard<'a, T, S> {
                fn drop(&mut self) {
                    self.drain();
                }
            }

            let mut guard = Guard {
                list: &mut rx_fields.list,
                tx: &self.inner.tx,
                sem: &self.inner.semaphore,
            };

            // When Rx is dropped, there is nothing for a task to poll anymore.
            // This means we can drop our waker to potentially free up resources.
            // Do so before draining the channel where panics may occur.
            self.inner.rx_waker.take_waker();

            guard.drain();
        });
    }
}

// ===== impl Chan =====

impl<T, S> Chan<T, S> {
    fn send(&self, value: T) {
        // Push the value
        self.tx.push(value);

        // Notify the rx task
        self.rx_waker.wake();
    }

    pub(super) fn decrement_weak_count(&self) {
        self.tx_weak_count.fetch_sub(1, Relaxed);
    }

    pub(super) fn increment_weak_count(&self) {
        self.tx_weak_count.fetch_add(1, Relaxed);
    }

    pub(super) fn strong_count(&self) -> usize {
        self.tx_count.load(Acquire)
    }

    pub(super) fn weak_count(&self) -> usize {
        self.tx_weak_count.load(Relaxed)
    }
}

impl<T, S> Drop for Chan<T, S> {
    fn drop(&mut self) {
        use super::block::Read::Value;

        // Safety: the only owner of the rx fields is Chan, and being
        // inside its own Drop means we're the last ones to touch it.
        self.rx_fields.with_mut(|rx_fields_ptr| {
            let rx_fields = unsafe { &mut *rx_fields_ptr };

            while let Some(Value(_)) = rx_fields.list.pop(&self.tx) {}
            unsafe { rx_fields.list.free_blocks() };
        });
    }
}

// ===== impl Semaphore for (::Semaphore, capacity) =====

impl Semaphore for bounded::Semaphore {
    fn add_permit(&self) {
        self.semaphore.release(1);
    }

    fn add_permits(&self, n: usize) {
        self.semaphore.release(n)
    }

    fn is_idle(&self) -> bool {
        self.semaphore.available_permits() == self.bound
    }

    fn close(&self) {
        self.semaphore.close();
    }

    fn is_closed(&self) -> bool {
        self.semaphore.is_closed()
    }
}

// ===== impl Semaphore for AtomicUsize =====

impl Semaphore for unbounded::Semaphore {
    fn add_permit(&self) {
        let prev = self.0.fetch_sub(2, Release);

        if prev >> 1 == 0 {
            // Something went wrong
            process::abort();
        }
    }

    fn add_permits(&self, n: usize) {
        let prev = self.0.fetch_sub(n << 1, Release);

        if (prev >> 1) < n {
            // Something went wrong
            process::abort();
        }
    }

    fn is_idle(&self) -> bool {
        self.0.load(Acquire) >> 1 == 0
    }

    fn close(&self) {
        self.0.fetch_or(1, Release);
    }

    fn is_closed(&self) -> bool {
        self.0.load(Acquire) & 1 == 1
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Chan<super::NativeMessagePtr, bounded::Semaphore> {
    fn try_adopt_connection_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), bytes::native_funding::Error> {
        use crate::native_current_funding::AllocationInvoice;
        use bytes::native_funding::{Error, IpcCharge};
        let _gate = self.native_gate.lock();
        if let Some(existing) = self.native_connection_base.get() {
            super::NativeMessagePtr::scope_matches(Some(existing), base)?;
            if self.native_connection_ready.load(Acquire) {
                return Ok(());
            }
        }
        let layout = Tx::<super::NativeMessagePtr, bounded::Semaphore>::native_requested_layouts()?
            [0][0]
            .layout;
        // SAFETY: concrete pointer-only queue controls are the exact selected
        // structural family. Generic T/F and IPC/payload never enter this hook.
        let scope = unsafe { base.as_source_scope() };
        // SAFETY: the existing invoice gate exclusively owns this source chain.
        let head = unsafe { &mut *self.native_invoices.get() };
        if !head.is_null() {
            // SAFETY: this live source node is protected by the same gate.
            let existing = unsafe { &**head };
            if !existing.next.is_null() || !existing.matches(scope, layout, IpcCharge::Control)? {
                return Err(Error::ScopeMismatch);
            }
        }
        // Bind even an interrupted partial adoption to the SAME actual base;
        // generic current send cannot refinance its already installed invoices.
        if self.native_connection_base.get().is_none() {
            self.native_connection_base
                .set(base.clone())
                .map_err(|_| Error::ScopeMismatch)?;
        }
        if head.is_null() {
            *head = Box::into_raw(AllocationInvoice::new(layout, scope, IpcCharge::Control)?);
        }
        self.tx.try_adopt_connection_base(base)?;
        self.native_connection_ready.store(true, Release);
        Ok(())
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Tx<super::NativeMessagePtr, bounded::Semaphore> {
    pub(super) fn try_adopt_connection_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), bytes::native_funding::Error> {
        self.inner.try_adopt_connection_base(base)
    }

    pub(super) fn try_send_connection_base(
        &self,
        value: super::NativeMessagePtr,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), (bytes::native_funding::Error, super::NativeMessagePtr)> {
        if let Err(error) =
            super::NativeMessagePtr::scope_matches(self.inner.native_connection_base.get(), base)
        {
            return Err((error, value));
        }
        if !self.inner.native_connection_ready.load(Acquire) {
            return Err((bytes::native_funding::Error::UnknownOwnership, value));
        }
        self.inner.tx.try_push_connection_base(value, base)?;
        self.inner.rx_waker.wake();
        Ok(())
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Rx<super::NativeMessagePtr, bounded::Semaphore> {
    pub(super) fn try_adopt_connection_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), bytes::native_funding::Error> {
        self.inner.try_adopt_connection_base(base)
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Chan<super::NativeMessagePtr, unbounded::Semaphore> {
    fn try_adopt_connection_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), bytes::native_funding::Error> {
        use crate::native_current_funding::AllocationInvoice;
        use bytes::native_funding::{Error, IpcCharge};
        let _gate = self.native_gate.lock();
        if let Some(existing) = self.native_connection_base.get() {
            super::NativeMessagePtr::scope_matches(Some(existing), base)?;
            if self.native_connection_ready.load(Acquire) {
                return Ok(());
            }
        }
        let layout =
            Tx::<super::NativeMessagePtr, unbounded::Semaphore>::native_requested_layouts()?[0][0]
                .layout;
        // SAFETY: concrete pointer-only queue controls are the exact selected
        // structural family. Generic T/F and IPC/payload never enter this hook.
        let scope = unsafe { base.as_source_scope() };
        // SAFETY: the existing invoice gate exclusively owns this source chain.
        let head = unsafe { &mut *self.native_invoices.get() };
        if !head.is_null() {
            // SAFETY: this live source node is protected by the same gate.
            let existing = unsafe { &**head };
            if !existing.next.is_null() || !existing.matches(scope, layout, IpcCharge::Control)? {
                return Err(Error::ScopeMismatch);
            }
        }
        // Bind even an interrupted partial adoption to the SAME actual base;
        // generic current send cannot refinance its already installed invoices.
        if self.native_connection_base.get().is_none() {
            self.native_connection_base
                .set(base.clone())
                .map_err(|_| Error::ScopeMismatch)?;
        }
        if head.is_null() {
            *head = Box::into_raw(AllocationInvoice::new(layout, scope, IpcCharge::Control)?);
        }
        self.tx.try_adopt_connection_base(base)?;
        self.native_connection_ready.store(true, Release);
        Ok(())
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Tx<super::NativeMessagePtr, unbounded::Semaphore> {
    pub(super) fn try_adopt_connection_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), bytes::native_funding::Error> {
        self.inner.try_adopt_connection_base(base)
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Rx<super::NativeMessagePtr, unbounded::Semaphore> {
    pub(super) fn try_adopt_connection_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), bytes::native_funding::Error> {
        self.inner.try_adopt_connection_base(base)
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
impl Tx<super::NativeMessagePtr, unbounded::Semaphore> {
    pub(super) fn try_send_source_pointer(
        &self,
        value: super::NativeMessagePtr,
        require_base: bool,
    ) -> Result<(), (bytes::native_funding::Error, super::NativeMessagePtr)> {
        use bytes::native_funding::Error;
        let _gate = self.inner.native_gate.lock();
        match self.inner.native_connection_base.get() {
            Some(base) if self.inner.native_connection_ready.load(Acquire) => {
                self.inner.tx.try_push_connection_base(value, base)?;
            }
            // The queue still has ordinary origin, or interrupted cold
            // adoption never published native readiness. Only actual ordinary
            // source traffic may proceed; genuine-current sends refuse.
            _ if !require_base => self.inner.tx.push(value),
            _ => return Err((Error::UnknownOwnership, value)),
        }
        self.inner.rx_waker.wake();
        Ok(())
    }
}
