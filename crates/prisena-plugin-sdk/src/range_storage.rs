//! Concrete range storage on the actual SDK execution W and its original P.
//!
//! The imported Host partition is opaque and only the actual native runtime
//! callback can mint it after its original Source/readiness/partition gate.
//! This module alone activates no source or qualification, opens no new
//! pool/account/global and sends no retirement receipt.
//! Arrow's later control allocations require their own original owners.
//! Raw backing/slot allocation failures are recoverable. Arc/Bytes Shared and
//! selected native Mutex construction retain the existing infallible allocator
//! semantics; prior requested-Layout payment is not an allocator/RSS guarantee.
//! Named inline sealing values below are quoted, but the actual whole caller/
//! driver/frame/platform cohort still needs independent qualification.

use std::alloc::{Layout, alloc};
use std::num::NonZeroUsize;
use std::ops::Range;
use std::ptr::NonNull;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, MutexGuard};

use bytes::Bytes;
use datafusion::execution::TaskContext;
use prisena_format_plugin_contract::reader_range::MAX_DATA_BYTES;
use prisena_format_worker_runtime::source_range::{
    AwaitHostCompletion, Client, Error, ImportedHostFormatPartition, RangeAuthority, Result,
    ValidatedRange,
};

use crate::query_funding::{QueryWorkingOwner, WorkingLease, arc_layout};
use crate::range_channel::{BlockingRanges, RangeBuffers, RangeQuarantine};

/// Fixed bytes1.12.1 Shared is { *mut u8, usize, AtomicUsize }; all fields have
/// the selected 64-bit pointer alignment. This is requested allocation Layout,
/// not malloc usable size, native allocator bookkeeping or process RSS.
fn shared_bytes() -> Result<usize> {
    if !cfg!(all(target_os = "macos", target_pointer_width = "64")) {
        return Err(Error::Funding);
    }
    let layout = Layout::new::<(*mut u8, usize, AtomicUsize)>();
    if layout.size() != 3 * std::mem::size_of::<usize>()
        || layout.align() != std::mem::align_of::<usize>()
    {
        return Err(Error::Funding);
    }
    Ok(layout.size())
}

fn native_mutex_bytes() -> Result<usize> {
    shared_bytes()?;
    // Selected Rust1.98.1 Darwin std Mutex's lazily allocated pthread backend:
    // exact 64-byte, alignment8 layout plus its existing alignment allowance.
    Ok(64 + 8 - 1)
}

struct OwnedMutex<T>(Option<Mutex<T>>);
impl<T> OwnedMutex<T> {
    fn new(value: T) -> Self {
        let mutex = Mutex::new(value);
        // Force its platform backend while the construction payment is live.
        match mutex.lock() {
            Ok(guard) => drop(guard),
            Err(poison) => drop(poison.into_inner()),
        }
        Self(Some(mutex))
    }
    fn get(&self) -> &Mutex<T> {
        self.0.as_ref().expect("live range registry mutex")
    }
    fn destroy(&mut self) {
        drop(self.0.take());
    }
}

/// Private strong aliases only: no Weak/raw Arc escapes. The last wrapper
/// physically frees ArcInner before the extracted State finalizer refunds its
/// external construction lease and destroys its native mutex/slot allocation.
struct Owner(Option<Arc<State>>);
impl Owner {
    fn get(&self) -> &State {
        self.0.as_deref().expect("live range registry owner")
    }
    fn lock(&self) -> Result<MutexGuard<'_, Data>> {
        match self.get().data.get().lock() {
            Ok(data) => Ok(data),
            Err(mut poison) => {
                poison.get_mut().fault = true;
                Err(Error::Funding)
            }
        }
    }
    fn reserve_slot(&self) -> Result<SlotReservation> {
        self.get().grant.check_storage_bounds()?;
        let mut data = self.lock()?;
        if data.closed || data.fault {
            return Err(Error::Funding);
        }
        let index = data
            .slots
            .iter()
            .position(|slot| !slot.reserved && slot.anchor.is_none())
            .ok_or(Error::Funding)?;
        data.slots[index].reserved = true;
        Ok(SlotReservation {
            owner: self.clone(),
            index,
            active: true,
        })
    }
    fn reserve_host(&self, domain: Domain, bytes: usize) -> Result<HostFormatLease> {
        let mut data = self.lock()?;
        self.get().grant.check_storage_bounds()?;
        if data.closed || data.fault {
            return Err(Error::Funding);
        }
        let limits = self.get().grant.storage_limits();
        let (used, capacity) = match domain {
            Domain::Format => (&mut data.format_used, limits.0),
            Domain::Quarantine => (&mut data.quarantine_used, limits.1),
        };
        let next = used
            .checked_add(bytes)
            .filter(|next| *next <= capacity)
            .ok_or(Error::Funding)?;
        *used = next;
        Ok(HostFormatLease {
            owner: self.clone(),
            domain,
            bytes,
        })
    }
    fn reap_unique(&self) -> Result<()> {
        let slots = self.lock()?.slots.len();
        for index in 0..slots {
            let retired = {
                let mut data = self.lock()?;
                let slot = &mut data.slots[index];
                if slot
                    .anchor
                    .as_ref()
                    .is_some_and(|anchor| anchor.value.is_unique())
                {
                    slot.anchor.take()
                } else {
                    None
                }
            };
            // Outside the registry lock: dropping the complete last Bytes first
            // frees actual Shared AND backing, then both loans. The Host loan's
            // release locks this registry, so never drop it under the guard.
            drop(retired);
        }
        Ok(())
    }
    fn close_and_retire(&self) -> Result<()> {
        self.lock()?.closed = true;
        self.reap_unique()?;
        let data = self.lock()?;
        if data.fault
            || data.format_used != self.get().construction_format_bytes
            || data.quarantine_used != 0
            || data
                .slots
                .iter()
                .any(|slot| slot.reserved || slot.anchor.is_some())
        {
            return Err(Error::Funding);
        }
        Ok(())
    }
}
impl Clone for Owner {
    fn clone(&self) -> Self {
        Self(Some(Arc::clone(self.0.as_ref().expect("live range owner"))))
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        if let Some(owner) = self.0.take() {
            drop(Arc::into_inner(owner));
        }
    }
}

enum ExecutionFunding {
    Query(QueryWorkingOwner),
    Hdfs(prisena_format_worker_runtime::HdfsExecutionHandle),
}
enum ExecutionPayment {
    Query {
        _payment: WorkingLease,
    },
    Hdfs {
        _payment: prisena_format_worker_runtime::HdfsAllocationLoan,
    },
}
impl ExecutionFunding {
    fn reserve(&self, bytes: usize) -> Result<ExecutionPayment> {
        self.reserve_domain(Domain::Format, bytes)
    }
    fn reserve_domain(&self, domain: Domain, bytes: usize) -> Result<ExecutionPayment> {
        match self {
            Self::Query(working) => working
                .reserve(bytes)
                .map(|payment| ExecutionPayment::Query { _payment: payment })
                .map_err(|_| Error::Funding),
            Self::Hdfs(original) => {
                let layout = Layout::from_size_align(bytes, 1).map_err(|_| Error::Funding)?;
                let payment = match domain {
                    Domain::Format => original.reserve_working(layout),
                    Domain::Quarantine => original.reserve_range_quarantine(layout),
                }
                .map_err(|_| Error::Funding)?;
                Ok(ExecutionPayment::Hdfs { _payment: payment })
            }
        }
    }
}

struct State {
    grant: ImportedHostFormatPartition,
    working: ExecutionFunding,
    data: OwnedMutex<Data>,
    construction: Option<ExecutionPayment>,
    construction_format_bytes: usize,
}
impl Drop for State {
    fn drop(&mut self) {
        let valid = match self.data.get().lock() {
            Ok(data) => {
                !data.fault
                    && data.format_used == self.construction_format_bytes
                    && data.quarantine_used == 0
                    && data
                        .slots
                        .iter()
                        .all(|slot| !slot.reserved && slot.anchor.is_none())
            }
            Err(_) => false,
        };
        // Actual slot Vec and platform mutex backing die before the original
        // construction lease. Owner already deallocated ArcInner itself.
        self.data.destroy();
        if let Some(payment) = self.construction.take() {
            if valid {
                drop(payment);
            } else {
                // Admission stays faulted; retain the real W/P charge on an
                // unresolved original ledger, rather than report false zero.
                std::mem::forget(payment);
            }
        }
    }
}
struct Data {
    slots: Vec<Slot>,
    // One permanent local claim on imported Format control until State dies.
    // There is no API lending this construction amount to payload Quarantine.
    format_used: usize,
    quarantine_used: usize,
    closed: bool,
    bound: bool,
    fault: bool,
}
struct Slot {
    reserved: bool,
    anchor: Option<Anchor>,
}
impl Slot {
    fn empty() -> Self {
        Self {
            reserved: false,
            anchor: None,
        }
    }
}
struct Anchor {
    // This complete Bytes must Drop before either external payment.
    value: Bytes,
    _payments: Payments,
}

/// A concrete local subdivision of the already-imported Host Format share.
/// Its construction is private, and cannot mint or refund the remote Host debit.
#[derive(Clone, Copy)]
enum Domain {
    Format,
    Quarantine,
}
struct HostFormatLease {
    owner: Owner,
    domain: Domain,
    bytes: usize,
}
impl Drop for HostFormatLease {
    fn drop(&mut self) {
        let mut data = match self.owner.get().data.get().lock() {
            Ok(data) => data,
            Err(poison) => {
                let mut data = poison.into_inner();
                data.fault = true;
                data
            }
        };
        let used = match self.domain {
            Domain::Format => &mut data.format_used,
            Domain::Quarantine => &mut data.quarantine_used,
        };
        if let Some(next) = used.checked_sub(self.bytes) {
            *used = next;
        } else {
            data.fault = true;
        }
    }
}
struct Payments {
    // W retains original P; the actual Task pool already enforces its original
    // Query local+aggregate or actual local-execution account as selected.
    _working: ExecutionPayment,
    _host: HostFormatLease,
}
struct SlotReservation {
    owner: Owner,
    index: usize,
    active: bool,
}
impl Drop for SlotReservation {
    fn drop(&mut self) {
        if self.active {
            let mut data = match self.owner.get().data.get().lock() {
                Ok(data) => data,
                Err(poison) => {
                    let mut data = poison.into_inner();
                    data.fault = true;
                    data
                }
            };
            if let Some(slot) = data.slots.get_mut(self.index) {
                if slot.reserved && slot.anchor.is_none() {
                    slot.reserved = false;
                } else {
                    data.fault = true;
                }
            } else {
                data.fault = true;
            }
        }
    }
}

/// One canonical value keeper; retain it through actual consumers, independently
/// of source stop/drain. There is no constructor from Budget/Correlation.
pub struct RangeBufferRegistry {
    owner: Owner,
}
impl RangeBufferRegistry {
    /// Only an existing actual SDK source execution W is accepted. Resource
    /// validation is NOT original Job/source authentication. Native import must
    /// independently bind the actual Job/account/source before minting `grant`.
    /// An HDFS Open import uses its distinct original-loan entry below.
    ///
    /// Slots are a frozen caller plan; their exact allocation is charged before
    /// construction, bounded by BOTH actual W and imported Format control cap.
    pub fn admit(
        task: &TaskContext,
        working: QueryWorkingOwner,
        grant: ImportedHostFormatPartition,
        slots: NonZeroUsize,
    ) -> Result<Self> {
        grant.check_storage_bounds()?;
        if grant.hdfs_execution().is_some() {
            return Err(Error::Funding);
        }
        working
            .validate_resource_context(task)
            .map_err(|_| Error::Funding)?;
        // An original HDFS Open token cannot borrow another Query/Local Task's
        // W merely because resource sizes match. Its distinct entry below uses
        // that exact original Job without constructing a TaskContext.
        let working = ExecutionFunding::Query(working);
        Self::admit_original(working, grant, slots)
    }

    /// Consume the actual runtime-admitted HDFS source/Job input. The runtime
    /// already authenticated full witness/readiness/partition and the one-use
    /// FD; neither an anonymous Task nor a Query/Local pool is constructed.
    pub fn admit_hdfs(
        input: prisena_format_worker_runtime::source_range::HdfsReaderInput,
        slots: NonZeroUsize,
    ) -> Result<(
        Self,
        FundedRangeChannel<prisena_format_worker_runtime::source_range::HdfsRangeAuthority>,
    )> {
        let (descriptor, grant, original) = input.into_parts();
        if !grant
            .hdfs_execution()
            .is_some_and(|account| account.is_same_original(&original))
        {
            return Err(Error::Funding);
        }
        original.check_current().map_err(|_| Error::Authority)?;
        let registry = Self::admit_original(ExecutionFunding::Hdfs(original), grant, slots)?;
        let client = Client::attach(descriptor)?;
        let channel = registry.bind(client)?;
        Ok((registry, channel))
    }

    fn admit_original(
        working: ExecutionFunding,
        grant: ImportedHostFormatPartition,
        slots: NonZeroUsize,
    ) -> Result<Self> {
        grant.check_storage_bounds()?;
        let slot_layout = Layout::array::<Slot>(slots.get()).map_err(|_| Error::Funding)?;
        let construction_bytes = arc_layout::<State>()
            .map_err(|_| Error::Funding)?
            .checked_add(slot_layout.size())
            .and_then(|bytes| bytes.checked_add(native_mutex_bytes().ok()?))
            .ok_or(Error::Funding)?;
        if construction_bytes > grant.storage_limits().0 {
            return Err(Error::Funding);
        }
        let construction = working
            .reserve(construction_bytes)
            .map_err(|_| Error::Funding)?;
        grant.check_storage_bounds()?;
        // This original imported Format portion remains retained in State's
        // opaque grant through actual Arc/mutex/slot deallocation. It is never
        // lent to payload Quarantine or returned to the Host by a JobAck.
        let slots = exact_slots(slots.get(), slot_layout)?;
        Ok(Self {
            owner: Owner(Some(Arc::new(State {
                grant,
                working,
                data: OwnedMutex::new(Data {
                    slots,
                    format_used: construction_bytes,
                    quarantine_used: 0,
                    closed: false,
                    bound: false,
                    fault: false,
                }),
                construction: Some(construction),
                construction_format_bytes: construction_bytes,
            }))),
        })
    }
    /// Bind exactly once to the actual typed range Client. Concrete mutable
    /// quarantines remain private: only the trusted bridge can read, seal and
    /// post-fence that same body. A reusable token cannot publish caller bytes.
    pub fn bind<A: RangeAuthority>(&self, client: Client<A>) -> Result<FundedRangeChannel<A>> {
        if client.frozen_source() != self.owner.get().grant.source() {
            return Err(Error::Authority);
        }
        self.owner.get().grant.check_storage_bounds()?;
        let quote = std::mem::size_of::<FundedRangeChannel<A>>();
        let working = self
            .owner
            .get()
            .working
            .reserve(quote)
            .map_err(|_| Error::Funding)?;
        let host = self.owner.reserve_host(Domain::Format, quote)?;
        let mut data = self.owner.lock()?;
        self.owner.get().grant.check_storage_bounds()?;
        if data.closed || data.fault || data.bound {
            return Err(Error::Funding);
        }
        data.bound = true;
        drop(data);
        Ok(FundedRangeChannel {
            inner: BlockingRanges::new(
                client,
                FundedRangeBuffers {
                    owner: self.owner.clone(),
                },
            ),
            payments: Payments {
                _working: working,
                _host: host,
            },
        })
    }
    /// Value-storage retirement only, not a source/final receipt or Host refund.
    /// Outstanding aliases retain their actual original loans in private anchors
    /// and refuse this gate. The actual Job must still join/seal at real zero.
    pub fn retire(self) -> Result<()> {
        self.owner.close_and_retire()
    }
}
impl Drop for RangeBufferRegistry {
    fn drop(&mut self) {
        // Private anchors also retain Owner through their Host loans. If aliases
        // remain, this bounded self-retention keeps real loans alive rather than
        // refunding on a discarded keeper; actual Job nonzero/epoch retirement
        // must handle it. There is no hidden task, timer or forced reclamation.
        let _ = self.owner.close_and_retire();
    }
}

/// Only this named channel is public. No concrete mutable quarantine or seal
/// entry escapes to native callers. The original Client authority must already
/// cover its complete source/controller lifetime; these extra original loans
/// cover this concrete wrapper's selected inline storage as well.
pub struct FundedRangeChannel<A: RangeAuthority> {
    // Physical channel/authority close precedes both external wrapper loans.
    inner: BlockingRanges<A, FundedRangeBuffers>,
    payments: Payments,
}
impl<A: RangeAuthority> FundedRangeChannel<A> {
    pub fn len(&self) -> u64 {
        self.inner.len()
    }
    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
    pub fn read_range(
        &mut self,
        range: Range<u64>,
        control: &mut [u8; prisena_format_plugin_contract::reader_range::HEADER_BYTES],
    ) -> Result<Bytes> {
        self.inner.read_range(range, control)
    }
    pub fn close(&mut self) {
        self.inner.close();
    }
    pub fn finish(
        self,
        control: &mut [u8; prisena_format_plugin_contract::reader_range::HEADER_BYTES],
    ) -> Result<AwaitHostCompletion<A>> {
        let Self { inner, payments } = self;
        let result = inner.finish(control);
        drop(payments);
        result
    }
}

struct FundedRangeBuffers {
    owner: Owner,
}
impl RangeBuffers for FundedRangeBuffers {
    type Quarantine = FundedRangeQuarantine;
    fn allocate_quarantine(&mut self, offset: u64, bytes: usize) -> Result<Self::Quarantine> {
        if bytes == 0 || bytes > MAX_DATA_BYTES {
            return Err(Error::Limit);
        }
        self.owner.get().grant.check_storage_bounds()?;
        if offset
            .checked_add(u64::try_from(bytes).map_err(|_| Error::Limit)?)
            .is_none_or(|end| end > self.owner.get().grant.source().length)
        {
            return Err(Error::Limit);
        }
        self.owner.reap_unique()?;
        let slot = self.owner.reserve_slot()?;
        let data_layout = Layout::array::<u8>(bytes).map_err(|_| Error::Funding)?;
        let quote = data_layout
            .size()
            .checked_add(shared_bytes()?)
            .and_then(|n| n.checked_add(std::mem::size_of::<FundedRangeQuarantine>()))
            .and_then(|n| n.checked_add(std::mem::size_of::<PendingPublication>()))
            .and_then(|n| n.checked_add(3 * std::mem::size_of::<Bytes>()))
            .ok_or(Error::Funding)?;
        let local = self
            .owner
            .get()
            .working
            .reserve_domain(Domain::Quarantine, quote)
            .map_err(|_| Error::Funding)?;
        let host = self.owner.reserve_host(Domain::Quarantine, quote)?;
        let mut quarantine = FundedRangeQuarantine {
            bytes: None,
            payments: Some(Payments {
                _working: local,
                _host: host,
            }),
            slot: Some(slot),
            offset,
            length: bytes,
        };
        quarantine.bytes = Some(exact_bytes(bytes, data_layout)?);
        Ok(quarantine)
    }
}

struct FundedRangeQuarantine {
    bytes: Option<Vec<u8>>,
    payments: Option<Payments>,
    slot: Option<SlotReservation>,
    offset: u64,
    length: usize,
}
impl Drop for FundedRangeQuarantine {
    fn drop(&mut self) {
        // Provisional bytes physically free before original W/P and Host lease.
        drop(self.bytes.take());
        drop(self.payments.take());
        drop(self.slot.take());
    }
}
impl RangeQuarantine for FundedRangeQuarantine {
    fn writable(&mut self) -> &mut [u8] {
        self.bytes
            .as_mut()
            .expect("live quarantine bytes")
            .as_mut_slice()
    }
    fn seal(mut self, validated: &ValidatedRange) -> Result<Bytes> {
        let slot = self.slot.as_ref().ok_or(Error::Funding)?;
        let grant = &slot.owner.get().grant;
        grant.check_storage_bounds()?;
        if validated.correlation() != &grant.source().correlation
            || validated.offset() != self.offset
            || validated.bytes() != self.length
            || validated.deadline_ns() > grant.source().deadline_ns()
        {
            return Err(Error::Authority);
        }
        let mut pending = PendingPublication {
            // Vec capacity is exactly length, not a post-allocation estimate.
            value: Some(Bytes::from(self.bytes.take().ok_or(Error::Funding)?)),
            payments: self.payments.take(),
            slot: self.slot.take(),
            deadline_ns: validated.deadline_ns(),
        };
        pending.publish()
    }
}

struct PendingPublication {
    value: Option<Bytes>,
    payments: Option<Payments>,
    slot: Option<SlotReservation>,
    deadline_ns: u64,
}
impl Drop for PendingPublication {
    fn drop(&mut self) {
        drop(self.value.take());
        drop(self.payments.take());
        drop(self.slot.take());
    }
}
impl PendingPublication {
    fn publish(&mut self) -> Result<Bytes> {
        // Before any alias is published, force pinned Bytes' one Shared-box
        // promotion on this serial private owner. That exact Layout is prepaid.
        // This route never calls Bytes::from_owner (is_unique is always false).
        let external = self.value.as_ref().ok_or(Error::Funding)?.clone();
        let slot = self.slot.as_mut().ok_or(Error::Funding)?;
        let owner = slot.owner.clone();
        let mut data = owner.lock()?;
        owner.get().grant.check_storage_bounds()?;
        owner.get().grant.check_range_deadline(self.deadline_ns)?;
        if data.closed || data.fault {
            return Err(Error::Funding);
        }
        let target = data.slots.get_mut(slot.index).ok_or(Error::Funding)?;
        if !slot.active || !target.reserved || target.anchor.is_some() {
            return Err(Error::Funding);
        }
        let value = self.value.take().ok_or(Error::Funding)?;
        let payments = self.payments.take().ok_or(Error::Funding)?;
        target.anchor = Some(Anchor {
            value,
            _payments: payments,
        });
        target.reserved = false;
        slot.active = false;
        drop(data);
        Ok(external)
    }
}

/// Caller paid this exact nonzero Global Layout first. Build a Vec with EXACT
/// len/capacity, avoiding reserve_exact followed by an unprepaid capacity excess.
fn exact_bytes(bytes: usize, layout: Layout) -> Result<Vec<u8>> {
    if bytes == 0 || layout != Layout::array::<u8>(bytes).map_err(|_| Error::Funding)? {
        return Err(Error::Funding);
    }
    // SAFETY: nonzero checked u8 array Layout, matched by Vec's Global allocator
    // and later deallocation with precisely cap bytes/alignment1.
    let pointer = NonNull::new(unsafe { alloc(layout) }).ok_or(Error::Funding)?;
    // SAFETY: allocation covers bytes initialized u8 values; zero is valid u8.
    unsafe { pointer.as_ptr().write_bytes(0, bytes) };
    // SAFETY: sole fresh Global allocation, initialized len==cap==bytes; u8's
    // Layout matches allocation. Vec takes sole responsibility for deallocation.
    Ok(unsafe { Vec::from_raw_parts(pointer.as_ptr(), bytes, bytes) })
}

fn exact_slots(count: usize, layout: Layout) -> Result<Vec<Slot>> {
    if count == 0 || layout != Layout::array::<Slot>(count).map_err(|_| Error::Funding)? {
        return Err(Error::Funding);
    }
    // SAFETY: checked nonzero exact Slot-array Layout, paid before this call.
    let pointer = NonNull::new(unsafe { alloc(layout) })
        .ok_or(Error::Funding)?
        .cast::<Slot>();
    for index in 0..count {
        // SAFETY: each disjoint element is within the allocation, written once;
        // constructing an empty Slot has no allocation, panic or external owner.
        unsafe { pointer.as_ptr().add(index).write(Slot::empty()) };
    }
    // SAFETY: all count elements initialized, matching Global Layout/len/cap;
    // no previous Vec or other allocation owner exists.
    Ok(unsafe { Vec::from_raw_parts(pointer.as_ptr(), count, count) })
}

#[cfg(all(test, target_os = "macos", target_pointer_width = "64"))]
mod allocation_helper_tests {
    use super::*;

    // Pure finite allocator/Bytes checks only. These tests construct no Host
    // import token, Task pool, funding adapter, native source or receipt, and do
    // not claim production payment/anchor/native qualification.
    #[test]
    fn normal_exact_backing_is_initialized_and_promotes_without_copying() {
        let requested = 37;
        let layout = Layout::array::<u8>(requested).unwrap();
        let storage = exact_bytes(requested, layout).unwrap();
        assert_eq!(storage.len(), requested);
        assert_eq!(storage.capacity(), requested);
        assert!(storage.iter().all(|byte| *byte == 0));
        let pointer = storage.as_ptr();
        let anchor = Bytes::from(storage);
        let alias = anchor.clone();
        assert_eq!(anchor.as_ptr(), pointer);
        assert_eq!(alias.as_ptr(), pointer);
        assert!(!anchor.is_unique());
        drop(alias);
        assert!(anchor.is_unique());
        drop(anchor);
    }

    #[test]
    fn normal_exact_slots_have_the_requested_initialized_capacity() {
        let requested = 3;
        let layout = Layout::array::<Slot>(requested).unwrap();
        let slots = exact_slots(requested, layout).unwrap();
        assert_eq!(slots.len(), requested);
        assert_eq!(slots.capacity(), requested);
        assert_eq!((slots.as_ptr() as usize) % layout.align(), 0);
        assert!(
            slots
                .iter()
                .all(|slot| !slot.reserved && slot.anchor.is_none())
        );
        drop(slots);
    }
}

/// Exact existing two-slot HDFS range storage source, including every private
/// control/seal owner. Arrays are the SAME selected slots, not added capacity.
#[derive(Clone, Copy, Debug)]
pub struct HdfsRangeSourceLayouts {
    pub state_arc: Layout,
    pub two_slots: Layout,
    pub native_mutex: Layout,
    pub byte_shared: Layout,
    pub registry_working: Layout,
    pub channel_working: Layout,
    pub quarantine_working: Layout,
    pub pending_publication_working: Layout,
    pub anchor_working: Layout,
    pub reservation_working: Layout,
    pub payments_working: Layout,
    pub format_lease_working: Layout,
    pub maximum_data_bytes: usize,
    pub construction_control_upper: Layout,
}
pub fn hdfs_range_source_layouts() -> Result<HdfsRangeSourceLayouts> {
    use prisena_format_worker_runtime::source_range::HdfsRangeAuthority;
    Ok(HdfsRangeSourceLayouts {
        state_arc: Layout::new::<[usize; 2]>()
            .extend(Layout::new::<State>())
            .map_err(|_| Error::Funding)?
            .0
            .pad_to_align(),
        two_slots: Layout::array::<Slot>(2).map_err(|_| Error::Funding)?,
        native_mutex: prisena_format_worker_runtime::source_range::hdfs_native_mutex_layout()
            .map_err(|_| Error::Funding)?,
        byte_shared: Layout::from_size_align(shared_bytes()?, std::mem::align_of::<usize>())
            .map_err(|_| Error::Funding)?,
        registry_working: Layout::new::<RangeBufferRegistry>(),
        channel_working: Layout::new::<FundedRangeChannel<HdfsRangeAuthority>>(),
        quarantine_working: Layout::new::<FundedRangeQuarantine>(),
        pending_publication_working: Layout::new::<PendingPublication>(),
        anchor_working: Layout::new::<Anchor>(),
        reservation_working: Layout::new::<SlotReservation>(),
        payments_working: Layout::new::<Payments>(),
        format_lease_working: Layout::new::<HostFormatLease>(),
        maximum_data_bytes: MAX_DATA_BYTES,
        construction_control_upper: Layout::from_size_align(
            arc_layout::<State>()
                .map_err(|_| Error::Funding)?
                .checked_add(Layout::array::<Slot>(2).map_err(|_| Error::Funding)?.size())
                .and_then(|n| n.checked_add(native_mutex_bytes().ok()?))
                .ok_or(Error::Funding)?,
            1,
        )
        .map_err(|_| Error::Funding)?,
    })
}
