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
use std::thread::{ThreadId, current};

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
    thread: ThreadId,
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
            thread: current().id(),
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
        if current().id() != self.thread {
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
        if current().id() != self.thread {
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
        let refusal = if current().id() != self.thread {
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
        if current().id() != self.reader.thread {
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
        if current().id() != self.reader.thread {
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
