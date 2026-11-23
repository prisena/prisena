//! Charge application-visible HTTP messages and estimate framing costs.
//! The stock HTTP client handles interim responses and framing under the
//! request deadline.

use reqwest::header::HeaderMap;
use reqwest::{Request, Response};

use crate::{ByteAllowance, IoContext, LimitAxis, StorageFailure};

use super::listing::MAX_LIST_BODY_BYTES;

// An interrupted exchange can have unread data even though no chunk reached
// the layer. Charge a fixed estimate sized to a default HTTP/1 read buffer.
const HTTP_READ_AHEAD_BYTES: u64 = 512 * 1024;
// Reqwest decodes chunk framing. Estimate extensions, trailers and per-frame
// formatting from the response mode and each exposed body frame.
const CHUNK_CONTROL_ESTIMATE_BYTES: u64 = HTTP_READ_AHEAD_BYTES + 16 * 1024;
const CHUNK_FRAME_ESTIMATE_BYTES: u64 = 24;

pub(super) enum ResponseBody {
    Head,
    List,
    Range(u32),
}

pub(super) struct HttpWire {
    visible: ByteAllowance,
    read_ahead: ByteAllowance,
    outbound: u64,
    unsettled: bool,
}

impl HttpWire {
    pub(super) fn reserve(
        io: &IoContext,
        request: &Request,
        body: ResponseBody,
    ) -> Result<Self, StorageFailure> {
        let outbound = request_head(request);
        let body_ceiling = match body {
            ResponseBody::Head => 0,
            ResponseBody::List => MAX_LIST_BODY_BYTES as u64 + CHUNK_CONTROL_ESTIMATE_BYTES,
            ResponseBody::Range(length) => u64::from(length),
        };
        Ok(Self {
            visible: io.wire_io(outbound + HTTP_READ_AHEAD_BYTES + body_ceiling)?,
            read_ahead: io.wire_io(HTTP_READ_AHEAD_BYTES)?,
            outbound,
            unsettled: false,
        })
    }

    pub(super) fn dispatched(&mut self) -> Result<(), StorageFailure> {
        self.visible.consumed(self.outbound)?;
        self.unsettled = true;
        Ok(())
    }

    pub(super) fn received_head(&mut self, response: &Response) -> Result<(), StorageFailure> {
        let reason = response.status().canonical_reason().unwrap_or_default();
        let overhead = b"HTTP/1.1 000 \r\n\r\n".len() + reason.len();
        let bytes = overhead as u64 + header_fields(response.headers());
        if bytes > HTTP_READ_AHEAD_BYTES {
            self.charge(bytes)?;
            return Err(StorageFailure::Limit(LimitAxis::ProtocolInput));
        }
        self.charge(bytes)
    }

    pub(super) fn start_chunked(&mut self) -> Result<(), StorageFailure> {
        self.charge(CHUNK_CONTROL_ESTIMATE_BYTES)
    }

    pub(super) fn received_body(
        &mut self,
        bytes: usize,
        chunked: bool,
    ) -> Result<(), StorageFailure> {
        let framing = if chunked && bytes != 0 {
            CHUNK_FRAME_ESTIMATE_BYTES
        } else {
            0
        };
        self.charge(bytes as u64 + framing)
    }

    fn charge(&mut self, bytes: u64) -> Result<(), StorageFailure> {
        let visible = self.visible.remaining().min(bytes);
        self.visible.consumed(visible)?;
        if visible < bytes {
            let read_ahead = self.read_ahead.remaining().min(bytes - visible);
            self.read_ahead.consumed(read_ahead)?;
            return Err(StorageFailure::Limit(LimitAxis::WireBytes));
        }
        Ok(())
    }

    pub(super) fn settle(&mut self) {
        self.unsettled = false;
    }
}

impl Drop for HttpWire {
    fn drop(&mut self) {
        if self.unsettled {
            let _ = self.read_ahead.consumed(self.read_ahead.remaining());
        }
    }
}

fn request_head(request: &Request) -> u64 {
    let target =
        request.url().path().len() + request.url().query().map_or(0, |query| 1 + query.len());
    let overhead = b"  HTTP/1.1\r\n\r\n".len();
    (request.method().as_str().len() + target + overhead) as u64 + header_fields(request.headers())
}

fn header_fields(headers: &HeaderMap) -> u64 {
    headers
        .iter()
        .map(|(name, value)| {
            (name.as_str().len() + b": \r\n".len() + value.as_bytes().len()) as u64
        })
        .sum()
}
