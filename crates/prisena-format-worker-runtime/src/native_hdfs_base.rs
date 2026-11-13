//! Typed native factory roots, adopted by the Worker connection at startup.
//! Existing ordinary backing is checked before native use. New tracker and
//! control backing is prepaid by the same process base (ADR-0257/0266).
use crate::projection_memory::connection_base::NativeConnectionBaseLoan;
use crate::{HdfsAllocationLoan, HdfsExecutionError as Error, HdfsExecutionHandle};
use std::{
    alloc::Layout,
    mem::ManuallyDrop,
    ptr::NonNull,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicPtr, Ordering},
    },
};

const COMPONENTS: usize = 8;
#[derive(Clone, Copy)]
pub struct NativeHdfsBaseComponent {
    identity: usize,
    layout: Layout,
    initialize: unsafe fn(usize) -> Result<(), Error>,
}
/// Fixed source census; contains no allocator, account or qualification.
pub struct NativeHdfsBaseCensus {
    entries: [Option<NativeHdfsBaseComponent>; COMPONENTS],
}
impl NativeHdfsBaseCensus {
    fn new() -> Self {
        Self {
            entries: [None; COMPONENTS],
        }
    }
    pub fn eager_or_lazy_native_mutex<T>(&mut self, mutex: &Mutex<T>) -> Result<(), Error> {
        if !cfg!(all(
            target_os = "macos",
            target_arch = "aarch64",
            target_pointer_width = "64"
        )) {
            return Err(Error::Authority);
        }
        self.push(NativeHdfsBaseComponent {
            identity: mutex as *const Mutex<T> as usize,
            layout: Layout::new::<libc::pthread_mutex_t>(),
            initialize: initialize_mutex::<T>,
        })
    }
    fn push(&mut self, component: NativeHdfsBaseComponent) -> Result<(), Error> {
        if self
            .entries
            .iter()
            .flatten()
            .any(|old| old.identity == component.identity)
        {
            return Err(Error::Authority);
        }
        *self
            .entries
            .iter_mut()
            .find(|entry| entry.is_none())
            .ok_or(Error::Capacity)? = Some(component);
        Ok(())
    }
}
unsafe fn initialize_mutex<T>(identity: usize) -> Result<(), Error> {
    // The immutable fixed census was obtained from this live typed root. Every
    // actual lazy initialization attempt was prepaid before this callback.
    let mutex = unsafe { &*(identity as *const Mutex<T>) };
    #[cfg(test)]
    let _observe = tests::observe_mutex_allocations();
    drop(mutex.lock().map_err(|_| Error::Invariant)?);
    Ok(())
}
/// Implemented only by the actual source-enumerated native factory root. Other
/// independently allocated Arcs require their OWN typed owner and retirement.
/// Readonly quantities of the SAME source constructor. No source/current,
/// issuer, payment, memory or adoption permission is returned.
#[derive(Clone, Copy, Debug)]
pub struct NativeHdfsBaseSourceLayouts {
    pub retained: Layout,
    pub constructor_working: Layout,
}
pub trait NativeHdfsBaseRoot: Send + Sync + 'static {
    fn native_hdfs_source_layouts(&self) -> Result<NativeHdfsBaseSourceLayouts, Error> {
        let tracker = self.native_hdfs_tracker();
        if tracker
            .binding
            .is_none_or(|binding| binding.root != self as *const Self as *const () as usize)
        {
            return Err(Error::Authority);
        }
        let mut census = NativeHdfsBaseCensus::new();
        self.native_hdfs_components(&mut census)?;
        // The retained quote is literally the one adopt_with uses. The named
        // constructor's complete by-value controls overlap its first heap use.
        let mut working = Layout::new::<NativeHdfsBaseCensus>();
        for part in [
            Layout::new::<Registration>(),
            Layout::new::<Fee>(),
            Layout::new::<NativeHdfsBaseUse>(),
            Layout::new::<Option<NativeHdfsBaseRegistration>>(),
            Layout::new::<std::sync::MutexGuard<'static, State>>(),
        ] {
            working = working
                .extend(part)
                .map_err(|_| Error::Capacity)?
                .0
                .pad_to_align();
        }
        Ok(NativeHdfsBaseSourceLayouts {
            retained: tracker.quote(&census)?,
            constructor_working: working,
        })
    }

    fn native_hdfs_tracker(&self) -> &NativeHdfsBaseTracker;
    fn native_hdfs_tracker_mut(&mut self) -> &mut NativeHdfsBaseTracker;
    fn native_hdfs_components(&self, census: &mut NativeHdfsBaseCensus) -> Result<(), Error>;
    /// Initializes one exact typed root on the preexisting connection base.
    /// The capability is issued only during authenticated Worker startup.
    fn install_native_factory_base(
        &self,
        base: &NativeFactoryBase<'_>,
        role: &'static str,
    ) -> Result<(), Error> {
        let tracker = self.native_hdfs_tracker();
        if tracker
            .binding
            .is_none_or(|binding| binding.root != self as *const Self as *const () as usize)
        {
            return Err(Error::Authority);
        }
        let mut census = NativeHdfsBaseCensus::new();
        self.native_hdfs_components(&mut census)?;
        let layouts = self.native_hdfs_source_layouts()?;
        base.check_layouts(role, layouts)?;
        let _working = base.reserve(layouts.constructor_working)?;
        drop(tracker.adopt_with(Original::Process(base), census)?);
        Ok(())
    }
    fn adopt_current_projection_base(
        &self,
        current: &crate::RetainedProjectionContext,
    ) -> Result<NativeProjectionBaseUse, Error> {
        let tracker = self.native_hdfs_tracker();
        if tracker
            .binding
            .is_none_or(|binding| binding.root != self as *const Self as *const () as usize)
        {
            return Err(Error::Authority);
        }
        let mut census = NativeHdfsBaseCensus::new();
        self.native_hdfs_components(&mut census)?;
        tracker.adopt_projection(current, census)
    }

    fn adopt_current_native_base(
        &self,
        execution: &HdfsExecutionHandle,
    ) -> Result<NativeHdfsBaseUse, Error> {
        let tracker = self.native_hdfs_tracker();
        if tracker
            .binding
            .is_none_or(|binding| binding.root != self as *const Self as *const () as usize)
        {
            return Err(Error::Authority);
        }
        let mut census = NativeHdfsBaseCensus::new();
        self.native_hdfs_components(&mut census)?;
        tracker.adopt(execution, census)
    }
}
trait RootWatch: Send + Sync {
    fn destroy(self: Box<Self>);
}
struct Watch<T: NativeHdfsBaseRoot> {
    _weak: Weak<T>,
}
impl<T: NativeHdfsBaseRoot> RootWatch for Watch<T> {
    fn destroy(self: Box<Self>) {
        let value = *self;
        drop(value);
    }
}
/// Borrowed only while the authenticated startup debit is installed. A
/// caller-supplied layout or operation cannot construct this capability.
pub struct NativeFactoryBase<'a>(
    pub(crate) &'a crate::projection_memory::connection_base::NativeConnectionBaseLease,
);

impl NativeFactoryBase<'_> {
    fn check_layouts(&self, role: &str, layouts: NativeHdfsBaseSourceLayouts) -> Result<(), Error> {
        use prisena_format_plugin_contract::native_source_layouts as table;
        let family = match role {
            "outer" => "process.factory-outer",
            "adapter" => "process.factory-adapter",
            "admission" => "process.factory-admission",
            _ => return Err(Error::Authority),
        };
        for (kind, actual) in [
            ("retained", layouts.retained),
            ("working", layouts.constructor_working),
        ] {
            if !table::requested_layout(family, kind).is_ok_and(|row| row == Some(actual)) {
                return Err(Error::Authority);
            }
        }
        Ok(())
    }
    fn reserve(&self, layout: Layout) -> Result<NativeConnectionBaseLoan, Error> {
        use prisena_format_plugin_contract::connection_control_base::StructuralSubowner::Shared;
        // SAFETY: only the three source-checked roots call this closed family.
        unsafe { self.0.reserve_structural(Shared, layout) }.map_err(|_| Error::Capacity)
    }
}

#[expect(
    clippy::large_enum_variant,
    reason = "The independently quoted keeper holds the connection loan inline; boxing it adds another physical owner."
)]
enum FeePayment {
    Process(NativeConnectionBaseLoan),
    Hdfs(HdfsAllocationLoan),
    Projection(crate::RetainedProjectionPermit),
}
impl FeePayment {
    fn poison_original(&self) {
        match self {
            Self::Process(payment) => payment.poison_original(),
            Self::Hdfs(payment) => payment.poison_original(),
            Self::Projection(payment) => payment.poison_original(),
        }
    }
    fn matches(&self, original: &Original<'_>) -> bool {
        match (self, original) {
            (Self::Process(payment), Original::Process(base)) => {
                base.0.owns_factory_payment(payment)
            }
            (Self::Process(payment), Original::Hdfs(execution)) => {
                payment.matches_factory_epoch(execution)
            }
            (Self::Process(payment), Original::Projection(current)) => {
                current.uses_factory_ledger(payment)
            }
            (Self::Hdfs(payment), Original::Hdfs(execution)) => {
                payment.belongs_to_original(execution)
            }
            (Self::Projection(payment), Original::Projection(current)) => {
                current.issued_permit(payment)
            }
            _ => false,
        }
    }
}
enum Original<'a> {
    Process(&'a NativeFactoryBase<'a>),
    Hdfs(&'a HdfsExecutionHandle),
    Projection(&'a crate::RetainedProjectionContext),
}
impl Original<'_> {
    fn check(&self) -> Result<(), Error> {
        match self {
            Self::Process(_) => Ok(()),
            Self::Hdfs(execution) => execution.check_current(),
            Self::Projection(current) => current.checkpoint().map_err(|_| Error::Authority),
        }
    }
    fn poison(&self) {
        match self {
            Self::Process(base) => base.0.poison_original(),
            Self::Hdfs(execution) => execution.poison_account(),
            Self::Projection(current) => current.poison_original(),
        }
    }
    fn reserve(&self, layout: Layout) -> Result<FeePayment, Error> {
        match self {
            Self::Process(base) => base.reserve(layout).map(FeePayment::Process),
            Self::Hdfs(execution) => execution
                .reserve_output_backing(layout)
                .map(FeePayment::Hdfs),
            Self::Projection(current) => current
                .reserve(u64::try_from(layout.size()).map_err(|_| Error::Capacity)?)
                .map(FeePayment::Projection)
                .map_err(|_| Error::Capacity),
        }
    }
}
struct Fee {
    next: Option<Box<Fee>>,
    payment: FeePayment,
    ready: bool,
}

struct State {
    closed: bool,
    fees: Option<Box<Fee>>,
}
struct Registration {
    watch: Option<Box<dyn RootWatch>>,
    components: [Option<NativeHdfsBaseComponent>; COMPONENTS],
    root: usize,
    state: Mutex<State>,
}
impl Drop for Registration {
    fn drop(&mut self) {
        // Unknown root aliases/plain Drop never prove physical retirement.
        if let Some(fees) = self
            .state
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .fees
            .take()
        {
            std::mem::forget(fees);
        }
    }
}
#[derive(Clone, Copy)]
struct Binding {
    root: usize,
    root_layout: Layout,
    watch_layout: Layout,
    make_watch: unsafe fn(usize) -> Box<dyn RootWatch>,
}
/// Inline, allocation-free empty metadata in the actual ordinary root body.
/// It creates NO registry, mutex backend, Weak, Box or component Vec at startup.
pub struct NativeHdfsBaseTracker {
    binding: Option<Binding>,
    registration: AtomicPtr<Registration>,
}
impl Default for NativeHdfsBaseTracker {
    fn default() -> Self {
        Self {
            binding: None,
            registration: AtomicPtr::new(std::ptr::null_mut()),
        }
    }
}
fn arc_layout<T>() -> Result<Layout, Error> {
    Layout::new::<[usize; 2]>()
        .extend(Layout::new::<T>())
        .map(|(layout, _)| layout.pad_to_align())
        .map_err(|_| Error::Capacity)
}
unsafe fn make_watch<T: NativeHdfsBaseRoot>(root: usize) -> Box<dyn RootWatch> {
    // Binding came from this concrete factory's still-live Arc<T>. The borrowed
    // native tracker resides in T, so an owned strong root exists during use.
    let root = ManuallyDrop::new(unsafe { Arc::from_raw(root as *const T) });
    Box::new(Watch {
        _weak: Arc::downgrade(&root),
    })
}
impl NativeHdfsBaseTracker {
    fn quote(&self, census: &NativeHdfsBaseCensus) -> Result<Layout, Error> {
        let binding = self.binding.ok_or(Error::Authority)?;
        let mut bytes = binding
            .root_layout
            .size()
            .checked_add(arc_layout::<Registration>()?.size())
            .and_then(|n| n.checked_add(binding.watch_layout.size()))
            .and_then(|n| n.checked_add(Layout::new::<Fee>().size()))
            .and_then(|n| n.checked_add(Layout::new::<libc::pthread_mutex_t>().size()))
            .ok_or(Error::Capacity)?;
        for component in census.entries.iter().flatten() {
            bytes = bytes
                .checked_add(component.layout.size())
                .ok_or(Error::Capacity)?;
        }
        Layout::from_size_align(bytes, std::mem::align_of::<usize>()).map_err(|_| Error::Capacity)
    }
    fn adopt(
        &self,
        execution: &HdfsExecutionHandle,
        census: NativeHdfsBaseCensus,
    ) -> Result<NativeHdfsBaseUse, Error> {
        let registration = self.adopt_with(Original::Hdfs(execution), census)?;
        Ok(NativeHdfsBaseUse {
            registration,
            execution: execution.clone(),
        })
    }
    fn adopt_projection(
        &self,
        current: &crate::RetainedProjectionContext,
        census: NativeHdfsBaseCensus,
    ) -> Result<NativeProjectionBaseUse, Error> {
        let registration = self.adopt_with(Original::Projection(current), census)?;
        Ok(NativeProjectionBaseUse {
            registration,
            current: current.clone(),
        })
    }
    fn adopt_with(
        &self,
        original: Original<'_>,
        census: NativeHdfsBaseCensus,
    ) -> Result<NativeHdfsBaseRegistration, Error> {
        original.check()?;
        let binding = self.binding.ok_or(Error::Authority)?;
        // Read-only issuer lookup on an already-created, eagerly initialized
        // registry. This takes no new ownership and constructs no backing. A
        // SAME original whose complete base is ready needs no second quota.
        let existing = self.registration.load(Ordering::Acquire);
        if !existing.is_null() {
            let registry = unsafe { &*existing };
            let state = registry.state.lock().map_err(|_| Error::Invariant)?;
            if registry.root != binding.root
                || registry
                    .components
                    .iter()
                    .zip(census.entries.iter())
                    .any(|(old, new)| match (old, new) {
                        (Some(a), Some(b)) => a.identity != b.identity || a.layout != b.layout,
                        (None, None) => false,
                        _ => true,
                    })
            {
                return Err(Error::Authority);
            }
            if state.closed {
                return Err(Error::Authority);
            }
            let mut cursor = state.fees.as_deref();
            while let Some(fee) = cursor {
                if fee.ready && fee.payment.matches(&original) {
                    unsafe { Arc::increment_strong_count(existing) };
                    return Ok(NativeHdfsBaseRegistration(Some(unsafe {
                        Arc::from_raw(existing)
                    })));
                }
                if matches!(&fee.payment, FeePayment::Process(_)) {
                    // An installed process original can only serve its own
                    // epoch. Never fall back to a foreign call's budget.
                    return Err(Error::Authority);
                }
                cursor = fee.next.as_deref();
            }
            if matches!(original, Original::Process(_)) {
                // Startup must precede all call adoption; no refinancing.
                return Err(Error::Authority);
            }
        }
        // Full actual root/control and each possible racing constructor are
        // paid BEFORE new Registry Arc, Weak, Watch Box, native Mutex or Fee Box.
        let payment = original.reserve(self.quote(&census)?)?;
        let mut pointer = self.registration.load(Ordering::Acquire);
        if pointer.is_null() {
            let watch = unsafe { (binding.make_watch)(binding.root) };
            let registration = Registration {
                watch: Some(watch),
                components: census.entries,
                root: binding.root,
                state: Mutex::new(State {
                    closed: false,
                    fees: None,
                }),
            };
            #[cfg(test)]
            let observe_registration_mutex = tests::observe_registration_mutex_allocations();
            drop(registration.state.lock().map_err(|_| Error::Invariant)?);
            #[cfg(test)]
            drop(observe_registration_mutex);
            let candidate = Arc::into_raw(Arc::new(registration)) as *mut Registration;
            match self.registration.compare_exchange(
                std::ptr::null_mut(),
                candidate,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => pointer = candidate,
                Err(actual) => {
                    drop(unsafe { Arc::from_raw(candidate) });
                    pointer = actual;
                }
            }
        }
        // The tracker owns one strong raw Arc throughout this borrowed call;
        // native retirement requires the sole actual root and cannot race it.
        unsafe { Arc::increment_strong_count(pointer) };
        let registration = NativeHdfsBaseRegistration(Some(unsafe { Arc::from_raw(pointer) }));
        let mut state = registration
            .inner()
            .state
            .lock()
            .map_err(|_| Error::Invariant)?;
        if state.closed
            || registration.inner().root != binding.root
            || registration
                .inner()
                .components
                .iter()
                .zip(census.entries.iter())
                .any(|(old, new)| match (old, new) {
                    (Some(a), Some(b)) => a.identity != b.identity || a.layout != b.layout,
                    (None, None) => false,
                    _ => true,
                })
        {
            return Err(Error::Authority);
        }
        let mut cursor = state.fees.as_deref();
        let mut duplicate = false;
        while let Some(fee) = cursor {
            duplicate |= fee.ready && fee.payment.matches(&original);
            cursor = fee.next.as_deref();
        }
        if !duplicate {
            let node = Box::new(Fee {
                next: state.fees.take(),
                payment,
                ready: false,
            });
            state.fees = Some(node);
            // Initialize every selected lazy native backend while this actual
            // constructor attempt remains paid and before publishing readiness.
            // Failure keeps this exact debt in the independent registry.
            for component in census.entries.iter().flatten() {
                if let Err(error) = unsafe { (component.initialize)(component.identity) } {
                    original.poison();
                    return Err(error);
                }
            }
            state.fees.as_mut().ok_or(Error::Invariant)?.ready = true;
        } else {
            drop(payment);
        }
        drop(state);
        Ok(registration)
    }
}
impl Drop for NativeHdfsBaseTracker {
    fn drop(&mut self) {
        let pointer = *self.registration.get_mut();
        if !pointer.is_null() {
            drop(unsafe { Arc::from_raw(pointer) });
        }
    }
}
struct NativeHdfsBaseRegistration(Option<Arc<Registration>>);
impl NativeHdfsBaseRegistration {
    fn inner(&self) -> &Registration {
        self.0.as_ref().expect("live original native registry")
    }
}
impl Clone for NativeHdfsBaseRegistration {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl Drop for NativeHdfsBaseRegistration {
    fn drop(&mut self) {
        if let Some(value) = self.0.take().and_then(Arc::into_inner) {
            drop(value);
        }
    }
}
/// Actual current original adoption; no raw registry/Arc/Weak/permit escapes.
#[derive(Clone)]
pub struct NativeHdfsBaseUse {
    registration: NativeHdfsBaseRegistration,
    execution: HdfsExecutionHandle,
}
impl NativeHdfsBaseUse {
    pub(crate) fn is_same_root(&self, other: &Self) -> bool {
        self.registration.inner().root == other.registration.inner().root
    }
    pub(crate) fn is_same_original(&self, execution: &HdfsExecutionHandle) -> bool {
        self.execution.is_same_original(execution)
    }
    pub fn validate_root<T: NativeHdfsBaseRoot>(
        &self,
        execution: &HdfsExecutionHandle,
        root: &T,
    ) -> Result<(), Error> {
        if !self.execution.is_same_original(execution)
            || root
                .native_hdfs_tracker()
                .binding
                .is_none_or(|binding| binding.root != self.registration.inner().root)
        {
            return Err(Error::Authority);
        }
        execution.check_current()
    }
    pub fn validate_mutex<T>(
        &self,
        execution: &HdfsExecutionHandle,
        mutex: &Mutex<T>,
    ) -> Result<(), Error> {
        if !self.execution.is_same_original(execution) {
            return Err(Error::Authority);
        }
        execution.check_current()?;
        let identity = mutex as *const Mutex<T> as usize;
        if !self
            .registration
            .inner()
            .components
            .iter()
            .flatten()
            .any(|actual| {
                actual.identity == identity
                    && actual.layout == Layout::new::<libc::pthread_mutex_t>()
            })
        {
            return Err(Error::Authority);
        }
        Ok(())
    }
    pub fn requested_layout() -> Layout {
        Layout::new::<Self>()
    }
}
/// Source-free current-request base adoption; old Open authority cannot pay
/// a new retained projection. The current issuer remains exact and opaque.
#[derive(Clone)]
pub struct NativeProjectionBaseUse {
    registration: NativeHdfsBaseRegistration,
    current: crate::RetainedProjectionContext,
}
impl NativeProjectionBaseUse {
    pub(crate) fn validate_current_issuer(
        &self,
        current: &crate::RetainedProjectionContext,
    ) -> Result<(), crate::PayloadMemoryError> {
        if !self.current.is_same_operation(current) {
            return Err(crate::PayloadMemoryError::Foreign);
        }
        current.checkpoint()
    }
    pub fn validate_mutex<T>(
        &self,
        current: &crate::RetainedProjectionContext,
        mutex: &Mutex<T>,
    ) -> Result<(), crate::PayloadMemoryError> {
        if !self.current.is_same_operation(current) {
            return Err(crate::PayloadMemoryError::Foreign);
        }
        current.checkpoint()?;
        let identity = mutex as *const Mutex<T> as usize;
        if !self
            .registration
            .inner()
            .components
            .iter()
            .flatten()
            .any(|actual| {
                actual.identity == identity
                    && actual.layout == Layout::new::<libc::pthread_mutex_t>()
            })
        {
            return Err(crate::PayloadMemoryError::Foreign);
        }
        Ok(())
    }
}

/// Inline ownership captured by the real typed factory BEFORE erasure. The
/// owner is retained by WorkerAssembly outside Accounts, Sessions and roots.
pub struct NativeHdfsBaseOwner<T: NativeHdfsBaseRoot> {
    root: Arc<T>,
}
impl<T: NativeHdfsBaseRoot> NativeHdfsBaseOwner<T> {
    pub fn new_non_hdfs(value: T) -> Result<Self, Error> {
        let mut root = Arc::new(value);
        let binding = Binding {
            root: Arc::as_ptr(&root) as usize,
            root_layout: arc_layout::<T>()?,
            watch_layout: Layout::new::<Watch<T>>(),
            make_watch: make_watch::<T>,
        };
        let tracker = Arc::get_mut(&mut root)
            .ok_or(Error::Invariant)?
            .native_hdfs_tracker_mut();
        if tracker.binding.is_some() {
            return Err(Error::Authority);
        }
        tracker.binding = Some(binding);
        Ok(Self { root })
    }
    pub fn alias(&self) -> Arc<T> {
        self.root.clone()
    }
    pub fn into_retirement(self) -> NativeHdfsBaseRetirement {
        NativeHdfsBaseRetirement {
            pointer: Some(
                NonNull::new(Arc::into_raw(self.root) as *mut ()).expect("non-null actual Arc"),
            ),
            attempt: retire::<T>,
            abandon: abandon::<T>,
        }
    }
}
#[allow(clippy::boxed_local)]
fn unbox<T>(value: Box<T>) -> T {
    *value
}
enum RetireAttempt {
    Busy,
    Finished(Result<(), Error>),
}
unsafe fn abandon<T: NativeHdfsBaseRoot>(pointer: NonNull<()>) {
    drop(unsafe { Arc::from_raw(pointer.as_ptr() as *const T) });
}
unsafe fn retire<T: NativeHdfsBaseRoot>(pointer: NonNull<()>) -> RetireAttempt {
    let borrowed = ManuallyDrop::new(unsafe { Arc::from_raw(pointer.as_ptr() as *const T) });
    let slot = &borrowed.native_hdfs_tracker().registration;
    let registration = slot.load(Ordering::Acquire);
    let expected_weak = usize::from(!registration.is_null());
    if Arc::strong_count(&borrowed) != 1 || Arc::weak_count(&borrowed) != expected_weak {
        return RetireAttempt::Busy;
    }
    if !registration.is_null() {
        let borrowed_registration = ManuallyDrop::new(unsafe { Arc::from_raw(registration) });
        if Arc::strong_count(&borrowed_registration) != 1 {
            return RetireAttempt::Busy;
        }
    }
    RetireAttempt::Finished(unsafe { retire_owned::<T>(pointer, slot) })
}
unsafe fn retire_owned<T: NativeHdfsBaseRoot>(
    pointer: NonNull<()>,
    slot: &AtomicPtr<Registration>,
) -> Result<(), Error> {
    let registration = slot.swap(std::ptr::null_mut(), Ordering::AcqRel);
    let root = unsafe { Arc::from_raw(pointer.as_ptr() as *const T) };
    let value = Arc::try_unwrap(root).map_err(|_| Error::Invariant)?;
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(value))).is_err() {
        if !registration.is_null() {
            let registration = unsafe { Arc::from_raw(registration) };
            if let Ok(state) = registration.state.lock() {
                let mut cursor = state.fees.as_deref();
                while let Some(fee) = cursor {
                    fee.payment.poison_original();
                    cursor = fee.next.as_deref();
                }
            }
            std::mem::forget(registration);
        }
        return Err(Error::Invariant);
    }
    if registration.is_null() {
        return Ok(());
    }
    let mut registration =
        Arc::try_unwrap(unsafe { Arc::from_raw(registration) }).map_err(|_| Error::Invariant)?;
    registration.watch.take().ok_or(Error::Invariant)?.destroy(); // final Weak physically frees root Arc shell
    let fees = registration
        .state
        .get_mut()
        .map_err(|_| Error::Invariant)?
        .fees
        .take();
    drop(registration); // registry Arc already free; actual native Mutex free now
    let mut fees = fees;
    while let Some(node) = fees {
        let mut node = unbox(node);
        fees = node.next.take();
        drop(node);
    } // Box before original loan
    Ok(())
}
/// Inline erased owner: no new startup retirement Box or Vec exists.
pub struct NativeHdfsBaseRetirement {
    pointer: Option<NonNull<()>>,
    attempt: unsafe fn(NonNull<()>) -> RetireAttempt,
    abandon: unsafe fn(NonNull<()>),
}
// The concrete root is Send+Sync; the private erased functions preserve T.
unsafe impl Send for NativeHdfsBaseRetirement {}
impl NativeHdfsBaseRetirement {
    pub fn retire_after_join(mut self) -> Result<(), NativeHdfsBaseRetireRefused> {
        // Remove ownership BEFORE entering a possibly panicking consumed
        // retirement phase. Unwind can never abandon an already freed root.
        let pointer = self
            .pointer
            .take()
            .ok_or_else(|| NativeHdfsBaseRetireRefused {
                error: Error::Invariant,
                owner: None,
            })?;
        match unsafe { (self.attempt)(pointer) } {
            RetireAttempt::Busy => {
                self.pointer = Some(pointer);
                Err(NativeHdfsBaseRetireRefused {
                    error: Error::Authority,
                    owner: Some(self),
                })
            }
            RetireAttempt::Finished(Ok(())) => Ok(()),
            RetireAttempt::Finished(Err(error)) => {
                Err(NativeHdfsBaseRetireRefused { error, owner: None })
            }
        }
    }
}
impl Drop for NativeHdfsBaseRetirement {
    fn drop(&mut self) {
        if let Some(pointer) = self.pointer.take() {
            unsafe { (self.abandon)(pointer) };
        }
    }
}
pub struct NativeHdfsBaseRetireRefused {
    pub error: Error,
    pub owner: Option<NativeHdfsBaseRetirement>,
}
impl std::fmt::Debug for NativeHdfsBaseRetireRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeHdfsBaseRetireRefused")
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
pub(crate) mod tests;
