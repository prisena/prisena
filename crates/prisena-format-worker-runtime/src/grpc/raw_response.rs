//! Same eight-slot Job output queue, concrete raw response data and actual
//! serial dequeue ordinal. Native frames never pass a Prost/Body::new wrapper.
use super::{SharedState, job_channel::ChannelEvent};
use bytes::Bytes;
use http_body::{Body, Frame};
use prisena_format_plugin_contract::{
    grpc_wire::{JobEvent, job_event},
    native_job_event_prelude as wire,
};
use prost::Message;
use std::{
    future::Future,
    marker::PhantomPinned,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};
use tokio::{sync::mpsc, time::Sleep};
use tonic::{Status, transport::server::NativeRawBodyData};

pub(super) struct RawEventsBody {
    receiver: mpsc::Receiver<Result<ChannelEvent, Status>>,
    shared: Arc<SharedState>,
    next_ordinal: u64,
    pending: Option<crate::NativeJobEventFrame>,
    prelude: [u8; wire::FRAME_BYTES],
    retry: Option<Sleep>,
    failed: bool,
    _pin: PhantomPinned,
}
impl RawEventsBody {
    pub(super) fn new(
        receiver: mpsc::Receiver<Result<ChannelEvent, Status>>,
        shared: Arc<SharedState>,
    ) -> Self {
        Self {
            receiver,
            shared,
            next_ordinal: 1,
            pending: None,
            prelude: [0; wire::FRAME_BYTES],
            retry: None,
            failed: false,
            _pin: PhantomPinned,
        }
    }
    pub(crate) fn requested_layout() -> std::alloc::Layout {
        std::alloc::Layout::new::<Self>()
    }
}
impl Body for RawEventsBody {
    type Data = NativeRawBodyData;
    type Error = Status;
    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        // SAFETY: Sleep is the only pinned field. It is never moved while Some;
        // completion/replace drops it in place. Every other affine field stays
        // in this body or is consumed exactly once into the transport data.
        let this = unsafe { self.get_unchecked_mut() };
        if this.failed {
            return Poll::Ready(None);
        }
        if let Some(retry) = this.retry.as_mut() {
            // SAFETY: body pin keeps the same inline Sleep at a fixed address.
            if unsafe { Pin::new_unchecked(retry) }.poll(cx).is_pending() {
                return Poll::Pending;
            }
            this.retry = None;
        }
        if this.pending.is_none() {
            let event = match this.receiver.poll_recv(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Ready(Some(Err(_))) => {
                    this.failed = true;
                    return Poll::Ready(None);
                }
                Poll::Ready(Some(Ok(event))) => event,
            };
            let ordinal = this.next_ordinal;
            let Some(next) = ordinal.checked_add(1) else {
                this.failed = true;
                return Poll::Ready(None);
            };
            this.next_ordinal = next;
            match event {
                ChannelEvent::Ordinary(event) => {
                    let Some(bytes) = encode_ordinary(event, ordinal) else {
                        this.failed = true;
                        return Poll::Ready(None);
                    };
                    let data = match NativeRawBodyData::try_raw_ordinary(bytes) {
                        Ok(data) => data,
                        Err(_unchanged) => {
                            this.failed = true;
                            return Poll::Ready(None);
                        }
                    };
                    return Poll::Ready(Some(Ok(Frame::data(data))));
                }
                ChannelEvent::Native(mut frame) => {
                    if frame
                        .assign_channel_ordinal(
                            ordinal,
                            this.shared.jobs.context_connection_epoch(),
                            &mut this.prelude,
                        )
                        .is_err()
                    {
                        this.failed = true;
                        return Poll::Ready(None);
                    }
                    this.pending = Some(frame);
                }
            }
        }
        match this.shared.jobs.send_raw_job_event_prelude(&this.prelude) {
            Ok(false) => {
                // Same existing Job driver's bounded retry cadence, no spin,
                // extra FD/channel/task or another queued frame/prelude.
                this.retry = Some(tokio::time::sleep(std::time::Duration::from_millis(25)));
                // SAFETY: newly initialized inline Sleep stays body-pinned.
                let _ = unsafe { Pin::new_unchecked(this.retry.as_mut().expect("retry")) }.poll(cx);
                Poll::Pending
            }
            Err(_) => {
                this.failed = true;
                Poll::Ready(None)
            }
            Ok(true) => {
                let frame = this.pending.take().expect("actual dequeued native frame");
                match frame.into_tonic_data() {
                    Ok(data) => Poll::Ready(Some(Ok(Frame::data(data)))),
                    Err(_) => {
                        this.failed = true;
                        Poll::Ready(None)
                    }
                }
            }
        }
    }
}

/// Exact native body Box with its prior original invoice OUTSIDE that Box.
/// EOF never refunds it: all children and the real Box free before payment.
pub(super) struct NativeRawEventsBody {
    body: Option<Pin<Box<RawEventsBody>>>,
    payment: std::mem::ManuallyDrop<Option<super::raw_control::RawBodyPayment>>,
}
impl NativeRawEventsBody {
    pub(super) fn new(
        receiver: mpsc::Receiver<Result<ChannelEvent, Status>>,
        shared: Arc<SharedState>,
        payment: super::raw_control::RawBodyPayment,
    ) -> Self {
        let body = Self {
            body: Some(Box::pin(RawEventsBody::new(receiver, shared))),
            payment: std::mem::ManuallyDrop::new(Some(payment)),
        };
        #[cfg(test)]
        super::raw_control::tests::body_created(
            (&**body.body.as_ref().unwrap()) as *const RawEventsBody as usize,
            RawEventsBody::requested_layout(),
        );
        body
    }
}
struct BodyFault<'a>(&'a super::raw_control::RawBodyPayment);
impl Drop for BodyFault<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.mark_fault();
        }
    }
}
impl Drop for NativeRawEventsBody {
    fn drop(&mut self) {
        let guard = BodyFault(self.payment.as_ref().expect("actual raw body invoice"));
        drop(self.body.take());
        drop(guard);
        drop(unsafe { std::mem::ManuallyDrop::take(&mut self.payment) });
    }
}
impl Body for NativeRawEventsBody {
    type Data = NativeRawBodyData;
    type Error = Status;
    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let Some(body) = self.body.as_mut() else {
            return Poll::Ready(None);
        };
        body.as_mut().poll_frame(cx)
    }
    fn is_end_stream(&self) -> bool {
        self.body.as_ref().is_none_or(|body| body.is_end_stream())
    }
    fn size_hint(&self) -> http_body::SizeHint {
        self.body
            .as_ref()
            .map_or_else(http_body::SizeHint::default, |body| body.size_hint())
    }
}

fn encode_ordinary(event: JobEvent, ordinal: u64) -> Option<Bytes> {
    let (kind, request, job) = match event.event.as_ref()? {
        job_event::Event::Ack(ack) => (
            wire::Kind::Ack,
            ack.request,
            ack.job.as_ref().and_then(|v| v.job_id.as_deref()),
        ),
        job_event::Event::Snapshot(snapshot) => (
            wire::Kind::Snapshot,
            0,
            snapshot.job.as_ref().and_then(|v| v.job_id.as_deref()),
        ),
    };
    let length = event.encoded_len();
    if length == 0 || length > wire::MAX_BODY_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(5 + wire::RAW_PREFIX_BYTES + length)
        .ok()?;
    bytes.resize(5 + wire::RAW_PREFIX_BYTES + length, 0);
    bytes[1..5].copy_from_slice(&((wire::RAW_PREFIX_BYTES + length) as u32).to_be_bytes());
    wire::RawPrefix {
        class: wire::RawClass::RegisteredOrdinary,
        kind,
        channel_ordinal: ordinal,
        event_sequence: 0,
        body_bytes: length as u32,
        request,
        job,
        prelude_sha256: [0; 32],
    }
    .encode(
        (&mut bytes[5..5 + wire::RAW_PREFIX_BYTES])
            .try_into()
            .ok()?,
    )
    .ok()?;
    event
        .encode(&mut &mut bytes[5 + wire::RAW_PREFIX_BYTES..])
        .ok()?;
    Some(Bytes::from(bytes))
}
