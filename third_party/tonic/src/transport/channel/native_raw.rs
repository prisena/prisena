//! Fixed existing Channel body: ordinary public requests preserve their Body,
//! while the single raw RunJobs request carries its actual affine Data owners.
//! No additional mpsc, task, FD, connection or body-erasure Box is constructed.
use crate::body::Body;
use crate::transport::server::NativeRawBodyData;
use std::{
    pin::Pin,
    task::{Context, Poll},
};

/// The actual unboxed raw Hyper response body; no conversion or allocation.
pub type NativeRunJobsResponseBody = hyper::body::Incoming;

/// The SAME existing Host Job-channel receiver, moved once into its HTTP body.
/// Its items already include the full gRPC five-byte header and private prefix.
/// No codec/Prost, copy, allocation or bare Bytes conversion occurs here.
pub struct NativeRunJobsBody {
    receiver: tokio::sync::mpsc::UnboundedReceiver<NativeRawBodyData>,
}
impl std::fmt::Debug for NativeRunJobsBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeRunJobsBody").finish_non_exhaustive()
    }
}
impl NativeRunJobsBody {
    /// # Safety
    /// This replaces the existing one JobRequest FIFO role. Caller proves the
    /// private coherent two-ended mode, actual source setup, existing queue's
    /// complete original adoption before first native use, canonical message
    /// scope/identity and original payment before each item/queue constructor.
    /// The receiver's type or this method creates no source/original currency.
    pub unsafe fn from_existing_receiver(
        receiver: tokio::sync::mpsc::UnboundedReceiver<NativeRawBodyData>,
    ) -> Self {
        Self { receiver }
    }
}
pub(crate) enum NativeChannelBody {
    Ordinary(Body),
    RunJobs(NativeRunJobsBody),
}
impl std::fmt::Debug for NativeChannelBody {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeChannelBody(..)")
    }
}
impl http_body::Body for NativeChannelBody {
    type Data = NativeRawBodyData;
    // Ordinary Body errors are preserved unchanged. The RunJobs receiver
    // branch is structurally infallible: it has Data items only and never
    // constructs Status/String or invokes Into<BoxError>.
    type Error = crate::Status;
    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
        match self.get_mut() {
            Self::Ordinary(body) => http_body::Body::poll_frame(Pin::new(body), cx).map(|frame| {
                frame.map(|frame| frame.map(|frame| frame.map_data(NativeRawBodyData::ordinary)))
            }),
            Self::RunJobs(body) => body
                .receiver
                .poll_recv(cx)
                .map(|data| data.map(|data| Ok(http_body::Frame::data(data)))),
        }
    }
    fn is_end_stream(&self) -> bool {
        match self {
            Self::Ordinary(body) => http_body::Body::is_end_stream(body),
            Self::RunJobs(body) => body.receiver.is_closed() && body.receiver.is_empty(),
        }
    }
    fn size_hint(&self) -> http_body::SizeHint {
        match self {
            Self::Ordinary(body) => http_body::Body::size_hint(body),
            Self::RunJobs(_) => http_body::SizeHint::default(),
        }
    }
}
/// Static raw-route refusal: no Status/ErrorImpl/String/Box is made by this API.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeRawChannelError {
    /// The existing channel closed before dispatch.
    Closed,
    /// The existing raw HTTP transport failed.
    Transport,
    /// The source mode or expected raw reply did not match.
    Protocol,
}
