use super::*;
use crate::operation::host_native_base::{NativeHostBaseLoan, NativeHostBasePayer};
use std::sync::atomic::AtomicUsize;
#[derive(Default)]
struct Seen {
    borrowed: AtomicUsize,
    reserved: AtomicUsize,
    sealed: AtomicUsize,
    dropped: AtomicUsize,
}
struct Current(Arc<Seen>, Option<NativeRetainedCurrentProfile>);
struct Loan;
impl NativeRetainedCurrentLoan for Loan {
    fn poison_original(&self) {}
}
impl NativeHostBaseLoan for Loan {
    fn poison_original(&self) {}
}
impl NativeHostBasePayer for Current {
    type Loan = Loan;
    fn check_current(&self) -> Result<()> {
        Ok(())
    }
    fn matches(&self, _: &dyn std::any::Any) -> bool {
        false
    }
    fn reserve(&self, _: Layout) -> Result<Loan> {
        self.0.reserved.fetch_add(1, Ordering::AcqRel);
        Ok(Loan)
    }
}
impl NativeRetainedCurrentFunding for Current {
    type Loan = Loan;
    fn prepare_source_scope(
        &self,
        physical: NativeRetainedCurrentHostScope<Self::Loan>,
    ) -> std::result::Result<
        NativeRetainedCurrentSourceScope,
        (E, NativeRetainedCurrentHostScope<Self::Loan>),
    > {
        Err((E::FailedPrecondition, physical))
    }
    fn request(&self) -> NativeRetainedCurrentRequest<'_> {
        self.0.borrowed.fetch_add(1, Ordering::AcqRel);
        NativeRetainedCurrentRequest {
            worker_epoch: "native-cleanup-epoch",
            window: "window-test",
            operation: "lifecycle.project",
            session: "session-test",
            private_json: b"{}",
        }
    }
    fn absolute_deadline_ns(&self) -> u64 {
        crate::diagnostic_monotonic_ns() + 1_000_000_000
    }
    fn expected_profile(&self) -> Option<NativeRetainedCurrentProfile> {
        self.1
    }
    fn check_current(&self) -> Result<()> {
        Ok(())
    }
    fn reserve_host(&self, _: Layout, _: usize) -> Result<Loan> {
        self.0.reserved.fetch_add(1, Ordering::AcqRel);
        Ok(Loan)
    }
    fn reserve_worker(&self, _: usize, _: usize) -> Result<Loan> {
        self.0.reserved.fetch_add(1, Ordering::AcqRel);
        Ok(Loan)
    }
    fn reserve_future_host(&self, _: Layout, _: usize) -> Result<Loan> {
        Err(E::FailedPrecondition)
    }
    fn seal_new_reservations(&mut self) {
        self.0.sealed.fetch_add(1, Ordering::AcqRel);
    }
    fn poison_original(&self) {}
}
impl Drop for Current {
    fn drop(&mut self) {
        self.0.dropped.fetch_add(1, Ordering::AcqRel);
    }
}
#[test]
fn missing_independent_profile_refuses_before_request_copy_any_payment_or_native_io_and_returns_custody()
 {
    let connection = super::super::tests::reader_cleanup_test_connection();
    let (lane, peer) = UnixDatagram::pair().unwrap();
    peer.set_nonblocking(true).unwrap();
    connection.attach_descriptor_lane(lane);
    let seen = Arc::new(Seen::default());
    let outcome = connection.prepare_retained_current(Current(seen.clone(), None));
    let failed = match outcome {
        Err(failed) => failed,
        Ok(_) => panic!("unqualified current manufactured success"),
    };
    assert_eq!(failed.error(), E::FailedPrecondition);
    assert_eq!(seen.borrowed.load(Ordering::Acquire), 0);
    assert_eq!(seen.reserved.load(Ordering::Acquire), 0);
    assert_eq!(seen.sealed.load(Ordering::Acquire), 1);
    assert_eq!(seen.dropped.load(Ordering::Acquire), 0);
    assert_eq!(
        peer.recv(&mut [0; FRAME_BYTES]).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    drop(failed);
    assert_eq!(seen.dropped.load(Ordering::Acquire), 1);
}

fn original_frame(transfer: &'static str, stream: u32) -> [u8; FRAME_BYTES] {
    let mut bytes = [0; FRAME_BYTES];
    Frame {
        kind: Kind::Prepare,
        ordinal: 0,
        worker_epoch: "epoch-test",
        window: "window-test",
        operation: "parquet.document",
        session: "session-test",
        transfer,
        current_nonce: [stream as u8; 32],
        current_profile_digest: [2; 32],
        absolute_deadline_ns: 1,
        encoded_request_bytes: 2,
        encoded_request_sha256: [3; 32],
        live_predebited_bytes: 4096,
        ipc_predebited_bytes: 2048,
        connection_epoch: 1,
        reserved_stream_id: stream,
    }
    .encode(&mut bytes)
    .unwrap();
    bytes
}
fn response_frame(expected: &[u8; FRAME_BYTES], kind: Kind) -> [u8; FRAME_BYTES] {
    let mut bytes = [0; FRAME_BYTES];
    let mut frame = Frame::decode(expected, 0).unwrap();
    frame.kind = kind;
    frame.ordinal = match kind {
        Kind::Prepare | Kind::Ready | Kind::Rejected => 0,
        Kind::ValuesRetired => 1,
        Kind::ControlRetired => 2,
    };
    frame.encode(&mut bytes).unwrap();
    bytes
}
fn state(expected: [u8; FRAME_BYTES]) -> Arc<State> {
    Arc::new(State {
        connection: std::sync::Weak::new(),
        expected: std::sync::OnceLock::from(expected),
        current_nonce: Frame::decode(&expected, 0).unwrap().current_nonce,
        sequence: Frame::decode(&expected, 0)
            .unwrap()
            .transfer
            .rsplit('-')
            .next()
            .unwrap()
            .parse()
            .unwrap(),
        published: AtomicBool::new(false),
        phase: AtomicU8::new(REGISTERED),
        values: AtomicBool::new(false),
        control: AtomicBool::new(false),
        host_physical: AtomicBool::new(false),
        wake_retired: AtomicBool::new(false),
        fault: AtomicBool::new(false),
    })
}
struct CountLoan(Arc<AtomicUsize>);
impl NativeRetainedCurrentLoan for CountLoan {
    fn poison_original(&self) {}
}
impl Drop for CountLoan {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }
}
fn pending(
    state: &Arc<State>,
    debt: &Arc<LocalDebt<CountLoan>>,
    returned: &Arc<AtomicUsize>,
) -> Box<dyn Pending> {
    Box::new(Node {
        next: None,
        state: Some(state.clone()),
        local: Some(debt.clone()),
        host: Some(ManuallyDrop::new(CountLoan(returned.clone()))),
        worker: Some(ManuallyDrop::new(CountLoan(returned.clone()))),
        source_keeper: None,
        wake_scope: None,
    })
}
#[test]
fn ready_rejected_and_ordered_worker_notices_do_not_return_host_or_worker_credit() {
    for first in [Kind::Ready, Kind::Rejected] {
        let state = state(original_frame("projection-1-1", 3));
        let local = Arc::new(LocalDebt::new());
        let returned = Arc::new(AtomicUsize::new(0));
        let node = pending(&state, &local, &returned);
        state.phase.store(POSSIBLY_SENT, Ordering::Release);
        node.reverse(&response_frame(state.expected().unwrap(), first))
            .unwrap();
        assert!(!node.can_finish());
        node.reverse(&response_frame(
            state.expected().unwrap(),
            Kind::ValuesRetired,
        ))
        .unwrap();
        node.reverse(&response_frame(
            state.expected().unwrap(),
            Kind::ControlRetired,
        ))
        .unwrap();
        assert!(!node.can_finish());
        assert_eq!(returned.load(Ordering::Acquire), 0);
        // Synthetic local values have actually gone; no native physical scope
        // proof is minted by any reverse frame above.
        local.accept(Fees { head: None });
        state.host_physical.store(true, Ordering::Release);
        assert!(
            !node.can_finish(),
            "live local Arc aliases still own shells"
        );
        drop(local);
        drop(state);
        assert!(node.can_finish());
        node.finish().unwrap();
        assert_eq!(returned.load(Ordering::Acquire), 2);
    }
}
#[test]
fn reverse_replay_order_or_foreign_stream_faults_the_actual_pending_current() {
    for case in 0..4 {
        let state = state(original_frame("projection-1-1", 3));
        let local = Arc::new(LocalDebt::new());
        let returned = Arc::new(AtomicUsize::new(0));
        let node = pending(&state, &local, &returned);
        state.phase.store(POSSIBLY_SENT, Ordering::Release);
        let bad = match case {
            0 => response_frame(state.expected().unwrap(), Kind::ControlRetired),
            1 => response_frame(state.expected().unwrap(), Kind::ValuesRetired),
            2 => {
                node.reverse(&response_frame(state.expected().unwrap(), Kind::Ready))
                    .unwrap();
                response_frame(state.expected().unwrap(), Kind::Ready)
            }
            _ => response_frame(&original_frame("projection-1-1", 5), Kind::Ready),
        };
        assert!(node.reverse(&bad).is_err());
        assert!(state.fault.load(Ordering::Acquire));
        local.accept(Fees { head: None });
        state.host_physical.store(true, Ordering::Release);
        node.reaped();
        drop(local);
        drop(state);
        assert!(!node.can_finish());
        drop(node);
        assert_eq!(returned.load(Ordering::Acquire), 0);
    }
}
#[test]
fn sole_format_reap_does_not_claim_host_physical_scope_or_local_backing() {
    let state = state(original_frame("projection-1-1", 3));
    let local = Arc::new(LocalDebt::new());
    let returned = Arc::new(AtomicUsize::new(0));
    let node = pending(&state, &local, &returned);
    node.reaped();
    assert!(state.values.load(Ordering::Acquire));
    assert!(state.control.load(Ordering::Acquire));
    assert!(!state.host_physical.load(Ordering::Acquire));
    assert!(!node.can_finish());
    drop(local);
    drop(state);
    assert!(!node.can_finish());
    drop(node);
    assert_eq!(returned.load(Ordering::Acquire), 0);
}
#[test]
fn unpublished_install_refusal_returns_custody_until_all_real_local_shells_are_destroyed() {
    let expected = original_frame("projection-1-1", 3);
    let first_state = state(expected);
    let first_debt = Arc::new(LocalDebt::new());
    let returned = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::default();
    assert!(
        registry
            .install(pending(&first_state, &first_debt, &returned))
            .is_ok()
    );
    let refused_state = state(expected);
    let refused_debt = Arc::new(LocalDebt::new());
    let (error, refused) = match registry.install(pending(&refused_state, &refused_debt, &returned))
    {
        Err(refused) => refused,
        Ok(()) => panic!("duplicate nonce must refuse with owning node"),
    };
    assert_eq!(error, E::Conflict);
    assert_eq!(returned.load(Ordering::Acquire), 0);
    refused_debt.accept(Fees { head: None });
    drop(refused_debt);
    drop(refused_state);
    assert!(refused.cancel_unpublished().is_ok());
    assert_eq!(returned.load(Ordering::Acquire), 2);
    assert!(registry.pending());
}
#[test]
fn same_descriptor_send_is_nonblocking_and_preserves_prepare_order() {
    let (host, worker) = UnixDatagram::pair().unwrap();
    worker.set_nonblocking(true).unwrap();
    let returned = Arc::new(AtomicUsize::new(0));
    let earlier = state(original_frame("projection-1-1", 3));
    let later = state(original_frame("projection-1-2", 5));
    let earlier_debt = Arc::new(LocalDebt::new());
    let later_debt = Arc::new(LocalDebt::new());
    let mut registry = Registry::default();
    assert!(
        registry
            .install(pending(&earlier, &earlier_debt, &returned))
            .is_ok()
    );
    assert!(
        registry
            .install(pending(&later, &later_debt, &returned))
            .is_ok()
    );
    assert!(!registry.try_send(&later, &host).unwrap());
    assert_eq!(
        worker.recv(&mut [0; FRAME_BYTES]).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert!(registry.try_send(&earlier, &host).unwrap());
    let mut received = [0; FRAME_BYTES];
    assert_eq!(worker.recv(&mut received).unwrap(), FRAME_BYTES);
    assert_eq!(received, *earlier.expected().unwrap());
    assert!(registry.try_send(&later, &host).unwrap());
    assert_eq!(worker.recv(&mut received).unwrap(), FRAME_BYTES);
    assert_eq!(received, *later.expected().unwrap());
    assert!(registry.try_send(&later, &host).is_err());
    assert_eq!(returned.load(Ordering::Acquire), 0);
}
#[test]
fn unpublished_backing_is_physically_destroyed_before_its_exact_fee_chain_returns() {
    let returned = Arc::new(AtomicUsize::new(0));
    let fees = Fees {
        head: Some(Box::new(Fee {
            next: None,
            loan: Some(ManuallyDrop::new(CountLoan(returned.clone()))),
        })),
    };
    let state = state(original_frame("projection-1-1", 3));
    let local = Arc::new(LocalDebt::new());
    let node = pending(&state, &local, &returned);
    let backing = BackingOwner(Some(Box::new(Backing {
        operation: api::CurrentOperation::Projection,
        request: None,
        encoded: Some(vec![1, 2]),
        output: Some(Vec::with_capacity(32)),
        fees,
        published: false,
        state: Some(state.clone()),
        local: Some(local.clone()),
    })));
    assert_eq!(returned.load(Ordering::Acquire), 0);
    drop(backing);
    assert!(state.host_physical.load(Ordering::Acquire));
    assert!(local.returned.load(Ordering::Acquire));
    assert_eq!(returned.load(Ordering::Acquire), 0);
    drop(local);
    drop(state);
    assert!(node.cancel_unpublished().is_ok());
    assert_eq!(returned.load(Ordering::Acquire), 3);
}

#[test]
fn ordinary_bulk_gate_releases_at_existing_service_enqueue_before_pending_response() {
    use tower::Service;
    struct PendingDispatch(Arc<AtomicUsize>);
    impl Service<tonic::codegen::http::Request<tonic::body::Body>> for PendingDispatch {
        type Response = ();
        type Error = std::convert::Infallible;
        type Future = std::future::Pending<std::result::Result<(), Self::Error>>;
        fn poll_ready(
            &mut self,
            _: &mut std::task::Context<'_>,
        ) -> std::task::Poll<std::result::Result<(), Self::Error>> {
            std::task::Poll::Ready(Ok(()))
        }
        fn call(&mut self, _: tonic::codegen::http::Request<tonic::body::Body>) -> Self::Future {
            self.0.fetch_add(1, Ordering::AcqRel);
            std::future::pending()
        }
    }
    let connection = super::super::tests::reader_cleanup_test_connection();
    let enqueued = Arc::new(AtomicUsize::new(0));
    let gate = connection.inner.bulk.lock().unwrap();
    let mut service = super::super::BulkDispatch {
        channel: PendingDispatch(enqueued.clone()),
        gate: Some(gate),
    };
    assert!(connection.inner.bulk.try_lock().is_err());
    let response = service.call(tonic::codegen::http::Request::new(
        tonic::body::Body::empty(),
    ));
    assert_eq!(enqueued.load(Ordering::Acquire), 1);
    assert!(connection.inner.bulk.try_lock().is_ok());
    // This ordinary request's response remains pending while a current or
    // another ordinary callback may acquire the original enqueue gate.
    drop(response);
}

#[test]
fn caller_supplied_profile_cannot_enable_host_closed_native_family_before_payment_or_io() {
    let connection = super::super::tests::reader_cleanup_test_connection();
    let (lane, peer) = UnixDatagram::pair().unwrap();
    peer.set_nonblocking(true).unwrap();
    connection.attach_descriptor_lane(lane);
    let seen = Arc::new(Seen::default());
    // Test-only descriptor: production fields are private and the selected
    // Host family remains None regardless of a caller's expected descriptor.
    let profile = NativeRetainedCurrentProfile {
        operation: api::CurrentOperation::Projection,
        digest: [1; 32],
        delegated_live_bytes: 4096,
        delegated_ipc_bytes: 2048,
        maximum_response_bytes: 128,
    };
    let failure = match connection.prepare_retained_current(Current(seen.clone(), Some(profile))) {
        Err(failure) => failure,
        Ok(_) => panic!("caller descriptor enabled a closed native family"),
    };
    assert_eq!(failure.error(), E::FailedPrecondition);
    assert_eq!(seen.borrowed.load(Ordering::Acquire), 1);
    assert_eq!(seen.reserved.load(Ordering::Acquire), 0);
    assert_eq!(seen.sealed.load(Ordering::Acquire), 1);
    assert_eq!(seen.dropped.load(Ordering::Acquire), 0);
    assert_eq!(
        peer.recv(&mut [0; FRAME_BYTES]).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    drop(failure);
    assert_eq!(seen.dropped.load(Ordering::Acquire), 1);
}

#[test]
fn unproven_unpublished_cleanup_returns_exact_node_to_existing_registry_custody() {
    let state = state(original_frame("projection-1-1", 3));
    let local = Arc::new(LocalDebt::new());
    let returned = Arc::new(AtomicUsize::new(0));
    let node = pending(&state, &local, &returned);
    local.accept(Fees { head: None });
    // Both actual control aliases still exist, so consuming cleanup must refuse
    // with the same owning envelope rather than silently forgetting its debt.
    let (_, node) = match node.cancel_unpublished() {
        Err(owned) => owned,
        Ok(()) => panic!("live shells refuse"),
    };
    assert_eq!(returned.load(Ordering::Acquire), 0);
    let mut registry = Registry::default();
    registry.quarantine(node);
    assert!(registry.pending());
    assert!(state.fault.load(Ordering::Acquire));
    drop(state);
    drop(local);
    assert!(registry.take_complete().is_none());
    drop(registry);
    assert_eq!(returned.load(Ordering::Acquire), 0);
}

#[test]
fn quarantined_refused_node_cannot_shadow_existing_current_reverse_delivery() {
    let expected = original_frame("projection-1-1", 3);
    let accepted = state(expected);
    let accepted_debt = Arc::new(LocalDebt::new());
    let refused = state(expected);
    let refused_debt = Arc::new(LocalDebt::new());
    let returned = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::default();
    assert!(
        registry
            .install(pending(&accepted, &accepted_debt, &returned))
            .is_ok()
    );
    registry.quarantine(pending(&refused, &refused_debt, &returned));
    accepted.phase.store(POSSIBLY_SENT, Ordering::Release);
    registry
        .reverse(&response_frame(&expected, Kind::Ready))
        .unwrap();
    assert_eq!(accepted.phase.load(Ordering::Acquire), READY);
    assert_eq!(refused.phase.load(Ordering::Acquire), QUARANTINED);
    assert_eq!(returned.load(Ordering::Acquire), 0);
}

struct PhysicalLoan(Arc<AtomicUsize>);
impl NativeRetainedCurrentLoan for PhysicalLoan {
    fn poison_original(&self) {}
}
impl Drop for PhysicalLoan {
    fn drop(&mut self) {
        assert!(
            super::super::retirement::tests::both_freed(),
            "original current loan returned before actual System shell deallocation"
        );
        self.0.fetch_add(1, Ordering::AcqRel);
    }
}
fn physical_node(
    state: &Arc<State>,
    local: &Arc<LocalDebt<PhysicalLoan>>,
    returned: &Arc<AtomicUsize>,
) -> Box<dyn Pending> {
    Box::new(Node {
        next: None,
        state: Some(state.clone()),
        local: Some(local.clone()),
        host: Some(ManuallyDrop::new(PhysicalLoan(returned.clone()))),
        worker: Some(ManuallyDrop::new(PhysicalLoan(returned.clone()))),
        source_keeper: None,
        wake_scope: None,
    })
}
fn arc_allocation<T>(value: &Arc<T>) -> usize {
    let (_, offset) = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<T>())
        .unwrap();
    (Arc::as_ptr(value) as usize).checked_sub(offset).unwrap()
}
#[test]
fn actual_system_backing_and_fee_envelopes_are_freed_before_original_current_loans() {
    let returned = Arc::new(AtomicUsize::new(0));
    let state = state(original_frame("projection-1-1", 3));
    let local = Arc::new(LocalDebt::new());
    let node = physical_node(&state, &local, &returned);
    let fee = Box::new(Fee {
        next: None,
        loan: Some(ManuallyDrop::new(PhysicalLoan(returned.clone()))),
    });
    let fee_pointer = (&*fee as *const Fee<PhysicalLoan>) as usize;
    let backing = Box::new(Backing {
        operation: api::CurrentOperation::Projection,
        request: None,
        encoded: Some(vec![1, 2]),
        output: Some(Vec::with_capacity(32)),
        fees: Fees { head: Some(fee) },
        published: false,
        state: Some(state.clone()),
        local: Some(local.clone()),
    });
    let backing_pointer = (&*backing as *const Backing<PhysicalLoan>) as usize;
    let _watch = super::super::retirement::tests::watch_two(backing_pointer, fee_pointer);
    assert!(!super::super::retirement::tests::both_freed());
    drop(BackingOwner(Some(backing)));
    assert_eq!(returned.load(Ordering::Acquire), 0);
    drop(local);
    drop(state);
    assert!(node.cancel_unpublished().is_ok());
    assert!(super::super::retirement::tests::both_freed());
    assert_eq!(returned.load(Ordering::Acquire), 3);
    super::super::retirement::tests::clear_two();
}
#[test]
fn actual_system_state_and_local_arc_shells_are_freed_before_original_current_loans() {
    let returned = Arc::new(AtomicUsize::new(0));
    let state = state(original_frame("projection-1-1", 3));
    let local = Arc::new(LocalDebt::new());
    let node = physical_node(&state, &local, &returned);
    let _watch =
        super::super::retirement::tests::watch_two(arc_allocation(&state), arc_allocation(&local));
    state.values.store(true, Ordering::Release);
    state.control.store(true, Ordering::Release);
    state.host_physical.store(true, Ordering::Release);
    local.accept(Fees { head: None });
    drop(state);
    drop(local);
    assert!(!super::super::retirement::tests::both_freed());
    node.finish().unwrap();
    assert!(super::super::retirement::tests::both_freed());
    assert_eq!(returned.load(Ordering::Acquire), 2);
    super::super::retirement::tests::clear_two();
}
#[test]
fn actual_system_pending_box_is_freed_before_original_current_loans() {
    let returned = Arc::new(AtomicUsize::new(0));
    let state = state(original_frame("projection-1-1", 3));
    let local = Arc::new(LocalDebt::new());
    let concrete = Box::new(Node {
        next: None,
        state: Some(state.clone()),
        local: Some(local.clone()),
        host: Some(ManuallyDrop::new(PhysicalLoan(returned.clone()))),
        worker: Some(ManuallyDrop::new(PhysicalLoan(returned.clone()))),
        source_keeper: None,
        wake_scope: None,
    });
    let node_pointer = (&*concrete as *const Node<PhysicalLoan>) as usize;
    let _watch = super::super::retirement::tests::watch_two(node_pointer, arc_allocation(&local));
    local.accept(Fees { head: None });
    drop(state);
    drop(local);
    assert!(!super::super::retirement::tests::both_freed());
    assert!(concrete.cancel_unpublished().is_ok());
    assert!(super::super::retirement::tests::both_freed());
    assert_eq!(returned.load(Ordering::Acquire), 2);
    super::super::retirement::tests::clear_two();
}

fn unbound_state(sequence: u64) -> Arc<State> {
    Arc::new(State {
        connection: std::sync::Weak::new(),
        expected: std::sync::OnceLock::new(),
        current_nonce: [sequence as u8; 32],
        sequence,
        published: AtomicBool::new(false),
        phase: AtomicU8::new(REGISTERED),
        values: AtomicBool::new(false),
        control: AtomicBool::new(false),
        host_physical: AtomicBool::new(false),
        wake_retired: AtomicBool::new(false),
        fault: AtomicBool::new(false),
    })
}
#[test]
fn actual_pre_reserve_registry_custody_needs_no_placeholder_stream_or_frame() {
    let (host, worker) = UnixDatagram::pair().unwrap();
    worker.set_nonblocking(true).unwrap();
    let state = unbound_state(1);
    let local = Arc::new(LocalDebt::new());
    let returned = Arc::new(AtomicUsize::new(0));
    let node = pending(&state, &local, &returned);
    let mut registry = Registry::default();
    assert!(registry.install(node).is_ok());
    assert!(registry.pending());
    assert_eq!(state.expected(), Err(E::FailedPrecondition));
    assert_eq!(registry.try_send(&state, &host), Err(E::FailedPrecondition));
    assert_eq!(
        worker.recv(&mut [0; FRAME_BYTES]).unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    assert_eq!(state.phase.load(Ordering::Acquire), REGISTERED);
    assert_eq!(returned.load(Ordering::Acquire), 0);
}
#[test]
fn pre_frame_native_publication_cannot_use_unpublished_host_refund_on_timeout() {
    let state = unbound_state(1);
    let local = Arc::new(LocalDebt::new());
    let returned = Arc::new(AtomicUsize::new(0));
    let node = pending(&state, &local, &returned);
    state.published.store(true, Ordering::Release);
    let backing = BackingOwner(Some(Box::new(Backing {
        operation: api::CurrentOperation::Projection,
        request: None,
        encoded: None,
        output: None,
        fees: Fees {
            head: Some(Box::new(Fee {
                next: None,
                loan: Some(ManuallyDrop::new(CountLoan(returned.clone()))),
            })),
        },
        published: true,
        state: Some(state.clone()),
        local: Some(local.clone()),
    })));
    // Models a reserve future timing out before returning any genuine ID. The
    // actual pre-reserve registry remains the original loan's owning custodian.
    drop(backing);
    state.retire_unpublished_worker();
    assert_eq!(state.phase.load(Ordering::Acquire), NO_PREPARE);
    assert!(state.expected.get().is_none());
    assert!(state.values.load(Ordering::Acquire));
    assert!(state.control.load(Ordering::Acquire));
    assert!(!state.host_physical.load(Ordering::Acquire));
    drop(state);
    drop(local);
    assert!(!node.can_finish());
    let (_, node) = match node.cancel_unpublished() {
        Err(owned) => owned,
        Ok(()) => panic!("published native scope refuses refund"),
    };
    let mut registry = Registry::default();
    registry.quarantine(node);
    assert!(registry.pending());
    assert_eq!(returned.load(Ordering::Acquire), 0);
}
#[test]
fn never_prepared_source_debt_does_not_block_next_real_descriptor_prepare() {
    let (host, worker) = UnixDatagram::pair().unwrap();
    worker.set_nonblocking(true).unwrap();
    let earlier = unbound_state(1);
    earlier.published.store(true, Ordering::Release);
    earlier.retire_unpublished_worker();
    let later = state(original_frame("projection-1-2", 5));
    let earlier_debt = Arc::new(LocalDebt::new());
    let later_debt = Arc::new(LocalDebt::new());
    let returned = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::default();
    assert!(
        registry
            .install(pending(&earlier, &earlier_debt, &returned))
            .is_ok()
    );
    assert!(
        registry
            .install(pending(&later, &later_debt, &returned))
            .is_ok()
    );
    assert!(registry.try_send(&later, &host).unwrap());
    let mut received = [0; FRAME_BYTES];
    assert_eq!(worker.recv(&mut received).unwrap(), FRAME_BYTES);
    assert_eq!(received, *later.expected().unwrap());
    assert!(!earlier.host_physical.load(Ordering::Acquire));
    assert_eq!(returned.load(Ordering::Acquire), 0);
}

#[test]
fn existing_registry_drain_retains_the_actual_scope_keeper_box_while_physical_is_unknown() {
    struct HeldKeeper {
        // SAME denied-source identity retained in this actual opaque keeper.
        // This fixture never reserves or returns source credit.
        _scope: bytes::native_funding::ScopeRef,
        polled: Arc<AtomicUsize>,
        poisoned: Arc<AtomicUsize>,
        dropped: Arc<AtomicUsize>,
    }
    impl Drop for HeldKeeper {
        fn drop(&mut self) {
            self.dropped.fetch_add(1, Ordering::AcqRel);
        }
    }
    // This fixture NEVER claims a physical success. It proves the actual
    // opaque Box is retained by the existing registry while source proof lacks.
    unsafe impl NativeRetainedCurrentScopeKeeper for HeldKeeper {
        fn try_retire(
            self: Box<Self>,
        ) -> std::result::Result<(), Box<dyn NativeRetainedCurrentScopeKeeper>> {
            self.polled.fetch_add(1, Ordering::AcqRel);
            Err(self)
        }
        fn poison_original(&self) {
            self.poisoned.fetch_add(1, Ordering::AcqRel);
        }
    }
    let state = state(original_frame("projection-1-1", 3));
    let local = Arc::new(LocalDebt::new());
    let returned = Arc::new(AtomicUsize::new(0));
    let polled = Arc::new(AtomicUsize::new(0));
    let poisoned = Arc::new(AtomicUsize::new(0));
    let dropped = Arc::new(AtomicUsize::new(0));
    let mut registry = Registry::default();
    assert!(registry.install(pending(&state, &local, &returned)).is_ok());
    let scope = status_scope();
    let keeper = Box::new(HeldKeeper {
        _scope: scope.clone(),
        polled: polled.clone(),
        poisoned: poisoned.clone(),
        dropped: dropped.clone(),
    });
    assert!(registry.install_scope_keeper(&state, keeper, scope).is_ok());
    local.accept(Fees { head: None });
    state.values.store(true, Ordering::Release);
    state.control.store(true, Ordering::Release);
    state.host_physical.store(true, Ordering::Release);
    drop(state);
    drop(local);
    for expected in 1..=2 {
        assert!(registry.take_complete().is_none());
        assert_eq!(polled.load(Ordering::Acquire), expected);
        assert_eq!(dropped.load(Ordering::Acquire), 0);
        assert_eq!(returned.load(Ordering::Acquire), 0);
    }
    drop(registry);
    assert!(poisoned.load(Ordering::Acquire) > 0);
    assert_eq!(dropped.load(Ordering::Acquire), 0);
    assert_eq!(returned.load(Ordering::Acquire), 0);
}

#[test]
fn panicking_original_poison_cannot_destroy_the_actual_keeper_envelope() {
    struct PanickingKeeper(Arc<AtomicUsize>, bytes::native_funding::ScopeRef);
    impl Drop for PanickingKeeper {
        fn drop(&mut self) {
            let _same_source = &self.1;
            self.0.fetch_add(1, Ordering::AcqRel);
        }
    }
    // This fixture never supplies physical proof or original currency. Its
    // poison panic must leave the actual Keeper Box retained by the caller.
    unsafe impl NativeRetainedCurrentScopeKeeper for PanickingKeeper {
        fn try_retire(
            self: Box<Self>,
        ) -> std::result::Result<(), Box<dyn NativeRetainedCurrentScopeKeeper>> {
            Err(self)
        }
        fn poison_original(&self) {
            panic!("fixture original poison");
        }
    }
    let state = state(original_frame("projection-1-1", 3));
    let local = Arc::new(LocalDebt::new());
    let returned = Arc::new(AtomicUsize::new(0));
    let dropped = Arc::new(AtomicUsize::new(0));
    let mut node = pending(&state, &local, &returned);
    let scope = status_scope();
    assert!(
        node.install_scope_keeper(
            Box::new(PanickingKeeper(dropped.clone(), scope.clone())),
            scope
        )
        .is_ok()
    );
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(node)));
    assert!(panic.is_err());
    assert_eq!(dropped.load(Ordering::Acquire), 0);
    assert_eq!(returned.load(Ordering::Acquire), 0);
}

// Physical-order cases only, no native current/profile/account qualification.
// Same private caller returns only ScalarE while F/Backing holds its fees.
struct DeniedStatusScope;
unsafe impl bytes::native_funding::AllocationScope for DeniedStatusScope {
    fn reserve(
        &self,
        _: &[bytes::native_funding::RequestedLayout],
    ) -> std::result::Result<bytes::native_funding::Charge, bytes::native_funding::Error> {
        Err(bytes::native_funding::Error::ScopeMismatch)
    }
}
fn status_scope() -> bytes::native_funding::ScopeRef {
    unsafe { bytes::native_funding::ScopeRef::from_prepaid_scope(Arc::new(DeniedStatusScope)) }
}
fn status_fee(returned: &Arc<AtomicUsize>) -> Fees<PhysicalLoan> {
    Fees {
        head: Some(Box::new(Fee {
            next: None,
            loan: Some(ManuallyDrop::new(PhysicalLoan(returned.clone()))),
        })),
    }
}
#[test]
fn unused_native_decode_status_real_system_box_free_before_source_fee_credit() {
    let returned = Arc::new(AtomicUsize::new(0));
    // Existing outside fee-node owner is ready before the actual Status ctor.
    let fees = status_fee(&returned);
    let failure = tonic::Status::new(tonic::Code::DataLoss, String::new());
    let status = failure.native_status_backing_address();
    let fee = (&**fees.head.as_ref().unwrap() as *const Fee<PhysicalLoan>) as usize;
    let _serial = super::super::retirement::tests::watch_two(status, fee);
    let decoder = super::super::native_encoded_chunk::DecoderSource::new(status_scope(), failure);
    assert!(!super::super::retirement::tests::both_freed());
    drop(decoder);
    assert_eq!(returned.load(Ordering::Acquire), 0);
    fees.release();
    assert_eq!(returned.load(Ordering::Acquire), 1);
    assert!(super::super::retirement::tests::both_freed());
    super::super::retirement::tests::clear_two();
}
#[test]
fn decoder_error_status_stays_paid_through_retention_and_real_system_free_at_scalar_map_error() {
    let returned = Arc::new(AtomicUsize::new(0));
    let fees = status_fee(&returned);
    let failure = tonic::Status::new(tonic::Code::DataLoss, String::new());
    let status = failure.native_status_backing_address();
    let fee = (&**fees.head.as_ref().unwrap() as *const Fee<PhysicalLoan>) as usize;
    let _serial = super::super::retirement::tests::watch_two(status, fee);
    let mut decoder =
        super::super::native_encoded_chunk::DecoderSource::new(status_scope(), failure);
    let mut ordinary = bytes::Bytes::from_static(b"unfunded");
    let error = decoder.decode_source(&mut ordinary).unwrap_err();
    assert_eq!(error.code(), tonic::Code::DataLoss);
    assert_eq!(
        ordinary.as_ref(),
        b"unfunded",
        "reject before any owned copy"
    );
    drop(decoder);
    assert_eq!(
        returned.load(Ordering::Acquire),
        0,
        "returned Status still retained outside decoder"
    );
    assert!(!super::super::retirement::tests::both_freed());
    // Exact private Host caller consumes returned Status and emits scalar E.
    let scalar: Result<()> = Err(error).map_err(|_| E::WorkerLost);
    assert_eq!(scalar.unwrap_err(), E::WorkerLost);
    assert_eq!(
        returned.load(Ordering::Acquire),
        0,
        "Backing/current fee still held after scalar mapping"
    );
    fees.release();
    assert_eq!(returned.load(Ordering::Acquire), 1);
    assert!(super::super::retirement::tests::both_freed());
    super::super::retirement::tests::clear_two();
}
