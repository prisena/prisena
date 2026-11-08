//! One native unary request/server-streaming response over the existing affine
//! reservation. No generic EncodeBody/BoxBody, re-encoding or extra RPC is used.
use super::{Grpc, NativeEncodedStreaming, NativeResponseError};
use crate::transport::channel::NativeReservedChannel;
use crate::{Response, Status, body::Body, codec::Decoder};
use bytes::native_funding::{IpcCharge, IpcSubshare, ScopeRef};
use http::{
    HeaderMap, HeaderValue,
    header::{CONTENT_TYPE, TE},
    uri::{Parts, PathAndQuery, Uri},
};
use std::time::Duration;

/// Allocation-free local refusal or an existing transport/receiver error.
/// Transport and response owners retain their own separate source obligations;
/// this sender seam never qualifies their constructor or physical retirement.
#[derive(Debug)]
pub enum NativeClientError {
    /// The affine reservation is absent or belongs to a different current.
    Binding,
    /// Exact original payment was refused before a source constructor.
    Funding,
    /// Input/configuration is outside this exact uncompressed private path.
    InvalidInput,
    /// The existing service/dispatch returned its own error owner.
    Transport(crate::transport::channel::NativeTransportFailure),
    /// The existing inline receiver returned an allocation-free scalar failure.
    Response(NativeResponseError),
}
impl Grpc<NativeReservedChannel> {
    /// Construct only on the genuine affine reservation's SAME current scope.
    /// Persistent controllers belong to the already-prepared typed connection
    /// base inside the transport; this object creates no persistent controller.
    pub fn new_native(
        inner: NativeReservedChannel,
        scope: ScopeRef,
    ) -> Result<Self, NativeClientError> {
        let actual = inner
            .native_current_physical_scope()
            .ok_or(NativeClientError::Binding)?;
        if !actual.is_same_scope(&scope) {
            return Err(NativeClientError::Binding);
        }
        let mut client = Self::new(inner);
        client.config.native_current = Some(scope);
        Ok(client)
    }
    /// Send the caller's exact already-paid protobuf bytes on the SAME reserved
    /// unary-request/server-streaming RPC. Only a new paid five-byte gRPC prefix
    /// and full payload backing are constructed; protobuf/JSON is not re-encoded.
    /// The original payload/input/base, receiver/decoder, queue/future/request
    /// shells and errors remain their respective actual-source obligations.
    pub async fn server_streaming_native_encoded<D>(
        &mut self,
        encoded: &[u8],
        path: PathAndQuery,
        decoder: D,
        timeout: Duration,
    ) -> Result<Response<NativeEncodedStreaming<D>>, NativeClientError>
    where
        D: Decoder<Error = Status> + Send + 'static,
        D::Item: Send + Sync + 'static,
    {
        let scope = self
            .config
            .native_current
            .as_ref()
            .ok_or(NativeClientError::Binding)?;
        let actual = self
            .inner
            .native_current_physical_scope()
            .ok_or(NativeClientError::Binding)?;
        if !actual.is_same_scope(scope) {
            return Err(NativeClientError::Binding);
        }
        if self.config.send_compression_encodings.is_some()
            || !self.config.accept_compression_encodings.is_empty()
            || encoded.len() > self.config.max_encoding_message_size.unwrap_or(usize::MAX)
            || encoded.len() > u32::MAX as usize
        {
            return Err(NativeClientError::InvalidInput);
        }
        // This source-qualified caller supplies its frozen explicit ceiling;
        // no ordinary/default codec bound chooses native payment or IO.
        let maximum = self
            .config
            .max_decoding_message_size
            .ok_or(NativeClientError::InvalidInput)?;
        if maximum == 0 || maximum > u32::MAX as usize {
            return Err(NativeClientError::InvalidInput);
        }
        std::future::poll_fn(|cx| self.inner.poll_ready_owned(cx))
            .await
            .map_err(NativeClientError::Transport)?;
        let scope = self
            .config
            .native_current
            .as_ref()
            .ok_or(NativeClientError::Binding)?;
        let request = prepare(encoded, path, timeout, scope)?;
        let response = self
            .inner
            .call_owned(request)
            .await
            .map_err(NativeClientError::Transport)?;
        NativeEncodedStreaming::new(decoder, response, scope.clone(), maximum)
            .map_err(NativeClientError::Response)
    }
}
fn prepare(
    encoded: &[u8],
    path: PathAndQuery,
    timeout: Duration,
    scope: &ScopeRef,
) -> Result<http::Request<Body>, NativeClientError> {
    let mut timeout_bytes = [0u8; 9];
    let timeout = timeout_bytes_view(timeout, &mut timeout_bytes)?;
    let mut headers =
        HeaderMap::try_with_native_capacity(3, 0, scope).map_err(|_| NativeClientError::Funding)?;
    headers
        .try_insert_native(TE, HeaderValue::from_static("trailers"), scope)
        .map_err(|_| NativeClientError::Funding)?;
    headers
        .try_insert_native(CONTENT_TYPE, crate::metadata::GRPC_CONTENT_TYPE, scope)
        .map_err(|_| NativeClientError::Funding)?;
    let timeout_share = [IpcSubshare {
        layout_index: 0,
        bytes: timeout.len(),
    }];
    let timeout_value = HeaderValue::try_from_native_bytes_request(
        timeout,
        scope,
        IpcCharge::Subshares(&timeout_share),
    )
    .map_err(|_| NativeClientError::Funding)?;
    let timeout_name = http::HeaderName::try_from_native_lowercase_bytes_request(
        b"grpc-timeout",
        scope,
        IpcCharge::Subshares(&[IpcSubshare {
            layout_index: 0,
            bytes: 12,
        }]),
    )
    .map_err(|_| NativeClientError::Funding)?;
    headers
        .try_insert_native(timeout_name, timeout_value, scope)
        .map_err(|_| NativeClientError::Funding)?;
    let mut parts = Parts::default();
    parts.path_and_query = Some(path);
    let uri = Uri::from_parts(parts).map_err(|_| NativeClientError::InvalidInput)?;
    let body = Body::new_native_unary(encoded, scope).map_err(|_| NativeClientError::Funding)?;
    let mut request = http::Request::new(body);
    *request.method_mut() = http::Method::POST;
    *request.version_mut() = http::Version::HTTP_2;
    *request.uri_mut() = uri;
    *request.headers_mut() = headers;
    Ok(request)
}
fn timeout_bytes_view(
    duration: Duration,
    output: &mut [u8; 9],
) -> Result<&[u8], NativeClientError> {
    let choices = [
        (duration.as_nanos(), b'n'),
        (duration.as_micros(), b'u'),
        (duration.as_millis(), b'm'),
        (duration.as_secs() as u128, b'S'),
        ((duration.as_secs() / 60) as u128, b'M'),
        ((duration.as_secs() / 3600) as u128, b'H'),
    ];
    let (mut value, unit) = choices
        .into_iter()
        .find(|(value, _)| *value <= 99_999_999)
        .ok_or(NativeClientError::InvalidInput)?;
    output[8] = unit;
    let mut position = 8;
    loop {
        position -= 1;
        output[position] = b'0' + (value % 10) as u8;
        value /= 10;
        if value == 0 {
            break;
        }
    }
    Ok(&output[position..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::{
        Bytes,
        native_funding::{
            AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, RequestedLayout,
        },
    };
    use http_body::Body as _;
    use std::{
        alloc::Layout,
        pin::Pin,
        sync::{
            Arc,
            atomic::{AtomicBool, AtomicUsize, Ordering},
        },
        task::{Context, Poll, Waker},
    };
    #[derive(Default)]
    struct Current {
        live: AtomicUsize,
        calls: AtomicUsize,
        deny: AtomicBool,
    }
    struct Owner {
        current: Arc<Current>,
        live: usize,
    }
    #[inline(never)]
    #[allow(clippy::boxed_local)]
    fn unbox<T>(value: Box<T>) -> T {
        *value
    }
    unsafe impl AllocationOwner for Owner {
        fn destroy(self: Box<Self>) {
            let owner = unbox(self);
            owner.current.live.fetch_sub(owner.live, Ordering::SeqCst);
        }
    }
    // Fixture only. Neither this payer nor a header/body test qualifies an
    // original current, source, transport/receiver or complete physical scope.
    unsafe impl AllocationScope for Current {
        fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
            Err(Error::ScopeMismatch)
        }
        fn reserve_request(
            self: Arc<Self>,
            request: AllocationRequest<'_>,
        ) -> Result<Charge, Error> {
            request.total_ipc_bytes()?;
            assert!(
                bytes::native_funding::matches_bytes_layouts(request.actual)
                    || http::native_funding::matches_header_map_layouts(request.actual)
            );
            self.calls.fetch_add(1, Ordering::SeqCst);
            if self.deny.load(Ordering::SeqCst) {
                return Err(Error::Refused);
            }
            let live = request
                .actual
                .iter()
                .try_fold(Layout::new::<Owner>().size(), |sum, value| {
                    sum.checked_add(value.layout.size()).ok_or(Error::Capacity)
                })?;
            self.live.fetch_add(live, Ordering::SeqCst);
            Ok(unsafe {
                Charge::from_prepaid_owner(Box::new(Owner {
                    current: self,
                    live,
                }))
            })
        }
    }
    #[test]
    fn native_wire_body_is_exact_original_protobuf_with_paid_prefix_and_alias_retention() {
        let waker = Waker::noop();
        let current = Arc::new(Current::default());
        let source = unsafe { ScopeRef::from_prepaid_scope(current.clone()) };
        let encoded = b"\x0a\x03raw\x12\x02\x00\xff";
        let request = prepare(
            encoded,
            PathAndQuery::from_static("/existing.Service/Call"),
            Duration::from_millis(123),
            &source,
        )
        .unwrap();
        request.headers().validate_native_scope(&source).unwrap();
        assert_eq!(request.headers()[TE], "trailers");
        assert_eq!(request.headers()[CONTENT_TYPE], "application/grpc");
        assert_eq!(request.headers()["grpc-timeout"], "123000u");
        assert!(request.extensions().is_empty());
        let (parts, mut body) = request.into_parts();
        assert!(!body.is_end_stream());
        assert!(body.size_hint().exact().is_none());
        let mut cx = Context::from_waker(waker);
        let frame = match Pin::new(&mut body).poll_frame(&mut cx) {
            Poll::Ready(Some(Ok(frame))) => frame,
            other => panic!("unexpected native body frame: {other:?}"),
        };
        let wire: Bytes = frame.into_data().unwrap();
        assert_eq!(wire[0], 0);
        assert_eq!(
            u32::from_be_bytes(wire[1..5].try_into().unwrap()) as usize,
            encoded.len()
        );
        assert_eq!(&wire[5..], encoded);
        assert!(body.is_end_stream());
        drop(parts);
        drop(body);
        assert!(current.live.load(Ordering::SeqCst) > 0);
        drop(wire);
        assert_eq!(current.live.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn invalid_timeout_and_funding_refuse_without_status_or_partial_payload_owners() {
        let current = Arc::new(Current::default());
        let source = unsafe { ScopeRef::from_prepaid_scope(current.clone()) };
        assert!(matches!(
            prepare(
                b"body",
                PathAndQuery::from_static("/same/Call"),
                Duration::MAX,
                &source
            ),
            Err(NativeClientError::InvalidInput)
        ));
        assert_eq!(current.calls.load(Ordering::SeqCst), 0);
        current.deny.store(true, Ordering::SeqCst);
        assert!(matches!(
            prepare(
                b"body",
                PathAndQuery::from_static("/same/Call"),
                Duration::from_secs(1),
                &source
            ),
            Err(NativeClientError::Funding)
        ));
        assert_eq!(current.calls.load(Ordering::SeqCst), 1);
        assert_eq!(current.live.load(Ordering::SeqCst), 0);
    }
    #[test]
    fn native_timeout_matches_existing_units_and_exact_eight_digit_rule() {
        for (duration, expected) in [
            (Duration::ZERO, "0n"),
            (Duration::from_nanos(99_999_999), "99999999n"),
            (Duration::from_nanos(100_000_000), "100000u"),
            (Duration::from_secs(1), "1000000u"),
            (Duration::from_secs(100_000_000), "1666666M"),
        ] {
            let mut bytes = [0u8; 9];
            assert_eq!(
                timeout_bytes_view(duration, &mut bytes).unwrap(),
                expected.as_bytes()
            );
        }
    }
}
