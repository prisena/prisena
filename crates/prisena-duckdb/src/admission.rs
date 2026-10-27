//! A shared cumulative capacity account, separate from native C++ memory.
//!
//! Raw allocation layouts are debited before allocation. A buffer's data and
//! intrusive owner are freed before its lease returns capacity. Handles share
//! the same account rather than cloning an allowance. Opaque standard-library /
//! Arrow control storage is admitted conservatively from retained capacity:
//! it is never recycled at an Arc payload Drop before that Arc's own allocation
//! is physically freed. Retained control capacity is reported separately and
//! intentionally does not claim account-zero while the account remains open.

use std::alloc::{Layout, alloc, alloc_zeroed, dealloc};
use std::fmt;
use std::mem::ManuallyDrop;
use std::ptr::NonNull;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering, fence};

use crate::{Error, ErrorCode, Result};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ManagedSnapshot {
    pub limit: usize,
    pub live_capacity: usize,
    pub live_allocations: usize,
    pub retained_control_capacity: usize,
    pub peak_reserved_capacity: usize,
    pub remaining: usize,
}

struct Counters {
    live: usize,
    allocations: usize,
    retained: usize,
    peak: usize,
    fenced: bool,
}
struct Book {
    references: AtomicUsize,
    limit: usize,
    counters: Mutex<Counters>,
    keeper: ManuallyDrop<Keeper>,
}

/// Erase an original external payment without retaining a source or runtime.
/// The typed keeper allocation is freed before its payment payload is dropped.
struct Keeper {
    pointer: NonNull<()>,
    release: unsafe fn(NonNull<()>),
}

unsafe fn release_keeper<K>(pointer: NonNull<()>) {
    let pointer = pointer.cast::<K>();
    // SAFETY: created exclusively by new_retaining with this exact K/Layout.
    let keeper = unsafe { pointer.as_ptr().read() };
    if std::mem::size_of::<K>() != 0 {
        unsafe { dealloc(pointer.as_ptr().cast(), Layout::new::<K>()) };
    }
    drop(keeper);
}

// The pinned macOS64 std Mutex lazily allocates one pthread_mutex_t. Keep its
// selected-source charge until actual Mutex destruction; no caller can reuse
// it when merely releasing the protected payload. Row cohort allocator gates
// must verify this together with the new keeper/control constructors.
pub(crate) const NATIVE_MUTEX_BYTES: usize =
    if cfg!(all(target_os = "macos", target_pointer_width = "64")) {
        64
    } else {
        0
    };

/// Sharing is fallible only at refcount overflow. The account's own allocation
/// uses an exact Layout and is included in retained capacity at construction.
pub struct ManagedBudget(NonNull<Book>);

// SAFETY: references are atomic; all mutable counters are protected by their
// mutex; the immutable limit and address remain live through each handle.
unsafe impl Send for ManagedBudget {}
unsafe impl Sync for ManagedBudget {}

impl ManagedBudget {
    pub fn new(limit: usize) -> Result<Self> {
        Self::new_retaining(limit, ())
    }

    /// Exact Rust layouts plus the selected native Mutex control. This grants
    /// no parent allowance; the caller must already own the original payment.
    pub fn control_bytes<K>() -> Result<usize> {
        Layout::new::<Book>()
            .size()
            .checked_add(Layout::new::<K>().size())
            .and_then(|bytes| bytes.checked_add(NATIVE_MUTEX_BYTES))
            .ok_or_else(|| Error::new(ErrorCode::InvalidLimits, "managed-account-layout"))
    }

    /// Keep one prior payment through every managed value/raw Arrow alias.
    /// A keeper is ownership, not another allocation or source allowance.
    pub(crate) fn new_retaining<K: Send + Sync + 'static>(limit: usize, keeper: K) -> Result<Self> {
        let layout = Layout::new::<Book>();
        let retained = Self::control_bytes::<K>()?;
        if limit < retained || limit > 64 * 1024 * 1024 {
            return Err(Error::new(ErrorCode::InvalidLimits, "managed-capacity"));
        }
        // Admission precedes this first allocation; there is no parent account
        // or process-wide/RSS claim hidden in this finite per-operation limit.
        let raw = NonNull::new(unsafe { alloc(layout) }.cast::<Book>())
            .ok_or_else(|| Error::new(ErrorCode::AllocationFailed, "managed-account"))?;
        let keeper_pointer = if std::mem::size_of::<K>() == 0 {
            NonNull::<K>::dangling()
        } else {
            match NonNull::new(unsafe { alloc(Layout::new::<K>()) }.cast::<K>()) {
                Some(pointer) => pointer,
                None => {
                    unsafe { dealloc(raw.as_ptr().cast(), layout) };
                    return Err(Error::new(ErrorCode::AllocationFailed, "managed-keeper"));
                }
            }
        };
        unsafe {
            keeper_pointer.as_ptr().write(keeper);
            raw.as_ptr().write(Book {
                references: AtomicUsize::new(1),
                limit,
                counters: Mutex::new(Counters {
                    live: 0,
                    allocations: 0,
                    retained,
                    peak: retained,
                    fenced: false,
                }),
                keeper: ManuallyDrop::new(Keeper {
                    pointer: keeper_pointer.cast(),
                    release: release_keeper::<K>,
                }),
            });
        }
        let account = Self(raw);
        // Initialize the already-paid native Mutex before publication.
        drop(account.book().counters.lock().map_err(|_| {
            Error::new(
                ErrorCode::AccountingUnavailable,
                "managed-account-initialize",
            )
        })?);
        Ok(account)
    }

    fn book(&self) -> &Book {
        // SAFETY: a live handle owns one counted reference.
        unsafe { self.0.as_ref() }
    }

    pub fn share(&self) -> Result<Self> {
        self.book()
            .references
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_add(1).filter(|next| *next <= isize::MAX as usize)
            })
            .map_err(|_| Error::new(ErrorCode::CounterOverflow, "managed-handles"))?;
        Ok(Self(self.0))
    }

    pub fn snapshot(&self) -> Result<ManagedSnapshot> {
        let b = self.book();
        let c = b
            .counters
            .lock()
            .map_err(|_| Error::new(ErrorCode::AccountingUnavailable, "managed-account"))?;
        if c.fenced {
            return Err(Error::new(
                ErrorCode::AccountingUnavailable,
                "managed-account",
            ));
        }
        let total = c
            .live
            .checked_add(c.retained)
            .ok_or_else(|| Error::new(ErrorCode::AccountingUnavailable, "managed-total"))?;
        Ok(ManagedSnapshot {
            limit: b.limit,
            live_capacity: c.live,
            live_allocations: c.allocations,
            retained_control_capacity: c.retained,
            peak_reserved_capacity: c.peak,
            remaining: b.limit - total,
        })
    }

    pub(crate) fn reserve(&self, amount: usize) -> Result<Lease> {
        let account = self.share()?;
        let b = self.book();
        let mut c = b
            .counters
            .lock()
            .map_err(|_| Error::new(ErrorCode::AccountingUnavailable, "managed-account"))?;
        let total = c
            .live
            .checked_add(c.retained)
            .and_then(|n| n.checked_add(amount));
        if c.fenced {
            return Err(Error::new(
                ErrorCode::AccountingUnavailable,
                "managed-account",
            ));
        }
        let Some(total) = total.filter(|n| *n <= b.limit) else {
            return Err(Error::new(
                ErrorCode::CapacityExceeded,
                "managed-allocation",
            ));
        };
        c.live += amount;
        c.allocations += 1;
        c.peak = c.peak.max(total);
        drop(c);
        Ok(Lease { account, amount })
    }

    /// Used only for finite control/metadata allocations whose destruction is
    /// opaque to the leaf. A retained reservation is never early-refunded.
    #[cfg(any(feature = "native", test))]
    pub(crate) fn retain_control(&self, amount: usize) -> Result<()> {
        let b = self.book();
        let mut c = b
            .counters
            .lock()
            .map_err(|_| Error::new(ErrorCode::AccountingUnavailable, "managed-account"))?;
        if c.fenced {
            return Err(Error::new(
                ErrorCode::AccountingUnavailable,
                "managed-account",
            ));
        }
        let Some(total) = c
            .live
            .checked_add(c.retained)
            .and_then(|n| n.checked_add(amount))
            .filter(|n| *n <= b.limit)
        else {
            return Err(Error::new(ErrorCode::CapacityExceeded, "managed-control"));
        };
        c.retained += amount;
        c.peak = c.peak.max(total);
        Ok(())
    }

    pub fn allocate(&self, len: usize, alignment: usize) -> Result<ManagedBytesBuilder> {
        let data_layout = Layout::from_size_align(len, alignment)
            .map_err(|_| Error::new(ErrorCode::InvalidLimits, "managed-layout"))?;
        let owner_layout = Layout::new::<BufferOwner>();
        let bytes = Self::allocation_bytes(len, alignment)?;
        let lease = self.reserve(bytes)?;
        let raw = NonNull::new(unsafe { alloc(owner_layout) }.cast::<BufferOwner>())
            .ok_or_else(|| Error::new(ErrorCode::AllocationFailed, "managed-owner"))?;
        let data = if len == 0 {
            // Non-null and suitably aligned even for zero-length ScalarBuffer.
            NonNull::new(alignment as *mut u8)
                .ok_or_else(|| Error::new(ErrorCode::InvalidLimits, "managed-alignment"))?
        } else {
            match NonNull::new(unsafe { alloc_zeroed(data_layout) }) {
                Some(data) => data,
                None => {
                    unsafe {
                        dealloc(raw.as_ptr().cast(), owner_layout);
                    }
                    return Err(Error::new(ErrorCode::AllocationFailed, "managed-buffer"));
                }
            }
        };
        unsafe {
            raw.as_ptr().write(BufferOwner {
                references: AtomicUsize::new(1),
                data,
                len,
                data_layout,
                lease: ManuallyDrop::new(lease),
            });
        }
        Ok(ManagedBytesBuilder(ManagedBytes(raw)))
    }

    pub(crate) fn allocation_bytes(len: usize, alignment: usize) -> Result<usize> {
        let layout = Layout::from_size_align(len, alignment)
            .map_err(|_| Error::new(ErrorCode::InvalidLimits, "managed-layout"))?;
        Layout::new::<BufferOwner>()
            .size()
            .checked_add(layout.size())
            .ok_or_else(|| Error::new(ErrorCode::CapacityExceeded, "managed-layout"))
    }

    pub fn copy(&self, value: &[u8]) -> Result<ManagedBytes> {
        let mut buffer = self.allocate(value.len(), 1)?;
        buffer.as_mut_slice().copy_from_slice(value);
        Ok(buffer.finish())
    }
}

impl fmt::Debug for ManagedBudget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("ManagedBudget")
            .field(&self.snapshot())
            .finish()
    }
}
impl Drop for ManagedBudget {
    fn drop(&mut self) {
        if self.book().references.fetch_sub(1, Ordering::Release) == 1 {
            fence(Ordering::Acquire);
            // No handle or lease can access the book after its last reference.
            unsafe {
                let keeper = ManuallyDrop::take(&mut self.0.as_mut().keeper);
                std::ptr::drop_in_place(self.0.as_ptr());
                dealloc(self.0.as_ptr().cast(), Layout::new::<Book>());
                // Book/native Mutex and keeper node are physically gone before
                // the original parent payment can be returned.
                (keeper.release)(keeper.pointer);
            }
        }
    }
}

pub(crate) struct Lease {
    account: ManagedBudget,
    amount: usize,
}
impl Drop for Lease {
    fn drop(&mut self) {
        let mut c = match self.account.book().counters.lock() {
            Ok(c) => c,
            Err(poisoned) => poisoned.into_inner(),
        };
        if let (Some(live), Some(count)) = (
            c.live.checked_sub(self.amount),
            c.allocations.checked_sub(1),
        ) {
            c.live = live;
            c.allocations = count;
        } else {
            c.fenced = true;
        }
    }
}

struct BufferOwner {
    references: AtomicUsize,
    data: NonNull<u8>,
    len: usize,
    data_layout: Layout,
    lease: ManuallyDrop<Lease>,
}

pub struct ManagedBytes(NonNull<BufferOwner>);
// SAFETY: data is immutable after its unique builder is consumed; sharing only
// changes an atomic reference count. The lease owns the original live account.
unsafe impl Send for ManagedBytes {}
unsafe impl Sync for ManagedBytes {}

impl ManagedBytes {
    fn owner(&self) -> &BufferOwner {
        unsafe { self.0.as_ref() }
    }
    pub fn as_slice(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.owner().data.as_ptr(), self.owner().len) }
    }
    #[cfg(feature = "native")]
    pub(crate) fn belongs_to(&self, account: &ManagedBudget) -> bool {
        self.owner().lease.account.0 == account.0
    }
    pub fn as_str(&self) -> Result<&str> {
        std::str::from_utf8(self.as_slice())
            .map_err(|_| Error::new(ErrorCode::NativeProtocol, "native-utf8"))
    }
    pub fn share(&self) -> Result<Self> {
        self.owner()
            .references
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_add(1).filter(|n| *n <= isize::MAX as usize)
            })
            .map_err(|_| Error::new(ErrorCode::CounterOverflow, "managed-buffer-handles"))?;
        Ok(Self(self.0))
    }
    #[cfg(feature = "native")]
    pub(crate) fn pointer(&self) -> NonNull<u8> {
        self.owner().data
    }
    #[cfg(feature = "native")]
    pub(crate) fn retain_arrow_control(&self, amount: usize) -> Result<()> {
        self.owner().lease.account.retain_control(amount)
    }
}
impl fmt::Debug for ManagedBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ManagedBytes")
            .field("bytes", &self.owner().len)
            .finish()
    }
}
impl Drop for ManagedBytes {
    fn drop(&mut self) {
        if self.owner().references.fetch_sub(1, Ordering::Release) == 1 {
            fence(Ordering::Acquire);
            unsafe {
                let owner = self.0.as_mut();
                if owner.len != 0 {
                    dealloc(owner.data.as_ptr(), owner.data_layout);
                }
                let lease = ManuallyDrop::take(&mut owner.lease);
                std::ptr::drop_in_place(self.0.as_ptr());
                dealloc(self.0.as_ptr().cast(), Layout::new::<BufferOwner>());
                // Both physical allocations are gone before any reusable credit.
                drop(lease);
            }
        }
    }
}

pub struct ManagedBytesBuilder(ManagedBytes);
impl ManagedBytesBuilder {
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        // A builder has not published or shared its one owning handle.
        let owner = self.0.owner();
        unsafe { std::slice::from_raw_parts_mut(owner.data.as_ptr(), owner.len) }
    }
    pub fn finish(self) -> ManagedBytes {
        self.0
    }
}

/// Fixed-capacity, leaf-private metadata storage. It never grows implicitly.
#[cfg(any(feature = "native", test))]
pub(crate) struct ManagedVec<T> {
    data: NonNull<T>,
    len: usize,
    capacity: usize,
    layout: Layout,
    lease: ManuallyDrop<Lease>,
}
#[cfg(any(feature = "native", test))]
impl<T> ManagedVec<T> {
    pub(crate) fn new(budget: &ManagedBudget, capacity: usize) -> Result<Self> {
        if capacity > 4096 || std::mem::size_of::<T>() == 0 {
            return Err(Error::new(ErrorCode::InvalidLimits, "metadata-vector"));
        }
        let layout = Layout::array::<T>(capacity)
            .map_err(|_| Error::new(ErrorCode::InvalidLimits, "metadata-vector-layout"))?;
        let lease = budget.reserve(layout.size())?;
        let data = if capacity == 0 {
            NonNull::dangling()
        } else {
            NonNull::new(unsafe { alloc(layout) }.cast::<T>())
                .ok_or_else(|| Error::new(ErrorCode::AllocationFailed, "metadata-vector"))?
        };
        Ok(Self {
            data,
            len: 0,
            capacity,
            layout,
            lease: ManuallyDrop::new(lease),
        })
    }
    pub(crate) fn push(&mut self, value: T) -> Result<()> {
        if self.len == self.capacity {
            return Err(Error::new(ErrorCode::CatalogLimit, "metadata-vector"));
        }
        unsafe {
            self.data.as_ptr().add(self.len).write(value);
        }
        self.len += 1;
        Ok(())
    }
    pub(crate) fn as_slice(&self) -> &[T] {
        unsafe { std::slice::from_raw_parts(self.data.as_ptr(), self.len) }
    }

    #[cfg(feature = "native")]
    pub(crate) fn as_mut_slice(&mut self) -> &mut [T] {
        // SAFETY: the vector is uniquely borrowed and len elements are initialized.
        unsafe { std::slice::from_raw_parts_mut(self.data.as_ptr(), self.len) }
    }

    #[cfg(feature = "native")]
    pub(crate) fn swap_remove(&mut self, index: usize) -> T {
        assert!(index < self.len);
        // SAFETY: both indexed elements are initialized; reduce len before a
        // returned owner can run its destructor or recursively release credit.
        unsafe {
            let value = self.data.as_ptr().add(index).read();
            self.len -= 1;
            if index != self.len {
                self.data
                    .as_ptr()
                    .add(index)
                    .write(self.data.as_ptr().add(self.len).read());
            }
            value
        }
    }
}
// SAFETY: the unique owner mutates only through &mut; all initialized elements
// follow T's thread guarantees and no reference outlives this storage.
#[cfg(any(feature = "native", test))]
unsafe impl<T: Send> Send for ManagedVec<T> {}
#[cfg(any(feature = "native", test))]
unsafe impl<T: Sync> Sync for ManagedVec<T> {}
#[cfg(any(feature = "native", test))]
impl<T> Drop for ManagedVec<T> {
    fn drop(&mut self) {
        unsafe {
            std::ptr::drop_in_place(std::ptr::slice_from_raw_parts_mut(
                self.data.as_ptr(),
                self.len,
            ));
            if self.capacity != 0 {
                dealloc(self.data.as_ptr().cast(), self.layout);
            }
            let lease = ManuallyDrop::take(&mut self.lease);
            drop(lease);
        }
    }
}

/// Fallible, exactly charged strong ownership for native state. The payload is
/// destroyed before the node and its reusable debit; sharing creates no credit.
#[cfg(feature = "native")]
pub(crate) struct ManagedOwner<T>(NonNull<OwnerNode<T>>);
#[cfg(feature = "native")]
struct OwnerNode<T> {
    references: AtomicUsize,
    /// Includes one collective weak reference while any strong handle exists.
    weak: AtomicUsize,
    payload: ManuallyDrop<T>,
    lease: ManuallyDrop<Lease>,
}
#[cfg(feature = "native")]
impl<T> ManagedOwner<T> {
    pub(crate) fn new(budget: &ManagedBudget, value: T) -> Result<Self> {
        let layout = Layout::new::<OwnerNode<T>>();
        let lease = budget.reserve(layout.size())?;
        // SAFETY: exact nonzero node layout; initialized before publication.
        let raw = NonNull::new(unsafe { alloc(layout) }.cast::<OwnerNode<T>>())
            .ok_or_else(|| Error::new(ErrorCode::AllocationFailed, "native-owner"))?;
        unsafe {
            raw.as_ptr().write(OwnerNode {
                references: AtomicUsize::new(1),
                weak: AtomicUsize::new(1),
                payload: ManuallyDrop::new(value),
                lease: ManuallyDrop::new(lease),
            });
        }
        Ok(Self(raw))
    }
    pub(crate) fn get(&self) -> &T {
        // SAFETY: this handle owns one live reference to initialized payload.
        unsafe { &self.0.as_ref().payload }
    }
    pub(crate) fn share(&self) -> Result<Self> {
        // SAFETY: this live handle pins the node during the checked increment.
        unsafe { self.0.as_ref() }
            .references
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_add(1).filter(|n| *n <= isize::MAX as usize)
            })
            .map_err(|_| Error::new(ErrorCode::CounterOverflow, "native-owner-handles"))?;
        Ok(Self(self.0))
    }

    pub(crate) fn downgrade(&self) -> Result<ManagedWeak<T>> {
        let node = unsafe { self.0.as_ref() };
        node.weak
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                n.checked_add(1).filter(|n| *n <= isize::MAX as usize)
            })
            .map_err(|_| Error::new(ErrorCode::CounterOverflow, "native-weak-handles"))?;
        Ok(ManagedWeak(self.0))
    }
}

/// Unlike a weak-count observer, this actual weak owner keeps the original
/// node's payment live until the allocation itself is physically freed.
#[cfg(feature = "native")]
pub(crate) struct ManagedWeak<T>(NonNull<OwnerNode<T>>);
#[cfg(feature = "native")]
unsafe impl<T: Send + Sync> Send for ManagedWeak<T> {}
#[cfg(feature = "native")]
unsafe impl<T: Send + Sync> Sync for ManagedWeak<T> {}
#[cfg(feature = "native")]
impl<T> ManagedWeak<T> {
    pub(crate) fn share(&self) -> Result<Self> {
        // A weak may outlive T. Borrow only the live atomic, never OwnerNode/T.
        let weak = unsafe { &*std::ptr::addr_of!((*self.0.as_ptr()).weak) };
        weak.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            n.checked_add(1).filter(|n| *n <= isize::MAX as usize)
        })
        .map_err(|_| Error::new(ErrorCode::CounterOverflow, "native-weak-handles"))?;
        Ok(Self(self.0))
    }
    pub(crate) fn upgrade(&self) -> Result<Option<ManagedOwner<T>>> {
        let references = unsafe { &*std::ptr::addr_of!((*self.0.as_ptr()).references) };
        let mut strong = references.load(Ordering::Acquire);
        loop {
            if strong == 0 {
                return Ok(None);
            }
            let next = strong
                .checked_add(1)
                .filter(|n| *n <= isize::MAX as usize)
                .ok_or_else(|| Error::new(ErrorCode::CounterOverflow, "native-owner-handles"))?;
            match references.compare_exchange_weak(
                strong,
                next,
                Ordering::Acquire,
                Ordering::Relaxed,
            ) {
                Ok(_) => return Ok(Some(ManagedOwner(self.0))),
                Err(current) => strong = current,
            }
        }
    }
}

#[cfg(feature = "native")]
unsafe fn release_owner_weak<T>(pointer: NonNull<OwnerNode<T>>) {
    // The explicit/implicit weak owns the node, including its lease. The
    // payload has already dropped before the implicit weak can be released.
    let weak = unsafe { &*std::ptr::addr_of!((*pointer.as_ptr()).weak) };
    if weak.fetch_sub(1, Ordering::Release) == 1 {
        fence(Ordering::Acquire);
        unsafe {
            let lease = ManuallyDrop::take(&mut *std::ptr::addr_of_mut!((*pointer.as_ptr()).lease));
            dealloc(pointer.as_ptr().cast(), Layout::new::<OwnerNode<T>>());
            drop(lease);
        }
    }
}
#[cfg(feature = "native")]
impl<T> Drop for ManagedWeak<T> {
    fn drop(&mut self) {
        unsafe { release_owner_weak(self.0) };
    }
}
// SAFETY: handles expose only shared references; mutation is owned by T's own
// synchronization. The node and original debit live until the last handle.
#[cfg(feature = "native")]
unsafe impl<T: Send + Sync> Send for ManagedOwner<T> {}
#[cfg(feature = "native")]
unsafe impl<T: Send + Sync> Sync for ManagedOwner<T> {}
#[cfg(feature = "native")]
impl<T> Drop for ManagedOwner<T> {
    fn drop(&mut self) {
        // SAFETY: this handle owns one counted live reference.
        if unsafe { self.0.as_ref() }
            .references
            .fetch_sub(1, Ordering::Release)
            == 1
        {
            fence(Ordering::Acquire);
            unsafe {
                ManuallyDrop::drop(&mut *std::ptr::addr_of_mut!((*self.0.as_ptr()).payload));
                release_owner_weak(self.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_and_one_less_precede_allocation_and_aliases_keep_the_same_original_debit() {
        let quote = ManagedBudget::control_bytes::<()>().unwrap()
            + Layout::new::<BufferOwner>().size()
            + 100;
        let exact = ManagedBudget::new(quote).unwrap();
        let bytes = exact.copy(&[7; 100]).unwrap();
        assert_eq!(exact.snapshot().unwrap().remaining, 0);
        let alias = bytes.share().unwrap();
        drop(bytes);
        assert_eq!(exact.snapshot().unwrap().remaining, 0);
        assert!(exact.copy(&[]).is_err());
        drop(alias);
        assert_eq!(exact.snapshot().unwrap().live_capacity, 0);
        assert_eq!(exact.snapshot().unwrap().live_allocations, 0);
        assert!(
            ManagedBudget::new(quote - 1)
                .unwrap()
                .copy(&[7; 100])
                .is_err()
        );
    }
    #[test]
    fn overlapping_batches_share_a_cumulative_limit_and_retained_control_is_truthful() {
        let b = ManagedBudget::new(1024).unwrap();
        let start = b.snapshot().unwrap();
        b.retain_control(100).unwrap();
        let one = b.copy(&[0; 300]).unwrap();
        let alias = one.share().unwrap();
        let two = b.share().unwrap();
        assert!(two.copy(&[0; 600]).is_err());
        drop(one);
        assert!(two.copy(&[0; 600]).is_err());
        drop(alias);
        assert_eq!(
            b.snapshot().unwrap().retained_control_capacity,
            start.retained_control_capacity + 100
        );
        assert!(two.copy(&[0; 600]).is_ok());
    }
    #[test]
    fn immutable_buffers_keep_the_account_alive_across_threads_after_caller_drop() {
        let b = ManagedBudget::new(1024).unwrap();
        let bytes = b.copy(b"owned").unwrap();
        drop(b);
        let peer = bytes.share().unwrap();
        std::thread::spawn(move || {
            assert_eq!(peer.as_slice(), b"owned");
            drop(peer);
        })
        .join()
        .unwrap();
        assert_eq!(bytes.as_slice(), b"owned");
    }
    #[test]
    fn zero_length_and_invalid_layouts_are_bounded() {
        let b = ManagedBudget::new(1024).unwrap();
        assert!(b.allocate(1, 3).is_err());
        let zero = b.allocate(0, 64).unwrap().finish();
        assert!(zero.as_slice().is_empty());
        assert_eq!(zero.owner().data.as_ptr() as usize % 64, 0);
        drop(zero);
        assert_eq!(b.snapshot().unwrap().live_capacity, 0);
    }
    #[test]
    fn metadata_vector_capacity_and_elements_are_paid_until_physical_retirement() {
        let b = ManagedBudget::new(1024).unwrap();
        let mut values = ManagedVec::<ManagedBytes>::new(&b, 2).unwrap();
        values.push(b.copy(b"one").unwrap()).unwrap();
        values.push(b.copy(b"two").unwrap()).unwrap();
        assert_eq!(values.as_slice()[1].as_slice(), b"two");
        assert!(values.push(b.copy(b"extra").unwrap()).is_err());
        assert!(b.snapshot().unwrap().live_capacity > 0);
        drop(values);
        assert_eq!(b.snapshot().unwrap().live_capacity, 0);
    }

    #[cfg(feature = "native")]
    #[test]
    fn native_owner_retires_payload_before_returning_its_exact_node_debit() {
        struct Payload {
            budget: ManagedBudget,
            drops: std::sync::Arc<AtomicUsize>,
        }
        impl Drop for Payload {
            fn drop(&mut self) {
                assert!(
                    self.budget.copy(&[]).is_err(),
                    "owner capacity must still be reserved during payload Drop"
                );
                self.drops.fetch_add(1, Ordering::SeqCst);
            }
        }
        let quote = ManagedBudget::control_bytes::<()>().unwrap()
            + Layout::new::<OwnerNode<Payload>>().size();
        let budget = ManagedBudget::new(quote).unwrap();
        let drops = std::sync::Arc::new(AtomicUsize::new(0));
        let owner = ManagedOwner::new(
            &budget,
            Payload {
                budget: budget.share().unwrap(),
                drops: drops.clone(),
            },
        )
        .unwrap();
        let alias = owner.share().unwrap();
        drop(owner);
        assert_eq!(drops.load(Ordering::SeqCst), 0);
        assert_eq!(budget.snapshot().unwrap().remaining, 0);
        drop(alias);
        assert_eq!(drops.load(Ordering::SeqCst), 1);
        assert_eq!(budget.snapshot().unwrap().live_capacity, 0);
    }

    #[cfg(feature = "native")]
    #[test]
    fn last_weak_keeps_the_original_keeper_after_payload_and_all_strong_handles_end() {
        struct KeeperProbe(std::sync::Arc<AtomicUsize>);
        impl Drop for KeeperProbe {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        struct PayloadProbe(std::sync::Arc<AtomicUsize>);
        impl Drop for PayloadProbe {
            fn drop(&mut self) {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
        let keeper_drops = std::sync::Arc::new(AtomicUsize::new(0));
        let payload_drops = std::sync::Arc::new(AtomicUsize::new(0));
        let budget = ManagedBudget::new_retaining(4096, KeeperProbe(keeper_drops.clone())).unwrap();
        let owner = ManagedOwner::new(&budget, PayloadProbe(payload_drops.clone())).unwrap();
        let weak = owner.downgrade().unwrap();
        let debit = budget.snapshot().unwrap().live_capacity;
        drop(owner);
        assert_eq!(payload_drops.load(Ordering::SeqCst), 1);
        assert!(weak.upgrade().unwrap().is_none());
        assert_eq!(budget.snapshot().unwrap().live_capacity, debit);
        drop(budget);
        assert_eq!(keeper_drops.load(Ordering::SeqCst), 0);
        drop(weak);
        assert_eq!(keeper_drops.load(Ordering::SeqCst), 1);
    }

    #[cfg(feature = "native")]
    #[test]
    fn a_weak_never_borrows_or_resurrects_a_payload_while_its_drop_is_paused() {
        struct Payload {
            entered: std::sync::Arc<std::sync::Barrier>,
            finish: std::sync::Arc<std::sync::Barrier>,
        }
        impl Drop for Payload {
            fn drop(&mut self) {
                self.entered.wait();
                self.finish.wait();
            }
        }
        let entered = std::sync::Arc::new(std::sync::Barrier::new(2));
        let finish = std::sync::Arc::new(std::sync::Barrier::new(2));
        let budget = ManagedBudget::new(4096).unwrap();
        let owner = ManagedOwner::new(
            &budget,
            Payload {
                entered: entered.clone(),
                finish: finish.clone(),
            },
        )
        .unwrap();
        let weak = owner.downgrade().unwrap();
        let debit = budget.snapshot().unwrap().live_capacity;
        let dropping = std::thread::spawn(move || drop(owner));
        entered.wait();
        let shared = weak.share().unwrap();
        assert!(weak.upgrade().unwrap().is_none());
        assert!(shared.upgrade().unwrap().is_none());
        drop(shared);
        assert_eq!(budget.snapshot().unwrap().live_capacity, debit);
        finish.wait();
        dropping.join().unwrap();
        assert_eq!(budget.snapshot().unwrap().live_capacity, debit);
        drop(weak);
        assert_eq!(budget.snapshot().unwrap().live_capacity, 0);
    }

    #[cfg(feature = "native")]
    #[test]
    fn native_reference_overflow_refuses_without_changing_either_counter() {
        let budget = ManagedBudget::new(4096).unwrap();
        let owner = ManagedOwner::new(&budget, ()).unwrap();
        let weak = owner.downgrade().unwrap();
        let strong_count = unsafe { &*std::ptr::addr_of!((*owner.0.as_ptr()).references) };
        let weak_count = unsafe { &*std::ptr::addr_of!((*owner.0.as_ptr()).weak) };
        strong_count.store(isize::MAX as usize, Ordering::Relaxed);
        assert!(owner.share().is_err());
        assert!(weak.upgrade().is_err());
        assert_eq!(strong_count.load(Ordering::Relaxed), isize::MAX as usize);
        strong_count.store(1, Ordering::Relaxed);
        weak_count.store(isize::MAX as usize, Ordering::Relaxed);
        assert!(owner.downgrade().is_err());
        assert!(weak.share().is_err());
        assert_eq!(weak_count.load(Ordering::Relaxed), isize::MAX as usize);
        weak_count.store(2, Ordering::Relaxed);
        drop(owner);
        drop(weak);
        assert_eq!(budget.snapshot().unwrap().live_capacity, 0);
    }
}
