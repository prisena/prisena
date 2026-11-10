//! SAME epoch raw structural role, prepaid by the existing persistent aggregate.
//! No OperationAccount/first-Open/current/Node/Channel/Root backedge is stored.
use super::*;
use bytes::native_funding::{
    AllocationOwner, AllocationRequest, AllocationScope, Charge, Error, RequestedLayout, ScopeRef,
    SourceAllocationRequest,
};
use prisena_format_plugin_host::{
    NativeJobEventFinalizerWork, NativeJobEventQuote, NativeJobEventScopeKeeper,
    NativeJobEventScopePair, NativeRawJobChannelSourceFamily as F,
};
use std::sync::{Arc, atomic::AtomicUsize};
const FAMILIES: usize = 14;
pub(super) struct Prepared {
    payment: Option<PersistentReservation>,
    finalizer: Option<PersistentReservation>,
}
struct State {
    payment: ManuallyDrop<Option<PersistentReservation>>,
    finalizer: ManuallyDrop<Option<PersistentReservation>>,
    live: [AtomicUsize; FAMILIES],
    open_live: AtomicUsize,
    open_max: usize,
    fault: AtomicBool,
}
struct Keeper {
    state: Option<Arc<State>>,
    retired: Option<State>,
}
struct Owner {
    state: ManuallyDrop<Arc<State>>,
    family: Option<F>,
    released: bool,
}
struct Work {
    payment: ManuallyDrop<Option<PersistentReservation>>,
}
fn scope_layout() -> Result<Layout, E> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<State>())
        .map(|(l, _)| l.pad_to_align())
        .map_err(|_| E::CapacityExceeded)
}
fn limit(f: F) -> Result<usize, E> {
    if f == F::QueueBlock {
        prisena_format_plugin_host::native_raw_job_queue_max_live_blocks()
    } else {
        Ok(1)
    }
}
fn capacity() -> Result<(Layout, Layout), E> {
    let mut bytes = scope_layout()?
        .size()
        .checked_add(Layout::new::<State>().size())
        .and_then(|n| n.checked_add(2 * Layout::new::<Keeper>().size()))
        .ok_or(E::CapacityExceeded)?;
    let mut add = |requests: &[RequestedLayout], count: usize| -> Result<(), E> {
        let one = requests
            .iter()
            .try_fold(Layout::new::<Owner>().size(), |n, r| {
                n.checked_add(r.layout.size())
            })
            .ok_or(E::CapacityExceeded)?;
        bytes = bytes
            .checked_add(one.checked_mul(count).ok_or(E::CapacityExceeded)?)
            .ok_or(E::CapacityExceeded)?;
        Ok(())
    };
    let queue = prisena_format_plugin_host::native_raw_job_queue_requested_layouts()?;
    add(&queue[0], 1)?;
    add(&queue[1], limit(F::QueueBlock)?)?;
    add(
        &prisena_format_plugin_host::native_raw_job_queue_construction_requested_layouts(),
        1,
    )?;
    add(
        &prisena_format_plugin_host::native_raw_job_channel_container_requested_layouts()?,
        1,
    )?;
    add(&prisena_format_plugin_host::native_raw_job_channel_container_construction_requested_layouts(),1)?;
    add(
        &prisena_format_plugin_host::native_raw_job_reader_working_requested_layouts(),
        1,
    )?;
    add(
        &prisena_format_plugin_host::native_raw_reader_thread_requested_layouts()?,
        1,
    )?;
    let (p, n) = prisena_format_plugin_host::native_raw_job_reader_parker_requested_layouts()?;
    add(&p[..n], 1)?;
    add(
        &prisena_format_plugin_host::native_raw_job_open_controller_requested_layouts()?,
        1,
    )?;
    add(
        &prisena_format_plugin_host::native_raw_job_open_working_requested_layouts(),
        1,
    )?;
    let (open_parker, n) =
        prisena_format_plugin_host::native_raw_job_open_parker_requested_layouts()?;
    add(&open_parker[..n], 1)?;
    let mut failure = None;
    prisena_format_plugin_host::native_raw_job_open_visit_callee_layouts(|_, items| {
        if let Err(error) = add(items, 1) {
            failure = Some(error)
        }
    })?;
    prisena_format_plugin_host::native_raw_job_metadata_visit_layouts(|items| {
        if let Err(error) = add(items, 1) {
            failure = Some(error);
        }
    })?;
    if let Some(error) = failure {
        return Err(error);
    }
    let work = prisena_format_plugin_host::native_job_view_finalizer_requested_layouts()
        .iter()
        .try_fold(Layout::new::<Work>().size(), |n, l| n.checked_add(l.size()))
        .ok_or(E::CapacityExceeded)?;
    Ok((
        Layout::from_size_align(bytes, 8).map_err(|_| E::CapacityExceeded)?,
        Layout::from_size_align(work, 8).map_err(|_| E::CapacityExceeded)?,
    ))
}
impl Prepared {
    pub(super) fn before_spawn() -> Result<Self, E> {
        let (future, finalizer) = capacity()?;
        let mut first = HdfsAggregate::global()
            .reserve_persistent_control_owned(
                future,
                prisena_format_plugin_host::native_raw_job_open_fixed_pseudo_ipc_bytes()?
                    .checked_add(prisena_format_plugin_host::native_raw_job_metadata_ipc_bytes()?)
                    .ok_or(E::CapacityExceeded)?,
            )
            .map_err(map_error)?;
        let second = match HdfsAggregate::global().reserve_persistent_owned(finalizer) {
            Ok(p) => p,
            Err(e) => {
                first.retired_after_owned_drop();
                drop(first);
                return Err(map_error(e));
            }
        };
        Ok(Self {
            payment: Some(first),
            finalizer: Some(second),
        })
    }
    pub(super) fn activate(self) -> Result<NativeJobEventScopePair, E> {
        let (scope, keeper) = self.activate_parts()?;
        Ok(unsafe { NativeJobEventScopePair::from_prepaid(scope, keeper) })
    }
    fn activate_parts(mut self) -> Result<(ScopeRef, Box<Keeper>), E> {
        if self
            .payment
            .as_ref()
            .is_none_or(|p| p.checkpoint().is_err())
            || self
                .finalizer
                .as_ref()
                .is_none_or(|p| p.checkpoint().is_err())
        {
            return Err(E::ProtocolFailure);
        }
        let state = Arc::new(State {
            payment: ManuallyDrop::new(self.payment.take()),
            finalizer: ManuallyDrop::new(self.finalizer.take()),
            live: std::array::from_fn(|_| AtomicUsize::new(0)),
            open_live: AtomicUsize::new(0),
            open_max: open_source_count()?,
            fault: AtomicBool::new(false),
        });
        let keeper = Box::new(Keeper {
            state: Some(state.clone()),
            retired: None,
        });
        Ok((unsafe { ScopeRef::from_prepaid_scope(state) }, keeper))
    }
    pub(super) fn unused(mut self) {
        for mut p in self.payment.take().into_iter().chain(self.finalizer.take()) {
            p.retired_after_owned_drop();
            drop(p)
        }
    }
}
impl Drop for Prepared {
    fn drop(&mut self) {
        for p in self.payment.take().into_iter().chain(self.finalizer.take()) {
            p.abandon();
            std::mem::forget(p)
        }
    }
}
impl State {
    fn poison(&self) {
        self.fault.store(true, Ordering::Release);
        for p in self.payment.iter().chain(self.finalizer.iter()) {
            p.abandon()
        }
    }
}
impl Drop for State {
    fn drop(&mut self) {
        if self.payment.is_some() || self.finalizer.is_some() {
            self.poison()
        }
    }
}
unsafe impl AllocationScope for State {
    fn reserve(&self, _: &[RequestedLayout]) -> Result<Charge, Error> {
        Err(Error::ScopeMismatch)
    }
    fn reserve_request(self: Arc<Self>, request: AllocationRequest<'_>) -> Result<Charge, Error> {
        if !prisena_format_plugin_host::matches_native_raw_job_open_callee_request(request) {
            return Err(Error::ScopeMismatch);
        }
        self.open_charge()
    }
    fn mark_source_fault(&self) -> Result<(), Error> {
        self.poison();
        Ok(())
    }
    fn reserve_source_request(
        self: Arc<Self>,
        source: SourceAllocationRequest<'_>,
    ) -> Result<Charge, Error> {
        let Some(family) =
            prisena_format_plugin_host::classify_native_raw_job_channel_source_request(source)
        else {
            if prisena_format_plugin_host::matches_native_raw_job_open_source_request(source) {
                return self.open_charge();
            }
            return Err(Error::ScopeMismatch);
        };
        if self.fault.load(Ordering::Acquire) {
            return Err(Error::Refused);
        }
        let count = &self.live[family as usize];
        let max = limit(family).map_err(|_| Error::Capacity)?;
        let mut old = count.load(Ordering::Acquire);
        loop {
            if old >= max {
                return Err(Error::Capacity);
            }
            match count.compare_exchange_weak(old, old + 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => break,
                Err(next) => old = next,
            }
        }
        // Every one of these exact fixed constructor/owner families was paid
        // BEFORE spawn. Counts enforce SAME existing per-family live maximum;
        // they create no financial balance or new allowance. No Body/DTO fits.
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(Owner {
                state: ManuallyDrop::new(self),
                family: Some(family),
                released: false,
            }))
        })
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        if !self.released {
            self.state.poison()
        }
    }
}
unsafe impl AllocationOwner for Owner {
    fn destroy(self: Box<Self>) {
        if std::thread::panicking() {
            self.state.poison();
            std::mem::forget(self);
            return;
        }
        let mut owner = unbox(self);
        owner.released = true;
        let state = unsafe { ManuallyDrop::take(&mut owner.state) };
        let count = match owner.family {
            Some(f) => &state.live[f as usize],
            None => &state.open_live,
        };
        if count.fetch_sub(1, Ordering::AcqRel) == 0 {
            state.poison();
            std::mem::forget(state);
            return;
        }
        drop(state);
    }
}
unsafe impl NativeJobEventScopeKeeper for Keeper {
    fn reserve_event_source(&self, _: &NativeJobEventQuote<'_>) -> Result<Charge, E> {
        Err(E::PermissionDenied)
    }
    fn prepare_event_publication(&self, _: &NativeJobEventQuote<'_>) -> Result<(), E> {
        Err(E::PermissionDenied)
    }
    fn poison(&self) {
        if let Some(s) = self.state.as_deref().or(self.retired.as_ref()) {
            s.poison()
        }
    }
    fn try_retire(&mut self) -> Result<bool, E> {
        if self.retired.is_some() {
            return Ok(true);
        }
        let state = self.state.take().ok_or(E::ProtocolFailure)?;
        if state.fault.load(Ordering::Acquire) {
            self.state = Some(state);
            return Err(E::ProtocolFailure);
        }
        match Arc::try_unwrap(state) {
            Ok(s) => {
                self.retired = Some(s);
                Ok(true)
            }
            Err(s) => {
                self.state = Some(s);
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
        let mut state = keeper.retired.take().ok_or(E::ProtocolFailure)?;
        if keeper.state.is_some()
            || (state.live.iter().any(|n| n.load(Ordering::Acquire) != 0)
                || state.open_live.load(Ordering::Acquire) != 0)
        {
            state.poison();
            std::mem::forget(state);
            std::mem::forget(keeper);
            return Err(E::ProtocolFailure);
        }
        drop(keeper); // actual Scope Arc + Keeper Box have physically freed
        let finalizer =
            unsafe { ManuallyDrop::take(&mut state.finalizer) }.ok_or(E::ProtocolFailure)?;
        state.finalizer = ManuallyDrop::new(None);
        let work = Box::new(Work {
            payment: ManuallyDrop::new(Some(finalizer)),
        });
        let payment = unsafe { ManuallyDrop::take(&mut state.payment) };
        state.payment = ManuallyDrop::new(None);
        drop(state);
        #[cfg(all(test, not(feature = "storage-browser-measurements")))]
        tests::before_actual_credit();
        if let Some(mut p) = payment {
            p.retired_after_owned_drop();
            drop(p)
        }
        Ok(work)
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        if let Some(p) = self.payment.as_ref() {
            p.abandon()
        }
    }
}
unsafe impl NativeJobEventFinalizerWork for Work {
    fn poison_original(&self) {
        if let Some(payment) = self.payment.as_ref() {
            payment.abandon();
        }
    }
    fn destroy(self: Box<Self>) {
        let mut work = unbox(self);
        #[cfg(all(test, not(feature = "storage-browser-measurements")))]
        tests::before_actual_credit();
        if std::thread::panicking() {
            if let Some(p) = work.payment.as_ref() {
                p.abandon()
            }
            return;
        }
        let payment = unsafe { ManuallyDrop::take(&mut work.payment) };
        work.payment = ManuallyDrop::new(None);
        drop(work);
        #[cfg(all(test, not(feature = "storage-browser-measurements")))]
        tests::before_actual_credit();
        if let Some(mut p) = payment {
            p.retired_after_owned_drop();
            drop(p)
        }
    }
}
pub(super) fn source_layouts() -> Result<[Layout; 6], E> {
    Ok([
        scope_layout()?,
        Layout::new::<State>(),
        Layout::new::<Keeper>(),
        Layout::new::<Owner>(),
        Layout::new::<Work>(),
        Layout::new::<Prepared>(),
    ])
}

fn open_source_count() -> Result<usize, E> {
    let mut count = 3usize;
    prisena_format_plugin_host::native_raw_job_open_visit_callee_layouts(|_, _| count += 1)?;
    Ok(count)
}
impl State {
    fn open_charge(self: Arc<Self>) -> Result<Charge, Error> {
        if self.fault.load(Ordering::Acquire) {
            return Err(Error::Refused);
        }
        let mut old = self.open_live.load(Ordering::Acquire);
        loop {
            if old >= self.open_max {
                return Err(Error::Capacity);
            }
            match self.open_live.compare_exchange_weak(
                old,
                old + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => break,
                Err(next) => old = next,
            }
        }
        // Exactly one existing raw-open invocation; its source-enumerated
        // constructors/owner Boxes were all paid before spawn, not by a new
        // current or an amount/role guess. This is live ownership, no new cap.
        Ok(unsafe {
            Charge::from_prepaid_owner(Box::new(Owner {
                state: ManuallyDrop::new(self),
                family: None,
                released: false,
            }))
        })
    }
}

#[cfg(all(test, not(feature = "storage-browser-measurements")))]
mod tests {
    use super::*;
    static CHECK: AtomicBool = AtomicBool::new(false);
    pub(super) fn before_actual_credit() {
        if CHECK.load(Ordering::Acquire) {
            assert!(
                crate::retained_ingress_allocator::watched_allocation_freed(),
                "independent actual Systemfree BEFORE same aggregate original credit"
            )
        }
    }
    fn supported_raw_source_or_verify_early_refusal() -> bool {
        match tokio::native_current_funding::native_parker_requested_layouts() {
            Ok(_) => true,
            Err(bytes::native_funding::Error::ScopeMismatch) => {
                let aggregate = HdfsAggregate::global();
                let before = aggregate.snapshot();
                assert!(!before.accounting_fault);
                let allocations = crate::retained_ingress_allocator::allocations();
                let result = Prepared::before_spawn();
                let after_allocations = crate::retained_ingress_allocator::allocations();
                assert!(matches!(result, Err(E::CapacityExceeded)));
                assert_eq!(after_allocations, allocations);
                let after = aggregate.snapshot();
                assert_eq!(after.live, before.live);
                assert_eq!(after.peak, before.peak);
                assert_eq!(after.spent, before.spent);
                assert_eq!(after.accounting_fault, before.accounting_fault);
                println!(
                    "RAW_PROCESS_UNSUPPORTED_EARLY_REFUSAL_VERIFIED allocations=0 originalClaims=0 scopePair=absent"
                );
                false
            }
            Err(error) => panic!("unexpected actual native Parker source error: {error:?}"),
        }
    }

    // Financial fixture only: the real beforeSpawn original is exercised here;
    // unsafe source requests supply no production issuer or metadata role.
    fn metadata_bytes(
        scope: &ScopeRef,
        part: bytes::native_funding::H2RawResponseMetadataPart,
        capacity: usize,
    ) -> Result<bytes::BytesMut, Error> {
        let actual = bytes::BytesMut::native_capacity_requested_layouts(capacity)?;
        let ipc = [bytes::native_funding::IpcSubshare {
            layout_index: 0,
            bytes: capacity,
        }];
        let source = unsafe {
            SourceAllocationRequest::from_source(
                bytes::native_funding::SourceOperation::H2RawResponseMetadata(part),
                AllocationRequest {
                    actual: &actual,
                    ipc: bytes::native_funding::IpcCharge::Subshares(&ipc),
                },
            )
        };
        bytes::BytesMut::try_with_native_metadata_capacity_request(capacity, scope, source)
    }
    #[test]
    fn metadata_bytes_part_counts_remain_independent_for_equal_wire_and_field_layouts() {
        use bytes::native_funding::{H2RawResponseMetadataPart as P, SourceOperation as Op};
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        if !supported_raw_source_or_verify_early_refusal() {
            return;
        }
        let baseline = HdfsAggregate::global().snapshot().live;
        let prepared = Prepared::before_spawn().unwrap();
        let (scope, mut keeper) = prepared.activate_parts().unwrap();
        let content_type = b"application/grpc";
        let capacity = content_type.len(); // same complete layout for variable wire and actual value
        let wire = metadata_bytes(&scope, P::Wire, capacity).unwrap();
        let mut value = metadata_bytes(&scope, P::ContentTypeValue, capacity).unwrap();
        value.extend_from_slice(content_type);
        assert!(metadata_bytes(&scope, P::Wire, capacity).is_err());
        assert!(metadata_bytes(&scope, P::ContentTypeValue, capacity).is_err());
        assert!(metadata_bytes(&scope, P::ModeName, capacity).is_err());
        let mut event = None;
        prisena_format_plugin_host::native_raw_job_metadata_visit_layouts(|actual| {
            if actual.len() == 1 {
                event = Some(actual[0]);
            }
        })
        .unwrap();
        let event = [event.expect("the actual one-Cell metadata receive getter")];
        let naked = unsafe {
            SourceAllocationRequest::from_source(
                Op::H2RecvEvent,
                AllocationRequest {
                    actual: &event,
                    ipc: bytes::native_funding::IpcCharge::Control,
                },
            )
        };
        assert!(
            matches!(
                scope.reserve_source_request(naked),
                Err(Error::ScopeMismatch)
            ),
            "a live metadata wire cannot qualify DATA/ordinary receive events"
        );
        let bytes = value.freeze();
        let alias = bytes.clone();
        let pointer = bytes.as_ptr();
        let header = http::HeaderValue::from_maybe_shared(bytes).unwrap();
        assert_eq!(
            header.as_bytes().as_ptr(),
            pointer,
            "actual Bytes survives HeaderValue without an ordinary copy"
        );
        drop(header);
        assert!(metadata_bytes(&scope, P::ContentTypeValue, capacity).is_err());
        drop(alias);
        let value = metadata_bytes(&scope, P::ContentTypeValue, capacity).unwrap();
        drop(value);
        drop(wire);
        drop(scope);
        assert!(keeper.try_retire().unwrap());
        keeper.destroy().unwrap().destroy();
        assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
    }
    #[test]
    fn metadata_owned_name_rejects_foreign_payable_scope_without_refinancing() {
        use bytes::native_funding::H2RawResponseMetadataPart as P;
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        if !supported_raw_source_or_verify_early_refusal() {
            return;
        }
        let baseline = HdfsAggregate::global().snapshot().live;
        let (a, mut ka) = Prepared::before_spawn().unwrap().activate_parts().unwrap();
        let (b, mut kb) = Prepared::before_spawn().unwrap().activate_parts().unwrap();
        let name = "x-prisena-job-channel-source-mode";
        let mut backing = metadata_bytes(&b, P::ModeName, name.len()).unwrap();
        backing.extend_from_slice(name.as_bytes());
        let backing = backing.freeze();
        let alias = backing.clone();
        let pointer = alias.as_ptr();
        assert!(http::HeaderName::try_from_owned_native_lowercase_bytes(backing, &a).is_err());
        assert!(alias.has_only_native_scope(&b));
        assert!(!alias.has_only_native_scope(&a));
        assert_eq!(alias.as_ptr(), pointer);
        // A is payable and still has its complete unused independent family.
        let mut own = metadata_bytes(&a, P::ModeName, name.len()).unwrap();
        own.extend_from_slice(name.as_bytes());
        let own =
            http::HeaderName::try_from_owned_native_lowercase_bytes(own.freeze(), &a).unwrap();
        assert_eq!(own.as_str(), name);
        drop(own);
        drop(alias);
        drop(a);
        drop(b);
        assert!(ka.try_retire().unwrap());
        ka.destroy().unwrap().destroy();
        assert!(kb.try_retire().unwrap());
        kb.destroy().unwrap().destroy();
        assert_eq!(HdfsAggregate::global().snapshot().live, baseline);
    }
    #[test]
    fn fixed_raw_open_pseudos_keep_original_ipc_until_last_alias() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        if !supported_raw_source_or_verify_early_refusal() {
            return;
        }
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        let prepared = Prepared::before_spawn().unwrap();
        assert_eq!(
            aggregate.snapshot().live.ipc_bytes - baseline.ipc_bytes,
            prisena_format_plugin_host::native_raw_job_open_fixed_pseudo_ipc_bytes().unwrap()
                + prisena_format_plugin_host::native_raw_job_metadata_ipc_bytes().unwrap()
        );
        let (scope, mut keeper) = prepared.activate_parts().unwrap();
        let values: [&[u8]; 3] = [
            b"/prisena.format_worker.v2.ControlLane/RunJobs",
            b"http",
            b"prisena-format-worker.invalid",
        ];
        let copy = || {
            values.map(|value| {
                let shares = [bytes::native_funding::IpcSubshare {
                    layout_index: 0,
                    bytes: value.len(),
                }];
                bytes::BytesMut::try_copy_native_request(
                    value,
                    &scope,
                    bytes::native_funding::IpcCharge::Subshares(&shares),
                )
                .unwrap()
                .freeze()
            })
        };
        let first = copy();
        let second = copy();
        let layouts = bytes::BytesMut::native_capacity_requested_layouts(values[0].len()).unwrap();
        for share in [
            bytes::native_funding::IpcSubshare {
                layout_index: 0,
                bytes: values[0].len() - 1,
            },
            bytes::native_funding::IpcSubshare {
                layout_index: 1,
                bytes: values[0].len(),
            },
        ] {
            assert!(
                matches!(
                    scope.reserve_request(AllocationRequest {
                        actual: &layouts,
                        ipc: bytes::native_funding::IpcCharge::Subshares(&[share]),
                    }),
                    Err(Error::ScopeMismatch)
                ),
                "wrong IPC attribution stays refused"
            );
        }
        let mut wrong_layouts = layouts;
        wrong_layouts[0].role = bytes::native_funding::Role::Shared;
        assert!(
            matches!(
                scope.reserve_request(AllocationRequest {
                    actual: &wrong_layouts,
                    ipc: bytes::native_funding::IpcCharge::Subshares(&[
                        bytes::native_funding::IpcSubshare {
                            layout_index: 0,
                            bytes: values[0].len()
                        }
                    ]),
                }),
                Err(Error::ScopeMismatch)
            ),
            "equal size is no layout authority"
        );
        drop(first);
        let alias = second[0].clone();
        drop(second);
        drop(scope);
        assert!(!keeper.try_retire().unwrap());
        assert_eq!(
            aggregate.snapshot().live.ipc_bytes - baseline.ipc_bytes,
            prisena_format_plugin_host::native_raw_job_open_fixed_pseudo_ipc_bytes().unwrap()
                + prisena_format_plugin_host::native_raw_job_metadata_ipc_bytes().unwrap()
        );
        drop(alias);
        assert!(keeper.try_retire().unwrap());
        keeper.destroy().unwrap().destroy();
        assert_eq!(aggregate.snapshot().live, baseline);
    }

    #[test]
    fn fixed_raw_open_headers_use_native_owned_custom_name() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        if !supported_raw_source_or_verify_early_refusal() {
            return;
        }
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        let (scope, mut keeper) = Prepared::before_spawn().unwrap().activate_parts().unwrap();
        let result = (|| {
            let mut headers = http::HeaderMap::try_with_native_capacity(3, 0, &scope)?;
            headers.try_insert_native(
                http::header::CONTENT_TYPE,
                http::HeaderValue::from_static("application/grpc"),
                &scope,
            )?;
            headers.try_insert_native(
                http::header::TE,
                http::HeaderValue::from_static("trailers"),
                &scope,
            )?;
            let unowned = http::HeaderName::from_static("x-prisena-job-channel-source-mode");
            assert!(
                matches!(
                    headers.try_insert_native(
                        unowned,
                        http::HeaderValue::from_static("raw-v1"),
                        &scope
                    ),
                    Err(http::native_funding::Error::Funding(
                        bytes::native_funding::Error::UnknownOwnership
                    ))
                ),
                "the existing unknown custom-name ownership refusal stays closed"
            );
            let name = http::HeaderName::try_from_native_bytes_request(
                b"x-prisena-job-channel-source-mode",
                &scope,
                bytes::native_funding::IpcCharge::Control,
            )?;
            headers.try_insert_native(name, http::HeaderValue::from_static("raw-v1"), &scope)?;
            assert_eq!(headers.len(), 3);
            assert_eq!(
                headers.get("x-prisena-job-channel-source-mode").unwrap(),
                "raw-v1"
            );
            Ok::<(), http::native_funding::Error>(())
        })();
        drop(scope);
        assert!(keeper.try_retire().unwrap());
        keeper.destroy().unwrap().destroy();
        assert_eq!(aggregate.snapshot().live, baseline);
        result.expect("all three fixed opener headers have admitted same-original ownership");
    }

    #[test]
    fn genuine_persistent_raw_source_keeps_original_through_late_alias_and_actual_scope_keeper_work_free()
     {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        if !supported_raw_source_or_verify_early_refusal() {
            println!(
                "RAW_PROCESS_UNSUPPORTED_EARLY_REFUSAL_VERIFIED test=genuine_persistent_raw_source_keeps_original_through_late_alias_and_actual_scope_keeper_work_free"
            );
            return;
        }
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        let prepared = Prepared::before_spawn().unwrap();
        let paid = aggregate.snapshot().live;
        assert!(paid.bytes > baseline.bytes);
        assert_eq!(paid.tasks, baseline.tasks);
        assert_eq!(paid.queued_operations, baseline.queued_operations);
        let (scope, mut keeper) = prepared.activate_parts().unwrap();
        let alias = scope.clone();
        let state = keeper.state.as_ref().unwrap();
        let (_, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<State>())
            .unwrap();
        let arc = Arc::as_ptr(state) as usize - offset;
        let outside = keeper.as_ref() as *const Keeper as usize;
        crate::retained_ingress_allocator::watch_all(&[
            (arc, scope_layout().unwrap()),
            (outside, Layout::new::<Keeper>()),
        ]);
        drop(scope);
        assert!(!keeper.try_retire().unwrap());
        assert_eq!(aggregate.snapshot().live, paid);
        // A real late erased source alias, not a readiness/count refund.
        drop(alias);
        assert!(keeper.try_retire().unwrap());
        CHECK.store(true, Ordering::Release);
        let work = keeper.destroy().unwrap();
        CHECK.store(false, Ordering::Release);
        assert!(crate::retained_ingress_allocator::watched_allocation_freed());
        crate::retained_ingress_allocator::clear();
        assert!(
            aggregate.snapshot().live.bytes > baseline.bytes,
            "outside Work's genuine original remains live"
        );
        let pointer = work.as_ref() as *const dyn NativeJobEventFinalizerWork as *const () as usize;
        crate::retained_ingress_allocator::watch(pointer, Layout::new::<Work>());
        CHECK.store(true, Ordering::Release);
        work.destroy();
        CHECK.store(false, Ordering::Release);
        assert!(crate::retained_ingress_allocator::watched_allocation_freed());
        crate::retained_ingress_allocator::clear();
        assert_eq!(aggregate.snapshot().live, baseline);
    }
    #[test]
    fn genuine_existing_aggregate_zero_room_refuses_before_raw_scope_or_keeper_constructor() {
        let _serial = crate::connection_registry::hdfs_access::tests::TEST_LOCK.blocking_lock();
        if !supported_raw_source_or_verify_early_refusal() {
            println!(
                "RAW_PROCESS_UNSUPPORTED_EARLY_REFUSAL_VERIFIED test=genuine_existing_aggregate_zero_room_refuses_before_raw_scope_or_keeper_constructor"
            );
            return;
        }
        let aggregate = HdfsAggregate::global();
        let baseline = aggregate.snapshot().live;
        let _ = capacity().unwrap(); // source quote, no native constructor
        let maximum =
            prisena_format_plugin_contract::connection_control_base::HOST_AGGREGATE_CEILING
                as usize;
        let mut fill = aggregate
            .reserve_persistent_owned(Layout::from_size_align(maximum - baseline.bytes, 1).unwrap())
            .unwrap();
        let paid = aggregate.snapshot().live;
        let allocations = crate::retained_ingress_allocator::allocations();
        assert!(Prepared::before_spawn().is_err());
        assert_eq!(aggregate.snapshot().live, paid);
        assert_eq!(
            crate::retained_ingress_allocator::allocations(),
            allocations,
            "genuine refusal precedes every scope/keeper/queue/thread constructor"
        );
        fill.retired_after_owned_drop();
        drop(fill);
        assert_eq!(aggregate.snapshot().live, baseline);
    }
}
