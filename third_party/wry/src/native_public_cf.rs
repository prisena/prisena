//! Public metadata copies use the system metadata allocator (ADR-0267). No
//! admission callback can return NULL into Foundation's unchecked copy paths.
//! Only the original byte custodian uses a deallocate-only CF allocator.
use crate::native_response::{
  NativeOwnedResponseBody, NativeResponseError, NativeResponseReservation,
};
use objc2_foundation::{NSData, NSDictionary, NSString, NSURL};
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
type Cf = *const c_void;
#[repr(C)]
struct Context {
  version: isize,
  info: *mut c_void,
  retain: Option<unsafe extern "C" fn(*const c_void) -> *const c_void>,
  release: Option<unsafe extern "C" fn(*const c_void)>,
  description: Option<unsafe extern "C" fn(*const c_void) -> Cf>,
  allocate: Option<unsafe extern "C" fn(isize, usize, *mut c_void) -> *mut c_void>,
  reallocate: Option<unsafe extern "C" fn(*mut c_void, isize, usize, *mut c_void) -> *mut c_void>,
  deallocate: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
  preferred: Option<unsafe extern "C" fn(isize, usize, *mut c_void) -> isize>,
}
#[repr(C)]
struct KeyCallbacks {
  version: isize,
  retain: Option<unsafe extern "C" fn(Cf, Cf) -> Cf>,
  release: Option<unsafe extern "C" fn(Cf, Cf)>,
  description: Option<unsafe extern "C" fn(Cf) -> Cf>,
  equal: Option<unsafe extern "C" fn(Cf, Cf) -> u8>,
  hash: Option<unsafe extern "C" fn(Cf) -> usize>,
}
#[repr(C)]
struct ValueCallbacks {
  version: isize,
  retain: Option<unsafe extern "C" fn(Cf, Cf) -> Cf>,
  release: Option<unsafe extern "C" fn(Cf, Cf)>,
  description: Option<unsafe extern "C" fn(Cf) -> Cf>,
  equal: Option<unsafe extern "C" fn(Cf, Cf) -> u8>,
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C-unwind" {
  static kCFAllocatorSystemDefault: Cf;
  static kCFTypeDictionaryKeyCallBacks: KeyCallbacks;
  static kCFTypeDictionaryValueCallBacks: ValueCallbacks;
  fn CFAllocatorCreate(allocator: Cf, context: *mut Context) -> Cf;
  fn CFGetAllocator(value: Cf) -> Cf;
  fn CFRetain(value: Cf) -> Cf;
  fn CFRelease(value: Cf);
  fn CFStringCreateWithCharacters(allocator: Cf, chars: *const u16, count: isize) -> Cf;
  fn CFURLCreateWithString(allocator: Cf, string: Cf, base: Cf) -> Cf;
  fn CFDictionaryCreate(
    allocator: Cf,
    keys: *const Cf,
    values: *const Cf,
    count: isize,
    key_callbacks: *const KeyCallbacks,
    value_callbacks: *const ValueCallbacks,
  ) -> Cf;
  fn CFDataCreateWithBytesNoCopy(
    allocator: Cf,
    bytes: *const u8,
    count: isize,
    deallocator: Cf,
  ) -> Cf;
  fn CFDataGetBytePtr(value: Cf) -> *const u8;
  fn CFDataGetLength(value: Cf) -> isize;
}
/// Opaque public-framework metadata only. Basic CFString creation COPIES its
/// bounded input; no native metadata alias borrows the controlled InputBox.
pub(crate) struct Metadata {
  raw: Cf,
  _thread: PhantomData<Rc<()>>,
}
impl Metadata {
  pub(crate) fn string(chars: &[u16]) -> Result<Self, NativeResponseError> {
    if chars.is_empty() || chars.len() > isize::MAX as usize {
      return Err(NativeResponseError::Capacity);
    }
    let raw = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
      CFStringCreateWithCharacters(
        kCFAllocatorSystemDefault,
        chars.as_ptr(),
        chars.len() as isize,
      )
    }))
    .map_err(|_| NativeResponseError::Invariant)?;
    Self::owned(raw)
  }
  pub(crate) fn url(string: &Self) -> Result<Self, NativeResponseError> {
    let raw = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
      CFURLCreateWithString(kCFAllocatorSystemDefault, string.raw, ptr::null())
    }))
    .map_err(|_| NativeResponseError::Invariant)?;
    Self::owned(raw)
  }
  pub(crate) fn dictionary(entries: &[(&Self, &Self)]) -> Result<Self, NativeResponseError> {
    if entries.is_empty() || entries.len() > 16 {
      return Err(NativeResponseError::Capacity);
    }
    let mut keys = [ptr::null(); 16];
    let mut values = [ptr::null(); 16];
    for (at, (k, v)) in entries.iter().enumerate() {
      keys[at] = k.raw;
      values[at] = v.raw;
    }
    let raw = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
      CFDictionaryCreate(
        kCFAllocatorSystemDefault,
        keys.as_ptr(),
        values.as_ptr(),
        entries.len() as isize,
        &raw const kCFTypeDictionaryKeyCallBacks,
        &raw const kCFTypeDictionaryValueCallBacks,
      )
    }))
    .map_err(|_| NativeResponseError::Invariant)?;
    Self::owned(raw)
  }
  fn owned(raw: Cf) -> Result<Self, NativeResponseError> {
    if raw.is_null() {
      Err(NativeResponseError::Invariant)
    } else {
      Ok(Self {
        raw,
        _thread: PhantomData,
      })
    }
  }
  pub(crate) unsafe fn string_ref(&self) -> &NSString {
    unsafe { &*self.raw.cast::<NSString>() }
  }
  pub(crate) unsafe fn url_ref(&self) -> &NSURL {
    unsafe { &*self.raw.cast::<NSURL>() }
  }
  pub(crate) unsafe fn dictionary_ref(&self) -> &NSDictionary<NSString, NSString> {
    unsafe { &*self.raw.cast::<NSDictionary<NSString, NSString>>() }
  }
}
impl Drop for Metadata {
  fn drop(&mut self) {
    let _ = objc2::exception::catch(AssertUnwindSafe(|| unsafe { CFRelease(self.raw) }));
  }
}
struct ByteInfo {
  refs: AtomicUsize,
  released: AtomicBool,
  fault: AtomicBool,
  pointer: usize,
  length: usize,
  body: ManuallyDrop<NativeOwnedResponseBody>,
  fee: ManuallyDrop<NativeResponseReservation>,
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
  *value
}
unsafe fn info<'a>(p: NonNull<ByteInfo>) -> &'a ByteInfo {
  unsafe { p.as_ref() }
}
fn poison(p: NonNull<ByteInfo>) {
  let v = unsafe { info(p) };
  v.fault.store(true, Ordering::Release);
  let _ = std::panic::catch_unwind(AssertUnwindSafe(|| v.body.poison_original()));
}
fn retain_info(p: NonNull<ByteInfo>) -> bool {
  let v = unsafe { info(p) };
  !v.fault.load(Ordering::Acquire)
    && v
      .refs
      .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
      .is_ok()
}
fn release_info(p: NonNull<ByteInfo>) {
  let v = unsafe { info(p) };
  if v.fault.load(Ordering::Acquire) {
    return;
  }
  let Ok(before) = v
    .refs
    .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
  else {
    poison(p);
    return;
  };
  if before != 1 {
    return;
  }
  if !v.released.load(Ordering::Acquire) {
    poison(p);
    return;
  }
  let mut v = unbox(unsafe { Box::from_raw(p.as_ptr()) }); // actual paid InfoBox first
  let body = unsafe { ManuallyDrop::take(&mut v.body) };
  let fee = ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut v.fee) });
  drop(v);
  if let Err(panic) = std::panic::catch_unwind(AssertUnwindSafe(|| drop(body))) {
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| fee.poison_original()));
    std::panic::resume_unwind(panic);
  }
  drop(ManuallyDrop::into_inner(fee));
}
#[cfg(test)]
unsafe extern "C" {
  fn r264_cf_callback_enter();
  fn r264_cf_callback_leave();
}
struct Callback;
impl Callback {
  fn enter() -> Self {
    #[cfg(test)]
    unsafe {
      r264_cf_callback_enter();
    }
    Self
  }
}
impl Drop for Callback {
  fn drop(&mut self) {
    #[cfg(test)]
    unsafe {
      r264_cf_callback_leave();
    }
  }
}
unsafe extern "C" fn retain(raw: *const c_void) -> *const c_void {
  let _guard = Callback::enter();
  let Some(p) = NonNull::new(raw.cast_mut().cast::<ByteInfo>()) else {
    return ptr::null();
  };
  if retain_info(p) {
    raw
  } else {
    poison(p);
    raw
  }
}
unsafe extern "C" fn release(raw: *const c_void) {
  let _guard = Callback::enter();
  let Some(p) = NonNull::new(raw.cast_mut().cast::<ByteInfo>()) else {
    return;
  };
  let _ = std::panic::catch_unwind(AssertUnwindSafe(|| release_info(p)));
}
unsafe extern "C" fn release_bytes(bytes: *mut c_void, raw: *mut c_void) {
  let _guard = Callback::enter();
  let Some(p) = NonNull::new(raw.cast::<ByteInfo>()) else {
    return;
  };
  let v = unsafe { info(p) };
  if v.length == 0 || bytes as usize != v.pointer || v.released.swap(true, Ordering::AcqRel) {
    poison(p);
  }
  // The original owns this byte allocation. Do NOT free an interior/source
  // pointer here. Context lifetime keeps it until the paid InfoBox physically
  // unboxes, then NativeResponseOwner frees real backing before its real loan.
}
/// A real public immutable CFData. Framework object/allocator metadata are
/// external ADR-0267 residual; the exact original bytes and source InfoBox are
/// controlled. No allocation/reallocation callback is installed in the native
/// allocator, so finite-budget refusal cannot feed NULL into Foundation.
pub(crate) struct NativeData {
  raw: Cf,
  deallocator: Cf,
  info: NonNull<ByteInfo>,
  _thread: PhantomData<Rc<()>>,
}
impl NativeData {
  pub(crate) fn new(
    body: NativeOwnedResponseBody,
  ) -> Result<Self, (NativeResponseError, NativeOwnedResponseBody)> {
    let pointer = body.borrow_bytes().as_ptr() as usize;
    let length = body.borrow_bytes().len();
    if length == 0 || length > isize::MAX as usize {
      return Err((NativeResponseError::Capacity, body));
    }
    // Every controllable admission happens BEFORE entering a public native
    // constructor; native metadata is never used as a backpressure allocator.
    let fee = match body.reserve_future(Layout::new::<ByteInfo>(), 0) {
      Ok(v) => v,
      Err(e) => return Err((e, body)),
    };
    let value = Box::new(ByteInfo {
      refs: AtomicUsize::new(1),
      released: AtomicBool::new(false),
      fault: AtomicBool::new(false),
      pointer,
      length,
      body: ManuallyDrop::new(body),
      fee: ManuallyDrop::new(fee),
    });
    let p = unsafe { NonNull::new_unchecked(Box::into_raw(value)) };
    let mut context = Context {
      version: 0,
      info: p.as_ptr().cast(),
      retain: Some(retain),
      release: Some(release),
      description: None,
      allocate: None,
      reallocate: None,
      deallocate: Some(release_bytes),
      preferred: None,
    };
    let made = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
      let deallocator = CFAllocatorCreate(kCFAllocatorSystemDefault, &mut context);
      if deallocator.is_null() {
        return (ptr::null(), ptr::null());
      }
      let raw = CFDataCreateWithBytesNoCopy(
        kCFAllocatorSystemDefault,
        pointer as *const u8,
        length as isize,
        deallocator,
      );
      (raw, deallocator)
    }));
    match made {
      Ok((raw, deallocator)) if !raw.is_null() && !deallocator.is_null() => {
        let valid = unsafe {
          CFGetAllocator(raw) == kCFAllocatorSystemDefault
            && CFDataGetBytePtr(raw) as usize == pointer
            && CFDataGetLength(raw) == length as isize
        };
        if valid {
          Ok(Self {
            raw,
            deallocator,
            info: p,
            _thread: PhantomData,
          })
        } else {
          poison(p);
          Err((
            NativeResponseError::Invariant,
            NativeOwnedResponseBody::clone(&unsafe { info(p) }.body),
          ))
        }
      }
      _ => {
        poison(p);
        Err((
          NativeResponseError::Invariant,
          NativeOwnedResponseBody::clone(&unsafe { info(p) }.body),
        ))
      }
    }
  }
  pub(crate) fn try_clone(&self) -> Result<Self, NativeResponseError> {
    if !retain_info(self.info) {
      return Err(NativeResponseError::Invariant);
    }
    match objc2::exception::catch(AssertUnwindSafe(|| unsafe {
      (CFRetain(self.raw), CFRetain(self.deallocator))
    })) {
      Ok((raw, deallocator)) if raw == self.raw && deallocator == self.deallocator => Ok(Self {
        raw,
        deallocator,
        info: self.info,
        _thread: PhantomData,
      }),
      _ => {
        poison(self.info);
        Err(NativeResponseError::Invariant)
      }
    }
  }
  /// Test-only injected callback argument, never an observed native failure.
  /// Borrowing this genuine owner keeps its actual ByteInfo/context alive.
  #[cfg(feature = "native-reader-test-oracle")]
  pub(crate) fn inject_mismatched_deallocator_for_test(&self) -> Result<(), NativeResponseError> {
    let value = unsafe { info(self.info) };
    if self.raw.is_null()
      || self.deallocator.is_null()
      || value.pointer == 0
      || value.length == 0
      || value.refs.load(Ordering::Acquire) == 0
      || value.released.load(Ordering::Acquire)
      || value.fault.load(Ordering::Acquire)
    {
      return Err(NativeResponseError::Invariant);
    }
    // SAFETY: self is a still-live actual NativeData owner of this exact info.
    // The nonempty source pointer cannot be NULL. The existing release_bytes
    // callback compares bytes before released.swap and never dereferences/frees
    // its mismatched byte argument. It poisons, but cannot destroy this Info.
    unsafe { release_bytes(ptr::null_mut(), self.info.as_ptr().cast()) };
    if value.fault.load(Ordering::Acquire) {
      Ok(())
    } else {
      Err(NativeResponseError::Invariant)
    }
  }
  pub(crate) fn data(&self) -> &NSData {
    unsafe { &*self.raw.cast::<NSData>() }
  }
  #[cfg(any(test, feature = "native-reader-test-oracle"))]
  pub(crate) fn controlled_identity(&self) -> (usize, Layout) {
    (self.info.as_ptr() as usize, Layout::new::<ByteInfo>())
  }
}
impl Drop for NativeData {
  fn drop(&mut self) {
    if std::thread::panicking() {
      poison(self.info);
      return;
    }
    match objc2::exception::catch(AssertUnwindSafe(|| unsafe {
      CFRelease(self.raw);
      CFRelease(self.deallocator);
    })) {
      Ok(()) => release_info(self.info),
      Err(_) => poison(self.info),
    }
  }
}

/// Exact source-owned NoCopy custodian Box; CF object metadata is separate.
pub(crate) fn byte_info_source_layout() -> Layout {
  Layout::new::<ByteInfo>()
}
