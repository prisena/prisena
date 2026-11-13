//! Source-owned native response on the existing reserved RPC. Concrete decoder
//! and Incoming remain inline; no generic decoder/Body box or ordinary grower.
use crate::{
    Status,
    codec::{DecodeBuf, Decoder},
};
use bytes::{
    Buf, Bytes, BytesMut,
    native_funding::{IpcCharge, IpcSubshare, ScopeRef},
};
use http_body::Body as _;
use std::{
    alloc::Layout,
    pin::Pin,
    task::{Context, Poll, ready},
};

/// Allocation-free native response failure. Actual transport error owners and
/// decoder Status are consumed here, before the original caller backing ends.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativeResponseError {
    /// An actual DATA/header scope belongs to a different current.
    Binding,
    /// The fixed uncompressed gRPC envelope or terminal status is invalid.
    Protocol,
    /// The original refused backing before construction or copy.
    Funding,
    /// The existing Incoming returned its own transport failure.
    Transport,
    /// The selected decoder rejected the complete encoded extent.
    Decode,
}
/// Same affine RPC response and concrete selected decoder. This type contains
/// no task, queue, new current or source qualification. Its complete working
/// layout/header IPC must be prepaid by the original caller before construction.
pub struct NativeEncodedStreaming<D> {
    body: hyper::body::Incoming,
    decoder: D,
    scope: ScopeRef,
    pending: Bytes,
    header: [u8; 5],
    header_len: usize,
    payload: Option<BytesMut>,
    message_len: usize,
    maximum: usize,
    header_status: bool,
    trailers: bool,
    terminal: bool,
}
impl<D> NativeEncodedStreaming<D>
where
    D: Decoder<Error = Status>,
{
    /// Full concrete stream working value and its serialized five-byte header.
    /// No quantity/type is a source qualifier or original payment.
    pub fn requested_working_layout() -> (Layout, usize) {
        (Layout::new::<Self>(), 5)
    }
    pub(super) fn new(
        decoder: D,
        response: http::Response<hyper::body::Incoming>,
        scope: ScopeRef,
        maximum: usize,
    ) -> Result<crate::Response<Self>, NativeResponseError> {
        if maximum == 0 || maximum > u32::MAX as usize {
            return Err(NativeResponseError::Protocol);
        }
        if response.status() != http::StatusCode::OK
            || response
                .headers()
                .get(http::header::CONTENT_TYPE)
                .map(|v| v.as_bytes())
                != Some(b"application/grpc".as_slice())
            || response.headers().contains_key("grpc-encoding")
            || response.headers().validate_native_scope(&scope).is_err()
        {
            return Err(NativeResponseError::Binding);
        }
        let header_status = match response.headers().get("grpc-status") {
            None => false,
            Some(value) if value.as_bytes() == b"0" => true,
            Some(_) => return Err(NativeResponseError::Protocol),
        };
        Ok(crate::Response::from_http(response.map(|body| Self {
            body,
            decoder,
            scope,
            pending: Bytes::new(),
            header: [0; 5],
            header_len: 0,
            payload: None,
            message_len: 0,
            maximum,
            header_status,
            trailers: false,
            terminal: false,
        })))
    }
    /// Receive one complete source-paid uncompressed protobuf extent. A
    /// rejected/foreign chunk is refused before copying any of its bytes.
    pub async fn message(&mut self) -> Result<Option<D::Item>, NativeResponseError> {
        std::future::poll_fn(|cx| self.poll_message(cx)).await
    }
    fn poll_message(
        &mut self,
        cx: &mut Context<'_>,
    ) -> Poll<Result<Option<D::Item>, NativeResponseError>> {
        if self.terminal {
            return Poll::Ready(Ok(None));
        }
        let result = self.poll_active(cx);
        if matches!(result, Poll::Ready(Err(_))) {
            self.terminal = true;
        }
        result
    }
    fn poll_active(
        &mut self,
        cx: &mut Context<'_>,
    ) -> Poll<Result<Option<D::Item>, NativeResponseError>> {
        loop {
            if !self.pending.is_empty() {
                if self.trailers || self.header_status {
                    return Poll::Ready(Err(NativeResponseError::Protocol));
                }
                if self.header_len < 5 {
                    let count = (5 - self.header_len).min(self.pending.len());
                    self.header[self.header_len..self.header_len + count]
                        .copy_from_slice(&self.pending[..count]);
                    self.pending.advance(count);
                    self.header_len += count;
                    if self.header_len < 5 {
                        continue;
                    }
                    if self.header[0] != 0 {
                        return Poll::Ready(Err(NativeResponseError::Protocol));
                    }
                    self.message_len =
                        u32::from_be_bytes(self.header[1..].try_into().expect("fixed grpc header"))
                            as usize;
                    if self.message_len > self.maximum {
                        return Poll::Ready(Err(NativeResponseError::Protocol));
                    }
                    let shares = [IpcSubshare {
                        layout_index: 0,
                        bytes: self.message_len,
                    }];
                    self.payload = Some(
                        BytesMut::try_with_native_capacity_request(
                            self.message_len,
                            &self.scope,
                            IpcCharge::Subshares(&shares),
                        )
                        .map_err(|_| NativeResponseError::Funding)?,
                    );
                }
                let payload = self.payload.as_mut().ok_or(NativeResponseError::Protocol)?;
                let count = (self.message_len - payload.len()).min(self.pending.len());
                payload.extend_from_slice(&self.pending[..count]);
                self.pending.advance(count);
            }
            if self.header_len == 5
                && self
                    .payload
                    .as_ref()
                    .is_some_and(|b| b.len() == self.message_len)
            {
                let mut payload = self.payload.take().ok_or(NativeResponseError::Protocol)?;
                let mut input = DecodeBuf::new(&mut payload, self.message_len);
                // Decoder is the actual selected caller-owned value, not a
                // generic type minting payment. Any Status is consumed before
                // this scalar error returns to the original-backed caller.
                let item = self.decoder.decode(&mut input).map_err(|status| {
                    drop(status);
                    NativeResponseError::Decode
                })?;
                if input.has_remaining() {
                    return Poll::Ready(Err(NativeResponseError::Protocol));
                }
                self.header_len = 0;
                self.message_len = 0;
                if item.is_some() {
                    return Poll::Ready(Ok(item));
                }
                continue;
            }
            match ready!(Pin::new(&mut self.body).poll_frame(cx)) {
                Some(Ok(frame)) => match frame.into_data() {
                    Ok(bytes) => {
                        if !bytes.has_only_native_scope(&self.scope) {
                            return Poll::Ready(Err(NativeResponseError::Binding));
                        }
                        self.pending = bytes;
                    }
                    Err(frame) => {
                        let trailers = frame
                            .into_trailers()
                            .map_err(|_| NativeResponseError::Protocol)?;
                        if self.trailers
                            || self.header_status
                            || self.header_len != 0
                            || trailers.validate_native_scope(&self.scope).is_err()
                            || trailers.get("grpc-status").map(|v| v.as_bytes())
                                != Some(b"0".as_slice())
                        {
                            return Poll::Ready(Err(NativeResponseError::Protocol));
                        }
                        self.trailers = true;
                    }
                },
                Some(Err(error)) => {
                    drop(error);
                    return Poll::Ready(Err(NativeResponseError::Transport));
                }
                None => {
                    self.terminal = true;
                    if self.header_len != 0
                        || self.payload.is_some()
                        || !self.pending.is_empty()
                        || !(self.header_status || self.trailers)
                    {
                        return Poll::Ready(Err(NativeResponseError::Protocol));
                    }
                    return Poll::Ready(Ok(None));
                }
            }
        }
    }
}

impl<D> std::fmt::Debug for NativeEncodedStreaming<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeEncodedStreaming")
            .field("maximum", &self.maximum)
            .field("header_len", &self.header_len)
            .field("terminal", &self.terminal)
            .finish_non_exhaustive()
    }
}
