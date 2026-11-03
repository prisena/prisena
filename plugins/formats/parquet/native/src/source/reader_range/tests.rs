//! Adapter design tests. No credentials, FD supply, successful native import,
//! authenticated range token, final Host receipt or Source publication is minted.
use super::*;
use std::sync::Arc;
use std::sync::Barrier;
use std::sync::atomic::AtomicUsize;
use std::task::Waker;

static ORACLE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../test-data/prisena-demo.parquet"
));

#[derive(Default)]
struct Calls {
    reads: AtomicUsize,
    closes: AtomicUsize,
    ranges: Mutex<Vec<Range<u64>>>,
}
enum Reply {
    Oracle,
    Short,
    Failed(Error),
    Held(Arc<Barrier>, Arc<Barrier>),
}
struct FakeChannel {
    len: u64,
    calls: Arc<Calls>,
    reply: Reply,
    closed: bool,
}
impl FakeChannel {
    fn new(reply: Reply) -> Self {
        Self {
            len: ORACLE.len() as u64,
            calls: Arc::new(Calls::default()),
            reply,
            closed: false,
        }
    }
}
impl RangeChannel for FakeChannel {
    fn len(&self) -> u64 {
        self.len
    }
    fn read(&mut self, range: Range<u64>, control: &mut [u8; HEADER_BYTES]) -> Result<Bytes> {
        assert!(!self.closed);
        self.calls.reads.fetch_add(1, Ordering::SeqCst);
        self.calls.ranges.lock().unwrap().push(range.clone());
        control[0] = 0x17;
        match &self.reply {
            Reply::Failed(error) => return Err(*error),
            Reply::Held(entered, release) => {
                entered.wait();
                release.wait();
            }
            Reply::Oracle | Reply::Short => {}
        }
        let end = range.end as usize - usize::from(matches!(self.reply, Reply::Short));
        Ok(Bytes::from_static(&ORACLE[range.start as usize..end]))
    }
    fn close(&mut self) {
        if !self.closed {
            self.closed = true;
            self.calls.closes.fetch_add(1, Ordering::SeqCst);
        }
    }
}
struct FixtureLoan(Arc<AtomicUsize>);
impl Drop for FixtureLoan {
    fn drop(&mut self) {
        assert_eq!(self.0.fetch_sub(1, Ordering::SeqCst), 1);
    }
}
fn hold() -> OriginalBlockingAdapterHold<FixtureLoan> {
    // An actual finite fixture loan, not a production import or qualification.
    OriginalBlockingAdapterHold {
        payment: Some(FixtureLoan(Arc::new(AtomicUsize::new(1)))),
        bound: AtomicBool::new(false),
        adapter_retired: AtomicBool::new(false),
    }
}
fn poll(mut future: ParquetRangeFuture<'_>) -> std::result::Result<Bytes, String> {
    let mut context = Context::from_waker(Waker::noop());
    match future.as_mut().poll(&mut context) {
        Poll::Ready(result) => result,
        Poll::Pending => panic!("the adapter cannot spawn or defer its synchronous range"),
    }
}
fn read(
    reader: &impl ParquetRandomAccess,
    range: Range<u64>,
) -> std::result::Result<Bytes, String> {
    poll(reader.read_range(range))
}

#[test]
fn actual_parquet_capture_uses_bounded_fake_ranges_without_source_or_final_receipt() {
    let mut channel = FakeChannel::new(Reply::Oracle);
    let calls = Arc::clone(&channel.calls);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    // This runtime drives only the trusted fixture's real leaf parser on this
    // same test thread. The backend itself owns no runtime/task/producer.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let (subject, overview) = runtime
        .block_on(prisena_parquet::inspect_parquet_file_from_random_access(
            &reader,
            prisena_parquet::RemoteParquetOverviewProvenance {
                source_name: "oracle.parquet".into(),
                source_path: "fixture:range".into(),
                source_revision: "fixture-only".into(),
                modified_at: "2026-11-03T00:00:00Z".into(),
            },
            1,
            &prisena_parquet::ParquetOpenBudget::default(),
        ))
        .unwrap();
    assert_eq!(overview.row_count, 6000);
    assert_eq!(overview.row_group_count, 12);
    assert_eq!(overview.file_size, ORACLE.len() as u64);
    assert_eq!(reader.failure(), None);
    reader.retire().unwrap();
    assert_eq!(calls.closes.load(Ordering::SeqCst), 0);
    assert!(calls.reads.load(Ordering::SeqCst) > 1);
    assert!(calls.ranges.lock().unwrap().iter().all(|r| r.start < r.end
        && r.end <= ORACLE.len() as u64
        && r.end - r.start <= MAX_DATA_BYTES as u64));
    assert_eq!(control[0], 0x17);
    // A captured subject is parser evidence; this test neither registers a
    // Session nor supplies the independent Host completion publication gate.
    drop(subject);
}

#[test]
fn exact_bytes_and_aliases_survive_local_adapter_retirement_without_implicit_finish() {
    let mut channel = FakeChannel::new(Reply::Oracle);
    let calls = Arc::clone(&channel.calls);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    assert_eq!(reader.len(), ORACLE.len() as u64);
    let value = read(&reader, 0..4).unwrap();
    let alias = value.clone();
    assert_eq!(value.as_ref(), b"PAR1");
    assert_eq!(read(&reader, 4..8).unwrap().as_ref(), &ORACLE[4..8]);
    reader.retire().unwrap();
    assert_eq!(calls.closes.load(Ordering::SeqCst), 0);
    drop(value);
    assert_eq!(alias.as_ref(), b"PAR1");
    assert_eq!(control[0], 0x17);
}

#[test]
fn invalid_ranges_refuse_before_channel_and_remain_sticky() {
    for (start, end) in [
        (0, 0),
        (4, 3),
        (0, ORACLE.len() as u64 + 1),
        (u64::MAX, 0),
        (0, MAX_DATA_BYTES as u64 + 1),
    ] {
        let range = start..end;
        let mut channel = FakeChannel::new(Reply::Oracle);
        channel.len = u64::MAX;
        if range.end == ORACLE.len() as u64 + 1 {
            channel.len = ORACLE.len() as u64;
        }
        let calls = Arc::clone(&channel.calls);
        let mut control = [0; HEADER_BYTES];
        let hold = hold();
        let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
        assert_eq!(read(&reader, range), Err(String::new()));
        assert_eq!(reader.failure(), Some(Failure::InvalidRange));
        assert_eq!(read(&reader, 0..4), Err(String::new()));
        assert_eq!(calls.reads.load(Ordering::SeqCst), 0);
        assert_eq!(calls.closes.load(Ordering::SeqCst), 1);
        assert_eq!(reader.retire(), Err(Failure::InvalidRange));
    }
}

#[test]
fn a_short_body_never_escapes_and_does_not_retry() {
    let mut channel = FakeChannel::new(Reply::Short);
    let calls = Arc::clone(&channel.calls);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    assert_eq!(read(&reader, 0..4), Err(String::new()));
    assert_eq!(reader.failure(), Some(Failure::InvalidLength));
    assert!(read(&reader, 0..4).is_err());
    assert_eq!(calls.reads.load(Ordering::SeqCst), 1);
    assert_eq!(calls.closes.load(Ordering::SeqCst), 1);
}

#[test]
fn named_future_has_one_slot_and_rejection_has_zero_sized_backing() {
    assert_eq!(std::mem::size_of::<Refused>(), 0);
    let (adapter, future) = BlockingParquetRanges::<FakeChannel, FixtureLoan>::layouts();
    assert_eq!(
        adapter,
        Layout::new::<BlockingParquetRanges<'_, FakeChannel, FixtureLoan>>()
    );
    assert_eq!(
        future,
        Layout::new::<ReadFuture<'_, '_, FakeChannel, FixtureLoan>>()
    );
    let mut channel = FakeChannel::new(Reply::Oracle);
    let calls = Arc::clone(&channel.calls);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    let first = reader.read_range(0..4);
    assert!(reader.pending.load(Ordering::SeqCst));
    let second = reader.read_range(4..8);
    assert_eq!(poll(second), Err(String::new()));
    assert_eq!(poll(first), Err(String::new()));
    assert_eq!(reader.failure(), Some(Failure::Concurrent));
    assert!(!reader.pending.load(Ordering::SeqCst));
    assert_eq!(calls.reads.load(Ordering::SeqCst), 0);
}

#[test]
fn dropping_an_unpolled_future_cancels_without_io() {
    let mut channel = FakeChannel::new(Reply::Oracle);
    let calls = Arc::clone(&channel.calls);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    drop(reader.read_range(0..4));
    assert_eq!(reader.failure(), Some(Failure::Canceled));
    assert_eq!(calls.reads.load(Ordering::SeqCst), 0);
    assert_eq!(calls.closes.load(Ordering::SeqCst), 1);
    assert_eq!(reader.retire(), Err(Failure::Canceled));
}

#[test]
fn calling_from_another_thread_refuses_before_allocating_or_reading() {
    let mut channel = FakeChannel::new(Reply::Oracle);
    let calls = Arc::clone(&channel.calls);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    std::thread::scope(|scope| {
        scope
            .spawn(|| {
                assert_eq!(read(&reader, 0..4), Err(String::new()));
            })
            .join()
            .unwrap()
    });
    assert_eq!(reader.failure(), Some(Failure::WrongThread));
    assert!(!reader.pending.load(Ordering::SeqCst));
    assert_eq!(calls.reads.load(Ordering::SeqCst), 0);
}

#[test]
fn moving_a_send_future_to_another_thread_does_not_move_blocking_io() {
    let mut channel = FakeChannel::new(Reply::Oracle);
    let calls = Arc::clone(&channel.calls);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    let future = reader.read_range(0..4);
    std::thread::scope(|scope| {
        scope
            .spawn(move || {
                assert_eq!(poll(future), Err(String::new()));
            })
            .join()
            .unwrap()
    });
    assert_eq!(reader.failure(), Some(Failure::WrongThread));
    assert_eq!(calls.reads.load(Ordering::SeqCst), 0);
}

#[test]
fn a_completed_future_dropped_on_another_thread_closes_before_reusing_the_slot() {
    let mut channel = FakeChannel::new(Reply::Oracle);
    let calls = Arc::clone(&channel.calls);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    let mut future = reader.read_range(0..4);
    let mut context = Context::from_waker(Waker::noop());
    assert!(matches!(
        future.as_mut().poll(&mut context),
        Poll::Ready(Ok(_))
    ));
    std::thread::scope(|scope| scope.spawn(move || drop(future)).join().unwrap());
    assert_eq!(reader.failure(), Some(Failure::WrongThread));
    assert_eq!(read(&reader, 4..8), Err(String::new()));
    assert_eq!(calls.reads.load(Ordering::SeqCst), 1);
    assert_eq!(calls.closes.load(Ordering::SeqCst), 1);
}

#[test]
fn cancellation_during_a_synchronous_read_discards_its_returned_body() {
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let mut channel = FakeChannel::new(Reply::Held(Arc::clone(&entered), Arc::clone(&release)));
    let calls = Arc::clone(&channel.calls);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    std::thread::scope(|scope| {
        let canceler = scope.spawn(|| {
            entered.wait();
            reader.stop(Failure::Canceled);
            // stop returns without pretending that the blocked read joined.
            assert_eq!(calls.closes.load(Ordering::SeqCst), 0);
            release.wait();
        });
        assert_eq!(read(&reader, 0..4), Err(String::new()));
        canceler.join().unwrap();
    });
    assert_eq!(reader.failure(), Some(Failure::Canceled));
    assert_eq!(calls.reads.load(Ordering::SeqCst), 1);
    assert_eq!(calls.closes.load(Ordering::SeqCst), 1);
    assert_eq!(reader.retire(), Err(Failure::Canceled));
}

#[test]
fn raw_adapter_drop_closes_but_does_not_mint_a_final_receipt() {
    let mut channel = FakeChannel::new(Reply::Oracle);
    let calls = Arc::clone(&channel.calls);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    assert_eq!(read(&reader, 0..4).unwrap().as_ref(), b"PAR1");
    drop(reader);
    assert_eq!(calls.closes.load(Ordering::SeqCst), 1);
}

#[test]
fn channel_failures_are_sticky_and_the_outer_mapping_never_exposes_empty_errors() {
    use reader_range::{Error as Wire, Failure as Peer};
    let cases = [
        (Error::Authority, Failure::Authority),
        (Error::Funding, Failure::Funding),
        (Error::Deadline, Failure::Expired),
        (Error::Clock, Failure::Clock),
        (Error::Io, Failure::Unavailable),
        (Error::Eof, Failure::Unavailable),
        (Error::Closed, Failure::Closed),
        (Error::Limit, Failure::Limit),
        (
            Error::Contract(Wire::Peer(Peer::SourceChanged)),
            Failure::SourceChanged,
        ),
        (
            Error::Contract(Wire::Peer(Peer::Canceled)),
            Failure::Canceled,
        ),
        (
            Error::Contract(Wire::Peer(Peer::Permission)),
            Failure::Permission,
        ),
        (
            Error::Contract(Wire::Peer(Peer::Authentication)),
            Failure::Authentication,
        ),
        (Error::Contract(Wire::Frame), Failure::Protocol),
    ];
    for (error, failure) in cases {
        let mut channel = FakeChannel::new(Reply::Failed(error));
        let calls = Arc::clone(&channel.calls);
        let mut control = [0; HEADER_BYTES];
        let hold = hold();
        let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
        assert_eq!(read(&reader, 0..4), Err(String::new()));
        assert_eq!(reader.failure(), Some(failure));
        let product_failure = reader
            .failure()
            .expect("consume before product response")
            .into_adapter_failure();
        assert!(!product_failure.code.is_empty());
        assert_eq!(product_failure.subject, "readerRange");
        assert!(read(&reader, 4..8).is_err());
        assert_eq!(calls.reads.load(Ordering::SeqCst), 1);
        assert_eq!(calls.closes.load(Ordering::SeqCst), 1);
        assert_eq!(reader.retire(), Err(failure));
    }
}

#[test]
fn original_fixture_loan_retires_only_after_actual_adapter_and_future_destruction() {
    let mut channel = FakeChannel::new(Reply::Oracle);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let used = Arc::clone(&hold.payment.as_ref().unwrap().0);
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    let mut future = reader.read_range(0..4);
    let mut context = Context::from_waker(Waker::noop());
    assert!(matches!(
        future.as_mut().poll(&mut context),
        Poll::Ready(Ok(_))
    ));
    assert_eq!(used.load(Ordering::SeqCst), 1);
    assert!(reader.pending.load(Ordering::SeqCst));
    drop(future); // actual Box deallocation returns before local retirement
    assert_eq!(used.load(Ordering::SeqCst), 1);
    reader.retire().unwrap(); // actual Mutex destruction returns before hold
    assert!(hold.adapter_retired.load(Ordering::SeqCst));
    assert_eq!(used.load(Ordering::SeqCst), 1);
    drop(hold);
    assert_eq!(used.load(Ordering::SeqCst), 0);
}

#[test]
fn forgotten_unpolled_or_ready_future_keeps_the_actual_fixture_loan_nonzero() {
    for completed in [false, true] {
        let mut channel = FakeChannel::new(Reply::Oracle);
        let mut control = [0; HEADER_BYTES];
        let hold = hold();
        let used = Arc::clone(&hold.payment.as_ref().unwrap().0);
        let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
        let mut future = reader.read_range(0..4);
        if completed {
            let mut context = Context::from_waker(Waker::noop());
            assert!(matches!(
                future.as_mut().poll(&mut context),
                Poll::Ready(Ok(_))
            ));
        }
        std::mem::forget(future);
        assert_eq!(reader.retire(), Err(Failure::Concurrent));
        assert!(!hold.adapter_retired.load(Ordering::SeqCst));
        drop(hold);
        // The leaked finite loan is the actual guard, not a forged zero report.
        assert_eq!(used.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn forgotten_adapter_retains_the_original_fixture_loan() {
    let mut channel = FakeChannel::new(Reply::Oracle);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let used = Arc::clone(&hold.payment.as_ref().unwrap().0);
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    assert_eq!(read(&reader, 0..4).unwrap().as_ref(), b"PAR1");
    std::mem::forget(reader);
    assert!(!hold.adapter_retired.load(Ordering::SeqCst));
    drop(hold);
    assert_eq!(used.load(Ordering::SeqCst), 1);
}

#[test]
fn local_retirement_cannot_move_to_another_thread() {
    let mut channel = FakeChannel::new(Reply::Oracle);
    let calls = Arc::clone(&channel.calls);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    std::thread::scope(|scope| {
        scope
            .spawn(move || {
                assert_eq!(reader.retire(), Err(Failure::WrongThread));
            })
            .join()
            .unwrap()
    });
    assert_eq!(calls.reads.load(Ordering::SeqCst), 0);
    assert_eq!(calls.closes.load(Ordering::SeqCst), 1);
}

// These hooks change no production state or Layout. The first stops the
// original producer after its old failure check but before its pending CAS.
// The second holds the foreign destructor AFTER pending release and BEFORE
// Drop returns, so the original Box backing still physically exists.
struct DropInterleaving {
    begin_drop: Barrier,
    foreign_released_slot: Barrier,
    allow_drop_return: Barrier,
}
static DROP_INTERLEAVING: Mutex<Option<(usize, Arc<DropInterleaving>)>> = Mutex::new(None);
struct DropInterleavingRegistration;
impl Drop for DropInterleavingRegistration {
    fn drop(&mut self) {
        DROP_INTERLEAVING.lock().unwrap().take();
    }
}
fn interleaving_for(reader: usize) -> Option<Arc<DropInterleaving>> {
    DROP_INTERLEAVING
        .lock()
        .unwrap()
        .as_ref()
        .filter(|(target, _)| *target == reader)
        .map(|(_, hook)| Arc::clone(hook))
}
pub(super) fn before_pending_cas(reader: usize) {
    if let Some(hook) = interleaving_for(reader) {
        hook.begin_drop.wait();
        hook.foreign_released_slot.wait();
    }
}
pub(super) fn after_foreign_pending_release(reader: usize) {
    if let Some(hook) = interleaving_for(reader) {
        hook.foreign_released_slot.wait();
        hook.allow_drop_return.wait();
    }
}

#[test]
fn foreign_drop_between_failure_check_and_slot_cas_cannot_allocate_a_second_box() {
    let mut channel = FakeChannel::new(Reply::Oracle);
    let calls = Arc::clone(&channel.calls);
    let mut control = [0; HEADER_BYTES];
    let hold = hold();
    let used = Arc::clone(&hold.payment.as_ref().unwrap().0);
    let reader = BlockingParquetRanges::new(&mut channel, &mut control, &hold).unwrap();
    let mut old = reader.read_range(0..4);
    let mut context = Context::from_waker(Waker::noop());
    assert!(matches!(
        old.as_mut().poll(&mut context),
        Poll::Ready(Ok(_))
    ));
    assert!(std::mem::size_of_val(old.as_ref().get_ref()) > 0);
    let old_drop_returned = AtomicBool::new(false);
    let hook = Arc::new(DropInterleaving {
        begin_drop: Barrier::new(2),
        foreign_released_slot: Barrier::new(2),
        allow_drop_return: Barrier::new(2),
    });
    {
        let mut registration = DROP_INTERLEAVING.lock().unwrap();
        assert!(registration.is_none());
        *registration = Some((std::ptr::from_ref(&reader).addr(), Arc::clone(&hook)));
    }
    let registration = DropInterleavingRegistration;
    let (
        new_backing,
        old_returned_at_allocation,
        pending_after_allocation,
        failure_at_allocation,
        used_at_allocation,
        result,
    ) = std::thread::scope(|scope| {
        let dropping = scope.spawn(|| {
            hook.begin_drop.wait();
            drop(old);
            old_drop_returned.store(true, Ordering::SeqCst);
        });
        // The hook pauses this call immediately after failure==0. The foreign
        // Drop then sets WrongThread and pending=false, and remains suspended.
        let next = reader.read_range(4..8);
        let backing = std::mem::size_of_val(next.as_ref().get_ref());
        let returned = old_drop_returned.load(Ordering::SeqCst);
        let pending = reader.pending.load(Ordering::SeqCst);
        let failure = reader.failure();
        let live = used.load(Ordering::SeqCst);
        eprintln!(
            "HD14_DROP_INTERLEAVING old_drop_returned={returned} new_future_requested_bytes={backing} pending={pending} failure={failure:?} original_fixture_loan={live}"
        );
        // Release and join BEFORE assertions, including on the red candidate:
        // a failed overlap assertion must not strand the scoped Drop thread.
        hook.allow_drop_return.wait();
        dropping.join().unwrap();
        drop(registration);
        let result = poll(next);
        (backing, returned, pending, failure, live, result)
    });
    assert!(
        !old_returned_at_allocation,
        "the old Box must still be inside Drop"
    );
    assert_eq!(failure_at_allocation, Some(Failure::WrongThread));
    assert_eq!(used_at_allocation, 1);
    assert_eq!(
        new_backing, 0,
        "a second nonzero Future backing overlapped the old Box under one original loan"
    );
    assert!(
        !pending_after_allocation,
        "the unallocated rejected slot must be released"
    );
    assert_eq!(result, Err(String::new()));
    assert_eq!(calls.reads.load(Ordering::SeqCst), 1);
    assert_eq!(calls.closes.load(Ordering::SeqCst), 1);
    assert_eq!(reader.retire(), Err(Failure::WrongThread));
    assert_eq!(used.load(Ordering::SeqCst), 1);
    drop(hold);
    assert_eq!(used.load(Ordering::SeqCst), 0);
}
