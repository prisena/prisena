//! Requested-Layout upper for SDK-owned controls of the one-slot source driver.
//!
//! Selected source: Tokio1.53.1 (std or parking_lot locks), no loom/tokio_unstable, DF55.1,
//! Rust1.98.1/aarch64 macOS. This does NOT purchase opaque engine TaskCells,
//! JoinSet/tracer/type-erasure wrappers or global scheduler/thread bookkeeping.
//! Those remain the existing engine/runtime lifetime, not a source/RSS claim.
//! SourceProducer's named payload contribution is paid separately from that
//! transport. Dynamic Arrow/format-error payloads require their own real leases.
use crate::query_funding::{FundingError, arc_layout};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::error::Result;
use std::alloc::Layout;
use std::mem::{align_of, size_of};
use std::sync::Mutex;

type Message = Result<RecordBatch>;

/// Same ordinary Mutex backend selected inside the pinned Tokio source.
/// Notify and batch-semaphore ordinary wait lists use the same loom Mutex
/// alias; std has one lazy pthread Box and parking_lot is wholly inline.
/// The getter refuses unsupported source/platform modes, without guessing from
/// Notify/Semaphore sizes that also contain optional native-control fields.
pub(crate) fn notify_native_bytes() -> std::result::Result<usize, FundingError> {
    if !cfg!(all(target_os = "macos", target_pointer_width = "64")) || size_of::<usize>() != 8 {
        return Err(FundingError::Platform);
    }
    tokio::sync::Notify::ordinary_backend_requested_layout()
        .map(|backing| backing.map_or(0, |part| part.layout.size()))
        .map_err(|_| FundingError::Platform)
}

/// Actual complete Chan Arc and Block types, also used by ordinary channel().
/// The raw families include every compiled inline native-control field. Their
/// separately returned AllocationInvoice layouts belong to native adoption/
/// construction only: ordinary constructors keep null/None invoice pointers
/// and must not be charged for nonexistent invoice Boxes.
pub(crate) fn ordinary_channel_source_layouts() -> std::result::Result<[Layout; 2], FundingError> {
    let [[channel, _invoice], [block, _block_invoice]] =
        tokio::sync::mpsc::native_bounded_source_requested_layouts::<Message>()
            .map_err(|_| FundingError::ControlStorage)?;
    Ok([channel.layout, block.layout])
}

/// One capacity-one serial sending path retains at most two raw blocks,
/// including crossing32/64 and close/recycle. No sending capability is exposed
/// through the escaped checkpoint. This is the same existing channel bound.
pub(crate) fn ordinary_channel_control_bytes() -> std::result::Result<usize, FundingError> {
    let native_mutexes = notify_native_bytes()?
        .checked_mul(2)
        .ok_or(FundingError::ControlStorage)?;
    let [channel, block] = ordinary_channel_source_layouts()?;
    channel
        .size()
        .checked_add(
            block
                .size()
                .checked_mul(2)
                .ok_or(FundingError::ControlStorage)?,
        )
        .and_then(|bytes| bytes.checked_add(native_mutexes))
        .ok_or(FundingError::ControlStorage)
}

pub(crate) fn driver_controls<P, C, S>(
    error_bytes: usize,
) -> std::result::Result<usize, FundingError> {
    if !cfg!(all(target_os = "macos", target_pointer_width = "64"))
        || size_of::<usize>() != 8
        || align_of::<Message>() > 8
        || size_of::<Mutex<([usize; 2], bool)>>() != 40
    {
        return Err(FundingError::Platform);
    }
    ordinary_channel_control_bytes()?
        .checked_add(arc_layout::<C>()?)
        .and_then(|n| n.checked_add(size_of::<S>()))
        .and_then(|n| n.checked_add(size_of::<P>()))
        .and_then(|n| n.checked_add(error_bytes))
        .ok_or(FundingError::ControlStorage)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(all(target_os = "macos", target_pointer_width = "64"))]
    #[test]
    fn selected_ordinary_source_control_quotes_allocate_nothing() {
        let (_, measured) = crate::funding_test_alloc::measure(|| {
            notify_native_bytes().unwrap();
            ordinary_channel_source_layouts().unwrap();
            ordinary_channel_control_bytes().unwrap();
            driver_controls::<(), (), ()>(0).unwrap();
        });
        assert_eq!(measured.calls, 0);
    }
}
