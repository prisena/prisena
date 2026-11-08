//! Named HD16 metadata only. CFString object/allocator metadata use the system
//! allocator (ADR-0267); only the original UTF16 borrow has a deallocate callback.
//! No allocator admission callback can return NULL during a later public copy.
use crate::native_response::{
    NativeOwnedResponseBody, NativeResponseError, NativeResponseReservation,
};
use std::{
    alloc::Layout,
    ffi::c_void,
    marker::PhantomData,
    mem::ManuallyDrop,
    panic::AssertUnwindSafe,
    ptr::{self, NonNull},
    rc::Rc,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

pub(crate) type Cf = *const c_void;
#[repr(C)]
struct AllocatorContext {
    version: isize,
    info: *mut c_void,
    retain: Option<unsafe extern "C" fn(*const c_void) -> *const c_void>,
    release: Option<unsafe extern "C" fn(*const c_void)>,
    copy_description: Option<unsafe extern "C" fn(*const c_void) -> Cf>,
    allocate: Option<unsafe extern "C" fn(isize, usize, *mut c_void) -> *mut c_void>,
    reallocate: Option<unsafe extern "C" fn(*mut c_void, isize, usize, *mut c_void) -> *mut c_void>,
    deallocate: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
    preferred_size: Option<unsafe extern "C" fn(isize, usize, *mut c_void) -> isize>,
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C-unwind" {
    static kCFAllocatorSystemDefault: Cf;
    fn CFAllocatorCreate(allocator: Cf, context: *mut AllocatorContext) -> Cf;
    fn CFGetAllocator(value: Cf) -> Cf;
    fn CFRelease(value: Cf);
    fn CFStringCreateWithCharactersNoCopy(
        allocator: Cf,
        characters: *const u16,
        count: isize,
        deallocator: Cf,
    ) -> Cf;
    fn CFStringGetCharactersPtr(value: Cf) -> *const u16;
}

struct Info {
    refs: AtomicUsize,
    issued: AtomicBool,
    released: AtomicBool,
    fault: AtomicBool,
    pointer: usize,
    length: usize,
    body: ManuallyDrop<NativeOwnedResponseBody>,
    fee: ManuallyDrop<NativeResponseReservation>,
}
// No CF handle occurs in Info, its body or the callback context. The outside
// Rust owners and the real CF allocator context contribute independent refs.
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
unsafe fn info<'a>(pointer: NonNull<Info>) -> &'a Info {
    unsafe { pointer.as_ref() }
}
fn poison(pointer: NonNull<Info>) {
    let value = unsafe { info(pointer) };
    value.fault.store(true, Ordering::Release);
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| value.body.poison_original()));
}
fn retain_info(pointer: NonNull<Info>) -> bool {
    let value = unsafe { info(pointer) };
    !value.fault.load(Ordering::Acquire)
        && value
            .refs
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
            .is_ok()
}
fn release_info(pointer: NonNull<Info>) {
    let value = unsafe { info(pointer) };
    if value.fault.load(Ordering::Acquire) {
        return;
    }
    let Ok(before) = value
        .refs
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
    else {
        poison(pointer);
        return;
    };
    if before != 1 {
        return;
    }
    if value.issued.load(Ordering::Acquire) && !value.released.load(Ordering::Acquire) {
        poison(pointer);
        return;
    }
    // A borrowed-character callback is not a physical outer-wrapper receipt.
    // Only the last actual context/Rust ref reaches this InfoBox unbox boundary.
    let mut value = unbox(unsafe { Box::from_raw(pointer.as_ptr()) });
    let body = unsafe { ManuallyDrop::take(&mut value.body) };
    let fee = ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut value.fee) });
    drop(value);
    if let Err(panic) = std::panic::catch_unwind(AssertUnwindSafe(|| drop(body))) {
        let _ = std::panic::catch_unwind(AssertUnwindSafe(|| fee.poison_original()));
        std::panic::resume_unwind(panic);
    }
    drop(ManuallyDrop::into_inner(fee));
}
unsafe extern "C" fn retain_context(raw: *const c_void) -> *const c_void {
    let Some(pointer) = NonNull::new(raw.cast_mut().cast::<Info>()) else {
        return ptr::null();
    };
    if !retain_info(pointer) {
        poison(pointer);
    }
    raw
}
unsafe extern "C" fn release_context(raw: *const c_void) {
    let Some(pointer) = NonNull::new(raw.cast_mut().cast::<Info>()) else {
        return;
    };
    // Retain a real guard across the context-ref drop. A failing destructor
    // keeps complete custody rather than reusing a possibly freed Info pointer.
    if !retain_info(pointer) {
        return;
    }
    if std::panic::catch_unwind(AssertUnwindSafe(|| release_info(pointer))).is_err() {
        poison(pointer);
        return;
    }
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| release_info(pointer)));
}
unsafe extern "C" fn release_characters(characters: *mut c_void, raw: *mut c_void) {
    let Some(pointer) = NonNull::new(raw.cast::<Info>()) else {
        return;
    };
    let value = unsafe { info(pointer) };
    if !value.issued.load(Ordering::Acquire)
        || value.length == 0
        || characters as usize != value.pointer
        || value.released.swap(true, Ordering::AcqRel)
    {
        poison(pointer);
    }
    // Do not free this interior pointer or refund anything here. The original
    // ScriptOwner owns the full ScriptBox; native context and outside refs keep
    // that owner until InfoBox is actually free, then ScriptBox before its loan.
}

/// Outside custody for one named HD16 UTF16 factory. This is not an allocation
/// policy for CF objects and cannot accept arbitrary script/source/body inputs.
pub(crate) struct Allocator {
    raw: Cf,
    info: NonNull<Info>,
    _thread: PhantomData<Rc<()>>,
}
impl Allocator {
    pub(crate) fn requested_info_layout()->Layout{Layout::new::<Info>()}

    pub(crate) fn new(
        body: NativeOwnedResponseBody,
    ) -> Result<Self, (NativeResponseError, NativeOwnedResponseBody)> {
        Self::new_inner(body, false)
    }
    /// The named deferred End path prepays its actual Info and erasure shell
    /// while live, then removes the unique body's payer before native sharing.
    /// No controlled allocation or future admission is needed at later use.
    pub(crate) fn new_sealed(
        body: NativeOwnedResponseBody,
    ) -> Result<Self, (NativeResponseError, NativeOwnedResponseBody)> {
        Self::new_inner(body, true)
    }
    fn new_inner(
        mut body: NativeOwnedResponseBody,
        seal: bool,
    ) -> Result<Self, (NativeResponseError, NativeOwnedResponseBody)> {
        let bytes = body.borrow_bytes();
        let pointer = bytes.as_ptr() as usize;
        let length = bytes.len();
        if length == 0 || length % 2 != 0 || pointer % std::mem::align_of::<u16>() != 0 {
            return Err((NativeResponseError::Invariant, body));
        }
        // All controllable backing is admitted before its real constructor.
        // The CF allocator object/context metadata itself is ADR-0267 residual.
        let fee = match body.reserve_future(Layout::new::<Info>(), 0) {
            Ok(value) => value,
            Err(error) => return Err((error, body)),
        };
        if seal {
            if let Err(error) = body.seal_future_admission() {
                // No Info or native object has been constructed. The actual
                // reservation shell is destroyed before its unused loan.
                drop(fee);
                return Err((error, body));
            }
        }
        #[cfg(feature="native-reader-test-oracle")]
        fee.observe_constructor(crate::native_response::NativeConstructorObservation::Begin{layout:Layout::new::<Info>()});
        let value = Box::new(Info {
            refs: AtomicUsize::new(1),
            issued: AtomicBool::new(false),
            released: AtomicBool::new(false),
            fault: AtomicBool::new(false),
            pointer,
            length,
            body: ManuallyDrop::new(body),
            fee: ManuallyDrop::new(fee),
        });
        let pointer = unsafe { NonNull::new_unchecked(Box::into_raw(value)) };
        #[cfg(feature="native-reader-test-oracle")]
        unsafe{info(pointer)}.fee.observe_constructor(crate::native_response::NativeConstructorObservation::Bind{pointer:pointer.as_ptr() as usize,layout:Layout::new::<Info>()});

        let mut context = AllocatorContext {
            version: 0,
            info: pointer.as_ptr().cast(),
            retain: Some(retain_context),
            release: Some(release_context),
            copy_description: None,
            allocate: None,
            reallocate: None,
            deallocate: Some(release_characters),
            preferred_size: None,
        };
        let made = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
            CFAllocatorCreate(kCFAllocatorSystemDefault, &mut context)
        }));
        match made {
            Ok(raw) if !raw.is_null() => Ok(Self {
                raw,
                info: pointer,
                _thread: PhantomData,
            }),
            _ => {
                poison(pointer);
                Err((
                    NativeResponseError::Invariant,
                    NativeOwnedResponseBody::clone(&unsafe { info(pointer) }.body),
                ))
            }
        }
    }
    /// The exact pre-paid ScriptBox UTF16 slice is the only permitted input.
    /// Success requires real public NoCopy identity, never a hidden-copy claim.
    pub(crate) unsafe fn string_external_utf16(
        &self,
        chars: &[u16],
    ) -> Result<(OwnedCf, bool), NativeResponseError> {
        self.create_external_utf16(chars, false)
    }
    /// Named End formatter only: the exact prepaid buffer base, with its used
    /// prefix bounded by the original full capacity. No caller bytes/JS enter.
    pub(crate) unsafe fn end_metadata_utf16(
        &self,
        chars: &[u16],
    ) -> Result<(OwnedCf, bool), NativeResponseError> {
        self.create_external_utf16(chars, true)
    }
    fn create_external_utf16(
        &self,
        chars: &[u16],
        prefix: bool,
    ) -> Result<(OwnedCf, bool), NativeResponseError> {
        let value = unsafe { info(self.info) };
        let valid_length = chars.len().checked_mul(2).is_some_and(|length| {
            if prefix {
                length <= value.length
            } else {
                length == value.length
            }
        });
        if chars.is_empty()
            || chars.len() > isize::MAX as usize
            || chars.as_ptr() as usize != value.pointer
            || !valid_length
            || value.fault.load(Ordering::Acquire)
        {
            return Err(NativeResponseError::Invariant);
        }
        if value
            .issued
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
            || !retain_info(self.info)
        {
            poison(self.info);
            return Err(NativeResponseError::Invariant);
        }
        let made = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
            CFStringCreateWithCharactersNoCopy(
                kCFAllocatorSystemDefault,
                chars.as_ptr(),
                chars.len() as isize,
                self.raw,
            )
        }));
        match made {
            Ok(raw)
                if !raw.is_null()
                    && unsafe { CFGetAllocator(raw) } == unsafe { kCFAllocatorSystemDefault }
                    && unsafe { CFStringGetCharactersPtr(raw) } == chars.as_ptr()
                    && !value.released.load(Ordering::Acquire) =>
            {
                Ok((
                    OwnedCf {
                        raw,
                        info: self.info,
                        _thread: PhantomData,
                    },
                    true,
                ))
            }
            _ => {
                // A foreign constructor failure/changed NoCopy contract is not
                // proof of physical cleanup. Preserve whole real paid custody.
                poison(self.info);
                Err(NativeResponseError::Invariant)
            }
        }
    }
}
impl Drop for Allocator {
    fn drop(&mut self) {
        if std::thread::panicking() {
            poison(self.info);
            return;
        }
        match objc2::exception::catch(AssertUnwindSafe(|| unsafe { CFRelease(self.raw) })) {
            Ok(()) => release_info(self.info),
            Err(_) => poison(self.info),
        }
    }
}
pub(crate) struct OwnedCf {
    raw: Cf,
    info: NonNull<Info>,
    _thread: PhantomData<Rc<()>>,
}
impl OwnedCf {
    pub(crate) unsafe fn borrowed_cf(&self) -> Cf {
        self.raw
    }
}
impl Drop for OwnedCf {
    fn drop(&mut self) {
        if std::thread::panicking() {
            poison(self.info);
            return;
        }
        match objc2::exception::catch(AssertUnwindSafe(|| unsafe { CFRelease(self.raw) })) {
            Ok(()) => release_info(self.info),
            Err(_) => poison(self.info),
        }
    }
}
