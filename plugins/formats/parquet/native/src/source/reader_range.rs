//! The Parquet side of one original blocking producer's Reader range lane.
//!
//! This is an unregistered HD-14 kernel, not HDFS Open admission. The only real
//! channel implementation below delegates to the SDK's exact validated-range,
//! paid quarantine, sealing and post-seal fence. It creates no task, runtime,
//! source grant, retry, staging file, final receipt or publication authority.
//!
//! Construction remains closed until HD-13 supplies actual original Open P/W
//! and imported Host Format loans. That owner must pay this complete adapter,
//! the selected native Mutex, one named boxed future, and the caller's control
//! workspace BEFORE construction, and retain them until the borrowed adapter,
//! Mutex and future backing are actually gone. The channel and returned Bytes
//! already retain their distinct original loans; they are not paid twice here.

use std::alloc::Layout;
use std::future::Future;
use std::ops::Range;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, TryLockError};
use std::task::{Context, Poll};
#[cfg(not(target_os = "macos"))]
use std::thread::{ThreadId, current};
#[derive(Clone, Copy)]
struct ProducerThread {
    #[cfg(target_os = "macos")]
    thread: libc::pthread_t,
    #[cfg(not(target_os = "macos"))]
    thread: ThreadId,
}
// Public pthread_t is an identity only. It is never dereferenced/owned; the
// borrowed adapter dies before producer join, so ID reuse cannot admit a peer.
#[cfg(target_os = "macos")]
unsafe impl Send for ProducerThread {}
#[cfg(target_os = "macos")]
unsafe impl Sync for ProducerThread {}
impl ProducerThread {
    fn current() -> Self {
        Self {
            #[cfg(target_os = "macos")]
            thread: unsafe { libc::pthread_self() },
            #[cfg(not(target_os = "macos"))]
            thread: current().id(),
        }
    }
    fn is_current(self) -> bool {
        #[cfg(target_os = "macos")]
        {
            unsafe { libc::pthread_equal(self.thread, libc::pthread_self()) != 0 }
        }
        #[cfg(not(target_os = "macos"))]
        {
            current().id() == self.thread
        }
    }
}

use bytes::Bytes;
use prisena_format_plugin_contract::reader_range::{self, HEADER_BYTES, MAX_DATA_BYTES};
use prisena_format_worker_runtime::AdapterFailure;
use prisena_format_worker_runtime::source_range::{Error, RangeAuthority, Result};
use prisena_parquet::{ParquetRandomAccess, ParquetRangeFuture};
use prisena_plugin_sdk::range_storage::FundedRangeChannel;

/// Not a qualification or an amount-based payment constructor. There is no
/// production constructor: the real HD-13/SDK Open owner must replace this
/// closed seam with its retained original loans, not a bool or caller quote.
/// It is borrowed only after those loans pay the complete adapter. The borrow
/// lasts through actual adapter/Mutex/future destruction, before the original
/// registered blocking producer joins. The source owner then performs its own
/// Reader finish, Host reap/current-source fence and alias-release gates.
struct OriginalBlockingAdapterHold<P> {
    payment: Option<P>,
    bound: AtomicBool,
    adapter_retired: AtomicBool,
}
impl<P> OriginalBlockingAdapterHold<P> {
    fn claim(&self) -> std::result::Result<(), Failure> {
        self.bound
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| Failure::Funding)
    }
}
impl<P> Drop for OriginalBlockingAdapterHold<P> {
    fn drop(&mut self) {
        if self.bound.load(Ordering::Acquire) && !self.adapter_retired.load(Ordering::Acquire) {
            // Forgotten/unresolved work must retain the ACTUAL original loan,
            // not merely a nonzero diagnostic counter or a retirement flag.
            if let Some(payment) = self.payment.take() {
                std::mem::forget(payment);
            }
        }
    }
}

/// Private and sealed by module visibility. Fake implementations exist only in
/// tests; production cannot replace the SDK's validated token or quarantine.
trait RangeChannel: Send {
    fn len(&self) -> u64;
    fn read(&mut self, range: Range<u64>, control: &mut [u8; HEADER_BYTES]) -> Result<Bytes>;
    fn close(&mut self);
}
impl<A: RangeAuthority> RangeChannel for FundedRangeChannel<A> {
    fn len(&self) -> u64 {
        self.len()
    }
    fn read(&mut self, range: Range<u64>, control: &mut [u8; HEADER_BYTES]) -> Result<Bytes> {
        self.read_range(range, control)
    }
    fn close(&mut self) {
        self.close();
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
enum Failure {
    WrongThread = 1,
    Concurrent = 2,
    InvalidRange = 3,
    InvalidLength = 4,
    Canceled = 5,
    Authority = 6,
    Funding = 7,
    Expired = 8,
    SourceChanged = 9,
    Permission = 10,
    Authentication = 11,
    Unavailable = 12,
    Protocol = 13,
    Closed = 14,
    Limit = 15,
    Clock = 16,
}
impl Failure {
    fn decode(value: u8) -> Option<Self> {
        Some(match value {
            1 => Self::WrongThread,
            2 => Self::Concurrent,
            3 => Self::InvalidRange,
            4 => Self::InvalidLength,
            5 => Self::Canceled,
            6 => Self::Authority,
            7 => Self::Funding,
            8 => Self::Expired,
            9 => Self::SourceChanged,
            10 => Self::Permission,
            11 => Self::Authentication,
            12 => Self::Unavailable,
            13 => Self::Protocol,
            14 => Self::Closed,
            15 => Self::Limit,
            16 => Self::Clock,
            _ => return None,
        })
    }
    fn channel(error: Error) -> Self {
        use reader_range::{Error as Wire, Failure as Peer};
        match error {
            Error::Authority => Self::Authority,
            Error::Funding => Self::Funding,
            Error::Deadline | Error::Contract(Wire::Deadline) => Self::Expired,
            Error::Clock => Self::Clock,
            Error::Limit | Error::Contract(Wire::Limit) => Self::Limit,
            Error::Closed => Self::Closed,
            Error::Io | Error::Eof => Self::Unavailable,
            Error::Contract(Wire::Range) => Self::InvalidRange,
            Error::Contract(Wire::Peer(peer)) => match peer {
                Peer::Canceled => Self::Canceled,
                Peer::Expired => Self::Expired,
                Peer::Unavailable => Self::Unavailable,
                Peer::SourceChanged => Self::SourceChanged,
                Peer::Limit => Self::Limit,
                Peer::Permission => Self::Permission,
                Peer::Authentication => Self::Authentication,
                Peer::Protocol | Peer::Internal => Self::Protocol,
            },
            Error::Contract(_) | Error::Grant(_) | Error::Descriptor => Self::Protocol,
        }
    }
    /// Call only in the final native adapter's already-funded error path.
    /// EVERY leaf error must be mapped here before any product response: the
    /// empty String used inside this closed kernel is not user-facing copy.
    fn into_adapter_failure(self) -> AdapterFailure {
        let code = match self {
            Self::WrongThread => "readerRangeWrongThread",
            Self::Concurrent => "readerRangeBusy",
            Self::InvalidRange => "invalidReadRange",
            Self::InvalidLength => "shortRead",
            Self::Canceled => "operationCanceled",
            Self::Authority => "sourceAuthorityEnded",
            Self::Funding => "readerRangeFundingRefused",
            Self::Expired => "readDeadlineExceeded",
            Self::SourceChanged => "sourceChanged",
            Self::Permission => "sourcePermissionDenied",
            Self::Authentication => "credentialRejected",
            Self::Unavailable | Self::Closed => "sourceReadFailed",
            Self::Protocol => "readerRangeProtocolRefused",
            Self::Limit => "readByteLimit",
            Self::Clock => "readerRangeClockUnavailable",
        };
        AdapterFailure::new(code, "readerRange")
    }
}

struct State<'a, C> {
    channel: &'a mut C,
    control: &'a mut [u8; HEADER_BYTES],
}

struct BlockingParquetRanges<'a, C: RangeChannel, P: Send + Sync> {
    state: Option<Mutex<State<'a, C>>>,
    thread: ProducerThread,
    len: u64,
    pending: AtomicBool,
    failure: AtomicU8,
    retired: bool,
    hold: &'a OriginalBlockingAdapterHold<P>,
}
impl<'a, C: RangeChannel, P: Send + Sync> BlockingParquetRanges<'a, C, P> {
    fn new(
        channel: &'a mut C,
        control: &'a mut [u8; HEADER_BYTES],
        hold: &'a OriginalBlockingAdapterHold<P>,
    ) -> std::result::Result<Self, Failure> {
        hold.claim()?;
        let len = channel.len();
        let state = Mutex::new(State { channel, control });
        // Force the selected native Mutex backing while the original external
        // construction loans remain held. Layouts below do not price that
        // platform allocation, caller stack/driver or original Task themselves.
        drop(state.lock().unwrap_or_else(|poison| poison.into_inner()));
        Ok(Self {
            state: Some(state),
            thread: ProducerThread::current(),
            len,
            pending: AtomicBool::new(false),
            failure: AtomicU8::new(0),
            retired: false,
            hold,
        })
    }
    /// Exact requested Rust layouts, not a constructor, funding or platform
    /// qualification. The original producer must also census its full caller.
    fn layouts() -> (Layout, Layout) {
        (
            Layout::new::<Self>(),
            Layout::new::<ReadFuture<'_, '_, C, P>>(),
        )
    }
    fn failure(&self) -> Option<Failure> {
        Failure::decode(self.failure.load(Ordering::Acquire))
    }
    fn claim_future_slot(&self) -> std::result::Result<(), Failure> {
        #[cfg(test)]
        tests::before_pending_cas(std::ptr::from_ref(self).addr());
        self.pending
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Failure::Concurrent)?;
        // Acquire can observe a foreign destructor's slot release while that
        // destructor still owns the old Box backing. Recheck its earlier
        // sticky stop before allocating a new Box from this slot.
        if let Some(failure) = self.failure() {
            self.pending.store(false, Ordering::Release);
            return Err(failure);
        }
        Ok(())
    }
    fn stop(&self, failure: Failure) {
        let _ =
            self.failure
                .compare_exchange(0, failure as u8, Ordering::AcqRel, Ordering::Acquire);
        match self.state.as_ref().expect("live range adapter").try_lock() {
            Ok(mut state) => state.channel.close(),
            Err(TryLockError::Poisoned(mut poison)) => poison.get_mut().channel.close(),
            // A synchronous in-flight read still owns the original channel and
            // payment. Its authority/deadline governs actual stop; after return
            // the sticky fence below discards its body and closes. No fake join.
            Err(TryLockError::WouldBlock) => {}
        }
    }
    fn read(&self, range: Range<u64>) -> std::result::Result<Bytes, Failure> {
        if !self.thread.is_current() {
            self.stop(Failure::WrongThread);
            return Err(self.failure().unwrap_or(Failure::WrongThread));
        }
        if let Some(failure) = self.failure() {
            return Err(failure);
        }
        let mut state = match self.state.as_ref().expect("live range adapter").try_lock() {
            Ok(state) => state,
            Err(_) => {
                self.stop(Failure::Protocol);
                return Err(self.failure().unwrap_or(Failure::Protocol));
            }
        };
        let expected = (range.end - range.start) as usize; // preflighted before allocation
        let State { channel, control } = &mut *state;
        let result = channel.read(range, control).map_err(Failure::channel);
        let result = match result {
            Ok(bytes) if bytes.len() == expected => Ok(bytes),
            Ok(_) => Err(Failure::InvalidLength),
            Err(failure) => Err(failure),
        };
        // A cancellation concurrent with the actual synchronous call cannot
        // publish a body merely because its transport returned successfully.
        let result = self.failure().map_or(result, Err);
        if let Err(failure) = result {
            let _ = self.failure.compare_exchange(
                0,
                failure as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
            state.channel.close();
        }
        result
    }
    /// Adapter-local retirement only. It leaves the successful original lane
    /// to its caller for ReaderDone and independent Host completion. No source
    /// or result publication is authorized by this method.
    fn retire(mut self) -> std::result::Result<(), Failure> {
        if !self.thread.is_current() {
            self.stop(Failure::WrongThread);
        }
        if self.pending.load(Ordering::Acquire) {
            self.stop(Failure::Concurrent);
        }
        if let Some(failure) = self.failure() {
            return Err(failure);
        }
        self.retired = true;
        Ok(())
    }
}
impl<C: RangeChannel, P: Send + Sync> ParquetRandomAccess for BlockingParquetRanges<'_, C, P> {
    fn len(&self) -> u64 {
        self.len
    }
    fn read_range(&self, range: Range<u64>) -> ParquetRangeFuture<'_> {
        let refusal = if !self.thread.is_current() {
            Some(Failure::WrongThread)
        } else if range.end.checked_sub(range.start).is_none_or(|length| {
            length == 0 || length > MAX_DATA_BYTES as u64 || range.end > self.len
        }) {
            Some(Failure::InvalidRange)
        } else if self.failure().is_some() {
            self.failure()
        } else {
            self.claim_future_slot().err()
        };
        if let Some(failure) = refusal {
            self.stop(failure);
            // Box<ZST> requests no backing. Refusal cannot allocate another
            // pending Future or an unowned String after the one-slot cap.
            return Box::pin(Refused);
        }
        Box::pin(ReadFuture {
            reader: self,
            range: Some(range),
            completed: false,
        })
    }
}
impl<C: RangeChannel, P: Send + Sync> Drop for BlockingParquetRanges<'_, C, P> {
    fn drop(&mut self) {
        if !self.retired {
            self.stop(Failure::Canceled);
        }
        // Physically destroy the native Mutex before permitting the external
        // hold to release. A forgotten Box leaves pending=true; a forgotten
        // adapter never reaches here. Both retain the original owned payment.
        drop(self.state.take());
        if !self.pending.load(Ordering::Acquire) {
            self.hold.adapter_retired.store(true, Ordering::Release);
        }
    }
}

/// Named, one-slot future: synchronous polling is permitted only on the exact
/// original blocking producer thread. It never schedules work itself. Its
/// external loan remains held by the borrowed adapter through actual Box free.
struct ReadFuture<'r, 'a, C: RangeChannel, P: Send + Sync> {
    reader: &'r BlockingParquetRanges<'a, C, P>,
    range: Option<Range<u64>>,
    completed: bool,
}
impl<C: RangeChannel, P: Send + Sync> Future for ReadFuture<'_, '_, C, P> {
    type Output = std::result::Result<Bytes, String>;
    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let Some(range) = this.range.take() else {
            this.reader.stop(Failure::Protocol);
            return Poll::Ready(Err(String::new()));
        };
        this.completed = true;
        Poll::Ready(this.reader.read(range).map_err(|_| String::new()))
    }
}
impl<C: RangeChannel, P: Send + Sync> Drop for ReadFuture<'_, '_, C, P> {
    fn drop(&mut self) {
        if !self.reader.thread.is_current() {
            // A Send future can also be dropped on another thread after a
            // successful original-thread poll. Close before freeing its slot:
            // the original producer must not allocate another paid Box while
            // this foreign thread still owns the old Box's backing.
            self.reader.stop(Failure::WrongThread);
        } else if !self.completed {
            self.reader.stop(Failure::Canceled);
        }
        // The external fixed-slot payment stays with the adapter. Only the
        // creating thread can allocate the next named Future, after this Box's
        // actual destruction returns; other threads take the ZST refusal.
        self.reader.pending.store(false, Ordering::Release);
        #[cfg(test)]
        if !self.reader.thread.is_current() {
            tests::after_foreign_pending_release(std::ptr::from_ref(self.reader).addr());
        }
    }
}
struct Refused;
impl Future for Refused {
    type Output = std::result::Result<Bytes, String>;
    fn poll(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<Self::Output> {
        Poll::Ready(Err(String::new()))
    }
}

#[cfg(test)]
mod tests;

#[cfg(feature = "hdfs-funded-capture")]
pub(super) mod hdfs {
    use super::super::hdfs_capture::{
        CompletedHdfsOpen, HdfsCaptureFunding, HdfsOpenFailure, OpenPreparationError, prepare_open,
    };
    use super::*;
    use prisena_format_worker_runtime::source_range::{
        HdfsRangeAuthority, HdfsReaderInput, hdfs_driver_control_bytes, hdfs_native_mutex_layout,
    };
    use prisena_format_worker_runtime::{
        HdfsControlLoan, HdfsExecutionError, HdfsExecutionHandle, JobExecutionContext,
    };
    use prisena_parquet::capture_funding::CaptureProvenance;
    use prisena_plugin_sdk::range_storage::RangeBufferRegistry;
    use std::num::NonZeroUsize;
    use std::task::Waker;

    type Channel = FundedRangeChannel<HdfsRangeAuthority>;
    type Reader<'a> = BlockingParquetRanges<'a, Channel, HdfsControlLoan>;
    struct PaidCaptureFuture<F> {
        // Actual Box storage dies before its original external WORK subloan.
        future: Pin<Box<F>>,
        _loan: HdfsControlLoan,
    }
    pub(in crate::source) struct KernelControlLayouts {
        /// Runtime's SAME scope/client/single-header prerequisite, not a second
        /// account. Header468 is already included here exactly once.
        pub runtime_driver_bytes: usize,
        pub kernel: [Layout; 4],
        pub capture_future: Layout,
        pub future_wrapper: Layout,
    }
    fn future_layouts<F>(
        _: fn(
            &'static Reader<'static>,
            CaptureProvenance<'static>,
            &'static str,
            &'static prisena_parquet::ParquetOpenBudget,
            &'static HdfsCaptureFunding,
        ) -> F,
    ) -> (Layout, Layout) {
        (Layout::new::<F>(), Layout::new::<PaidCaptureFuture<F>>())
    }
    /// Compiled actual named types only. This is a component census, not the
    /// full original registered task/queue/caller proof or Source qualification.
    pub(in crate::source) fn control_layouts()
    -> std::result::Result<KernelControlLayouts, HdfsExecutionError> {
        let (adapter, range_future) = Reader::<'static>::layouts();
        let (capture_future, future_wrapper) = future_layouts(
            prisena_parquet::capture_funding::capture_for_session_from_random_access::<
                Reader<'static>,
                HdfsCaptureFunding,
            >,
        );
        Ok(KernelControlLayouts {
            runtime_driver_bytes: hdfs_driver_control_bytes()?,
            kernel: [
                adapter,
                range_future,
                Layout::new::<OriginalBlockingAdapterHold<HdfsControlLoan>>(),
                hdfs_native_mutex_layout()?,
            ],
            capture_future,
            future_wrapper,
        })
    }
    fn sum(
        layouts: impl IntoIterator<Item = Layout>,
    ) -> std::result::Result<Layout, HdfsOpenFailure> {
        let mut bytes = 0usize;
        let mut align = 1usize;
        for layout in layouts {
            bytes = bytes
                .checked_add(layout.size())
                .ok_or_else(|| failure("hdfsControlLayout"))?;
            align = align.max(layout.align());
        }
        Layout::from_size_align(bytes, align).map_err(|_| failure("hdfsControlLayout"))
    }
    fn failure(code: &'static str) -> HdfsOpenFailure {
        HdfsOpenFailure::new(code, "readerRange")
    }
    fn open_preparation_failure(error: OpenPreparationError) -> HdfsOpenFailure {
        use crate::document::hdfs_funded::Failure as Model;
        let code = match error {
            OpenPreparationError::Current(HdfsExecutionError::Authority) => "hdfsSourceEnded",
            OpenPreparationError::Current(HdfsExecutionError::Deadline) => "hdfsCaptureDeadline",
            OpenPreparationError::Current(HdfsExecutionError::Capacity) => {
                "hdfsCaptureResourceLimit"
            }
            OpenPreparationError::Current(HdfsExecutionError::Invariant) => "hdfsFundingInvariant",
            OpenPreparationError::Model(Model::Original) => "hdfsDocumentFundingRefused",
            OpenPreparationError::Model(Model::Arithmetic) => "hdfsDocumentLayoutRefused",
            OpenPreparationError::Model(Model::Allocation) => "hdfsDocumentAllocationFailed",
            OpenPreparationError::Model(Model::Capacity) => "hdfsDocumentOutputLimit",
            OpenPreparationError::Model(Model::Model) => "hdfsDocumentInvalid",
            OpenPreparationError::Model(Model::Encoding) => "hdfsDocumentEncodingFailed",
            OpenPreparationError::MissingReceiver => "hdfsOriginalReceiverMissing",
            OpenPreparationError::Response => "hdfsOriginalResponseRefused",
            OpenPreparationError::Registration(_) => "hdfsOriginalValuesRefused",
            OpenPreparationError::UnresolvedPrivateValues => "hdfsPrivateValuesUnresolved",
        };
        failure(code)
    }

    /// Real original-job bridge, called only by the actual registered native
    /// blocking callback. No new Task/runtime, source, payment pool or credential
    /// fallback occurs. SessionStore publication must follow this return.
    pub(in crate::source) fn capture_open(
        input: HdfsReaderInput,
        execution: HdfsExecutionHandle,
        job_context: &JobExecutionContext,
        payload_limit: u64,
        source: CaptureProvenance<'_>,
        session_id: &str,
        policy: &prisena_parquet::ParquetOpenBudget,
    ) -> std::result::Result<CompletedHdfsOpen, HdfsOpenFailure> {
        if !execution.is_same_original(input.execution()) {
            return Err(failure("hdfsOriginalJobMismatch"));
        }
        job_context
            .validate_original_hdfs_execution(&execution)
            .map_err(|_| failure("hdfsOriginalContextMismatch"))?;
        execution
            .check_current()
            .map_err(|_| failure("hdfsSourceEnded"))?;
        // One old Page cache and one new scan block overlap during replacement;
        // footer/tail ranges are copied/dropped before the next allocation. No
        // speculative range/prefetch or third outstanding payload is created.
        let (registry, mut channel) = RangeBufferRegistry::admit_hdfs(
            input,
            NonZeroUsize::new(2).expect("two original range slots"),
        )
        .map_err(|_| failure("hdfsRangeFundingRefused"))?;
        let layouts = control_layouts().map_err(|_| failure("hdfsControlLayout"))?;
        let kernel_loan = execution
            .reserve_control(sum(layouts.kernel)?)
            .map_err(|_| failure("hdfsControlFundingRefused"))?;
        let future_loan = execution
            .reserve_control(sum([layouts.capture_future, layouts.future_wrapper])?)
            .map_err(|_| failure("hdfsControlFundingRefused"))?;
        let hold = OriginalBlockingAdapterHold {
            payment: Some(kernel_loan),
            bound: AtomicBool::new(false),
            adapter_retired: AtomicBool::new(false),
        };
        let mut control = [0u8; HEADER_BYTES]; // same single workspace in runtime minimum
        let reader = Reader::new(&mut channel, &mut control, &hold)
            .map_err(|_| failure("hdfsRangeFundingRefused"))?;
        let funding = HdfsCaptureFunding::original(execution.clone());
        let future = prisena_parquet::capture_funding::capture_for_session_from_random_access(
            &reader, source, session_id, policy, &funding,
        );
        let mut future = PaidCaptureFuture {
            future: Box::pin(future),
            _loan: future_loan,
        };
        // This closed R's every range Future is synchronous Ready on this same
        // blocking thread; all other capture work is synchronous. A noop Waker
        // creates no parker/runtime/task or unpaid scheduler allocation.
        let mut poll_context = Context::from_waker(Waker::noop());
        let captured = match future.future.as_mut().poll(&mut poll_context) {
            Poll::Ready(result) => Some(result),
            Poll::Pending => None,
        };
        // This exact producer never schedules an external task: its only
        // awaited RangeFuture polls synchronously on this thread. Unexpected
        // Pending is a refused producer profile. Drop the pinned future so
        // all in-frame values and its RangeFuture slot physically retire;
        // continue through adapter retirement and the same Finish attempt.
        drop(future);
        let result = captured
            .ok_or_else(|| failure("hdfsSynchronousRangeInvariant"))
            .and_then(|captured| {
                captured.map_err(|error| {
                    if let Some(failure) = reader.failure() {
                        return failure.into_hdfs_open_failure();
                    }
                    use prisena_parquet::capture_funding::CaptureFundingError as Capture;
                    match error {
                        Capture::Owner(HdfsExecutionError::Capacity) => {
                            failure("hdfsCaptureResourceLimit")
                        }
                        Capture::Owner(HdfsExecutionError::Authority) => failure("hdfsSourceEnded"),
                        Capture::Owner(HdfsExecutionError::Deadline) => {
                            failure("hdfsCaptureDeadline")
                        }
                        Capture::Owner(HdfsExecutionError::Invariant) => {
                            failure("hdfsFundingInvariant")
                        }
                        Capture::Invalid(reason) => {
                            HdfsOpenFailure::new("hdfsMetadataProfileRefused", reason)
                        }
                        Capture::Layout => failure("hdfsCaptureLayoutRefused"),
                        Capture::Allocation => failure("hdfsCaptureAllocationFailed"),
                        Capture::Capacity => failure("hdfsCaptureCapacity"),
                        Capture::Format => failure("hdfsCaptureFormatFailed"),
                        Capture::SourceRead => failure("hdfsSourceReadFailed"),
                    }
                })
            });
        let retired = reader.retire().map_err(Failure::into_hdfs_open_failure);
        drop(hold); // actual adapter/Mutex/RangeFuture retirement already returned
        // Prepare the named typed Document and original-owned response privately.
        // Registration retains one combined capture/response observer. This is
        // BEFORE final Finish; no capture/result getter exists until a genuine
        // SAME-operation completion fence is consumed below.
        let prepared = result.and_then(|capture| {
            prepare_open(capture, &funding, job_context, payload_limit)
                .map_err(open_preparation_failure)
        });
        // Even a metadata/parser failure attempts the same finite Reader
        // finish and real Host final completion. A closed/faulted range lane
        // truthfully refuses; Runtime/Host still own final stop/drain/reap.
        let final_result = channel
            .finish(&mut control)
            .map_err(|_| failure("hdfsReaderFinishFailed"))
            .and_then(|reader| {
                reader
                    .complete()
                    .map_err(|_| failure("hdfsHostCompletionFailed"))
            });
        let aliases = registry
            .retire()
            .map_err(|_| failure("hdfsRangeAliasesRemain"));
        let current = execution
            .check_current()
            .map_err(|_| failure("hdfsSourceEnded"));
        let prepared = prepared?;
        retired?;
        let completed = final_result?;
        aliases?;
        current?;
        prepared
            .complete(&execution, completed)
            .map_err(open_preparation_failure)
    }
    #[cfg(test)]
    #[test]
    fn hdfs_internal_failure_paths_keep_inline_owners_without_adapter_strings() {
        use crate::document::hdfs_funded::Failure as Model;
        let failures = [
            OpenPreparationError::Current(HdfsExecutionError::Authority),
            OpenPreparationError::Current(HdfsExecutionError::Deadline),
            OpenPreparationError::Current(HdfsExecutionError::Capacity),
            OpenPreparationError::Current(HdfsExecutionError::Invariant),
            OpenPreparationError::Model(Model::Original),
            OpenPreparationError::Model(Model::Arithmetic),
            OpenPreparationError::Model(Model::Allocation),
            OpenPreparationError::Model(Model::Capacity),
            OpenPreparationError::Model(Model::Model),
            OpenPreparationError::Model(Model::Encoding),
            OpenPreparationError::MissingReceiver,
            OpenPreparationError::Response,
            OpenPreparationError::Registration(HdfsExecutionError::Authority),
            OpenPreparationError::UnresolvedPrivateValues,
        ];
        for error in failures {
            let (failure, calls) =
                crate::retained_allocation_probe::measure(|| open_preparation_failure(error));
            assert_eq!(
                calls, 0,
                "native refusal must not construct unowned AdapterFailure Strings"
            );
            assert!(!failure.code().is_empty());
            assert_eq!(failure.subject(), "readerRange");
        }
        for byte in 1..=16 {
            let (failure, calls) = crate::retained_allocation_probe::measure(|| {
                Failure::decode(byte).unwrap().into_hdfs_open_failure()
            });
            assert_eq!(calls, 0, "range cancellation/closure/refusal stays inline");
            assert_eq!(failure.subject(), "readerRange");
        }
    }
    #[cfg(test)]
    #[test]
    fn compiled_hdfs_control_component_uses_actual_registered_types_without_a_source_ctor() {
        let value = control_layouts().unwrap();
        assert_eq!(
            value.runtime_driver_bytes,
            hdfs_driver_control_bytes().unwrap()
        );
        assert_eq!(value.kernel[0], Reader::<'static>::layouts().0);
        assert_eq!(value.kernel[1], Reader::<'static>::layouts().1);
        assert_eq!(
            value.kernel[2],
            Layout::new::<OriginalBlockingAdapterHold<HdfsControlLoan>>()
        );
        assert_eq!(value.kernel[3], hdfs_native_mutex_layout().unwrap());
        assert!(value.capture_future.size() > 0);
        assert!(value.future_wrapper.size() >= std::mem::size_of::<HdfsControlLoan>());
        let caller = sum(value
            .kernel
            .into_iter()
            .chain([value.capture_future, value.future_wrapper]))
        .unwrap();
        eprintln!(
            "HDFS_PARQUET_CONTROL_COMPONENT runtime_driver={} adapter={} range_future={} hold={} native_mutex={} capture_future={} future_wrapper={} caller_component={}",
            value.runtime_driver_bytes,
            value.kernel[0].size(),
            value.kernel[1].size(),
            value.kernel[2].size(),
            value.kernel[3].size(),
            value.capture_future.size(),
            value.future_wrapper.size(),
            caller.size()
        );
        // This component has no account, imported Source, task registration,
        // accepted profile or native qualification. It is not the full caller.
    }
}

#[cfg(feature = "hdfs-funded-capture")]
impl Failure {
    fn into_hdfs_open_failure(self) -> super::hdfs_capture::HdfsOpenFailure {
        use super::hdfs_capture::HdfsOpenFailure;
        let code = match self {
            Self::WrongThread => "hdfsRangeWrongThread",
            Self::Concurrent => "hdfsRangeConcurrent",
            Self::InvalidRange => "hdfsRangeInvalidRange",
            Self::InvalidLength => "hdfsRangeInvalidLength",
            Self::Canceled => "hdfsRangeCanceled",
            Self::Authority => "hdfsRangeAuthority",
            Self::Funding => "hdfsRangeFunding",
            Self::Expired => "hdfsRangeExpired",
            Self::SourceChanged => "hdfsRangeSourceChanged",
            Self::Permission => "hdfsRangePermission",
            Self::Authentication => "hdfsRangeAuthentication",
            Self::Unavailable => "hdfsRangeUnavailable",
            Self::Protocol => "hdfsRangeProtocol",
            Self::Closed => "hdfsRangeClosed",
            Self::Limit => "hdfsRangeLimit",
            Self::Clock => "hdfsRangeClock",
        };
        HdfsOpenFailure::new(code, "readerRange")
    }
}

#[cfg(test)]
#[test]
fn producer_identity_uses_the_actual_live_thread_and_rejects_a_foreign_drop_thread() {
    let original = ProducerThread::current();
    assert!(original.is_current());
    assert!(
        !std::thread::spawn(move || original.is_current())
            .join()
            .unwrap()
    );
    assert!(original.is_current());
}
