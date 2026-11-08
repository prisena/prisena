//! Closed Host runtime constructor for the qualified HDFS process driver.
//! No caller-supplied Builder or callback is accepted. The current-thread
//! IO driver remains continuously driven; its separate Reader blocking pool has
//! a fixed four-thread bound. No application Reader entry is installed.
use super::super::{HdfsAccessFailure, ledger};
use crate::connection_registry::hdfs_access::reader_runner::{HdfsReaderRunners, RUNNER_SLOTS};
use std::alloc::Layout;
use std::future::Future;
use tokio::runtime::{Builder, Handle, Runtime};

#[path = "native_seed.rs"]
mod native_seed;

pub struct HdfsHostRuntime {
    runtime: Option<Runtime>,
    readers: Option<HdfsReaderRunners>,
    payment: Option<ledger::PersistentReservation>,
    native_seed: Option<native_seed::SeedSource>,
    native_seed_enabled: bool,
}
impl HdfsHostRuntime {
    /// Ordinary Check/discovery runtime under ADR-0245 D-H2. This does not
    /// select or later adopt a native Reader source.
    pub fn new() -> Result<Self, HdfsAccessFailure> {
        let payment = Self::reserve_owner(Self::owner_layout()?)?;
        Self::finish_construction(payment, Self::build_ordinary())
    }

    /// The one production cold selection. Its two actual inline selector
    /// working values are paid by this SAME runtime owner before construction.
    /// A complete opaque compiled qualification alone selects the native path;
    /// a native construction error is never retried as ordinary startup.
    pub(crate) fn new_for_compiled_reader() -> Result<Self, HdfsAccessFailure> {
        let payment = Self::reserve_owner(Self::selection_owner_layout()?)?;
        let result = {
            let census = crate::hdfs_reader_startup::inspect_selected();
            match census.require_complete() {
                Ok(qualification) => Self::build_selected_native(&qualification),
                Err(_) => Self::build_ordinary(),
            }
        }; // Both selector working values ended; their same owner remains paid.
        Self::finish_construction(payment, result)
    }

    fn reserve_owner(layout: Layout) -> Result<ledger::PersistentReservation, HdfsAccessFailure> {
        ledger::HdfsAggregate::global()
            .reserve_persistent_owned(layout)
            .map_err(|_| HdfsAccessFailure::Funding)
    }

    fn selection_owner_layout() -> Result<Layout, HdfsAccessFailure> {
        let owner = Self::owner_layout()?;
        let mut bytes = owner.size();
        let mut align = owner.align();
        for working in crate::hdfs_reader_startup::native_runtime_selection_working_layouts() {
            bytes = bytes
                .checked_add(working.size())
                .ok_or(HdfsAccessFailure::Funding)?;
            align = align.max(working.align());
        }
        Layout::from_size_align(bytes, align).map_err(|_| HdfsAccessFailure::Funding)
    }

    fn build_ordinary() -> Result<(Runtime, Option<native_seed::SeedSource>), HdfsAccessFailure> {
        let mut builder = Builder::new_current_thread();
        builder.enable_all().max_blocking_threads(RUNNER_SLOTS);
        builder
            .build()
            .map(|runtime| (runtime, None))
            .map_err(|_| HdfsAccessFailure::Funding)
    }

    fn build_selected_native(
        _qualification: &crate::hdfs_reader_startup::SelectedNativeStartupQualification,
    ) -> Result<(Runtime, Option<native_seed::SeedSource>), HdfsAccessFailure> {
        Self::build_prepaid_native_component()
    }

    fn build_prepaid_native_component()
    -> Result<(Runtime, Option<native_seed::SeedSource>), HdfsAccessFailure> {
        // The same source getter and actual constructor reject unsupported
        // backends before any strict Source, Builder or their payment exists.
        tokio::native_current_funding::native_blocking_pool_source_layouts(RUNNER_SLOTS)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        (|| {
            let source = native_seed::SeedSource::prepare_blocking_pool()?;
            let scope = source.scope();
            // The exact SAME current-thread runtime and four-thread blocking
            // pool remain cold. Original claims precede each actual native
            // constructor; no ordinary worker is started to manufacture room.
            let result = {
                let mut builder = Builder::new_current_thread();
                builder.enable_all().max_blocking_threads(RUNNER_SLOTS);
                // SAFETY: this private fixed source accepts only the selected
                // actual Pool/Worker/seed/Parker families. Runner Task finance
                // is independently bound to its unchanged original Reader.
                unsafe { builder.native_blocking_pool_source(&scope) };
                builder.build().map_err(|_| HdfsAccessFailure::Funding)
            }; // Builder's erased alias dies before the typed outside owner.
            drop(scope);
            // Retain this SAME source, already owning the real Handle seed.
            // A second SeedSource would be a foreign original and must refuse.
            // Binding uses only the actual constructed Handle, never a label.
            match result {
                Ok(runtime) => {
                    source.bind_blocking_pool(runtime.handle())?;
                    Ok((runtime, source))
                }
                Err(error) => {
                    drop(source);
                    Err(error)
                }
            }
        })()
        .map(|(runtime, source)| (runtime, Some(source)))
    }

    fn finish_construction(
        mut payment: ledger::PersistentReservation,
        result: Result<(Runtime, Option<native_seed::SeedSource>), HdfsAccessFailure>,
    ) -> Result<Self, HdfsAccessFailure> {
        match result {
            Ok((runtime, source)) => {
                // Registry failure must retain the Runtime and its same owner
                // through the existing context-safe Drop path.
                let mut owner = Self {
                    runtime: Some(runtime),
                    readers: None,
                    payment: Some(payment),
                    native_seed: source,
                    native_seed_enabled: false,
                };
                owner.readers = Some(HdfsReaderRunners::new(owner.handle())?);
                Ok(owner)
            }
            Err(error) => {
                payment.retired_after_owned_drop();
                Err(error)
            }
        }
    }

    /// Actual strict constructor for genuine-original component tests. It
    /// grants no complete Reader qualification, Source, Job or native proof.
    #[cfg(test)]
    pub(crate) fn test_new_prepaid_native_component() -> Result<Self, HdfsAccessFailure> {
        tokio::native_current_funding::native_blocking_pool_source_layouts(RUNNER_SLOTS)
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let payment = Self::reserve_owner(Self::owner_layout()?)?;
        Self::finish_construction(payment, Self::build_prepaid_native_component())
    }

    /// Called under the existing HDFS test lock. Unsupported artifacts exercise
    /// real early refusal and ordinary authority; they are never positive
    /// native component evidence. Supported artifacts still run every oracle.
    #[cfg(test)]
    pub(crate) fn test_native_backend_or_verify_unsupported() -> bool {
        match tokio::native_current_funding::native_blocking_pool_source_layouts(RUNNER_SLOTS) {
            Ok(_) => true,
            Err(bytes::native_funding::Error::ScopeMismatch) => {
                use std::sync::atomic::{AtomicUsize, Ordering};
                static CONSTRUCTORS: AtomicUsize = AtomicUsize::new(0);
                unsafe extern "C" fn observe(_: u32, _: usize, _: usize, _: usize, _: usize) {
                    CONSTRUCTORS.fetch_add(1, Ordering::AcqRel);
                }
                let aggregate = ledger::HdfsAggregate::global();
                let before = aggregate.snapshot();
                assert!(!before.accounting_fault);
                CONSTRUCTORS.store(0, Ordering::Release);
                // SAFETY: test-only fixed atomic observer, serialized by the
                // existing HDFS lock. It grants no source or release fact.
                unsafe {
                    tokio::native_current_funding::set_native_blocking_source_observer(Some(
                        observe,
                    ));
                }
                #[cfg(not(feature = "storage-browser-measurements"))]
                let allocations = crate::retained_ingress_allocator::allocations();
                let result = Self::test_new_prepaid_native_component();
                #[cfg(not(feature = "storage-browser-measurements"))]
                let after_allocations = crate::retained_ingress_allocator::allocations();
                // SAFETY: remove only the same serialized test observer.
                unsafe {
                    tokio::native_current_funding::set_native_blocking_source_observer(None);
                }
                assert!(matches!(result, Err(HdfsAccessFailure::Funding)));
                #[cfg(not(feature = "storage-browser-measurements"))]
                assert_eq!(
                    after_allocations, allocations,
                    "unsupported strict entry constructs no owner, Source, Builder, pool or Task"
                );
                assert_eq!(CONSTRUCTORS.load(Ordering::Acquire), 0);
                let refused = aggregate.snapshot();
                assert_eq!(refused.live, before.live);
                assert_eq!(refused.peak, before.peak);
                assert_eq!(refused.spent, before.spent);
                assert_eq!(refused.accounting_fault, before.accounting_fault);

                let mut ordinary = Self::new().expect("ordinary Check remains available");
                assert_eq!(ordinary.block_on(async { 17 }), Ok(17));
                assert!(matches!(
                    ordinary.native_seed_proof(),
                    Err(HdfsAccessFailure::Authority)
                ));
                // SAFETY: the ordinary missing-source path must refuse before
                // native use or any adoption; this test checks that refusal.
                assert_eq!(
                    unsafe { ordinary.prepare_source_qualified_native_seed() },
                    Err(HdfsAccessFailure::Authority)
                );
                drop(ordinary);
                let retired = aggregate.snapshot();
                assert_eq!(retired.live, before.live);
                assert_eq!(retired.spent, before.spent);
                assert!(!retired.accounting_fault);
                println!(
                    "NATIVE_COMPONENT_UNSUPPORTED_VERIFIED strictCtor=0 source=0 task=0 ordinaryAuthority=refused"
                );
                false
            }
            Err(error) => panic!("unexpected actual native backend descriptor error: {error:?}"),
        }
    }

    #[cfg(test)]
    pub(in crate::connection_registry::hdfs_access) fn test_ordinary_owner_bytes() -> usize {
        Self::owner_layout().unwrap().size()
    }

    fn owner_layout() -> Result<Layout, HdfsAccessFailure> {
        // Include our ready future, exact probe closure, catch result and the
        // backing of Tokio's fixed &'static str nested-entry panic payload.
        // The static message bytes are not copied. No panic hook is replaced.
        let shapes = [
            Layout::new::<Self>(),
            shutdown_future_layout(),
            Layout::new::<[usize; 2]>(),
            retirement_probe_layout(),
            Layout::new::<std::future::Ready<()>>(),
            Layout::new::<std::thread::Result<()>>(),
            Layout::new::<&'static str>(),
            Layout::new::<Result<Handle, tokio::runtime::TryCurrentError>>(),
            Layout::new::<Handle>(),
        ];
        // SAME Host owner original additionally pays the actual Builder value
        // and default thread-name closure Arc before Builder::new. Native pool
        // stores no name clone; the closed Builder is physically dropped inside
        // new() before publication. This owner conservatively keeps that ended
        // working fee until actual Runtime retirement; it covers no late live
        // scheduler/I/O backing.
        let builder = tokio::native_current_funding::native_runtime_builder_working_layouts()
            .map_err(|_| HdfsAccessFailure::Funding)?;
        let mut bytes = 0_usize;
        let mut align = 1;
        for shape in shapes.into_iter().chain(builder) {
            bytes = bytes
                .checked_add(shape.size())
                .ok_or(HdfsAccessFailure::Funding)?;
            align = align.max(shape.align());
        }
        Layout::from_size_align(bytes, align).map_err(|_| HdfsAccessFailure::Funding)
    }
    #[cfg(test)]
    pub(in crate::connection_registry::hdfs_access) fn test_owner_layout() -> Layout {
        Self::owner_layout().unwrap()
    }
    #[cfg(test)]
    pub(in crate::connection_registry::hdfs_access) fn test_cold_live_before_registry_bytes()
    -> usize {
        Self::test_owner_layout()
            .size()
            .checked_add(native_seed::blocking_pool_live_before_registry_bytes().unwrap())
            .unwrap()
    }
    pub(crate) unsafe fn prepare_connection_seed(
        handle: &Handle,
    ) -> Result<
        Box<dyn prisena_format_plugin_host::NativeHostRuntimeSeedOwner>,
        prisena_format_plugin_host::WorkerConnectionError,
    > {
        unsafe { native_seed::prepare_host_connection(handle) }
    }
    pub fn handle(&self) -> &Handle {
        self.runtime
            .as_ref()
            .expect("runtime owner is live")
            .handle()
    }
    /// Install only the actual fixed runtime seed persistent source.
    ///
    /// # Safety
    /// The full source/artifact/platform factory must independently qualify
    /// the complete cold runtime/scheduler/I/O/blocking-pool/thread/queue before
    /// any native use. The current D-H2 residual constructor and Source8 factory
    /// stay closed; this narrow financial constructor supplies no qualification.
    pub unsafe fn prepare_source_qualified_native_seed(&mut self) -> Result<(), HdfsAccessFailure> {
        let owner = self
            .native_seed
            .as_ref()
            .ok_or(HdfsAccessFailure::Authority)?;
        // Validate the SAME already-paid cold constructor source. No second
        // persistent reservation/import or changed seed original is allowed.
        {
            let _ended_seed_proof_borrow = owner.proof(self.handle())?;
        }
        self.native_seed_enabled = true;
        Ok(())
    }
    pub fn native_seed_proof(
        &self,
    ) -> Result<tokio::native_current_funding::NativeRuntimeSeedProof<'_>, HdfsAccessFailure> {
        if !self.native_seed_enabled {
            return Err(HdfsAccessFailure::Authority);
        }
        self.native_seed
            .as_ref()
            .ok_or(HdfsAccessFailure::Authority)?
            .proof(self.handle())
    }
    /// Genuine original Task finance only, within its already-open fixed
    /// constructor window. No source qualification or Reader entry is enabled.
    ///
    /// # Safety
    /// The fixed component caller must have prepaid the concrete future and
    /// captures, stack, optional future Box and complete runtime/base, and must
    /// retain this same original payer through every actual Parker/Waker alias.
    /// The payer must belong to its already-open fixed metadata constructor
    /// window; this entry does not qualify a cold runtime or a Reader Source.
    #[cfg(all(
        feature = "host-test-support",
        feature = "hdfs-reader-test-barriers",
        target_os = "macos"
    ))]
    pub unsafe fn block_on_native_financial_component<F: Future>(
        &self,
        payer: &crate::hdfs_account::NativeReaderTestChannelAdoptionPayer,
        future: F,
    ) -> Result<F::Output, HdfsAccessFailure> {
        let seed = self.native_seed_proof()?;
        unsafe { native_seed::block_on_component(self.handle(), &seed, payer, future) }
    }

    pub fn reader_runners(&self) -> HdfsReaderRunners {
        self.readers
            .as_ref()
            .expect("live closed runner registry")
            .clone()
    }
    /// A native Host drives this on a synchronous owning thread. Refuse nested
    /// runtime entry rather than letting Tokio panic on a caller-controlled use.
    pub fn block_on<F: Future>(&self, future: F) -> Result<F::Output, HdfsAccessFailure> {
        if Handle::try_current().is_ok() {
            return Err(HdfsAccessFailure::Authority);
        }
        Ok(self
            .runtime
            .as_ref()
            .ok_or(HdfsAccessFailure::Authority)?
            .block_on(future))
    }
}
impl Drop for HdfsHostRuntime {
    fn drop(&mut self) {
        if let Some(readers) = &self.readers {
            readers.close();
        }
        // A current Handle also exists on valid spawn_blocking threads. Probe
        // actual nested runtime entry before taking ANY owned resource, even
        // for zero/already-joined runners and failed registry initialization.
        if self
            .runtime
            .as_ref()
            .is_some_and(|runtime| !blocking_retirement_allowed(runtime.handle()))
        {
            self.retain_unproven();
            return;
        }
        if let Some(readers) = &self.readers {
            if !readers.ready_for_runtime_shutdown() {
                // Last-owner cleanup still drives real IO while cancel/drain
                // completes. This is not a background detach or timeout refund.
                if let Some(runtime) = &self.runtime {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        runtime.block_on(readers.shutdown())
                    }));
                }
            }
            if !readers.ready_for_runtime_shutdown() {
                // shutdown_background is no join. Unknown live work keeps the
                // actual runtime/registry/payment instead of asserting zero.
                self.retain_unproven();
                return;
            }
        }
        drop(self.readers.take());
        // All actual Reader owners are now joined/retired. Drop our private
        // source owner BEFORE Runtime: paired Rng ScopeRef+typed ChargeOwner
        // retain the genuine persistent debt through real generator/backend
        // lastfree (including a late Handle), and the typed finalizer can free
        // the source Arc before both construction/backing credits.
        drop(self.native_seed.take());
        if let Some(runtime) = self.runtime.take() {
            // The native owner is a blocking thread, all application captures
            // have stopped, and known handles joined. Actual Runtime Drop also
            // cancels queued handle-less stubs; it is not a task-join receipt.
            drop(runtime);
        }
        if let Some(mut payment) = self.payment.take() {
            payment.retired_after_owned_drop();
        }
    }
}

impl HdfsHostRuntime {
    fn retain_unproven(&mut self) {
        std::mem::forget(self.readers.take());
        std::mem::forget(self.runtime.take());
        std::mem::forget(self.payment.take());
        std::mem::forget(self.native_seed.take());
    }
}

fn retirement_probe(handle: &Handle) -> impl FnOnce() + '_ {
    move || handle.block_on(std::future::ready(()))
}
fn retirement_probe_layout() -> Layout {
    fn of<C>(_: fn(&'static Handle) -> C) -> Layout {
        Layout::new::<C>()
    }
    of(retirement_probe)
}
fn blocking_retirement_allowed(handle: &Handle) -> bool {
    let Ok(current) = Handle::try_current() else {
        return true;
    };
    if current.id() == handle.id() {
        // A Runtime cannot synchronously wait for a blocking task in its own
        // pool to finish while that very task is dropping it. Public context
        // APIs cannot distinguish this from a manually entered own Handle;
        // both conservatively keep the intact original owners. The native
        // owning IO thread and external Tauri blocking pool do not match.
        return false;
    }
    drop(current);
    if std::thread::panicking() {
        // Do not raise a second nested-entry panic during an existing unwind.
        return false;
    }
    // Tokio's public entry check distinguishes an async task from an entered
    // Handle on a blocking thread. The ready future drives no IO/work and adds
    // no thread. A caught rejection only retains the real owners; success does
    // not replace any runner join, capture retirement or actual Runtime Drop.
    // The original panic hook may report the expected nested-entry rejection.
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(retirement_probe(handle))).is_ok()
}

fn shutdown_future_layout() -> Layout {
    fn of<F>(_: fn(&'static HdfsReaderRunners) -> F) -> Layout {
        Layout::new::<F>()
    }
    of(HdfsReaderRunners::shutdown)
}
