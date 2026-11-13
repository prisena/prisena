//! Test-only System oracle for the exact paid Host ingress Box. Never product
//! accounting, an allocator/RSS bound, or a substitute for a native free proof.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
struct ObservedSystem;
#[global_allocator]
static ALLOCATOR: ObservedSystem = ObservedSystem;
std::thread_local! {
    // Const, non-dropping TLS prevents allocations and cross-test noise.
    static ALLOCATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
pub(crate) fn allocations() -> usize {
    ALLOCATIONS.with(std::cell::Cell::get)
}
fn observe_allocation() {
    let _ = ALLOCATIONS.try_with(|counter| counter.set(counter.get().saturating_add(1)));
}
const WATCHES: usize = 4;
static POINTER: [AtomicUsize; WATCHES] = [const { AtomicUsize::new(0) }; WATCHES];
static SIZE: [AtomicUsize; WATCHES] = [const { AtomicUsize::new(0) }; WATCHES];
static ALIGN: [AtomicUsize; WATCHES] = [const { AtomicUsize::new(0) }; WATCHES];
static FREED: [AtomicBool; WATCHES] = [const { AtomicBool::new(false) }; WATCHES];
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
pub(crate) fn watch(pointer: usize, layout: Layout) {
    watch_all(&[(pointer, layout)]);
}
pub(crate) fn watch_all(actual: &[(usize, Layout)]) {
    assert!(!actual.is_empty() && actual.len() <= WATCHES);
    assert_eq!(ACTIVE.load(Ordering::SeqCst), 0);
    for (index, (pointer, layout)) in actual.iter().copied().enumerate() {
        assert_ne!(pointer, 0);
        assert_eq!(POINTER[index].load(Ordering::SeqCst), 0);
        FREED[index].store(false, Ordering::SeqCst);
        SIZE[index].store(layout.size(), Ordering::SeqCst);
        ALIGN[index].store(layout.align(), Ordering::SeqCst);
        POINTER[index].store(pointer, Ordering::SeqCst);
    }
    ACTIVE.store(actual.len(), Ordering::SeqCst);
}
pub(crate) fn watch_is_active() -> bool {
    ACTIVE.load(Ordering::SeqCst) != 0
}
/// A live exact allocation, not a different or already-freed watch target.
pub(crate) fn watching_exact_live(pointer: usize, layout: Layout) -> bool {
    let count = ACTIVE.load(Ordering::SeqCst);
    (0..count).any(|index| {
        POINTER[index].load(Ordering::SeqCst) == pointer
            && SIZE[index].load(Ordering::SeqCst) == layout.size()
            && ALIGN[index].load(Ordering::SeqCst) == layout.align()
            && !FREED[index].load(Ordering::SeqCst)
    })
}
pub(crate) fn watched_allocation_freed() -> bool {
    let count = ACTIVE.load(Ordering::SeqCst);
    count > 0
        && FREED[..count]
            .iter()
            .all(|freed| freed.load(Ordering::SeqCst))
}
pub(crate) fn clear() {
    let count = ACTIVE.swap(0, Ordering::SeqCst);
    assert!(count > 0);
    for index in 0..count {
        assert_eq!(POINTER[index].load(Ordering::SeqCst), 0);
        assert!(FREED[index].swap(false, Ordering::SeqCst));
    }
}
// SAFETY: every operation forwards the exact pointer/layout to System. This
// observer uses only nonallocating atomics/const TLS and never unwinds in allocator code.
unsafe impl GlobalAlloc for ObservedSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        observe_allocation();
        let pointer = unsafe { System.alloc(layout) };
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        minimum_backend::allocation(pointer, layout);
        pointer
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        observe_allocation();
        let pointer = unsafe { System.alloc_zeroed(layout) };
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        minimum_backend::allocation(pointer, layout);
        pointer
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        observe_allocation();
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        minimum_backend::reallocation_seen();
        unsafe { System.realloc(pointer, layout, size) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        // Capture and consume the exact allocation identity BEFORE free. A
        // concurrent allocation can immediately reuse pointer after System
        // returns; it cannot claim this already consumed watch afterward.
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        let minimum = minimum_backend::before_free(pointer, layout);
        let count = ACTIVE.load(Ordering::SeqCst);
        let captured: [bool; WATCHES] = std::array::from_fn(|index| {
            index < count
                && layout.size() == SIZE[index].load(Ordering::SeqCst)
                && layout.align() == ALIGN[index].load(Ordering::SeqCst)
                && POINTER[index]
                    .compare_exchange(pointer as usize, 0, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
        });
        unsafe {
            System.dealloc(pointer, layout);
        }
        #[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
        minimum_backend::after_free(minimum);
        for (index, captured) in captured.into_iter().enumerate() {
            if captured {
                FREED[index].store(true, Ordering::SeqCst);
            }
        }
    }
}

// Feature-only real Ready constructor observation shares this actual System
// allocator, never a copied allocator/model or equal-size/FIFO guess. The test
// owns one scoped generation and observes the exact four source constructors.
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
mod ready {
    use super::*;
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    static GENERATION: AtomicUsize = AtomicUsize::new(0);
    static CHECKED: AtomicUsize = AtomicUsize::new(0);
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    static POINTERS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    static BYTES: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    static ALIGNS: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    pub(crate) fn begin() -> usize {
        assert_eq!(GENERATION.load(Ordering::SeqCst), 0);
        assert_eq!(ACTIVE.load(Ordering::SeqCst), 0);
        let generation = NEXT
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |value| {
                value.checked_add(1)
            })
            .expect("test generation never wraps");
        assert_ne!(generation, 0);
        COUNT.store(0, Ordering::SeqCst);
        CHECKED.store(0, Ordering::SeqCst);
        for index in 0..4 {
            POINTERS[index].store(0, Ordering::SeqCst);
            BYTES[index].store(0, Ordering::SeqCst);
            ALIGNS[index].store(0, Ordering::SeqCst);
        }
        GENERATION.store(generation, Ordering::SeqCst);
        // SAFETY: one serialized fixture owns the complete actual constructor
        // span and its real loan Drop. Callback records constants/atomics only;
        // it never dereferences the pointer, reenters source or allocates.
        unsafe {
            prisena_format_plugin_host::set_native_ready_allocation_observer(Some(observe));
        }
        generation
    }
    fn observe(value: prisena_format_plugin_host::NativeReadyAllocation) {
        assert_ne!(GENERATION.load(Ordering::SeqCst), 0);
        let index = value.kind as usize;
        assert!(index < 4);
        assert_eq!(
            COUNT.fetch_add(1, Ordering::SeqCst),
            index,
            "same generation has exactly ordered real constructors"
        );
        assert_ne!(value.pointer as usize, 0);
        assert!(value.layout.size() > 0);
        assert_eq!(
            POINTERS[index].swap(value.pointer as usize, Ordering::SeqCst),
            0
        );
        BYTES[index].store(value.layout.size(), Ordering::SeqCst);
        ALIGNS[index].store(value.layout.align(), Ordering::SeqCst);
        if index == 3 {
            let actual = std::array::from_fn::<_, 4, _>(|index| {
                (
                    POINTERS[index].load(Ordering::SeqCst),
                    Layout::from_size_align(
                        BYTES[index].load(Ordering::SeqCst),
                        ALIGNS[index].load(Ordering::SeqCst),
                    )
                    .unwrap(),
                )
            });
            watch_all(&actual);
        }
    }
    pub(crate) fn generation() -> usize {
        GENERATION.load(Ordering::SeqCst)
    }
    pub(crate) fn before_loan_return(generation: usize) {
        if generation == 0 {
            return;
        }
        assert_eq!(
            GENERATION.load(Ordering::SeqCst),
            generation,
            "same original source constructor generation"
        );
        assert_eq!(COUNT.load(Ordering::SeqCst), 4);
        assert!(
            watched_allocation_freed(),
            "REAL ReadyCell Box and all three exact String allocations must be System-freed before original loan return"
        );
        clear();
        assert_eq!(CHECKED.swap(generation, Ordering::SeqCst), 0);
    }
    pub(crate) fn end(generation: usize, constructors: usize) {
        assert_eq!(GENERATION.load(Ordering::SeqCst), generation);
        assert_eq!(COUNT.load(Ordering::SeqCst), constructors);
        if constructors == 0 {
            assert_eq!(CHECKED.load(Ordering::SeqCst), 0);
            assert_eq!(ACTIVE.load(Ordering::SeqCst), 0);
        } else {
            assert_eq!(constructors, 4);
            assert_eq!(CHECKED.load(Ordering::SeqCst), generation);
            assert_eq!(ACTIVE.load(Ordering::SeqCst), 0);
        }
        // SAFETY: all real source work returned and the affine actual loan has
        // observed each exact deallocation; the callback scope is now closed.
        unsafe {
            prisena_format_plugin_host::set_native_ready_allocation_observer(None);
        }
        GENERATION.store(0, Ordering::SeqCst);
    }
}
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
pub(crate) use ready::{
    before_loan_return as ready_before_loan_return, begin as begin_ready_constructor_watch,
    end as end_ready_constructor_watch, generation as ready_constructor_generation,
};

/// Exact actual System allocations during the two named minimum-controller
/// constructor/first-lock spans. No size/FIFO association, process RSS or
/// guessed pthread metadata claim. All captured heaps must be freed BEFORE its
/// original controller Permit returns; an inline backend records zero heaps.
#[cfg(all(feature = "hdfs-reader-test-barriers", target_os = "macos"))]
pub(crate) mod minimum_backend {
    use super::*;
    std::thread_local! {static CAPTURE:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
    static NEXT: AtomicUsize = AtomicUsize::new(1);
    static GEN: AtomicUsize = AtomicUsize::new(0);
    static DONE: AtomicUsize = AtomicUsize::new(0);
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    static INVALID: AtomicBool = AtomicBool::new(false);
    static PTR: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    static BYTES: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    static ALIGN: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    static RETIRED: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
    pub(crate) fn begin() -> usize {
        assert_eq!(GEN.load(Ordering::SeqCst), 0);
        let epoch = NEXT
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_add(1))
            .unwrap();
        assert_ne!(epoch, 0);
        for index in 0..4 {
            PTR[index].store(0, Ordering::SeqCst);
            BYTES[index].store(0, Ordering::SeqCst);
            ALIGN[index].store(0, Ordering::SeqCst);
            RETIRED[index].store(0, Ordering::SeqCst);
        }
        COUNT.store(0, Ordering::SeqCst);
        INVALID.store(false, Ordering::SeqCst);
        DONE.store(0, Ordering::SeqCst);
        GEN.store(epoch, Ordering::SeqCst);
        epoch
    }
    pub(crate) fn generation() -> usize {
        GEN.load(Ordering::SeqCst)
    }
    pub(crate) struct CaptureSpan {
        _same_thread: std::marker::PhantomData<std::rc::Rc<()>>,
    }
    impl Drop for CaptureSpan {
        fn drop(&mut self) {
            CAPTURE.with(|flag| flag.set(false));
        }
    }
    pub(crate) fn begin_capture_span() -> CaptureSpan {
        assert_ne!(generation(), 0);
        CAPTURE.with(|flag| assert!(!flag.replace(true)));
        CaptureSpan {
            _same_thread: std::marker::PhantomData,
        }
    }
    pub(crate) fn capture<T>(make: impl FnOnce() -> T) -> T {
        let guard = begin_capture_span();
        let result = make();
        drop(guard);
        result
    }
    pub(super) fn allocation(pointer: *mut u8, layout: Layout) {
        if !CAPTURE.try_with(std::cell::Cell::get).unwrap_or(false) || pointer.is_null() {
            return;
        }
        let index = COUNT.fetch_add(1, Ordering::SeqCst);
        if index >= 4 {
            INVALID.store(true, Ordering::SeqCst);
            return;
        }
        BYTES[index].store(layout.size(), Ordering::SeqCst);
        ALIGN[index].store(layout.align(), Ordering::SeqCst);
        PTR[index].store(pointer as usize, Ordering::SeqCst);
    }
    pub(super) fn reallocation_seen() {
        if CAPTURE.try_with(std::cell::Cell::get).unwrap_or(false) {
            INVALID.store(true, Ordering::SeqCst);
        }
    }
    pub(super) fn before_free(pointer: *mut u8, layout: Layout) -> [usize; 4] {
        let epoch = generation();
        std::array::from_fn(|index| {
            if epoch != 0
                && layout.size() == BYTES[index].load(Ordering::SeqCst)
                && layout.align() == ALIGN[index].load(Ordering::SeqCst)
                && PTR[index]
                    .compare_exchange(pointer as usize, 0, Ordering::SeqCst, Ordering::SeqCst)
                    .is_ok()
            {
                epoch
            } else {
                0
            }
        })
    }
    pub(super) fn after_free(captured: [usize; 4]) {
        for (index, epoch) in captured.into_iter().enumerate() {
            if epoch != 0 {
                RETIRED[index].store(epoch, Ordering::SeqCst);
            }
        }
    }
    pub(crate) fn before_controller_return(epoch: usize) {
        if epoch == 0 {
            return;
        }
        assert_eq!(generation(), epoch);
        assert!(
            !INVALID.load(Ordering::SeqCst),
            "constructor trace overflow/reallocation is not physical-free proof"
        );
        let count = COUNT.load(Ordering::SeqCst);
        assert!(count <= 4);
        for index in 0..count {
            assert_eq!(PTR[index].load(Ordering::SeqCst), 0);
            assert_eq!(
                RETIRED[index].load(Ordering::SeqCst),
                epoch,
                "same actual backend heap must finish System::dealloc BEFORE controller loan return"
            );
        }
        assert_eq!(DONE.swap(epoch, Ordering::SeqCst), 0);
    }
    pub(crate) fn end(epoch: usize) -> (usize, usize) {
        assert_eq!(generation(), epoch);
        assert_eq!(DONE.load(Ordering::SeqCst), epoch);
        assert!(!INVALID.load(Ordering::SeqCst));
        let count = COUNT.load(Ordering::SeqCst);
        let mut bytes = 0;
        for index in 0..count {
            assert_eq!(RETIRED[index].load(Ordering::SeqCst), epoch);
            bytes += BYTES[index].load(Ordering::SeqCst);
        }
        GEN.store(0, Ordering::SeqCst);
        (count, bytes)
    }
}

// Component-only oracle at the REAL CurrentNativeLoan credit edge. It holds a
// readonly original identity, never a payer/grant or an equal-amount receipt.
std::thread_local! {
    static CURRENT_CREDIT_ACTIVE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CURRENT_LOAN_ORIGINAL: std::cell::RefCell<Option<crate::hdfs_account::OperationAccount>> = const { std::cell::RefCell::new(None) };
    static CURRENT_LOAN_CREDITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
pub(crate) fn watch_current_loan_credit(original: &crate::hdfs_account::OperationAccount) {
    CURRENT_LOAN_ORIGINAL.with(|slot| {
        assert!(slot.borrow().is_none());
        *slot.borrow_mut() = Some(original.clone());
    });
    CURRENT_LOAN_CREDITS.with(|count| count.set(0));
    CURRENT_CREDIT_ACTIVE.with(|active| assert!(!active.replace(true)));
}
pub(crate) fn before_current_loan_credit(loan: &crate::hdfs_account::CurrentNativeLoan) {
    // Constant non-dropping TLS keeps every unrelated test's path allocation-free.
    if !CURRENT_CREDIT_ACTIVE.with(std::cell::Cell::get) {
        return;
    }
    CURRENT_LOAN_ORIGINAL.with(|slot| {
        let original = slot.borrow();
        if original.as_ref().is_some_and(|original| loan.belongs_to(original)) {
            assert!(watched_allocation_freed(), "all exact returned DTO String backings must be System-freed BEFORE the actual original CurrentNativeLoan credit edge");
            CURRENT_LOAN_CREDITS.with(|count| { assert_eq!(count.get(), 0); count.set(1); });
        }
    });
}
pub(crate) fn finish_current_loan_credit_watch() {
    CURRENT_CREDIT_ACTIVE.with(|active| assert!(active.replace(false)));
    CURRENT_LOAN_CREDITS.with(|count| assert_eq!(count.replace(0), 1));
    CURRENT_LOAN_ORIGINAL.with(|slot| assert!(slot.borrow_mut().take().is_some()));
    clear();
}
