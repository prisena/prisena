//! HTTP specific body utilities.

use std::{pin::Pin, task::Poll};

use http_body_util::BodyExt as _;

// A type erased HTTP body.
type BoxBody = http_body_util::combinators::UnsyncBoxBody<bytes::Bytes, crate::Status>;

/// A body type used in `tonic`.
#[derive(Debug)]
pub struct Body {
    kind: Kind,
    #[cfg(feature = "server")]
    native_read_binding: Option<hyper::server::conn::http2::NativeCurrentReadBinding>,
}

enum Kind {
    Empty,
    Wrap(BoxBody),
    // Concrete source-owned inline body; no generic BoxBody allocation.
    NativeUnary(Option<bytes::Bytes>),
}
impl std::fmt::Debug for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("Empty"),
            Self::Wrap(body) => f.debug_tuple("Wrap").field(body).finish(),
            Self::NativeUnary(_) => f.write_str("NativeUnary(..)"),
        }
    }
}

impl Body {
    fn from_kind(kind: Kind) -> Self {
        Self { kind,
            #[cfg(feature = "server")]
            native_read_binding: None,
        }
    }

    /// Frame an already-original-owned protobuf extent into a separately paid
    /// complete gRPC wire backing. The old payload remains paid by its caller.
    pub(crate) fn new_native_unary(
        encoded: &[u8], scope: &bytes::native_funding::ScopeRef,
    ) -> Result<Self, bytes::native_funding::Error> {
        use bytes::{BufMut, BytesMut};
        use bytes::native_funding::{IpcCharge, IpcSubshare, Error};
        let length = u32::try_from(encoded.len()).map_err(|_| Error::Capacity)?;
        let capacity = encoded.len().checked_add(5).ok_or(Error::Capacity)?;
        let share = [IpcSubshare { layout_index: 0, bytes: capacity }];
        let mut wire = BytesMut::try_with_native_capacity_request(capacity, scope, IpcCharge::Subshares(&share))?;
        wire.put_u8(0); // uncompressed; this private caller has no codec/compressor
        wire.put_u32(length);
        wire.extend_from_slice(encoded);
        Ok(Self::from_kind(Kind::NativeUnary(Some(wire.freeze()))))
    }

    /// Create a new empty `Body`.
    pub const fn empty() -> Self {
        Self { kind: Kind::Empty,
            #[cfg(feature = "server")]
            native_read_binding: None,
        }
    }

    /// Create a new `Body` from an existing `Body`.
    pub fn new<B>(body: B) -> Self
    where
        B: http_body::Body<Data = bytes::Bytes> + Send + 'static,
        B::Error: Into<crate::BoxError>,
    {
        #[cfg(feature = "server")]
        let native_read_binding = <dyn std::any::Any>::downcast_ref::<hyper::body::Incoming>(&body)
            .and_then(hyper::body::Incoming::native_current_read_binding);
        if body.is_end_stream() {
            #[allow(unused_mut)] // field exists only with server feature
            let mut result = Self::empty();
            #[cfg(feature = "server")]
            { result.native_read_binding = native_read_binding; }
            return result;
        }

        let mut body = Some(body);

        if let Some(body) = <dyn std::any::Any>::downcast_mut::<Option<Body>>(&mut body) {
            return body.take().unwrap();
        }

        if let Some(body) = <dyn std::any::Any>::downcast_mut::<Option<BoxBody>>(&mut body) {
            return Self::from_kind(Kind::Wrap(body.take().unwrap()));
        }

        let body = body
            .unwrap()
            .map_err(crate::Status::map_error)
            .boxed_unsync();

        #[allow(unused_mut)] // field exists only with server feature
        let mut result = Self::from_kind(Kind::Wrap(body));
        #[cfg(feature = "server")]
        { result.native_read_binding = native_read_binding; }
        result
    }

    #[cfg(feature = "server")]
    pub(crate) fn native_current_read_binding(&self) -> Option<hyper::server::conn::http2::NativeCurrentReadBinding> {
        self.native_read_binding.clone()
    }
}

impl Default for Body {
    fn default() -> Self {
        Self::empty()
    }
}

impl http_body::Body for Body {
    type Data = bytes::Bytes;
    type Error = crate::Status;

    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> Poll<Option<Result<http_body::Frame<Self::Data>, Self::Error>>> {
        match &mut self.kind {
            Kind::Empty => Poll::Ready(None),
            Kind::Wrap(body) => Pin::new(body).poll_frame(cx),
            Kind::NativeUnary(bytes) => Poll::Ready(bytes.take().map(|bytes| Ok(http_body::Frame::data(bytes)))),
        }
    }

    fn size_hint(&self) -> http_body::SizeHint {
        match &self.kind {
            Kind::Empty => http_body::SizeHint::with_exact(0),
            Kind::Wrap(body) => body.size_hint(),
            // Match the existing streaming gRPC request's unknown HTTP length;
            // the paid payload extent remains explicit inside its gRPC prefix.
            Kind::NativeUnary(Some(_)) => http_body::SizeHint::default(),
            Kind::NativeUnary(None) => http_body::SizeHint::with_exact(0),
        }
    }

    fn is_end_stream(&self) -> bool {
        match &self.kind {
            Kind::Empty => true,
            Kind::Wrap(body) => body.is_end_stream(),
            Kind::NativeUnary(bytes) => bytes.is_none(),
        }
    }
}
