use super::*;


use std::convert::Infallible;
use std::fmt;
use std::marker::PhantomData;
use std::ops;

/// Storage for streams
#[derive(Debug)]
pub(super) struct Store {
    slab: super::store_slots::StreamSlots,
}

/// "Pointer" to an entry in the store
pub(super) struct Ptr<'a> {
    key: Key,
    store: &'a mut Store,
}

/// References an entry in the store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key {
    index: SlabIndex,
    /// Keep the stream ID in the key as an ABA guard, since slab indices
    /// could be re-used with a new stream.
    stream_id: StreamId,
}

// We can never have more than `StreamId::MAX` streams in the store,
// so we can save a smaller index (u32 vs usize).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SlabIndex(u32);

pub(super) struct Queue<N> {
    indices: Option<store::Indices>,
    _p: PhantomData<N>,
}

pub(super) trait Next {
    fn next(stream: &Stream) -> Option<Key>;

    fn set_next(stream: &mut Stream, key: Option<Key>);

    fn take_next(stream: &mut Stream) -> Option<Key>;

    fn is_queued(stream: &Stream) -> bool;

    fn set_queued(stream: &mut Stream, val: bool);
}

/// A linked list
#[derive(Debug, Clone, Copy)]
struct Indices {
    pub head: Key,
    pub tail: Key,
}

pub(super) enum Entry<'a> {
    Occupied(OccupiedEntry),
    Vacant(VacantEntry<'a>),
}

pub(super) struct OccupiedEntry { key: Key }
pub(super) struct VacantEntry<'a> { store: &'a mut Store, id: StreamId }

pub(super) trait Resolve {
    fn resolve(&mut self, key: Key) -> Ptr<'_>;
}

// ===== impl Store =====

impl Store {
    pub fn new() -> Self {
        Store {
            slab: super::store_slots::StreamSlots::new(),
        }
    }

    pub fn find_mut(&mut self, id: &StreamId) -> Option<Ptr<'_>> {
        let index = SlabIndex(self.slab.find(*id)? as u32);

        Some(Ptr {
            key: Key {
                index,
                stream_id: *id,
            },
            store: self,
        })
    }

    pub fn insert(&mut self, id: StreamId, val: Stream) -> Result<Ptr<'_>, bytes::native_funding::Error> {
        self.insert_owned(id, StreamOwner::ordinary(val))
    }

    pub(super) fn insert_owned(&mut self, id: StreamId, val: StreamOwner) -> Result<Ptr<'_>, bytes::native_funding::Error> {
        assert!(self.slab.find(id).is_none());
        let index = SlabIndex(self.slab.insert(val)? as u32);

        Ok(Ptr {
            key: Key {
                index,
                stream_id: id,
            },
            store: self,
        })
    }

    // None is an unknown physical stream; Some(None) is an actually known
    // ordinary StreamCell; Some(Some(scope)) is its already-paid original.
    // This source identity lookup constructs no Frame/bytes/account/payer.
    pub(super) fn native_scope_for_frame(&self,id:StreamId)->Option<Option<bytes::native_funding::ScopeRef>>{
        let index=self.slab.find(id)?;let owner=self.slab.get(index)?;
        if owner.id!=id{return None;}Some(owner.scope().cloned())
    }
    pub(super) fn check_native_stream_scope(&self, key: Key, scope: &bytes::native_funding::ScopeRef) -> bool {
        self.slab.get(key.index.0 as usize).map_or(false, |owner| {
            owner.id == key.stream_id && owner.scope().map_or(false, |old| old.is_same_scope(scope))
        })
    }

    pub fn find_entry(&mut self, id: StreamId) -> Entry<'_> {
        match self.slab.find(id) {
            Some(index) => Entry::Occupied(OccupiedEntry { key: Key { index: SlabIndex(index as u32), stream_id: id } }),
            None => Entry::Vacant(VacantEntry { store: self, id }),
        }
    }
    pub(super) fn source_fee_owner_4_8(&self)->Result<usize,bytes::native_funding::Error>{self.slab.source_fee_owner_4_8()}
    pub(super) fn source_allocations_4_8(&self)->Result<[(usize,std::alloc::Layout);2],bytes::native_funding::Error>{self.slab.source_allocations_4_8()}
    pub(super) fn source_capacity(&self) -> usize { self.slab.capacity() }
    pub(super) fn try_adopt_known_4_8(&mut self, base: &bytes::native_funding::ConnectionControlScopeRef)
        -> Result<usize, bytes::native_funding::Error> {
        let actual = self.slab.capacity();
        if actual != 0 && actual != 4 && actual != 8 { return Err(bytes::native_funding::Error::ScopeMismatch); }
        self.slab.adopt(base)?;
        Ok(actual)
    }
    pub(super) fn try_adopt_connection_base(&mut self, base: &bytes::native_funding::ConnectionControlScopeRef)
        -> Result<(), bytes::native_funding::Error> { self.slab.adopt(base) }

    #[allow(clippy::blocks_in_conditions)]
    pub(crate) fn for_each<F>(&mut self, mut f: F)
    where
        F: FnMut(Ptr),
    {
        match self.try_for_each(|ptr| {
            f(ptr);
            Ok::<_, Infallible>(())
        }) {
            Ok(()) => (),
            #[allow(unused)]
            Err(infallible) => match infallible {},
        }
    }

    pub fn try_for_each<F, E>(&mut self, mut f: F) -> Result<(), E>
    where
        F: FnMut(Ptr) -> Result<(), E>,
    {
        let mut len = self.slab.active_len();
        let mut i = 0;

        while i < len {
            // Get the key by index, this makes the borrow checker happy
            let (stream_id, index) = {
                let (stream_id, index) = self.slab.active_at(i).unwrap();
                (stream_id, SlabIndex(index as u32))
            };

            f(Ptr {
                key: Key { index, stream_id },
                store: self,
            })?;

            // TODO: This logic probably could be better...
            let new_len = self.slab.active_len();

            if new_len < len {
                debug_assert!(new_len == len - 1);
                len -= 1;
            } else {
                i += 1;
            }
        }

        Ok(())
    }
}

impl Resolve for Store {
    fn resolve(&mut self, key: Key) -> Ptr<'_> {
        Ptr { key, store: self }
    }
}

impl ops::Index<Key> for Store {
    type Output = Stream;

    fn index(&self, key: Key) -> &Self::Output {
        self.slab
            .get(key.index.0 as usize)
            .filter(|s| s.id == key.stream_id)
            .unwrap_or_else(|| {
                panic!("dangling store key for stream_id={:?}", key.stream_id);
            })
    }
}

impl ops::IndexMut<Key> for Store {
    fn index_mut(&mut self, key: Key) -> &mut Self::Output {
        self.slab
            .get_mut(key.index.0 as usize)
            .filter(|s| s.id == key.stream_id)
            .unwrap_or_else(|| {
                panic!("dangling store key for stream_id={:?}", key.stream_id);
            })
    }
}

impl Store {
    #[cfg(feature = "unstable")]
    pub fn num_active_streams(&self) -> usize {
        self.slab.active_len()
    }

    #[cfg(feature = "unstable")]
    pub fn num_wired_streams(&self) -> usize {
        self.slab.len()
    }
}

// While running h2 unit/integration tests, enable this debug assertion.
//
// In practice, we don't need to ensure this. But the integration tests
// help to make sure we've cleaned up in cases where we could (like, the
// runtime isn't suddenly dropping the task for unknown reasons).
#[cfg(feature = "unstable")]
impl Drop for Store {
    fn drop(&mut self) {
        use std::thread;

        if !thread::panicking() {
            debug_assert!(self.slab.is_empty());
        }
    }
}

// ===== impl Queue =====

impl<N> Queue<N>
where
    N: Next,
{
    pub fn new() -> Self {
        Queue {
            indices: None,
            _p: PhantomData,
        }
    }

    pub fn take(&mut self) -> Self {
        Queue {
            indices: self.indices.take(),
            _p: PhantomData,
        }
    }

    /// Queue the stream.
    ///
    /// If the stream is already contained by the list, return `false`.
    pub fn push(&mut self, stream: &mut store::Ptr) -> bool {
        tracing::trace!("Queue::push_back");

        if N::is_queued(stream) {
            tracing::trace!(" -> already queued");
            return false;
        }

        N::set_queued(stream, true);

        // The next pointer shouldn't be set
        debug_assert!(N::next(stream).is_none());

        // Queue the stream
        match self.indices {
            Some(ref mut idxs) => {
                tracing::trace!(" -> existing entries");

                // Update the current tail node to point to `stream`
                let key = stream.key();
                N::set_next(&mut stream.resolve(idxs.tail), Some(key));

                // Update the tail pointer
                idxs.tail = stream.key();
            }
            None => {
                tracing::trace!(" -> first entry");
                self.indices = Some(store::Indices {
                    head: stream.key(),
                    tail: stream.key(),
                });
            }
        }

        true
    }

    /// Roll back the tail appended by this same locked operation before its
    /// fallible frame constructor. No other membership may have changed.
    pub fn rollback_tail(&mut self, stream: &mut store::Ptr) {
        let key = stream.key();
        let mut indices = self.indices.expect("newly appended queue tail");
        assert_eq!(indices.tail, key);
        assert!(N::is_queued(stream));
        assert!(N::next(stream).is_none());
        if indices.head == key {
            self.indices = None;
        } else {
            let mut previous = indices.head;
            loop {
                let next = N::next(&stream.resolve(previous))
                    .expect("connected predecessor of newly appended tail");
                if next == key {
                    N::set_next(&mut stream.resolve(previous), None);
                    indices.tail = previous;
                    self.indices = Some(indices);
                    break;
                }
                previous = next;
            }
        }
        N::set_queued(stream, false);
    }

    /// Queue the stream
    ///
    /// If the stream is already contained by the list, return `false`.
    pub fn push_front(&mut self, stream: &mut store::Ptr) -> bool {
        tracing::trace!("Queue::push_front");

        if N::is_queued(stream) {
            tracing::trace!(" -> already queued");
            return false;
        }

        N::set_queued(stream, true);

        // The next pointer shouldn't be set
        debug_assert!(N::next(stream).is_none());

        // Queue the stream
        match self.indices {
            Some(ref mut idxs) => {
                tracing::trace!(" -> existing entries");

                // Update the provided stream to point to the head node
                let head_key = stream.resolve(idxs.head).key();
                N::set_next(stream, Some(head_key));

                // Update the head pointer
                idxs.head = stream.key();
            }
            None => {
                tracing::trace!(" -> first entry");
                self.indices = Some(store::Indices {
                    head: stream.key(),
                    tail: stream.key(),
                });
            }
        }

        true
    }

    pub fn pop<'a, R>(&mut self, store: &'a mut R) -> Option<store::Ptr<'a>>
    where
        R: Resolve,
    {
        if let Some(mut idxs) = self.indices {
            let mut stream = store.resolve(idxs.head);

            if idxs.head == idxs.tail {
                assert!(N::next(&stream).is_none());
                self.indices = None;
            } else {
                idxs.head = N::take_next(&mut stream).unwrap();
                self.indices = Some(idxs);
            }

            debug_assert!(N::is_queued(&stream));
            N::set_queued(&mut stream, false);

            return Some(stream);
        }

        None
    }

    pub fn is_empty(&self) -> bool {
        self.indices.is_none()
    }

    pub fn pop_if<'a, R, F>(&mut self, store: &'a mut R, f: F) -> Option<store::Ptr<'a>>
    where
        R: Resolve,
        F: Fn(&Stream) -> bool,
    {
        if let Some(idxs) = self.indices {
            let should_pop = f(&store.resolve(idxs.head));
            if should_pop {
                return self.pop(store);
            }
        }

        None
    }
}

impl<N> fmt::Debug for Queue<N> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Queue")
            .field("indices", &self.indices)
            // skip phantom data
            .finish()
    }
}

// ===== impl Ptr =====

impl<'a> Ptr<'a> {
    pub(super) fn native_scope(&self)->Option<bytes::native_funding::ScopeRef>{self.store.slab.get(self.key.index.0 as usize).filter(|owner|owner.id==self.key.stream_id).and_then(|owner|owner.scope().cloned())}

    /// Returns the Key associated with the stream
    pub fn key(&self) -> Key {
        self.key
    }

    pub fn store_mut(&mut self) -> &mut Store {
        self.store
    }

    /// Remove the stream from the store
    pub fn remove(self) -> StreamId {
        // The stream must have been unlinked before this point
        debug_assert!(self.store.slab.find(self.key.stream_id).is_none());

        // Remove the stream state
        let stream = self.store.slab.remove(self.key.index.0 as usize);
        assert_eq!(stream.id, self.key.stream_id);
        stream.id
    }

    /// Remove the StreamId -> stream state association.
    ///
    /// This will effectively remove the stream as far as the H2 protocol is
    /// concerned.
    pub fn unlink(&mut self) {
        self.store.slab.unlink(self.key.index.0 as usize);
    }
}

impl<'a> Resolve for Ptr<'a> {
    fn resolve(&mut self, key: Key) -> Ptr<'_> {
        Ptr {
            key,
            store: &mut *self.store,
        }
    }
}

impl<'a> ops::Deref for Ptr<'a> {
    type Target = Stream;

    fn deref(&self) -> &Stream {
        &self.store[self.key]
    }
}

impl<'a> ops::DerefMut for Ptr<'a> {
    fn deref_mut(&mut self) -> &mut Stream {
        &mut self.store[self.key]
    }
}

impl<'a> fmt::Debug for Ptr<'a> {
    fn fmt(&self, fmt: &mut fmt::Formatter) -> fmt::Result {
        (**self).fmt(fmt)
    }
}

// ===== impl OccupiedEntry =====

impl OccupiedEntry { pub fn key(&self) -> Key { self.key } }

impl<'a> VacantEntry<'a> {
    pub fn insert(self, value: Stream) -> Result<Key, bytes::native_funding::Error> {
        self.insert_owned(StreamOwner::ordinary(value))
    }
    pub(super) fn insert_owned(self, value: StreamOwner) -> Result<Key, bytes::native_funding::Error> {
        Ok(self.store.insert_owned(self.id, value)?.key())
    }
}

// Every store slot owns a fixed pointer. Ordinary and native streams use the
// SAME store/queues; native per-call state never moves into base slab payload.
pub(super) struct StreamOwner(Option<Box<StreamCell>>);
struct StreamCell {
    stream: std::mem::ManuallyDrop<Stream>,
    payment: std::mem::ManuallyDrop<Option<bytes::native_funding::Charge>>,
    scope: std::mem::ManuallyDrop<Option<bytes::native_funding::ScopeRef>>,
}
pub(crate) fn native_stream_state_requested_layouts() -> [bytes::native_funding::RequestedLayout; 1] {
    [bytes::native_funding::RequestedLayout {
        role: bytes::native_funding::Role::Backing,
        layout: std::alloc::Layout::new::<StreamCell>(),
    }]
}
impl StreamOwner {
    pub(super) fn ordinary(stream: Stream) -> Self {
        Self(Some(Box::new(StreamCell {
            stream: std::mem::ManuallyDrop::new(stream),
            payment: std::mem::ManuallyDrop::new(None),
            scope: std::mem::ManuallyDrop::new(None),
        })))
    }
    pub(super) fn new_native(
        scope: &bytes::native_funding::ScopeRef,
        id: StreamId,
        send_window: WindowSize,
        recv_window: WindowSize,
    ) -> Result<Self, bytes::native_funding::Error> {
        // Actual per-call state fields are stream/flow counters, source binding,
        // Wakers and queue links, with NO inline frame/header/body byte buffer.
        // Their referenced payload backings retain independent original IPC.
        let actual = native_stream_state_requested_layouts();
        let payment = scope.reserve_request(bytes::native_funding::AllocationRequest {
            actual: &actual, ipc: bytes::native_funding::IpcCharge::Control,
        })?;
        // Even the actual Stream value is constructed only AFTER its SAME
        // original complete Cell Box payment. Never post-hoc adopt new state.
        let stream = Stream::new(id, send_window, recv_window);
        Ok(Self(Some(Box::new(StreamCell {
            stream: std::mem::ManuallyDrop::new(stream),
            payment: std::mem::ManuallyDrop::new(Some(payment)),
            scope: std::mem::ManuallyDrop::new(Some(scope.clone())),
        }))))
    }
    fn scope(&self) -> Option<&bytes::native_funding::ScopeRef> {
        self.0.as_ref().expect("owned stream Cell").scope.as_ref()
    }
}
impl ops::Deref for StreamOwner {
    type Target = Stream;
    fn deref(&self) -> &Stream { &self.0.as_ref().expect("owned stream Cell").stream }
}
impl ops::DerefMut for StreamOwner {
    fn deref_mut(&mut self) -> &mut Stream { &mut self.0.as_mut().expect("owned stream Cell").stream }
}
impl fmt::Debug for StreamOwner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { fmt::Debug::fmt(&**self, f) }
}
impl Drop for StreamOwner {
    fn drop(&mut self) {
        #[inline(never)]
        #[allow(clippy::boxed_local)]
        fn unbox(cell: Box<StreamCell>) -> StreamCell { *cell }
        if let Some(cell) = self.0.take() {
            // Actual complete Cell allocation is physically gone BEFORE Stream
            // fields/Wakers/bindings, then original payment and scope aliases.
            let mut cell = unbox(cell);
            // SAFETY: this unique source owner took its sole actual Cell Box;
            // field was initialized once and cannot escape through safe Store.
            drop(unsafe { std::mem::ManuallyDrop::take(&mut cell.stream) });
            // SAFETY: stream is fully destroyed and complete Box really freed;
            // a panicking Stream destructor leaves these entire owners retained.
            drop(unsafe { std::mem::ManuallyDrop::take(&mut cell.payment) });
            // SAFETY: canonical same-source link follows its original fee.
            drop(unsafe { std::mem::ManuallyDrop::take(&mut cell.scope) });
        }
    }
}


#[cfg(test)]
mod native_stream_box_tests {
    use super::*;
    use crate::native_current::stream_box_probe as probe;
    use bytes::native_funding::{AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, ScopeRef};
    use std::sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}};
    #[derive(Default)]
    struct Current { refused: AtomicBool, live: AtomicUsize }
    struct Paid { original: Arc<Current>, bytes: usize }
    // SAFETY: finite component fixture only; actual private Cell layout and
    // same original debit, with a real System deallocation oracle before credit.
    unsafe impl AllocationOwner for Paid {
        fn destroy(self: Box<Self>) {
            #[inline(never)]
            #[allow(clippy::boxed_local)]
            fn unbox(value: Box<Paid>) -> Paid { *value }
            let owner = unbox(self);
            assert!(probe::FREED.load(Ordering::SeqCst), "actual complete StreamCell Box must free before current credit");
            owner.original.live.fetch_sub(owner.bytes, Ordering::SeqCst);
        }
    }
    // SAFETY: exact isolated source-layout model, never an application issuer,
    // source profile, base, native allowance or currency constructor.
    unsafe impl AllocationScope for Current {
        fn reserve(&self, _: &[bytes::native_funding::RequestedLayout]) -> Result<Charge, Error> { Err(Error::ScopeMismatch) }
        fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
            if self.refused.load(Ordering::SeqCst) { return Err(Error::Refused); }
            if !crate::native_current::matches_native_stream_state_layouts(request.actual) || request.total_ipc_bytes()? != 0 {
                return Err(Error::InvalidRequest);
            }
            let bytes = request.actual[0].layout.size();
            self.live.fetch_add(bytes, Ordering::SeqCst);
            probe::PAYMENTS.fetch_add(1, Ordering::SeqCst);
            // SAFETY: fixture debit is already committed BEFORE native Cell
            // constructor; real consumed owner Box is freed before counter credit.
            Ok(unsafe { Charge::from_prepaid_owner(Box::new(Paid { original: self, bytes })) })
        }
    }
    #[test]
    fn actual_stream_box_prepaid_and_retained_until_store_physical_remove() {
        let _serial = probe::SERIAL.lock().unwrap();
        let current = Arc::new(Current::default());
        // SAFETY: original finite test scope only, with actual source oracle;
        // no independent real source/account/profile qualification is claimed.
        let scope = unsafe { ScopeRef::from_prepaid_scope(current.clone()) };
        probe::begin(native_stream_state_requested_layouts()[0].layout);
        let stream = StreamOwner::new_native(&scope, 1.into(), 65535, 65535).unwrap();
        assert_eq!(probe::BEFORE_PAYMENT.load(Ordering::SeqCst), 0);
        assert_eq!(probe::ALLOCS.load(Ordering::SeqCst), 1);
        let mut store = Store::new();
        let key = store.insert_owned(1.into(), stream).unwrap().key();
        assert!(store.check_native_stream_scope(key, &scope));
        assert_eq!(store[key].id, StreamId::from(1));
        assert!(current.live.load(Ordering::SeqCst) > 0);
        assert!(!probe::FREED.load(Ordering::SeqCst));
        let mut owner = store.resolve(key); owner.unlink();
        assert_eq!(owner.remove(), StreamId::from(1));
        assert!(probe::FREED.load(Ordering::SeqCst));
        assert_eq!(current.live.load(Ordering::SeqCst), 0);
        probe::end();
    }
    #[test]
    fn actual_stream_box_quota_refuses_before_constructor_and_foreign_scope_fails() {
        let _serial = probe::SERIAL.lock().unwrap();
        let current = Arc::new(Current::default()); current.refused.store(true, Ordering::SeqCst);
        // SAFETY: same isolated exact-layout source fixture, not a native payer.
        let scope = unsafe { ScopeRef::from_prepaid_scope(current.clone()) };
        probe::begin(native_stream_state_requested_layouts()[0].layout);
        assert!(matches!(StreamOwner::new_native(&scope, 1.into(), 65535, 65535), Err(Error::Refused)));
        assert_eq!(probe::ALLOCS.load(Ordering::SeqCst), 0);
        assert_eq!(current.live.load(Ordering::SeqCst), 0);
        current.refused.store(false, Ordering::SeqCst);
        let stream = StreamOwner::new_native(&scope, 1.into(), 65535, 65535).unwrap();
        let mut store = Store::new(); let key = store.insert_owned(1.into(), stream).unwrap().key();
        // SAFETY: distinct ordinary component scope; equal layout/budget is not
        // SAME original current identity and cannot replace the actual owner.
        let foreign = unsafe { ScopeRef::from_prepaid_scope(Arc::new(Current::default())) };
        assert!(!store.check_native_stream_scope(key, &foreign));
        let mut owner = store.resolve(key); owner.unlink(); owner.remove();
        assert_eq!(current.live.load(Ordering::SeqCst), 0); probe::end();
    }
}
