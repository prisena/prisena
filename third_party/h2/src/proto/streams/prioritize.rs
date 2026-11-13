use super::store::Resolve;
use super::*;

use crate::frame::Reason;

use crate::codec::UserError;
use crate::codec::UserError::*;

use bytes::buf::Take;
use std::{
    cmp::{self, Ordering},
    fmt, io, mem,
    task::{Context, Poll, Waker},
};

/// # Warning
///
/// Queued streams are ordered by stream ID, as we need to ensure that
/// lower-numbered streams are sent headers before higher-numbered ones.
/// This is because "idle" stream IDs – those which have been initiated but
/// have yet to receive frames – will be implicitly closed on receipt of a
/// frame on a higher stream ID. If these queues was not ordered by stream
/// IDs, some mechanism would be necessary to ensure that the lowest-numbered]
/// idle stream is opened first.
#[derive(Debug)]
pub(super) struct Prioritize {
    /// Queue of streams waiting for socket capacity to send a frame.
    pending_send: store::Queue<stream::NextSend>,

    /// Queue of streams waiting for window capacity to produce data.
    pending_capacity: store::Queue<stream::NextSendCapacity>,

    /// Streams waiting for capacity due to max concurrency
    ///
    /// The `SendRequest` handle is `Clone`. This enables initiating requests
    /// from many tasks. However, offering this capability while supporting
    /// backpressure at some level is tricky. If there are many `SendRequest`
    /// handles and a single stream becomes available, which handle gets
    /// assigned that stream? Maybe that handle is no longer ready to send a
    /// request.
    ///
    /// The strategy used is to allow each `SendRequest` handle one buffered
    /// request. A `SendRequest` handle is ready to send a request if it has no
    /// associated buffered requests. This is the same strategy as `mpsc` in the
    /// futures library.
    pending_open: store::Queue<stream::NextOpen>,

    /// Connection level flow control governing sent data
    flow: FlowControl,

    /// Stream ID of the last stream opened.
    last_opened_id: StreamId,

    /// What `DATA` frame is currently being sent in the codec.
    in_flight_data_frame: InFlightData,

    /// The maximum amount of bytes a stream should buffer.
    max_buffer_size: usize,
    native_failed: bool,
}

#[derive(Debug, Eq, PartialEq)]
enum InFlightData {
    /// There is no `DATA` frame in flight.
    Nothing,
    /// There is a `DATA` frame in flight belonging to the given stream.
    DataFrame(store::Key),
    /// There was a `DATA` frame, but the stream's queue was since cleared.
    Drop,
}

pub(crate) struct Prioritized<B> {
    // The buffer
    inner: Take<B>,

    end_of_stream: bool,

    // The stream that this is associated with
    stream: store::Key,
    // The SAME actual StreamOwner Scope is captured while the Store is
    // locked, then carried with this affine mapped DATA. No origin/Inner
    // lookup or new account is allowed inside the downstream writer.
    source_scope: Option<bytes::native_funding::ScopeRef>,
}

// ===== impl Prioritize =====

impl Prioritize {
    pub fn new(config: &Config) -> Prioritize {
        let mut flow = FlowControl::new();

        flow.inc_window(config.remote_init_window_sz)
            .expect("invalid initial window size");

        // TODO: proper error handling
        let _res = flow.assign_capacity(config.remote_init_window_sz);
        debug_assert!(_res.is_ok());

        tracing::trace!("Prioritize::new; flow={:?}", flow);

        Prioritize {
            pending_send: store::Queue::new(),
            pending_capacity: store::Queue::new(),
            pending_open: store::Queue::new(),
            flow,
            last_opened_id: StreamId::ZERO,
            in_flight_data_frame: InFlightData::Nothing,
            max_buffer_size: config.local_max_buffer_size,
            native_failed: false,
        }
    }

    pub(crate) fn max_buffer_size(&self) -> usize {
        self.max_buffer_size
    }

    /// Queue a frame to be sent to the remote
    pub fn queue_frame<B>(
        &mut self,
        frame: Frame<B>,
        buffer: &mut Buffer<Frame<B>>,
        stream: &mut store::Ptr,
        task: &mut Option<Waker>,
    ) -> Result<(), UserError> {
        let span = tracing::trace_span!("Prioritize::queue_frame", ?stream.id);
        let _e = span.enter();
        // The independently installed process role pays only this matching
        // response HEADERS Cell. It never becomes the Stream/DATA original.
        let scope = if let (Frame::Headers(headers), Some(expected)) =
            (&frame, stream.native_raw_response_header_scope.as_ref())
        {
            if !headers.physical_scope().as_ref().map_or(false, |actual| expected.is_same_scope(actual)) {
                self.native_failed = true;
                if let Some(task) = task.take() { task.wake(); }
                return Err(Rejected);
            }
            Some(expected.clone())
        } else {
            stream.native_scope()
        };
        // Queue the frame in the buffer only AFTER its actual original pays.
        if stream
            .pending_send
            .push_back_send(buffer, frame, scope.as_ref())
            .is_err()
        {
            self.native_failed = true;
            if let Some(task) = task.take() {
                task.wake();
            }
            return Err(Rejected);
        }
        self.schedule_send(stream, task);
        Ok(())
    }

    pub fn schedule_send(&mut self, stream: &mut store::Ptr, task: &mut Option<Waker>) {
        // If the stream is waiting to be opened, nothing more to do.
        if stream.is_send_ready() {
            tracing::trace!(?stream.id, "schedule_send");
            // Queue the stream
            self.pending_send.push(stream);

            // Notify the connection.
            if let Some(task) = task.take() {
                task.wake();
            }
        }
    }

    pub fn queue_open(&mut self, stream: &mut store::Ptr) -> bool {
        self.pending_open.push(stream)
    }

    pub fn rollback_open_tail(&mut self, stream: &mut store::Ptr) {
        self.pending_open.rollback_tail(stream);
    }

    /// Send a data frame
    pub fn send_data<B>(
        &mut self,
        frame: frame::Data<B>,
        buffer: &mut Buffer<Frame<B>>,
        stream: &mut store::Ptr,
        counts: &mut Counts,
        task: &mut Option<Waker>,
    ) -> Result<(), UserError>
    where
        B: Buf,
    {
        let sz = frame.payload().remaining();

        if sz > MAX_WINDOW_SIZE as usize {
            return Err(UserError::PayloadTooBig);
        }

        let sz = sz as WindowSize;

        if !stream.state.is_send_streaming() {
            if stream.state.is_closed() {
                return Err(InactiveStreamId);
            } else {
                return Err(UnexpectedFrameType);
            }
        }

        // Update the buffered data counter
        stream.buffered_send_data += sz as usize;

        let span =
            tracing::trace_span!("send_data", sz, requested = stream.requested_send_capacity);
        let _e = span.enter();
        tracing::trace!(buffered = stream.buffered_send_data);

        // Implicitly request more send capacity if not enough has been
        // requested yet.
        if (stream.requested_send_capacity as usize) < stream.buffered_send_data {
            // Update the target requested capacity
            stream.requested_send_capacity =
                cmp::min(stream.buffered_send_data, WindowSize::MAX as usize) as WindowSize;

            // `try_assign_capacity` will queue the stream to `pending_capacity` if the capcaity
            // cannot be assigned at the time it is called.
            self.try_assign_capacity(stream);
        }

        if frame.is_end_stream() {
            stream.state.send_close();
            self.reserve_capacity(0, stream, counts);
        }

        tracing::trace!(
            available = %stream.send_flow.available(),
            buffered = stream.buffered_send_data,
        );

        // The `stream.buffered_send_data == 0` check is here so that, if a zero
        // length data frame is queued to the front (there is no previously
        // queued data), it gets sent out immediately even if there is no
        // available send window.
        //
        // Sending out zero length data frames can be done to signal
        // end-of-stream.
        //
        if stream.send_flow.available() > 0 || stream.buffered_send_data == 0 {
            // The stream currently has capacity to send the data frame, so
            // queue it up and notify the connection task.
            let scope = data_scope(frame.payload(), stream)?;
            if stream
                .pending_send
                .push_back_send(buffer, frame.into(), scope.as_ref())
                .is_err()
            {
                self.native_failed = true;
                return Err(Rejected);
            }
            self.schedule_send(stream, task);
        } else {
            // The stream has no capacity to send the frame now, save it but
            // don't notify the connection task. Once additional capacity
            // becomes available, the frame will be flushed.
            let scope = data_scope(frame.payload(), stream)?;
            if stream
                .pending_send
                .push_back_send(buffer, frame.into(), scope.as_ref())
                .is_err()
            {
                self.native_failed = true;
                return Err(Rejected);
            }
        }

        Ok(())
    }

    /// Request capacity to send data
    pub fn reserve_capacity(
        &mut self,
        capacity: WindowSize,
        stream: &mut store::Ptr,
        counts: &mut Counts,
    ) {
        let span = tracing::trace_span!(
            "reserve_capacity",
            ?stream.id,
            requested = capacity,
            effective = (capacity as usize) + stream.buffered_send_data,
            curr = stream.requested_send_capacity
        );
        let _e = span.enter();

        // Actual capacity is `capacity` + the current amount of buffered data.
        // If it were less, then we could never send out the buffered data.
        let capacity = (capacity as usize) + stream.buffered_send_data;

        match capacity.cmp(&(stream.requested_send_capacity as usize)) {
            Ordering::Equal => {
                // Nothing to do
            }
            Ordering::Less => {
                // Update the target requested capacity
                stream.requested_send_capacity = capacity as WindowSize;

                // Currently available capacity assigned to the stream
                let available = stream.send_flow.available().as_size();

                // If the stream has more assigned capacity than requested, reclaim
                // some for the connection
                if available as usize > capacity {
                    let diff = available - capacity as WindowSize;

                    // TODO: proper error handling
                    let _res = stream.send_flow.claim_capacity(diff);
                    debug_assert!(_res.is_ok());

                    self.assign_connection_capacity(diff, stream, counts);
                }
            }
            Ordering::Greater => {
                // If trying to *add* capacity, but the stream send side is closed,
                // there's nothing to be done.
                if stream.state.is_send_closed() {
                    return;
                }

                // Update the target requested capacity
                stream.requested_send_capacity =
                    cmp::min(capacity, WindowSize::MAX as usize) as WindowSize;

                // Try to assign additional capacity to the stream. If none is
                // currently available, the stream will be queued to receive some
                // when more becomes available.
                self.try_assign_capacity(stream);
            }
        }
    }

    pub fn recv_stream_window_update(
        &mut self,
        inc: WindowSize,
        stream: &mut store::Ptr,
    ) -> Result<(), Reason> {
        let span = tracing::trace_span!(
            "recv_stream_window_update",
            ?stream.id,
            ?stream.state,
            inc,
            flow = ?stream.send_flow
        );
        let _e = span.enter();

        if stream.state.is_send_closed() && stream.buffered_send_data == 0 {
            // We can't send any data, so don't bother doing anything else.
            return Ok(());
        }

        // Update the stream level flow control.
        stream.send_flow.inc_window(inc)?;

        // If the stream is waiting on additional capacity, then this will
        // assign it (if available on the connection) and notify the producer
        self.try_assign_capacity(stream);

        Ok(())
    }

    pub fn recv_connection_window_update(
        &mut self,
        inc: WindowSize,
        store: &mut Store,
        counts: &mut Counts,
    ) -> Result<(), Reason> {
        // Update the connection's window
        self.flow.inc_window(inc)?;

        self.assign_connection_capacity(inc, store, counts);
        Ok(())
    }

    /// Reclaim all capacity assigned to the stream and re-assign it to the
    /// connection
    pub fn reclaim_all_capacity(&mut self, stream: &mut store::Ptr, counts: &mut Counts) {
        let available = stream.send_flow.available().as_size();
        if available > 0 {
            // TODO: proper error handling
            let _res = stream.send_flow.claim_capacity(available);
            debug_assert!(_res.is_ok());
            // Re-assign all capacity to the connection
            self.assign_connection_capacity(available, stream, counts);
        }
    }

    /// Reclaim just reserved capacity, not buffered capacity, and re-assign
    /// it to the connection
    pub fn reclaim_reserved_capacity(&mut self, stream: &mut store::Ptr, counts: &mut Counts) {
        // only reclaim reserved capacity that isn't already buffered
        if stream.send_flow.available().as_size() as usize > stream.buffered_send_data {
            let reserved =
                stream.send_flow.available().as_size() - stream.buffered_send_data as WindowSize;

            // Panic safety: due to how `reserved` is computed it can't be greater
            // than what's available.
            stream
                .send_flow
                .claim_capacity(reserved)
                .expect("window size should be greater than reserved");

            self.assign_connection_capacity(reserved, stream, counts);
        }
    }

    pub fn clear_pending_capacity(&mut self, store: &mut Store, counts: &mut Counts) {
        let span = tracing::trace_span!("clear_pending_capacity");
        let _e = span.enter();
        while let Some(stream) = self.pending_capacity.pop(store) {
            counts.transition(stream, |_, stream| {
                tracing::trace!(?stream.id, "clear_pending_capacity");
            })
        }
    }

    pub fn assign_connection_capacity<R>(
        &mut self,
        inc: WindowSize,
        store: &mut R,
        counts: &mut Counts,
    ) where
        R: Resolve,
    {
        let span = tracing::trace_span!("assign_connection_capacity", inc);
        let _e = span.enter();

        // TODO: proper error handling
        let _res = self.flow.assign_capacity(inc);
        debug_assert!(_res.is_ok());

        // Assign newly acquired capacity to streams pending capacity.
        while self.flow.available() > 0 {
            let stream = match self.pending_capacity.pop(store) {
                Some(stream) => stream,
                None => return,
            };

            // Streams pending capacity may have been reset before capacity
            // became available. In that case, the stream won't want any
            // capacity, and so we shouldn't "transition" on it, but just evict
            // it and continue the loop.
            if !(stream.state.is_send_streaming() || stream.buffered_send_data > 0) {
                continue;
            }

            counts.transition(stream, |_, stream| {
                // Try to assign capacity to the stream. This will also re-queue the
                // stream if there isn't enough connection level capacity to fulfill
                // the capacity request.
                self.try_assign_capacity(stream);
            })
        }
    }

    /// Request capacity to send data
    fn try_assign_capacity(&mut self, stream: &mut store::Ptr) {
        // Streams over the max concurrent count should not have capacity assign to avoid starving the connection
        // capacity for open streams
        if stream.is_pending_open {
            return;
        }

        let total_requested = stream.requested_send_capacity;

        // Total requested should never go below actual assigned
        // (Note: the window size can go lower than assigned)
        debug_assert!(stream.send_flow.available() <= total_requested as usize);

        // The amount of additional capacity that the stream requests.
        // Don't assign more than the window has available!
        let additional = cmp::min(
            total_requested - stream.send_flow.available().as_size(),
            // Can't assign more than what is available
            stream.send_flow.window_size() - stream.send_flow.available().as_size(),
        );
        let span = tracing::trace_span!("try_assign_capacity", ?stream.id);
        let _e = span.enter();
        tracing::trace!(
            requested = total_requested,
            additional,
            buffered = stream.buffered_send_data,
            window = stream.send_flow.window_size(),
            conn = %self.flow.available()
        );

        if additional == 0 {
            // Nothing more to do
            return;
        }

        // The stream may have been reset or closed since capacity was requested.
        if !stream.state.is_send_streaming() && stream.buffered_send_data == 0 {
            return;
        }

        // The amount of currently available capacity on the connection
        let conn_available = self.flow.available().as_size();

        // First check if capacity is immediately available
        if conn_available > 0 {
            // The amount of capacity to assign to the stream
            // TODO: Should prioritization factor into this?
            let assign = cmp::min(conn_available, additional);

            tracing::trace!(capacity = assign, "assigning");

            // Assign the capacity to the stream
            stream.assign_capacity(assign, self.max_buffer_size);

            // Claim the capacity from the connection
            // TODO: proper error handling
            let _res = self.flow.claim_capacity(assign);
            debug_assert!(_res.is_ok());
        }

        tracing::trace!(
            available = %stream.send_flow.available(),
            requested = stream.requested_send_capacity,
            buffered = stream.buffered_send_data,
            has_unavailable = %stream.send_flow.has_unavailable()
        );

        if stream.send_flow.available() < stream.requested_send_capacity as usize
            && stream.send_flow.has_unavailable()
        {
            // The stream requires additional capacity and the stream's
            // window has available capacity, but the connection window
            // does not.
            //
            // In this case, the stream needs to be queued up for when the
            // connection has more capacity.
            self.pending_capacity.push(stream);
        }

        // If data is buffered and the stream is send ready, then
        // schedule the stream for execution
        if stream.buffered_send_data > 0 && stream.is_send_ready() {
            // TODO: This assertion isn't *exactly* correct. There can still be
            // buffered send data while the stream's pending send queue is
            // empty. This can happen when a large data frame is in the process
            // of being **partially** sent. Once the window has been sent, the
            // data frame will be returned to the prioritization layer to be
            // re-scheduled.
            //
            // That said, it would be nice to figure out how to make this
            // assertion correctly.
            //
            // debug_assert!(!stream.pending_send.is_empty());

            self.pending_send.push(stream);
        }
    }

    pub fn poll_complete<T, B>(
        &mut self,
        cx: &mut Context,
        buffer: &mut Buffer<Frame<B>>,
        store: &mut Store,
        counts: &mut Counts,
        dst: &mut Codec<T, Prioritized<B>>,
    ) -> Poll<io::Result<()>>
    where
        T: AsyncWrite + Unpin,
        B: Buf,
    {
        if self.native_failed {
            return Poll::Ready(Err(io::Error::from(io::ErrorKind::InvalidData)));
        }
        // Ensure codec is ready
        ready!(dst.poll_ready(cx))?;

        // Reclaim any frame that has previously been written
        self.reclaim_frame(buffer, store, dst);

        // The max frame length
        let max_frame_len = dst.max_send_frame_size();

        tracing::trace!("poll_complete");

        loop {
            if self.native_failed {
                return Poll::Ready(Err(io::Error::from(io::ErrorKind::InvalidData)));
            }
            if let Some(mut stream) = self.pop_pending_open(store, counts) {
                self.pending_send.push_front(&mut stream);
                self.try_assign_capacity(&mut stream);
            }

            match self.pop_frame(buffer, store, max_frame_len, counts) {
                Some(frame) => {
                    tracing::trace!(?frame, "writing");

                    debug_assert_eq!(self.in_flight_data_frame, InFlightData::Nothing);
                    if let Frame::Data(ref frame) = frame {
                        self.in_flight_data_frame = InFlightData::DataFrame(frame.payload().stream);
                    }
                    // Source refusal is a real closed connection error, not
                    // an allocation panic or a dropped success diagnostic.
                    let source_native = match &frame {
                        Frame::Headers(headers) => headers.physical_scope().is_some(),
                        Frame::Data(data) => data.payload().source_scope.is_some(),
                        _ => false,
                    };
                    let data_scope = match &frame {
                        Frame::Data(data) => data.payload().source_scope.clone(),
                        _ => None,
                    };
                    finish_source_buffer(
                        dst.buffer_scoped(frame, data_scope.as_ref()),
                        source_native,
                    )?;

                    // Ensure the codec is ready to try the loop again.
                    ready!(dst.poll_ready(cx))?;

                    // Because, always try to reclaim...
                    self.reclaim_frame(buffer, store, dst);
                }
                None => {
                    if self.native_failed {
                        return Poll::Ready(Err(io::Error::from(io::ErrorKind::InvalidData)));
                    }
                    // Try to flush the codec.
                    ready!(dst.flush(cx))?;

                    // This might release a data frame...
                    if !self.reclaim_frame(buffer, store, dst) {
                        return Poll::Ready(Ok(()));
                    }

                    // No need to poll ready as poll_complete() does this for
                    // us...
                }
            }
        }
    }

    /// Tries to reclaim a pending data frame from the codec.
    ///
    /// Returns true if a frame was reclaimed.
    ///
    /// When a data frame is written to the codec, it may not be written in its
    /// entirety (large chunks are split up into potentially many data frames).
    /// In this case, the stream needs to be reprioritized.
    fn reclaim_frame<T, B>(
        &mut self,
        buffer: &mut Buffer<Frame<B>>,
        store: &mut Store,
        dst: &mut Codec<T, Prioritized<B>>,
    ) -> bool
    where
        B: Buf,
    {
        let span = tracing::trace_span!("try_reclaim_frame");
        let _e = span.enter();

        // First check if there are any data chunks to take back
        if let Some(frame) = dst.take_last_data_frame() {
            self.reclaim_frame_inner(buffer, store, frame)
        } else {
            false
        }
    }

    fn reclaim_frame_inner<B>(
        &mut self,
        buffer: &mut Buffer<Frame<B>>,
        store: &mut Store,
        frame: frame::Data<Prioritized<B>>,
    ) -> bool
    where
        B: Buf,
    {
        tracing::trace!(
            ?frame,
            sz = frame.payload().inner.get_ref().remaining(),
            "reclaimed"
        );

        let mut eos = false;
        let key = frame.payload().stream;

        match mem::replace(&mut self.in_flight_data_frame, InFlightData::Nothing) {
            InFlightData::Nothing => panic!("wasn't expecting a frame to reclaim"),
            InFlightData::Drop => {
                tracing::trace!("not reclaiming frame for cancelled stream");
                return false;
            }
            InFlightData::DataFrame(k) => {
                debug_assert_eq!(k, key);
            }
        }

        let mut frame = frame.map(|prioritized| {
            // TODO: Ensure fully written
            eos = prioritized.end_of_stream;
            prioritized.inner.into_inner()
        });

        if frame.payload().has_remaining() {
            let mut stream = store.resolve(key);

            if eos {
                frame.set_end_stream(true);
            }

            self.push_back_frame(frame.into(), buffer, &mut stream);

            return true;
        }

        false
    }

    /// Push the frame to the front of the stream's deque, scheduling the
    /// stream if needed.
    fn push_back_frame<B>(
        &mut self,
        frame: Frame<B>,
        buffer: &mut Buffer<Frame<B>>,
        stream: &mut store::Ptr,
    ) where
        B: Buf,
    {
        // A partial DATA frame retains its actual message scope across requeue.
        let scope = match &frame {
            Frame::Data(data) => match data_scope(data.payload(), stream) {
                Ok(scope) => scope,
                Err(_) => {
                    self.native_failed = true;
                    return;
                }
            },
            _ => stream.native_scope(),
        };
        if stream
            .pending_send
            .push_front_send(buffer, frame, scope.as_ref())
            .is_err()
        {
            self.native_failed = true;
            return;
        }

        // If needed, schedule the sender
        if stream.send_flow.available() > 0 {
            debug_assert!(!stream.pending_send.is_empty());
            self.pending_send.push(stream);
        }
    }

    pub fn clear_queue<B>(&mut self, buffer: &mut Buffer<Frame<B>>, stream: &mut store::Ptr) {
        let span = tracing::trace_span!("clear_queue", ?stream.id);
        let _e = span.enter();

        // TODO: make this more efficient?
        while let Some(frame) = stream.pending_send.pop_front(buffer) {
            tracing::trace!(?frame, "dropping");
        }

        stream.buffered_send_data = 0;
        stream.requested_send_capacity = 0;
        if let InFlightData::DataFrame(key) = self.in_flight_data_frame {
            if stream.key() == key {
                // This stream could get cleaned up now - don't allow the buffered frame to get reclaimed.
                self.in_flight_data_frame = InFlightData::Drop;
            }
        }
    }

    pub fn clear_pending_send(&mut self, store: &mut Store, counts: &mut Counts) {
        while let Some(mut stream) = self.pending_send.pop(store) {
            let is_pending_reset = stream.is_pending_reset_expiration();
            if let Some(reason) = stream.state.get_scheduled_reset() {
                stream.set_reset(reason, Initiator::Library);
            }
            counts.transition_after(stream, is_pending_reset);
        }
    }

    pub fn clear_pending_open(&mut self, store: &mut Store, counts: &mut Counts) {
        while let Some(stream) = self.pending_open.pop(store) {
            let is_pending_reset = stream.is_pending_reset_expiration();
            counts.transition_after(stream, is_pending_reset);
        }
    }

    fn pop_frame<B>(
        &mut self,
        buffer: &mut Buffer<Frame<B>>,
        store: &mut Store,
        max_len: usize,
        counts: &mut Counts,
    ) -> Option<Frame<Prioritized<B>>>
    where
        B: Buf,
    {
        let span = tracing::trace_span!("pop_frame");
        let _e = span.enter();

        loop {
            let mut stream = self.pending_send.pop(store)?;
            let span = tracing::trace_span!("popped", ?stream.id, ?stream.state);
            let _e = span.enter();

            // It's possible that this stream, besides having data to send,
            // is also queued to send a reset, and thus is already in the queue
            // to wait for "some time" after a reset.
            //
            // To be safe, we just always ask the stream.
            let is_pending_reset = stream.is_pending_reset_expiration();

            tracing::trace!(is_pending_reset);

            // A window-blocked frame stays in the SAME actual current Cell.
            // Merely polling/window changes must neither refund/rebox nor
            // perform a second original payment. Cancelled DATA is dropped.
            if let Some(Frame::Data(frame)) = stream.pending_send.front(buffer) {
                if stream
                    .state
                    .get_scheduled_reset()
                    .map_or(false, |reason| reason != Reason::NO_ERROR)
                {
                    self.clear_queue(buffer, &mut stream);
                    self.reclaim_all_capacity(&mut stream, counts);
                    self.pending_send.push(&mut stream);
                    continue;
                }
                let sz = frame.payload().remaining();
                let capacity = stream.send_flow.available();
                if sz > 0 && capacity == 0 {
                    continue;
                }
                let len =
                    cmp::min(cmp::min(sz, max_len), capacity.as_size() as usize) as WindowSize;
                if len > 0 && len > stream.send_flow.window_size() {
                    continue;
                }
            }
            let frame = match stream.pending_send.pop_front(buffer) {
                Some(Frame::Data(mut frame)) => {
                    if let Some(reason) = stream.state.get_scheduled_reset() {
                        // If a reset is scheduled due to cancellation or
                        // an error, discard buffered DATA and let the `None`
                        // arm emit the RST_STREAM on the next iteration.
                        //
                        // NO_ERROR is excluded. Per RFC 9113 §8.1, a NO_ERROR
                        // stream reset may only be sent after a complete
                        // response, which requires sending all queued DATA.
                        if reason != Reason::NO_ERROR {
                            drop(frame);
                            self.clear_queue(buffer, &mut stream);
                            self.reclaim_all_capacity(&mut stream, counts);
                            self.pending_send.push(&mut stream);
                            continue;
                        }
                    }

                    // Get the amount of capacity remaining for stream's
                    // window.
                    let stream_capacity = stream.send_flow.available();
                    let sz = frame.payload().remaining();

                    tracing::trace!(
                        sz,
                        eos = frame.is_end_stream(),
                        window = %stream_capacity,
                        available = %stream.send_flow.available(),
                        requested = stream.requested_send_capacity,
                        buffered = stream.buffered_send_data,
                        "data frame"
                    );

                    // Zero length data frames always have capacity to
                    // be sent.
                    if sz > 0 && stream_capacity == 0 {
                        tracing::trace!("stream capacity is 0");

                        // Ensure that the stream is waiting for
                        // connection level capacity
                        //
                        // TODO: uncomment
                        // debug_assert!(stream.is_pending_send_capacity);

                        // The stream has no more capacity, this can
                        // happen if the remote reduced the stream
                        // window. In this case, we need to buffer the
                        // frame and wait for a window update...
                        self.native_failed = true;
                        return None;
                    }

                    // Only send up to the max frame length
                    let len = cmp::min(sz, max_len);

                    // Only send up to the stream's window capacity
                    let len = cmp::min(len, stream_capacity.as_size() as usize) as WindowSize;

                    // There *must* be be enough connection level
                    // capacity at this point.
                    debug_assert!(len <= self.flow.window_size());

                    // Check if the stream level window the peer knows is available. In some
                    // scenarios, maybe the window we know is available but the window which
                    // peer knows is not.
                    if len > 0 && len > stream.send_flow.window_size() {
                        self.native_failed = true;
                        return None;
                    }

                    tracing::trace!(len, "sending data frame");

                    // Update the flow control
                    tracing::trace_span!("updating stream flow").in_scope(|| {
                        stream.send_data(len, self.max_buffer_size);

                        // Assign the capacity back to the connection that
                        // was just consumed from the stream in the previous
                        // line.
                        // TODO: proper error handling
                        let _res = self.flow.assign_capacity(len);
                        debug_assert!(_res.is_ok());
                    });

                    let (eos, len) =
                        tracing::trace_span!("updating connection flow").in_scope(|| {
                            // TODO: proper error handling
                            let _res = self.flow.send_data(len);
                            debug_assert!(_res.is_ok());

                            // Wrap the frame's data payload to ensure that the
                            // correct amount of data gets written.

                            let eos = frame.is_end_stream();
                            let len = len as usize;

                            if frame.payload().remaining() > len {
                                frame.set_end_stream(false);
                            }
                            (eos, len)
                        });

                    let source_scope = match data_scope(frame.payload(), &stream) {
                        Ok(scope) => scope,
                        Err(_) => {
                            self.native_failed = true;
                            return None;
                        }
                    };
                    Frame::Data(frame.map(|buf| Prioritized {
                        inner: buf.take(len),
                        end_of_stream: eos,
                        stream: stream.key(),
                        source_scope,
                    }))
                }
                Some(Frame::PushPromise(pp)) => {
                    let mut pushed = stream.store_mut().find_mut(&pp.promised_id()).unwrap();
                    pushed.is_pending_push = false;
                    // Transition stream from pending_push to pending_open
                    // if possible
                    if !pushed.pending_send.is_empty() {
                        if counts.can_inc_num_send_streams() {
                            counts.inc_num_send_streams(&mut pushed);
                            self.pending_send.push(&mut pushed);
                        } else {
                            self.queue_open(&mut pushed);
                        }
                    }
                    Frame::PushPromise(pp)
                }
                Some(frame) => frame.map(|_| {
                    unreachable!(
                        "Frame::map closure will only be called \
                         on DATA frames."
                    )
                }),
                None => {
                    if let Some(reason) = stream.state.get_scheduled_reset() {
                        stream.set_reset(reason, Initiator::Library);

                        let frame = frame::Reset::new(stream.id, reason);
                        Frame::Reset(frame)
                    } else {
                        // If the stream receives a RESET from the peer, it may have
                        // had data buffered to be sent, but all the frames are cleared
                        // in clear_queue(). Instead of doing O(N) traversal through queue
                        // to remove, lets just ignore the stream here.
                        tracing::trace!("removing dangling stream from pending_send");
                        // Since this should only happen as a consequence of `clear_queue`,
                        // we must be in a closed state of some kind.
                        debug_assert!(stream.state.is_closed());
                        counts.transition_after(stream, is_pending_reset);
                        continue;
                    }
                }
            };

            tracing::trace!("pop_frame; frame={:?}", frame);

            if cfg!(debug_assertions) && stream.state.is_idle() {
                debug_assert!(stream.id > self.last_opened_id);
                self.last_opened_id = stream.id;
            }

            if !stream.pending_send.is_empty() || stream.state.is_scheduled_reset() {
                // TODO: Only requeue the sender IF it is ready to send
                // the next frame. i.e. don't requeue it if the next
                // frame is a data frame and the stream does not have
                // any more capacity.
                self.pending_send.push(&mut stream);
            }

            counts.transition_after(stream, is_pending_reset);

            return Some(frame);
        }
    }

    fn pop_pending_open<'s>(
        &mut self,
        store: &'s mut Store,
        counts: &mut Counts,
    ) -> Option<store::Ptr<'s>> {
        tracing::trace!("schedule_pending_open");
        // check for any pending open streams
        if counts.can_inc_num_send_streams() {
            if let Some(mut stream) = self.pending_open.pop(store) {
                tracing::trace!("schedule_pending_open; stream={:?}", stream.id);

                counts.inc_num_send_streams(&mut stream);
                stream.notify_send();
                return Some(stream);
            }
        }

        None
    }
}

// Only a funding/binding refusal from an actual native current follows the
// static hard-error path. Every ordinary invariant/error retains the original
// upstream expect boundary and its precise Debug diagnostic unchanged.
fn finish_source_buffer(result: Result<(), UserError>, source_native: bool) -> io::Result<()> {
    match result {
        Err(Rejected) if source_native => Err(io::Error::from(io::ErrorKind::PermissionDenied)),
        ordinary => {
            ordinary.expect("invalid frame");
            Ok(())
        }
    }
}

// Actual private Buf scope is message-affine. A persistent ordinary RunJobs
// stream never chooses the first pending original. The canonical unsafe-created
// Scope independently checks each constructor's source operation/layout/IPC.
fn data_scope<B: Buf>(
    data: &B,
    stream: &store::Ptr,
) -> Result<Option<bytes::native_funding::ScopeRef>, UserError> {
    let message = data.native_funding_scope();
    // Mixed raw messages already carry their independently selected source.
    // The native StreamOwner's paid control/HEADERS scope is not a DATA original.
    let bound = match stream.native_raw_read_route.as_ref() {
        Some(route) if route.valid_profile => None,
        Some(_) => return Err(Rejected),
        None => stream.native_scope(),
    };
    if let (Some(message), Some(bound)) = (message, bound.as_ref()) {
        if !message.is_same_scope(bound) {
            return Err(Rejected);
        }
    }
    Ok(message.cloned().or(bound))
}

// ===== impl Prioritized =====

impl<B> Buf for Prioritized<B>
where
    B: Buf,
{
    fn native_funding_scope(&self) -> Option<&bytes::native_funding::ScopeRef> {
        self.source_scope.as_ref()
    }

    fn remaining(&self) -> usize {
        self.inner.remaining()
    }

    fn chunk(&self) -> &[u8] {
        self.inner.chunk()
    }

    fn chunks_vectored<'a>(&'a self, dst: &mut [std::io::IoSlice<'a>]) -> usize {
        self.inner.chunks_vectored(dst)
    }

    fn advance(&mut self, cnt: usize) {
        self.inner.advance(cnt)
    }
}

impl<B: Buf> fmt::Debug for Prioritized<B> {
    fn fmt(&self, fmt: &mut fmt::Formatter) -> fmt::Result {
        fmt.debug_struct("Prioritized")
            .field("remaining", &self.inner.get_ref().remaining())
            .field("end_of_stream", &self.end_of_stream)
            .field("stream", &self.stream)
            .finish()
    }
}

#[cfg(test)]
mod native_send_cell_tests {
    use super::super::{
        recv_buffer::{self, probe},
        store::StreamOwner,
    };
    use super::*;
    use bytes::{
        Bytes,
        native_funding::{
            AllocationOwner, AllocationRequest, AllocationScope, Charge, ConnectionControlScopeRef,
            Error, RequestedLayout, ScopeRef,
        },
    };
    use std::{
        alloc::Layout,
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
    };
    #[derive(Default)]
    struct Original {
        live: AtomicUsize,
        calls: AtomicUsize,
        refuse_frame: AtomicBool,
        refuse_array: AtomicBool,
        structural: bool,
    }
    struct Paid {
        original: Arc<Original>,
        amount: usize,
        group: Option<usize>,
        parts: usize,
    }
    // SAFETY: The finite fixture verifies all bound actual allocations were System-freed before this sole Paid owner returns its exact original debit.
    unsafe impl AllocationOwner for Paid {
        fn destroy(self: Box<Self>) {
            #[inline(never)]
            #[allow(clippy::boxed_local)]
            fn unbox(value: Box<Paid>) -> Paid {
                *value
            }
            let paid = unbox(self);
            if let Some(group) = paid.group {
                probe::released(group, paid.parts);
            }
            paid.original.live.fetch_sub(paid.amount, Ordering::SeqCst);
        }
    }
    // SAFETY: isolated actualsource component, never application money or
    // Source profile. Exact private constructors and explicitIPC0 only.
    unsafe impl AllocationScope for Original {
        // Finite source-only fixture: dispatch by the explicit pinned source
        // operation BEFORE its independently checked layouts/IPC. This grants
        // no application original, source/profile or generic payer authority.
        fn reserve_source_request(
            self: Arc<Self>, source: bytes::native_funding::SourceAllocationRequest<'_>,
        ) -> Result<Charge, Error> {
            if !matches!(source.operation(), bytes::native_funding::SourceOperation::H2SendFrame
                | bytes::native_funding::SourceOperation::H2EncoderData
                | bytes::native_funding::SourceOperation::H2EncoderContinuation
                | bytes::native_funding::SourceOperation::H2RecvEvent) {
                return Err(Error::InvalidRequest);
            }
            self.reserve_checked_request(source.request(), Some(source.operation()))
        }

        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::ScopeMismatch)
        }
        fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
            self.reserve_checked_request(request, None)
        }
    }
    impl Original {
        // Preserve the actual source operation before quantities: Stream and
        // Frame Cells may have coincident layouts without sharing ownership.
        fn reserve_checked_request(
            self: Arc<Self>,
            request: AllocationRequest<'_>,
            operation: Option<bytes::native_funding::SourceOperation>,
        ) -> Result<Charge, Error> {
            let byte_family = operation.is_none() && bytes::native_funding::matches_bytes_layouts(request.actual);
            if byte_family {
                let backing = request
                    .actual
                    .first()
                    .ok_or(Error::InvalidRequest)?
                    .layout
                    .size();
                if request.ipc
                    != bytes::native_funding::IpcCharge::Subshares(&[
                        bytes::native_funding::IpcSubshare {
                            layout_index: 0,
                            bytes: backing,
                        },
                    ])
                {
                    return Err(Error::InvalidRequest);
                }
            } else if request.total_ipc_bytes()? != 0 {
                return Err(Error::InvalidRequest);
            }
            let same = |expected: &[RequestedLayout]| {
                request.actual.len() == expected.len()
                    && request
                        .actual
                        .iter()
                        .zip(expected)
                        .all(|(a, b)| a.role == b.role && a.layout == b.layout)
            };
            let frame = operation == Some(bytes::native_funding::SourceOperation::H2SendFrame)
                && (same(&recv_buffer::current_cell_layouts::<Frame<Bytes>>())
                    || same(&recv_buffer::current_cell_layouts::<Frame<Message>>()));
            let encoders = crate::proto::native_encoder_current_requested_layouts::<Message>();
            let encoder = match operation {
                Some(bytes::native_funding::SourceOperation::H2EncoderData) => same(&encoders[..1]),
                Some(bytes::native_funding::SourceOperation::H2EncoderContinuation) => same(&encoders[1..2]),
                _ => false,
            };
            let recv = operation == Some(bytes::native_funding::SourceOperation::H2RecvEvent)
                && same(&crate::proto::native_recv_event_cell_requested_layouts());
            let stream = operation.is_none() && same(&store::native_stream_state_requested_layouts());
            let empty_headers = http::HeaderMap::<http::HeaderValue>::native_capacity_requested_layouts(0, 0)
                .map_or(false, |layouts| same(&layouts));
            if self.structural {
                if ![4, 8]
                    .into_iter()
                    .any(|n| same(&recv_buffer::requested_layouts(n).unwrap()))
                {
                    return Err(Error::Refused);
                }
                if self.refuse_array.load(Ordering::SeqCst) {
                    return Err(Error::Refused);
                }
            } else if !frame && !stream && !encoder && !recv && !byte_family && !empty_headers {
                return Err(Error::InvalidRequest);
            }
            if frame && self.refuse_frame.load(Ordering::SeqCst) {
                return Err(Error::Refused);
            }
            let amount = request
                .actual
                .iter()
                .map(|part| part.layout.size())
                .sum::<usize>()
                + Layout::new::<Paid>().size();
            self.live.fetch_add(amount, Ordering::SeqCst);
            self.calls.fetch_add(1, Ordering::SeqCst);
            let group = if stream || byte_family || empty_headers {
                None
            } else {
                Some(probe::register())
            };
            let parts = request.actual.len();
            Ok(
                // SAFETY: The fixture has debited every checked layout and this actual fee owner before creating the charge; its consuming destructor checks bound physical retirement.
                unsafe {
                Charge::from_prepaid_owner(Box::new(Paid {
                    original: self,
                    amount,
                    group,
                    parts,
                }))
            })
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
    fn scope(original: &Arc<Original>) -> ScopeRef {
        // SAFETY: This fixture implements exact source-operation/layout/IPC admission and retains that same original through its prepaid scope Arc.
        unsafe { ScopeRef::from_prepaid_scope(original.clone()) }
    }
    fn base(original: &Arc<Original>) -> ConnectionControlScopeRef {
        // SAFETY: Only independently checked actual structural layouts use this fixture connection base; it creates no application source or replacement payer.
        unsafe { ConnectionControlScopeRef::from_prepaid_scope(scope(original)) }
    }
    fn key(store: &mut Store, current: Option<&ScopeRef>, id: u32, window: u32) -> store::Key {
        let owner = match current {
            Some(scope) => StreamOwner::new_native(scope, id.into(), window, 65535).unwrap(),
            None => StreamOwner::ordinary(Stream::new(id.into(), window, 65535)),
        };
        let mut stream = store.insert_owned(id.into(), owner).unwrap();
        stream.state.send_open(false).unwrap();
        stream.key()
    }
    struct Message {
        data: Bytes,
        original: Option<ScopeRef>,
    }
    impl Buf for Message {
        fn native_funding_scope(&self) -> Option<&ScopeRef> {
            self.original.as_ref()
        }
        fn remaining(&self) -> usize {
            self.data.remaining()
        }
        fn chunk(&self) -> &[u8] {
            self.data.chunk()
        }
        fn advance(&mut self, count: usize) {
            self.data.advance(count);
        }
    }
    struct PendingOnceWriter {
        inner: tokio::io::DuplexStream,
        pending: bool,
    }
    impl tokio::io::AsyncRead for PendingOnceWriter {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut tokio::io::ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            tokio::io::AsyncRead::poll_read(std::pin::Pin::new(&mut self.inner), cx, buf)
        }
    }
    impl tokio::io::AsyncWrite for PendingOnceWriter {
        fn poll_write(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut Context<'_>,
            data: &[u8],
        ) -> Poll<io::Result<usize>> {
            if self.pending {
                self.pending = false;
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            tokio::io::AsyncWrite::poll_write(std::pin::Pin::new(&mut self.inner), cx, data)
        }
        fn poll_flush(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<io::Result<()>> {
            tokio::io::AsyncWrite::poll_flush(std::pin::Pin::new(&mut self.inner), cx)
        }
        fn poll_shutdown(
            mut self: std::pin::Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<io::Result<()>> {
            tokio::io::AsyncWrite::poll_shutdown(std::pin::Pin::new(&mut self.inner), cx)
        }
    }
    #[derive(Default)]
    struct ActualWake(AtomicUsize);
    impl std::task::Wake for ActualWake {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
        fn wake_by_ref(self: &Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    fn message(data: &'static [u8], original: Option<&ScopeRef>) -> Message {
        Message {
            data: Bytes::from_static(data),
            original: original.cloned(),
        }
    }
    #[test]
    fn actual_same_stream_native_ordinary_native_partial_codec_pending_wake_system_free() {
        probe::begin();
        let base_original = Arc::new(Original {
            structural: true,
            ..Original::default()
        });
        let a = Arc::new(Original::default());
        let b = Arc::new(Original::default());
        let sa = scope(&a);
        let sb = scope(&b);
        let mut buffer = Buffer::<Frame<Message>>::new();
        buffer.adopt_known_base(&base(&base_original)).unwrap();
        let mut store = Store::new();
        let key = key(&mut store, None, 1, 65535);
        let config = config();
        let mut counts = Counts::new(peer::Dyn::Client, &config);
        let mut prioritize = Prioritize::new(&config);
        for (data, original) in [
            (b"aaaaa".as_slice(), Some(&sa)),
            (b"bbbbb".as_slice(), Some(&sb)),
            (b"ooooo".as_slice(), None),
            (b"aaaaa".as_slice(), Some(&sa)),
        ] {
            let mut stream = store.resolve(key);
            prioritize
                .send_data(
                    frame::Data::new(1.into(), message(data, original)),
                    &mut buffer,
                    &mut stream,
                    &mut counts,
                    &mut None,
                )
                .unwrap();
        }
        assert!(a.live.load(Ordering::SeqCst) > 0 && b.live.load(Ordering::SeqCst) > 0);
        let (io, _peer) = tokio::io::duplex(4096);
        let mut codec = Codec::<_, Prioritized<Message>>::new(PendingOnceWriter {
            inner: io,
            pending: true,
        });
        let wakes = Arc::new(ActualWake::default());
        let waker = Waker::from(wakes.clone());
        let mut cx = Context::from_waker(&waker);
        let mut fragments = 0;
        for expected in [
            Some(&sa),
            Some(&sa),
            Some(&sa),
            Some(&sb),
            Some(&sb),
            Some(&sb),
            None,
            None,
            None,
            Some(&sa),
            Some(&sa),
            Some(&sa),
        ] {
            let frame = prioritize
                .pop_frame(&mut buffer, &mut store, 2, &mut counts)
                .expect("same one stream remains scheduled");
            let Frame::Data(data) = &frame else {
                panic!("actual queued DATA")
            };
            let actual = data.payload().native_funding_scope().cloned();
            match (expected, actual.as_ref()) {
                (Some(expected), Some(actual)) => assert!(expected.is_same_scope(actual)),
                (None, None) => (),
                _ => panic!("foreign event scope on the same persistent stream"),
            }
            prioritize.in_flight_data_frame = InFlightData::DataFrame(key);
            let mut ready = false;
            for _ in 0..32 {
                match codec.poll_ready(&mut cx) {
                    Poll::Ready(Ok(())) => {
                        ready = true;
                        break;
                    }
                    Poll::Ready(Err(error)) => panic!(
                        "actual same-stream readiness source refusal before buffer: {:?}",
                        error.kind()
                    ),
                    Poll::Pending => match codec.flush(&mut cx) {
                        Poll::Ready(Ok(())) | Poll::Pending => {}
                        Poll::Ready(Err(error)) => panic!(
                            "actual same-stream flush source refusal while ready pending: {:?}",
                            error.kind()
                        ),
                    },
                }
            }
            assert!(
                ready,
                "actual same-stream writer remained Pending after bounded ready/flush driving"
            );
            let calls_before = (
                a.calls.load(Ordering::SeqCst),
                b.calls.load(Ordering::SeqCst),
            );
            codec.buffer_scoped(frame, actual.as_ref()).unwrap();
            let mut flushed = false;
            for _ in 0..32 {
                match codec.flush(&mut cx) {
                    Poll::Ready(Ok(())) => {
                        flushed = true;
                        break;
                    }
                    Poll::Ready(Err(error)) => panic!(
                        "actual same-stream frame flush source refusal: {:?}",
                        error.kind()
                    ),
                    Poll::Pending => {}
                }
            }
            assert!(
                flushed,
                "actual same-stream flush remained Pending after bounded driving"
            );
            if expected.is_none() {
                assert_eq!(
                    (
                        a.calls.load(Ordering::SeqCst),
                        b.calls.load(Ordering::SeqCst)
                    ),
                    calls_before,
                    "ordinary writer allocation is not charged as either native original"
                );
            }
            let actual = codec
                .take_last_data_frame()
                .expect("actual last DATA remains owned until reclaim");
            // Source association stays attached at each fragment's EOF, until
            // affine reclaim returns its SAME still-owned tail or final Drop.
            assert_eq!(actual.payload().remaining(), 0);
            match (expected, actual.payload().native_funding_scope()) {
                (Some(expected), Some(actual)) => assert!(expected.is_same_scope(actual)),
                (None, None) => (),
                _ => panic!("EOF erased original before last owner"),
            }
            prioritize.reclaim_frame_inner(&mut buffer, &mut store, actual);
            fragments += 1;
        }
        assert_eq!(fragments, 12);
        assert!(
            wakes.0.load(Ordering::SeqCst) > 0,
            "actual writer Pending notified the real task waker"
        );
        assert!(
            prioritize
                .pop_frame(&mut buffer, &mut store, 2, &mut counts)
                .is_none()
        );
        drop(codec);
        drop(buffer);
        drop(store);
        assert_eq!(a.live.load(Ordering::SeqCst), 0);
        assert_eq!(b.live.load(Ordering::SeqCst), 0);
        assert_eq!(base_original.live.load(Ordering::SeqCst), 0);
        // The source probe checks actual queue/encoder Box System frees before
        // their loan callbacks. Byte backing lifetime has its separate oracle.
        probe::stop();
    }
    #[test]
    fn actual_same_stream_foreign_bound_message_and_quota_refusal_have_no_frame_constructor_or_ordinary_fallback()
     {
        probe::begin();
        let base_original = Arc::new(Original {
            structural: true,
            ..Original::default()
        });
        let a = Arc::new(Original::default());
        let b = Arc::new(Original::default());
        let sa = scope(&a);
        let sb = scope(&b);
        let mut buffer = Buffer::<Frame<Message>>::new();
        buffer.adopt_known_base(&base(&base_original)).unwrap();
        let mut store = Store::new();
        let bound = key(&mut store, Some(&sa), 1, 65535);
        let ordinary = key(&mut store, None, 3, 65535);
        let config = config();
        let mut counts = Counts::new(peer::Dyn::Client, &config);
        let mut prioritize = Prioritize::new(&config);
        let before = probe::constructed();
        let mut stream = store.resolve(bound);
        assert!(matches!(
            prioritize.send_data(
                frame::Data::new(1.into(), message(b"foreign", Some(&sb))),
                &mut buffer,
                &mut stream,
                &mut counts,
                &mut None
            ),
            Err(Rejected)
        ));
        assert!(stream.pending_send.is_empty());
        { let _ended_stream_borrow = stream; }
        assert_eq!(probe::constructed(), before);
        assert_eq!(b.live.load(Ordering::SeqCst), 0);
        a.refuse_frame.store(true, Ordering::SeqCst);
        let mut stream = store.resolve(ordinary);
        assert!(matches!(
            prioritize.send_data(
                frame::Data::new(3.into(), message(b"quota", Some(&sa))),
                &mut buffer,
                &mut stream,
                &mut counts,
                &mut None
            ),
            Err(Rejected)
        ));
        assert!(stream.pending_send.is_empty());
        assert!(prioritize.native_failed);
        { let _ended_stream_borrow = stream; }
        assert_eq!(
            probe::constructed(),
            before + 2,
            "only the real independent structural array and invoice were constructed; no refused native Frame Cell"
        );
        drop(buffer);
        drop(store);
        assert_eq!(a.live.load(Ordering::SeqCst), 0);
        assert_eq!(b.live.load(Ordering::SeqCst), 0);
        assert_eq!(base_original.live.load(Ordering::SeqCst), 0);
        probe::stop();
    }
    #[test]
    fn actual_send_window_blocked_keeps_same_current_cell_original_and_system_free() {
        probe::begin();
        let source = Arc::new(Original {
            structural: true,
            ..Original::default()
        });
        let current = Arc::new(Original::default());
        let scope = scope(&current);
        let mut buffer = Buffer::<Frame<Bytes>>::new();
        buffer.adopt_known_base(&base(&source)).unwrap();
        let mut store = Store::new();
        let key = key(&mut store, Some(&scope), 1, 0);
        let stream_live = current.live.load(Ordering::SeqCst);
        let config = config();
        let mut counts = Counts::new(peer::Dyn::Client, &config);
        let mut prioritize = Prioritize::new(&config);
        let mut stream = store.resolve(key);
        stream.buffered_send_data = 3;
        stream.requested_send_capacity = 3;
        prioritize
            .queue_frame(
                frame::Data::new(1.into(), Bytes::from_static(b"abc")).into(),
                &mut buffer,
                &mut stream,
                &mut None,
            )
            .unwrap();
        let actual_pointer =
            stream.pending_send.front(&buffer).unwrap() as *const Frame<Bytes> as usize;
        let calls = current.calls.load(Ordering::SeqCst);
        let constructors = probe::constructed();
        { let _ended_stream_borrow = stream; }
        for _ in 0..3 {
            assert!(
                prioritize
                    .pop_frame(&mut buffer, &mut store, 16384, &mut counts)
                    .is_none()
            );
            let mut stream = store.resolve(key);
            assert_eq!(
                stream.pending_send.front(&buffer).unwrap() as *const Frame<Bytes> as usize,
                actual_pointer
            );
            assert_eq!(current.calls.load(Ordering::SeqCst), calls);
            assert_eq!(probe::constructed(), constructors);
            prioritize.pending_send.push(&mut stream);
        }
        let mut stream = store.resolve(key);
        stream.send_flow.inc_window(3).unwrap();
        prioritize.flow.claim_capacity(3).unwrap();
        stream.send_flow.assign_capacity(3).unwrap();
        { let _ended_stream_borrow = stream; }
        let actual = prioritize
            .pop_frame(&mut buffer, &mut store, 16384, &mut counts)
            .unwrap();
        assert!(matches!(actual, Frame::Data(_)));
        assert_eq!(
            current.live.load(Ordering::SeqCst),
            stream_live,
            "actual queued Frame Cell physically freed before source credit, mapped codec owner is separate"
        );
        drop(actual);
        drop(buffer);
        drop(store);
        assert_eq!(current.live.load(Ordering::SeqCst), 0);
        assert_eq!(source.live.load(Ordering::SeqCst), 0);
        probe::stop();
    }
    #[test]
    fn actual_send_mixed_ordinary_and_two_current_sources_keep_disjoint_owners() {
        probe::begin();
        let source = Arc::new(Original {
            structural: true,
            ..Original::default()
        });
        let a = Arc::new(Original::default());
        let b = Arc::new(Original::default());
        let mut buffer = Buffer::<Frame<Bytes>>::new();
        buffer.adopt_known_base(&base(&source)).unwrap();
        let mut store = Store::new();
        let ordinary = key(&mut store, None, 1, 65535);
        let ka = key(&mut store, Some(&scope(&a)), 3, 65535);
        let kb = key(&mut store, Some(&scope(&b)), 5, 65535);
        let olda = a.live.load(Ordering::SeqCst);
        let oldb = b.live.load(Ordering::SeqCst);
        let mut prioritize = Prioritize::new(&config());
        for (key, id) in [(ordinary, 1), (ka, 3), (kb, 5)] {
            let mut stream = store.resolve(key);
            prioritize
                .queue_frame(
                    frame::Reset::new(id.into(), Reason::CANCEL).into(),
                    &mut buffer,
                    &mut stream,
                    &mut None,
                )
                .unwrap();
        }
        assert!(a.live.load(Ordering::SeqCst) > olda && b.live.load(Ordering::SeqCst) > oldb);
        let mut stream = store.resolve(ka);
        prioritize.clear_queue(&mut buffer, &mut stream);
        { let _ended_stream_borrow = stream; }
        assert_eq!(a.live.load(Ordering::SeqCst), olda);
        assert!(b.live.load(Ordering::SeqCst) > oldb);
        let mut stream = store.resolve(ordinary);
        prioritize.clear_queue(&mut buffer, &mut stream);
        { let _ended_stream_borrow = stream; }
        assert_eq!(a.live.load(Ordering::SeqCst), olda);
        drop(buffer);
        assert_eq!(b.live.load(Ordering::SeqCst), oldb);
        drop(store);
        assert_eq!(a.live.load(Ordering::SeqCst), 0);
        assert_eq!(b.live.load(Ordering::SeqCst), 0);
        assert_eq!(source.live.load(Ordering::SeqCst), 0);
        probe::stop();
    }
    fn refused_new_headers_cleanup_case(older_streams: usize, refuse_array: bool) {
        probe::begin();
        let source = Arc::new(Original { structural: true, ..Original::default() });
        let current = Arc::new(Original::default());
        let mut buffer = Buffer::<Frame<Bytes>>::new();
        buffer.adopt_known_base(&base(&source)).unwrap();
        let mut store = Store::new();
        let mut send = super::super::Send::new(&config());
        let mut counts = Counts::new(peer::Dyn::Client, &config());
        let mut older = Vec::new();
        for index in 0..older_streams {
            let id = StreamId::from((index as u32) * 2 + 1);
            let mut stream = store.insert_owned(id, StreamOwner::ordinary(Stream::new(id, 65535, 65535))).unwrap();
            let headers = frame::Headers::new(id, frame::Pseudo::default(), http::HeaderMap::new());
            send.send_headers(headers, &mut buffer, &mut stream, &mut counts, &mut None).unwrap();
            older.push(stream.key());
        }
        let id = StreamId::from((older_streams as u32) * 2 + 1);
        let scope = scope(&current);
        let owner = StreamOwner::new_native(&scope, id, 65535, 65535).unwrap();
        let mut stream = store.insert_owned(id, owner).unwrap();
        let headers = frame::Headers::new(id, frame::Pseudo::default(),
            http::HeaderMap::try_with_native_capacity(0, 0, &scope).unwrap())
            .try_attach_native_scope(&scope).unwrap();
        current.refuse_frame.store(!refuse_array, Ordering::SeqCst);
        source.refuse_array.store(refuse_array, Ordering::SeqCst);
        let calls = current.calls.load(Ordering::SeqCst);
        assert!(matches!(send.send_headers(headers, &mut buffer, &mut stream, &mut counts, &mut None), Err(Rejected)));
        assert_eq!(current.calls.load(Ordering::SeqCst), calls, "refusal constructs no unpaid Frame Cell");
        // SAME error cleanup as Streams::send_request_inner, before any public
        // OpaqueStreamRef exists: queues do not own an artificial user ref.
        stream.unlink();
        stream.remove();
        for key in older {
            let stream = store.resolve(key);
            assert!(stream.is_pending_open, "an earlier pending Open must survive rollback");
            assert!(!stream.pending_send.is_empty(), "its funded/ordinary HEADERS must survive");
        }
        let cleared = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            send.clear_queues(&mut store, &mut counts);
        }));
        drop(scope);
        drop(buffer);
        drop(store);
        assert_eq!(current.live.load(Ordering::SeqCst), 0);
        assert_eq!(source.live.load(Ordering::SeqCst), 0);
        probe::stop();
        assert!(cleared.is_ok(), "refused new HEADERS must leave no dangling pending_open key during EOF/drop cleanup");
    }
    #[test]
    fn actual_new_headers_source_refusal_removes_single_pending_open_before_store_cleanup() {
        refused_new_headers_cleanup_case(0, false);
    }
    #[test]
    fn actual_new_headers_source_refusal_preserves_earlier_pending_opens_before_store_cleanup() {
        refused_new_headers_cleanup_case(2, false);
    }

    #[test]
    fn actual_new_headers_source_refusal_before_initial_array_cleans_single_pending_open() {
        refused_new_headers_cleanup_case(0, true);
    }
    #[test]
    fn actual_new_headers_source_refusal_before_array_growth_preserves_four_pending_opens() {
        refused_new_headers_cleanup_case(4, true);
    }

    #[test]
    fn actual_raw_mixed_data_uses_only_its_message_scope_while_fixed_current_rejects_foreign_scope() {
        let control=Arc::new(Original::default()); let message=Arc::new(Original::default());
        let control_scope=scope(&control);let message_scope=scope(&message);
        let mut store=Store::new();let key=key(&mut store,Some(&control_scope),1,65535);
        let mut stream=store.resolve(key);
        let ordinary=Message {data:Bytes::from_static(b"ordinary"),original:None};
        let native=Message {data:Bytes::from_static(b"source-fixture"),original:Some(message_scope.clone())};
        assert!(data_scope(&native,&stream).is_err(),"non-raw current retains the original foreign-scope refusal");
        stream.native_raw_read_route=Some(crate::native_read::NativeRawReadRoute {kind:crate::native_read::NativeRawPrefixKind::Response,valid_profile:true,resolver:None});
        let before=control.calls.load(Ordering::SeqCst);
        assert!(data_scope(&ordinary,&stream).unwrap().is_none(),"a paid raw stream controller is not an ordinary message original");
        assert!(data_scope(&native,&stream).unwrap().unwrap().is_same_scope(&message_scope));
        assert_eq!(control.calls.load(Ordering::SeqCst),before,"DATA selection cannot charge or grant the header/stream original");
        stream.native_raw_read_route.as_mut().unwrap().valid_profile=false;
        assert!(data_scope(&ordinary,&stream).is_err());
        stream.native_raw_read_route=None;
        assert!(data_scope(&ordinary,&stream).unwrap().unwrap().is_same_scope(&control_scope));
        assert!(data_scope(&native,&stream).is_err());
        {let _done=stream;}drop(store);drop(ordinary);drop(native);drop(control_scope);drop(message_scope);
        assert_eq!(control.live.load(Ordering::SeqCst),0);assert_eq!(message.live.load(Ordering::SeqCst),0);
    }
    #[test]
    fn actual_raw_mixed_recv_events_keep_message_payer_and_reject_missing_mixed_or_fixed_foreign_scope() {
        probe::begin();
        let arrays=Arc::new(Original {structural:true,..Original::default()});
        let control=Arc::new(Original::default());let message=Arc::new(Original::default());let foreign=Arc::new(Original::default());
        let control_scope=scope(&control);let message_scope=scope(&message);let foreign_scope=scope(&foreign);
        let mut store=Store::new();let key=key(&mut store,Some(&control_scope),1,65535);
        let mut stream=store.resolve(key);
        let headers=frame::Headers::new(1.into(),frame::Pseudo::response(http::StatusCode::OK),http::HeaderMap::new());
        stream.state.recv_open(&headers).unwrap();
        stream.native_raw_read_route=Some(crate::native_read::NativeRawReadRoute {kind:crate::native_read::NativeRawPrefixKind::Response,valid_profile:true,resolver:None});
        let mut recv=super::super::Recv::new(peer::Dyn::Client,&config());recv.adopt_known_buffer_base(&base(&arrays)).unwrap();
        let control_calls=control.calls.load(Ordering::SeqCst);
        recv.recv_data(frame::Data::new(1.into(),Bytes::from_static(b"ordinary")),&mut stream).unwrap();
        assert_eq!(control.calls.load(Ordering::SeqCst),control_calls,"ordinary DATA Event cannot borrow stream/HEADERS control payer");
        let waker=Waker::from(Arc::new(ActualWake::default()));let cx=Context::from_waker(&waker);
        let ordinary=match recv.poll_data(&cx,&mut stream) {Poll::Ready(Some(Ok(bytes)))=>bytes,_=>panic!("ordinary actual Event")};assert_eq!(ordinary,b"ordinary"[..]);drop(ordinary);
        let bytes=bytes::BytesMut::try_copy_native_request(b"native",&message_scope,bytes::native_funding::IpcCharge::Subshares(&[bytes::native_funding::IpcSubshare {layout_index:0,bytes:6}])).unwrap();
        let bytes=bytes.freeze();let alias=bytes.clone();
        let calls=message.calls.load(Ordering::SeqCst);
        recv.recv_data(frame::Data::new(1.into(),bytes),&mut stream).unwrap();
        assert_eq!(message.calls.load(Ordering::SeqCst),calls+1,"actual receive Cell uses only the message original");
        assert_eq!(control.calls.load(Ordering::SeqCst),control_calls);
        let value=match recv.poll_data(&cx,&mut stream) {Poll::Ready(Some(Ok(bytes)))=>bytes,_=>panic!("native actual Event")};drop(value);
        assert!(message.live.load(Ordering::SeqCst)>0,"late actual Bytes alias retains original after receive Cell free");drop(alias);
        let mixed=bytes::BytesMut::try_copy_native_request(b"mixed",&message_scope,bytes::native_funding::IpcCharge::Subshares(&[bytes::native_funding::IpcSubshare {layout_index:0,bytes:5}])).unwrap().freeze();
        mixed.try_attach_native_scope_request(&foreign_scope,bytes::native_funding::IpcCharge::Subshares(&[bytes::native_funding::IpcSubshare {layout_index:0,bytes:5}])).unwrap();
        assert!(mixed.is_native_funded());assert!(mixed.native_funding_scope().is_none());
        let before=(message.calls.load(Ordering::SeqCst),control.calls.load(Ordering::SeqCst),foreign.calls.load(Ordering::SeqCst));
        assert!(recv.recv_data(frame::Data::new(1.into(),mixed),&mut stream).is_err(),"funded unknown/mixed provenance cannot downgrade to ordinary");
        assert_eq!(before,(message.calls.load(Ordering::SeqCst),control.calls.load(Ordering::SeqCst),foreign.calls.load(Ordering::SeqCst)));
        stream.native_raw_read_route=None;
        let other=bytes::BytesMut::try_copy_native_request(b"other",&message_scope,bytes::native_funding::IpcCharge::Subshares(&[bytes::native_funding::IpcSubshare {layout_index:0,bytes:5}])).unwrap().freeze();
        assert!(recv.recv_data(frame::Data::new(1.into(),other),&mut stream).is_err(),"fixed current still refuses a foreign original");
        {let _done=stream;}drop(recv);drop(store);drop(control_scope);drop(message_scope);drop(foreign_scope);
        assert_eq!(control.live.load(Ordering::SeqCst),0);assert_eq!(message.live.load(Ordering::SeqCst),0);assert_eq!(foreign.live.load(Ordering::SeqCst),0);assert_eq!(arrays.live.load(Ordering::SeqCst),0);probe::stop();
    }
    #[test]
    fn actual_process_header_frame_cell_uses_header_original_while_data_keeps_its_own_source() {
        probe::begin();
        let source = Arc::new(Original { structural: true, ..Original::default() });
        let current = Arc::new(Original::default()); let scope = scope(&current);
        let mut buffer = Buffer::<Frame<Bytes>>::new(); buffer.adopt_known_base(&base(&source)).unwrap();
        let mut store = Store::new(); let mut stream = store.insert(1.into(), Stream::new(1.into(), 65535, 65535)).unwrap();
        // This source-private fixture supplies the independently installed role;
        // installer/origin/state checks are exercised by their separate tests.
        stream.native_raw_response_header_scope = Some(scope.clone());
        let headers = frame::Headers::new(1.into(), frame::Pseudo::response(http::StatusCode::OK),
            http::HeaderMap::try_with_native_capacity(0, 0, &scope).unwrap())
            .try_attach_native_scope(&scope).unwrap();
        let mut prioritize = Prioritize::new(&config());
        let before = current.calls.load(Ordering::SeqCst);
        prioritize.queue_frame(headers.into(), &mut buffer, &mut stream, &mut None).unwrap();
        assert_eq!(current.calls.load(Ordering::SeqCst), before + 1,
            "the real HEADER queue Cell must charge the independent header original");
        let header_live = current.live.load(Ordering::SeqCst);
        assert!(header_live > 0);
        stream.state.send_open(false).unwrap();
        let mut counts = Counts::new(peer::Dyn::Client, &config());
        let calls = current.calls.load(Ordering::SeqCst);
        prioritize.send_data(frame::Data::new(1.into(), Bytes::from_static(b"ordinary")),
            &mut buffer, &mut stream, &mut counts, &mut None).unwrap();
        assert_eq!(current.calls.load(Ordering::SeqCst), calls, "header role cannot sponsor DATA");
        assert_eq!(current.live.load(Ordering::SeqCst), header_live);
        drop(scope);
        assert!(current.live.load(Ordering::SeqCst) > 0, "actual queued header owners retain the original");
        prioritize.clear_queue(&mut buffer, &mut stream);
        assert_eq!(current.live.load(Ordering::SeqCst), 0, "actual Frame Cell/System-free precedes credit");
        { let _ended_stream_borrow = stream; }
        drop(buffer); drop(store);
        assert_eq!(source.live.load(Ordering::SeqCst), 0); probe::stop();
    }

    #[test]
    fn actual_send_quota_refusal_is_static_sticky_driver_error_before_frame_ctor() {
        probe::begin();
        let source = Arc::new(Original {
            structural: true,
            ..Original::default()
        });
        let current = Arc::new(Original::default());
        let mut buffer = Buffer::<Frame<Bytes>>::new();
        buffer.adopt_known_base(&base(&source)).unwrap();
        let mut store = Store::new();
        let key = key(&mut store, Some(&scope(&current)), 1, 65535);
        let mut prioritize = Prioritize::new(&config());
        let mut stream = store.resolve(key);
        current.refuse_frame.store(true, Ordering::SeqCst);
        let calls = current.calls.load(Ordering::SeqCst);
        assert!(matches!(
            prioritize.queue_frame(
                frame::Reset::new(1.into(), Reason::CANCEL).into(),
                &mut buffer,
                &mut stream,
                &mut None
            ),
            Err(Rejected)
        ));
        assert!(stream.pending_send.is_empty());
        assert_eq!(current.calls.load(Ordering::SeqCst), calls);
        assert_eq!(
            probe::constructed(),
            2,
            "only the real structural array+Invoice, no unpaid Frame Box"
        );
        { let _ended_stream_borrow = stream; }
        let (io, _peer) = tokio::io::duplex(64);
        let mut codec = Codec::<_, Prioritized<Bytes>>::new(io);
        let mut counts = Counts::new(peer::Dyn::Client, &config());
        let mut cx = Context::from_waker(Waker::noop());
        match prioritize.poll_complete(&mut cx, &mut buffer, &mut store, &mut counts, &mut codec) {
            Poll::Ready(Err(error)) => assert_eq!(error.kind(), io::ErrorKind::InvalidData),
            other => panic!("source refusal lost its static actual driver failure: {other:?}"),
        };
        drop(buffer);
        drop(store);
        assert_eq!(current.live.load(Ordering::SeqCst), 0);
        assert_eq!(source.live.load(Ordering::SeqCst), 0);
        probe::stop();
    }
    #[test]
    fn ordinary_codec_invariant_boundary_preserved_and_only_native_rejected_is_static() {
        assert!(std::panic::catch_unwind(|| finish_source_buffer(Err(Rejected), false)).is_err());
        assert!(
            std::panic::catch_unwind(|| finish_source_buffer(Err(PayloadTooBig), false)).is_err()
        );
        assert!(
            std::panic::catch_unwind(|| finish_source_buffer(Err(PayloadTooBig), true)).is_err()
        );
        let error = finish_source_buffer(Err(Rejected), true).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
        assert!(
            error.get_ref().is_none(),
            "native fixed refusal creates no diagnostic Box/String"
        );
        assert!(finish_source_buffer(Ok(()), false).is_ok());
    }
}
