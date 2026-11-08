//! Fixed SAME BlockingPool worker platform packet; no std thread/closure grant.
//! Public VM absence follows real pthread_join through TLS destruction.
use crate::grpc::{PreparedGrpcRuntime as ThreadWork, ProcessServeExit};
use bytes::native_funding::Charge;
use bytes::native_funding::Error as E;
use bytes::native_funding::SourceOperation;
use bytes::native_funding::{RequestedLayout, Role, ScopeRef};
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
const STACK_BYTES: usize = 2 * 1024 * 1024;
#[inline]
fn financial_observe(tag: u32, a: usize, b: usize, c: usize, d: usize) {
    let _ = (tag, a, b, c, d);
}
#[inline]
fn record_diagnostic(_slot: usize, _value: usize) {}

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
            return Err(E::Capacity);
        }
        Ok(Self {
            address: NonNull::new(ptr).ok_or(E::Capacity)?,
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
    let begin = u64::try_from(mapping.address.as_ptr() as usize).map_err(|_| E::Capacity)?;
    let end = begin
        .checked_add(u64::try_from(mapping.bytes).map_err(|_| E::Capacity)?)
        .ok_or(E::Capacity)?;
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
        _ => Err(E::ScopeMismatch),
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
        return Err(E::ScopeMismatch);
    }
    let page = page as usize;
    if !page.is_power_of_two()
        || !STACK_BYTES.is_multiple_of(page)
        || STACK_BYTES < libc::PTHREAD_STACK_MIN
    {
        return Err(E::ScopeMismatch);
    }
    let alt = libc::SIGSTKSZ;
    let alternate_bytes = alt
        .checked_add(page - 1)
        .map(|n| n & !(page - 1))
        .ok_or(E::Capacity)?;
    // Selected primary libpthread source: tsd offset224 + macOS768 pointer
    // slots; SDK public opaque2words+8176 is an independent upper bound, not
    // a private/opaque size equality. The private equality assertion is off.
    let opaque = 2usize
        .checked_mul(std::mem::size_of::<usize>())
        .and_then(|n| n.checked_add(libc::__PTHREAD_SIZE__))
        .ok_or(E::Capacity)?;
    let private_source_bound = 224usize
        .checked_add(
            768usize
                .checked_mul(std::mem::size_of::<usize>())
                .ok_or(E::Capacity)?,
        )
        .ok_or(E::Capacity)?;
    if !cfg!(all(target_os = "macos", target_pointer_width = "64")) || private_source_bound > opaque
    {
        return Err(E::ScopeMismatch);
    }
    let tcb_mapping = opaque
        .checked_add(page - 1)
        .map(|n| n & !(page - 1))
        .ok_or(E::Capacity)?;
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
        .ok_or(E::Capacity)?;
    let stack_mapping = pthread_offset
        .checked_add(tcb_mapping)
        .and_then(|n| n.checked_add(page - 1))
        .map(|n| n & !(page - 1))
        .ok_or(E::Capacity)?;
    Ok(Recipe {
        page,
        stack_bytes: STACK_BYTES,
        stack_mapping,
        pthread_offset,
        alternate_bytes,
        alternate_mapping: alternate_bytes.checked_add(page).ok_or(E::Capacity)?,
    })
}
struct Packet {
    work: UnsafeCell<Option<ThreadWork>>,
    result: UnsafeCell<Option<Result<ProcessServeExit, crate::GrpcRuntimeError>>>,
    finished: AtomicBool,
    // Same source packet startup handshake; never a second Task/channel/role.
    started: AtomicBool,
    failed: AtomicBool,
    scope: Option<ScopeRef>,
    alternate: *mut libc::c_void,
    alternate_bytes: usize,
}
unsafe impl Send for Packet {}
unsafe impl Sync for Packet {}
pub(crate) struct ThreadHandle {
    native: libc::pthread_t,
    packet: Option<NonNull<Packet>>,
    stack: Option<Mapping>,
    alternate: Option<Mapping>,
    scope: Option<ScopeRef>,
    payment: ManuallyDrop<Option<Charge>>,
    joined: bool,
}
unsafe impl Send for ThreadHandle {}
pub(super) fn requested_layouts() -> Result<[RequestedLayout; 8], E> {
    let r = recipe()?;
    let tls = super::tls::requested_layouts()?;
    Ok([
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::from_size_align(r.stack_mapping, r.page).map_err(|_| E::Capacity)?,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::from_size_align(r.alternate_mapping, r.page)
                .map_err(|_| E::Capacity)?,
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<Packet>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<ThreadHandle>(),
        },
        RequestedLayout {
            role: Role::Backing,
            layout: Layout::new::<VmQuery>(),
        },
        tls[0],
        tls[1],
        tls[2],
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
    // Fixed borrowed name: no String/CString/Builder closure constructor.
    if unsafe { libc::pthread_setname_np(c"prisena-format-worker-runtime".as_ptr()) } != 0 {
        packet.failed.store(true, Ordering::Release);
        fault(packet.scope.as_ref());
        packet.finished.store(true, Ordering::Release);
        packet.started.store(true, Ordering::Release);
        return std::ptr::null_mut();
    }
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
        packet.started.store(true, Ordering::Release);
        return std::ptr::null_mut();
    }
    let old = unsafe { old.assume_init() };
    record_diagnostic(15, old.ss_flags as usize);
    if old.ss_flags & libc::SS_DISABLE == 0 {
        packet.failed.store(true, Ordering::Release);
        fault(packet.scope.as_ref());
        packet.finished.store(true, Ordering::Release);
        packet.started.store(true, Ordering::Release);
        return std::ptr::null_mut();
    }
    if unsafe { libc::sigaltstack(&alternate, std::ptr::null_mut()) } != 0 {
        record_diagnostic(1, unsafe { *libc::__error() } as usize);
        packet.failed.store(true, Ordering::Release);
        fault(packet.scope.as_ref());
        packet.finished.store(true, Ordering::Release);
        packet.started.store(true, Ordering::Release);
        return std::ptr::null_mut();
    }
    record_diagnostic(0, 2);
    // Parent may publish the actual FIFO Task only after the fixed platform
    // prelude succeeded. No Worker metrics/registry ownership exists earlier.
    packet.started.store(true, Ordering::Release);
    let work = unsafe { &mut *packet.work.get() }.take();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let work = work.ok_or(crate::GrpcRuntimeError::InvalidConfiguration)?;
        work.run_deferred()
    }));
    match outcome {
        Ok(result) => {
            unsafe { &mut *packet.result.get() }.replace(result);
        }
        Err(payload) => {
            record_diagnostic(1, unsafe { *libc::__error() } as usize);
            packet.failed.store(true, Ordering::Release);
            fault(packet.scope.as_ref());
            // Unknown panic payload/implicit platform owner: keep whole debt.
            std::mem::forget(payload);
        }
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
pub(crate) struct ThreadPrepayment {
    recipe: Recipe,
    fee: Option<Charge>,
}
pub(crate) fn prepay(scope: &ScopeRef) -> Result<ThreadPrepayment, E> {
    let recipe = recipe()?;
    let actual = requested_layouts()?;
    let fee = scope.reserve_source_request(unsafe {
        bytes::native_funding::SourceAllocationRequest::from_source(
            SourceOperation::NativeWorkerProcessThread,
            bytes::native_funding::AllocationRequest {
                actual: &actual,
                ipc: bytes::native_funding::IpcCharge::Control,
            },
        )
    })?;
    Ok(ThreadPrepayment {
        recipe,
        fee: Some(fee),
    })
}
pub(crate) fn spawn(work: ThreadWork, mut prepaid: ThreadPrepayment) -> Result<ThreadHandle, E> {
    let fee = prepaid.fee.take().expect("one prepaid worker source");
    let scope = work.source_scope().ok_or(E::ScopeMismatch)?;
    construct(Some(work), Some(&scope), Some(fee), prepaid.recipe)
}
fn construct(
    work: Option<ThreadWork>,
    scope: Option<&ScopeRef>,
    fee: Option<Charge>,
    r: Recipe,
) -> Result<ThreadHandle, E> {
    // Install the affine guard BEFORE the first mmap/Box/platform constructor.
    // Any error/unwind keeps the complete original debt and any partial owners.
    // Any partial constructor failure keeps its entire prior reservation.
    let mut handle = ThreadHandle {
        native: unsafe { std::mem::zeroed() },
        packet: None,
        stack: None,
        alternate: None,
        scope: scope.cloned(),
        payment: ManuallyDrop::new(fee),
        joined: false,
    };
    handle.alternate = Some(Mapping::create(r.alternate_mapping)?);
    let alternate = handle.alternate.as_ref().ok_or(E::ScopeMismatch)?;
    if unsafe { libc::mprotect(alternate.address.as_ptr(), r.page, libc::PROT_NONE) } != 0 {
        return Err(E::ScopeMismatch);
    }
    let packet = Box::new(Packet {
        work: UnsafeCell::new(work),
        result: UnsafeCell::new(None),
        finished: AtomicBool::new(false),
        started: AtomicBool::new(false),
        failed: AtomicBool::new(false),
        scope: scope.cloned(),
        alternate: unsafe { alternate.address.as_ptr().cast::<u8>().add(r.page).cast() },
        alternate_bytes: r.alternate_bytes,
    });
    let pointer = NonNull::from(Box::leak(packet));
    handle.packet = Some(pointer);
    financial_observe(
        0,
        pointer.as_ptr() as usize,
        Layout::new::<Packet>().size(),
        0,
        0,
    );
    let mut attr = MaybeUninit::<libc::pthread_attr_t>::uninit();
    if unsafe { libc::pthread_attr_init(attr.as_mut_ptr()) } != 0 {
        return Err(E::ScopeMismatch);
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
        return Err(E::ScopeMismatch);
    }
    let result =
        unsafe { libc::pthread_create(&mut handle.native, &attr, entry, pointer.as_ptr().cast()) };
    let destroy = unsafe { libc::pthread_attr_destroy(&mut attr) };
    if result != 0 || destroy != 0 {
        return Err(E::ScopeMismatch);
    }
    // This complete native region comes from the primary noncustomstack recipe,
    // independently of observation. Libpthread owns its unmap, never pool.
    let native = handle.native as usize;
    let address = native
        .checked_sub(r.pthread_offset)
        .ok_or(E::ScopeMismatch)?;
    if address % r.page != 0 {
        return Err(E::ScopeMismatch);
    }
    handle.stack = Some(Mapping {
        address: NonNull::new(address as *mut libc::c_void).ok_or(E::ScopeMismatch)?,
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
    // A failed child prelude must never look like an available source worker:
    // otherwise its queued Task cannot run and its packet-held shutdown Sender
    // would keep shutdown waiting forever. The SAME packet is already paid.
    while !unsafe { pointer.as_ref() }.started.load(Ordering::Acquire) {
        std::hint::spin_loop();
        std::thread::yield_now();
    }
    if unsafe { pointer.as_ref() }.failed.load(Ordering::Acquire) {
        // Real join drops the uncalled ThreadWork/shutdown Sender and frees the
        // actual packet/platform/alternate regions. Fault keeps whole debt.
        if let Ok((_result, fee)) = handle.join() {
            std::mem::forget(fee);
        }
        return Err(E::ScopeMismatch);
    }
    Ok(handle)
}
impl ThreadHandle {
    /// Returned affine payment stays held OUTSIDE this consuming helper until
    /// Handle/packet/fields are destroyed and platform region and own alternate mapping really unmapped.
    #[inline(never)]
    pub(crate) fn join(
        mut self,
    ) -> Result<
        (
            Result<ProcessServeExit, crate::GrpcRuntimeError>,
            Option<Charge>,
        ),
        E,
    > {
        record_diagnostic(7, 1);
        let join_result = unsafe { libc::pthread_join(self.native, std::ptr::null_mut()) };
        record_diagnostic(8, join_result as usize);
        if join_result != 0 {
            return Err(E::ScopeMismatch);
        }
        record_diagnostic(7, 2);
        self.joined = true;
        let failed = self
            .packet
            .is_some_and(|p| unsafe { p.as_ref() }.failed.load(Ordering::Acquire));
        let result = if let Some(pointer) = self.packet.as_ref() {
            unsafe { &mut *pointer.as_ref().result.get() }.take()
        } else {
            None
        };
        if let Some(pointer) = self.packet.take() {
            drop(unsafe { Box::from_raw(pointer.as_ptr()) });
            financial_observe(
                2,
                pointer.as_ptr() as usize,
                Layout::new::<Packet>().size(),
                0,
                0,
            );
        }
        if let Some(mapping) = self.stack.as_ref()
            && !vm_range_is_unmapped(mapping)?
        {
            return Err(E::ScopeMismatch);
        }
        record_diagnostic(7, 3);
        if let Some(stack) = self.stack.as_ref() {
            financial_observe(4, stack.address.as_ptr() as usize, stack.bytes, 0, 0);
        }
        self.stack = None;
        if let Some(mapping) = self.alternate.take() {
            let address = mapping.address.as_ptr() as usize;
            let bytes = mapping.bytes;
            if let Err(mapping) = mapping.unmap() {
                self.alternate = Some(mapping);
                return Err(E::ScopeMismatch);
            }
            financial_observe(5, address, bytes, 0, 0);
        }
        record_diagnostic(7, 4);
        record_diagnostic(14, usize::from(failed));
        if failed {
            return Err(E::ScopeMismatch);
        }
        // All true pthread/TLS and packet/VM physical boundaries completed;
        // actual scope Charge remains held until outside helper RETURN below.
        financial_observe(3, 0, 0, 0, 0);
        let fee = unsafe { ManuallyDrop::take(&mut self.payment) };
        self.payment = ManuallyDrop::new(None);
        drop(self);
        Ok((result.ok_or(E::ScopeMismatch)?, fee))
    }
}
impl Drop for ThreadHandle {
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
pub(super) fn financial_worker_regions_unmapped(
    observation: tokio::native_current_funding::NativeBlockingWorkerObservation,
) -> bool {
    let stack = Mapping {
        address: NonNull::new(observation.stack.0 as *mut libc::c_void).unwrap(),
        bytes: observation.stack.1,
    };
    let alternate = Mapping {
        address: NonNull::new(observation.alternate.0 as *mut libc::c_void).unwrap(),
        bytes: observation.alternate.1,
    };
    vm_range_is_unmapped(&stack) == Ok(true) && vm_range_is_unmapped(&alternate) == Ok(true)
}
