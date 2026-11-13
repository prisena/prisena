//! Source-priced platform stack/TCB and owned packet for SAME Jobs role.
//! This is no source qualifier. Darwin TCB/TLV/scheduler and runtime Parker/seed
//! still require their independent source price before raw qualification.
use super::{WorkerConnectionError as E, native_job_reader::RawJobReaderWork};
use bytes::native_funding::{Charge, RequestedLayout, Role, ScopeRef};
use std::{
    alloc::Layout,
    cell::UnsafeCell,
    mem::{ManuallyDrop, MaybeUninit},
    ptr::NonNull,
    sync::atomic::{AtomicBool, Ordering},
};
unsafe extern "C" {
    #[link_name = "mach_task_self_"]
    static MACH_TASK_SELF: libc::mach_port_t;
    #[link_name = "pthread_attr_setguardsize"]
    fn set_guard_size(attr: *mut libc::pthread_attr_t, bytes: usize) -> libc::c_int;
    #[link_name = "mach_vm_region_recurse"]
    fn region_recurse(
        task: libc::mach_port_t,
        address: *mut u64,
        size: *mut u64,
        depth: *mut u32,
        info: *mut i32,
        count: *mut u32,
    ) -> libc::kern_return_t;

}
/// Allocation-free optional observer for the actual joined financial source.
/// No source/payment/free fact can be created by installing this callback.
#[cfg(feature = "hdfs-reader-test-barriers")]
pub type NativeRawThreadFinancialObserver = unsafe extern "C" fn(u32, usize, usize, usize, usize);
#[cfg(feature = "hdfs-reader-test-barriers")]
static FINANCIAL_OBSERVER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// # Safety
/// Financial test instrumentation only. Callback must be allocation-free,
/// non-reentrant, non-panicking, and must not touch Scope/payer/IO/constructors.
/// No Source/profile/permission is conferred; collector overflow is failure.
#[cfg(feature = "hdfs-reader-test-barriers")]
pub unsafe fn set_native_raw_thread_financial_observer(
    observer: Option<NativeRawThreadFinancialObserver>,
) {
    FINANCIAL_OBSERVER.store(observer.map_or(0, |f| f as usize), Ordering::Release);
}
#[inline]
pub(super) fn financial_observe(tag: u32, a: usize, b: usize, c: usize, d: usize) {
    #[cfg(feature = "hdfs-reader-test-barriers")]
    {
        let work = (tag, a, b, c, d);
        let function = FINANCIAL_OBSERVER.load(Ordering::Acquire);
        if function != 0 {
            let observer: NativeRawThreadFinancialObserver =
                unsafe { std::mem::transmute(function) };
            unsafe { observer(work.0, work.1, work.2, work.3, work.4) };
        }
    }
    #[cfg(not(feature = "hdfs-reader-test-barriers"))]
    let _ = (tag, a, b, c, d);
}
const STACK_BYTES: usize = 2 * 1024 * 1024;
#[cfg(test)]
static DIAG: [std::sync::atomic::AtomicUsize; 16] =
    [const { std::sync::atomic::AtomicUsize::new(0) }; 16];
#[inline]
fn record_diagnostic(slot: usize, value: usize) {
    #[cfg(test)]
    DIAG[slot].store(value, Ordering::Release);
    #[cfg(not(test))]
    let _ = (slot, value);
}

struct Mapping {
    address: NonNull<libc::c_void>,
    bytes: usize,
}
unsafe impl Send for Mapping {}
impl Mapping {
    fn create(bytes: usize) -> Result<Self, E> {
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                bytes,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(E::CapacityExceeded);
        }
        Ok(Self {
            address: NonNull::new(ptr).ok_or(E::CapacityExceeded)?,
            bytes,
        })
    }
    fn unmap(self) -> Result<(), Self> {
        if unsafe { libc::munmap(self.address.as_ptr(), self.bytes) } == 0 {
            Ok(())
        } else {
            Err(self)
        }
    }
}
// Public SDK VM_REGION_SUBMAP_INFO_V0_COUNT_64 is16 natural_t words.
// We request the stable v0 prefix only and inspect no opaque/private fields.
struct VmQuery {
    address: u64,
    size: u64,
    depth: u32,
    info: [i32; 16],
    count: u32,
}
fn vm_range_is_unmapped(mapping: &Mapping) -> Result<bool, E> {
    let begin =
        u64::try_from(mapping.address.as_ptr() as usize).map_err(|_| E::CapacityExceeded)?;
    let end = begin
        .checked_add(u64::try_from(mapping.bytes).map_err(|_| E::CapacityExceeded)?)
        .ok_or(E::CapacityExceeded)?;
    let mut query = VmQuery {
        address: begin,
        size: 0,
        depth: 0,
        info: [0; 16],
        count: 16,
    };
    // Public query returns the mapping containing begin, or the next mapping
    // after it. Depth0 refuses any overlapping submap as conservatively live.
    // No memory-object-name right is requested/exported by this API.
    let result = unsafe {
        region_recurse(
            MACH_TASK_SELF,
            &mut query.address,
            &mut query.size,
            &mut query.depth,
            query.info.as_mut_ptr(),
            &mut query.count,
        )
    };
    record_diagnostic(9, result as usize);
    record_diagnostic(10, query.address as usize);
    record_diagnostic(11, query.size as usize);
    record_diagnostic(12, query.count as usize);
    record_diagnostic(13, query.depth as usize);
    match result {
        1 => Ok(true), // KERN_INVALID_ADDRESS: no mapped entry at/after begin.
        0 if query.count == 16
            && query.size != 0
            && query.address.checked_add(query.size).is_some() =>
        {
            Ok(query.address >= end)
        }
        _ => Err(E::FailedPrecondition),
    }
}
#[derive(Clone, Copy)]
struct Recipe {
    page: usize,
    stack_bytes: usize,
    stack_mapping: usize,
    pthread_offset: usize,
    alternate_bytes: usize,
    alternate_mapping: usize,
}
fn recipe() -> Result<Recipe, E> {
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if page <= 0 {
        return Err(E::FailedPrecondition);
    }
    let page = page as usize;
    if !page.is_power_of_two()
        || !STACK_BYTES.is_multiple_of(page)
        || STACK_BYTES < libc::PTHREAD_STACK_MIN
    {
        return Err(E::FailedPrecondition);
    }
    let alt = libc::SIGSTKSZ;
    let alternate_bytes = alt
        .checked_add(page - 1)
        .map(|n| n & !(page - 1))
        .ok_or(E::CapacityExceeded)?;
    // Selected primary libpthread source: tsd offset224 + macOS768 pointer
    // slots; SDK public opaque2words+8176 is an independent upper bound, not
    // a private/opaque size equality. The private equality assertion is off.
    let opaque = 2usize
        .checked_mul(std::mem::size_of::<usize>())
        .and_then(|n| n.checked_add(libc::__PTHREAD_SIZE__))
        .ok_or(E::CapacityExceeded)?;
    let private_source_bound = 224usize
        .checked_add(
            768usize
                .checked_mul(std::mem::size_of::<usize>())
                .ok_or(E::CapacityExceeded)?,
        )
        .ok_or(E::CapacityExceeded)?;
    if !cfg!(all(target_os = "macos", target_pointer_width = "64")) || private_source_bound > opaque
    {
        return Err(E::FailedPrecondition);
    }
    let tcb_mapping = opaque
        .checked_add(page - 1)
        .map(|n| n & !(page - 1))
        .ok_or(E::CapacityExceeded)?;
    // Primary types_internal.h PTHREAD_T_OFFSET. Explicit stack size avoids
    // std RUST_MIN_STACK environment/lazy allocation. Noncustomstack avoids
    // pthread_join's parent-TSD cached semaphore constructor entirely.
    let pthread_offset = if cfg!(target_arch = "aarch64") {
        12 * 1024
    } else {
        0
    };
    let pthread_offset = STACK_BYTES
        .checked_add(pthread_offset)
        .and_then(|n| n.checked_add(page))
        .ok_or(E::CapacityExceeded)?;
    let stack_mapping = pthread_offset
        .checked_add(tcb_mapping)
        .and_then(|n| n.checked_add(page - 1))
        .map(|n| n & !(page - 1))
        .ok_or(E::CapacityExceeded)?;
    Ok(Recipe {
        page,
        stack_bytes: STACK_BYTES,
        stack_mapping,
        pthread_offset,
        alternate_bytes,
        alternate_mapping: alternate_bytes
            .checked_add(page)
            .ok_or(E::CapacityExceeded)?,
    })
}
struct Packet {
    work: UnsafeCell<Option<RawJobReaderWork>>,
    finished: AtomicBool,
    failed: AtomicBool,
    scope: Option<ScopeRef>,
    alternate: *mut libc::c_void,
    alternate_bytes: usize,
}
unsafe impl Send for Packet {}
unsafe impl Sync for Packet {}
pub(super) struct Handle {
    native: libc::pthread_t,
    packet: Option<NonNull<Packet>>,
    stack: Option<Mapping>,
    alternate: Option<Mapping>,
    scope: Option<ScopeRef>,
    payment: ManuallyDrop<Option<Charge>>,
    joined: bool,
}
unsafe impl Send for Handle {}
pub fn native_raw_reader_thread_requested_layouts() -> Result<[RequestedLayout; 9], E> {
    let r = recipe()?;
    let tls = super::native_thread_tls::native_raw_reader_thread_tls_requested_layouts()?;
    Ok([
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::from_size_align(r.stack_mapping, r.page)
                .map_err(|_| E::CapacityExceeded)?,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::from_size_align(r.alternate_mapping, r.page)
                .map_err(|_| E::CapacityExceeded)?,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<Packet>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<Handle>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<VmQuery>(),
        },
        tls[0],
        tls[1],
        tls[2],
        RequestedLayout {
            role: Role::Backing,
            layout: if cfg!(feature = "hdfs-reader-test-barriers") {
                Layout::new::<(u32, usize, usize, usize, usize)>()
            } else {
                Layout::new::<()>()
            },
        },
    ])
}
fn fault(scope: Option<&ScopeRef>) {
    if let Some(scope) = scope {
        let _ = scope.mark_source_fault();
    }
}
extern "C" fn entry(raw: *mut libc::c_void) -> *mut libc::c_void {
    // Only this child touches work; the parent reads atomic readiness and
    // does not access/destruct the packet until successful pthread_join.
    let packet = unsafe { &*(raw.cast::<Packet>()) };
    financial_observe(2, raw as usize, 0, 0, 0);
    record_diagnostic(0, 1);
    let alternate = libc::stack_t {
        ss_sp: packet.alternate,
        ss_size: packet.alternate_bytes,
        ss_flags: 0,
    };
    // Read-only query FIRST: never overwrite a foreign active stack and
    // discover its ownership only afterwards. This new thread is exclusive.
    let mut old = MaybeUninit::<libc::stack_t>::zeroed();
    if unsafe { libc::sigaltstack(std::ptr::null(), old.as_mut_ptr()) } != 0 {
        record_diagnostic(1, unsafe { *libc::__error() } as usize);
        packet.failed.store(true, Ordering::Release);
        fault(packet.scope.as_ref());
        packet.finished.store(true, Ordering::Release);
        return std::ptr::null_mut();
    }
    let old = unsafe { old.assume_init() };
    record_diagnostic(15, old.ss_flags as usize);
    if old.ss_flags & libc::SS_DISABLE == 0 {
        packet.failed.store(true, Ordering::Release);
        fault(packet.scope.as_ref());
        packet.finished.store(true, Ordering::Release);
        return std::ptr::null_mut();
    }
    if unsafe { libc::sigaltstack(&alternate, std::ptr::null_mut()) } != 0 {
        record_diagnostic(1, unsafe { *libc::__error() } as usize);
        packet.failed.store(true, Ordering::Release);
        fault(packet.scope.as_ref());
        packet.finished.store(true, Ordering::Release);
        return std::ptr::null_mut();
    }
    record_diagnostic(0, 2);
    let work = unsafe { &mut *packet.work.get() }.take();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        super::native_job_reader::run_thread_work(work)
    }));
    if outcome.is_err() {
        record_diagnostic(1, unsafe { *libc::__error() } as usize);
        packet.failed.store(true, Ordering::Release);
        fault(packet.scope.as_ref());
        // Unknown panic payload/implicit platform owner: keep whole debt.
        std::mem::forget(outcome);
    }
    // Keep OUR paid alternate mapping enabled through all pthread TLS
    // destructors and final kernel termination. This thread is never reused
    // by a caller, so no previous caller stack must be restored. In particular
    // do not invoke the platform's failing disabled+zero-size restore API.
    // Only successful real pthread_join permits the parent to unmap it.
    // Readiness is not a physical receipt. join waits through TLS destruction.
    record_diagnostic(0, 3);
    packet.finished.store(true, Ordering::Release);
    std::ptr::null_mut()
}
pub(super) fn spawn(work: RawJobReaderWork, scope: &ScopeRef) -> Result<Handle, E> {
    let r = recipe()?;
    let actual = native_raw_reader_thread_requested_layouts()?;
    let fee = super::native_job_queue::reserve(scope, &actual)?;
    let mut total = 0usize;
    for request in &actual {
        total = total
            .checked_add(request.layout.size())
            .ok_or(E::CapacityExceeded)?;
    }
    financial_observe(
        1,
        total,
        actual[5].layout.size(),
        actual[6].layout.size(),
        actual[7].layout.size(),
    );
    construct(Some(work), Some(scope), Some(fee), r)
}
fn construct(
    work: Option<RawJobReaderWork>,
    scope: Option<&ScopeRef>,
    fee: Option<Charge>,
    r: Recipe,
) -> Result<Handle, E> {
    // Install the affine guard BEFORE the first mmap/Box/platform constructor.
    // Any error/unwind keeps the complete original debt and any partial owners.
    // Any partial constructor failure keeps its entire prior reservation.
    let mut handle = Handle {
        native: unsafe { std::mem::zeroed() },
        packet: None,
        stack: None,
        alternate: None,
        scope: scope.cloned(),
        payment: ManuallyDrop::new(fee),
        joined: false,
    };
    handle.alternate = Some(Mapping::create(r.alternate_mapping)?);
    let alternate = handle.alternate.as_ref().ok_or(E::FailedPrecondition)?;
    if unsafe { libc::mprotect(alternate.address.as_ptr(), r.page, libc::PROT_NONE) } != 0 {
        return Err(E::FailedPrecondition);
    }
    let packet = Box::new(Packet {
        work: UnsafeCell::new(work),
        finished: AtomicBool::new(false),
        failed: AtomicBool::new(false),
        scope: scope.cloned(),
        alternate: unsafe { alternate.address.as_ptr().cast::<u8>().add(r.page).cast() },
        alternate_bytes: r.alternate_bytes,
    });
    let pointer = NonNull::from(Box::leak(packet));
    handle.packet = Some(pointer);
    let mut attr = MaybeUninit::<libc::pthread_attr_t>::uninit();
    if unsafe { libc::pthread_attr_init(attr.as_mut_ptr()) } != 0 {
        return Err(E::FailedPrecondition);
    }
    let mut attr = unsafe { attr.assume_init() };
    let set = unsafe { libc::pthread_attr_setstacksize(&mut attr, r.stack_bytes) };
    let guard = if set == 0 {
        unsafe { set_guard_size(&mut attr, r.page) }
    } else {
        set
    };
    if set != 0 || guard != 0 {
        unsafe { libc::pthread_attr_destroy(&mut attr) };
        return Err(E::FailedPrecondition);
    }
    let result =
        unsafe { libc::pthread_create(&mut handle.native, &attr, entry, pointer.as_ptr().cast()) };
    let destroy = unsafe { libc::pthread_attr_destroy(&mut attr) };
    if result != 0 || destroy != 0 {
        return Err(E::FailedPrecondition);
    }
    // This complete native region comes from the primary noncustomstack recipe,
    // independently of observation. Libpthread owns its unmap, never Host.
    let native = handle.native as usize;
    let address = native
        .checked_sub(r.pthread_offset)
        .ok_or(E::FailedPrecondition)?;
    if address % r.page != 0 {
        return Err(E::FailedPrecondition);
    }
    handle.stack = Some(Mapping {
        address: NonNull::new(address as *mut libc::c_void).ok_or(E::FailedPrecondition)?,
        bytes: r.stack_mapping,
    });
    record_diagnostic(2, handle.native as usize);
    record_diagnostic(3, address);
    record_diagnostic(4, r.stack_mapping);
    #[cfg(test)]
    {
        record_diagnostic(5, unsafe { libc::pthread_get_stackaddr_np(handle.native) }
            as usize);
        record_diagnostic(6, unsafe { libc::pthread_get_stacksize_np(handle.native) });
    }
    Ok(handle)
}
impl Handle {
    pub(super) fn is_finished(&self) -> bool {
        self.packet
            .is_some_and(|p| unsafe { p.as_ref() }.finished.load(Ordering::Acquire))
    }
    /// Returned affine payment stays held OUTSIDE this consuming helper until
    /// Handle/packet/fields are destroyed and platform region and own alternate mapping really unmapped.
    #[inline(never)]
    pub(super) fn join(mut self) -> Result<Option<Charge>, E> {
        record_diagnostic(7, 1);
        let join_result = unsafe { libc::pthread_join(self.native, std::ptr::null_mut()) };
        record_diagnostic(8, join_result as usize);
        if join_result != 0 {
            return Err(E::FailedPrecondition);
        }
        record_diagnostic(7, 2);
        self.joined = true;
        let failed = self
            .packet
            .is_some_and(|p| unsafe { p.as_ref() }.failed.load(Ordering::Acquire));
        if let Some(pointer) = self.packet.take() {
            drop(unsafe { Box::from_raw(pointer.as_ptr()) });
        }
        if let Some(mapping) = self.stack.as_ref()
            && !vm_range_is_unmapped(mapping)?
        {
            return Err(E::FailedPrecondition);
        }
        record_diagnostic(7, 3);
        self.stack = None;
        if let Some(mapping) = self.alternate.take()
            && let Err(mapping) = mapping.unmap()
        {
            self.alternate = Some(mapping);
            return Err(E::FailedPrecondition);
        }
        record_diagnostic(7, 4);
        record_diagnostic(14, usize::from(failed));
        if failed {
            return Err(E::FailedPrecondition);
        }
        // All true pthread/TLS and packet/VM physical boundaries completed;
        // actual scope Charge remains held until outside helper RETURN below.
        financial_observe(3, 0, 0, 0, 0);
        let fee = unsafe { ManuallyDrop::take(&mut self.payment) };
        self.payment = ManuallyDrop::new(None);
        drop(self);
        Ok(fee)
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.joined
            || self.packet.is_some()
            || self.stack.is_some()
            || self.alternate.is_some()
            || self.payment.is_some()
        {
            fault(self.scope.as_ref());
            // Unknown exit, partial ctor or skipped join: no detached thread
            // can observe freed packet/stack, and no fee returns as success.
            if let Some(packet) = self.packet.take() {
                let _ = packet;
            }
            let _ = self.stack.take();
            let _ = self.alternate.take();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_jobs_pthread_packet_system_free_and_complete_platform_vm_unmaps_follow_real_join() {
        let handle = construct(None, None, None, recipe().unwrap()).unwrap();
        let packet = handle.packet.unwrap().as_ptr() as usize;
        let stack = Mapping {
            address: handle.stack.as_ref().unwrap().address,
            bytes: handle.stack.as_ref().unwrap().bytes,
        };
        let alternate = Mapping {
            address: handle.alternate.as_ref().unwrap().address,
            bytes: handle.alternate.as_ref().unwrap().bytes,
        };
        let _serial = super::super::retirement::tests::watch_two(packet, packet);
        let fee = handle.join().unwrap_or_else(|error|panic!("actual pthread exit refused {error:?}; diag[childStage,childErr,tcb,sourceBase,sourceExtent,actualStackTop,actualStackSize,joinStage,joinRC,VMQueryRC,nextRegionAddress,nextRegionSize,infoCount,depth,childFailed,oldAltFlags]={:?}",DIAG.each_ref().map(|v|v.load(Ordering::Acquire))));
        assert!(
            fee.is_none(),
            "mechanism-only None never qualifies a source"
        );
        assert!(
            super::super::retirement::tests::both_freed(),
            "actual Packet Box Systemfree after join"
        );
        assert!(
            vm_range_is_unmapped(&stack).unwrap(),
            "complete original platform stack+TCB VM extent must have no overlapping region"
        );
        assert!(
            vm_range_is_unmapped(&alternate).unwrap(),
            "complete alternate-stack VM extent must have no overlapping region"
        );
        super::super::retirement::tests::clear_two();
    }
    #[test]
    fn public_vm_range_query_distinguishes_live_mapping_from_actual_unmap() {
        let mapping = Mapping::create(recipe().unwrap().page).unwrap();
        assert!(
            !vm_range_is_unmapped(&mapping).unwrap(),
            "mapped but nonresident/protected is still physically live"
        );
        let saved = Mapping {
            address: mapping.address,
            bytes: mapping.bytes,
        };
        assert!(mapping.unmap().is_ok());
        assert!(
            vm_range_is_unmapped(&saved).unwrap(),
            "actual munmap removes entire publicVMregion"
        );
    }
}
