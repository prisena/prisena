use super::recv::RecvHeaderBlockError;
use super::store::{self, Entry, Resolve, Store};
use super::{Buffer, Config, Counts, Prioritized, Recv, Send, Stream, StreamId};
use crate::codec::{Codec, SendError, UserError};
use crate::ext::Protocol;
use crate::frame::{self, Frame, Reason};
use crate::proto::{Error, Initiator, Open, Peer, WindowSize, peer};
use crate::{client, proto, server};

use bytes::{Buf, Bytes};
use http::{HeaderMap, Request, Response};
use std::task::{Context, Poll, Waker};
use tokio::io::AsyncWrite;

use std::sync::{Arc, Mutex};
use std::{fmt, io};

#[derive(Debug)]
pub(crate) struct Streams<B, P>
where
    P: Peer,
{
    /// Holds most of the connection and stream related state for processing
    /// HTTP/2 frames associated with streams.
    inner: Arc<Mutex<Inner>>,

    /// This is the queue of frames to be written to the wire. This is split out
    /// to avoid requiring a `B` generic on all public API types even if `B` is
    /// not technically required.
    ///
    /// Currently, splitting this out requires a second `Arc` + `Mutex`.
    /// However, it should be possible to avoid this duplication with a little
    /// bit of unsafe code. This optimization has been postponed until it has
    /// been shown to be necessary.
    send_buffer: Arc<SendBuffer<B>>,

    _p: ::std::marker::PhantomData<P>,
}

// Like `Streams` but with a `peer::Dyn` field instead of a static `P: Peer` type parameter.
// Ensures that the methods only get one instantiation, instead of two (client and server)
#[derive(Debug)]
pub(crate) struct DynStreams<'a, B> {
    inner: &'a Arc<Mutex<Inner>>,

    send_buffer: &'a SendBuffer<B>,

    peer: peer::Dyn,
}

/// Reference to the stream state
#[derive(Debug)]
pub(crate) struct StreamRef<B> {
    opaque: OpaqueStreamRef,
    send_buffer: Arc<SendBuffer<B>>,
}

/// Reference to the stream state that hides the send data chunk generic
pub(crate) struct OpaqueStreamRef {
    inner: Arc<Mutex<Inner>>,
    key: store::Key,
}

/// Fields needed to manage state related to managing the set of streams. This
/// is mostly split out to make ownership happy.
///
/// TODO: better name
#[derive(Debug)]
struct Inner {
    native_inner_owner: Option<crate::native_inner::Marker>,
    native_raw_stream: Option<u32>,
    native_raw_request_profile: bool,
    /// Tracks send & recv stream concurrency.
    counts: Counts,

    /// Connection level state and performs actions on streams
    actions: Actions,

    /// Stores stream state
    store: Store,

    /// The number of stream refs to this shared state.
    refs: usize,
}

impl crate::native_connection_origin::SourceOrigin for Mutex<Inner> {
    fn enable_raw_request_profile(&self) -> Result<(), crate::native_read::NativeCurrentReadError> {
        let mut inner = self
            .lock()
            .map_err(|_| crate::native_read::NativeCurrentReadError)?;
        if !inner.counts.peer().is_server() {
            return Err(crate::native_read::NativeCurrentReadError);
        }
        inner.native_raw_request_profile = true;
        Ok(())
    }
    fn notify_raw_read_ready(&self) -> Result<(), crate::native_read::NativeCurrentReadError> {
        let task = self
            .lock()
            .map_err(|_| crate::native_read::NativeCurrentReadError)?
            .actions
            .task
            .clone();
        if let Some(task) = task {
            task.wake();
        }
        Ok(())
    }
    fn install_raw_response_header_scope(
        &self, id: u32, scope: &bytes::native_funding::ScopeRef,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), crate::native_read::NativeCurrentReadError> {
        use crate::native_read::{NativeCurrentReadError as E, NativeRawPrefixKind};
        let mut inner = self.lock().map_err(|_| E)?;
        if !inner.counts.peer().is_server() || !inner.native_raw_request_profile { return Err(E); }
        let mut stream = inner.store.find_mut(&id.into()).ok_or(E)?;
        if stream.state.is_idle() || stream.state.is_closed() || stream.state.is_reset()
            || stream.state.is_send_closed() || stream.state.is_send_streaming()
            || stream.state.is_recv_end_stream()
            || stream.native_read_binding.is_some()
            || stream.native_raw_response_header_scope.is_some()
            || stream.native_raw_response_header_base.is_some()
            || !stream.native_raw_read_route.as_ref().map_or(false, |route| {
                    route.valid_profile && route.kind == NativeRawPrefixKind::Request
                })
        { return Err(E); }
        stream.native_raw_response_header_scope = Some(scope.clone());
        stream.native_raw_response_header_base = Some(base.clone());
        Ok(())
    }

    fn install_raw_read_resolver(
        &self,
        id: u32,
        kind: crate::native_read::NativeRawPrefixKind,
        resolver: std::sync::Weak<dyn crate::native_read::NativeRawReadResolver>,
    ) -> Result<(), crate::native_read::NativeCurrentReadError> {
        use crate::native_read::NativeCurrentReadError;
        // Weak upgrade, callback/destructor and wake occur outside Inner.
        let task = {
            let mut inner = self.lock().map_err(|_| NativeCurrentReadError)?;
            let mut stream = inner
                .store
                .find_mut(&id.into())
                .ok_or(NativeCurrentReadError)?;
            let route = stream
                .native_raw_read_route
                .as_mut()
                .ok_or(NativeCurrentReadError)?;
            if route.kind != kind || !route.valid_profile {
                return Err(NativeCurrentReadError);
            }
            if let Some(old) = route.resolver.as_ref() {
                if !old.ptr_eq(&resolver) {
                    return Err(NativeCurrentReadError);
                }
            } else {
                route.resolver = Some(resolver);
            }
            { let _ended_stream_borrow = stream; }
            inner.actions.task.clone()
        };
        if let Some(task) = task {
            task.wake();
        }
        Ok(())
    }
    fn raw_read_route(
        &self,
        id: u32,
        waker: &std::task::Waker,
    ) -> Result<
        Option<crate::native_read::NativeRawReadRoute>,
        crate::native_read::NativeCurrentReadError,
    > {
        let mut inner = self
            .lock()
            .map_err(|_| crate::native_read::NativeCurrentReadError)?;
        let actual_id = if id == 0 {
            match inner.native_raw_stream {
                Some(id) => id,
                None => return Ok(None),
            }
        } else {
            id
        };
        let route = inner
            .store
            .find_mut(&actual_id.into())
            .and_then(|stream| stream.native_raw_read_route.clone());
        if route.as_ref().map_or(false, |route| route.valid_profile) {
            // Register the actual existing driver BEFORE source prepare can
            // observe Pending. Descriptor installation racing that observation
            // then wakes this exact task; no new wait queue/task is created.
            if !inner
                .actions
                .task
                .as_ref()
                .map_or(false, |task| task.will_wake(waker))
            {
                inner.actions.task = Some(waker.clone());
            }
        }
        Ok(route)
    }

    fn adopt_inner_control(
        self: Arc<Self>,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<crate::native_inner::NativeInnerRetirement, bytes::native_funding::Error> {
        use bytes::native_funding::{AllocationRequest, Error, IpcCharge};
        {
            let inner = self.lock().map_err(|_| Error::UnknownOwnership)?;
            if let Some(owner) = inner.native_inner_owner {
                return Err(if owner.same_original(base) {
                    Error::UnknownOwnership
                } else {
                    Error::ScopeMismatch
                });
            }
        }
        let actual = native_inner_control_requested_layouts()?;
        // No source/kernel callback while holding Streams.Inner. The original
        // validates this fixed family/IPC0 independently, before Owner Box.
        let fee =
            // SAFETY: This private actual nongeneric Inner path quotes only its independent Arc/backend/Owner structural family at IPC0; the same original validates before Owner construction.
            unsafe { base.as_source_scope() }.reserve_request(AllocationRequest {
            actual: &actual,
            ipc: IpcCharge::Control,
        })?;
        let owner = crate::native_inner::Marker::new(base, fee);
        let install = match self.lock() {
            Ok(mut inner) => {
                if inner.native_inner_owner.is_some() {
                    Err(Error::ScopeMismatch)
                } else {
                    inner.native_inner_owner = Some(owner);
                    Ok(())
                }
            }
            Err(_) => Err(Error::UnknownOwnership),
        };
        if let Err(error) = install {
            owner.discard_uninstalled();
            return Err(error);
        }
        Ok(crate::native_inner::NativeInnerRetirement::new(self, owner))
    }
    fn retire_inner_control(
        self: Arc<Self>,
        owner: crate::native_inner::Marker,
    ) -> crate::native_inner::Attempt {
        use crate::native_inner::Attempt;
        let mutex = match Arc::try_unwrap(self) {
            Ok(mutex) => mutex,
            Err(source) => return Attempt::Pending(source),
        };
        // Consuming final Arc has physically freed its entire allocation.
        // Consuming Mutex destroys the SAME selected native backend before
        // returning actual Inner; neither strong_count nor Inner::drop claims it.
        let mut inner = match mutex.into_inner() {
            Ok(inner) => inner,
            Err(poisoned) => {
                // Arc/backend physical free alone cannot prove a poisoned Inner's
                // partially operated child owners clean. Keep every remaining child
                // and the stable outside Owner/whole original debt; enclosing Root
                // marks the genuine original poisoned rather than crediting it.
                std::mem::forget(poisoned.into_inner());
                return Attempt::Unknown;
            }
        };
        if inner.native_inner_owner != Some(owner) {
            std::mem::forget(inner);
            return Attempt::Unknown;
        }
        inner.native_inner_owner = None;
        drop(inner);
        owner.destroy();
        Attempt::Done
    }

    fn request_prepared_bootstrap_wake(
        &self,
        wake: crate::native_bootstrap::PreparedBootstrapWake,
    ) -> Result<(), crate::native_bootstrap::PreparedBootstrapWake> {
        if !wake.is_bound() {
            return Err(wake);
        }
        let mut inner = match self.lock() {
            Ok(inner) => inner,
            Err(_) => return Err(wake),
        };
        if inner.actions.conn_error.is_some() || inner.actions.native_bootstrap.is_some() {
            return Err(wake);
        }
        let cell = wake.into_cell();
        inner.actions.native_ping_started |= cell.wake().is_selected();
        inner.actions.native_bootstrap = Some(cell);
        if let Some(task) = &inner.actions.task {
            task.wake_by_ref();
        }
        Ok(())
    }
    fn retire_known_rejected_written_bootstrap(
        &self,
        selector: &[u8; 8],
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<crate::native_bootstrap::BootstrapWake, crate::native_read::NativeCurrentReadError>
    {
        let mut inner = self
            .lock()
            .map_err(|_| crate::native_read::NativeCurrentReadError)?;
        if !inner
            .actions
            .native_bootstrap
            .as_ref()
            .map_or(false, |cell| {
                cell.wake().matches_written_ack(selector, scope)
            })
        {
            return Err(crate::native_read::NativeCurrentReadError);
        }
        let cell = inner
            .actions
            .native_bootstrap
            .take()
            .ok_or(crate::native_read::NativeCurrentReadError)?;
        drop(inner);
        Ok(cell.into_wake()) // actualCellBox/scope/fee gone outsideInner
    }
    fn request_bootstrap_wake(
        &self,
        wake: crate::native_bootstrap::BootstrapWake,
    ) -> Result<(), crate::native_bootstrap::BootstrapWake> {
        if !wake.has_bound_native_selector() {
            return Err(wake);
        }
        match self.lock() {
            Ok(mut inner) => inner.queue_bootstrap_wake(wake),
            Err(_) => Err(wake),
        }
    }

    fn before_client_frame(
        &self,
        header: &[u8; 9],
    ) -> Result<
        crate::native_raw_response_metadata::ClientFramePlan, crate::native_read::NativeCurrentReadError,
    >
    {
        use crate::native_raw_response_metadata::ClientFramePlan as Plan;
        use crate::native_read::NativeCurrentReadError as E;
        let mut inner = self
            .lock()
            .map_err(|_| E)?;
        if inner.counts.peer().is_server() {
            return Ok(Plan::ordinary(None));
        }
        let id = u32::from_be_bytes([header[5], header[6], header[7], header[8]]) & 0x7fff_ffff;
        if id == 0 {
            return Ok(Plan::ordinary(None));
        }
        let started = inner.actions.native_stream_started;
        let scope = match inner.store.native_scope_for_frame(id.into()) {
            Some(scope) => scope,
            None if !started => return Ok(Plan::ordinary(None)),
            None => return Err(E),
        };
        let mut stream = match inner.store.find_mut(&id.into()) {
            Some(stream) => stream,
            None if !started => return Ok(Plan::ordinary(None)),
            None => return Err(E),
        };
        let metadata = if let Some(role) = stream.native_fixed_response_metadata.as_mut() {
            match header[3] {
                1 => {
                    if scope.is_none() {
                        return Err(E);
                    }
                    Some(role.begin(id, header).map_err(|_| E)?)
                }
                9 => return Err(E), // producer metadata is a single END_HEADERS frame
                _ => None,          // DATA already takes the independent raw-prefix path
            }
        } else {
            None
        };
        Ok(match metadata {
            Some(frame) => Plan::Metadata(frame),
            None => Plan::ordinary(scope),
        })
    }
    fn finish_client_metadata(
        &self,
        frame: &crate::native_raw_response_metadata::PreflightedMetadataFrame,
    ) -> Result<(), crate::native_read::NativeCurrentReadError> {
        use crate::native_read::NativeCurrentReadError as E;
        let mut inner = self.lock().map_err(|_| E)?;
        if inner.counts.peer().is_server() {
            return Err(E);
        }
        let mut stream = inner.store.find_mut(&frame.stream().into()).ok_or(E)?;
        if !stream
            .native_scope()
            .as_ref()
            .map_or(false, |actual| actual.is_same_scope(frame.scope()))
        {
            return Err(E);
        }
        stream
            .native_fixed_response_metadata
            .as_mut()
            .ok_or(E)?
            .complete(frame)
            .map_err(|_| E)
    }
    fn native_ping_staging_scope(
        &self,
    ) -> Result<Option<bytes::native_funding::ScopeRef>, crate::native_read::NativeCurrentReadError>
    {
        let inner = self
            .lock()
            .map_err(|_| crate::native_read::NativeCurrentReadError)?;
        if let Some(cell) = inner.actions.native_bootstrap.as_ref() {
            if cell.wake().has_bound_native_selector() {
                return cell
                    .wake()
                    .physical_scope()
                    .map(Some)
                    .ok_or(crate::native_read::NativeCurrentReadError);
            }
        }
        if inner.actions.native_ping_started {
            Err(crate::native_read::NativeCurrentReadError)
        } else {
            Ok(None)
        }
    }
    fn native_ping_pending(&self) -> Result<bool, crate::native_read::NativeCurrentReadError> {
        let inner = self
            .lock()
            .map_err(|_| crate::native_read::NativeCurrentReadError)?;
        Ok(inner
            .actions
            .native_bootstrap
            .as_ref()
            .map_or(false, |cell| cell.wake().is_selected()))
    }
    fn check_native_ping_ack(
        &self,
        selector: &[u8; 8],
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<(), crate::native_read::NativeCurrentReadError> {
        let inner = self
            .lock()
            .map_err(|_| crate::native_read::NativeCurrentReadError)?;
        if inner
            .actions
            .native_bootstrap
            .as_ref()
            .map_or(false, |cell| {
                cell.wake().matches_written_ack(selector, scope)
            })
        {
            Ok(())
        } else {
            Err(crate::native_read::NativeCurrentReadError)
        }
    }
    fn finish_native_ping_ack(
        &self,
        selector: &[u8; 8],
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<crate::native_bootstrap::BootstrapWake, crate::native_read::NativeCurrentReadError>
    {
        let mut inner = self
            .lock()
            .map_err(|_| crate::native_read::NativeCurrentReadError)?;
        if !inner
            .actions
            .native_bootstrap
            .as_ref()
            .map_or(false, |cell| {
                cell.wake().matches_written_ack(selector, scope)
            })
        {
            return Err(crate::native_read::NativeCurrentReadError);
        }
        // into_wake destroys the real WakeCell after releasing Inner. The
        // returned original owner is likewise consumed by the caller outside.
        let cell = inner
            .actions
            .native_bootstrap
            .take()
            .ok_or(crate::native_read::NativeCurrentReadError)?;
        drop(inner);
        Ok(cell.into_wake())
    }
    fn stream_store_capacity(&self) -> Result<usize, bytes::native_funding::Error> {
        Ok(self
            .lock()
            .map_err(|_| bytes::native_funding::Error::UnknownOwnership)?
            .store
            .source_capacity())
    }
    fn known_stream_and_frame_source_fee_owners_4_8(
        &self,
    ) -> Result<[usize; 2], bytes::native_funding::Error> {
        let inner = self
            .lock()
            .map_err(|_| bytes::native_funding::Error::UnknownOwnership)?;
        Ok([
            inner.store.source_fee_owner_4_8()?,
            inner.actions.recv.source_buffer_fee_owner_4_8()?,
        ])
    }
    fn known_stream_and_frame_source_allocations_4_8(
        &self,
    ) -> Result<([usize; 2], [(usize, std::alloc::Layout); 4]), bytes::native_funding::Error> {
        let inner = self
            .lock()
            .map_err(|_| bytes::native_funding::Error::UnknownOwnership)?;
        let stream = inner.store.source_capacity();
        let frame = inner.actions.recv.source_buffer_capacity();
        let a = inner.store.source_allocations_4_8()?;
        let b = inner.actions.recv.source_buffer_allocations_4_8()?;
        Ok(([stream, frame], [a[0], a[1], b[0], b[1]]))
    }
    fn known_stream_and_frame_capacities_4_8(
        &self,
    ) -> Result<(usize, usize), bytes::native_funding::Error> {
        let inner = self
            .lock()
            .map_err(|_| bytes::native_funding::Error::UnknownOwnership)?;
        let stream = inner.store.source_capacity();
        let frame = inner.actions.recv.source_buffer_capacity();
        if [stream, frame]
            .iter()
            .any(|capacity| *capacity != 0 && *capacity != 4 && *capacity != 8)
        {
            return Err(bytes::native_funding::Error::ScopeMismatch);
        }
        Ok((stream, frame))
    }
    fn install_known_stream_and_frame_base_4_8(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(usize, usize), bytes::native_funding::Error> {
        let mut inner = self
            .lock()
            .map_err(|_| bytes::native_funding::Error::UnknownOwnership)?;
        let stream = inner.store.source_capacity();
        let frame = inner.actions.recv.source_buffer_capacity();
        if [stream, frame]
            .iter()
            .any(|capacity| *capacity != 0 && *capacity != 4 && *capacity != 8)
        {
            return Err(bytes::native_funding::Error::ScopeMismatch);
        }
        inner.store.try_adopt_known_4_8(base)?;
        inner.actions.recv.adopt_known_buffer_base(base)?;
        Ok((stream, frame))
    }
    fn install_known_stream_store_base_4_8(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<usize, bytes::native_funding::Error> {
        self.lock()
            .map_err(|_| bytes::native_funding::Error::UnknownOwnership)?
            .store
            .try_adopt_known_4_8(base)
    }

    fn install_stream_store_base(
        &self,
        base: &bytes::native_funding::ConnectionControlScopeRef,
    ) -> Result<(), bytes::native_funding::Error> {
        self.lock()
            .map_err(|_| bytes::native_funding::Error::UnknownOwnership)?
            .store
            .try_adopt_connection_base(base)
    }
}

#[derive(Debug)]
struct Actions {
    /// Manages state transitions initiated by receiving frames
    recv: Recv,

    /// Manages state transitions initiated by sending frames
    send: Send,

    /// Task that calls `poll_complete`.
    task: Option<Waker>,

    /// If the connection errors, a copy is kept for any StreamRefs.
    conn_error: Option<proto::Error>,
    // Lazy transient only; no startup HDFS owner/control allocation.
    native_bootstrap: Option<crate::native_bootstrap::OwnedWakeCell>,
    native_ping_started: bool,
    native_stream_started: bool,
    native_current: Option<Box<crate::native_current::Slot>>,
    native_retired: Option<Box<crate::native_current::Slot>>,
}

/// Contains the buffer of frames to be written to the wire.
#[derive(Debug)]
struct SendBuffer<B> {
    inner: Mutex<Buffer<Frame<B>>>,
}

// ===== impl Streams =====

impl<B, P> Streams<B, P>
where
    B: Buf,
    P: Peer,
{
    pub(crate) fn native_connection_origin(
        &self,
    ) -> crate::native_connection_origin::NativeConnectionOrigin {
        crate::native_connection_origin::NativeConnectionOrigin::from_existing(self.inner.clone())
    }

    pub fn new(config: Config) -> Self {
        let peer = P::r#dyn();

        Streams {
            inner: Inner::new(peer, config),
            send_buffer: Arc::new(SendBuffer::new()),
            _p: ::std::marker::PhantomData,
        }
    }

    pub fn set_target_connection_window_size(&mut self, size: WindowSize) -> Result<(), Reason> {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        me.actions
            .recv
            .set_target_connection_window(size, &mut me.actions.task)
    }

    pub fn next_incoming(&mut self) -> Option<StreamRef<B>> {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;
        me.actions.recv.next_incoming(&mut me.store).map(|key| {
            let stream = &mut me.store.resolve(key);
            tracing::trace!(
                "next_incoming; id={:?}, state={:?}",
                stream.id,
                stream.state
            );
            // TODO: ideally, OpaqueStreamRefs::new would do this, but we're holding
            // the lock, so it can't.
            me.refs += 1;

            // Pending-accepted remotely-reset streams are counted.
            if stream.state.is_remote_reset() {
                me.counts.dec_num_remote_reset_streams();
            }

            StreamRef {
                opaque: OpaqueStreamRef::new(self.inner.clone(), stream),
                send_buffer: self.send_buffer.clone(),
            }
        })
    }

    pub(crate) fn take_retired_native_current(&self) -> Option<Box<crate::native_current::Slot>> {
        let mut me = self.inner.lock().ok()?;
        me.actions.retire_finished_native();
        let mut link = &mut me.actions.native_retired;
        while link.as_ref().map_or(false, |slot| !slot.can_retire()) {
            link = &mut link.as_mut().expect("native retired slot").next;
        }
        let mut ready = link.take()?;
        *link = ready.next.take();
        Some(ready)
    }
    pub(crate) fn request_native_bootstrap(
        &self,
        wake: crate::native_bootstrap::BootstrapWake,
    ) -> Result<(), crate::native_bootstrap::BootstrapWake> {
        let mut me = match self.inner.lock() {
            Ok(me) => me,
            Err(_) => return Err(wake),
        };
        me.queue_bootstrap_wake(wake)
    }
    pub(crate) fn poll_native_bootstrap<T>(
        &mut self,
        cx: &mut Context,
        dst: &mut Codec<T, Prioritized<B>>,
    ) -> Poll<io::Result<Option<crate::native_bootstrap::BootstrapWake>>>
    where
        T: AsyncWrite + Unpin,
    {
        let mut me = self
            .inner
            .lock()
            .map_err(|_| io::Error::from(io::ErrorKind::Other))?;
        if let Some(wake) = me.actions.native_bootstrap.as_mut() {
            ready!(dst.poll_native_bootstrap(cx, wake.wake_mut()))?;
            // A selected wake keeps this exact single slot/owner/scope until
            // the reader validates its genuine ACK. No new queue or clone.
            if wake.wake().is_selected() {
                return Poll::Ready(Ok(None));
            }
        }
        // Return the actual transient owner to Connection: its consuming Drop
        // and original loan callbacks must never run under the Streams mutex.
        Poll::Ready(Ok(me
            .actions
            .native_bootstrap
            .take()
            .map(crate::native_bootstrap::OwnedWakeCell::into_wake)))
    }
    pub fn send_pending_refusal<T>(
        &mut self,
        cx: &mut Context,
        dst: &mut Codec<T, Prioritized<B>>,
    ) -> Poll<io::Result<()>>
    where
        T: AsyncWrite + Unpin,
    {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;
        me.actions.recv.send_pending_refusal(cx, dst)
    }

    pub fn clear_expired_reset_streams(&mut self) {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;
        me.actions
            .recv
            .clear_expired_reset_streams(&mut me.store, &mut me.counts);
    }

    pub fn poll_complete<T>(
        &mut self,
        cx: &mut Context,
        dst: &mut Codec<T, Prioritized<B>>,
    ) -> Poll<io::Result<()>>
    where
        T: AsyncWrite + Unpin,
    {
        let mut me = self.inner.lock().unwrap();
        me.poll_complete(&self.send_buffer, cx, dst)
    }

    pub fn apply_remote_settings(
        &mut self,
        frame: &frame::Settings,
        is_initial: bool,
    ) -> Result<(), Error> {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        let mut send_buffer = self.send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        me.counts.apply_remote_settings(frame, is_initial);

        me.actions.send.apply_remote_settings(
            frame,
            send_buffer,
            &mut me.store,
            &mut me.counts,
            &mut me.actions.task,
        )
    }

    pub fn apply_local_settings(&mut self, frame: &frame::Settings) -> Result<(), Error> {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        me.actions.recv.apply_local_settings(frame, &mut me.store)
    }

    pub(crate) fn reserve_native_current(
        &self,
        request: crate::native_current::NativeCurrentStreamRequest,
    ) -> Result<
        crate::native_current::NativeCurrentStreamReservation,
        (UserError, crate::native_current::NativeCurrentStreamRequest),
    > {
        if request.epoch() == 0 || !request.scope_valid() {
            return Err((UserError::Rejected, request));
        }
        let mut me = match self.inner.lock() {
            Ok(me) => me,
            Err(_) => return Err((UserError::Rejected, request)),
        };
        me.actions.retire_finished_native();
        if me.actions.native_current.is_some()
            || me.actions.ensure_no_conn_error().is_err()
            || me.counts.peer().is_server()
        {
            return Err((UserError::Rejected, request));
        }
        if request.physical_scope_ref().is_some() {
            let Some(base) = request.connection_control_base() else {
                return Err((UserError::Rejected, request));
            };
            // Preserve the established Inner -> SendBuffer lock order. This
            // SAME typed actual sender is available here without a new erased
            // carrier/Arc or weakening ordinary non-Send API contracts.
            let mut outgoing = match self.send_buffer.inner.lock() {
                Ok(buffer) => buffer,
                Err(_) => return Err((UserError::Rejected, request)),
            };
            let capacities = [
                me.store.source_capacity(),
                me.actions.recv.source_buffer_capacity(),
                outgoing.capacity(),
            ];
            if capacities
                .iter()
                .any(|capacity| *capacity != 0 && *capacity != 4 && *capacity != 8)
            {
                return Err((UserError::Rejected, request));
            }
            if me.store.try_adopt_known_4_8(base).is_err()
                || me.actions.recv.adopt_known_buffer_base(base).is_err()
            {
                return Err((UserError::Rejected, request));
            }
            if outgoing.adopt_known_base(base).is_err() {
                return Err((UserError::Rejected, request));
            }
        }
        let id = match me.actions.send.reserve_local() {
            Ok(id) => id,
            Err(error) => return Err((error, request)),
        };
        let raw_id: u32 = id.into();
        if raw_id == 0 || raw_id & 1 == 0 {
            return Err((UserError::Rejected, request));
        }
        if request.physical_scope().is_some() {
            me.actions.native_stream_started = true;
        }
        let (slot, reservation) =
            crate::native_current::Slot::new(raw_id, request, me.actions.task.clone());
        me.actions.native_current = Some(slot);
        Ok(reservation)
    }
    pub(crate) fn send_request_reserved(
        &mut self,
        request: Request<()>,
        end_of_stream: bool,
        pending: Option<&OpaqueStreamRef>,
        reservation: &crate::native_current::NativeCurrentStreamReservation,
    ) -> Result<(StreamRef<B>, bool), SendError> {
        self.send_request_inner(request, end_of_stream, pending, Some(reservation))
    }
    pub fn send_request(
        &mut self,
        request: Request<()>,
        end_of_stream: bool,
        pending: Option<&OpaqueStreamRef>,
    ) -> Result<(StreamRef<B>, bool), SendError> {
        self.send_request_inner(request, end_of_stream, pending, None)
    }
    fn send_request_inner(
        &mut self,
        mut request: Request<()>,
        end_of_stream: bool,
        pending: Option<&OpaqueStreamRef>,
        reservation: Option<&crate::native_current::NativeCurrentStreamReservation>,
    ) -> Result<(StreamRef<B>, bool), SendError> {
        use super::stream::ContentLength;
        use http::Method;

        let protocol = request.extensions_mut().remove::<Protocol>();
        let extension_raw = request
            .extensions_mut()
            .remove::<crate::native_read::NativeRawResponseRequired>();
        let reserved_raw = reservation.and_then(|reserved| reserved.raw_response_required());
        // Exactly one source route: native caller uses the affine inline
        // reservation, ordinary/old component extension behavior is retained.
        // A mixed route cannot override or shadow the actual reservation.
        if extension_raw.is_some() && reserved_raw.is_some() {
            return Err(UserError::UnexpectedFrameType.into());
        }
        let raw_response_required = reserved_raw.or(extension_raw);

        // Clear before taking lock, incase extensions contain a StreamRef.
        request.extensions_mut().clear();

        // TODO: There is a hazard with assigning a stream ID before the
        // prioritize layer. If prioritization reorders new streams, this
        // implicitly closes the earlier stream IDs.
        //
        // See: hyperium/h2#11
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        let mut send_buffer = self.send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        me.actions.ensure_no_conn_error()?;
        me.actions.retire_finished_native();
        if reservation.is_none() {
            me.actions.send.ensure_next_stream_id()?;
        }

        // The `pending` argument is provided by the `Client`, and holds
        // a store `Key` of a `Stream` that may have been not been opened
        // yet.
        //
        // If that stream is still pending, the Client isn't allowed to
        // queue up another pending stream. They should use `poll_ready`.
        if let Some(stream) = pending {
            if me.store.resolve(stream.key).is_pending_open {
                return Err(UserError::Rejected.into());
            }
        }

        if me.counts.peer().is_server() {
            // Servers cannot open streams. PushPromise must first be reserved.
            return Err(UserError::UnexpectedFrameType.into());
        }

        let stream_id = match reservation {
            Some(reservation) => {
                let slot = me
                    .actions
                    .native_current
                    .as_ref()
                    .ok_or(UserError::Rejected)?;
                let id = slot.consume(reservation).map_err(|_| UserError::Rejected)?;
                frame::StreamId::from(id)
            }
            None => {
                if me.actions.native_current.is_some() {
                    return Err(UserError::Rejected.into());
                }
                me.actions.send.open()?
            }
        };

        let native_scope = reservation.and_then(|reservation| reservation.physical_scope());
        let mut stream = match native_scope.as_ref() {
            Some(scope) => store::StreamOwner::new_native(
                scope,
                stream_id,
                me.actions.send.init_window_sz(),
                me.actions.recv.init_window_sz(),
            )
            .map_err(|_| UserError::Rejected)?,
            None => store::StreamOwner::ordinary(Stream::new(
                stream_id,
                me.actions.send.init_window_sz(),
                me.actions.recv.init_window_sz(),
            )),
        };

        if raw_response_required.is_some() && (reservation.is_none() || native_scope.is_none()) {
            return Err(UserError::Rejected.into());
        }
        if let Some(required) = raw_response_required {
            if me.native_raw_stream.is_some() {
                return Err(UserError::Rejected.into());
            }
            me.native_raw_stream = Some(stream_id.into());
            stream.native_fixed_response_metadata =
                Some(crate::native_raw_response_metadata::MetadataState::issued(
                    stream_id.into(),
                    native_scope.as_ref().ok_or(UserError::Rejected)?,
                ));
            stream.native_raw_read_route = Some(crate::native_read::NativeRawReadRoute {
                kind: crate::native_read::NativeRawPrefixKind::Response,
                valid_profile: true,
                resolver: Some(required.resolver),
            });
        }
        if *request.method() == Method::HEAD {
            stream.content_length = ContentLength::Head;
        }

        // Convert the message
        let headers = match native_scope.as_ref() {
            Some(scope) => client::Peer::convert_send_message_native(
                stream_id,
                request,
                protocol,
                end_of_stream,
                scope,
            )?,
            None => {
                client::Peer::convert_send_message(stream_id, request, protocol, end_of_stream)?
            }
        };

        let mut stream = me
            .store
            .insert_owned(stream.id, stream)
            .map_err(|_| UserError::Rejected)?;

        let sent = me.actions.send.send_headers(
            headers,
            send_buffer,
            &mut stream,
            &mut me.counts,
            &mut me.actions.task,
        );

        // send_headers can return a UserError, if it does,
        // we should forget about this stream.
        if let Err(err) = sent {
            stream.unlink();
            stream.remove();
            return Err(err.into());
        }

        if let Some(reservation) = reservation {
            reservation.queued();
        }

        // Given that the stream has been initialized, it should not be in the
        // closed state.
        debug_assert!(!stream.state.is_closed());

        // TODO: ideally, OpaqueStreamRefs::new would do this, but we're holding
        // the lock, so it can't.
        me.refs += 1;

        let is_full = me.counts.next_send_stream_will_reach_capacity();
        Ok((
            StreamRef {
                opaque: OpaqueStreamRef::new(self.inner.clone(), &mut stream),
                send_buffer: self.send_buffer.clone(),
            },
            is_full,
        ))
    }

    pub(crate) fn is_extended_connect_protocol_enabled(&self) -> bool {
        self.inner
            .lock()
            .unwrap()
            .actions
            .send
            .is_extended_connect_protocol_enabled()
    }

    pub fn current_max_send_streams(&self) -> usize {
        let me = self.inner.lock().unwrap();
        me.counts.max_send_streams()
    }

    pub fn current_max_recv_streams(&self) -> usize {
        let me = self.inner.lock().unwrap();
        me.counts.max_recv_streams()
    }
}

impl<B> DynStreams<'_, B> {
    pub fn is_buffer_empty(&self) -> bool {
        self.send_buffer.is_empty()
    }

    pub fn is_server(&self) -> bool {
        self.peer.is_server()
    }

    pub fn recv_headers(&mut self, frame: frame::Headers) -> Result<(), Error> {
        let origin = crate::native_connection_origin::NativeConnectionOrigin::from_existing(
            Arc::clone(self.inner),
        );
        if frame.native_metadata().map_or(false, |role| {
            !role.same_issuer(&origin) || !role.matches_headers(&frame)
        }) {
            return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
        }
        let mut me = self.inner.lock().unwrap();

        me.recv_headers(self.peer, self.send_buffer, frame)
    }

    pub fn recv_data(&mut self, frame: frame::Data) -> Result<(), Error> {
        let mut me = self.inner.lock().unwrap();
        me.recv_data(self.peer, self.send_buffer, frame)
    }

    pub fn recv_reset(&mut self, frame: frame::Reset) -> Result<(), Error> {
        let mut me = self.inner.lock().unwrap();

        me.recv_reset(self.send_buffer, frame)
    }

    /// Notify all streams that a connection-level error happened.
    pub fn handle_error(&mut self, err: proto::Error) -> StreamId {
        let mut me = self.inner.lock().unwrap();
        me.handle_error(self.send_buffer, err)
    }

    pub fn recv_go_away(&mut self, frame: &frame::GoAway) -> Result<(), Error> {
        let mut me = self.inner.lock().unwrap();
        me.recv_go_away(self.send_buffer, frame)
    }

    pub fn last_processed_id(&self) -> StreamId {
        self.inner.lock().unwrap().actions.recv.last_processed_id()
    }

    pub fn recv_window_update(&mut self, frame: frame::WindowUpdate) -> Result<(), Error> {
        let mut me = self.inner.lock().unwrap();
        me.recv_window_update(self.send_buffer, frame)
    }

    pub fn recv_push_promise(&mut self, frame: frame::PushPromise) -> Result<(), Error> {
        let mut me = self.inner.lock().unwrap();
        me.recv_push_promise(self.send_buffer, frame)
    }

    pub fn recv_eof(&mut self, clear_pending_accept: bool) -> Result<(), ()> {
        let mut me = self.inner.lock().map_err(|_| ())?;
        me.recv_eof(self.send_buffer, clear_pending_accept)
    }

    pub fn send_reset(
        &mut self,
        id: StreamId,
        reason: Reason,
    ) -> Result<(), crate::proto::error::GoAway> {
        let mut me = self.inner.lock().unwrap();
        me.send_reset(self.send_buffer, id, reason)
    }

    pub fn send_go_away(&mut self, last_processed_id: StreamId) {
        let mut me = self.inner.lock().unwrap();
        me.actions.recv.go_away(last_processed_id);
    }
}

impl Inner {
    // SAME preexisting single Actions slot and source writer/driver. Both the
    // original Streams path and opaque-origin path use this one implementation.
    fn queue_bootstrap_wake(
        &mut self,
        wake: crate::native_bootstrap::BootstrapWake,
    ) -> Result<(), crate::native_bootstrap::BootstrapWake> {
        if self.actions.conn_error.is_some() || self.actions.native_bootstrap.is_some() {
            return Err(wake);
        }
        let cell = match crate::native_bootstrap::OwnedWakeCell::try_new(wake) {
            Ok(cell) => cell,
            Err((_error, wake)) => return Err(wake),
        };
        self.actions.native_ping_started |= cell.wake().is_selected();
        self.actions.native_bootstrap = Some(cell);
        if let Some(task) = &self.actions.task {
            task.wake_by_ref();
        }
        Ok(())
    }

    fn new(peer: peer::Dyn, config: Config) -> Arc<Mutex<Self>> {
        let source = Arc::new(Mutex::new(Inner {
            native_inner_owner: None,
            native_raw_stream: None,
            native_raw_request_profile: false,
            counts: Counts::new(peer, &config),
            actions: Actions {
                recv: Recv::new(peer, &config),
                send: Send::new(&config),
                task: None,
                conn_error: None,
                native_bootstrap: None,
                native_ping_started: false,
                native_stream_started: false,
                native_current: None,
                native_retired: None,
            },
            store: Store::new(),
            refs: 1,
        }));
        #[cfg(test)]
        crate::native_inner::probe::ordinary_ctor(&source);
        source
    }

    fn recv_headers<B>(
        &mut self,
        peer: peer::Dyn,
        send_buffer: &SendBuffer<B>,
        frame: frame::Headers,
    ) -> Result<(), Error> {
        let id = frame.stream_id();
        // Header syntax selects only a private framing/refusal gate, never a
        // payer. Presence of an invalid private mode cannot fall into generic
        // ordinary DATA constructors before the actual Router rejects it.
        let raw_request_required = self.native_raw_request_profile
            && peer.is_server()
            && frame.pseudo().path.as_ref().map_or(false, |path| {
                path.as_str() == "/prisena.format_worker.v2.ControlLane/RunJobs"
            })
            && frame
                .fields()
                .contains_key("x-prisena-job-channel-source-mode");
        let raw_request_valid = raw_request_required
            && frame.pseudo().method.as_ref() == Some(&http::Method::POST)
            && frame
                .fields()
                .get("x-prisena-job-channel-source-mode")
                .map_or(false, |value| value.as_bytes() == b"raw-v1")
            && frame
                .fields()
                .get(http::header::CONTENT_TYPE)
                .map_or(false, |value| value.as_bytes() == b"application/grpc");

        // The GOAWAY process has begun. All streams with a greater ID than
        // specified as part of GOAWAY should be ignored.
        if id > self.actions.recv.max_stream_id() {
            tracing::trace!(
                "id ({:?}) > max_stream_id ({:?}), ignoring HEADERS",
                id,
                self.actions.recv.max_stream_id()
            );
            return Ok(());
        }

        let native_scope = frame.physical_scope();
        let key = match self.store.find_entry(id) {
            Entry::Occupied(e) => e.key(),
            Entry::Vacant(e) => {
                // Client: it's possible to send a request, and then send
                // a RST_STREAM while the response HEADERS were in transit.
                //
                // Server: we can't reset a stream before having received
                // the request headers, so don't allow.
                if !peer.is_server() {
                    // This may be response headers for a stream we've already
                    // forgotten about...
                    if self.actions.may_have_forgotten_stream(peer, id) {
                        tracing::debug!(
                            "recv_headers for old stream={:?}, sending STREAM_CLOSED",
                            id,
                        );
                        return Err(Error::library_reset(id, Reason::STREAM_CLOSED));
                    }
                }

                match self
                    .actions
                    .recv
                    .open(id, Open::Headers, &mut self.counts)?
                {
                    Some(stream_id) => match native_scope.as_ref() {
                        Some(scope) => {
                            let stream = store::StreamOwner::new_native(
                                scope,
                                stream_id,
                                self.actions.send.init_window_sz(),
                                self.actions.recv.init_window_sz(),
                            )
                            .map_err(|_| Error::library_reset(stream_id, Reason::REFUSED_STREAM))?;
                            e.insert_owned(stream).map_err(|_| {
                                Error::library_reset(stream_id, Reason::REFUSED_STREAM)
                            })?
                        }
                        None => e
                            .insert(Stream::new(
                                stream_id,
                                self.actions.send.init_window_sz(),
                                self.actions.recv.init_window_sz(),
                            ))
                            .map_err(|_| Error::library_reset(stream_id, Reason::REFUSED_STREAM))?,
                    },
                    None => return Ok(()),
                }
            }
        };

        if native_scope.as_ref().map_or(false, |scope| {
            !self.store.check_native_stream_scope(key, scope)
        }) {
            return Err(Error::library_reset(id, Reason::PROTOCOL_ERROR));
        }
        if raw_request_required {
            if self.native_raw_stream.is_some() {
                return Err(Error::library_reset(id, Reason::PROTOCOL_ERROR));
            }
            self.native_raw_stream = Some(id.into());
        }
        let mut stream = self.store.resolve(key);
        match (
            stream.native_fixed_response_metadata.as_mut(),
            frame.native_metadata(),
        ) {
            (Some(state), Some(role)) => state
                .claim(role)
                .map_err(|_| Error::library_reset(id, Reason::PROTOCOL_ERROR))?,
            (Some(_), None) | (None, Some(_)) => {
                return Err(Error::library_reset(id, Reason::PROTOCOL_ERROR));
            }
            (None, None) => {}
        }
        if raw_request_required {
            if stream.native_raw_read_route.is_some() {
                return Err(Error::library_reset(id, Reason::PROTOCOL_ERROR));
            }
            stream.native_raw_read_route = Some(crate::native_read::NativeRawReadRoute {
                kind: crate::native_read::NativeRawPrefixKind::Request,
                valid_profile: raw_request_valid,
                resolver: None,
            });
        }

        if stream.is_pending_open {
            proto_err!(conn: "recv_headers: received frame on idle stream {:?}", id);
            return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
        }

        if stream.state.is_local_error() {
            // Locally reset streams must ignore frames "for some time".
            // This is because the remote may have sent trailers before
            // receiving the RST_STREAM frame.
            tracing::trace!("recv_headers; ignoring trailers on {:?}", stream.id);
            return Ok(());
        }

        let actions = &mut self.actions;
        let mut send_buffer = send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        self.counts.transition(stream, |counts, stream| {
            tracing::trace!(
                "recv_headers; stream={:?}; state={:?}",
                stream.id,
                stream.state
            );

            let res = if stream.state.is_recv_headers() {
                match actions.recv.recv_headers(frame, stream, counts) {
                    Ok(()) => Ok(()),
                    Err(RecvHeaderBlockError::Oversize(resp)) => {
                        if let Some(resp) = resp {
                            let sent = actions.send.send_headers(
                                resp, send_buffer, stream, counts, &mut actions.task);
                            debug_assert!(sent.is_ok(), "oversize response should not fail");

                            actions.send.schedule_implicit_reset(
                                stream,
                                Reason::PROTOCOL_ERROR,
                                counts,
                                &mut actions.task);

                            actions.recv.enqueue_reset_expiration(stream, counts);

                            Ok(())
                        } else {
                            Err(Error::library_reset(stream.id, Reason::PROTOCOL_ERROR))
                        }
                    },
                    Err(RecvHeaderBlockError::State(err)) => Err(err),
                }
            } else {
                if !frame.is_end_stream() {
                    // Receiving trailers that don't set EOS is a "malformed"
                    // message. Malformed messages are a stream error.
                    proto_err!(stream: "recv_headers: trailers frame was not EOS; stream={:?}", stream.id);
                    return Err(Error::library_reset(stream.id, Reason::PROTOCOL_ERROR));
                }

                actions.recv.recv_trailers(frame, stream)
            };

            actions.reset_on_recv_stream_err(send_buffer, stream, counts, res)
        })
    }

    fn recv_data<B>(
        &mut self,
        peer: peer::Dyn,
        send_buffer: &SendBuffer<B>,
        frame: frame::Data,
    ) -> Result<(), Error> {
        let id = frame.stream_id();

        let stream = match self.store.find_mut(&id) {
            Some(stream) => stream,
            None => {
                // The GOAWAY process has begun. All streams with a greater ID
                // than specified as part of GOAWAY should be ignored.
                if id > self.actions.recv.max_stream_id() {
                    tracing::trace!(
                        "id ({:?}) > max_stream_id ({:?}), ignoring DATA",
                        id,
                        self.actions.recv.max_stream_id()
                    );

                    // We still need to account for connection-level flow control.
                    let sz = frame.flow_controlled_len();
                    assert!(sz <= super::MAX_WINDOW_SIZE as usize);
                    let sz = sz as WindowSize;
                    self.actions.recv.ignore_data(sz)?;

                    return Ok(());
                }

                if self.actions.may_have_forgotten_stream(peer, id) {
                    tracing::debug!("recv_data for old stream={:?}, sending STREAM_CLOSED", id,);

                    let sz = frame.flow_controlled_len();
                    // This should have been enforced at the codec::FramedRead layer, so
                    // this is just a sanity check.
                    assert!(sz <= super::MAX_WINDOW_SIZE as usize);
                    let sz = sz as WindowSize;
                    self.actions.recv.ignore_data(sz)?;

                    return Err(Error::library_reset(id, Reason::STREAM_CLOSED));
                }

                proto_err!(conn: "recv_data: stream not found; id={:?}", id);
                return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
            }
        };

        let actions = &mut self.actions;
        let mut send_buffer = send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        self.counts.transition(stream, |counts, stream| {
            let sz = frame.flow_controlled_len();
            let res = actions.recv.recv_data(frame, stream);

            // Any stream error after receiving a DATA frame means
            // we won't give the data to the user, and so they can't
            // release the capacity. We do it automatically.
            if let Err(Error::Reset(..)) = res {
                actions
                    .recv
                    .release_connection_capacity(sz as WindowSize, &mut None);
            }
            actions.reset_on_recv_stream_err(send_buffer, stream, counts, res)
        })
    }

    fn recv_reset<B>(
        &mut self,
        send_buffer: &SendBuffer<B>,
        frame: frame::Reset,
    ) -> Result<(), Error> {
        let id = frame.stream_id();

        if id.is_zero() {
            proto_err!(conn: "recv_reset: invalid stream ID 0");
            return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
        }

        // The GOAWAY process has begun. All streams with a greater ID than
        // specified as part of GOAWAY should be ignored.
        if id > self.actions.recv.max_stream_id() {
            tracing::trace!(
                "id ({:?}) > max_stream_id ({:?}), ignoring RST_STREAM",
                id,
                self.actions.recv.max_stream_id()
            );
            return Ok(());
        }

        let stream = match self.store.find_mut(&id) {
            Some(stream) => stream,
            None => {
                // TODO: Are there other error cases?
                self.actions
                    .ensure_not_idle(self.counts.peer(), id)
                    .map_err(Error::library_go_away)?;

                return Ok(());
            }
        };

        if stream.is_pending_open {
            proto_err!(conn: "recv_reset: received frame on idle stream {:?}", id);
            return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
        }

        let mut send_buffer = send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        let actions = &mut self.actions;

        self.counts.transition(stream, |counts, stream| {
            actions.recv.recv_reset(frame, stream, counts)?;
            actions.send.handle_error(send_buffer, stream, counts);
            assert!(stream.state.is_closed());
            Ok(())
        })
    }

    fn recv_window_update<B>(
        &mut self,
        send_buffer: &SendBuffer<B>,
        frame: frame::WindowUpdate,
    ) -> Result<(), Error> {
        let id = frame.stream_id();

        let mut send_buffer = send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        if id.is_zero() {
            self.actions
                .send
                .recv_connection_window_update(frame, &mut self.store, &mut self.counts)
                .map_err(Error::library_go_away)?;
        } else {
            // The remote may send window updates for streams that the local now
            // considers closed. It's ok...
            if let Some(mut stream) = self.store.find_mut(&id) {
                if stream.is_pending_open {
                    proto_err!(conn: "recv_window_update: received frame on idle stream {:?}", id);
                    return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
                }

                let res = self
                    .actions
                    .send
                    .recv_stream_window_update(
                        frame.size_increment(),
                        send_buffer,
                        &mut stream,
                        &mut self.counts,
                        &mut self.actions.task,
                    )
                    .map_err(|reason| Error::library_reset(id, reason));

                return self.actions.reset_on_recv_stream_err(
                    send_buffer,
                    &mut stream,
                    &mut self.counts,
                    res,
                );
            } else {
                self.actions
                    .ensure_not_idle(self.counts.peer(), id)
                    .map_err(Error::library_go_away)?;
            }
        }

        Ok(())
    }

    fn handle_error<B>(&mut self, send_buffer: &SendBuffer<B>, err: proto::Error) -> StreamId {
        let actions = &mut self.actions;
        let counts = &mut self.counts;
        let mut send_buffer = send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        let last_processed_id = actions.recv.last_processed_id();

        self.store.for_each(|stream| {
            counts.transition(stream, |counts, stream| {
                actions.recv.handle_error(&err, &mut *stream);
                actions.send.handle_error(send_buffer, stream, counts);
            })
        });

        actions.conn_error = Some(err);

        last_processed_id
    }

    fn recv_go_away<B>(
        &mut self,
        send_buffer: &SendBuffer<B>,
        frame: &frame::GoAway,
    ) -> Result<(), Error> {
        let actions = &mut self.actions;
        let counts = &mut self.counts;
        let mut send_buffer = send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        let last_stream_id = frame.last_stream_id();

        actions.send.recv_go_away(last_stream_id)?;

        let err = Error::remote_go_away(frame.debug_data().clone(), frame.reason());

        let peer = counts.peer();
        self.store.for_each(|stream| {
            if stream.id > last_stream_id && peer.is_local_init(stream.id) {
                counts.transition(stream, |counts, stream| {
                    actions.recv.handle_error(&err, &mut *stream);
                    actions.send.handle_error(send_buffer, stream, counts);
                })
            }
        });

        actions.conn_error = Some(err);

        Ok(())
    }

    fn recv_push_promise<B>(
        &mut self,
        send_buffer: &SendBuffer<B>,
        frame: frame::PushPromise,
    ) -> Result<(), Error> {
        let id = frame.stream_id();
        let promised_id = frame.promised_id();

        // First, ensure that the initiating stream is still in a valid state.
        let parent_key = match self.store.find_mut(&id) {
            Some(stream) => {
                // The GOAWAY process has begun. All streams with a greater ID
                // than specified as part of GOAWAY should be ignored.
                if id > self.actions.recv.max_stream_id() {
                    tracing::trace!(
                        "id ({:?}) > max_stream_id ({:?}), ignoring PUSH_PROMISE",
                        id,
                        self.actions.recv.max_stream_id()
                    );
                    return Ok(());
                }

                // The stream must be receive open
                if !stream.state.ensure_recv_open()? {
                    proto_err!(conn: "recv_push_promise: initiating stream is not opened");
                    return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
                }

                stream.key()
            }
            None => {
                proto_err!(conn: "recv_push_promise: initiating stream is in an invalid state");
                return Err(Error::library_go_away(Reason::PROTOCOL_ERROR));
            }
        };

        // TODO: Streams in the reserved states do not count towards the concurrency
        // limit. However, it seems like there should be a cap otherwise this
        // could grow in memory indefinitely.

        // Ensure that we can reserve streams
        self.actions.recv.ensure_can_reserve()?;

        // Next, open the stream.
        //
        // If `None` is returned, then the stream is being refused. There is no
        // further work to be done.
        if self
            .actions
            .recv
            .open(promised_id, Open::PushPromise, &mut self.counts)?
            .is_none()
        {
            return Ok(());
        }

        // Try to handle the frame and create a corresponding key for the pushed stream
        // this requires a bit of indirection to make the borrow checker happy.
        let child_key: Option<store::Key> = {
            // Create state for the stream
            let stream = self
                .store
                .insert(promised_id, {
                    Stream::new(
                        promised_id,
                        self.actions.send.init_window_sz(),
                        self.actions.recv.init_window_sz(),
                    )
                })
                .map_err(|_| Error::library_reset(promised_id, Reason::REFUSED_STREAM))?;

            let actions = &mut self.actions;

            self.counts.transition(stream, |counts, stream| {
                let stream_valid = actions.recv.recv_push_promise(frame, stream);

                match stream_valid {
                    Ok(()) => Ok(Some(stream.key())),
                    _ => {
                        let mut send_buffer = send_buffer.inner.lock().unwrap();
                        actions
                            .reset_on_recv_stream_err(
                                &mut *send_buffer,
                                stream,
                                counts,
                                stream_valid,
                            )
                            .map(|()| None)
                    }
                }
            })?
        };
        // If we're successful, push the headers and stream...
        if let Some(child) = child_key {
            let mut ppp = self.store[parent_key].pending_push_promises.take();
            ppp.push(&mut self.store.resolve(child));

            let parent = &mut self.store.resolve(parent_key);
            parent.pending_push_promises = ppp;
            parent.notify_push();
        };

        Ok(())
    }

    fn recv_eof<B>(
        &mut self,
        send_buffer: &SendBuffer<B>,
        clear_pending_accept: bool,
    ) -> Result<(), ()> {
        let actions = &mut self.actions;
        let counts = &mut self.counts;
        let mut send_buffer = send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        if actions.conn_error.is_none() {
            actions.conn_error = Some(
                io::Error::new(
                    io::ErrorKind::BrokenPipe,
                    "connection closed because of a broken pipe",
                )
                .into(),
            );
        }

        tracing::trace!("Streams::recv_eof");

        self.store.for_each(|stream| {
            counts.transition(stream, |counts, stream| {
                actions.recv.recv_eof(stream);

                // This handles resetting send state associated with the
                // stream
                actions.send.handle_error(send_buffer, stream, counts);
            })
        });

        actions.clear_queues(clear_pending_accept, &mut self.store, counts);
        Ok(())
    }

    fn poll_complete<T, B>(
        &mut self,
        send_buffer: &SendBuffer<B>,
        cx: &mut Context,
        dst: &mut Codec<T, Prioritized<B>>,
    ) -> Poll<io::Result<()>>
    where
        T: AsyncWrite + Unpin,
        B: Buf,
    {
        if let Some(slot) = self.actions.native_current.as_ref() {
            if let Some(watch) = slot.write_watch() {
                dst.register_native_current(watch);
            }
        }
        let mut send_buffer = send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        // Send WINDOW_UPDATE frames first
        //
        // TODO: It would probably be better to interleave updates w/ data
        // frames.
        ready!(
            self.actions
                .recv
                .poll_complete(cx, &mut self.store, &mut self.counts, dst)
        )?;

        // Send any other pending frames
        ready!(self.actions.send.poll_complete(
            cx,
            send_buffer,
            &mut self.store,
            &mut self.counts,
            dst
        ))?;

        // Nothing else to do, track the task
        self.actions.task = Some(cx.waker().clone());

        Poll::Ready(Ok(()))
    }

    fn send_reset<B>(
        &mut self,
        send_buffer: &SendBuffer<B>,
        id: StreamId,
        reason: Reason,
    ) -> Result<(), crate::proto::error::GoAway> {
        let key = match self.store.find_entry(id) {
            Entry::Occupied(e) => e.key(),
            Entry::Vacant(e) => {
                // Resetting a stream we don't know about? That could be OK...
                //
                // 1. As a server, we just received a request, but that request
                //    was bad, so we're resetting before even accepting it.
                //    This is totally fine.
                //
                // 2. The remote may have sent us a frame on new stream that
                //    it's *not* supposed to have done, and thus, we don't know
                //    the stream. In that case, sending a reset will "open" the
                //    stream in our store. Maybe that should be a connection
                //    error instead? At least for now, we need to update what
                //    our vision of the next stream is.
                if self.counts.peer().is_local_init(id) {
                    // We normally would open this stream, so update our
                    // next-send-id record.
                    self.actions.send.maybe_reset_next_stream_id(id);
                } else {
                    // We normally would recv this stream, so update our
                    // next-recv-id record.
                    self.actions.recv.maybe_reset_next_stream_id(id);
                }

                let stream = Stream::new(id, 0, 0);

                e.insert(stream).map_err(|_| crate::proto::error::GoAway {
                    debug_data: Bytes::new(),
                    reason: Reason::INTERNAL_ERROR,
                })?
            }
        };

        let stream = self.store.resolve(key);
        let mut send_buffer = send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;
        self.actions.send_reset(
            stream,
            reason,
            Initiator::Library,
            &mut self.counts,
            send_buffer,
        )
    }
}

impl<B> Streams<B, client::Peer>
where
    B: Buf,
{
    pub fn poll_pending_open(
        &mut self,
        cx: &Context,
        pending: Option<&OpaqueStreamRef>,
    ) -> Poll<Result<(), crate::Error>> {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        me.actions.ensure_no_conn_error()?;
        me.actions.retire_finished_native();
        if let Some(slot) = me.actions.native_current.as_ref() {
            if !slot.poll_admission(cx) {
                return Poll::Pending;
            }
        } else {
            me.actions.send.ensure_next_stream_id()?;
        }

        if let Some(pending) = pending {
            let mut stream = me.store.resolve(pending.key);
            tracing::trace!("poll_pending_open; stream = {:?}", stream.is_pending_open);
            if stream.is_pending_open {
                stream.wait_send(cx);
                return Poll::Pending;
            }
        }
        Poll::Ready(Ok(()))
    }
}

impl<B, P> Streams<B, P>
where
    P: Peer,
{
    pub fn as_dyn(&self) -> DynStreams<'_, B> {
        let Self {
            inner,
            send_buffer,
            _p,
        } = self;
        DynStreams {
            inner,
            send_buffer,
            peer: P::r#dyn(),
        }
    }

    /// This function is safe to call multiple times.
    ///
    /// A `Result` is returned to avoid panicking if the mutex is poisoned.
    pub fn recv_eof(&mut self, clear_pending_accept: bool) -> Result<(), ()> {
        self.as_dyn().recv_eof(clear_pending_accept)
    }

    pub(crate) fn max_send_streams(&self) -> usize {
        self.inner.lock().unwrap().counts.max_send_streams()
    }

    pub(crate) fn max_recv_streams(&self) -> usize {
        self.inner.lock().unwrap().counts.max_recv_streams()
    }

    #[cfg(feature = "unstable")]
    pub fn num_active_streams(&self) -> usize {
        let me = self.inner.lock().unwrap();
        me.store.num_active_streams()
    }

    pub fn has_streams(&self) -> bool {
        let me = self.inner.lock().unwrap();
        me.counts.has_streams()
    }

    pub fn has_streams_or_other_references(&self) -> bool {
        let me = self.inner.lock().unwrap();
        me.counts.has_streams() || me.refs > 1
    }

    #[cfg(feature = "unstable")]
    pub fn num_wired_streams(&self) -> usize {
        let me = self.inner.lock().unwrap();
        me.store.num_wired_streams()
    }
}

// no derive because we don't need B and P to be Clone.
impl<B, P> Clone for Streams<B, P>
where
    P: Peer,
{
    fn clone(&self) -> Self {
        self.inner.lock().unwrap().refs += 1;
        Streams {
            inner: self.inner.clone(),
            send_buffer: self.send_buffer.clone(),
            _p: ::std::marker::PhantomData,
        }
    }
}

impl<B, P> Drop for Streams<B, P>
where
    P: Peer,
{
    fn drop(&mut self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.refs -= 1;
            if inner.refs == 1 {
                if let Some(task) = inner.actions.task.take() {
                    task.wake();
                }
            }
        }
    }
}

// ===== impl StreamRef =====

impl<B> StreamRef<B> {
    pub fn send_data(&mut self, data: B, end_stream: bool) -> Result<(), UserError>
    where
        B: Buf,
    {
        let mut me = self.opaque.inner.lock().unwrap();
        let me = &mut *me;

        let stream = me.store.resolve(self.opaque.key);
        let actions = &mut me.actions;
        let mut send_buffer = self.send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        me.counts.transition(stream, |counts, stream| {
            // Create the data frame
            let mut frame = frame::Data::new(stream.id, data);
            frame.set_end_stream(end_stream);

            // Send the data frame
            actions
                .send
                .send_data(frame, send_buffer, stream, counts, &mut actions.task)
        })
    }

    pub fn send_trailers(&mut self, trailers: HeaderMap) -> Result<(), UserError> {
        let mut me = self.opaque.inner.lock().unwrap();
        let me = &mut *me;

        let stream = me.store.resolve(self.opaque.key);
        let actions = &mut me.actions;
        let mut send_buffer = self.send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        me.counts.transition(stream, |counts, stream| {
            // The stream's original also owns the trailer HPACK and frame
            // backing. Attach it before the encoder selects a write path.
            let frame = frame::Headers::trailers(stream.id, trailers);
            let frame = match stream.native_scope() {
                Some(scope) => frame.try_attach_native_scope(&scope).map_err(|_| UserError::Rejected)?,
                None => frame,
            };

            // Send the trailers frame
            actions
                .send
                .send_trailers(frame, send_buffer, stream, counts, &mut actions.task)
        })
    }

    pub fn send_reset(&mut self, reason: Reason) {
        let mut me = self.opaque.inner.lock().unwrap();
        let me = &mut *me;

        let stream = me.store.resolve(self.opaque.key);
        let mut send_buffer = self.send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        match me
            .actions
            .send_reset(stream, reason, Initiator::User, &mut me.counts, send_buffer)
        {
            Ok(()) => (),
            Err(crate::proto::error::GoAway { .. }) => {
                // this should never happen, because Initiator::User resets do
                // not count toward the local limit.
                // we could perhaps make this state impossible, if we made the
                // initiator argument a generic, and so this could return
                // Infallible instead of an impossible GoAway, but oh well.
                unreachable!("Initiator::User should not error sending reset");
            }
        }
    }

    pub fn send_informational_headers(&mut self, frame: frame::Headers) -> Result<(), UserError> {
        let mut me = self.opaque.inner.lock().unwrap();
        let me = &mut *me;

        let stream = me.store.resolve(self.opaque.key);
        let actions = &mut me.actions;
        let mut send_buffer = self.send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        me.counts.transition(stream, |counts, stream| {
            // For informational responses (1xx), we need to send headers without
            // changing the stream state. This allows multiple informational responses
            // to be sent before the final response.

            // Validate that this is actually an informational response
            debug_assert!(
                frame.is_informational(),
                "Frame must be informational after conversion from informational response"
            );

            // Ensure the frame is not marked as end_stream for informational responses
            if frame.is_end_stream() {
                return Err(UserError::UnexpectedFrameType);
            }

            // Send the interim informational headers directly to the buffer without state changes
            // This bypasses the normal send_headers flow that would transition the stream state
            actions.send.send_interim_informational_headers(
                frame,
                send_buffer,
                stream,
                counts,
                &mut actions.task,
            )
        })
    }

    pub fn send_response(
        &mut self,
        mut response: Response<()>,
        end_of_stream: bool,
    ) -> Result<(), UserError> {
        // Clear before taking lock, incase extensions contain a StreamRef.
        response.extensions_mut().clear();
        let mut me = self.opaque.inner.lock().unwrap();
        let me = &mut *me;

        let stream = me.store.resolve(self.opaque.key);
        let actions = &mut me.actions;
        let mut send_buffer = self.send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        let response_base = if stream.native_read_binding.is_some() {
            // The actual server origin installed the receive buffer's structural
            // base before binding this stream. The same connection pays send
            // links while the current pays the response headers and data.
            Some(actions.recv.source_buffer_base().ok_or(UserError::Rejected)?)
        } else {
            stream.native_raw_response_header_base.as_ref()
        };
        if let Some(base) = response_base {
            let capacity = send_buffer.capacity();
            if capacity != 0 && capacity != 4 && capacity != 8 { return Err(UserError::Rejected); }
            // SAME established Inner -> actual nongeneric pointer-array lock
            // order. The independent Control base never pays header/DATA bytes.
            send_buffer.adopt_known_base(base).map_err(|_| UserError::Rejected)?;
        }

        me.counts.transition(stream, |counts, stream| {
            let frame = if let Some(binding) = stream.native_read_binding.clone() {
                let mut frame = server::Peer::convert_send_message_native(
                    stream.id,
                    response,
                    end_of_stream,
                    &binding.physical_scope(),
                )?;
                frame.set_native_read_binding(binding);
                frame
            } else if let Some(scope) = stream.native_raw_response_header_scope.as_ref() {
                // Role installed from the genuine fixed incoming raw binding;
                // never derive it from response headers or a Job/current label.
                server::Peer::convert_send_message_native(stream.id, response, end_of_stream, scope,
                )?
            } else {
                server::Peer::convert_send_message(stream.id, response, end_of_stream)
            };

            actions
                .send
                .send_headers(frame, send_buffer, stream, counts, &mut actions.task)
        })
    }

    pub fn send_push_promise(
        &mut self,
        mut request: Request<()>,
    ) -> Result<StreamRef<B>, UserError> {
        // Clear before taking lock, incase extensions contain a StreamRef.
        request.extensions_mut().clear();
        let mut me = self.opaque.inner.lock().unwrap();
        let me = &mut *me;

        let mut send_buffer = self.send_buffer.inner.lock().unwrap();
        let send_buffer = &mut *send_buffer;

        let actions = &mut me.actions;
        let promised_id = actions.send.reserve_local()?;

        let child_key = {
            let mut child_stream = me
                .store
                .insert(
                    promised_id,
                    Stream::new(
                        promised_id,
                        actions.send.init_window_sz(),
                        actions.recv.init_window_sz(),
                    ),
                )
                .map_err(|_| UserError::Rejected)?;
            child_stream.state.reserve_local()?;
            child_stream.is_pending_push = true;
            child_stream.key()
        };

        let pushed = {
            let mut stream = me.store.resolve(self.opaque.key);

            let frame = crate::server::Peer::convert_push_message(stream.id, promised_id, request)?;

            actions
                .send
                .send_push_promise(frame, send_buffer, &mut stream, &mut actions.task)
        };

        if let Err(err) = pushed {
            let mut child_stream = me.store.resolve(child_key);
            child_stream.unlink();
            child_stream.remove();
            return Err(err);
        }

        me.refs += 1;
        let opaque =
            OpaqueStreamRef::new(self.opaque.inner.clone(), &mut me.store.resolve(child_key));

        Ok(StreamRef {
            opaque,
            send_buffer: self.send_buffer.clone(),
        })
    }

    /// Called by the server after the stream is accepted. Given that clients
    /// initialize streams by sending HEADERS, the request will always be
    /// available.
    ///
    /// # Panics
    ///
    /// This function panics if the request isn't present.
    pub fn take_request(&self) -> Request<()> {
        let mut me = self.opaque.inner.lock().unwrap();
        let me = &mut *me;

        let mut stream = me.store.resolve(self.opaque.key);
        me.actions.recv.take_request(&mut stream)
    }

    /// Called by a client to see if the current stream is pending open
    pub fn is_pending_open(&self) -> bool {
        let mut me = self.opaque.inner.lock().unwrap();
        me.store.resolve(self.opaque.key).is_pending_open
    }

    /// Request capacity to send data
    pub fn reserve_capacity(&mut self, capacity: WindowSize) {
        let mut me = self.opaque.inner.lock().unwrap();
        let me = &mut *me;

        let mut stream = me.store.resolve(self.opaque.key);

        me.actions
            .send
            .reserve_capacity(capacity, &mut stream, &mut me.counts)
    }

    /// Returns the stream's current send capacity.
    pub fn capacity(&self) -> WindowSize {
        let mut me = self.opaque.inner.lock().unwrap();
        let me = &mut *me;

        let mut stream = me.store.resolve(self.opaque.key);

        me.actions.send.capacity(&mut stream)
    }

    /// Request to be notified when the stream's capacity increases
    pub fn poll_capacity(&mut self, cx: &Context) -> Poll<Option<Result<WindowSize, UserError>>> {
        let mut me = self.opaque.inner.lock().unwrap();
        let me = &mut *me;

        let mut stream = me.store.resolve(self.opaque.key);

        me.actions.send.poll_capacity(cx, &mut stream)
    }

    /// Request to be notified for if a `RST_STREAM` is received for this stream.
    pub(crate) fn poll_reset(
        &mut self,
        cx: &Context,
        mode: proto::PollReset,
    ) -> Poll<Result<Reason, crate::Error>> {
        let mut me = self.opaque.inner.lock().unwrap();
        let me = &mut *me;

        let mut stream = me.store.resolve(self.opaque.key);

        me.actions.send.poll_reset(cx, &mut stream, mode)
    }

    pub fn clone_to_opaque(&self) -> OpaqueStreamRef {
        self.opaque.clone()
    }

    pub fn stream_id(&self) -> StreamId {
        self.opaque.stream_id()
    }
}

impl<B> Clone for StreamRef<B> {
    fn clone(&self) -> Self {
        StreamRef {
            opaque: self.opaque.clone(),
            send_buffer: self.send_buffer.clone(),
        }
    }
}

// ===== impl OpaqueStreamRef =====

impl OpaqueStreamRef {
    fn new(inner: Arc<Mutex<Inner>>, stream: &mut store::Ptr) -> OpaqueStreamRef {
        stream.ref_inc();
        OpaqueStreamRef {
            inner,
            key: stream.key(),
        }
    }
    /// Called by a client to check for a received response.
    pub fn poll_response(&mut self, cx: &Context) -> Poll<Result<Response<()>, proto::Error>> {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        let mut stream = me.store.resolve(self.key);

        me.actions.recv.poll_response(cx, &mut stream)
    }

    /// Called by a client to check for informational responses (1xx status codes)
    pub fn poll_informational(
        &mut self,
        cx: &Context,
    ) -> Poll<Option<Result<Response<()>, proto::Error>>> {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        let mut stream = me.store.resolve(self.key);

        me.actions.recv.poll_informational(cx, &mut stream)
    }
    /// Called by a client to check for a pushed request.
    pub fn poll_pushed(
        &mut self,
        cx: &Context,
    ) -> Poll<Option<Result<(Request<()>, OpaqueStreamRef), proto::Error>>> {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        let mut stream = me.store.resolve(self.key);
        me.actions
            .recv
            .poll_pushed(cx, &mut stream)
            .map_ok(|(h, key)| {
                me.refs += 1;
                let opaque_ref =
                    OpaqueStreamRef::new(self.inner.clone(), &mut me.store.resolve(key));
                (h, opaque_ref)
            })
    }

    pub(crate) fn native_current_read_binding(
        &self,
    ) -> Option<crate::native_read::NativeCurrentReadBinding> {
        self.inner.lock().unwrap().store[self.key]
            .native_read_binding
            .clone()
    }

    pub(crate) fn native_raw_job_stream_binding(
        &self,
    ) -> Option<crate::native_read::NativeRawJobStreamBinding> {
        // The actual live RecvStream reference owns this same Store key. Do not
        // retain a Runtime hook in Inner: that would introduce a new reverse
        // registry->origin->Inner->registry strong cycle. Borrow only identity.
        let id: u32 = {
            let inner = self.inner.lock().ok()?;
            inner.store[self.key].id.into()
        };
        if id == 0 {
            return None;
        }
        let origin = crate::native_connection_origin::NativeConnectionOrigin::from_existing(
            self.inner.clone(),
        );
        Some(crate::native_read::NativeRawJobStreamBinding::from_actual_stream(origin, id))
    }

    pub fn is_end_stream(&self) -> bool {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        let stream = me.store.resolve(self.key);

        me.actions.recv.is_end_stream(&stream)
    }

    pub fn poll_data(&mut self, cx: &Context) -> Poll<Option<Result<Bytes, proto::Error>>> {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        let mut stream = me.store.resolve(self.key);

        me.actions.recv.poll_data(cx, &mut stream)
    }

    pub fn poll_trailers(&mut self, cx: &Context) -> Poll<Option<Result<HeaderMap, proto::Error>>> {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        let mut stream = me.store.resolve(self.key);

        me.actions.recv.poll_trailers(cx, &mut stream)
    }

    pub(crate) fn available_recv_capacity(&self) -> isize {
        let me = self.inner.lock().unwrap();
        let me = &*me;

        let stream = &me.store[self.key];
        stream.recv_flow.available().into()
    }

    pub(crate) fn used_recv_capacity(&self) -> WindowSize {
        let me = self.inner.lock().unwrap();
        let me = &*me;

        let stream = &me.store[self.key];
        stream.in_flight_recv_data
    }

    /// Releases recv capacity back to the peer. This may result in sending
    /// WINDOW_UPDATE frames on both the stream and connection.
    pub fn release_capacity(&mut self, capacity: WindowSize) -> Result<(), UserError> {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        let mut stream = me.store.resolve(self.key);

        me.actions
            .recv
            .release_capacity(capacity, &mut stream, &mut me.actions.task)
    }

    /// Clear the receive queue and set the status to no longer receive data frames.
    pub(crate) fn clear_recv_buffer(&mut self) {
        let mut me = self.inner.lock().unwrap();
        let me = &mut *me;

        let mut stream = me.store.resolve(self.key);
        stream.is_recv = false;
        me.actions.recv.clear_recv_buffer(&mut stream);
    }

    pub fn stream_id(&self) -> StreamId {
        self.inner.lock().unwrap().store[self.key].id
    }
}

impl fmt::Debug for OpaqueStreamRef {
    fn fmt(&self, fmt: &mut fmt::Formatter) -> fmt::Result {
        use std::sync::TryLockError::*;

        match self.inner.try_lock() {
            Ok(me) => {
                let stream = &me.store[self.key];
                fmt.debug_struct("OpaqueStreamRef")
                    .field("stream_id", &stream.id)
                    .field("ref_count", &stream.ref_count)
                    .finish()
            }
            Err(Poisoned(_)) => fmt
                .debug_struct("OpaqueStreamRef")
                .field("inner", &"<Poisoned>")
                .finish(),
            Err(WouldBlock) => fmt
                .debug_struct("OpaqueStreamRef")
                .field("inner", &"<Locked>")
                .finish(),
        }
    }
}

impl Clone for OpaqueStreamRef {
    fn clone(&self) -> Self {
        // Increment the ref count
        let mut inner = self.inner.lock().unwrap();
        inner.store.resolve(self.key).ref_inc();
        inner.refs += 1;

        OpaqueStreamRef {
            inner: self.inner.clone(),
            key: self.key,
        }
    }
}

impl Drop for OpaqueStreamRef {
    fn drop(&mut self) {
        drop_stream_ref(&self.inner, self.key);
    }
}

// TODO: Move back in fn above
fn drop_stream_ref(inner: &Mutex<Inner>, key: store::Key) {
    let mut me = match inner.lock() {
        Ok(inner) => inner,
        Err(_) => {
            if ::std::thread::panicking() {
                tracing::trace!("StreamRef::drop; mutex poisoned");
                return;
            } else {
                panic!("StreamRef::drop; mutex poisoned");
            }
        }
    };

    let me = &mut *me;
    me.refs -= 1;
    let mut stream = me.store.resolve(key);

    tracing::trace!("drop_stream_ref; stream={:?}", stream);

    // decrement the stream's ref count by 1.
    stream.ref_dec();

    let actions = &mut me.actions;

    // If the stream is not referenced and it is already
    // closed (does not have to go through logic below
    // of canceling the stream), we should notify the task
    // (connection) so that it can close properly
    if stream.ref_count == 0 && stream.is_closed() {
        if let Some(task) = actions.task.take() {
            task.wake();
        }
    }

    me.counts.transition(stream, |counts, stream| {
        maybe_cancel(stream, actions, counts);

        if stream.ref_count == 0 {
            // Release any recv window back to connection, no one can access
            // it anymore.
            actions
                .recv
                .release_closed_capacity(stream, &mut actions.task);

            // We won't be able to reach our push promises anymore
            let mut ppp = stream.pending_push_promises.take();
            while let Some(promise) = ppp.pop(stream.store_mut()) {
                counts.transition(promise, |counts, stream| {
                    maybe_cancel(stream, actions, counts);
                });
            }
        }
    });
}

fn maybe_cancel(stream: &mut store::Ptr, actions: &mut Actions, counts: &mut Counts) {
    if stream.is_canceled_interest() {
        // Server is allowed to early respond without fully consuming the client input stream
        // But per the RFC, must send a RST_STREAM(NO_ERROR) in such cases. https://www.rfc-editor.org/rfc/rfc7540#section-8.1
        // Some other http2 implementation may interpret other error code as fatal if not respected (i.e: nginx https://trac.nginx.org/nginx/ticket/2376)
        let reason = if counts.peer().is_server()
            && stream.state.is_send_closed()
            && stream.state.is_recv_streaming()
        {
            Reason::NO_ERROR
        } else {
            Reason::CANCEL
        };

        actions
            .send
            .schedule_implicit_reset(stream, reason, counts, &mut actions.task);
        actions.recv.enqueue_reset_expiration(stream, counts);
    }
}

// ===== impl SendBuffer =====

impl<B> SendBuffer<B> {
    fn new() -> Self {
        let inner = Mutex::new(Buffer::new());
        SendBuffer { inner }
    }

    pub fn is_empty(&self) -> bool {
        let buf = self.inner.lock().unwrap();
        buf.is_empty()
    }
}

// ===== impl Actions =====

impl Actions {
    fn retire_finished_native(&mut self) {
        if self
            .native_current
            .as_ref()
            .map_or(false, |slot| slot.phase_finished())
        {
            let mut slot = self.native_current.take().expect("finished native slot");
            slot.next = self.native_retired.take();
            self.native_retired = Some(slot);
        }
    }

    fn send_reset<B>(
        &mut self,
        stream: store::Ptr,
        reason: Reason,
        initiator: Initiator,
        counts: &mut Counts,
        send_buffer: &mut Buffer<Frame<B>>,
    ) -> Result<(), crate::proto::error::GoAway> {
        counts.transition(stream, |counts, stream| {
            if initiator.is_library() {
                if counts.can_inc_num_local_error_resets() {
                    counts.inc_num_local_error_resets();
                } else {
                    tracing::warn!(
                        "locally-reset streams reached limit ({:?})",
                        counts.max_local_error_resets().unwrap(),
                    );
                    return Err(crate::proto::error::GoAway {
                        reason: Reason::ENHANCE_YOUR_CALM,
                        debug_data: "too_many_internal_resets".into(),
                    });
                }
            }

            self.send.send_reset(
                reason,
                initiator,
                send_buffer,
                stream,
                counts,
                &mut self.task,
            );
            self.recv.enqueue_reset_expiration(stream, counts);
            // if a RecvStream is parked, ensure it's notified
            stream.notify_recv();

            Ok(())
        })
    }

    fn reset_on_recv_stream_err<B>(
        &mut self,
        buffer: &mut Buffer<Frame<B>>,
        stream: &mut store::Ptr,
        counts: &mut Counts,
        res: Result<(), Error>,
    ) -> Result<(), Error> {
        if let Err(Error::Reset(stream_id, reason, initiator)) = res {
            debug_assert_eq!(stream_id, stream.id);

            if counts.can_inc_num_local_error_resets() {
                counts.inc_num_local_error_resets();

                // Reset the stream.
                self.send
                    .send_reset(reason, initiator, buffer, stream, counts, &mut self.task);
                self.recv.enqueue_reset_expiration(stream, counts);
                // if a RecvStream is parked, ensure it's notified
                stream.notify_recv();
                Ok(())
            } else {
                tracing::warn!(
                    "reset_on_recv_stream_err; locally-reset streams reached limit ({:?})",
                    counts.max_local_error_resets().unwrap(),
                );
                Err(Error::library_go_away_data(
                    Reason::ENHANCE_YOUR_CALM,
                    "too_many_internal_resets",
                ))
            }
        } else {
            res
        }
    }

    fn ensure_not_idle(&mut self, peer: peer::Dyn, id: StreamId) -> Result<(), Reason> {
        if peer.is_local_init(id) {
            self.send.ensure_not_idle(id)
        } else {
            self.recv.ensure_not_idle(id)
        }
    }

    fn ensure_no_conn_error(&self) -> Result<(), proto::Error> {
        if let Some(ref err) = self.conn_error {
            Err(err.clone())
        } else {
            Ok(())
        }
    }

    /// Check if we possibly could have processed and since forgotten this stream.
    ///
    /// If we send a RST_STREAM for a stream, we will eventually "forget" about
    /// the stream to free up memory. It's possible that the remote peer had
    /// frames in-flight, and by the time we receive them, our own state is
    /// gone. We *could* tear everything down by sending a GOAWAY, but it
    /// is more likely to be latency/memory constraints that caused this,
    /// and not a bad actor. So be less catastrophic, the spec allows
    /// us to send another RST_STREAM of STREAM_CLOSED.
    fn may_have_forgotten_stream(&self, peer: peer::Dyn, id: StreamId) -> bool {
        if id.is_zero() {
            return false;
        }
        if peer.is_local_init(id) {
            self.send.may_have_created_stream(id)
        } else {
            self.recv.may_have_created_stream(id)
        }
    }

    fn clear_queues(&mut self, clear_pending_accept: bool, store: &mut Store, counts: &mut Counts) {
        self.recv.clear_queues(clear_pending_accept, store, counts);
        self.send.clear_queues(store, counts);
    }
}

pub(crate) fn native_inner_control_requested_layouts()
-> Result<[bytes::native_funding::RequestedLayout; 3], bytes::native_funding::Error> {
    use bytes::native_funding::{Error, RequestedLayout, Role};
    use std::alloc::Layout;
    let arc = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<Mutex<Inner>>())
        .map_err(|_| Error::Capacity)?
        .0
        .pad_to_align();
    Ok([
        RequestedLayout {
            role: Role::Shared,
            layout: arc,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: crate::native_inner::mutex_backend_layout()?,
        },
        RequestedLayout {
            role: Role::Invoice,
            layout: crate::native_inner::owner_layout(),
        },
    ])
}

#[cfg(test)]
mod native_inner_control_tests {
    use super::*;
    use crate::native_inner::probe;
    use bytes::native_funding::{
        AllocationOwner, AllocationRequest, AllocationScope, Charge, ConnectionControlScopeRef,
        Error as FundingError, RequestedLayout, ScopeRef,
    };
    use std::{
        alloc::Layout,
        sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    };
    #[derive(Default)]
    struct Original {
        live: AtomicUsize,
        calls: AtomicUsize,
        refuse: AtomicBool,
    }
    struct Paid {
        original: Arc<Original>,
        amount: usize,
    }
    // SAFETY: The finite fixture verifies actual Arc, backend, children and Owner System frees before its sole Paid owner credits the exact original debit.
    unsafe impl AllocationOwner for Paid {
        fn destroy(self: Box<Self>) {
            #[inline(never)]
            #[allow(clippy::boxed_local)]
            fn unbox(value: Box<Paid>) -> Paid {
                *value
            }
            let paid = unbox(self);
            probe::actual_all_released();
            paid.original.live.fetch_sub(paid.amount, Ordering::SeqCst);
        }
    }
    // SAFETY: isolated source physical oracle, not application currency/Source.
    // Exact private nongeneric actualArc/backend/Owner family and IPC0 only.
    unsafe impl AllocationScope for Original {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, FundingError> {
            Err(FundingError::ScopeMismatch)
        }
        fn reserve_request(
            self: Arc<Self>,
            request: AllocationRequest<'_>,
        ) -> Result<Charge, FundingError> {
            if self.refuse.load(Ordering::SeqCst) {
                return Err(FundingError::Refused);
            }
            let actual = native_inner_control_requested_layouts()?;
            if request.total_ipc_bytes()? != 0
                || request.actual.len() != 3
                || !request
                    .actual
                    .iter()
                    .zip(actual)
                    .all(|(a, b)| a.role == b.role && a.layout == b.layout)
            {
                return Err(FundingError::InvalidRequest);
            }
            let amount = request
                .actual
                .iter()
                .map(|part| part.layout.size())
                .sum::<usize>()
                + Layout::new::<Paid>().size();
            self.live.fetch_add(amount, Ordering::SeqCst);
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(
                // SAFETY: The fixture debited the independently checked exact Inner layouts and actual Paid owner before charge construction; the consuming owner checks physical retirement.
                unsafe {
                Charge::from_prepaid_owner(Box::new(Paid {
                    original: self,
                    amount,
                }))
            },
            )
        }
    }
    fn config() -> Config {
        Config {
            initial_max_send_streams: 100,
            local_max_buffer_size: 65535,
            local_next_stream_id: 1.into(),
            local_push_enabled: false,
            extended_connect_protocol_enabled: false,
            local_reset_duration: std::time::Duration::from_secs(1),
            local_reset_max: 10,
            remote_reset_max: 10,
            remote_max_initiated: Some(100),
            remote_init_window_sz: 65535,
            local_max_error_reset_streams: Some(10),
        }
    }
    fn base(original: &Arc<Original>) -> ConnectionControlScopeRef {
        // SAFETY: The isolated exact-layout/IPC fixture retains this same prepaid original scope and marks it structural; no application source or account is created.
        unsafe {
            ConnectionControlScopeRef::from_prepaid_scope(ScopeRef::from_prepaid_scope(
                original.clone(),
            ))
        }
    }
    #[test]
    fn actual_inner_last_arc_mutex_children_owner_system_free_before_original_credit() {
        probe::begin();
        let source = Inner::new(peer::Dyn::Client, config());
        let child = String::from(
            "ordinary child contents have their own source, not adopted as base payload",
        );
        probe::bind(
            3,
            child.as_ptr(),
            Layout::array::<u8>(child.capacity()).unwrap(),
        );
        source.lock().unwrap().actions.conn_error =
            Some(proto::Error::Io(io::ErrorKind::Other, Some(child)));
        let origin =
            crate::native_connection_origin::NativeConnectionOrigin::from_existing(source.clone());
        let original = Arc::new(Original::default());
        let mut keeper =
            // SAFETY: This origin was made from the actual retained Inner and the fixture pays only its exact structural layouts; the keeper preserves all aliases until real retirement.
            unsafe { origin.try_adopt_inner_control(&origin, &base(&original)) }.unwrap();
        assert!(original.live.load(Ordering::SeqCst) > 0);
        let late = source.clone();
        drop(source);
        drop(origin);
        assert!(!keeper.try_retire().unwrap());
        assert_eq!(probe::orders(), [0; 4]);
        drop(late);
        assert!(keeper.try_retire().unwrap());
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        let order = probe::orders();
        assert!(
            order[0] > 0 && order[0] < order[1] && order[1] < order[3] && order[3] < order[2],
            "actual Arc / backend / child / Owner free ordering: {order:?}"
        );
        probe::stop();
    }
    #[test]
    fn actual_inner_foreign_quota_and_duplicate_refuse_before_owner_box_no_refinance() {
        let other = Inner::new(peer::Dyn::Client, config());
        let other = crate::native_connection_origin::NativeConnectionOrigin::from_existing(other);
        probe::begin();
        let source = Inner::new(peer::Dyn::Client, config());
        let origin =
            crate::native_connection_origin::NativeConnectionOrigin::from_existing(source.clone());
        let original = Arc::new(Original::default());
        assert!(matches!(
            // SAFETY: Both origins wrap actual retained Inner values and the fixture payer has exact admission. The deliberately foreign origin is refused before adopting or retiring either allocation.
            unsafe { origin.try_adopt_inner_control(&other, &base(&original)) },
            Err(FundingError::ScopeMismatch)
        ));
        assert_eq!(original.calls.load(Ordering::SeqCst), 0);
        assert!(!probe::bound(2));
        original.refuse.store(true, Ordering::SeqCst);
        assert!(matches!(
            // SAFETY: The actual origin/Inner remain alive; the fixture refusal occurs before fee-owner construction, so the call cannot adopt unpaid storage.
            unsafe { origin.try_adopt_inner_control(&origin, &base(&original)) },
            Err(FundingError::Refused)
        ));
        assert!(!probe::bound(2));
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        original.refuse.store(false, Ordering::SeqCst);
        let mut keeper =
            // SAFETY: This actual origin and exact fixture original are independently retained; successful adoption returns the unique keeper for the real Inner allocation.
            unsafe { origin.try_adopt_inner_control(&origin, &base(&original)) }.unwrap();
        let live = original.live.load(Ordering::SeqCst);
        let foreign = Arc::new(Original::default());
        assert!(matches!(
            // SAFETY: The actual origin is retained and the foreign fixture original is only a refusal input; source identity checks precede any adoption or refinancing.
            unsafe { origin.try_adopt_inner_control(&origin, &base(&foreign)) },
            Err(FundingError::ScopeMismatch)
        ));
        assert_eq!(foreign.calls.load(Ordering::SeqCst), 0);
        assert!(matches!(
            // SAFETY: The actual origin and original are retained; duplicate adoption must refuse before creating a second keeper or returning any existing debt.
            unsafe { origin.try_adopt_inner_control(&origin, &base(&original)) },
            Err(FundingError::UnknownOwnership)
        ));
        assert_eq!(original.live.load(Ordering::SeqCst), live);
        assert_eq!(original.calls.load(Ordering::SeqCst), 1);
        drop(origin);
        drop(source);
        assert!(keeper.try_retire().unwrap());
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        probe::stop();
        drop(other);
    }
    #[test]
    fn actual_inner_unknown_drop_keeps_complete_arc_and_stable_owner_original_debt() {
        probe::begin();
        let source = Inner::new(peer::Dyn::Client, config());
        let origin =
            crate::native_connection_origin::NativeConnectionOrigin::from_existing(source.clone());
        let original = Arc::new(Original::default());
        let keeper =
            // SAFETY: The actual origin and exact-layout fixture remain alive. Unknown keeper Drop intentionally retains the complete Inner and original instead of claiming free.
            unsafe { origin.try_adopt_inner_control(&origin, &base(&original)) }.unwrap();
        drop(keeper);
        drop(origin);
        drop(source);
        assert!(original.live.load(Ordering::SeqCst) > 0);
        assert_eq!(
            probe::orders(),
            [0; 4],
            "unknown preserves BOTH real Arc+stable Owner, not a dangling marker"
        );
        probe::stop();
    }
    #[test]
    fn actual_inner_ordinary_without_adoption_keeps_original_public_drop_behavior() {
        probe::begin();
        let source = Inner::new(peer::Dyn::Client, config());
        let alias = source.clone();
        drop(source);
        assert_eq!(probe::orders()[0], 0);
        drop(alias);
        let orders = probe::orders();
        assert!(orders[0] > 0 && orders[1] > 0);
        assert!(!probe::bound(2));
        probe::stop();
    }
    #[test]
    fn actual_inner_poisoned_mutex_retains_whole_children_owner_debt_after_arc_backend_free() {
        probe::begin();
        let source = Inner::new(peer::Dyn::Client, config());
        let child =
            String::from("unknown partially operated child retained after real Mutex poison");
        probe::bind(
            3,
            child.as_ptr(),
            Layout::array::<u8>(child.capacity()).unwrap(),
        );
        source.lock().unwrap().actions.conn_error =
            Some(proto::Error::Io(io::ErrorKind::Other, Some(child)));
        let origin =
            crate::native_connection_origin::NativeConnectionOrigin::from_existing(source.clone());
        let original = Arc::new(Original::default());
        let mut keeper =
            // SAFETY: The actual origin/Inner and exact-layout fixture are live; the keeper remains owning through the later deliberate mutex poison and preserves unknown debt.
            unsafe { origin.try_adopt_inner_control(&origin, &base(&original)) }.unwrap();
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _guard = source.lock().unwrap();
                panic!("selected real Inner operation panic");
            }))
            .is_err()
        );
        assert!(source.is_poisoned());
        drop(origin);
        drop(source);
        assert!(matches!(
            keeper.try_retire(),
            Err(FundingError::UnknownOwnership)
        ));
        let order = probe::orders();
        assert!(
            order[0] > 0 && order[1] > 0,
            "actual Arc/backend free is observed, not claimed as whole clean"
        );
        assert_eq!(order[2], 0, "stable Owner and full original loan remain");
        assert_eq!(order[3], 0, "poisoned child storage remains owned/held");
        assert!(original.live.load(Ordering::SeqCst) > 0);
        assert!(matches!(
            keeper.try_retire(),
            Err(FundingError::UnknownOwnership)
        ));
        drop(keeper);
        assert!(original.live.load(Ordering::SeqCst) > 0);
        probe::stop();
    }
}

#[cfg(test)]
mod rejected_written_bootstrap_tests {
    use super::*;
    use crate::native_bootstrap::{
        PreparedBootstrapWake,
        current_cell_tests::{Original, selected_wake},
    };
    use crate::native_connection_origin::{NativeConnectionOrigin, SourceOrigin};
    use crate::native_current::stream_box_probe as probe;
    use std::sync::atomic::{AtomicBool, Ordering};
    fn source() -> Arc<Mutex<Inner>> {
        Inner::new(
            peer::Dyn::Client,
            Config {
                initial_max_send_streams: 4,
                local_max_buffer_size: 1024,
                local_next_stream_id: StreamId::from(1),
                local_push_enabled: false,
                extended_connect_protocol_enabled: false,
                local_reset_duration: std::time::Duration::from_secs(1),
                local_reset_max: 4,
                remote_reset_max: 4,
                remote_init_window_sz: 65535,
                remote_max_initiated: Some(4),
                local_max_error_reset_streams: Some(4),
            },
        )
    }
    #[test]
    fn known_rejection_consumes_only_same_actual_origin_selector_scope_and_all17_written() {
        let _serial = probe::SERIAL.lock().unwrap();
        let source = source();
        let foreign = NativeConnectionOrigin::from_existing(self::source());
        let origin = NativeConnectionOrigin::from_existing(source.clone());
        let original = Arc::new(Original::default());
        let retired = Arc::new(AtomicBool::new(false));
        let selector = [7; 8];
        let wake = selected_wake(&original, &retired, selector);
        let scope = wake.physical_scope().unwrap();
        let other = selected_wake(
            &Arc::new(Original::default()),
            &Arc::new(AtomicBool::new(false)),
            selector,
        );
        let other_scope = other.physical_scope().unwrap();
        drop(other);
        probe::begin(crate::native_bootstrap::requested_cell_layouts()[0].layout);
        let prepared = PreparedBootstrapWake::try_new(wake).unwrap();
        assert!(
            origin
                .request_prepared_bootstrap_wake(&origin, prepared)
                .is_ok()
        );
        // No actual rejected-source claim may retire a partial frame or
        // another source. These source-only tests model the caller's already
        // validated three-phase refusal, never an application qualifier.
        // SAFETY: This isolated fixture has no accepted Job and models a known rejection. Foreign identity and incomplete-write cases must refuse before touching the actual held wake.
        unsafe {
            assert!(
                origin
                    .retire_known_rejected_written_bootstrap(&foreign, &selector, &scope)
                    .is_err()
            );
            assert!(
                origin
                    .retire_known_rejected_written_bootstrap(&origin, &selector, &scope)
                    .is_err()
            );
        }
        source
            .lock()
            .unwrap()
            .actions
            .native_bootstrap
            .as_mut()
            .unwrap()
            .wake_mut()
            .advance(16);
        // SAFETY: The source-only fixture still has no accepted Job; only 16 of the actual 17 wake bytes are advanced, so this known rejection must not retire the held owner.
        unsafe {
            assert!(
                origin
                    .retire_known_rejected_written_bootstrap(&origin, &selector, &scope)
                    .is_err()
            );
        }
        source
            .lock()
            .unwrap()
            .actions
            .native_bootstrap
            .as_mut()
            .unwrap()
            .wake_mut()
            .advance(1);
        // SAFETY: The fixture establishes known rejection with all actual wake bytes advanced. Wrong selector or original must refuse before touching the retained matching owner.
        unsafe {
            assert!(
                origin
                    .retire_known_rejected_written_bootstrap(&origin, &[9; 8], &scope)
                    .is_err()
            );
            assert!(
                origin
                    .retire_known_rejected_written_bootstrap(&origin, &selector, &other_scope)
                    .is_err()
            );
        }
        assert!(!probe::FREED.load(Ordering::SeqCst));
        assert!(!retired.load(Ordering::SeqCst));
        assert!(original.live.load(Ordering::SeqCst) > 0);
        // SAFETY: The isolated no-Job fixture establishes known rejection, complete actual 17-byte write, and exact issuing origin/selector/scope; only that real held wake may retire.
        unsafe {
            origin
                .retire_known_rejected_written_bootstrap(&origin, &selector, &scope)
                .unwrap();
        }
        assert!(probe::FREED.load(Ordering::SeqCst));
        assert_eq!(original.live.load(Ordering::SeqCst), 0);
        assert!(retired.load(Ordering::SeqCst));
        assert!(!source.native_ping_pending().unwrap());
        // SAFETY: The same isolated known rejection is now already consumed; the private method must refuse its duplicate before finding or retiring any owner.
        unsafe {
            assert!(
                origin
                    .retire_known_rejected_written_bootstrap(&origin, &selector, &scope)
                    .is_err()
            );
        }
        probe::end();
    }
}

#[cfg(test)]
mod process_raw_response_header_binding_tests {
    use super::*;
    use crate::native_connection_origin::NativeConnectionOrigin;
    use crate::native_read::{NativeRawJobStreamBinding, NativeRawPrefixKind, NativeRawReadRoute};
    use bytes::native_funding::{AllocationScope, Charge, Error, RequestedLayout, ScopeRef};
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Original(Arc<AtomicUsize>);
    impl Drop for Original { fn drop(&mut self) { self.0.fetch_add(1, Ordering::SeqCst); } }
    // Source identity/lifetime fixture only. It issues no allocation charges,
    // application original, authenticated Runtime or Job/Source authority.
    // SAFETY: identity/lifetime fixture only: every allocation request refuses, so no charge or application funding can be issued.
    unsafe impl AllocationScope for Original {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> { Err(Error::Refused) }
    }
    fn scope(drops: &Arc<AtomicUsize>) -> ScopeRef {
        // SAFETY: this fixture retains only an existing finite identity and drop observer; its scope refuses all allocation requests and cannot qualify an application source.
        unsafe { ScopeRef::from_prepaid_scope(Arc::new(Original(drops.clone()))) }
    }
    fn source(server: bool) -> Arc<Mutex<Inner>> {
        Inner::new(if server { peer::Dyn::Server } else { peer::Dyn::Client }, Config {
            initial_max_send_streams: 4,
            local_max_buffer_size: 1024,
            local_next_stream_id: StreamId::from(if server { 2 } else { 1 }),
            local_push_enabled: false,
            extended_connect_protocol_enabled: false,
            local_reset_duration: std::time::Duration::from_secs(1),
            local_reset_max: 4, remote_reset_max: 4,
            remote_init_window_sz: 65535, remote_max_initiated: Some(4),
            local_max_error_reset_streams: Some(4),
        },
        )
    }
    fn stream(source: &Arc<Mutex<Inner>>, stage: u8) {
        let mut inner = source.lock().unwrap();
        let mut stream = inner.store.insert(3.into(), Stream::new(3.into(), 65535, 65535)).unwrap();
        if stage != 5 {
            let headers = frame::Headers::new(3.into(), frame::Pseudo::default(), http::HeaderMap::new());
            stream.state.recv_open(&headers).unwrap();
        }
        stream.native_raw_read_route = Some(NativeRawReadRoute {
            kind: NativeRawPrefixKind::Request, valid_profile: true, resolver: None,
        });
        match stage {
            1 => stream.state.send_open(false).unwrap(),
            2 => stream.state.recv_reset(frame::Reset::new(3.into(), Reason::CANCEL), false),
            3 => stream.state.recv_close().unwrap(),
            4 => { stream.unlink(); stream.remove(); }
            _ => (),
        }
    }
    #[test]
    fn process_raw_header_binding_accepts_first_actual_open_but_rejects_rebinding_and_foreign_origin() {
        let source = source(true);
        let origin = NativeConnectionOrigin::from_existing(source.clone());
        origin.enable_raw_request_profile().unwrap(); stream(&source, 0);
        let binding = NativeRawJobStreamBinding::from_actual_stream(origin.clone(), 3);
        let foreign = NativeConnectionOrigin::from_existing(self::source(true));
        let drops = Arc::new(AtomicUsize::new(0)); let a = scope(&drops); let b = scope(&drops);
        // SAFETY: finite identity-only structural fixture; this alias does not fund allocations or create an application connection base.
        let base = unsafe { bytes::native_funding::ConnectionControlScopeRef::from_prepaid_scope(a.clone()) };
        // SAFETY: the fixture owns the actual source/origin and supplies its fixed structural alias; foreign/rebinding calls are deliberate refusal probes, not Source qualification.
        unsafe {
            assert!(binding.install_process_response_header_scope(&foreign, &a, &base).is_err());
            binding.install_process_response_header_scope(&origin, &a, &base).unwrap();
            assert!(binding.install_process_response_header_scope(&origin, &a, &base).is_err());
            assert!(binding.install_process_response_header_scope(&origin, &b, &base).is_err());
        }
        let mut inner = source.lock().unwrap();
        assert!(matches!(inner.store.native_scope_for_frame(3.into()), Some(None)), "header role does not become a DATA/current scope");
        let stream = inner.store.find_mut(&3.into()).unwrap();
        assert!(stream.native_read_binding.is_none());
        assert!(stream.native_raw_response_header_scope.as_ref().unwrap().is_same_scope(&a));
    }
    #[test]
    fn process_raw_header_binding_rejects_real_late_reset_eof_removed_idle_and_client_states() {
        let drops = Arc::new(AtomicUsize::new(0)); let scope = scope(&drops);
        // SAFETY: finite identity-only structural alias; no allocation funding or application connection-base qualification follows.
        let base = unsafe { bytes::native_funding::ConnectionControlScopeRef::from_prepaid_scope(scope.clone()) };
        for stage in 1..=5 {
            let source = source(true); let origin = NativeConnectionOrigin::from_existing(source.clone());
            origin.enable_raw_request_profile().unwrap(); stream(&source, stage);
            let binding = NativeRawJobStreamBinding::from_actual_stream(origin.clone(), 3);
            // SAFETY: same actual finite origin and structural alias; invalid source states must refuse before installation or constructors.
            assert!(unsafe { binding.install_process_response_header_scope(&origin, &scope, &base) }.is_err(), "real stream state {stage}");
        }
        let source = source(false); let origin = NativeConnectionOrigin::from_existing(source.clone()); stream(&source, 0);
        let binding = NativeRawJobStreamBinding::from_actual_stream(origin.clone(), 3);
        // SAFETY: same fixture origin and alias, deliberately tested on a client source where the server-only installation must refuse.
        assert!(unsafe { binding.install_process_response_header_scope(&origin, &scope, &base) }.is_err());
    }
    #[test]
    fn process_raw_header_binding_keeps_its_scope_until_actual_stream_and_late_alias_drop() {
        let source = source(true); let origin = NativeConnectionOrigin::from_existing(source.clone());
        origin.enable_raw_request_profile().unwrap(); stream(&source, 0);
        let binding = NativeRawJobStreamBinding::from_actual_stream(origin.clone(), 3);
        let drops = Arc::new(AtomicUsize::new(0)); let scope = scope(&drops);
        // SAFETY: finite identity-only structural alias; no allocation funding or application connection-base qualification follows.
        let base = unsafe { bytes::native_funding::ConnectionControlScopeRef::from_prepaid_scope(scope.clone()) };
        // SAFETY: this finite server fixture owns the actual open stream/origin and independent structural alias; it asserts only alias lifetime, never application qualification.
        unsafe { binding.install_process_response_header_scope(&origin, &scope, &base).unwrap(); }
        let alias = {
            let mut inner = source.lock().unwrap(); let mut stream = inner.store.find_mut(&3.into()).unwrap();
            let alias = stream.native_raw_response_header_scope.as_ref().unwrap().clone();
            stream.unlink(); stream.remove(); alias
        };
        drop(scope); drop(base); drop(binding); drop(origin); drop(source);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        drop(alias); assert_eq!(drops.load(Ordering::SeqCst), 1);
    }

    // Source/phase fixture only, not an application original or reserved-stream
    // admission. The production factory regression owns genuine caller proof.
    #[derive(Default)]
    struct MetadataOriginal { live: AtomicUsize, field_constructors: AtomicUsize }
    struct MetadataOwner(Arc<MetadataOriginal>);
    #[inline(never)]
    #[allow(clippy::boxed_local)]
    fn unbox_metadata_owner(owner: Box<MetadataOwner>) -> MetadataOwner { *owner }
    // SAFETY: the finite fixture increments its owning charge census before this real Box; consuming unbox frees the Box before returning that count, without application credit.
    unsafe impl bytes::native_funding::AllocationOwner for MetadataOwner {
        fn destroy(self: Box<Self>) {
            let owner = unbox_metadata_owner(self); // actual owner Box free first
            owner.0.live.fetch_sub(1, Ordering::SeqCst);
        }
    }
    impl MetadataOriginal {
        fn charge(self: Arc<Self>) -> Charge {
            self.live.fetch_add(1, Ordering::SeqCst);
            // SAFETY: the owning finite charge census was incremented before this concrete Box; its consuming owner performs physical unbox before decrement.
            unsafe { Charge::from_prepaid_owner(Box::new(MetadataOwner(self))) }
        }
    }
    // SAFETY: this finite phase/source fixture accepts only its explicit stream layout and closed metadata operation; its counters provide no application money or Source authority.
    unsafe impl AllocationScope for MetadataOriginal {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> { Err(Error::Refused) }
        fn reserve_request(self: Arc<Self>, request: bytes::native_funding::AllocationRequest<'_>) -> Result<Charge, Error> {
            let expected = store::native_stream_state_requested_layouts();
            if request.ipc != bytes::native_funding::IpcCharge::Control || request.actual.len() != 1
                || request.actual[0].layout != expected[0].layout || request.actual[0].role != expected[0].role { return Err(Error::ScopeMismatch); }
            Ok(self.charge())
        }
        fn reserve_source_request(self: Arc<Self>, request: bytes::native_funding::SourceAllocationRequest<'_>) -> Result<Charge, Error> {
            use bytes::native_funding::{H2RawResponseMetadataPart as P, SourceOperation as O};
            let part = match request.operation() { O::H2RawResponseMetadata(part) => part, _ => return Err(Error::ScopeMismatch) };
            if part != P::Wire { self.field_constructors.fetch_add(1, Ordering::SeqCst); }
            Ok(self.charge())
        }
    }
    fn metadata_scope() -> (Arc<MetadataOriginal>, ScopeRef) {
        let original = Arc::new(MetadataOriginal::default());
        // SAFETY: this same finite source fixture retains its existing owner and explicit request checks; caller/production reservation admission remains separate.
        let scope = unsafe { ScopeRef::from_prepaid_scope(original.clone()) }; (original, scope)
    }
    fn metadata_client(scope: &ScopeRef) -> (Arc<Mutex<Inner>>, NativeConnectionOrigin) {
        let source = source(false);
        {
            let mut inner = source.lock().unwrap();
            let mut stream = store::StreamOwner::new_native(scope, 3.into(), 65535, 65535).unwrap();
            // Model the source-issued phase only; this fixture does not mint a
            // production reservation, RawRequired resolver or Source profile.
            stream.native_fixed_response_metadata = Some(crate::native_raw_response_metadata::MetadataState::issued(3, scope));
            inner.store.insert_owned(3.into(), stream).unwrap();
            inner.actions.native_stream_started = true;
        }
        let origin = NativeConnectionOrigin::from_existing(source.clone()); (source, origin)
    }
    fn metadata_payload() -> Vec<u8> {
        let mut bytes=Vec::new();
        for (name,value) in std::iter::once((":status","200")).chain(NativeConnectionOrigin::raw_response_metadata_fields()) {
            bytes.extend([0x10,name.len() as u8]); bytes.extend(name.as_bytes());
            bytes.push(value.len() as u8); bytes.extend(value.as_bytes());
        } bytes
    }
    fn metadata_header(payload: usize) -> [u8;9] {
        [((payload>>16)&255) as u8,((payload>>8)&255) as u8,(payload&255) as u8,1,4,0,0,0,3]
    }
    fn metadata_wire(origin: &NativeConnectionOrigin) -> (crate::native_raw_response_metadata::MetadataFrame, bytes::BytesMut) {
        let payload=metadata_payload();let header=metadata_header(payload.len());
        let role=match origin.before_client_frame(&header).unwrap() {
            crate::native_raw_response_metadata::ClientFramePlan::Metadata(role)=>role,
            _=>panic!("source fixture must select its actual issued metadata role"),
        };
        let mut wire=role.allocate_wire().unwrap();
        wire.extend_from_slice(&header);wire.extend_from_slice(&payload);(role,wire)
    }
    #[test]
    fn metadata_issued_role_rejects_foreign_origin_equal_stream_scope_and_replay() {
        let (original,scope)=metadata_scope();let (source,origin)=metadata_client(&scope);
        let (foreign,foreign_origin)=metadata_client(&scope); // same scope and stream, different issuer
        let (role,wire)=metadata_wire(&origin);
        let mut decoder=crate::hpack::Decoder::new(4096);
        let headers=role.decode(wire,16384,&mut decoder).unwrap();
        assert!(!headers.native_metadata().unwrap().same_issuer(&foreign_origin));
        let before=original.field_constructors.load(Ordering::SeqCst);
        let send=SendBuffer::<Bytes>::new();
        {
            let mut stream=DynStreams { inner:&foreign, send_buffer:&send, peer:peer::Dyn::Client };
            assert!(stream.recv_headers(headers).is_err());
            assert_eq!(original.field_constructors.load(Ordering::SeqCst),before,"foreign issuer cannot construct a receive Cell");
            assert!(origin.before_client_frame(&metadata_header(metadata_payload().len())).is_err(),"one received header block cannot be replayed");
        }
        drop(send);drop(foreign_origin);drop(foreign);drop(origin);drop(source);drop(scope);
        assert_eq!(original.live.load(Ordering::SeqCst),0,"all named fixture charges retired; no application account-zero claim");
    }
    #[test]
    fn metadata_missing_tag_plain_headers_and_foreign_wire_refuse_before_field_constructors() {
        let (original,a)=metadata_scope();let (source,origin)=metadata_client(&a);
        let (role,wire)=metadata_wire(&origin); // retain a real live, paid metadata wire
        let mut plain=http::HeaderMap::new();
        for (name,value) in NativeConnectionOrigin::raw_response_metadata_fields() { plain.insert(name,http::HeaderValue::from_static(value)); }
        let naked=frame::Headers::new(3.into(),frame::Pseudo::response(http::StatusCode::OK),plain);
        let send=SendBuffer::<Bytes>::new();
        {
            let mut stream=DynStreams { inner:&source, send_buffer:&send, peer:peer::Dyn::Client };
            assert!(stream.recv_headers(naked).is_err(),"live wire and exact field values cannot replace the missing sealed tag");
        }
        assert_eq!(original.field_constructors.load(Ordering::SeqCst),0);
        let (other,b)=metadata_scope();let (foreign,foreign_origin)=metadata_client(&b);
        let (foreign_role,unused)=metadata_wire(&foreign_origin);drop(unused);
        let mut decoder=crate::hpack::Decoder::new(4096);
        assert!(foreign_role.decode(wire,16384,&mut decoder).is_err(),"foreign canonical scope cannot borrow wire ownership");
        assert_eq!(other.field_constructors.load(Ordering::SeqCst),0);
        drop(role);drop(send);drop(origin);drop(source);drop(a);drop(foreign_origin);drop(foreign);drop(b);
        assert_eq!(original.live.load(Ordering::SeqCst),0);assert_eq!(other.live.load(Ordering::SeqCst),0);
    }
    #[test]
    fn metadata_preflighted_header_retains_field_invoice_through_late_alias_and_consumes_phase_once() {
        let (original,scope)=metadata_scope();let (source,origin)=metadata_client(&scope);
        let (role,wire)=metadata_wire(&origin);let mut decoder=crate::hpack::Decoder::new(4096);
        let headers=role.decode(wire,16384,&mut decoder).unwrap();
        let alias=headers.fields().get(NativeConnectionOrigin::raw_response_metadata_mode_name()).unwrap().clone();
        {
            let mut inner=source.lock().unwrap();let mut stream=inner.store.find_mut(&3.into()).unwrap();
            let state=stream.native_fixed_response_metadata.as_mut().unwrap();
            state.claim(headers.native_metadata().unwrap()).unwrap();
            assert!(state.claim(headers.native_metadata().unwrap()).is_err());
        }
        drop(headers);drop(origin);drop(source);drop(scope);
        assert_eq!(original.live.load(Ordering::SeqCst),1,"actual HeaderValue Bytes alias independently keeps its named charge");
        drop(alias);assert_eq!(original.live.load(Ordering::SeqCst),0);
    }

    #[test]
    fn metadata_correct_role_rejects_swapped_plain_foreign_and_static_fields_without_attachment() {
        for variant in 0..3 {
            let (original,scope)=metadata_scope();let (source,origin)=metadata_client(&scope);
            let (role,wire)=metadata_wire(&origin);let mut decoder=crate::hpack::Decoder::new(4096);
            let mut headers=role.decode(wire,16384,&mut decoder).unwrap();
            let late=headers.fields().get(http::header::CONTENT_TYPE).unwrap().clone();
            let (other,foreign_scope)=metadata_scope();let (foreign,foreign_origin)=metadata_client(&foreign_scope);
            match variant {
                0 => {
                    let mut plain=http::HeaderMap::new();
                    for (name,value) in NativeConnectionOrigin::raw_response_metadata_fields() { plain.insert(name,http::HeaderValue::from_static(value)); }
                    *headers.metadata_fields_mut_for_test()=plain;
                },
                1 => {
                    let (role,wire)=metadata_wire(&foreign_origin);
                    let foreign_headers=role.decode(wire,16384,&mut decoder).unwrap();
                    let (_,fields)=foreign_headers.into_parts();
                    *headers.metadata_fields_mut_for_test()=fields;
                },
                _ => {
                    // Explicit adversarial raw-view mutation, with the genuine
                    // old native value still retained by the independent alias.
                    *headers.metadata_fields_mut_for_test().get_mut(http::header::CONTENT_TYPE).unwrap()=http::HeaderValue::from_static("application/grpc");
                },
            }
            assert!(headers.native_metadata().is_some(),"retain the genuine preflighted role while attacking only fields");
            let before=(original.live.load(Ordering::SeqCst),original.field_constructors.load(Ordering::SeqCst),other.live.load(Ordering::SeqCst),other.field_constructors.load(Ordering::SeqCst));
            assert!(!headers.fields().has_only_native_scope(&scope));
            assert_eq!(before,(original.live.load(Ordering::SeqCst),original.field_constructors.load(Ordering::SeqCst),other.live.load(Ordering::SeqCst),other.field_constructors.load(Ordering::SeqCst)),"pure predicate must not attach, invoice or refinance a payable scope");
            let send=SendBuffer::<Bytes>::new();
            {
                let mut stream=DynStreams { inner:&source,send_buffer:&send,peer:peer::Dyn::Client };
                assert!(stream.recv_headers(headers).is_err(),"equal field values cannot hide swapped/native-foreign/static byte ownership");
                assert_eq!(original.field_constructors.load(Ordering::SeqCst),before.1,"no metadata RecvEvent constructor");
            }
            drop(send);drop(origin);drop(source);drop(scope);drop(foreign_origin);drop(foreign);drop(foreign_scope);drop(late);
            assert_eq!(original.live.load(Ordering::SeqCst),0);assert_eq!(other.live.load(Ordering::SeqCst),0);
        }
    }

    #[test]
    fn metadata_same_role_and_scope_rejects_changed_declared_length_stream_type_and_flags() {
        for variant in 0..4 {
            let (original,scope)=metadata_scope();let (source,origin)=metadata_client(&scope);
            let (role,mut wire)=metadata_wire(&origin);
            match variant { 0=>wire[2]-=1, 1=>wire[8]=5, 2=>wire[3]=0, _=>wire[4]=5 }
            let mut decoder=crate::hpack::Decoder::new(4096);
            assert!(role.decode(wire,16384,&mut decoder).is_err());
            assert_eq!(original.field_constructors.load(Ordering::SeqCst),0,"unchanged role/scope cannot admit a different physical header");
            drop(origin);drop(source);drop(scope);assert_eq!(original.live.load(Ordering::SeqCst),0);
        }
    }
}
