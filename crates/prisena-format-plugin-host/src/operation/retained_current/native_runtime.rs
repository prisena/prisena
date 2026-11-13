//! Same three actual retained caller futures, with original-paid native Parker
//! and the separately persistent SAME runtime seed. No task or runtime added.
use super::*;
use bytes::{
    Bytes,
    native_funding::{IpcCharge, RequestedLayout, SourceAllocationRequest, SourceOperation},
};
use std::{future::Future, time::Duration};
type Stream =
    tonic::client::NativeEncodedStreaming<super::super::native_encoded_chunk::CurrentDecoder>;
type BulkGuard<'a> = std::sync::MutexGuard<
    'a,
    prisena_format_plugin_contract::grpc_wire::bulk_lane_client::BulkLaneClient<
        tonic::transport::Channel,
    >,
>;
pub(super) struct ReserveWork {
    pub channel: tonic::transport::Channel,
    pub request: tonic::transport::channel::NativeCurrentStreamRequest,
    pub timeout: Duration,
}
pub(super) struct ExchangeWork<'a> {
    pub client: tonic::client::Grpc<tonic::transport::channel::NativeReservedChannel>,
    pub encoded: &'a [u8],
    pub decoder: super::super::native_encoded_chunk::CurrentDecoder,
    pub timeout: Duration,
    pub path: &'static str,
    pub headers: tonic::transport::channel::NativeCurrentHeadersDispatched,
    pub gate: BulkGuard<'a>,
}
pub(super) struct ReadWork<'a> {
    pub stream: &'a mut Stream,
    pub timeout: Duration,
}
pub(super) async fn reserve(
    work: Option<ReserveWork>,
) -> Result<tonic::transport::channel::NativeCurrentStreamReservation> {
    let mut work = work.ok_or(E::FailedPrecondition)?;
    tokio::time::timeout(
        work.timeout,
        work.channel
            .reserve_native_current_stream_owned(work.request),
    )
    .await
    .map_err(|_| E::ControlTimeout)?
    .map_err(|_| E::WorkerLost)
}
pub(super) async fn exchange(work: Option<ExchangeWork<'_>>) -> Result<tonic::Response<Stream>> {
    let ExchangeWork {
        mut client,
        encoded,
        decoder,
        timeout,
        path,
        headers,
        gate,
    } = work.ok_or(E::FailedPrecondition)?;
    tokio::time::timeout(timeout, async {
        let sent = async {
            headers.wait().await.map_err(|_| E::WorkerLost)?;
            drop(gate);
            Ok::<_, E>(())
        };
        let response = async {
            client
                .server_streaming_native_encoded(
                    encoded,
                    tonic::codegen::http::uri::PathAndQuery::from_static(path),
                    decoder,
                    timeout,
                )
                .await
                .map_err(|_| E::WorkerLost)
        };
        let (_, response) = tokio::try_join!(sent, response)?;
        Ok::<_, E>(response)
    })
    .await
    .map_err(|_| E::TransferTimeout)?
}
pub(super) async fn read(work: Option<ReadWork<'_>>) -> Result<Option<Bytes>> {
    let work = work.ok_or(E::FailedPrecondition)?;
    tokio::time::timeout(work.timeout, work.stream.message())
        .await
        .map_err(|_| E::TransferTimeout)?
        .map_err(|_| E::WorkerLost)
}
pub(super) fn block<F: Future>(
    connection: &WorkerConnection,
    scope: &bytes::native_funding::ScopeRef,
    future: F,
) -> Result<F::Output> {
    let handle = connection.inner.runtime.handle();
    let proof = super::super::host_native_base::host_native_seed_proof(&connection.inner, handle)?;
    // The only callers below are these exact independently quoted three
    // concrete functions. Current pays its Parker/FBox; seed has its existing
    // persistent original. The short registry proof gate has already returned.
    unsafe { handle.block_on_native(future, scope, &proof) }.map_err(|_| E::CapacityExceeded)
}
fn optional<F: Future>(_: &F) -> Option<RequestedLayout> {
    tokio::native_current_funding::native_block_on_future_box_requested_layout::<F>()
}
/// Exact fixed native Parker family plus optional concrete selected Future Box.
/// These quantities cannot choose a current, runtime or qualified source.
pub fn native_retained_parker_source_requested_layouts()
-> Result<[([RequestedLayout; 4], usize); 3]> {
    let fixed = tokio::native_current_funding::native_parker_requested_layouts()
        .map_err(|_| E::CapacityExceeded)?;
    let extras = [
        optional(&reserve(None)),
        optional(&exchange(None)),
        optional(&read(None)),
    ];
    Ok(extras.map(|extra| {
        (
            [fixed[0], fixed[1], fixed[2], extra.unwrap_or(fixed[2])],
            if extra.is_some() { 4 } else { 3 },
        )
    }))
}
/// Actual original scope selector, separate from generic type/layout equality.
/// Only the explicit native Parker operation and these actual three fixed
/// caller futures can match; foreign/ordinary/IPC-bearing requests refuse.
pub fn matches_native_retained_parker_source_request(source: SourceAllocationRequest<'_>) -> bool {
    if source.operation() != SourceOperation::TokioNativeParker
        || source.request().ipc != IpcCharge::Control
    {
        return false;
    }
    let request = source.request();
    native_retained_parker_source_requested_layouts().is_ok_and(|families| {
        families.into_iter().any(|(family, len)| {
            request.actual.len() == len
                && request
                    .actual
                    .iter()
                    .zip(&family[..len])
                    .all(|(a, b)| a.role == b.role && a.layout == b.layout)
        })
    })
}
/// Actual complete caller Future/capture work, separate from optional Boxes.
/// None supplies no physical result; SAME function/type is used with Some.
pub fn native_retained_runtime_working_layouts() -> [Layout; 6] {
    [
        Layout::for_value(&reserve(None)),
        Layout::new::<ReserveWork>(),
        Layout::for_value(&exchange(None)),
        Layout::new::<ExchangeWork<'static>>(),
        Layout::for_value(&read(None)),
        Layout::new::<ReadWork<'static>>(),
    ]
}
