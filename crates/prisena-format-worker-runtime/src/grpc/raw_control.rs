//! Actual same RunJobs structural source. No EventState/Node/Runtime/Channel
//! is reachable from this data-only payer; every body keeps its own original.
use super::{
    SharedState,
    job_channel::{self, ChannelEvent},
};
use crate::{HdfsBootstrapLoan, HdfsBootstrapScope, HdfsExecutionHandle};
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, IpcCharge, RequestedLayout,
    ScopeRef, SourceAllocationRequest, SourceOperation,
};
use std::{alloc::Layout, future::Future, mem::ManuallyDrop, sync::Arc};
pub(super) const RESPONSE_MODE_HEADER: &str =
    tonic::transport::server::NativeConnectionOrigin::raw_response_metadata_mode_name();
const RESPONSE_HEADERS: [(&str, &str); 2] =
    tonic::transport::server::NativeConnectionOrigin::raw_response_metadata_fields();
fn header_error(error: tonic::codegen::http::native_funding::Error) -> Error {
    match error {
        tonic::codegen::http::native_funding::Error::Funding(error) => error,
        tonic::codegen::http::native_funding::Error::Capacity => Error::Capacity,
        _ => Error::ScopeMismatch,
    }
}
pub(crate) fn response_header_map_layouts() -> Result<[RequestedLayout; 4], Error> {
    tonic::codegen::http::HeaderMap::<tonic::codegen::http::HeaderValue>::native_capacity_requested_layouts(2, 0)
        .map_err(header_error)
}
pub(crate) fn response_header_name_layouts() -> Result<[RequestedLayout; 3], Error> {
    bytes::BytesMut::native_capacity_requested_layouts(RESPONSE_MODE_HEADER.len())
}
pub(crate) fn response_header_encoded_capacities() -> Result<[usize; 2], Error> {
    let header_list = RESPONSE_HEADERS
        .into_iter()
        .chain([(":status", "200")])
        .try_fold(0usize, |n, (name, value)| {
            n.checked_add(name.len())
                .and_then(|n| n.checked_add(value.len()))
                .and_then(|n| n.checked_add(32))
                .ok_or(Error::Capacity)
        })?;
    let wire = tonic::transport::server::NativeConnectionOrigin::native_write_source_capacities(
        header_list,
    )?[2];
    Ok([wire, wire.checked_sub(9).ok_or(Error::Capacity)?])
}
pub(crate) fn response_header_ipc_bytes() -> Result<usize, Error> {
    response_header_encoded_capacities()?
        .into_iter()
        .try_fold(0usize, |n, bytes| {
            n.checked_add(bytes).ok_or(Error::Capacity)
        })
}
fn response_header_source_matches(operation: SourceOperation, actual: &[RequestedLayout]) -> bool {
    match operation {
        SourceOperation::H2SendFrame => same(
            actual,
            &tonic::transport::server::native_raw_body_send_frame_requested_layouts(),
        ),
        SourceOperation::H2EncoderContinuation => same(
            actual,
            &tonic::transport::server::native_raw_body_encoder_requested_layouts()[1..2],
        ),
        _ => false,
    }
}
/// Exact fixed response constructor quantities only. The actual registered
/// RunJobs/process source independently supplies original and source eligibility.
pub(crate) fn process_response_header_request_matches(request: AllocationRequest<'_>) -> bool {
    match request.ipc {
        IpcCharge::Control => {
            response_header_map_layouts().is_ok_and(|layouts| same(request.actual, &layouts))
                || response_header_name_layouts()
                    .is_ok_and(|layouts| same(request.actual, &layouts))
        }
        IpcCharge::Subshares(shares) => {
            shares.len() == 1
                && shares[0].layout_index == 0
                && response_header_encoded_capacities().is_ok_and(|capacities| {
                    capacities.into_iter().any(|capacity| {
                        shares[0].bytes == capacity
                            && bytes::BytesMut::native_capacity_requested_layouts(capacity)
                                .is_ok_and(|layouts| same(request.actual, &layouts))
                    })
                })
        }
    }
}

type Event = Result<ChannelEvent, tonic::Status>;
type Sender = tokio::sync::mpsc::Sender<Event>;
struct State {
    bank: HdfsBootstrapScope,
    original: HdfsExecutionHandle,
    construction: ManuallyDrop<Option<HdfsBootstrapLoan>>,
}
/// Strong-only typed finalizer; each erased source alias has a paired typed
/// charge owner. Tokio drops erased Scope FIRST and this typed charge LAST.
pub(super) struct RawControl(
    Option<Arc<State>>,
    Option<crate::projection_memory::ProcessSourceFunding>,
);
/// Affine custody of the actual fixed control source backing. Production uses
/// the existing beforeSpawn Shared original; financial probes retain their own
/// bootstrap and cannot select a production source.
pub(super) struct RawControlLoan {
    process: Option<crate::projection_memory::connection_base::NativeConnectionBaseLoan>,
    bootstrap: Option<HdfsBootstrapLoan>,
}
#[cfg(test)]
impl From<HdfsBootstrapLoan> for RawControlLoan {
    fn from(payment: HdfsBootstrapLoan) -> Self {
        Self {
            process: None,
            bootstrap: Some(payment),
        }
    }
}
impl Drop for RawControlLoan {
    fn drop(&mut self) {
        drop(self.process.take());
        drop(self.bootstrap.take());
    }
}
impl Clone for RawControl {
    fn clone(&self) -> Self {
        Self(self.0.clone(), self.1.clone())
    }
}
impl Drop for RawControl {
    fn drop(&mut self) {
        let Some(state) = self.0.take().and_then(Arc::into_inner) else {
            return;
        };
        let State {
            bank,
            original,
            construction,
        } = state;
        if std::thread::panicking() {
            original.poison_account();
            std::mem::forget(ManuallyDrop::into_inner(construction));
            std::mem::forget(bank);
            drop(original);
            return;
        }
        drop(original);
        drop(bank);
        #[cfg(test)]
        tests::scope_credit();
        drop(ManuallyDrop::into_inner(construction));
    }
}
#[cfg(test)]
pub(crate) mod tests;

struct Owner {
    scope: RawControl,
    #[cfg(test)]
    operation: Option<SourceOperation>,
    payment: ManuallyDrop<Option<HdfsBootstrapLoan>>,
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox(value: Box<Owner>) -> Owner {
    *value
}
struct OwnerFault(crate::HdfsExecutionHandle);
impl Drop for OwnerFault {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.poison_account();
        }
    }
}
unsafe impl AllocationOwner for Owner {
    fn destroy(self: Box<Self>) {
        let _fault = OwnerFault(
            self.scope
                .0
                .as_ref()
                .expect("actual raw source")
                .original
                .clone(),
        );
        let mut owner = unbox(self);
        #[cfg(test)]
        if let Some(operation) = owner.operation {
            tests::source_credit(operation);
        }
        drop(owner.scope);
        drop(unsafe { ManuallyDrop::take(&mut owner.payment) });
    }
}
fn same(actual: &[RequestedLayout], expected: &[RequestedLayout]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| a.role == b.role && a.layout == b.layout)
}
pub(super) fn serve_task_layouts() -> [tokio::native_current_funding::NativeUnitTaskLayouts; 2] {
    fn quoted<F, M>(_: M) -> [tokio::native_current_funding::NativeUnitTaskLayouts; 2]
    where
        F: Future<Output = ()> + Send + 'static,
        M: FnOnce(
            Arc<SharedState>,
            u64,
            hyper::body::Incoming,
            Sender,
            RawControl,
            RawControlLoan,
        ) -> F,
    {
        [
            tokio::native_current_funding::unit_task_requested_layouts::<F>(),
            tokio::native_current_funding::unit_task_multi_thread_requested_layouts::<F>(),
        ]
    }
    quoted(job_channel::serve_raw)
}

fn serve_future_working_layout() -> Layout {
    fn quoted<F, M>(_: M) -> Layout
    where
        F: Future<Output = ()> + Send + 'static,
        M: FnOnce(
            Arc<SharedState>,
            u64,
            hyper::body::Incoming,
            Sender,
            RawControl,
            RawControlLoan,
        ) -> F,
    {
        Layout::new::<F>()
    }
    quoted(job_channel::serve_raw)
}

fn selected(source: SourceAllocationRequest<'_>) -> Result<bool, Error> {
    let request = source.request();
    if request.ipc != IpcCharge::Control {
        return Ok(false);
    }
    Ok(match source.operation() {
        SourceOperation::TokioUnitTask => serve_task_layouts().into_iter().any(|quote| {
            let actual = [
                quote.cell,
                quote.invoice,
                quote.future_box.unwrap_or(quote.invoice),
            ];
            same(
                request.actual,
                &actual[..if quote.future_box.is_some() { 3 } else { 2 }],
            )
        }),
        SourceOperation::TokioMpscChannel => same(
            request.actual,
            &tokio::sync::mpsc::native_bounded_source_requested_layouts::<Event>()?[0],
        ),
        SourceOperation::TokioMpscBlock => same(
            request.actual,
            &tokio::sync::mpsc::native_bounded_source_requested_layouts::<Event>()?[1],
        ),
        _ => response_header_source_matches(source.operation(), request.actual),
    })
}
unsafe impl AllocationScope for State {
    fn mark_source_fault(&self) -> Result<(), Error> {
        self.original.poison_account();
        Ok(())
    }
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        if !process_response_header_request_matches(request) {
            return Err(Error::ScopeMismatch);
        }
        let bytes = request
            .actual
            .iter()
            .try_fold(Layout::new::<Owner>().size(), |n, part| {
                n.checked_add(part.layout.size()).ok_or(Error::Capacity)
            })?;
        let align = request
            .actual
            .iter()
            .fold(Layout::new::<Owner>().align(), |n, part| {
                n.max(part.layout.align())
            });
        let payment = self
            .bank
            .reserve(
                Layout::from_size_align(bytes, align).map_err(|_| Error::Capacity)?,
                request.total_ipc_bytes()?,
            )
            .map_err(|_| Error::Refused)?;
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(Owner {
                scope: RawControl(Some(self), None),
                #[cfg(test)]
                operation: None,
                payment: ManuallyDrop::new(Some(payment)),
            }))
        })
    }
    fn reserve_source_request(
        self: Arc<Self>,
        source: SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        if source.operation() == SourceOperation::TokioUnitTask {
            self.original.check_current().map_err(|_| Error::Refused)?;
        }
        if !selected(source)? {
            return Err(Error::ScopeMismatch);
        }
        let request = source.request();
        let live = request
            .actual
            .iter()
            .try_fold(Layout::new::<Owner>().size(), |n, p| {
                n.checked_add(p.layout.size())
            })
            .ok_or(Error::Capacity)?;
        let align = request
            .actual
            .iter()
            .fold(Layout::new::<Owner>().align(), |n, p| {
                n.max(p.layout.align())
            });
        // SAME already approved finite structural future escrow. Original A's
        // cancellation cannot steal B's bytes or mint a new event/body loan.
        let payment = self
            .bank
            .reserve(
                Layout::from_size_align(live, align).map_err(|_| Error::Capacity)?,
                0,
            )
            .map_err(|_| Error::Refused)?;
        #[cfg(test)]
        tests::source_reserved(source.operation());
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(Owner {
                scope: RawControl(Some(self), None),
                #[cfg(test)]
                operation: Some(source.operation()),
                payment: ManuallyDrop::new(Some(payment)),
            }))
        })
    }
}
impl RawControl {
    #[cfg(test)]
    fn arc_layout() -> Result<Layout, Error> {
        Layout::new::<[usize; 2]>()
            .extend(Layout::new::<State>())
            .map(|p| p.0.pad_to_align())
            .map_err(|_| Error::Capacity)
    }

    /// Only this fixed queue/task/body/Reader structural subset. The complete
    /// pre-144 factory must additionally fund transport/runtime/metadata source
    /// families; this quantity cannot satisfy Source8 or enable the factory.
    #[cfg(test)]
    pub(super) fn required_bootstrap() -> Result<
        prisena_format_plugin_contract::reader_open_requirements::BootstrapRequirements,
        Error,
    > {
        let queue = tokio::sync::mpsc::native_bounded_source_requested_layouts::<Event>()?;
        let task = serve_task_layouts()[1]; // actual existing Worker multi-thread source
        let mut live = Self::arc_layout()?.size();
        for family in [queue[0], queue[1], queue[1]] {
            live = live
                .checked_add(Layout::new::<Owner>().size())
                .ok_or(Error::Capacity)?;
            for part in family {
                live = live
                    .checked_add(part.layout.size())
                    .ok_or(Error::Capacity)?;
            }
        }
        for part in [task.cell, task.invoice] {
            live = live
                .checked_add(part.layout.size())
                .ok_or(Error::Capacity)?;
        }
        if let Some(part) = task.future_box {
            live = live
                .checked_add(part.layout.size())
                .ok_or(Error::Capacity)?;
        }
        live = live
            .checked_add(Layout::new::<Owner>().size())
            .ok_or(Error::Capacity)?;
        for layout in
            tokio::sync::mpsc::native_bounded_source_constructor_working_layouts::<Event>()
                .into_iter()
                .chain([
                    serve_future_working_layout(),
                    super::raw_request::RawRequestReader::requested_layout(),
                    super::raw_response::RawEventsBody::requested_layout(),
                    super::raw_response::RawEventsBody::requested_layout(),
                    Layout::new::<State>(),
                ])
        {
            live = live.checked_add(layout.size()).ok_or(Error::Capacity)?;
        }
        for family in [
            response_header_map_layouts()?.as_slice(),
            response_header_name_layouts()?.as_slice(),
        ] {
            live = live
                .checked_add(Layout::new::<Owner>().size())
                .ok_or(Error::Capacity)?;
            for part in family {
                live = live
                    .checked_add(part.layout.size())
                    .ok_or(Error::Capacity)?;
            }
        }
        for capacity in response_header_encoded_capacities()? {
            live = live
                .checked_add(Layout::new::<Owner>().size())
                .ok_or(Error::Capacity)?;
            for part in bytes::BytesMut::native_capacity_requested_layouts(capacity)? {
                live = live
                    .checked_add(part.layout.size())
                    .ok_or(Error::Capacity)?;
            }
        }
        for family in [
            tonic::transport::server::native_raw_body_send_frame_requested_layouts().as_slice(),
            &tonic::transport::server::native_raw_body_encoder_requested_layouts()[1..2],
        ] {
            live = live
                .checked_add(Layout::new::<Owner>().size())
                .ok_or(Error::Capacity)?;
            for part in family {
                live = live
                    .checked_add(part.layout.size())
                    .ok_or(Error::Capacity)?;
            }
        }
        Ok(
            prisena_format_plugin_contract::reader_open_requirements::BootstrapRequirements {
                live_bytes: live,
                ipc_bytes: response_header_ipc_bytes()?
                    + 5
                    + prisena_format_plugin_contract::native_job_request_prefix::PREFIX_BYTES,
            },
        )
    }

    #[cfg(test)]
    pub(super) fn new(
        bank: HdfsBootstrapScope,
        original: HdfsExecutionHandle,
    ) -> Result<Self, Error> {
        original.check_current().map_err(|_| Error::Refused)?;
        let required = Self::required_bootstrap()?;
        let admitted = original
            .profile()
            .map_err(|_| Error::ScopeMismatch)?
            .bootstrap;
        if admitted.live_bytes < required.live_bytes || admitted.ipc_bytes < required.ipc_bytes {
            return Err(Error::Refused);
        }
        if !bank.belongs_to_original(&original) {
            return Err(Error::ScopeMismatch);
        }
        let construction = bank
            .reserve(Self::arc_layout()?, 0)
            .map_err(|_| Error::Refused)?;
        let working = bank
            .reserve(Layout::new::<State>(), 0)
            .map_err(|_| Error::Refused)?;
        let scope = Self(
            Some(Arc::new(State {
                bank,
                original,
                construction: ManuallyDrop::new(Some(construction)),
            })),
            None,
        );
        drop(working);
        #[cfg(test)]
        tests::scope_created(&scope);
        Ok(scope)
    }
    pub(super) fn from_process(source: crate::projection_memory::ProcessSourceFunding) -> Self {
        Self(None, Some(source))
    }
    #[cfg(test)]
    pub(in crate::grpc) fn is_same_fixture_original(&self, expected: &HdfsExecutionHandle) -> bool {
        self.0.as_ref().is_some_and(|state| {
            state.original.is_same_original(expected)
                && state.bank.belongs_to_original(expected)
                && state.original.check_current().is_ok()
        })
    }
    pub(super) fn response_headers(&self) -> Result<tonic::codegen::http::HeaderMap, Error> {
        use tonic::codegen::http;
        let scope = self.source();
        let mut headers =
            http::HeaderMap::try_with_native_capacity(2, 0, &scope).map_err(header_error)?;
        for (name, value) in RESPONSE_HEADERS {
            let name = http::HeaderName::try_from_native_bytes_request(
                name.as_bytes(),
                &scope,
                IpcCharge::Control,
            )
            .map_err(header_error)?;
            headers
                .try_insert_native(name, http::HeaderValue::from_static(value), &scope)
                .map_err(header_error)?;
        }
        Ok(headers)
    }
    pub(super) fn source(&self) -> ScopeRef {
        if let Some(process) = &self.1 {
            return process.scope();
        }
        unsafe {
            ScopeRef::from_prepaid_scope(self.0.as_ref().expect("actual raw control").clone())
        }
    }
    fn fixed_control(&self, layout: Layout, ipc: usize) -> Result<RawControlLoan, Error> {
        if let Some(process) = &self.1 {
            // Actual immutable fixed source getter above, not an incoming Role,
            // subtotal or caller-provided arbitrary allocation authority.
            let payment = if ipc == raw_reader_control_ipc_bytes() {
                if layout != super::raw_request::RawRequestReader::requested_layout() {
                    return Err(Error::ScopeMismatch);
                }
                unsafe { process.base().reserve_raw_reader_control() }
            } else {
                if ipc != 0 {
                    return Err(Error::ScopeMismatch);
                }
                unsafe {
                    process.base().reserve_structural(
                        crate::projection_memory::connection_base::BaseSubowner::Shared,
                        layout,
                    )
                }
            }
            .map_err(|_| Error::Refused)?;
            return Ok(RawControlLoan {
                process: Some(payment),
                bootstrap: None,
            });
        }
        #[cfg(test)]
        {
            let payment = self
                .0
                .as_ref()
                .ok_or(Error::ScopeMismatch)?
                .bank
                .reserve(layout, ipc)
                .map_err(|_| Error::Refused)?;
            Ok(RawControlLoan {
                process: None,
                bootstrap: Some(payment),
            })
        }
        #[cfg(not(test))]
        {
            let _ = ipc;
            Err(Error::ScopeMismatch)
        }
    }
    pub(super) fn reader_control(&self) -> Result<RawControlLoan, Error> {
        self.fixed_control(
            super::raw_request::RawRequestReader::requested_layout(),
            5 + prisena_format_plugin_contract::native_job_request_prefix::PREFIX_BYTES,
        )
    }
    pub(super) fn body_control(&self) -> Result<RawBodyPayment, Error> {
        let payment =
            self.fixed_control(super::raw_response::RawEventsBody::requested_layout(), 0)?;
        Ok(RawBodyPayment {
            scope: ManuallyDrop::new(self.clone()),
            payment: ManuallyDrop::new(Some(payment)),
        })
    }
    pub(super) fn constructor_work(&self) -> Result<RawControlLoan, Error> {
        let layouts =
            tokio::sync::mpsc::native_bounded_source_constructor_working_layouts::<Event>();
        let live = layouts
            .iter()
            .try_fold(
                serve_future_working_layout().size()
                    + super::raw_response::RawEventsBody::requested_layout().size(),
                |n, p| n.checked_add(p.size()),
            )
            .ok_or(Error::Capacity)?;
        let align = layouts.iter().fold(
            serve_future_working_layout()
                .align()
                .max(super::raw_response::RawEventsBody::requested_layout().align()),
            |n, p| n.max(p.align()),
        );
        self.fixed_control(
            Layout::from_size_align(live, align).map_err(|_| Error::Capacity)?,
            0,
        )
    }
}
/// Kept after the complete actual response body fields. Readiness/EOF never
/// frees this paid inline control; its enclosing owner must actually drop it.
pub(super) struct RawBodyPayment {
    scope: ManuallyDrop<RawControl>,
    payment: ManuallyDrop<Option<RawControlLoan>>,
}
impl RawBodyPayment {
    pub(super) fn mark_fault(&self) {
        if let Some(process) = &self.scope.1 {
            process.poison();
        }
        if let Some(state) = &self.scope.0 {
            state.original.poison_account();
        }
    }
}
impl Drop for RawBodyPayment {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(process) = &self.scope.1 {
                process.poison();
            }
            if let Some(state) = &self.scope.0 {
                state.original.poison_account();
            }
            return;
        }
        #[cfg(test)]
        tests::body_credit();
        drop(unsafe { ManuallyDrop::take(&mut self.scope) });
        drop(unsafe { ManuallyDrop::take(&mut self.payment) });
    }
}

/// Closed actual RunJobs task/queue source match for the SAME process Scope.
pub(crate) fn process_source_matches(
    operation: SourceOperation,
    actual: &[RequestedLayout],
) -> Result<bool, Error> {
    Ok(match operation {
        SourceOperation::TokioUnitTask => serve_task_layouts().into_iter().any(|quote| {
            let parts = [
                quote.cell,
                quote.invoice,
                quote.future_box.unwrap_or(quote.invoice),
            ];
            same(
                actual,
                &parts[..if quote.future_box.is_some() { 3 } else { 2 }],
            )
        }),
        SourceOperation::TokioMpscChannel => same(
            actual,
            &tokio::sync::mpsc::native_bounded_source_requested_layouts::<Event>()?[0],
        ),
        SourceOperation::TokioMpscBlock => same(
            actual,
            &tokio::sync::mpsc::native_bounded_source_requested_layouts::<Event>()?[1],
        ),
        _ => response_header_source_matches(operation, actual),
    })
}
type ProcessFixedSourceLayouts = (
    [Layout; 5],
    [[RequestedLayout; 2]; 2],
    [tokio::native_current_funding::NativeUnitTaskLayouts; 2],
);
/// No bank, channel, future, Source or owner construction.
pub(crate) fn process_fixed_source_layouts() -> Result<ProcessFixedSourceLayouts, Error> {
    let working = tokio::sync::mpsc::native_bounded_source_constructor_working_layouts::<Event>();
    let mut bytes = serve_future_working_layout()
        .size()
        .checked_add(super::raw_response::RawEventsBody::requested_layout().size())
        .ok_or(Error::Capacity)?;
    let mut align = serve_future_working_layout()
        .align()
        .max(super::raw_response::RawEventsBody::requested_layout().align());
    for layout in working {
        bytes = bytes.checked_add(layout.size()).ok_or(Error::Capacity)?;
        align = align.max(layout.align());
    }
    Ok((
        [
            super::raw_request::RawRequestReader::requested_layout(),
            super::raw_response::RawEventsBody::requested_layout(),
            Layout::from_size_align(bytes, align).map_err(|_| Error::Capacity)?,
            Layout::new::<RawControl>(),
            Layout::new::<RawControlLoan>(),
        ],
        tokio::sync::mpsc::native_bounded_source_requested_layouts::<Event>()?,
        serve_task_layouts(),
    ))
}

/// Distinct application prefix copy. H2's raw270 and metadata's3072 are
/// independent original subshares and cannot settle this one.
pub(crate) const fn raw_reader_control_ipc_bytes() -> usize {
    5 + prisena_format_plugin_contract::native_job_request_prefix::PREFIX_BYTES
}
pub struct NativeRawProcessSourceLayouts {
    pub fixed: [Layout; 5],
    pub queue: [[RequestedLayout; 2]; 2],
    pub tasks: [tokio::native_current_funding::NativeUnitTaskLayouts; 2],
    pub reader_ipc_bytes: usize,
    pub event_slots: usize,
    pub response_header_map: [RequestedLayout; 4],
    pub response_header_name: [RequestedLayout; 3],
    pub response_encoded: [[RequestedLayout; 3]; 2],
    pub response_send_frame: [RequestedLayout; 1],
    pub response_continuation: [RequestedLayout; 1],
    pub response_ipc_bytes: usize,
}
pub fn native_raw_process_source_layouts()
-> Result<NativeRawProcessSourceLayouts, crate::HdfsExecutionError> {
    let (fixed, queue, tasks) =
        process_fixed_source_layouts().map_err(|_| crate::HdfsExecutionError::Capacity)?;
    let [wire, hpack] =
        response_header_encoded_capacities().map_err(|_| crate::HdfsExecutionError::Capacity)?;
    Ok(NativeRawProcessSourceLayouts {
        fixed,
        queue,
        tasks,
        reader_ipc_bytes: raw_reader_control_ipc_bytes(),
        event_slots: job_channel::JOB_CHANNEL_EVENTS,
        response_header_map: response_header_map_layouts()
            .map_err(|_| crate::HdfsExecutionError::Capacity)?,
        response_header_name: response_header_name_layouts()
            .map_err(|_| crate::HdfsExecutionError::Capacity)?,
        response_encoded: [
            bytes::BytesMut::native_capacity_requested_layouts(wire)
                .map_err(|_| crate::HdfsExecutionError::Capacity)?,
            bytes::BytesMut::native_capacity_requested_layouts(hpack)
                .map_err(|_| crate::HdfsExecutionError::Capacity)?,
        ],
        response_send_frame: tonic::transport::server::native_raw_body_send_frame_requested_layouts(
        ),
        response_continuation: [
            tonic::transport::server::native_raw_body_encoder_requested_layouts()[1],
        ],
        response_ipc_bytes: response_header_ipc_bytes()
            .map_err(|_| crate::HdfsExecutionError::Capacity)?,
    })
}
pub(crate) fn raw_reader_control_layout() -> Layout {
    super::raw_request::RawRequestReader::requested_layout()
}
