//! Paid anonymous mapping storage for bounded HDFS metadata owners.
//!
//! The complete requested mapping, including page rounding, is paid before the
//! OS call. The handle and funding-controller internals remain caller paid.

use core::fmt;
use core::mem::{align_of, size_of};
use core::ptr::NonNull;
use prisena_hdfs_file_observation::{AllocationClaim, Storage};
use std::sync::atomic::{AtomicBool, Ordering, compiler_fence};

static RELEASE_FAILED: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Failure {
    Layout,
    Limit,
    Funding,
    Platform,
    Allocation,
    Release,
}
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Layout => "HDFS mapped storage layout",
            Self::Limit => "HDFS mapped storage limit",
            Self::Funding => "HDFS mapped storage funding",
            Self::Platform => "HDFS mapped storage platform",
            Self::Allocation => "HDFS mapped storage allocation",
            Self::Release => "HDFS mapped storage release",
        })
    }
}
impl std::error::Error for Failure {}
pub type Result<T> = core::result::Result<T, Failure>;

/// A process-level fail-closed diagnostic. A failed unmap deliberately retains
/// its original payment and forbids later allocations through this adapter.
pub fn release_failed() -> bool {
    RELEASE_FAILED.load(Ordering::Acquire)
}

/// Exclusive initialized typed storage. No heap container or spare Rust vector
/// exists. Page-rounded OS mapping bytes are the complete backing charge.
pub struct MappedStorage<T: Copy + Send + 'static, P: Send + 'static> {
    address: NonNull<T>,
    elements: usize,
    mapped_bytes: usize,
    // Last field: the mapping retires before the original payment.
    payment: Option<P>,
}

// SAFETY: the mapping is exclusively owned. Moving the handle transfers all
// initialized T values and its payment; no reference can survive that move.
unsafe impl<T: Copy + Send + 'static, P: Send + 'static> Send for MappedStorage<T, P> {}

// SAFETY: shared access exposes only shared T references. Mutation requires
// exclusive &mut self, and final release requires exclusive ownership.
unsafe impl<T: Copy + Send + Sync + 'static, P: Send + Sync + 'static> Sync
    for MappedStorage<T, P>
{
}

impl<T: Copy + Send + 'static, P: Send + 'static> Storage<T> for MappedStorage<T, P> {
    fn values(&self) -> &[T] {
        // SAFETY: allocate initializes exactly elements T values in an aligned
        // mapping. For an empty extent the dangling pointer is aligned/non-null.
        unsafe { core::slice::from_raw_parts(self.address.as_ptr(), self.elements) }
    }

    fn values_mut(&mut self) -> &mut [T] {
        // SAFETY: exclusive &mut self gives exclusive access to the same stable,
        // fully initialized extent. No public pointer or alias is exposed.
        unsafe { core::slice::from_raw_parts_mut(self.address.as_ptr(), self.elements) }
    }

    fn charged_bytes(&self) -> usize {
        self.mapped_bytes
    }
}

/// Allocate one exact typed extent, with its full page-rounded backing payment.
/// `pay` must return an independently owning permit for the original local and
/// aggregate account. It must not be a borrowed view or a reconstructible debit.
/// Ownership includes failure retirement: forgetting P must retain that debit.
/// Inline handle/controller ownership is covered by the caller's OwnerClaim.
pub fn allocate<T: Copy + Send + 'static, P: Send + 'static>(
    claim: AllocationClaim,
    initial: T,
    pay: impl FnOnce(usize) -> Result<P>,
) -> Result<MappedStorage<T, P>> {
    if release_failed() {
        return Err(Failure::Release);
    }
    let element_bytes = size_of::<T>();
    let bytes = claim
        .elements
        .checked_mul(element_bytes)
        .ok_or(Failure::Layout)?;
    if element_bytes == 0
        || claim.element_bytes != element_bytes
        || claim.element_alignment != align_of::<T>()
        || claim.layout_bytes != bytes
        || bytes > isize::MAX as usize
    {
        return Err(Failure::Layout);
    }
    if claim.elements == 0 {
        return Ok(MappedStorage {
            address: NonNull::dangling(),
            elements: 0,
            mapped_bytes: 0,
            payment: None,
        });
    }
    let page_bytes = page_bytes()?;
    if align_of::<T>() > page_bytes {
        return Err(Failure::Layout);
    }
    let mapped_bytes = bytes
        .checked_add(page_bytes - 1)
        .map(|n| n & !(page_bytes - 1))
        .filter(|n| *n <= claim.max_charged_bytes && *n <= isize::MAX as usize)
        .ok_or(Failure::Limit)?;
    let payment = pay(mapped_bytes)?;
    // SAFETY: anonymous private memory has no file/source authority. The checked
    // nonzero mapping length is page aligned and bounded before this syscall.
    let raw = unsafe {
        libc::mmap(
            core::ptr::null_mut(),
            mapped_bytes,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANON,
            -1,
            0,
        )
    };
    if raw == libc::MAP_FAILED {
        return Err(Failure::Allocation);
    }
    // A successful mapping is page aligned and non-null on the supported OSs.
    // Reject null without constructing a typed reference, retaining payment if
    // even its cleanup cannot be confirmed.
    let Some(address) = NonNull::new(raw.cast::<T>()) else {
        // SAFETY: raw/mapped_bytes are the exact successful mapping identity.
        if unsafe { libc::munmap(raw, mapped_bytes) } != 0 {
            RELEASE_FAILED.store(true, Ordering::Release);
            core::mem::forget(payment);
        }
        return Err(Failure::Allocation);
    };
    let storage = MappedStorage {
        address,
        elements: claim.elements,
        mapped_bytes,
        payment: Some(payment),
    };
    for ordinal in 0..storage.elements {
        // SAFETY: checked multiplication/rounding covers every T slot. mmap's
        // page alignment covers T alignment, and Copy initialization cannot call
        // user code or panic. No initialized reference escapes before return.
        unsafe { storage.address.as_ptr().add(ordinal).write(initial) };
    }
    Ok(storage)
}

fn page_bytes() -> Result<usize> {
    // SAFETY: sysconf reads a fixed numeric platform property, with no pointer,
    // file, environment, resolver or credential input.
    let value = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    usize::try_from(value)
        .ok()
        .filter(|n| n.is_power_of_two() && *n <= 64 * 1024)
        .ok_or(Failure::Platform)
}

impl<T: Copy + Send + 'static, P: Send + 'static> Drop for MappedStorage<T, P> {
    fn drop(&mut self) {
        if self.mapped_bytes == 0 {
            return;
        }
        // Scrub the entire mapping, including page-rounding and T padding. Raw
        // volatile stores do not read potentially uninitialized Rust padding.
        for offset in 0..self.mapped_bytes {
            // SAFETY: the full mapping remains live and exclusively owned.
            unsafe {
                self.address
                    .as_ptr()
                    .cast::<u8>()
                    .add(offset)
                    .write_volatile(0)
            };
        }
        compiler_fence(Ordering::SeqCst);
        // SAFETY: the pointer and length are exactly the live mapping returned
        // by mmap, and no borrowed Storage reference can outlive this owner.
        if unsafe { libc::munmap(self.address.as_ptr().cast(), self.mapped_bytes) } != 0 {
            RELEASE_FAILED.store(true, Ordering::Release);
            // A failed release is an unresolved live obligation. Leaking its
            // original permit preserves the account debit instead of claiming
            // free/zero. Future calls refuse through release_failed().
            if let Some(payment) = self.payment.take() {
                core::mem::forget(payment);
            }
        }
    }
}

#[cfg(test)]
mod tests;
