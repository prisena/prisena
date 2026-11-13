//! Named HD16 control metadata only. No arbitrary source/body/script evaluation,
//! Tao/mpsc dispatch, pending-script queue, extra thread/task/FD or polling.
//! The CFRunLoopSource's internal native metadata is ADR0267 residual; every
//! Rust shell and formatter/UTF16 is original-paid. CFString/allocator system
//! metadata is residual; its NoCopy characters retain exact original custody.
use crate::WryWebView;
use crate::native_reader_test_cf::Allocator;
use crate::native_response::{
    NativeOwnedResponseBody, NativeResponseError as E, NativeResponseLoan, NativeResponseOwner,
    NativeResponsePayer, NativeResponseReservation,
};
use objc2::{MainThreadMarker, Message, rc::Retained};
use objc2_foundation::{NSObjectProtocol, NSString, NSURL};
use std::{
    alloc::Layout,
    cell::UnsafeCell,
    ffi::c_void,
    mem::{self, ManuallyDrop},
    panic::AssertUnwindSafe,
    ptr::{self, NonNull},
    sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering},
};
const UNITS: usize = 4096;
type Cf = *const c_void;
#[repr(C)]
struct SourceContext {
    version: isize,
    info: *mut c_void,
    retain: Option<unsafe extern "C" fn(*const c_void) -> *const c_void>,
    release: Option<unsafe extern "C" fn(*const c_void)>,
    description: Option<unsafe extern "C" fn(*const c_void) -> Cf>,
    equal: Option<unsafe extern "C" fn(*const c_void, *const c_void) -> u8>,
    hash: Option<unsafe extern "C" fn(*const c_void) -> usize>,
    schedule: Option<unsafe extern "C" fn(*mut c_void, Cf, Cf)>,
    cancel: Option<unsafe extern "C" fn(*mut c_void, Cf, Cf)>,
    perform: Option<unsafe extern "C" fn(*mut c_void)>,
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C-unwind" {
    static kCFAllocatorSystemDefault: Cf;
    static kCFRunLoopCommonModes: Cf;
    fn CFRunLoopGetMain() -> Cf;
    fn CFRunLoopSourceCreate(allocator: Cf, order: isize, context: *mut SourceContext) -> Cf;
    fn CFRunLoopAddSource(loop_: Cf, source: Cf, mode: Cf);
    fn CFRunLoopSourceSignal(source: Cf);
    fn CFRunLoopSourceInvalidate(source: Cf);
    fn CFRunLoopWakeUp(loop_: Cf);
    fn CFRelease(value: Cf);
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReaderTestPhase {
    AfterInitial,
    AfterData,
    BeforeFinal,
    C2Isolation,
}
impl ReaderTestPhase {
    /// Fixed WebView spelling of the existing diagnostic Arm phase.
    pub const fn wire_name(self) -> &'static str {
        match self {
            Self::AfterInitial => "afterInitial",
            Self::AfterData => "afterData",
            Self::BeforeFinal => "beforeFinal",
            Self::C2Isolation => "c2Isolation",
        }
    }
}
/// Fixed non-secret control grammar. The12 fingerprints retain the exact Core
/// Correlation order; all integers are exact big-endian bytes, never JS numbers.
/// This type accepts no content, URI, source path or caller script.
#[derive(Clone, Copy)]
pub struct ReaderTestMetadata {
    pub job: [u8; 96],
    pub job_len: u8,
    pub correlation: [[u8; 32]; 12],
    pub connection_revision: [u8; 8],
    pub phase: ReaderTestPhase,
    pub bootstrap_digest: [u8; 32],
    pub supply_nonce: [u8; 32],
    pub barrier_nonce: [u8; 32],
    pub range_ordinal: [u8; 8],
    pub event_ordinal: [u8; 8],
    pub hold_deadline_ns: [u8; 8],
}
/// The real Core event carries its affine last-delivery guard. The native
/// factory keeps this concrete owner through the last script/CF alias. Wake
/// targets only the SAME existing watch, never a new task or notification loop.
pub trait ReaderTestMetadataOwner: Send + Sync + 'static {
    fn metadata(&self) -> ReaderTestMetadata;
    fn wake_existing_watch(&self);
}
/// The actual selected Wry input source alone creates this binding on the UI
/// thread, after the owning invocation's origin/ACL check. No raw-pointer API.
/// The exact already-loaded native URL is retained and rechecked at perform.
pub struct ReaderTestBinding {
    webview: ManuallyDrop<Retained<WryWebView>>,
    root: ManuallyDrop<Retained<NSURL>>,
    callback: u32,
    index: usize,
    release_attempted: bool,
    native_released: bool,
}
impl ReaderTestBinding {
    pub(crate) fn from_loaded(
        webview: &WryWebView,
        callback: u32,
        index: usize,
    ) -> Result<Self, E> {
        if MainThreadMarker::new().is_none() {
            return Err(E::Closed);
        }
        let root = unsafe { webview.URL() }.ok_or(E::Closed)?;
        if unsafe { webview.isLoading() } || webview.window().is_none() {
            return Err(E::Closed);
        }
        Ok(Self {
            webview: ManuallyDrop::new(webview.retain()),
            root: ManuallyDrop::new(root),
            callback,
            index,
            release_attempted: false,
            native_released: false,
        })
    }
    /// Read-only callback identity; no native handle or ownership is exported.
    pub fn channel_callback_id(&self) -> u32 { self.callback }
    pub(crate) fn live(&self) -> bool {
        if MainThreadMarker::new().is_none()
            || self.release_attempted
            || unsafe { self.webview.isLoading() }
            || self.webview.window().is_none()
        {
            return false;
        }
        unsafe { self.webview.URL() }.is_some_and(|current| current.isEqual(Some(&self.root)))
    }
    /// Closed JobScript factory only; raw CF never leaves the selected source.
    pub(crate) unsafe fn evaluate_native_job_cf(&self,text:*const c_void)->Result<(),E>{
        if !self.live(){return Err(E::Closed);}
        objc2::exception::catch(AssertUnwindSafe(||unsafe{self.webview.evaluateJavaScript_completionHandler(&*text.cast::<NSString>(),None);})).map_err(|_|E::Invariant)
    }
    pub(crate) fn evaluate_control(&self, text: &crate::native_reader_test_cf::OwnedCf) -> Result<(), E> {
        if !self.live() { return Err(E::Closed); }
        objc2::exception::catch(AssertUnwindSafe(|| unsafe {
            let text=&*text.borrowed_cf().cast::<NSString>();
            self.webview.evaluateJavaScript_completionHandler(text,None);
        })).map_err(|_|E::Invariant)
    }
    pub(crate) fn release_on_ui(&mut self) -> Result<(), E> {
        if MainThreadMarker::new().is_none() {
            return Err(E::Closed);
        }
        if self.release_attempted {
            return if self.native_released {
                Ok(())
            } else {
                Err(E::Invariant)
            };
        }
        self.release_attempted = true;
        objc2::exception::catch(AssertUnwindSafe(|| unsafe {
            ManuallyDrop::drop(&mut self.root);
            ManuallyDrop::drop(&mut self.webview);
        }))
        .map_err(|_| E::Invariant)?;
        self.native_released = true;
        Ok(())
    }
}
// SAFETY: the opaque capsule exposes no WK/NSURL handle or off-UI native
// operation. Only from_loaded mints it on UI; live/evaluation and successful
// destruction occur in perform on UI. Moving it merely moves existing retain
// ownership. A non-UI/panic drop never calls ObjC and deliberately keeps refs.
unsafe impl Send for ReaderTestBinding {}
impl Drop for ReaderTestBinding {
    fn drop(&mut self) {
        if MainThreadMarker::new().is_none() || std::thread::panicking() {
            return; // fields are ManuallyDrop: keep unknown native refs intact
        }
        // Ordinary UI teardown has no original event attached. Paid paths
        // explicitly check release_on_ui BEFORE declaring perform/cleanup.
        let _ = self.release_on_ui();
    }
}
#[repr(C)]
struct Script<T: ReaderTestMetadataOwner> {
    units: [u16; UNITS],
    len: usize,
    owner: ManuallyDrop<T>,
}
impl<T: ReaderTestMetadataOwner> Script<T> {
    fn push(&mut self, s: &str) -> Result<(), E> {
        if !s.is_ascii() {
            return Err(E::Invariant);
        }
        let end = self
            .len
            .checked_add(s.len())
            .filter(|n| *n <= UNITS)
            .ok_or(E::Capacity)?;
        for (at, b) in s.bytes().enumerate() {
            self.units[self.len + at] = u16::from(b);
        }
        self.len = end;
        Ok(())
    }
    fn number(&mut self, mut n: usize) -> Result<(), E> {
        let mut digits = [0u8; 20];
        let mut at = 20;
        loop {
            at -= 1;
            digits[at] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        self.push(std::str::from_utf8(&digits[at..]).map_err(|_| E::Invariant)?)
    }
    fn array(&mut self, bytes: &[u8]) -> Result<(), E> {
        self.push("[")?;
        for (at, b) in bytes.iter().enumerate() {
            if at != 0 {
                self.push(",")?;
            }
            self.number(usize::from(*b))?;
        }
        self.push("]")
    }
    fn named(&mut self, name: &str, bytes: &[u8]) -> Result<(), E> {
        self.push(",\"")?;
        self.push(name)?;
        self.push("\":")?;
        self.array(bytes)
    }
    fn encode(&mut self, callback: u32, index: usize, m: ReaderTestMetadata) -> Result<(), E> {
        let job = m
            .job
            .get(..usize::from(m.job_len))
            .filter(|s| !s.is_empty())
            .ok_or(E::Capacity)?;
        if job
            .iter()
            .any(|b| !b.is_ascii_alphanumeric() && !b"._+-".contains(b))
            || job.windows(2).any(|w| w == b"..")
        {
            return Err(E::Invariant);
        }
        self.push("window.__TAURI_INTERNALS__.runCallback(")?;
        self.number(callback as usize)?;
        self.push(",{ message: {\"kind\":\"readerTestReached\",\"jobId\":\"")?;
        self.push(std::str::from_utf8(job).map_err(|_| E::Invariant)?)?;
        self.push("\",\"reached\":{\"correlation\":[")?;
        for (at, fp) in m.correlation.iter().enumerate() {
            if at != 0 {
                self.push(",")?;
            }
            self.array(fp)?;
        }
        self.push("]")?;
        self.named("connectionRevision", &m.connection_revision)?;
        self.push(",\"phase\":\"")?;
        self.push(m.phase.wire_name())?;
        self.push("\"")?;
        self.named("bootstrapDigest", &m.bootstrap_digest)?;
        self.named("supplyNonce", &m.supply_nonce)?;
        self.named("barrierNonce", &m.barrier_nonce)?;
        self.named("rangeOrdinal", &m.range_ordinal)?;
        self.named("eventOrdinal", &m.event_ordinal)?;
        self.named("holdDeadlineNs", &m.hold_deadline_ns)?;
        self.push("}}, index: ")?;
        self.number(index)?;
        self.push(" })")
    }
}
#[inline(never)]
#[allow(clippy::boxed_local)]
fn unbox<T>(v: Box<T>) -> T {
    *v
}
#[inline(never)]
fn free_script<T: ReaderTestMetadataOwner>(mut script: Box<Script<T>>) -> T {
    let owner = unsafe { ManuallyDrop::take(&mut script.owner) };
    // Unlike moving the large UTF16 array, this frees the real Box before the
    // final Core event/guard can run its destructor outside this boundary.
    drop(script);
    owner
}
struct ScriptOwner<T: ReaderTestMetadataOwner, L: NativeResponseLoan> {
    script: Option<Box<Script<T>>>,
    fee: ManuallyDrop<L>,
}
impl<T: ReaderTestMetadataOwner, L: NativeResponseLoan> NativeResponseOwner for ScriptOwner<T, L> {
    fn borrow_bytes(&self) -> &[u8] {
        let s = self.script.as_ref().expect("live named script");
        unsafe { std::slice::from_raw_parts(s.units.as_ptr().cast(), s.len * 2) }
    }
}
impl<T: ReaderTestMetadataOwner, L: NativeResponseLoan> Drop for ScriptOwner<T, L> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            mem::forget(self.script.take());
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| self.fee.poison_original()));
            return;
        }
        if let Some(script) = self.script.take() {
            // Actual ScriptBox physically frees before its affine Core owner.
            let owner = free_script(script);
            let fee = ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut self.fee) });
            if let Err(panic) = std::panic::catch_unwind(AssertUnwindSafe(|| drop(owner))) {
                let _ = std::panic::catch_unwind(AssertUnwindSafe(|| fee.poison_original()));
                std::panic::resume_unwind(panic);
            }
            drop(ManuallyDrop::into_inner(fee));
        }
    }
}
struct Info {
    refs: AtomicUsize,
    fault: AtomicBool,
    canceled: AtomicBool,
    performed: AtomicBool,
    // Non-retaining operational handle solely for invalidating this actual
    // source at perform. It contributes NO CF retain/back-edge or identity.
    source: AtomicPtr<c_void>,
    binding: UnsafeCell<Option<ReaderTestBinding>>,
    script: *const u16,
    script_base: *const c_void,
    script_layout: Layout,
    len: usize,
    wake: unsafe fn(*const c_void),
    owner: *const c_void,
    body: ManuallyDrop<NativeOwnedResponseBody>,
    fee: ManuallyDrop<NativeResponseReservation>,
}
unsafe fn value<'a>(p: NonNull<Info>) -> &'a Info {
    unsafe { p.as_ref() }
}
fn poison(p: NonNull<Info>) {
    let v = unsafe { value(p) };
    v.fault.store(true, Ordering::Release);
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| v.body.poison_original()));
}
fn retain_info(p: NonNull<Info>) -> bool {
    let v = unsafe { value(p) };
    !v.fault.load(Ordering::Acquire)
        && v.refs
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
            .is_ok()
}
fn release_info(p: NonNull<Info>) {
    let v = unsafe { value(p) };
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
    if !v.performed.load(Ordering::Acquire) || unsafe { (&*v.binding.get()).is_some() } {
        poison(p);
        return;
    }
    // Context release alone is not physical shell retirement. First unbox the
    // actual Info, then release its body/script/native aliases and original fee.
    let mut v = unbox(unsafe { Box::from_raw(p.as_ptr()) });
    let body = unsafe { ManuallyDrop::take(&mut v.body) };
    let fee = ManuallyDrop::new(unsafe { ManuallyDrop::take(&mut v.fee) });
    drop(v);
    if let Err(panic) = std::panic::catch_unwind(AssertUnwindSafe(|| drop(body))) {
        let _ = std::panic::catch_unwind(AssertUnwindSafe(|| fee.poison_original()));
        std::panic::resume_unwind(panic);
    }
    drop(ManuallyDrop::into_inner(fee));
}
unsafe extern "C" fn retain(raw: *const c_void) -> *const c_void {
    let Some(p) = NonNull::new(raw.cast_mut().cast()) else {
        return ptr::null();
    };
    if !retain_info(p) {
        poison(p);
    }
    raw
}
unsafe extern "C" fn release(raw: *const c_void) {
    let Some(p) = NonNull::new(raw.cast_mut().cast()) else {
        return;
    };
    if !retain_info(p) {
        return;
    }
    if std::panic::catch_unwind(AssertUnwindSafe(|| release_info(p))).is_err() {
        poison(p);
        return;
    }
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| release_info(p)));
}
fn perform_inner(p: NonNull<Info>) -> Result<(), E> {
    let v = unsafe { value(p) };
    if v.script_base != v.script.cast::<c_void>() || v.script_layout.size() < v.len * 2 {
        return Err(E::Invariant);
    }
    if MainThreadMarker::new().is_none() || v.performed.load(Ordering::Acquire) {
        return Err(E::Invariant);
    }
    let binding = unsafe { (&mut *v.binding.get()).take() }.ok_or(E::Invariant)?;
    let mut binding = ManuallyDrop::new(binding);
    if !v.canceled.load(Ordering::Acquire) {
        if !binding.live() {
            // A known stale/detached/loading native input is a clean no-eval refusal.
            // It still retires the real wrapper on UI and invalidates this source.
            v.canceled.store(true, Ordering::Release);
        }
    }
    if !v.canceled.load(Ordering::Acquire) {
        let allocator = match Allocator::new(NativeOwnedResponseBody::clone(&v.body)) {
            Ok(allocator) => Some(allocator),
            Err((E::Capacity | E::Closed, body)) => {
                // These errors return only from the Rust reservation before
                // allocating Info or entering CFAllocatorCreate. On this real
                // UI callback the untouched native binding can be released and
                // the source invalidated, then all actual paid shells drain.
                drop(body);
                v.canceled.store(true, Ordering::Release);
                None
            }
            Err((error, body)) => {
                // Foreign constructor/ObjC/invariant uncertainty retains the
                // whole genuine original. Never classify it as unused money.
                body.retain_unqualified();
                return Err(error);
            }
        };
        if let Some(allocator) = allocator {
            let chars = unsafe { std::slice::from_raw_parts(v.script, v.len) };
            let (string, _no_copy) = unsafe { allocator.string_external_utf16(chars) }?;
            objc2::exception::catch(AssertUnwindSafe(|| unsafe {
                let text = &*string.borrowed_cf().cast::<NSString>();
                binding
                    .webview
                    .evaluateJavaScript_completionHandler(text, None);
            }))
            .map_err(|_| E::Invariant)?;
            drop(string);
            drop(allocator);
        }
    }
    // Only the UI callback releases the native input wrapper. WebKit-retained
    // CFString aliases keep their own real deallocate-only-context/body custody.
    binding.release_on_ui()?;
    drop(ManuallyDrop::into_inner(binding));
    v.performed.store(true, Ordering::Release);
    unsafe { (v.wake)(v.owner) };
    let source = v.source.load(Ordering::Acquire);
    if source.is_null() {
        return Err(E::Invariant);
    }
    objc2::exception::catch(AssertUnwindSafe(|| unsafe {
        CFRunLoopSourceInvalidate(source)
    }))
    .map_err(|_| E::Invariant)
}
unsafe extern "C" fn perform(raw: *mut c_void) {
    let Some(p) = NonNull::new(raw.cast()) else {
        return;
    };
    if !retain_info(p) {
        return;
    }
    match std::panic::catch_unwind(AssertUnwindSafe(|| perform_inner(p))) {
        Ok(Ok(())) => {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| release_info(p)));
        }
        _ => poison(p),
    }
}
// Construction custody is a stack value. Before publication, a UI refusal
// can destroy all concrete Rust inputs. A BG refusal has no UI cleanup receipt:
// keep the complete actual binding/event/payer/script and poison the original.
struct Pending<T: ReaderTestMetadataOwner, P: NativeResponsePayer> {
    binding: Option<ReaderTestBinding>,
    owner: Option<T>,
    payer: Option<P>,
    script: Option<Box<Script<T>>>,
    script_fee: Option<ManuallyDrop<P::Loan>>,
    body: Option<NativeOwnedResponseBody>,
}
impl<T: ReaderTestMetadataOwner, P: NativeResponsePayer> Drop for Pending<T, P> {
    fn drop(&mut self) {
        if MainThreadMarker::new().is_none()
            || std::thread::panicking()
            || self
                .binding
                .as_mut()
                .is_some_and(|binding| binding.release_on_ui().is_err())
        {
            if let Some(payer) = &self.payer {
                let _ = std::panic::catch_unwind(AssertUnwindSafe(|| payer.poison_original()));
            }
            if let Some(body) = &self.body {
                let _ = std::panic::catch_unwind(AssertUnwindSafe(|| body.poison_original()));
            }
            if let Some(fee) = &self.script_fee {
                let _ = std::panic::catch_unwind(AssertUnwindSafe(|| fee.poison_original()));
            }
            mem::forget(self.binding.take());
            mem::forget(self.owner.take());
            mem::forget(self.payer.take());
            mem::forget(self.script.take());
            mem::forget(self.script_fee.take());
            mem::forget(self.body.take());
            return;
        }
        if let Some(script) = self.script.take() {
            if let Some(fee) = self.script_fee.take() {
                drop(ScriptOwner {
                    script: Some(script),
                    fee,
                });
            } else {
                // No normal path can own a Script without its original fee.
                mem::forget(script);
                if let Some(payer) = &self.payer {
                    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| payer.poison_original()));
                }
            }
        }
        if let Some(fee) = self.script_fee.take() {
            drop(ManuallyDrop::into_inner(fee));
        }
    }
}
impl<T: ReaderTestMetadataOwner, P: NativeResponsePayer> Pending<T, P> {
    fn construct(mut self) -> Result<ReaderTestSignal, E> {
        let metadata = self.owner.as_ref().ok_or(E::Invariant)?.metadata();
        let fee = self
            .payer
            .as_ref()
            .ok_or(E::Invariant)?
            .reserve(Layout::new::<Script<T>>(), UNITS * 2)?;
        self.script_fee = Some(ManuallyDrop::new(fee));
        #[cfg(feature="native-reader-test-oracle")]
        self.script_fee.as_ref().expect("actual script loan").observe_constructor(crate::native_response::NativeConstructorObservation::Begin{layout:Layout::new::<Script<T>>()});

        let mut uninitialized = Box::<Script<T>>::new_uninit();
        let raw = uninitialized.as_mut_ptr();
        unsafe {
            ptr::addr_of_mut!((*raw).units).write_bytes(0, 1);
            ptr::addr_of_mut!((*raw).len).write(0);
            ptr::addr_of_mut!((*raw).owner)
                .write(ManuallyDrop::new(self.owner.take().ok_or(E::Invariant)?));
        }
        self.script = Some(unsafe { uninitialized.assume_init() });
        #[cfg(feature="native-reader-test-oracle")]
        self.script_fee.as_ref().expect("actual script loan").observe_constructor(crate::native_response::NativeConstructorObservation::Bind{pointer:std::ptr::from_ref(&**self.script.as_ref().expect("actual Script Box")) as usize,layout:Layout::new::<Script<T>>()});

        let script = self.script.as_mut().ok_or(E::Invariant)?;
        let binding = self.binding.as_ref().ok_or(E::Invariant)?;
        script.encode(binding.callback, binding.index, metadata)?;
        let script_base = ptr::from_ref(&**script).cast::<c_void>();
        let units = script.units.as_ptr();
        let len = script.len;
        let owner = ptr::addr_of!(*script.owner).cast::<c_void>();
        unsafe fn wake<T: ReaderTestMetadataOwner>(p: *const c_void) {
            unsafe { (&*p.cast::<T>()).wake_existing_watch() };
        }
        let script_owner = ScriptOwner {
            script: self.script.take(),
            fee: self.script_fee.take().ok_or(E::Invariant)?,
        };
        let payer = self.payer.take().ok_or(E::Invariant)?;
        self.body = match NativeOwnedResponseBody::new(script_owner, payer) {
            Ok(body) => Some(body),
            Err((error, mut owner, payer)) => {
                self.script = owner.script.take();
                self.script_fee = Some(ManuallyDrop::new(unsafe {
                    ManuallyDrop::take(&mut owner.fee)
                }));
                self.payer = Some(payer);
                return Err(error);
            }
        };
        let fee = self
            .body
            .as_ref()
            .ok_or(E::Invariant)?
            .reserve_future(Layout::new::<Info>(), 0)?;
        #[cfg(feature="native-reader-test-oracle")]
        fee.observe_constructor(crate::native_response::NativeConstructorObservation::Begin{layout:Layout::new::<Info>()});
        let info = Box::new(Info {
            refs: AtomicUsize::new(1),
            fault: AtomicBool::new(false),
            canceled: AtomicBool::new(false),
            performed: AtomicBool::new(false),
            source: AtomicPtr::new(ptr::null_mut()),
            binding: UnsafeCell::new(self.binding.take()),
            script: units,
            script_base,
            script_layout: Layout::new::<Script<T>>(),
            len,
            wake: wake::<T>,
            owner,
            body: ManuallyDrop::new(self.body.take().ok_or(E::Invariant)?),
            fee: ManuallyDrop::new(fee),
        });
        let p = unsafe { NonNull::new_unchecked(Box::into_raw(info)) };
        #[cfg(feature="native-reader-test-oracle")]
        unsafe{value(p)}.fee.observe_constructor(crate::native_response::NativeConstructorObservation::Bind{pointer:p.as_ptr() as usize,layout:Layout::new::<Info>()});

        let mut context = SourceContext {
            version: 0,
            info: p.as_ptr().cast(),
            retain: Some(retain),
            release: Some(release),
            description: None,
            equal: None,
            hash: None,
            schedule: None,
            cancel: None,
            perform: Some(perform),
        };
        // Apple documents Core Foundation run-loop functions as callable from
        // any thread. No NSRunLoop/WK method is called here. Add/signal/wake only
        // this one version-0 source on the already existing main run loop.
        let made = objc2::exception::catch(AssertUnwindSafe(|| unsafe {
            let source = CFRunLoopSourceCreate(kCFAllocatorSystemDefault, 0, &mut context);
            if source.is_null() {
                return source;
            }
            value(p).source.store(source.cast_mut(), Ordering::Release);
            CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
            CFRunLoopSourceSignal(source);
            CFRunLoopWakeUp(CFRunLoopGetMain());
            source
        }));
        match made {
            Ok(source) if !source.is_null() => Ok(ReaderTestSignal { source, info: p }),
            _ => {
                poison(p);
                Err(E::Invariant)
            }
        }
    }
}
/// One source/one event rendezvous, held by the SAME existing Job watch, never
/// by the Core controller whose affine event it carries (avoids a cycle).
/// Its native context/borrowed source handle creates no separate queue/pool.
pub struct ReaderTestSignal {
    source: Cf,
    info: NonNull<Info>,
}
// SAFETY: cross-thread methods only signal/release a thread-safe CF source and
// atomics. Actual native Webview/root wrappers are touched/released only in its
// main-runloop callback, and unknown callback loss retains the whole real Info.
unsafe impl Send for ReaderTestSignal {}
impl ReaderTestSignal {
    pub fn new<T: ReaderTestMetadataOwner, P: NativeResponsePayer>(
        binding: ReaderTestBinding,
        owner: T,
        payer: P,
    ) -> Result<Self, E> {
        if MainThreadMarker::new().is_none() {
            let _ = std::panic::catch_unwind(AssertUnwindSafe(|| payer.poison_original()));
            mem::forget(binding);
            mem::forget(owner);
            mem::forget(payer);
            return Err(E::Closed);
        }
        Self::new_from_bound(binding, owner, payer)
    }
    /// Uses ONLY an opaque binding minted earlier on the actual authorized UI
    /// input. The existing background watch may construct its paid CF source;
    /// it neither touches WK nor queues work through Tao/pending_scripts.
    /// The selected source must adopt every existing Channel owner before this
    /// first native use using this same genuine original event payer.
    pub fn new_from_bound<T: ReaderTestMetadataOwner, P: NativeResponsePayer>(
        binding: ReaderTestBinding,
        owner: T,
        payer: P,
    ) -> Result<Self, E> {
        Pending {
            binding: Some(binding),
            owner: Some(owner),
            payer: Some(payer),
            script: None,
            script_fee: None,
            body: None,
        }
        .construct()
    }
    /// Observe only; this is neither delivery/release nor native account-zero.
    #[cfg(test)]
    pub fn test_controlled_identities(&self) -> [(usize, Layout); 4] {
        let v = unsafe { value(self.info) };
        let bodies = v.body.test_backing_identities();
        [
            (self.info.as_ptr() as usize, Layout::new::<Info>()),
            (v.script_base as usize, v.script_layout),
            bodies[0],
            bodies[1],
        ]
    }
    pub fn was_performed(&self) -> bool {
        unsafe { value(self.info) }
            .performed
            .load(Ordering::Acquire)
    }
}
impl Drop for ReaderTestSignal {
    fn drop(&mut self) {
        if std::thread::panicking() {
            poison(self.info);
            return;
        }
        let v = unsafe { value(self.info) };
        if !v.performed.load(Ordering::Acquire) {
            v.canceled.store(true, Ordering::Release);
            // The already-added source owns native custody through a real UI
            // callback even if this watch ends before perform. No UI wrapper is
            // dropped from this arbitrary background thread.
            if objc2::exception::catch(AssertUnwindSafe(|| unsafe {
                CFRunLoopSourceSignal(self.source);
                CFRunLoopWakeUp(CFRunLoopGetMain());
            }))
            .is_err()
            {
                poison(self.info);
                return;
            }
        }
        if objc2::exception::catch(AssertUnwindSafe(|| unsafe { CFRelease(self.source) })).is_err()
        {
            poison(self.info);
            return;
        }
        release_info(self.info);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Owner(ReaderTestMetadata);
    impl ReaderTestMetadataOwner for Owner {
        fn metadata(&self) -> ReaderTestMetadata {
            self.0
        }
        fn wake_existing_watch(&self) {}
    }
    fn metadata() -> ReaderTestMetadata {
        ReaderTestMetadata {
            job: [b'z'; 96],
            job_len: 96,
            correlation: [[255; 32]; 12],
            connection_revision: [255; 8],
            phase: ReaderTestPhase::BeforeFinal,
            bootstrap_digest: [255; 32],
            supply_nonce: [255; 32],
            barrier_nonce: [255; 32],
            range_ordinal: [255; 8],
            event_ordinal: [255; 8],
            hold_deadline_ns: [255; 8],
        }
    }
    #[test]
    fn finite_control_metadata_worst_case_fits_without_generic_json_or_js_input() {
        let m = metadata();
        let mut s = Script {
            units: [0; UNITS],
            len: 0,
            owner: ManuallyDrop::new(Owner(m)),
        };
        s.encode(u32::MAX, usize::MAX, m).unwrap();
        assert!(s.len < UNITS);
        let text = String::from_utf16(&s.units[..s.len]).unwrap();
        assert!(text.starts_with("window.__TAURI_INTERNALS__.runCallback(4294967295,{ message: {\"kind\":\"readerTestReached\""));
        assert!(text.contains("\"rangeOrdinal\":[255,255,255,255,255,255,255,255]"));
        assert!(text.ends_with(" })"));
        let _owner = unsafe { ManuallyDrop::take(&mut s.owner) };
    }
    #[test]
    fn source_job_id_grammar_refuses_script_injection_and_oversized_input() {
        for bad in [b'\"', b'\\', b'\n', 0, 255] {
            let mut m = metadata();
            m.job[0] = bad;
            let mut s = Script {
                units: [0; UNITS],
                len: 0,
                owner: ManuallyDrop::new(Owner(m)),
            };
            assert_eq!(s.encode(1, 0, m), Err(E::Invariant));
            let _owner = unsafe { ManuallyDrop::take(&mut s.owner) };
        }
        let mut m = metadata();
        m.job_len = 97;
        let mut s = Script {
            units: [0; UNITS],
            len: 0,
            owner: ManuallyDrop::new(Owner(m)),
        };
        assert_eq!(s.encode(1, 0, m), Err(E::Capacity));
        let _owner = unsafe { ManuallyDrop::take(&mut s.owner) };
    }
}

/// A true affine Reached carried by the existing Channel Source's one event
/// slot. This owns no Source, Channel, End, callback, payer or ControlArc apart
/// from the actual event's original delivery guard inside its immutable body.
pub struct PreparedSameSourceReached {
    allocator: Allocator,
    job: [u8; 96],
    job_len: usize,
    script: *const u16,
    len: usize,
}
// SAFETY: construction and evaluation are on UI. The only cross-thread action
// is Drop of the thread-safe CF allocator/context; no WK/string handle leaves
// perform and the sealed immutable body contains only Send+Sync owners.
unsafe impl Send for PreparedSameSourceReached {}
unsafe impl Sync for PreparedSameSourceReached {}
impl PreparedSameSourceReached {
    pub fn prepare<T:ReaderTestMetadataOwner,P:NativeResponsePayer>(
        callback:u32,index:usize,owner:T,payer:P,
    )->Result<Self,E>{
        if MainThreadMarker::new().is_none(){return Err(E::Closed);}
        // Actual constructor stack/control copies are a separate simultaneous
        // original-event obligation, paid before metadata/formatter copies.
        let work=payer.reserve(Layout::new::<(ReaderTestMetadata,Self)>(),0)?;
        let metadata=owner.metadata();
        let fee=payer.reserve(Layout::new::<Script<T>>(),UNITS*2)?;
        #[cfg(feature="native-reader-test-oracle")]
        fee.observe_constructor(crate::native_response::NativeConstructorObservation::Begin{layout:Layout::new::<Script<T>>()});
        let mut uninitialized=Box::<Script<T>>::new_uninit();let raw=uninitialized.as_mut_ptr();
        unsafe{ptr::addr_of_mut!((*raw).units).write_bytes(0,1);ptr::addr_of_mut!((*raw).len).write(0);ptr::addr_of_mut!((*raw).owner).write(ManuallyDrop::new(owner));}
        let script=unsafe{uninitialized.assume_init()};
        #[cfg(feature="native-reader-test-oracle")]
        fee.observe_constructor(crate::native_response::NativeConstructorObservation::Bind{pointer:ptr::from_ref(&*script) as usize,layout:Layout::new::<Script<T>>()});
        // ScriptOwner has complete custody even if the bounded formatter refuses.
        let mut script_owner=ScriptOwner{script:Some(script),fee:ManuallyDrop::new(fee)};
        let script=script_owner.script.as_mut().ok_or(E::Invariant)?;
        script.encode(callback,index,metadata)?;
        let units=script.units.as_ptr();let len=script.len;
        let body=NativeOwnedResponseBody::new(script_owner,payer).map_err(|(error,_owner,_payer)|error)?;
        // All controllable Info/erasure storage is prepaid here. This consumes
        // the unique payer BEFORE any native/string alias can see the body.
        let allocator=Allocator::new_sealed(body).map_err(|(error,body)|{body.retain_unqualified();error})?;
        let result=Self{allocator,job:metadata.job,job_len:usize::from(metadata.job_len),script:units,len};
        drop(work);Ok(result)
    }
    pub(crate) fn job(&self)->Result<&str,E>{std::str::from_utf8(&self.job[..self.job_len]).map_err(|_|E::Invariant)}
    pub(crate) fn perform(&self,binding:&ReaderTestBinding,lease:&mut crate::native_reader_test_channel::ReaderTestIndexLease)->Result<(),E>{
        if MainThreadMarker::new().is_none()||!binding.live(){lease.refuse_before_eval().map_err(|_|E::Invariant)?;return Err(E::Closed);}
        let units=unsafe{std::slice::from_raw_parts(self.script,self.len)};
        let (text,same)=unsafe{self.allocator.string_external_utf16(units)}?;
        if !same{return Err(E::Invariant);}
        if !binding.live(){lease.refuse_before_eval().map_err(|_|E::Invariant)?;drop(text);return Err(E::Closed);}
        let commit=lease.commit_for_eval().map_err(|_|E::Invariant)?;
        binding.evaluate_control(&text)?;commit.complete();drop(text);Ok(())
    }
}
