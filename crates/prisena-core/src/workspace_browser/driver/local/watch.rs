//! Minimal CoreServices FSEvents FFI. No dependency or application activation.

use std::collections::VecDeque;
use std::ffi::{c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::ptr;
use std::sync::atomic::AtomicU64;

use tokio::sync::Notify;

use super::*;

const MUST_SCAN: u32 = 0x1;
const USER_DROPPED: u32 = 0x2;
const KERNEL_DROPPED: u32 = 0x4;
const IDS_WRAPPED: u32 = 0x8;
const HISTORY_DONE: u32 = 0x10;
const ROOT_CHANGED: u32 = 0x20;
const UNMOUNT: u32 = 0x80;
const WATCH_ROOT: u32 = 0x4;
const FILE_EVENTS: u32 = 0x10;
const SINCE_NOW: u64 = u64::MAX;

type NativeRef = *mut c_void;
type Callback =
    unsafe extern "C" fn(NativeRef, *mut c_void, usize, *mut c_void, *const u32, *const u64);

#[repr(C)]
struct StreamContext {
    version: isize,
    info: *mut c_void,
    retain: Option<unsafe extern "C" fn(*const c_void) -> *const c_void>,
    release: Option<unsafe extern "C" fn(*const c_void)>,
    copy_description: Option<unsafe extern "C" fn(*const c_void) -> NativeRef>,
}

#[repr(C)]
struct ArrayCallbacks {
    version: isize,
    retain: Option<unsafe extern "C" fn(NativeRef, *const c_void) -> *const c_void>,
    release: Option<unsafe extern "C" fn(NativeRef, *const c_void)>,
    copy_description: Option<unsafe extern "C" fn(*const c_void) -> NativeRef>,
    equal: Option<unsafe extern "C" fn(*const c_void, *const c_void) -> u8>,
}

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn FSEventStreamCreate(
        allocator: NativeRef,
        callback: Callback,
        context: *mut StreamContext,
        paths: NativeRef,
        since: u64,
        latency: f64,
        flags: u32,
    ) -> NativeRef;
    fn FSEventStreamSetDispatchQueue(stream: NativeRef, queue: NativeRef);
    fn FSEventStreamStart(stream: NativeRef) -> u8;
    fn FSEventStreamFlushAsync(stream: NativeRef) -> u64;
    fn FSEventStreamFlushSync(stream: NativeRef);
    fn FSEventStreamStop(stream: NativeRef);
    fn FSEventStreamInvalidate(stream: NativeRef);
    fn FSEventStreamRelease(stream: NativeRef);
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeArrayCallBacks: ArrayCallbacks;
    fn CFStringCreateWithBytes(
        allocator: NativeRef,
        bytes: *const u8,
        len: isize,
        encoding: u32,
        external: u8,
    ) -> NativeRef;
    fn CFArrayCreate(
        allocator: NativeRef,
        values: *const NativeRef,
        count: isize,
        callbacks: *const ArrayCallbacks,
    ) -> NativeRef;
    fn CFRelease(value: NativeRef);
}
unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attributes: NativeRef) -> NativeRef;
    fn dispatch_sync_f(
        queue: NativeRef,
        context: *mut c_void,
        work: unsafe extern "C" fn(*mut c_void),
    );
    fn dispatch_release(value: NativeRef);
}

struct RawHint {
    relative: Vec<u8>,
    reason: InvalidationReason,
    event: u64,
}

struct Queue {
    hints: VecDeque<RawHint>,
    bytes: usize,
    root_dirty: Option<InvalidationReason>,
    event: u64,
    flushes: VecDeque<FlushId>,
    outstanding: usize,
    limits: Option<ChangeHintLimits>,
    payment: Option<Arc<Payment>>,
}

struct Shared {
    stop: LocalStop,
    queue: Mutex<Queue>,
    notify: Notify,
    application_wake: Mutex<Option<Arc<Notify>>>,
    /// FSEventStreamCreate/Start attempts for this watch.
    #[cfg(test)]
    native_starts: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    start_result: Mutex<Option<Result<(), BrowserErrorCode>>>,
}

#[derive(Clone)]
pub(crate) struct LocalHintControl {
    shared: Arc<Shared>,
}

impl LocalHintControl {
    /// Exercise startup/teardown ownership without a synchronous fseventsd IPC.
    /// Native watcher tests leave this unset.
    #[cfg(test)]
    pub(crate) fn test_start_result(&self, result: Result<(), BrowserErrorCode>) {
        *self.shared.start_result.lock().unwrap() = Some(result);
    }
    #[cfg(test)]
    pub(super) fn running(&self) -> bool {
        self.shared.stop.reason().is_none()
    }
    #[cfg(test)]
    pub(crate) fn test_native_starts(&self) -> usize {
        self.shared.native_starts.load(Ordering::Acquire)
    }
    pub(super) fn shared_operation(&self) -> OperationId {
        self.shared.stop.operation
    }
    pub(super) fn wake_application(&self, wake: Arc<Notify>) {
        *self
            .shared
            .application_wake
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(wake);
    }

    pub(super) fn invalidate(&self, reason: InvalidationReason) {
        coalesce(
            &mut self.shared.queue.lock().unwrap_or_else(|p| p.into_inner()),
            reason,
        );
        self.shared.notify.notify_one();
    }
}

impl StopHandle for LocalHintControl {
    fn request_stop(&self, reason: StopReason) {
        self.shared.stop.request_stop(reason);
        self.shared.notify.notify_one();
    }
}
impl ChangeHintControl for LocalHintControl {
    fn request_flush(&self, id: FlushId) -> Result<(), BrowserFailure> {
        self.shared.stop.check()?;
        let mut queue = self.shared.queue.lock().unwrap_or_else(|p| p.into_inner());
        // Before startup allow one control request; subscribe validates the
        // actual frozen capacity before opening the stream.
        let limit = queue.limits.map_or(1, |l| l.pending_flushes);
        if queue.outstanding >= limit {
            return Err(budget::capacity());
        }
        queue.outstanding += 1;
        queue.flushes.push_back(id);
        self.shared.notify.notify_one();
        Ok(())
    }
}

struct CallbackContext {
    shared: Arc<Shared>,
    root: Vec<u8>,
    bounds: SubtreeHintBounds,
}

struct Stream {
    stream: NativeRef,
    dispatch: NativeRef,
    context: *mut CallbackContext,
    started: bool,
    _payment: Arc<Payment>,
    _active: ActiveWatch,
    #[cfg(test)]
    scripted: bool,
}

struct ActiveWatch(Arc<AtomicBool>);
impl Drop for ActiveWatch {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn clear_queue(control: &LocalHintControl) {
    control.request_stop(StopReason::OwnerReleased);
    let mut queue = control
        .shared
        .queue
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    queue.hints = VecDeque::new();
    queue.flushes = VecDeque::new();
    queue.root_dirty = None;
    queue.bytes = 0;
    queue.outstanding = 0;
    queue.payment = None;
}

// SAFETY: Stream has one owner; control never accesses native pointers. Calls
// are sequential on blocking workers, callbacks access only locked Shared.
unsafe impl Send for Stream {}

impl Stream {
    fn start(
        context: CallbackContext,
        payment: Arc<Payment>,
        active: ActiveWatch,
        latency: std::time::Duration,
    ) -> Result<Self, BrowserFailure> {
        #[cfg(test)]
        {
            let result = context.shared.start_result.lock().unwrap().take();
            if let Some(result) = result {
                result.map_err(fail)?;
                return Ok(Self {
                    stream: ptr::null_mut(),
                    dispatch: ptr::null_mut(),
                    context: Box::into_raw(Box::new(context)),
                    started: true,
                    _payment: payment,
                    _active: active,
                    scripted: true,
                });
            }
        }
        #[cfg(test)]
        context.shared.native_starts.fetch_add(1, Ordering::AcqRel);
        let context = Box::new(context);
        // SAFETY: bounded root bytes are live through CF string construction.
        let string = unsafe {
            CFStringCreateWithBytes(
                ptr::null_mut(),
                context.root.as_ptr(),
                context.root.len() as isize,
                0x08000100,
                0,
            )
        };
        if string.is_null() {
            return Err(fail(BrowserErrorCode::UnsupportedPath));
        }
        // SAFETY: CF callbacks retain every string for as long as this array
        // (including any stream-held alias) exists, not only during Create.
        let array = unsafe { CFArrayCreate(ptr::null_mut(), &string, 1, &kCFTypeArrayCallBacks) };
        if array.is_null() {
            // SAFETY: balances the one CF create above.
            unsafe { CFRelease(string) };
            return Err(budget::capacity());
        }
        let context = Box::into_raw(context);
        let mut ctx = StreamContext {
            version: 0,
            info: context.cast(),
            retain: None,
            release: None,
            copy_description: None,
        };
        // SAFETY: immutable CF paths and stable boxed context; no CF ownership
        // callbacks. Context survives stop, invalidate and the dispatch fence.
        let stream = unsafe {
            FSEventStreamCreate(
                ptr::null_mut(),
                callback,
                &mut ctx,
                array,
                SINCE_NOW,
                latency.as_secs_f64(),
                WATCH_ROOT | FILE_EVENTS,
            )
        };
        // SAFETY: stream creation copied/retained its path strings.
        unsafe {
            CFRelease(array);
            CFRelease(string);
        }
        if stream.is_null() {
            // SAFETY: Create failed, so no callback can own/use the raw box.
            unsafe {
                drop(Box::from_raw(context));
            }
            return Err(fail(BrowserErrorCode::EndpointUnavailable));
        }
        // SAFETY: NUL-terminated label, null attributes create a serial queue.
        let dispatch = unsafe {
            dispatch_queue_create(c"org.prisena.browser.local".as_ptr(), ptr::null_mut())
        };
        if dispatch.is_null() {
            // SAFETY: not yet scheduled, so release without invalidate.
            unsafe {
                FSEventStreamRelease(stream);
                drop(Box::from_raw(context));
            }
            return Err(budget::capacity());
        }
        let mut owned = Self {
            stream,
            dispatch,
            context,
            started: false,
            _payment: payment,
            _active: active,
            #[cfg(test)]
            scripted: false,
        };
        // SAFETY: valid unscheduled stream and independently retained queue.
        unsafe {
            FSEventStreamSetDispatchQueue(stream, dispatch);
        }
        // SinceNow has no HistoryDone; true is the only startup success gate.
        // SAFETY: stream is scheduled on a live dispatch queue.
        owned.started = unsafe { FSEventStreamStart(stream) } != 0;
        if !owned.started {
            return Err(fail(BrowserErrorCode::EndpointUnavailable));
        }
        Ok(owned)
    }

    fn flush(&self) {
        #[cfg(test)]
        if self.scripted {
            return;
        }
        // SAFETY: only called on a started stream, outside its callback queue.
        // Async requests the flush; Sync supplies a finite API completion even
        // when Async returns zero/no event arrives. This is not a barrier for
        // an earlier filesystem write: its kernel event may not be queued yet.
        unsafe {
            let _ = FSEventStreamFlushAsync(self.stream);
            FSEventStreamFlushSync(self.stream);
        }
    }
}

unsafe extern "C" fn fence(_: *mut c_void) {}

impl Drop for Stream {
    fn drop(&mut self) {
        #[cfg(test)]
        if self.scripted {
            // SAFETY: the scripted stream owns this box and has no callbacks.
            unsafe { drop(Box::from_raw(self.context)) };
            return;
        }
        // SAFETY: no concurrent native control calls, and never on dispatch.
        // Invalidate unschedules; the serial fence drains queued callbacks
        // before releasing their context. Payment outlives this entire body.
        unsafe {
            if self.started {
                FSEventStreamStop(self.stream);
            }
            FSEventStreamInvalidate(self.stream);
            dispatch_sync_f(self.dispatch, ptr::null_mut(), fence);
            FSEventStreamRelease(self.stream);
            dispatch_release(self.dispatch);
            drop(Box::from_raw(self.context));
        }
    }
}

unsafe extern "C" fn callback(
    _: NativeRef,
    info: *mut c_void,
    count: usize,
    paths: *mut c_void,
    flags: *const u32,
    ids: *const u64,
) {
    if info.is_null() {
        return;
    }
    // SAFETY: Stream holds this box until callbacks are fenced after invalidate.
    let context = unsafe { &*info.cast::<CallbackContext>() };
    // No panic may unwind into CoreServices, including future callback edits.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if count == 0 || paths.is_null() || flags.is_null() || ids.is_null() {
            return;
        }
        let mut queue = context
            .shared
            .queue
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let Some(limits) = queue.limits else {
            return;
        };
        if count > limits.batch.count {
            // Too many paths to keep, but every record's flags and id still
            // count: a RootChanged or IdsWrapped in this batch must survive as
            // itself and move the watermark. Only path hints are dropped.
            for index in 0..count {
                // SAFETY: CoreServices supplies count parallel flag/id
                // records; paths are not read on this branch.
                let (flags, id) = unsafe { (*flags.add(index), *ids.add(index)) };
                if flags & HISTORY_DONE != 0 {
                    continue;
                }
                let reason = event_reason(flags, id, queue.event);
                if flags & IDS_WRAPPED != 0
                    || (reason == InvalidationReason::CheckpointExpired && id != 0)
                {
                    queue.event = id;
                } else if id != 0 {
                    queue.event = queue.event.max(id);
                }
                if reason != InvalidationReason::Changed {
                    coalesce(&mut queue, reason);
                }
            }
            coalesce(&mut queue, InvalidationReason::Overflow);
        } else {
            for index in 0..count {
                // SAFETY: CoreServices supplies count parallel records; no
                // references to these callback-owned buffers escape this call.
                let (flags, id, path) = unsafe {
                    (
                        *flags.add(index),
                        *ids.add(index),
                        *paths.cast::<*const u8>().add(index),
                    )
                };
                if flags & HISTORY_DONE != 0 {
                    continue;
                }
                let reason = event_reason(flags, id, queue.event);
                if flags & IDS_WRAPPED != 0
                    || (reason == InvalidationReason::CheckpointExpired && id != 0)
                {
                    queue.event = id;
                } else if id != 0 {
                    queue.event = queue.event.max(id);
                }
                if reason != InvalidationReason::Changed {
                    coalesce(&mut queue, reason);
                    continue;
                }
                if queue.root_dirty.is_some() {
                    continue;
                }
                let max = context
                    .root
                    .len()
                    .saturating_add(1)
                    .saturating_add(context.bounds.max_relative_path_bytes);
                // SAFETY: FSEvents gives a NUL-terminated path. Read one byte
                // at a time and stop at NUL or the already-funded path bound.
                let path = unsafe { bounded_path(path, max) };
                let relative = path.and_then(|path| relative_hint_path(&context.root, path));
                let Some(relative) = relative else {
                    coalesce(&mut queue, InvalidationReason::Overflow);
                    continue;
                };
                if relative
                    .split(|b| *b == b'/')
                    .filter(|s| !s.is_empty())
                    .count()
                    > context.bounds.max_depth
                    || relative
                        .split(|b| *b == b'/')
                        .any(|s| matches!(s, b"." | b".."))
                {
                    coalesce(&mut queue, InvalidationReason::Overflow);
                    continue;
                }
                if let Some(existing) = queue
                    .hints
                    .iter_mut()
                    .find(|hint| hint.relative == relative)
                {
                    existing.event = id;
                    continue;
                }
                let bytes = relative.len() + std::mem::size_of::<RawHint>();
                if queue.hints.len() >= limits.batch.count
                    || queue.bytes.saturating_add(bytes) > limits.batch.bytes
                {
                    coalesce(&mut queue, InvalidationReason::Overflow);
                    continue;
                }
                queue.bytes += bytes;
                queue.hints.push_back(RawHint {
                    relative: relative.to_vec(),
                    reason,
                    event: id,
                });
            }
        }
    }));
    if result.is_err() {
        let mut queue = context
            .shared
            .queue
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        coalesce(&mut queue, InvalidationReason::Overflow);
    }
    context.shared.notify.notify_one();
    if let Some(wake) = &*context
        .shared
        .application_wake
        .lock()
        .unwrap_or_else(|p| p.into_inner())
    {
        wake.notify_one();
    }
}

unsafe fn bounded_path<'a>(path: *const u8, max: usize) -> Option<&'a [u8]> {
    if path.is_null() {
        return None;
    }
    for length in 0..=max {
        // SAFETY: caller supplies a C string; only touch its prefix through NUL.
        if unsafe { *path.add(length) } == 0 {
            // SAFETY: that many initialized bytes precede the observed NUL.
            return Some(unsafe { std::slice::from_raw_parts(path, length) });
        }
    }
    None
}

fn event_reason(flags: u32, id: u64, previous: u64) -> InvalidationReason {
    if flags & (ROOT_CHANGED | UNMOUNT) != 0 {
        InvalidationReason::RootChanged
    } else if flags & IDS_WRAPPED != 0 {
        InvalidationReason::CheckpointExpired
    } else if flags & (MUST_SCAN | USER_DROPPED | KERNEL_DROPPED) != 0 {
        InvalidationReason::Overflow
    } else if id == 0 || id < previous {
        InvalidationReason::CheckpointExpired
    } else {
        InvalidationReason::Changed
    }
}

fn relative_hint_path<'a>(root: &[u8], path: &'a [u8]) -> Option<&'a [u8]> {
    // Component boundaries handle '/' and trailing separators without treating
    // '/root-other' as a child of '/root'. No Unicode/case normalization.
    path_from_bytes(path)
        .strip_prefix(path_from_bytes(root))
        .ok()
        .map(|relative| relative.as_os_str().as_bytes())
}

fn coalesce(queue: &mut Queue, reason: InvalidationReason) {
    queue.hints.clear();
    queue.bytes = 0;
    let rank = |reason| match reason {
        InvalidationReason::RootChanged => 5,
        InvalidationReason::CheckpointExpired => 4,
        InvalidationReason::WatchUnavailable | InvalidationReason::Wake => 3,
        InvalidationReason::Overflow => 2,
        InvalidationReason::Changed => 1,
    };
    if queue
        .root_dirty
        .is_none_or(|previous| rank(reason) > rank(previous))
    {
        queue.root_dirty = Some(reason);
    }
}

pub(crate) struct LocalHintSubscription {
    stream: Option<Stream>,
    control: LocalHintControl,
    request: ChangeHintRequest,
    incarnation: u64,
    directory: Arc<BoundDirectory>,
    budget: Arc<LocalBudget>,
    payment: Arc<Payment>,
    pending_completion: Option<(FlushId, SourceCheckpoint)>,
}

impl ChangeHintSource for LocalDriver {
    type Control = LocalHintControl;
    type Subscription = LocalHintSubscription;
    fn new_control(&self, watch: OperationId) -> LocalHintControl {
        LocalHintControl {
            shared: Arc::new(Shared {
                stop: self.new_stop_handle(watch),
                notify: Notify::new(),
                application_wake: Mutex::new(None),
                #[cfg(test)]
                native_starts: Default::default(),
                #[cfg(test)]
                start_result: Mutex::new(None),
                queue: Mutex::new(Queue {
                    hints: VecDeque::new(),
                    bytes: 0,
                    root_dirty: None,
                    event: 0,
                    flushes: VecDeque::new(),
                    outstanding: 0,
                    limits: None,
                    payment: None,
                }),
            }),
        }
    }

    async fn subscribe(
        &self,
        request: ChangeHintRequest,
        control: LocalHintControl,
    ) -> PreparationResult<LocalHintSubscription> {
        self.admit_hints(request, control)?.start().await
    }
}

/// An admitted watch: every Driver check, LocalBudget reservation and the
/// single-watch claim are already paid. It owns everything Stream::start
/// needs, so the blocking fseventsd IPC can run beside the first enumeration.
pub(crate) struct LocalHintStartup {
    context: CallbackContext,
    directory: Arc<BoundDirectory>,
    payment: Arc<Payment>,
    active: ActiveWatch,
    latency: std::time::Duration,
    clock: Arc<dyn BrowserClock>,
    budget: Arc<LocalBudget>,
    control: LocalHintControl,
    request: ChangeHintRequest,
    incarnation: u64,
}

impl LocalDriver {
    /// Synchronous admission under the caller's paid prepare: `subscribe` is
    /// exactly this followed by [`LocalHintStartup::start`].
    pub(super) fn admit_hints(
        &self,
        request: ChangeHintRequest,
        control: LocalHintControl,
    ) -> PreparationResult<LocalHintStartup> {
        let attempt = (|| {
            control.shared.stop.check()?;
            let (binding, bounds) = match &request.scope {
                ChangeHintScope::Directory { directory } => (
                    directory,
                    SubtreeHintBounds {
                        max_depth: self.limits.locator.depth,
                        max_relative_path_bytes: self.limits.locator.locator_bytes,
                        max_observed_directories: 1,
                    },
                ),
                ChangeHintScope::Subtree { root, bounds } => (root, *bounds),
            };
            let directory = self.lookup(binding)?;
            if request.watch != control.shared.stop.operation
                || request.capability_epoch != directory.traits.epoch
                || !directory.handle.volume().local
            {
                return Err(fail(BrowserErrorCode::UnsupportedPath));
            }
            if request.limits.batch.count == 0
                || request.limits.pending_flushes == 0
                || request.limits.batch.bytes < 1024 + binding.locator.len() + binding.root.0.len()
                || bounds.max_depth > self.limits.locator.depth
                || bounds.max_relative_path_bytes > self.limits.locator.locator_bytes
            {
                return Err(limit(BrowserLimitReason::ResourceCapacity));
            }
            if self.clock.now() >= request.startup_deadline {
                return Err(fail(BrowserErrorCode::OperationExpired));
            }
            let payment = self.budget.reserve(LiveResources {
                bytes: 4096 + self.limits.locator.locator_bytes as u64,
                tasks: 1,
                file_descriptors: 4,
                ..LiveResources::default()
            })?;
            let queue_bytes = request
                .limits
                .batch
                .bytes
                .checked_mul(3)
                .and_then(|v| {
                    request
                        .limits
                        .batch
                        .count
                        .checked_mul(128)
                        .and_then(|n| v.checked_add(n))
                })
                .and_then(|v| {
                    request
                        .limits
                        .pending_flushes
                        .checked_mul(16)
                        .and_then(|n| v.checked_add(n))
                })
                .and_then(|v| v.checked_add(4096))
                .ok_or_else(budget::capacity)?;
            let queue_payment = self.budget.reserve(LiveResources {
                bytes: queue_bytes as u64,
                ..LiveResources::default()
            })?;
            let root = directory.handle.path().as_os_str().as_bytes().to_vec();
            {
                let mut queue = control
                    .shared
                    .queue
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                if queue.limits.is_some() {
                    return Err(fail(BrowserErrorCode::Protocol));
                }
                queue.limits = Some(request.limits);
                queue.payment = Some(queue_payment);
                queue.hints.reserve(request.limits.batch.count);
                queue.flushes.reserve(request.limits.pending_flushes);
            }
            Ok((directory, bounds, root, payment))
        })();
        let (directory, bounds, root, payment) =
            attempt.map_err(|error| preparation_failure(request.watch, error))?;
        if self
            .watch_active
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            clear_queue(&control);
            return Err(preparation_failure(request.watch, budget::capacity()));
        }
        let active = ActiveWatch(Arc::clone(&self.watch_active));
        static INCARNATION: AtomicU64 = AtomicU64::new(0);
        let incarnation = match INCARNATION
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |v| v.checked_add(1))
        {
            Ok(value) => value + 1,
            Err(_) => {
                clear_queue(&control);
                return Err(preparation_failure(
                    request.watch,
                    fail(BrowserErrorCode::Limit),
                ));
            }
        };
        Ok(LocalHintStartup {
            context: CallbackContext {
                shared: Arc::clone(&control.shared),
                root,
                bounds,
            },
            directory,
            payment,
            active,
            latency: self.limits.watch_latency,
            clock: Arc::clone(&self.clock),
            budget: Arc::clone(&self.budget),
            control,
            request,
            incarnation,
        })
    }
}

/// The stop and startup-deadline fence on each side of FSEventStreamStart.
fn startup_fence(
    stop: &LocalStop,
    clock: &dyn BrowserClock,
    deadline: Tick,
) -> Result<(), BrowserFailure> {
    stop.check()?;
    if clock.now() >= deadline {
        return Err(fail(BrowserErrorCode::OperationExpired));
    }
    Ok(())
}

impl LocalHintStartup {
    /// FSEventStreamStart on a blocking worker, fenced on both sides by the
    /// same stop and startup deadline; every refusal clears the funded queue.
    /// The fence before Start refuses a watch whose owner released it, or
    /// whose deadline passed, while startup waited, so it never contacts
    /// fseventsd or holds its payment through that synchronous IPC. A stop
    /// that arrives during Start still waits for it and the stream teardown.
    pub(super) async fn start(self) -> PreparationResult<LocalHintSubscription> {
        let Self {
            context,
            directory,
            payment,
            active,
            latency,
            clock,
            budget,
            control,
            request,
            incarnation,
        } = self;
        let stream_payment = Arc::clone(&payment);
        let checked = Arc::clone(&directory);
        let fence_clock = Arc::clone(&clock);
        let deadline = request.startup_deadline;
        let stream_result = tokio::task::spawn_blocking(move || {
            startup_fence(&context.shared.stop, fence_clock.as_ref(), deadline)?;
            checked.validate()?;
            let stream = Stream::start(context, stream_payment, active, latency)?;
            checked.validate()?;
            Ok(stream)
        })
        .await
        .map_err(|_| fail(BrowserErrorCode::UnknownCause))
        .and_then(|result| result);
        let stream = match stream_result {
            Ok(stream) => stream,
            Err(error) => {
                clear_queue(&control);
                return Err(preparation_failure(request.watch, error));
            }
        };
        if let Err(error) = startup_fence(
            &control.shared.stop,
            clock.as_ref(),
            request.startup_deadline,
        ) {
            let _ = tokio::task::spawn_blocking(move || drop(stream)).await;
            clear_queue(&control);
            return Err(preparation_failure(request.watch, error));
        }
        Ok(LocalHintSubscription {
            stream: Some(stream),
            control,
            request,
            incarnation,
            directory,
            budget,
            payment,
            pending_completion: None,
        })
    }
}

impl LocalHintSubscription {
    fn checkpoint(&self, event_id: u64) -> SourceCheckpoint {
        SourceCheckpoint::Fsevents {
            stream_incarnation: self.incarnation,
            event_id,
        }
    }

    fn take_batch(&self) -> Result<Option<ChangeHintBatch>, BrowserFailure> {
        let mut queue = self
            .control
            .shared
            .queue
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if queue.root_dirty.is_none() && queue.hints.is_empty() {
            return Ok(None);
        }
        // Result ownership is separate from callback queue ownership; new events
        // can enter the next bounded batch while the core holds this one.
        let payment = self.budget.reserve(LiveResources {
            bytes: self.request.limits.batch.bytes as u64,
            ..LiveResources::default()
        })?;
        // The entire frozen dirty set must fit one funded batch. If projection
        // overhead will not fit, replace it with one root invalidation first.
        let estimated = queue.hints.iter().try_fold(0usize, |bytes, hint| {
            bytes
                .checked_add(
                    512 + self.directory.binding.locator.len()
                        + self.directory.binding.root.0.len(),
                )?
                .checked_add(hint.relative.len().checked_mul(32)?)
        });
        if estimated.is_none_or(|bytes| bytes > self.request.limits.batch.bytes) {
            coalesce(&mut queue, InvalidationReason::Overflow);
        }
        let mut hints = Vec::with_capacity(if queue.root_dirty.is_some() {
            1
        } else {
            queue.hints.len()
        });
        let mut bytes = 0usize;
        while hints.len() < self.request.limits.batch.count {
            let raw = if let Some(reason) = queue.root_dirty.take() {
                RawHint {
                    relative: Vec::new(),
                    reason,
                    event: queue.event,
                }
            } else if let Some(hint) = queue.hints.pop_front() {
                queue.bytes -= hint.relative.len() + std::mem::size_of::<RawHint>();
                hint
            } else {
                break;
            };
            let estimate = 512
                + self.directory.binding.locator.len()
                + self.directory.binding.root.0.len()
                + raw.relative.len() * 32;
            if bytes.saturating_add(estimate) > self.request.limits.batch.bytes {
                coalesce(&mut queue, InvalidationReason::Overflow);
                break;
            }
            bytes += estimate;
            let extent = if raw.reason == InvalidationReason::Changed {
                HintInvalidationExtent::Directory
            } else {
                HintInvalidationExtent::ObservedSubtree
            };
            let hint = match &self.request.scope {
                ChangeHintScope::Directory { directory } => {
                    ChangeHint::Directory(SourceInvalidation {
                        directory: directory.clone(),
                        scope: NativeScope::Directory,
                        extent,
                        reason: raw.reason,
                        checkpoint: self.checkpoint(raw.event),
                    })
                }
                ChangeHintScope::Subtree { root, bounds } => {
                    let names = raw
                        .relative
                        .split(|b| *b == b'/')
                        .filter(|s| !s.is_empty())
                        .map(|name| {
                            RawName::new(
                                name.to_vec(),
                                self.directory
                                    .binding
                                    .locator
                                    .len()
                                    .max(MAX_BROWSER_RAW_NAME_BYTES),
                            )
                            .map_err(fail)
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    ChangeHint::Subtree(SubtreeHint {
                        root: root.clone(),
                        relative_path: HintPath::new(names, *bounds)?,
                        extent,
                        reason: raw.reason,
                        checkpoint: self.checkpoint(raw.event),
                    })
                }
            };
            hints.push(hint);
        }
        Ok(Some(ChangeHintBatch {
            hints,
            ownership: Box::new(payment),
        }))
    }
}

impl ChangeHintSubscription for LocalHintSubscription {
    type Control = LocalHintControl;
    fn control(&self) -> LocalHintControl {
        self.control.clone()
    }
    async fn next(&mut self) -> ChangeHintStep {
        loop {
            if self.control.shared.stop.check().is_err() {
                return ChangeHintStep::Stopped;
            }
            // Prepare the notification future before checking queues; notify_one
            // also retains a permit, so callback/consumer races cannot lose wake.
            let shared = Arc::clone(&self.control.shared);
            let notified = shared.notify.notified();
            // A completed flush is delivered after its frozen batch; subsequent
            // floods do not starve it and cannot turn it into a source barrier.
            if let Some((id, receipt)) = self.pending_completion.take() {
                let mut queue = shared.queue.lock().unwrap_or_else(|p| p.into_inner());
                queue.outstanding -= 1;
                return ChangeHintStep::FlushCompleted { id, receipt };
            }
            let flush = shared
                .queue
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .flushes
                .pop_front();
            if let Some(id) = flush {
                let Some(stream) = self.stream.take() else {
                    return ChangeHintStep::Failed(fail(BrowserErrorCode::Protocol));
                };
                match tokio::task::spawn_blocking(move || {
                    stream.flush();
                    stream
                })
                .await
                {
                    Ok(stream) => self.stream = Some(stream),
                    Err(_) => return ChangeHintStep::Failed(fail(BrowserErrorCode::UnknownCause)),
                }
                let event = shared.queue.lock().unwrap_or_else(|p| p.into_inner()).event;
                self.pending_completion = Some((id, self.checkpoint(event)));
            }
            match self.take_batch() {
                Ok(Some(batch)) => return ChangeHintStep::Batch(batch),
                Err(error) => return ChangeHintStep::Failed(error),
                Ok(None) if self.pending_completion.is_some() => continue,
                Ok(None) => notified.await,
            }
        }
    }
    async fn finish(mut self) -> Settlement {
        self.control.request_stop(StopReason::OwnerReleased);
        if let Some(stream) = self.stream.take() {
            let _ = tokio::task::spawn_blocking(move || drop(stream)).await;
        }
        clear_queue(&self.control);
        let operation = self.request.watch;
        drop(self.payment);
        Settlement {
            operation,
            facts: SettlementFacts {
                omissions: Default::default(),
                capability: None,
                enumeration: None,
                projection: ProjectionSettlement::Pending,
                resources: ResourceSettlement::Released,
                live: LiveResources::default(),
                cost: WorkCost {
                    cleanup_calls: 1,
                    ..WorkCost::default()
                },
            },
            remaining: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestContext(*mut CallbackContext);
    impl Drop for TestContext {
        fn drop(&mut self) {
            // SAFETY: tests invoke callbacks synchronously and own this raw box.
            unsafe {
                drop(Box::from_raw(self.0));
            }
        }
    }
    impl TestContext {
        fn emit_many(&self, events: &[(&[u8], u32, u64)]) {
            let paths: Vec<_> = events
                .iter()
                .map(|(path, _, _)| std::ffi::CString::new(*path).unwrap())
                .collect();
            let pointers: Vec<_> = paths.iter().map(|path| path.as_ptr()).collect();
            let flags: Vec<u32> = events.iter().map(|(_, flags, _)| *flags).collect();
            let ids: Vec<u64> = events.iter().map(|(_, _, id)| *id).collect();
            // SAFETY: parallel arrays of events.len() records; the context
            // and these buffers outlive this synchronous call.
            unsafe {
                callback(
                    ptr::null_mut(),
                    self.0.cast(),
                    events.len(),
                    pointers.as_ptr().cast_mut().cast(),
                    flags.as_ptr(),
                    ids.as_ptr(),
                );
            }
        }

        fn emit(&self, path: &[u8], flags: u32, id: u64) {
            let path = std::ffi::CString::new(path).unwrap();
            let paths = [path.as_ptr()];
            // SAFETY: one valid parallel event; context survives this call.
            unsafe {
                callback(
                    ptr::null_mut(),
                    self.0.cast(),
                    1,
                    paths.as_ptr().cast_mut().cast(),
                    &flags,
                    &id,
                );
            }
        }
    }
    fn context(root: &[u8]) -> (TestContext, Arc<Shared>) {
        let shared = Arc::new(Shared {
            stop: LocalStop {
                operation: OperationId(1),
                reason: Arc::new(AtomicU8::new(0)),
            },
            notify: Notify::new(),
            application_wake: Mutex::new(None),
            native_starts: Default::default(),
            start_result: Mutex::new(None),
            queue: Mutex::new(Queue {
                hints: VecDeque::new(),
                bytes: 0,
                root_dirty: None,
                event: 0,
                flushes: VecDeque::new(),
                outstanding: 0,
                limits: Some(ChangeHintLimits {
                    batch: CountAndBytes {
                        count: 2,
                        bytes: 1024,
                    },
                    pending_flushes: 1,
                }),
                payment: None,
            }),
        });
        let raw = Box::into_raw(Box::new(CallbackContext {
            shared: Arc::clone(&shared),
            root: root.to_vec(),
            bounds: SubtreeHintBounds {
                max_depth: 4,
                max_relative_path_bytes: 100,
                max_observed_directories: 2,
            },
        }));
        (TestContext(raw), shared)
    }

    #[test]
    fn root_binding_callback_keeps_changed_reason_and_exact_relative_path() {
        let temp = tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap();
        let root = RootHandle::open(temp.path()).unwrap();
        let directory = root.open_directory(Path::new("")).unwrap();
        assert_eq!(
            directory.path().as_os_str().as_bytes(),
            root.path().as_os_str().as_bytes()
        );
        let (context, shared) = context(directory.path().as_os_str().as_bytes());
        context.emit(
            directory.path().join("written").as_os_str().as_bytes(),
            0,
            1,
        );
        let queue = shared.queue.lock().unwrap();
        assert_eq!(queue.root_dirty, None);
        assert_eq!(queue.hints.len(), 1);
        assert_eq!(queue.hints[0].reason, InvalidationReason::Changed);
        assert_eq!(queue.hints[0].relative, b"written");
    }

    #[test]
    fn an_over_capacity_callback_keeps_control_flags_and_the_id_watermark() {
        let (context, shared) = context(b"/root");
        shared.queue.lock().unwrap().event = 99;
        // Three records exceed the two-hint batch: paths are dropped, but
        // RootChanged survives and IdsWrapped resets the watermark.
        context.emit_many(&[
            (b"/root/a", ROOT_CHANGED, 100),
            (b"/root/b", IDS_WRAPPED, 3),
            (b"/root/c", 0, 3),
        ]);
        {
            let mut queue = shared.queue.lock().unwrap();
            assert_eq!(queue.root_dirty, Some(InvalidationReason::RootChanged));
            assert_eq!(queue.event, 3);
            assert!(queue.hints.is_empty());
            queue.root_dirty = None;
        }
        // After the wrap a later ordinary id is a change, not an expired
        // checkpoint.
        context.emit(b"/root/d", 0, 4);
        let queue = shared.queue.lock().unwrap();
        assert_eq!(queue.root_dirty, None);
        assert_eq!(queue.hints.len(), 1);
        assert_eq!(queue.hints[0].reason, InvalidationReason::Changed);
    }

    #[test]
    fn hint_prefixes_match_components_without_changing_spelling() {
        assert_eq!(
            relative_hint_path(b"/", b"/child"),
            Some(b"child".as_slice())
        );
        assert_eq!(
            relative_hint_path(b"/root/", b"/root/child"),
            Some(b"child".as_slice())
        );
        assert_eq!(relative_hint_path(b"/root", b"/root-other/child"), None);
        assert_eq!(
            relative_hint_path(b"/root", b"/root/e\xcc\x81"),
            Some(b"e\xcc\x81".as_slice())
        );
    }

    #[test]
    fn gaps_are_explicit_and_dirty_storage_is_bounded() {
        assert_eq!(
            event_reason(ROOT_CHANGED, 0, 99),
            InvalidationReason::RootChanged
        );
        assert_eq!(
            event_reason(0, 98, 99),
            InvalidationReason::CheckpointExpired
        );
        assert_eq!(
            event_reason(KERNEL_DROPPED, 0, 99),
            InvalidationReason::Overflow
        );
        let (context, shared) = context(b"/test");
        for id in 1..1000 {
            context.emit(format!("/test/{id}").as_bytes(), 0, id);
        }
        let queue = shared.queue.lock().unwrap();
        assert_eq!(queue.root_dirty, Some(InvalidationReason::Overflow));
        assert!(queue.hints.is_empty());
        assert_eq!(queue.bytes, 0);
        assert_eq!(queue.event, 999);
    }

    #[test]
    fn wrapped_ids_restart_receipts_and_overflow_cannot_erase_checkpoint_loss() {
        let (context, shared) = context(b"/test");
        context.emit(b"/test/a", 0, 99);
        context.emit(b"/test", IDS_WRAPPED, 1);
        context.emit(b"/test", USER_DROPPED, 0);
        {
            let mut queue = shared.queue.lock().unwrap();
            assert_eq!(queue.event, 1);
            assert_eq!(
                queue.root_dirty,
                Some(InvalidationReason::CheckpointExpired)
            );
            queue.root_dirty = None; // consumer took the reset hint
        }
        context.emit(b"/test/b", 0, 2);
        let queue = shared.queue.lock().unwrap();
        assert_eq!(queue.event, 2);
        assert_eq!(queue.root_dirty, None);
        assert_eq!(queue.hints[0].relative, b"b");
    }

    #[test]
    fn fake_checkpoint_rollback_and_wake_keep_one_gap_without_stale_high_water() {
        let (context, shared) = context(b"/test");
        context.emit(b"/test/a", 0, 99);
        context.emit(b"/test/b", 0, 2);
        let control = LocalHintControl {
            shared: shared.clone(),
        };
        control.invalidate(InvalidationReason::Wake);
        {
            let mut queue = shared.queue.lock().unwrap();
            assert_eq!(queue.event, 2);
            assert_eq!(
                queue.root_dirty,
                Some(InvalidationReason::CheckpointExpired)
            );
            assert!(queue.hints.is_empty());
            queue.root_dirty = None;
        }
        context.emit(b"/test/c", 0, 3);
        let queue = shared.queue.lock().unwrap();
        assert_eq!(queue.event, 3);
        assert_eq!(queue.hints[0].reason, InvalidationReason::Changed);
    }
}
