//! Source-private gRPC/raw framing for the SAME existing RunJobs response.
//! Native payloads remain closed until canonical prelude binding and exact paid
//! decoding are installed; the small producer package cannot activate half ABI.
use super::WorkerConnectionError as E;
use super::native_job_event::{NativeJobEventQuote, NativeOwnedEvent, PaidRawBody};
use bytes::{Buf, Bytes};
use prisena_format_plugin_contract::native_job_event_decode;
use prisena_format_plugin_contract::{
    grpc_wire::JobEvent,
    native_job_event_prelude::{RAW_PREFIX_BYTES, RawClass, RawPrefix},
};
use prost::Message;
use std::{future::poll_fn, pin::Pin};
use tonic::codegen::Body;
pub(super) enum IncomingEvent {
    Ordinary(JobEvent),
    Native {
        prepared: u64,
        event: NativeOwnedEvent,
    },
}
pub(super) trait ResponseReader: Send + 'static {
    fn next_event(
        &mut self,
        channel: &super::job_channel::JobChannel,
    ) -> impl std::future::Future<Output = Result<Option<IncomingEvent>, E>>;
}
impl ResponseReader for tonic::Streaming<JobEvent> {
    async fn next_event(
        &mut self,
        _: &super::job_channel::JobChannel,
    ) -> Result<Option<IncomingEvent>, E> {
        self.message()
            .await
            .map(|event| event.map(IncomingEvent::Ordinary))
            .map_err(|_| E::WorkerLost)
    }
}
impl ResponseReader for RawResponse {
    async fn next_event(
        &mut self,
        channel: &super::job_channel::JobChannel,
    ) -> Result<Option<IncomingEvent>, E> {
        self.message(channel).await.map(Some)
    }
}
pub(super) struct RawResponse {
    incoming: tonic::transport::channel::NativeRunJobsResponseBody,
    current: Bytes,
    next_ordinal: u64,
    actual_stream: u32,
}
impl RawResponse {
    pub(super) fn new(
        incoming: tonic::transport::channel::NativeRunJobsResponseBody,
        actual_stream: u32,
    ) -> Self {
        Self {
            incoming,
            current: Bytes::new(),
            next_ordinal: 1,
            actual_stream,
        }
    }
    async fn exact(&mut self, out: &mut [u8]) -> Result<(), E> {
        let mut filled = 0;
        while filled != out.len() {
            if self.current.is_empty() {
                let frame = poll_fn(|cx| Pin::new(&mut self.incoming).poll_frame(cx))
                    .await
                    .ok_or(E::WorkerLost)?
                    .map_err(|_| E::WorkerLost)?;
                self.current = frame.into_data().map_err(|_| E::ProtocolFailure)?;
                if self.current.is_empty() {
                    continue;
                }
            }
            let bytes = self.current.len().min(out.len() - filled);
            out[filled..filled + bytes].copy_from_slice(&self.current[..bytes]);
            self.current.advance(bytes);
            filled += bytes;
        }
        Ok(())
    }
    async fn ensure_data(&mut self) -> Result<(), E> {
        while self.current.is_empty() {
            let frame = poll_fn(|cx| Pin::new(&mut self.incoming).poll_frame(cx))
                .await
                .ok_or(E::WorkerLost)?
                .map_err(|_| E::WorkerLost)?;
            self.current = frame.into_data().map_err(|_| E::ProtocolFailure)?;
        }
        Ok(())
    }
    async fn exact_native(
        &mut self,
        out: &mut [u8],
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<(), E> {
        let mut filled = 0;
        while filled != out.len() {
            self.ensure_data().await?;
            if !self.current.has_only_native_scope(scope) {
                return Err(E::FailedPrecondition);
            }
            let bytes = self.current.len().min(out.len() - filled);
            out[filled..filled + bytes].copy_from_slice(&self.current[..bytes]);
            self.current.advance(bytes);
            filled += bytes;
        }
        Ok(())
    }
    pub(super) async fn message(
        &mut self,
        channel: &super::job_channel::JobChannel,
    ) -> Result<IncomingEvent, E> {
        let mut grpc = [0; 5];
        self.exact(&mut grpc).await?;
        if grpc[0] != 0 {
            return Err(E::ProtocolFailure);
        }
        let length =
            u32::from_be_bytes(grpc[1..].try_into().map_err(|_| E::ProtocolFailure)?) as usize;
        let mut prefix = [0; RAW_PREFIX_BYTES];
        self.exact(&mut prefix).await?;
        let raw = RawPrefix::decode(&prefix).map_err(|_| E::ProtocolFailure)?;
        if raw.channel_ordinal != self.next_ordinal
            || length != RAW_PREFIX_BYTES + raw.body_bytes as usize
        {
            return Err(E::ProtocolFailure);
        }
        self.next_ordinal = self
            .next_ordinal
            .checked_add(1)
            .ok_or(E::CapacityExceeded)?;
        match raw.class {
            RawClass::RegisteredOrdinary => {
                channel.validate_ordinary_response(&raw, &prefix)?;
                let mut body = vec![0; raw.body_bytes as usize];
                self.exact(&mut body).await?;
                let event = JobEvent::decode(body.as_slice()).map_err(|_| E::ProtocolFailure)?;
                channel.validate_raw_event_echo(&raw, &event)?;
                Ok(IncomingEvent::Ordinary(event))
            }
            RawClass::Native => {
                self.ensure_data().await?;
                let mut body: PaidRawBody =
                    channel.begin_native_response(&self.current, self.actual_stream, &raw)?;
                let scope = body.source_scope().clone();
                self.exact_native(body.body_mut(), &scope).await?;
                drop(scope);
                body.verify()?;
                let prepared = body.prepared();
                // Actual original pays the bounded validation work BEFORE the
                // first raw graph walk, independently of decoder heap quoting.
                let validation = channel
                    .reserve_native_response(prepared, &NativeJobEventQuote::validation())?;
                let quote = native_job_event_decode::preflight_selected_job_channel(body.bytes())
                    .map_err(|_| E::ProtocolFailure)?;
                let envelope = channel
                    .reserve_native_response(prepared, &NativeJobEventQuote::owned_envelope())?;
                let mut payment_failure = None;
                let decoded = native_job_event_decode::decode_with_payment(quote, |quote| {
                    channel
                        .reserve_native_response(prepared, &NativeJobEventQuote::decoded(quote))
                        .map_err(|error| {
                            payment_failure = Some(error);
                            prisena_format_plugin_contract::native_protobuf_view::Error::Bound
                        })
                })
                .map_err(|_| payment_failure.unwrap_or(E::ProtocolFailure))?;
                body.validate_event(decoded.event())?;
                let route = channel.native_alias_route(prepared)?;
                let stamp =
                    super::native_job_event::NativeSnapshotStamp::from_verified_raw(prepared, &raw);
                let event = NativeOwnedEvent::new(decoded, envelope, route, stamp);
                drop(validation);
                drop(body); // physical raw Box/Vec before original raw credit
                Ok(IncomingEvent::Native { prepared, event })
            }
        }
    }
}
