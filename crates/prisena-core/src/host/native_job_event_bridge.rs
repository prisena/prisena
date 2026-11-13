//! Narrow actual source-control erasure. The pure ledger/funding modules keep
//! forbid(unsafe_code). Scope state owns only the SAME existing original bank;
//! it has no Node, Preparation, custody, connection or account back edge.
use crate::hdfs_account::{NativeJobEventFuturePlan, NativeJobEventLoan, OperationAccount};
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, RequestedLayout, ScopeRef,
};
use prisena_format_plugin_host::{
    NativeJobEventFinalizerWork, NativeJobEventQuote, NativeJobEventScopeKeeper,
    NativeJobEventScopePair, NativeJobEventSourceFamily, WorkerConnectionError as E,
};
use std::{
    alloc::Layout,
    mem::ManuallyDrop,
    sync::{Arc, OnceLock},
};
#[derive(Clone, Copy, Eq, PartialEq)]
enum SourcePlan {
    RecordOnly,
    QualifiedRaw,
}
mod raw_channel;
#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
mod raw_financial;
#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
pub use raw_financial::NativeRawJobsFinancialOriginal;

struct State {
    original: OperationAccount,
    source_plan: SourcePlan,
    // Only production prepare's unforgeable complete Core selection sets this.
    // Financial prepare_parts uses identical prices but never gets this proof.
    qualified_reading: bool,
    retained_source_binding: Option<prisena_format_plugin_host::NativeRetainedSourceBinding>,
    retirement_route: OnceLock<prisena_format_plugin_host::NativeJobEventAliasRoute>,
    construction: ManuallyDrop<Option<NativeJobEventLoan>>,
    publication: OnceLock<ManuallyDrop<NativeJobEventLoan>>,
    finalizer: ManuallyDrop<Option<NativeJobEventLoan>>,
}
struct Keeper {
    state: Option<Arc<State>>,
    retired: Option<State>,
}
struct SourceOwner {
    state: ManuallyDrop<Arc<State>>,
    payment: ManuallyDrop<NativeJobEventLoan>,
    notify_retirement: bool,
}
struct FinalizerWorkOwner {
    payment: ManuallyDrop<Option<NativeJobEventLoan>>,
}
impl Drop for FinalizerWorkOwner {
    fn drop(&mut self) {
        if let Some(payment) = self.payment.as_ref() {
            payment.poison();
        }
    }
}
// SAFETY: actual Box and finite finalizer work were paid from this SAME original
// before first144. No Scope/State/Node/payer edge is stored in this owner.
unsafe impl NativeJobEventFinalizerWork for FinalizerWorkOwner {
    fn poison_original(&self) {
        if let Some(payment) = self.payment.as_ref() {
            payment.poison();
        }
    }
    fn destroy(self: Box<Self>) {
        if std::thread::panicking() {
            self.poison_original();
            std::mem::forget(self);
            return;
        }
        let mut owner = unbox(self); // actual outside Box FREE
        let payment = unsafe { ManuallyDrop::take(&mut owner.payment) };
        owner.payment = ManuallyDrop::new(None);
        drop(owner);
        drop(payment);
    }
}
/// This sealed value is minted only after actual Scope Arc and outside keeper
/// Box destruction; pure accounting cannot manufacture the physical input.
pub(crate) struct NativeJobEventPhysicalReceipt {
    _private: (),
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
fn scope_layout() -> Result<Layout, E> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<State>())
        .map(|(layout, _)| layout.pad_to_align())
        .map_err(|_| E::CapacityExceeded)
}
/// Install from independently compiled actual source controls BEFORE metadata
/// owner construction/first144. This initial record-only plan authorizes no raw
/// body/decode/source profile; the actual two-ended raw source must add its own
/// source census before private mode activation.
pub(super) fn prepare(
    original: &OperationAccount,
    qualified: &crate::hdfs_reader_startup::SelectedNativeStartupQualification,
) -> Result<NativeJobEventScopePair, E> {
    let (scope, keeper) = prepare_parts(original, SourcePlan::QualifiedRaw, Some(qualified))?;
    Ok(unsafe { NativeJobEventScopePair::from_prepaid(scope, keeper) })
}
fn prepare_parts(
    original: &OperationAccount,
    source_plan: SourcePlan,
    qualified: Option<&crate::hdfs_reader_startup::SelectedNativeStartupQualification>,
) -> Result<(ScopeRef, Box<Keeper>), E> {
    let control = scope_layout()?
        .size()
        .checked_add(Layout::new::<Keeper>().size())
        .ok_or(E::CapacityExceeded)?;
    let record = prisena_format_plugin_host::native_job_event_record_requested_layouts();
    let child = record
        .iter()
        .try_fold(Layout::new::<SourceOwner>().size(), |total, item| {
            total.checked_add(item.layout.size())
        })
        .ok_or(E::CapacityExceeded)?;
    let finalizer = prisena_format_plugin_host::native_job_view_finalizer_requested_layouts()
        .iter()
        .try_fold(Layout::new::<FinalizerWorkOwner>().size(), |sum, layout| {
            sum.checked_add(layout.size())
        })
        .ok_or(E::CapacityExceeded)?;
    // Each independent physical family is repriced from actual source
    // getters. The original's bank is installed BEFORE metadata/144/cancel.
    // One concrete Job channel serializes decoder/construction work; all64
    // pending replies may retain ACK values, and old/new watch graphs overlap.
    let mut capacity = control
        .checked_add(child)
        .and_then(|sum| sum.checked_add(finalizer))
        .ok_or(E::CapacityExceeded)?;
    let mut ipc_bytes = prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES;
    if source_plan == SourcePlan::QualifiedRaw {
        let owner = Layout::new::<SourceOwner>().size();
        let mut add_family =
            |layouts: &[Layout], count: usize, charged_owner: bool| -> Result<(), E> {
                let bytes = layouts
                    .iter()
                    .try_fold(if charged_owner { owner } else { 0 }, |sum, item| {
                        sum.checked_add(item.size())
                    })
                    .ok_or(E::CapacityExceeded)?;
                capacity = capacity
                    .checked_add(bytes.checked_mul(count).ok_or(E::CapacityExceeded)?)
                    .ok_or(E::CapacityExceeded)?;
                Ok(())
            };
        let outstanding = prisena_format_plugin_host::native_job_channel_max_outstanding_requests();
        let reply = prisena_format_plugin_host::native_job_reply_requested_layout()?;
        add_family(&[reply.layout], outstanding, true)?;
        let reply_work =
            prisena_format_plugin_host::native_job_reply_construction_requested_layouts();
        add_family(&reply_work.map(|item| item.layout), 1, true)?;
        let wait_work =
            prisena_format_plugin_host::native_job_reply_wait_working_requested_layouts();
        add_family(&wait_work.map(|item| item.layout), outstanding, true)?;
        let (parker, n) =
            prisena_format_plugin_host::native_job_reply_wait_parker_requested_layouts()?;
        add_family(&parker.map(|item| item.layout)[..n], outstanding, true)?;
        #[cfg(feature = "hdfs-reader-test-barriers")]
        {
            // The fixed metadata test uses two sequential source waits. Late
            // native Parker Wakers may overlap, so both real families are paid
            // before metadata/first144, inside the unchanged original bank.
            let work=prisena_format_plugin_host::native_metadata_lifecycle_wait_working_requested_layouts();
            add_family(&work.map(|row| row.layout), 2, true)?;
            let (park,n)=prisena_format_plugin_host::native_metadata_lifecycle_wait_parker_requested_layouts()?;
            add_family(&park.map(|row| row.layout)[..n], 2, true)?;
            let proof =
                prisena_format_plugin_host::native_metadata_release_fact_requested_layouts();
            add_family(&proof.map(|row| row.layout), 1, true)?;
        }
        let raw = prisena_format_plugin_host::native_job_event_raw_body_requested_layouts();
        add_family(&raw.map(|item| item.layout), 1, true)?;
        use prisena_format_plugin_contract::native_job_event_decode as decoder;
        add_family(&[decoder::validation_working_layout()], 1, true)?;
        add_family(
            &[prisena_format_plugin_host::native_job_event_source_working_layout()],
            1,
            true,
        )?;
        let envelope =
            prisena_format_plugin_host::native_job_event_owned_envelope_requested_layouts();
        add_family(
            &envelope.map(|item| item.layout),
            outstanding.checked_add(2).ok_or(E::CapacityExceeded)?,
            true,
        )?;
        let graph = decoder::selected_job_channel_heap_constructor_bounds();
        // ACK has leaves only; each of the two watch generations separately owns
        // its possible real Snapshot Box. No wiremax PolicyValue Vec is admitted.
        add_family(
            &[graph[0], decoder::construction_working_layout()],
            outstanding,
            true,
        )?;
        add_family(
            &[graph[0], graph[1], decoder::construction_working_layout()],
            2,
            true,
        )?;
        let publication =
            prisena_format_plugin_host::native_job_view_publication_bound_requested_layouts()?;
        add_family(&publication.map(|item| item.layout), 1, false)?;
        let submit_work =
            prisena_format_plugin_host::native_job_submit_encode_working_requested_layouts();
        add_family(&submit_work.map(|item| item.layout), 1, true)?;
        let request = prisena_format_plugin_host::native_job_request_frame_requested_layouts();
        add_family(&request.map(|item| item.layout), outstanding, true)?;
        capacity = capacity
            .checked_add(raw_channel::future_capacity_bytes()?)
            .ok_or(E::CapacityExceeded)?;
        let request_ipc = prisena_format_plugin_contract::native_job_request_prefix::PREFIX_BYTES
            .checked_add(5)
            .and_then(|prefix| {
                prefix.checked_add(
                    prisena_format_plugin_contract::grpc::CONTROL_ENCODED_MESSAGE_BYTES,
                )
            })
            .ok_or(E::CapacityExceeded)?;
        ipc_bytes = prisena_format_plugin_contract::native_job_event_prelude::FRAME_BYTES
            .checked_add(prisena_format_plugin_contract::native_job_event_prelude::MAX_BODY_BYTES)
            .and_then(|sum| sum.checked_add(request_ipc.checked_mul(outstanding)?))
            .ok_or(E::CapacityExceeded)?;
    }
    original
        .install_native_job_event_future(NativeJobEventFuturePlan {
            capacity: Layout::from_size_align(capacity, 1).map_err(|_| E::CapacityExceeded)?,
            ipc_bytes,
        })
        .map_err(|_| E::CapacityExceeded)?;
    let payment = original
        .reserve_native_job_event_future(
            Layout::from_size_align(control, 1).map_err(|_| E::CapacityExceeded)?,
            0,
        )
        .map_err(|_| E::CapacityExceeded)?;
    if !payment.belongs_to(original) {
        payment.poison();
        return Err(E::PermissionDenied);
    }
    let finalizer_payment = original
        .reserve_native_job_event_future(
            Layout::from_size_align(finalizer, Layout::new::<FinalizerWorkOwner>().align())
                .map_err(|_| E::CapacityExceeded)?,
            0,
        )
        .map_err(|_| E::CapacityExceeded)?;
    if !finalizer_payment.belongs_to(original) {
        finalizer_payment.poison();
        return Err(E::PermissionDenied);
    }
    let state = Arc::new(State {
        original: original.clone(),
        source_plan,
        qualified_reading: qualified.is_some(),
        retained_source_binding: qualified.map(|qualified| *qualified.retained_source_binding()),
        retirement_route: OnceLock::new(),
        construction: ManuallyDrop::new(Some(payment)),
        publication: OnceLock::new(),
        finalizer: ManuallyDrop::new(Some(finalizer_payment)),
    });
    let keeper = Box::new(Keeper {
        state: Some(state.clone()),
        retired: None,
    });
    // SAFETY: exact actual State Arc and keeper Box were prepaid from this SAME
    // original before either constructor. No carrier Arc or new account exists.
    let scope = unsafe { ScopeRef::from_prepaid_scope(state) };
    Ok((scope, keeper))
}
// SAFETY: the actual metadata factory above alone creates the prepaid canonical
// State. The source independently matches the exact record layout AND full IPC;
// received amounts/Role/generic Buf/typed h2 operation cannot choose this bank.
unsafe impl AllocationScope for State {
    fn mark_source_fault(&self) -> Result<(), Error> {
        // The SAME existing original loan already owns this source. Fault is
        // data-only; no new Arc, payer, account, reservation or refund occurs.
        let payment = self.construction.as_ref().ok_or(Error::UnknownOwnership)?;
        payment.poison();
        Ok(())
    }
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        if self.source_plan == SourcePlan::RecordOnly
            && !prisena_format_plugin_host::matches_native_job_event_record_request(request)
        {
            return Err(Error::ScopeMismatch);
        }
        if !prisena_format_plugin_host::matches_native_job_event_record_request(request)
            && !prisena_format_plugin_host::matches_native_job_request_frame_request(request)
            && !(bytes::native_funding::matches_bytes_layouts(request.actual)
                && request.ipc
                    == bytes::native_funding::IpcCharge::Subshares(&[
                        bytes::native_funding::IpcSubshare {
                            layout_index: 0,
                            bytes: request.actual[0].layout.size(),
                        },
                    ]))
        {
            return Err(Error::ScopeMismatch);
        }
        self.reserve_exact_event_source(request, true)
    }
    fn reserve_source_request(
        self: Arc<Self>,
        source: bytes::native_funding::SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        if self.source_plan != SourcePlan::QualifiedRaw {
            return Err(Error::ScopeMismatch);
        }
        let request = source.request();
        if !prisena_format_plugin_host::matches_native_job_event_transport_source_request(source) {
            return Err(Error::ScopeMismatch);
        }
        self.reserve_exact_event_source(
            request,
            source.operation() != bytes::native_funding::SourceOperation::TokioOneshot,
        )
    }
}
impl State {
    fn reserve_exact_event_source(
        self: Arc<Self>,
        request: AllocationRequest<'_>,
        notify: bool,
    ) -> Result<Charge, Error> {
        let ipc = request.total_ipc_bytes()?;
        let bytes = request
            .actual
            .iter()
            .try_fold(Layout::new::<SourceOwner>().size(), |total, item| {
                total.checked_add(item.layout.size())
            })
            .ok_or(Error::Capacity)?;
        let payment = self
            .original
            .reserve_native_job_event_future(
                Layout::from_size_align(bytes, 1).map_err(|_| Error::Capacity)?,
                ipc,
            )
            .map_err(|_| Error::Refused)?;
        if !payment.belongs_to(&self.original) {
            payment.poison();
            return Err(Error::ScopeMismatch);
        }
        let owner = Box::new(SourceOwner {
            state: ManuallyDrop::new(self),
            payment: ManuallyDrop::new(payment),
            notify_retirement: notify
                && !prisena_format_plugin_host::matches_native_job_event_record_request(request)
                && !prisena_format_plugin_host::matches_native_job_request_frame_request(request),
        });
        // SAFETY: fixed actual RecordCell and SourceOwner Box prepayment above;
        // consuming source finalizer below frees the Box before original credit.
        Ok(unsafe { Charge::from_prepaid_owner(owner) })
    }
}
// SAFETY: physical consuming unbox precedes every child/same-original loan.
// Unknown unwind keeps ManuallyDrop controls/loans rather than false credit.
unsafe impl AllocationOwner for SourceOwner {
    fn destroy(self: Box<Self>) {
        if std::thread::panicking() {
            self.payment.poison();
            std::mem::forget(self);
            return;
        }
        let route = destroy_source_owner(self);
        if let Some(route) = route {
            route.finish();
        }
    }
}
#[inline(never)]
fn destroy_source_owner(
    value: Box<SourceOwner>,
) -> Option<prisena_format_plugin_host::NativeJobEventAliasRoute> {
    let mut owner = unbox(value);
    let route = if owner.notify_retirement {
        owner.state.retirement_route.get().cloned()
    } else {
        None
    };
    let guard = DropFaultGuard {
        payment: &owner.payment,
        armed: true,
    };
    drop(unsafe { ManuallyDrop::take(&mut owner.state) });
    guard.disarm();
    drop(unsafe { ManuallyDrop::take(&mut owner.payment) });
    route
}
// SAFETY: outside keeper is prepaid by prepare above. Actual try_unwrap frees
// the real Arc allocation before success; destroy consumes keeper Box before
// its control loan or the sealed physical receipt can reach the pure ledger.
unsafe impl NativeJobEventScopeKeeper for Keeper {
    fn retained_source_binding(
        &self,
    ) -> Option<&prisena_format_plugin_host::NativeRetainedSourceBinding> {
        self.require_qualified_reading_source().ok()?;
        self.state.as_ref()?.retained_source_binding.as_ref()
    }
    fn require_qualified_reading_source(&self) -> Result<(), E> {
        let state = self.state.as_ref().ok_or(E::FailedPrecondition)?;
        if state.qualified_reading && state.source_plan == SourcePlan::QualifiedRaw {
            Ok(())
        } else {
            Err(E::FailedPrecondition)
        }
    }

    fn bind_retirement_route(
        &self,
        route: prisena_format_plugin_host::NativeJobEventAliasRoute,
    ) -> Result<(), E> {
        let state = self.state.as_ref().ok_or(E::FailedPrecondition)?;
        if let Some(existing) = state.retirement_route.get() {
            return if existing.is_same_route(&route) {
                Ok(())
            } else {
                Err(E::PermissionDenied)
            };
        }
        state.retirement_route.set(route).map_err(|_| E::Conflict)
    }

    fn prepare_host_runtime_seed(
        &self,
        handle: &tokio::runtime::Handle,
    ) -> Result<Box<dyn prisena_format_plugin_host::NativeHostRuntimeSeedOwner>, E> {
        let state = self.state.as_ref().ok_or(E::FailedPrecondition)?;
        if state.source_plan != SourcePlan::QualifiedRaw {
            return Err(E::FailedPrecondition);
        }
        // SAME existing persistent aggregate source; never this Task's bank.
        unsafe {
            crate::connection_registry::hdfs_access::supervisor::process::HdfsHostRuntime::prepare_connection_seed(handle)
        }
    }
    fn prepare_raw_channel_source(&self) -> Result<NativeJobEventScopePair, E> {
        let state = self.state.as_ref().ok_or(E::FailedPrecondition)?;
        if state.source_plan != SourcePlan::QualifiedRaw {
            return Err(E::FailedPrecondition);
        }
        raw_channel::prepare(&state.original)
    }

    fn prepare_event_publication(&self, quote: &NativeJobEventQuote<'_>) -> Result<(), E> {
        let state = self.state.as_ref().ok_or(E::FailedPrecondition)?;
        if state.source_plan != SourcePlan::QualifiedRaw {
            return Err(E::FailedPrecondition);
        }
        if state.publication.get().is_some() {
            return Err(E::Conflict);
        }
        let job = quote.publication_job().ok_or(E::ProtocolFailure)?;
        let actual =
            prisena_format_plugin_host::native_job_view_publication_requested_layouts(job)?;
        let size = actual
            .iter()
            .try_fold(0usize, |sum, item| sum.checked_add(item.layout.size()))
            .ok_or(E::CapacityExceeded)?;
        let align = actual
            .iter()
            .fold(1usize, |align, item| align.max(item.layout.align()));
        let payment = state
            .original
            .reserve_native_job_event_future(
                Layout::from_size_align(size, align).map_err(|_| E::CapacityExceeded)?,
                0,
            )
            .map_err(|_| E::CapacityExceeded)?;
        if !payment.belongs_to(&state.original) {
            payment.poison();
            return Err(E::PermissionDenied);
        }
        if let Err(payment) = state.publication.set(ManuallyDrop::new(payment)) {
            payment.poison();
            return Err(E::Conflict);
        }
        Ok(())
    }
    fn reserve_event_source(&self, quote: &NativeJobEventQuote<'_>) -> Result<Charge, E> {
        use prisena_format_plugin_contract::native_job_event_decode as decoder;
        let state = self.state.as_ref().ok_or(E::FailedPrecondition)?;
        if state.source_plan != SourcePlan::QualifiedRaw {
            return Err(E::FailedPrecondition);
        }
        // Source-private quote constructors, then independent actual getters.
        let mut actual = [RequestedLayout {
            role: bytes::native_funding::Role::Backing,
            layout: Layout::new::<()>(),
        }; 2];
        let count;
        let ipc;
        match quote.family() {
            NativeJobEventSourceFamily::RawBody => {
                actual = prisena_format_plugin_host::native_job_event_raw_body_requested_layouts();
                count = 2;
                ipc = prisena_format_plugin_contract::native_job_event_prelude::MAX_BODY_BYTES;
            }
            NativeJobEventSourceFamily::Validation => {
                actual[0] = RequestedLayout {
                    role: bytes::native_funding::Role::Backing,
                    layout: decoder::validation_working_layout(),
                };
                count = 1;
                ipc = 0;
            }
            NativeJobEventSourceFamily::OwnedEnvelope => {
                actual[0] =
                    prisena_format_plugin_host::native_job_event_owned_envelope_requested_layouts()
                        [0];
                count = 1;
                ipc = 0;
            }
            NativeJobEventSourceFamily::Publication => return Err(E::ProtocolFailure),
            NativeJobEventSourceFamily::DecodedGraph => {
                let source = quote.decoded_graph().ok_or(E::ProtocolFailure)?;
                if !source.matches_selected_job_channel_source() {
                    return Err(E::PermissionDenied);
                }
                actual[0] = RequestedLayout {
                    role: bytes::native_funding::Role::Backing,
                    layout: source.heap_layout().map_err(|_| E::ProtocolFailure)?,
                };
                actual[1] = RequestedLayout {
                    role: bytes::native_funding::Role::Backing,
                    layout: decoder::construction_working_layout(),
                };
                count = 2;
                ipc = 0;
            }
        }
        let bytes = actual[..count]
            .iter()
            .try_fold(Layout::new::<SourceOwner>().size(), |sum, item| {
                sum.checked_add(item.layout.size())
            })
            .ok_or(E::CapacityExceeded)?;
        let alignment = actual[..count]
            .iter()
            .fold(Layout::new::<SourceOwner>().align(), |alignment, item| {
                alignment.max(item.layout.align())
            });
        let payment = state
            .original
            .reserve_native_job_event_future(
                Layout::from_size_align(bytes, alignment).map_err(|_| E::CapacityExceeded)?,
                ipc,
            )
            .map_err(|_| E::CapacityExceeded)?;
        if !payment.belongs_to(&state.original) {
            payment.poison();
            return Err(E::PermissionDenied);
        }
        let owner = Box::new(SourceOwner {
            state: ManuallyDrop::new(state.clone()),
            payment: ManuallyDrop::new(payment),
            notify_retirement: matches!(
                quote.family(),
                NativeJobEventSourceFamily::RawBody | NativeJobEventSourceFamily::Validation
            ),
        });
        // SAFETY: same existing original, exact source quote and independent
        // repricing precede this real owner Box and all quoted constructors.
        Ok(unsafe { Charge::from_prepaid_owner(owner) })
    }
    fn poison(&self) {
        let state = self.state.as_deref().or(self.retired.as_ref());
        if let Some(payment) = state.and_then(|state| state.construction.as_ref()) {
            payment.poison();
        }
    }

    fn try_retire(&mut self) -> Result<bool, E> {
        if self.retired.is_some() {
            return Ok(true);
        }
        let state = self.state.take().ok_or(E::ProtocolFailure)?;
        match Arc::try_unwrap(state) {
            Ok(state) => {
                self.retired = Some(state);
                Ok(true)
            }
            Err(state) => {
                self.state = Some(state);
                Ok(false)
            }
        }
    }
    fn destroy(self: Box<Self>) -> Result<Box<dyn NativeJobEventFinalizerWork>, E> {
        if std::thread::panicking() {
            self.poison();
            std::mem::forget(self);
            return Err(E::ProtocolFailure);
        }
        let mut keeper = unbox(self);
        let Some(mut state) = keeper.retired.take() else {
            keeper.poison();
            std::mem::forget(keeper);
            return Err(E::ProtocolFailure);
        };
        if keeper.state.is_some() {
            keeper.poison();
            if let Some(payment) = state.construction.as_ref() {
                payment.poison();
            }
            std::mem::forget(state);
            std::mem::forget(keeper);
            return Err(E::ProtocolFailure);
        }
        drop(keeper);
        let finalizer =
            unsafe { ManuallyDrop::take(&mut state.finalizer) }.ok_or(E::ProtocolFailure)?;
        // Same actual owner Box was included before144 in finalizer_payment;
        // no new bank, account, Scope/current callback or loan is made here.
        let work = Box::new(FinalizerWorkOwner {
            payment: ManuallyDrop::new(Some(finalizer)),
        });
        let publication = state.publication.take();
        drop(publication.map(ManuallyDrop::into_inner));
        let payment = unsafe { ManuallyDrop::take(&mut state.construction) };
        let original = state.original;
        drop(payment);
        let receipt = NativeJobEventPhysicalReceipt { _private: () };
        original.native_job_event_controls_gone(
            super::NativeJobEventControlsRetired::from_physical_bridge(receipt),
        );
        Ok(work)
    }
}

struct DropFaultGuard<'a> {
    payment: &'a NativeJobEventLoan,
    armed: bool,
}
impl DropFaultGuard<'_> {
    fn disarm(mut self) {
        self.armed = false;
    }
}
impl Drop for DropFaultGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.payment.poison();
        }
    }
}

#[cfg(all(test, not(feature = "storage-browser-measurements")))]
mod actual_original_work_tests {
    use super::*;
    use crate::hdfs_account::HdfsAggregate;
    use std::time::{Duration, Instant};
    #[test]
    fn same_root_original_scope_busy_restore_and_system_free_before_outer_work_credit() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let root = aggregate.begin_root().unwrap();
        let original = aggregate
            .begin_discovery_operation(&root, Instant::now() + Duration::from_secs(15))
            .unwrap();
        let baseline = original.snapshot().live;
        let (scope, mut keeper) = prepare_parts(&original, SourcePlan::RecordOnly, None).unwrap();
        let state = keeper.state.as_ref().unwrap();
        let data = Arc::as_ptr(state) as *const u8;
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<State>())
            .unwrap();
        let arc_base = unsafe { data.sub(offset) } as usize;
        let keeper_pointer = &*keeper as *const Keeper as usize;
        crate::retained_ingress_allocator::watch_all(&[
            (arc_base, scope_layout().unwrap()),
            (keeper_pointer, Layout::new::<Keeper>()),
        ]);
        original.close_admission();
        assert!(!keeper.try_retire().unwrap());
        assert_eq!(
            Arc::as_ptr(keeper.state.as_ref().unwrap()) as *const u8,
            data,
            "Busy restores SAME actual original State Arc"
        );
        drop(scope);
        assert!(keeper.try_retire().unwrap());
        let work = keeper.destroy().unwrap();
        assert!(
            crate::retained_ingress_allocator::watched_allocation_freed(),
            "real Scope Arc and keeper Box Systemfree before physical ControlsGone"
        );
        assert_ne!(
            original.snapshot().live,
            baseline,
            "ControlsGone leaves SAME bank principal held by outside Work loan"
        );
        crate::retained_ingress_allocator::clear();
        let pointer = (&*work as *const dyn NativeJobEventFinalizerWork as *const ()) as usize;
        crate::retained_ingress_allocator::watch(pointer, Layout::new::<FinalizerWorkOwner>());
        // This call is outside every retired carrier/route/Scope helper.
        work.destroy();
        assert!(crate::retained_ingress_allocator::watched_allocation_freed());
        assert_eq!(
            original.snapshot().live,
            baseline,
            "only actual outside owner unbox+same original Work return releases principal"
        );
        crate::retained_ingress_allocator::clear();
    }
    #[test]
    fn unused_real_root_pair_physically_retires_without_activated_finalizer_work() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let root = aggregate.begin_root().unwrap();
        let original = aggregate
            .begin_discovery_operation(&root, Instant::now() + Duration::from_secs(15))
            .unwrap();
        let baseline = original.snapshot().live;
        let (scope, keeper) = prepare_parts(&original, SourcePlan::RecordOnly, None).unwrap();
        assert!(keeper.require_qualified_reading_source().is_err());
        let pair = unsafe { NativeJobEventScopePair::from_prepaid(scope, keeper) };
        original.close_admission();
        drop(pair);
        assert_eq!(original.snapshot().live, baseline);
    }
}

#[cfg(all(test, not(feature = "storage-browser-measurements")))]
mod source_fault_original_tests {
    use super::*;
    #[test]
    fn same_original_source_fault_retains_whole_debt_in_fresh_process() {
        const CHILD: &str = "PRISENA_NATIVE_EVENT_SOURCE_FAULT_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let name = concat!(
                module_path!(),
                "::same_original_source_fault_retains_whole_debt_in_fresh_process"
            );
            // Harness names omit the crate prefix, as current_exe --list does.
            let name = name.split_once("::").map_or(name, |(_, name)| name);
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("--exact")
                .arg(name)
                .arg("--nocapture")
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
            return;
        }
        let aggregate = crate::hdfs_account::HdfsAggregate::global();
        let root = aggregate.begin_root().unwrap();
        let original = aggregate
            .begin_discovery_operation(
                &root,
                std::time::Instant::now() + std::time::Duration::from_secs(15),
            )
            .unwrap();
        let (scope, keeper) = prepare_parts(&original, SourcePlan::RecordOnly, None).unwrap();
        assert!(keeper.require_qualified_reading_source().is_err());
        let held = original.snapshot().live;
        assert!(!original.snapshot().accounting_fault);
        scope.mark_source_fault().unwrap();
        assert!(original.snapshot().accounting_fault);
        assert!(aggregate.snapshot().accounting_fault);
        drop(scope);
        assert_eq!(
            original.snapshot().live,
            held,
            "unknown fault cannot return source/control/finalizer or parentbank credit"
        );
        std::mem::forget(keeper); // sticky unknown debt is intentional, never reset
    }
}

/// Physical Raw Channel controls receipt. No production constructor exists
/// until the independent actual source keeper proves its own last physical free.
pub(crate) struct NativeJobChannelControlsRetired {
    _private: (),
}
#[cfg(test)]
pub(crate) fn native_job_channel_accounting_test_receipt() -> NativeJobChannelControlsRetired {
    NativeJobChannelControlsRetired { _private: () }
}
