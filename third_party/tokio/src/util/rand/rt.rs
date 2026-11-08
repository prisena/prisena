use super::{FastRand, RngSeed};

use std::{mem::ManuallyDrop, sync::Mutex};

/// A deterministic generator for seeds (and other generators).
///
/// Given the same initial seed, the generator will output the same sequence of seeds.
///
/// Since the seed generator will be kept in a runtime handle, we need to wrap `FastRand`
/// in a Mutex to make it thread safe. Different to the `FastRand` that we keep in a
/// thread local store, the expectation is that seed generation will not need to happen
/// very frequently, so the cost of the mutex should be minimal.
#[derive(Debug)]
pub(crate) struct RngSeedGenerator {
    /// Internal state for the seed generator. We keep it in a Mutex so that we can safely
    /// use it across multiple threads.
    state: ManuallyDrop<Mutex<FastRand>>,
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    native_invoice: std::sync::atomic::AtomicPtr<NativeSeedInvoice>,
    #[cfg(all(feature = "native-current-funding", not(loom)))]
    native_gate: crate::native_current_funding::NativeGate,
}

impl RngSeedGenerator {
    /// Returns a new generator from the provided seed.
    pub(crate) fn new(seed: RngSeed) -> Self {
        Self {
            state: ManuallyDrop::new(Mutex::new(FastRand::from_seed(seed))),
            #[cfg(all(feature = "native-current-funding", not(loom)))]
            native_invoice: std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()),
            #[cfg(all(feature = "native-current-funding", not(loom)))]
            native_gate: crate::native_current_funding::NativeGate::new(),
        }
    }

    /// Returns the next seed in the sequence.
    pub(crate) fn next_seed(&self) -> RngSeed {
        let mut rng = self.state.lock().unwrap_or_else(|_| {
            #[cfg(all(feature = "native-current-funding", not(loom)))]
            self.mark_native_seed_fault();
            panic!("RNG seed generator is internally corrupt")
        });

        Self::advance_seed(&mut rng)
    }

    // ONE production implementation, also used on a scalar copy by the
    // read-only source observation below. No duplicate RNG algorithm exists.
    fn advance_seed(rng: &mut FastRand) -> RngSeed {
        let s = rng.fastrand();
        let r = rng.fastrand();
        RngSeed::from_pair(s, r)
    }

    /// Directly creates a generator using the next seed.
    pub(crate) fn next_generator(&self) -> Self {
        RngSeedGenerator::new(self.next_seed())
    }
}

impl FastRand {
    /// Replaces the state of the random number generator with the provided seed, returning
    /// the seed that represents the previous state of the random number generator.
    ///
    /// The random number generator will become equivalent to one created with
    /// the same seed.
    pub(crate) fn replace_seed(&mut self, seed: RngSeed) -> RngSeed {
        let old_seed = RngSeed::from_pair(self.one, self.two);

        self.one = seed.s;
        self.two = seed.r;

        old_seed
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
#[derive(Debug)]
struct NativeSeedInvoice {
    scope: ManuallyDrop<bytes::native_funding::ScopeRef>,
    payment: ManuallyDrop<bytes::native_funding::Charge>,
    fault: std::sync::atomic::AtomicBool,
}
#[cfg(all(feature = "native-current-funding", not(loom)))]
impl RngSeedGenerator {
    pub(crate) fn native_requested_layouts()
    -> Result<[bytes::native_funding::RequestedLayout; 2], bytes::native_funding::Error> {
        use bytes::native_funding::{Error, RequestedLayout, Role};
        if !cfg!(all(target_os = "macos", target_pointer_width = "64")) {
            return Err(Error::ScopeMismatch);
        }
        Ok([
            RequestedLayout {
                role: Role::Backing,
                layout: std::alloc::Layout::from_size_align(64, 8).map_err(|_| Error::Capacity)?,
            },
            RequestedLayout {
                role: Role::Invoice,
                layout: std::alloc::Layout::new::<NativeSeedInvoice>(),
            },
        ])
    }
    pub(crate) fn adopt_native(
        &self,
        scope: &bytes::native_funding::ScopeRef,
    ) -> Result<(), bytes::native_funding::Error> {
        use bytes::native_funding::{
            AllocationRequest, Error, IpcCharge, SourceAllocationRequest, SourceOperation,
        };
        use std::sync::atomic::Ordering;
        let _gate = self.native_gate.lock();
        let prior = self.native_invoice.load(Ordering::Acquire);
        if !prior.is_null() {
            // SAFETY: the generator's real handle borrow prevents destruction;
            // existing source gate serializes adoption, not a new account lock.
            let prior = unsafe { &*prior };
            if prior.fault.load(Ordering::Acquire) || !prior.scope.is_same_scope(scope) {
                return Err(Error::ScopeMismatch);
            }
            return Ok(());
        }
        let actual = Self::native_requested_layouts()?;
        // SAFETY: this is the actual runtime seed backend constructor/adoption
        // operation. The fixed caller proves ordinary-born runtime/base custody
        // and complete structural source eligibility independently of quantities.
        let request = unsafe {
            SourceAllocationRequest::from_source(
                SourceOperation::TokioRuntimeSeed,
                AllocationRequest {
                    actual: &actual,
                    ipc: IpcCharge::Control,
                },
            )
        };
        let payment = scope.reserve_source_request(request)?;
        let invoice = Box::new(NativeSeedInvoice {
            scope: ManuallyDrop::new(scope.clone()),
            payment: ManuallyDrop::new(payment),
            fault: std::sync::atomic::AtomicBool::new(false),
        });
        self.native_invoice
            .store(Box::into_raw(invoice), Ordering::Release);
        Ok(())
    }
    pub(crate) fn native_seed_observation(
        &self,
    ) -> Result<
        crate::native_current_funding::NativeRuntimeSeedObservation,
        bytes::native_funding::Error,
    > {
        use bytes::native_funding::Error;
        use std::sync::atomic::Ordering;
        let invoice = self.native_invoice.load(Ordering::Acquire);
        if invoice.is_null() || unsafe { &*invoice }.fault.load(Ordering::Acquire) {
            return Err(Error::ScopeMismatch);
        }
        let rng = self.state.lock().map_err(|_| {
            self.mark_native_seed_fault();
            Error::UnknownOwnership
        })?;
        let mut copy = *rng;
        let first = Self::advance_seed(&mut copy);
        let second = Self::advance_seed(&mut copy);
        Ok(
            crate::native_current_funding::NativeRuntimeSeedObservation {
                next_seed_pairs: [(first.s, first.r), (second.s, second.r)],
                invoice_address: invoice as usize,
                invoice_layout: std::alloc::Layout::new::<NativeSeedInvoice>(),
            },
        )
    }
    pub(crate) fn has_native_payment(&self) -> bool {
        use std::sync::atomic::Ordering;
        let invoice = self.native_invoice.load(Ordering::Acquire);
        !invoice.is_null() && !unsafe { &*invoice }.fault.load(Ordering::Acquire)
    }
    fn mark_native_seed_fault(&self) {
        use std::sync::atomic::Ordering;
        let invoice = self.native_invoice.load(Ordering::Acquire);
        if !invoice.is_null() {
            let invoice = unsafe { &*invoice };
            invoice.fault.store(true, Ordering::Release);
            let _ = invoice.scope.mark_source_fault();
        }
    }
    // No Box or pointer can escape this outlined frame. Actual invoice Box
    // physically frees before original payment can be credited by its caller.
    #[inline(never)]
    fn take_native_invoice(&mut self) -> Option<NativeSeedInvoice> {
        let pointer = *self.native_invoice.get_mut();
        if pointer.is_null() {
            return None;
        }
        *self.native_invoice.get_mut() = std::ptr::null_mut();
        Some(*unsafe { Box::from_raw(pointer) })
    }
}
impl Drop for RngSeedGenerator {
    fn drop(&mut self) {
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        if std::thread::panicking() {
            self.mark_native_seed_fault();
        }
        // Real native mutex backend dies first, while its own original fee is
        // still held by the separate actual invoice. Ordinary RNG sequence and
        // its two fastrand calls above remain unchanged.
        drop(unsafe { ManuallyDrop::take(&mut self.state) });
        #[cfg(all(feature = "native-current-funding", not(loom)))]
        if let Some(mut invoice) = self.take_native_invoice() {
            if invoice.fault.load(std::sync::atomic::Ordering::Acquire) || std::thread::panicking()
            {
                let _ = invoice.scope.mark_source_fault();
                return; // whole debt stays in ManuallyDrop
            }
            // Every erased ScopeRef alias is paired with a private typed
            // ChargeOwner. Retire the erased alias first; the concrete source
            // owner can then physically free its actual State Arc before debt.
            drop(unsafe { ManuallyDrop::take(&mut invoice.scope) });
            drop(unsafe { ManuallyDrop::take(&mut invoice.payment) });
        }
    }
}

#[cfg(all(feature = "native-current-funding", not(loom)))]
impl FastRand {
    pub(crate) fn native_source_pair(&self) -> (u32, u32) {
        (self.one, self.two)
    }
}
