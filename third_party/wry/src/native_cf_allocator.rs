//! Isolated Wry-owned public CoreFoundation allocator component. No production
//! response, source/profile, NSHTTPURLResponse or native qualification.
use crate::native_response::{
  NativeOwnedResponseBody, NativeResponseError, NativeResponseReservation,
};
use std::{
  alloc::{alloc, dealloc, Layout},
  ffi::c_void,
  marker::PhantomData,
  mem::{self, ManuallyDrop},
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
#[repr(C)]
struct DictionaryKeys {
  version: isize,
  retain: Option<unsafe extern "C" fn(Cf, Cf) -> Cf>,
  release: Option<unsafe extern "C" fn(Cf, Cf)>,
  copy_description: Option<unsafe extern "C" fn(Cf) -> Cf>,
  equal: Option<unsafe extern "C" fn(Cf, Cf) -> u8>,
  hash: Option<unsafe extern "C" fn(Cf) -> usize>,
}
#[repr(C)]
struct DictionaryValues {
  version: isize,
  retain: Option<unsafe extern "C" fn(Cf, Cf) -> Cf>,
  release: Option<unsafe extern "C" fn(Cf, Cf)>,
  copy_description: Option<unsafe extern "C" fn(Cf) -> Cf>,
  equal: Option<unsafe extern "C" fn(Cf, Cf) -> u8>,
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C-unwind" {
  static kCFAllocatorUseContext: Cf;
  static kCFTypeDictionaryKeyCallBacks: DictionaryKeys;
  static kCFTypeDictionaryValueCallBacks: DictionaryValues;
  fn CFAllocatorCreate(allocator: Cf, context: *mut AllocatorContext) -> Cf;
  fn CFGetAllocator(value: Cf) -> Cf;
  #[cfg(test)]
  fn CFRetain(value: Cf) -> Cf;
  fn CFRelease(value: Cf);
  #[cfg(test)]
  fn CFDataCreate(allocator: Cf, bytes: *const u8, count: isize) -> Cf;
  fn CFDataGetLength(value: Cf) -> isize;
  fn CFDataGetBytePtr(value: Cf) -> *const u8;
  #[cfg(test)]
  fn CFStringCreateWithBytes(
    allocator: Cf,
    bytes: *const u8,
    count: isize,
    encoding: u32,
    external: u8,
  ) -> Cf;
  fn CFStringGetLength(value: Cf) -> isize;
  fn CFDictionaryCreate(
    allocator: Cf,
    keys: *const Cf,
    values: *const Cf,
    count: isize,
    key_callbacks: *const DictionaryKeys,
    value_callbacks: *const DictionaryValues,
  ) -> Cf;
  fn CFDictionaryGetCount(value: Cf) -> isize;
  #[cfg(test)]
  fn CFURLCreateWithBytes(
    allocator: Cf,
    bytes: *const u8,
    count: isize,
    encoding: u32,
    base: Cf,
  ) -> Cf;
  fn CFURLGetString(value: Cf) -> Cf;
  static kCFAllocatorNull: Cf;
  fn CFDataCreateWithBytesNoCopy(
    allocator: Cf,
    bytes: *const u8,
    count: isize,
    deallocator: Cf,
  ) -> Cf;
  fn CFStringCreateWithCharactersNoCopy(
    allocator: Cf,
    characters: *const u16,
    count: isize,
    deallocator: Cf,
  ) -> Cf;
  fn CFStringGetCharactersPtr(value: Cf) -> *const u16;
  fn CFURLCreateWithString(allocator: Cf, text: Cf, base: Cf) -> Cf;
}
const UTF8: u32 = 0x0800_0100;
const MAGIC: usize = 0x525f_4346_414c_4c31;
const IDLE: usize = 0;
/// Actual public constructor phase, never inferred from an allocation size.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub(crate) enum Phase {
  Allocator = 1,
  Data = 2,
  String = 3,
  Dictionary = 4,
  Url = 5,
  Probe = 6,
  DataNoCopy = 7,
  StringExternal = 8,
  UrlFromString = 9,
}
/// The actual source caller MUST explicitly classify each requested allocation.
/// No default Control/allIPC implementation exists. Opaque mixed CF storage is
/// NOT qualified; a conservative fixture classifier does not establish it.
pub(crate) type ExplicitIpc = fn(Phase, usize) -> Result<usize, NativeResponseError>;

struct Info {
  refs: AtomicUsize,
  blocks: AtomicUsize,
  requested: AtomicUsize,
  system_bytes: AtomicUsize,
  allocations: AtomicUsize,
  frees: AtomicUsize,
  context_retains: AtomicUsize,
  context_releases: AtomicUsize,
  phase: AtomicUsize,
  fault: AtomicBool,
  classify_ipc: ExplicitIpc,
  body: ManuallyDrop<NativeOwnedResponseBody>,
  fee: ManuallyDrop<NativeResponseReservation>,
}
// Only this source owns an Info pointer. No CF handle/allocator/object is stored
// in Info, its body or callback context: no owning back-edge/cycle is possible.
#[repr(C, align(16))]
struct Header {
  magic: usize,
  info: NonNull<Info>,
  requested: usize,
  layout: Layout,
  charge: ManuallyDrop<NativeResponseReservation>,
}
fn header_bytes() -> usize {
  Layout::new::<Header>().pad_to_align().size()
}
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
  // Poison itself is a caller hook; never let its panic cross a C boundary or
  // accidentally drop concrete unknown native custody during unwinding.
  let _ = std::panic::catch_unwind(AssertUnwindSafe(|| value.body.poison_original()));
}
fn retain_info(pointer: NonNull<Info>) -> Result<(), NativeResponseError> {
  let value = unsafe { info(pointer) };
  if value.fault.load(Ordering::Acquire) {
    return Err(NativeResponseError::Invariant);
  }
  value
    .refs
    .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
    .map(|_| ())
    .map_err(|_| NativeResponseError::Capacity)
}
fn release_info(pointer: NonNull<Info>) {
  let value = unsafe { info(pointer) };
  if value.fault.load(Ordering::Acquire) {
    return;
  } // retain complete real InfoBox
  let before = value
    .refs
    .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
  let Ok(before) = before else {
    poison(pointer);
    return;
  };
  if before != 1 {
    return;
  }
  if value.blocks.load(Ordering::Acquire) != 0 {
    poison(pointer);
    return;
  }
  // Every native block contributes its OWN ref until after actual System free;
  // CF context and Rust outside owner also contribute refs. Refcount alone is
  // not native retirement: all concrete block frees must already have occurred.
  let mut value = unbox(unsafe { Box::from_raw(pointer.as_ptr()) });
  let body = unsafe { ManuallyDrop::take(&mut value.body) };
  let fee = unsafe { ManuallyDrop::take(&mut value.fee) };
  drop(value); // actual InfoBox already physically free at unbox boundary
  if let Err(panic) = std::panic::catch_unwind(AssertUnwindSafe(|| drop(body))) {
    let fee = ManuallyDrop::new(fee);
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| fee.poison_original()));
    std::panic::resume_unwind(panic);
  }
  drop(fee);
}
fn phase(pointer: NonNull<Info>) -> Result<Phase, NativeResponseError> {
  match unsafe { info(pointer) }.phase.load(Ordering::Acquire) {
    1 => Ok(Phase::Allocator),
    2 => Ok(Phase::Data),
    3 => Ok(Phase::String),
    4 => Ok(Phase::Dictionary),
    5 => Ok(Phase::Url),
    6 => Ok(Phase::Probe),
    7 => Ok(Phase::DataNoCopy),
    8 => Ok(Phase::StringExternal),
    9 => Ok(Phase::UrlFromString),
    _ => Err(NativeResponseError::Closed),
  }
}
struct PhaseGuard(NonNull<Info>);
impl Drop for PhaseGuard {
  fn drop(&mut self) {
    unsafe { info(self.0) }.phase.store(IDLE, Ordering::Release);
  }
}
fn enter(pointer: NonNull<Info>, phase: Phase) -> Result<PhaseGuard, NativeResponseError> {
  let value = unsafe { info(pointer) };
  if value.fault.load(Ordering::Acquire) {
    return Err(NativeResponseError::Invariant);
  }
  value
    .phase
    .compare_exchange(IDLE, phase as usize, Ordering::AcqRel, Ordering::Acquire)
    .map_err(|_| NativeResponseError::Closed)?;
  Ok(PhaseGuard(pointer))
}
#[cfg(test)]
unsafe extern "C" {
  fn r264_cf_callback_enter();
  fn r264_cf_callback_leave();
}
struct CallbackGuard;
impl CallbackGuard {
  fn new() -> Self {
    #[cfg(test)]
    unsafe {
      r264_cf_callback_enter();
    }
    Self
  }
}
impl Drop for CallbackGuard {
  fn drop(&mut self) {
    #[cfg(test)]
    unsafe {
      r264_cf_callback_leave();
    }
  }
}
fn allocate_block(
  pointer: NonNull<Info>,
  requested: usize,
) -> Result<*mut c_void, NativeResponseError> {
  let value = unsafe { info(pointer) };
  let actual_phase = phase(pointer)?;
  let ipc = (value.classify_ipc)(actual_phase, requested)?;
  if ipc > requested {
    return Err(NativeResponseError::Invariant);
  }
  let size = header_bytes()
    .checked_add(requested)
    .ok_or(NativeResponseError::Capacity)?;
  // This source chooses the actual C-compatible alignment and allocator request,
  // including its complete header/padding. It does not price CF private fields.
  let layout = Layout::from_size_align(size, mem::align_of::<Header>())
    .map_err(|_| NativeResponseError::Capacity)?;
  let charge = value.body.reserve_future(layout, ipc)?;
  retain_info(pointer)?;
  let allocation = unsafe { alloc(layout) };
  if allocation.is_null() {
    drop(charge);
    release_info(pointer);
    return Err(NativeResponseError::Capacity);
  }
  unsafe {
    allocation.cast::<Header>().write(Header {
      magic: MAGIC,
      info: pointer,
      requested,
      layout,
      charge: ManuallyDrop::new(charge),
    });
  }
  value.blocks.fetch_add(1, Ordering::AcqRel);
  value.requested.fetch_add(requested, Ordering::AcqRel);
  value
    .system_bytes
    .fetch_add(layout.size(), Ordering::AcqRel);
  value.allocations.fetch_add(1, Ordering::AcqRel);
  Ok(unsafe { allocation.add(header_bytes()) }.cast())
}
unsafe fn free_block(
  pointer: NonNull<Info>,
  payload: *mut c_void,
) -> Result<(), NativeResponseError> {
  if payload.is_null() {
    return Ok(());
  }
  let base = unsafe { payload.cast::<u8>().sub(header_bytes()) };
  let header = unsafe { &*base.cast::<Header>() };
  if header.magic != MAGIC || header.info != pointer {
    return Err(NativeResponseError::Invariant);
  }
  let mut header = unsafe { base.cast::<Header>().read() };
  unsafe {
    dealloc(base, header.layout);
  } // actual payload AND Header are gone
  let value = unsafe { info(pointer) };
  value.blocks.fetch_sub(1, Ordering::AcqRel);
  value
    .requested
    .fetch_sub(header.requested, Ordering::AcqRel);
  value
    .system_bytes
    .fetch_sub(header.layout.size(), Ordering::AcqRel);
  value.frees.fetch_add(1, Ordering::AcqRel);
  let charge = unsafe { ManuallyDrop::take(&mut header.charge) };
  drop(header);
  drop(charge); // original loan credit only AFTER actual backing/header free
  release_info(pointer);
  Ok(())
}
unsafe extern "C" fn retain_context(raw: *const c_void) -> *const c_void {
  let _guard = CallbackGuard::new();
  let Some(pointer) = NonNull::new(raw.cast_mut().cast::<Info>()) else {
    return ptr::null();
  };
  match std::panic::catch_unwind(AssertUnwindSafe(|| retain_info(pointer))) {
    Ok(Ok(())) => {
      unsafe { info(pointer) }
        .context_retains
        .fetch_add(1, Ordering::AcqRel);
      raw
    }
    _ => {
      poison(pointer);
      ptr::null()
    }
  }
}
unsafe extern "C" fn release_context(raw: *const c_void) {
  let _guard = CallbackGuard::new();
  let Some(pointer) = NonNull::new(raw.cast_mut().cast::<Info>()) else {
    return;
  };
  // Retain one source-local guard while dropping the context's reference. If
  // any hook panics the guard is deliberately kept with the complete InfoBox.
  if retain_info(pointer).is_err() {
    return;
  }
  unsafe { info(pointer) }
    .context_releases
    .fetch_add(1, Ordering::AcqRel);
  if std::panic::catch_unwind(AssertUnwindSafe(|| release_info(pointer))).is_err() {
    poison(pointer);
    return;
  }
  if std::panic::catch_unwind(AssertUnwindSafe(|| release_info(pointer))).is_err() {
    // At this point InfoBox might already be free; no pointer is reused. Actual
    // original payer finalizers are required nonpanicking by their source gate.
  }
}
unsafe extern "C" fn allocate(requested: isize, _: usize, raw: *mut c_void) -> *mut c_void {
  let _guard = CallbackGuard::new();
  let Some(pointer) = NonNull::new(raw.cast::<Info>()) else {
    return ptr::null_mut();
  };
  if requested < 0 {
    return ptr::null_mut();
  }
  match std::panic::catch_unwind(AssertUnwindSafe(|| {
    allocate_block(pointer, requested as usize)
  })) {
    Ok(Ok(value)) => value,
    Ok(Err(_)) => ptr::null_mut(),
    Err(_) => {
      poison(pointer);
      ptr::null_mut()
    }
  }
}
unsafe extern "C" fn deallocate(payload: *mut c_void, raw: *mut c_void) {
  let _guard = CallbackGuard::new();
  let Some(pointer) = NonNull::new(raw.cast::<Info>()) else {
    return;
  };
  // Keep an independent actual Info ref while a charge destructor could fail.
  if retain_info(pointer).is_err() {
    return;
  }
  match std::panic::catch_unwind(AssertUnwindSafe(|| unsafe { free_block(pointer, payload) })) {
    Ok(Ok(())) => {
      let _ = std::panic::catch_unwind(AssertUnwindSafe(|| release_info(pointer)));
    }
    _ => poison(pointer),
  }
}
unsafe extern "C" fn reallocate(
  payload: *mut c_void,
  requested: isize,
  _: usize,
  raw: *mut c_void,
) -> *mut c_void {
  let _guard = CallbackGuard::new();
  let Some(pointer) = NonNull::new(raw.cast::<Info>()) else {
    return ptr::null_mut();
  };
  if requested < 0 {
    return ptr::null_mut();
  }
  let mut published_replacement = ptr::null_mut();
  match std::panic::catch_unwind(AssertUnwindSafe(|| {
    if payload.is_null() {
      return allocate_block(pointer, requested as usize);
    }
    let base = unsafe { payload.cast::<u8>().sub(header_bytes()) };
    let old = unsafe { &*base.cast::<Header>() };
    if old.magic != MAGIC || old.info != pointer {
      return Err(NativeResponseError::Invariant);
    }
    let old_size = old.requested;
    // New full allocation/fee/header before old bytes or custody are mutated.
    let replacement = allocate_block(pointer, requested as usize)?;
    unsafe {
      ptr::copy_nonoverlapping(
        payload.cast::<u8>(),
        replacement.cast::<u8>(),
        old_size.min(requested as usize),
      );
    }
    // Once old backing is physically freed, returning null would leave
    // CoreFoundation using a dangling old pointer. Keep the real complete
    // replacement even if an original finalizer unexpectedly panics.
    published_replacement = replacement;
    unsafe {
      free_block(pointer, payload)?;
    }
    Ok(replacement)
  })) {
    Ok(Ok(value)) => value,
    Ok(Err(_)) => ptr::null_mut(),
    Err(_) => {
      poison(pointer);
      published_replacement
    }
  }
}
unsafe extern "C" fn preferred_size(requested: isize, _: usize, _: *mut c_void) -> isize {
  requested
}

/// An outside Rust owner, never stored in its own Info/context or CF objects.
/// !Send/!Sync keeps constructor phases serialized; native frees remain atomic.
pub(crate) struct Allocator {
  raw: Cf,
  info: NonNull<Info>,
  _thread: PhantomData<Rc<()>>,
}
impl Allocator {
  pub(crate) fn new(
    body: NativeOwnedResponseBody,
    classify_ipc: ExplicitIpc,
  ) -> Result<Self, (NativeResponseError, NativeOwnedResponseBody)> {
    let fee = match body.reserve_future(Layout::new::<Info>(), 0) {
      Ok(v) => v,
      Err(e) => return Err((e, body)),
    };
    let value = Box::new(Info {
      refs: AtomicUsize::new(1),
      blocks: AtomicUsize::new(0),
      requested: AtomicUsize::new(0),
      system_bytes: AtomicUsize::new(0),
      allocations: AtomicUsize::new(0),
      frees: AtomicUsize::new(0),
      context_retains: AtomicUsize::new(0),
      context_releases: AtomicUsize::new(0),
      phase: AtomicUsize::new(Phase::Allocator as usize),
      fault: AtomicBool::new(false),
      classify_ipc,
      body: ManuallyDrop::new(body),
      fee: ManuallyDrop::new(fee),
    });
    let pointer = unsafe { NonNull::new_unchecked(Box::into_raw(value)) };
    let mut context = AllocatorContext {
      version: 0,
      info: pointer.as_ptr().cast(),
      retain: Some(retain_context),
      release: Some(release_context),
      copy_description: None,
      allocate: Some(allocate),
      reallocate: Some(reallocate),
      deallocate: Some(deallocate),
      preferred_size: Some(preferred_size),
    };
    let raw = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
      CFAllocatorCreate(kCFAllocatorUseContext, &mut context)
    }));
    unsafe { info(pointer) }
      .phase
      .store(IDLE, Ordering::Release);
    match raw {
      Ok(raw)
        if !raw.is_null()
          && unsafe { info(pointer) }.blocks.load(Ordering::Acquire) > 0
          && unsafe { info(pointer) }
            .context_retains
            .load(Ordering::Acquire)
            > 0 =>
      {
        Ok(Self {
          raw,
          info: pointer,
          _thread: PhantomData,
        })
      }
      _ => {
        // A failed foreign constructor is not a physical cleanup receipt. The
        // genuine body and every allocation/control remain in the InfoBox.
        poison(pointer);
        Err((
          NativeResponseError::Invariant,
          NativeOwnedResponseBody::clone(&unsafe { info(pointer) }.body),
        ))
      }
    }
  }
  fn create(
    &self,
    phase: Phase,
    constructor: impl FnOnce(Cf) -> Cf,
  ) -> Result<OwnedCf, NativeResponseError> {
    let _phase = enter(self.info, phase)?;
    retain_info(self.info)?;
    let raw = objc2::exception::catch(AssertUnwindSafe(|| constructor(self.raw)));
    match raw {
      Ok(raw) if !raw.is_null() => {
        if unsafe { CFGetAllocator(raw) } != self.raw {
          // Do not adopt an unexpected singleton/tagged/default allocator object.
          poison(self.info);
          return Err(NativeResponseError::Invariant);
        }
        Ok(OwnedCf {
          raw,
          info: self.info,
          kind: phase,
          _thread: PhantomData,
        })
      }
      _ => {
        poison(self.info);
        Err(NativeResponseError::Invariant)
      }
    }
  }
  /// Borrowed bytes MUST be owned by this allocator's genuine body/owner.
  /// NoCopy is admitted only when allocator and exact byte pointer match.
  pub(crate) unsafe fn data_no_copy(&self, bytes: &[u8]) -> Result<OwnedCf, NativeResponseError> {
    if bytes.is_empty() || bytes.len() > isize::MAX as usize {
      return Err(NativeResponseError::Capacity);
    }
    let value = self.create(Phase::DataNoCopy, |a| unsafe {
      CFDataCreateWithBytesNoCopy(a, bytes.as_ptr(), bytes.len() as isize, kCFAllocatorNull)
    })?;
    if unsafe { CFDataGetBytePtr(value.raw) } != bytes.as_ptr()
      || unsafe { CFDataGetLength(value.raw) } != bytes.len() as isize
    {
      poison(self.info);
      mem::forget(value);
      return Err(NativeResponseError::Invariant);
    }
    Ok(value)
  }
  /// Characters MUST remain owned by this allocator's body or static storage.
  /// Every actual request for this named character factory receives the
  /// caller's conservative complete-IPC charge, even if CF internally copies.
  pub(crate) unsafe fn string_external_utf16(
    &self,
    chars: &[u16],
  ) -> Result<(OwnedCf, bool), NativeResponseError> {
    if chars.is_empty() || chars.len() > isize::MAX as usize {
      return Err(NativeResponseError::Capacity);
    }
    let value = self.create(Phase::StringExternal, |a| unsafe {
      CFStringCreateWithCharactersNoCopy(a, chars.as_ptr(), chars.len() as isize, kCFAllocatorNull)
    })?;
    let same = unsafe { CFStringGetCharactersPtr(value.raw) } == chars.as_ptr();
    Ok((value, same))
  }
  pub(crate) fn url_from_string(&self, text: &OwnedCf) -> Result<OwnedCf, NativeResponseError> {
    if text.info != self.info || !matches!(text.kind, Phase::String | Phase::StringExternal) {
      return Err(NativeResponseError::Invariant);
    }
    self.create(Phase::UrlFromString, |a| unsafe {
      CFURLCreateWithString(a, text.raw, ptr::null())
    })
  }
  #[cfg(test)]
  pub(crate) fn data(&self, bytes: &[u8]) -> Result<OwnedCf, NativeResponseError> {
    if bytes.is_empty() || bytes.len() > isize::MAX as usize {
      return Err(NativeResponseError::Capacity);
    }
    self.create(Phase::Data, |a| unsafe {
      CFDataCreate(a, bytes.as_ptr(), bytes.len() as isize)
    })
  }
  #[cfg(test)]
  pub(crate) fn string(&self, text: &str) -> Result<OwnedCf, NativeResponseError> {
    if text.is_empty() || text.len() > isize::MAX as usize {
      return Err(NativeResponseError::Capacity);
    }
    self.create(Phase::String, |a| unsafe {
      CFStringCreateWithBytes(a, text.as_ptr(), text.len() as isize, UTF8, 0)
    })
  }
  pub(crate) fn dictionary(
    &self,
    entries: &[(&OwnedCf, &OwnedCf)],
  ) -> Result<OwnedCf, NativeResponseError> {
    if entries.is_empty()
      || entries.len() > 16
      || entries
        .iter()
        .any(|(k, v)| k.info != self.info || v.info != self.info)
    {
      return Err(NativeResponseError::Capacity);
    }
    let mut keys = [ptr::null(); 16];
    let mut values = [ptr::null(); 16];
    for (at, (key, value)) in entries.iter().enumerate() {
      keys[at] = key.raw;
      values[at] = value.raw;
    }
    self.create(Phase::Dictionary, |a| unsafe {
      CFDictionaryCreate(
        a,
        keys.as_ptr(),
        values.as_ptr(),
        entries.len() as isize,
        &raw const kCFTypeDictionaryKeyCallBacks,
        &raw const kCFTypeDictionaryValueCallBacks,
      )
    })
  }
  #[cfg(test)]
  pub(crate) fn url(&self, text: &str) -> Result<OwnedCf, NativeResponseError> {
    if text.is_empty() || text.len() > isize::MAX as usize {
      return Err(NativeResponseError::Capacity);
    }
    self.create(Phase::Url, |a| unsafe {
      CFURLCreateWithBytes(a, text.as_ptr(), text.len() as isize, UTF8, ptr::null())
    })
  }
  #[cfg(test)]
  pub(crate) fn snapshot(&self) -> Snapshot {
    snapshot(self.info)
  }
  #[cfg(test)]
  pub(crate) fn allocator_object_allocator_identity(&self) -> usize {
    unsafe { CFGetAllocator(self.raw) as usize }
  }
  #[cfg(test)]
  pub(crate) fn identities(&self) -> (usize, usize, usize) {
    (
      self.raw as usize,
      self.info.as_ptr() as usize,
      Layout::new::<Info>().size(),
    )
  }
  #[cfg(test)]
  pub(crate) fn probe_allocate(&self, bytes: usize) -> *mut c_void {
    let _phase = enter(self.info, Phase::Probe).unwrap();
    unsafe { allocate(bytes as isize, 0, self.info.as_ptr().cast()) }
  }
  #[cfg(test)]
  pub(crate) unsafe fn probe_reallocate(&self, old: *mut c_void, bytes: usize) -> *mut c_void {
    let _phase = enter(self.info, Phase::Probe).unwrap();
    unsafe { reallocate(old, bytes as isize, 0, self.info.as_ptr().cast()) }
  }
  #[cfg(test)]
  pub(crate) unsafe fn probe_free(&self, value: *mut c_void) {
    unsafe {
      deallocate(value, self.info.as_ptr().cast());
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
  kind: Phase,
  _thread: PhantomData<Rc<()>>,
}
impl OwnedCf {
  /// Source-only public-API FFI borrow; no retain/release/ownership export.
  /// The returned pointer must not outlive this owner except through a native
  /// API's own explicit retain/copy. Info keeps original input/body custody.
  pub(crate) unsafe fn borrowed_cf(&self) -> Cf {
    self.raw
  }
  #[cfg(test)]
  pub(crate) fn try_clone(&self) -> Result<Self, NativeResponseError> {
    retain_info(self.info)?;
    match objc2::exception::catch(AssertUnwindSafe(|| unsafe { CFRetain(self.raw) })) {
      Ok(raw) if raw == self.raw => Ok(Self {
        raw,
        info: self.info,
        kind: self.kind,
        _thread: PhantomData,
      }),
      _ => {
        poison(self.info);
        Err(NativeResponseError::Invariant)
      }
    }
  }
  #[cfg(test)]
  pub(crate) fn snapshot(&self) -> Snapshot {
    snapshot(self.info)
  }
  #[cfg(test)]
  pub(crate) fn raw_identity(&self) -> usize {
    self.raw as usize
  }
  #[cfg(test)]
  pub(crate) fn data_bytes(&self) -> &[u8] {
    assert_eq!(self.kind, Phase::Data);
    unsafe {
      std::slice::from_raw_parts(
        CFDataGetBytePtr(self.raw),
        CFDataGetLength(self.raw) as usize,
      )
    }
  }
  #[cfg(test)]
  pub(crate) fn string_units(&self) -> usize {
    assert_eq!(self.kind, Phase::String);
    unsafe { CFStringGetLength(self.raw) as usize }
  }
  #[cfg(test)]
  pub(crate) fn dictionary_count(&self) -> usize {
    assert_eq!(self.kind, Phase::Dictionary);
    unsafe { CFDictionaryGetCount(self.raw) as usize }
  }
  #[cfg(test)]
  pub(crate) fn url_string_allocator_matches(&self, allocator: &Allocator) -> bool {
    assert_eq!(self.kind, Phase::Url);
    unsafe {
      let string = CFURLGetString(self.raw);
      !string.is_null() && CFGetAllocator(string) == allocator.raw
    }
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
#[cfg(test)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Snapshot {
  pub refs: usize,
  pub blocks: usize,
  pub requested: usize,
  pub system_bytes: usize,
  pub allocations: usize,
  pub frees: usize,
  pub context_retains: usize,
  pub context_releases: usize,
  pub fault: bool,
}
#[cfg(test)]
fn snapshot(pointer: NonNull<Info>) -> Snapshot {
  let v = unsafe { info(pointer) };
  Snapshot {
    refs: v.refs.load(Ordering::Acquire),
    blocks: v.blocks.load(Ordering::Acquire),
    requested: v.requested.load(Ordering::Acquire),
    system_bytes: v.system_bytes.load(Ordering::Acquire),
    allocations: v.allocations.load(Ordering::Acquire),
    frees: v.frees.load(Ordering::Acquire),
    context_retains: v.context_retains.load(Ordering::Acquire),
    context_releases: v.context_releases.load(Ordering::Acquire),
    fault: v.fault.load(Ordering::Acquire),
  }
}
