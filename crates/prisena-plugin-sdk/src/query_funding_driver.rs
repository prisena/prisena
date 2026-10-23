//! Requested-Layout upper for SDK-owned controls of the one-slot source driver.
//!
//! Selected source: Tokio1.53.1/no parking_lot/loom/tokio_unstable, DF55.1,
//! Rust1.98.1/aarch64 macOS. This does NOT purchase opaque engine TaskCells,
//! JoinSet/tracer/type-erasure wrappers or global scheduler/thread bookkeeping.
//! Those remain the existing engine/runtime lifetime, not a source/RSS claim.
//! SourceProducer's named payload contribution is paid separately from that
//! transport. Dynamic Arrow/format-error payloads require their own real leases.
use crate::query_funding::{FundingError, arc_layout};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::error::Result;
use std::mem::{align_of, size_of};
use std::sync::Mutex;

type Message = Result<RecordBatch>;
// Tokio mpsc/chan.rs7 fields: Tx CachePadded128, AtomicWaker CachePadded128,
// Notify40, bounded Semaphore56, two usize counters and RxFields32.
// For all5040 field orders, padded Chan<=640/align128; exact ArcInner header
// extends16 to128, yielding768. This is a field-layout bound, not a margin or
// a measured private ABI. Upgrade/revalidate these frozen source terms together.
const CHANNEL_ARC_UPPER: usize = 768;
const NATIVE_CHANNEL_MUTEXES: usize = 2 * 64;
pub(crate) fn driver_controls<P, C, S>(
    error_bytes: usize,
) -> std::result::Result<usize, FundingError> {
    if !cfg!(all(target_os = "macos", target_pointer_width = "64"))
        || size_of::<usize>() != 8
        || align_of::<Message>() > 8
        || size_of::<tokio::sync::Notify>() != 40
        || size_of::<Mutex<([usize; 2], bool)>>() != 40
        || size_of::<tokio::sync::Semaphore>() != 48
    {
        return Err(FundingError::Platform);
    }
    // block.rs Header is four pointer-width fields. A block holds32 inline
    // Message slots despite capacity1. Exactly one serial actual sender, no
    // exposed sending clones, and capacity1 bound live/recycled overlap to2
    // blocks (including crossing32/64 and close); never assume one-slot storage.
    let block = size_of::<Message>()
        .checked_mul(32)
        .and_then(|n| n.checked_add(32))
        .ok_or(FundingError::ControlStorage)?;
    CHANNEL_ARC_UPPER
        .checked_add(block.checked_mul(2).ok_or(FundingError::ControlStorage)?)
        .and_then(|n| n.checked_add(NATIVE_CHANNEL_MUTEXES))
        .and_then(|n| n.checked_add(arc_layout::<C>().ok()?))
        .and_then(|n| n.checked_add(size_of::<S>()))
        .and_then(|n| n.checked_add(size_of::<P>()))
        .and_then(|n| n.checked_add(error_bytes))
        .ok_or(FundingError::ControlStorage)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn align(n: usize, a: usize) -> usize {
        n.div_ceil(a) * a
    }
    fn permutations(fields: &[(usize, usize); 7], used: u8, offset: usize, peak: &mut usize) {
        if used == 127 {
            *peak = (*peak).max(align(offset, 128));
            return;
        }
        for (i, (size, alignment)) in fields.iter().enumerate() {
            if used & (1 << i) == 0 {
                permutations(
                    fields,
                    used | (1 << i),
                    align(offset, *alignment) + size,
                    peak,
                );
            }
        }
    }
    #[test]
    fn channel_bound_covers_every_source_field_order_and_arc_alignment() {
        let mut peak = 0;
        permutations(
            &[
                (128, 128),
                (128, 128),
                (40, 8),
                (56, 8),
                (8, 8),
                (8, 8),
                (32, 8),
            ],
            0,
            0,
            &mut peak,
        );
        assert_eq!(peak, 640);
        assert_eq!(align(16, 128) + peak, CHANNEL_ARC_UPPER);
    }
}
