//! Requested-Layout UPPER for the exact zero/one-seed NoDV metadata route.
//! This is not a general capacity-100 channel bound or native funding authority.
//! Preserve the original capacity, messages, producer ordering and NoDV gates.
use super::{NativeLayoutError, R, mul, sum};
use crate::DeltaResult;
use delta_kernel::scan::ScanMetadata;
use std::alloc::Layout;
use std::mem::{align_of, size_of};

/// Both real channels allocate one initial 32-message block in this sealed
/// profile. A same-Version canonical seed has zero/one RecordBatch and map/
/// filter replay yields <=one ScanMetadata. NoDV schedules/sends zero DV items.
/// The returned numbers do not verify those semantic preconditions for a caller.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClosedNoDvMetadataTransport {
    /// Chan's complete seven-field permutation UPPER including Arc header.
    pub channel_arc_upper: usize,
    /// One actual Block<DeltaResult<ScanMetadata>> requested extent.
    pub metadata_block: usize,
    /// One actual Block<DeltaResult<(Url, Option<Vec<bool>>, Option<u64>, i64)>>.
    pub dv_block: usize,
    /// Both selected native lock Boxes per channel; zero with parking_lot.
    pub native_mutexes_per_channel: usize,
    /// Sum for both channels/initial blocks/selected native lock owners.
    pub total_upper: usize,
}

// Tokio1.53.1 Chan: CachePadded Tx128, CachePadded AtomicWaker128,
// Notify40/32, bounded Semaphore56/48, AtomicUsize twice, RxFields32.
// Exhaustive seven-field permutations give <=640/align128 for each backend;
// ArcInner's16-byte header is padded to128, yielding768. This is not Chan ABI.
const CHANNEL_ARC_UPPER: usize = 768;
/// Pure selected-source lock-shape gate; these dimensions alone admit no source.
pub fn metadata_transport_native_mutex_bytes(notify: usize, semaphore: usize) -> R<usize> {
    match (notify, semaphore) {
        (40, 48) => Ok(64),
        (32, 40) => Ok(0),
        _ => Err(NativeLayoutError::Platform),
    }
}
fn block_bytes<T>() -> R<usize> {
    // Actual public Result payloads in this cohort align16. For either order
    // of Block's two fields, a32-byte header is divisible by their alignment;
    // Layout::extend then covers the complete request without private ABI.
    if size_of::<usize>() != 8 || 32 % align_of::<T>() != 0 {
        return Err(NativeLayoutError::Platform);
    }
    // Tokio block.rs header has four words; values are32 contiguous slots.
    Layout::new::<[usize; 4]>()
        .extend(Layout::array::<T>(32).map_err(|_| NativeLayoutError::Arithmetic)?)
        .map(|(layout, _)| layout.pad_to_align().size())
        .map_err(|_| NativeLayoutError::Arithmetic)
}
/// Pure arithmetic on exact public payloads and supported lock shapes. The
/// checked compiler/target/source/feature cohort (no loom/miri/tokio_unstable)
/// remains mandatory. Unknown observable backend shapes refuse; no constructor
/// runs here and no proof of arbitrary metadata profiles is returned.
pub fn closed_nodv_metadata_transport_upper() -> R<ClosedNoDvMetadataTransport> {
    // This four-control getter has its own narrow target/lock/payload proof.
    // The broader unfinished native Scalar/kernel gate remains unchanged and
    // cannot be inferred from reflecting these metadata transport controls.
    if !cfg!(all(
        target_os = "macos",
        target_arch = "aarch64",
        target_pointer_width = "64"
    )) || size_of::<usize>() != 8
    {
        return Err(NativeLayoutError::Platform);
    }
    let native = metadata_transport_native_mutex_bytes(
        size_of::<tokio::sync::Notify>(),
        size_of::<tokio::sync::Semaphore>(),
    )?;
    let metadata_block = block_bytes::<DeltaResult<ScanMetadata>>()?;
    let dv_block = block_bytes::<DeltaResult<(url::Url, Option<Vec<bool>>, Option<u64>, i64)>>()?;
    let native_mutexes_per_channel = mul(2, native)?;
    Ok(ClosedNoDvMetadataTransport {
        channel_arc_upper: CHANNEL_ARC_UPPER,
        metadata_block,
        dv_block,
        native_mutexes_per_channel,
        total_upper: sum([
            mul(2, CHANNEL_ARC_UPPER)?,
            metadata_block,
            dv_block,
            mul(2, native_mutexes_per_channel)?,
        ])?,
    })
}
