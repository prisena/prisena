//! One bounded synchronous, source-neutral bridge for Parquet range consumers.
//!
//! Call from the original already-paid registered blocking producer. This does
//! not implement ParquetRandomAccess's async scheduling or create its own task,
//! runtime, mutex, output lease, fake source grant or final completion receipt.

use std::ops::Range;

use bytes::Bytes;
use prisena_format_plugin_contract::reader_range::{HEADER_BYTES, MAX_DATA_BYTES};
use prisena_format_worker_runtime::source_range::{
    AwaitHostCompletion, Client, Error, RangeAuthority, Result, ValidatedRange,
};

/// One private already-paid quarantine. Implement only in the actual native
/// resource adapter: backing, controller, output/error/Bytes-control ownership
/// must be prepaid under original local AND aggregate accounts before allocate.
/// `range_storage` provides concrete original-Task storage behind an opaque
/// native Host partition import type whose production construction stays closed.
pub trait RangeQuarantine: Send {
    /// A stable, exclusive, initialized extent of exactly the requested length.
    /// It remains hidden from result/Arrow consumers until `seal` succeeds.
    fn writable(&mut self) -> &mut [u8];
    /// Preserve backing/control payment through EVERY actual Bytes/Arrow alias.
    /// In particular Bytes::from_owner's private Box frees AFTER its T::drop;
    /// putting the sole control payment only inside that T is insufficient.
    /// This operation may not copy into unpaid Vec or reconstruct a debit.
    fn seal(self, validated: &ValidatedRange) -> Result<Bytes>;
}

/// Actual original-account storage policy. This trait creates no allowance and
/// has no anonymous/always-success fallback. All source/lifetime payments belong
/// to its concrete installed native caller, whose construction is still pending.
pub trait RangeBuffers {
    type Quarantine: RangeQuarantine;
    fn allocate_quarantine(&mut self, offset: u64, bytes: usize) -> Result<Self::Quarantine>;
}

pub struct BlockingRanges<A: RangeAuthority, B: RangeBuffers> {
    channel: Client<A>,
    buffers: B,
}
impl<A: RangeAuthority, B: RangeBuffers> BlockingRanges<A, B> {
    /// Takes an already attached native channel and an actual original-account
    /// buffer policy; a caller string/URL/regular-file FD cannot construct one.
    pub fn new(channel: Client<A>, buffers: B) -> Self {
        Self { channel, buffers }
    }
    pub fn len(&self) -> u64 {
        self.channel.len()
    }
    pub fn is_empty(&self) -> bool {
        self.channel.is_empty()
    }

    /// Exactly one 1..=8MiB interval, no prefetch, chunk reordering or full-file
    /// staging. The caller must own the original blocking task and its join.
    /// `control` is original-funded storage rather than an implicit heap buffer.
    pub fn read_range(
        &mut self,
        range: Range<u64>,
        control: &mut [u8; HEADER_BYTES],
    ) -> Result<Bytes> {
        let result = self.read_inner(range, control);
        if result.is_err() {
            self.channel.close();
        }
        result
    }
    fn read_inner(&mut self, range: Range<u64>, control: &mut [u8; HEADER_BYTES]) -> Result<Bytes> {
        let length = range
            .end
            .checked_sub(range.start)
            .filter(|value| *value > 0 && *value <= MAX_DATA_BYTES as u64)
            .ok_or(Error::Contract(
                prisena_format_plugin_contract::reader_range::Error::Range,
            ))?;
        let length = usize::try_from(length).map_err(|_| Error::Limit)?;
        self.channel.preflight(range.start, length)?;
        let mut quarantine = self.buffers.allocate_quarantine(range.start, length)?;
        if quarantine.writable().len() != length {
            return Err(Error::Funding);
        }
        let verified = self
            .channel
            .read_into(range.start, quarantine.writable(), control)?;
        // The unique token is obtainable only after the full exact body, its
        // request echo and current authority/deadline all passed.
        if verified.offset() != range.start || verified.bytes() != length {
            return Err(Error::Funding);
        }
        let bytes = quarantine.seal(&verified)?;
        if bytes.len() != length {
            return Err(Error::Funding);
        }
        // Sealing may allocate, block or yield to scheduling. Recheck the
        // exact original completed range AFTER it; never extend its deadline.
        self.channel.recheck_completed(&verified)?;
        Ok(bytes)
    }
    pub fn close(&mut self) {
        self.channel.close();
    }
    pub fn finish(self, control: &mut [u8; HEADER_BYTES]) -> Result<AwaitHostCompletion<A>> {
        let Self { channel, buffers } = self;
        drop(buffers);
        channel.finish(control)
    }
}
