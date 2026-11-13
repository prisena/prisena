//! Native bookkeeping within the EXISTING source-free payload ledger.
//! Same IDs, shared caps/counts and PayloadOperation; no parallel issuer/pool.
use super::*;
use std::alloc::Layout;

pub(super) struct Limits {
    pub control: u64,
    pub live: u64,
    pub ipc: u64,
    pub ipc_reserved: u64,
}
struct Entry {
    id: u64,
    operation: Operation,
    next: Option<Box<Entry>>,
    // SAME original's exact constructor invoice, returned only after this
    // actual Entry Box frees. Source-free retained currents keep this None.
    original: Option<crate::native_job_events::NativeInputPayment>,
}
#[derive(Default)]
pub(super) struct Entries {
    head: Option<Box<Entry>>,
    // Includes a detached node until its actual Box has physically freed.
    count: usize,
}
impl Entries {
    pub(super) fn outstanding(&self) -> usize {
        self.count
    }
    pub(super) fn get(&self, id: u64) -> Option<&Operation> {
        let mut current = self.head.as_deref();
        while let Some(entry) = current {
            if entry.id == id {
                return Some(&entry.operation);
            }
            current = entry.next.as_deref();
        }
        None
    }
    pub(super) fn get_mut(&mut self, id: u64) -> Option<&mut Operation> {
        let mut current = self.head.as_deref_mut();
        while let Some(entry) = current {
            if entry.id == id {
                return Some(&mut entry.operation);
            }
            current = entry.next.as_deref_mut();
        }
        None
    }
    pub(super) fn unlink(&mut self, id: u64) -> Option<Detached> {
        let mut link = &mut self.head;
        while link.as_ref().is_some_and(|entry| entry.id != id) {
            link = &mut link.as_mut().expect("present native entry").next;
        }
        let mut entry = link.take()?;
        *link = entry.next.take();
        Some(Detached(entry))
    }
    #[cfg(test)]
    fn address(&self, id: u64) -> usize {
        let mut current = self.head.as_deref();
        while let Some(entry) = current {
            if entry.id == id {
                return entry as *const Entry as usize;
            }
            current = entry.next.as_deref();
        }
        panic!("missing actual native entry")
    }
}
pub(super) struct Detached(Box<Entry>);
impl Detached {
    // This separate consuming boundary must physically unbox before original
    // control credit. No dynamic TDrop, ledger back-edge or permit cycle exists.
    #[allow(clippy::boxed_local)]
    #[inline(never)]
    fn unbox(entry: Box<Entry>) -> Entry {
        *entry
    }
    pub(super) fn destroy(self) -> Result<u64, PayloadMemoryError> {
        let entry = Self::unbox(self.0);
        let control = entry
            .operation
            .native
            .as_ref()
            .ok_or(PayloadMemoryError::Invariant)?
            .control;
        if entry.next.is_some()
            || entry.operation.open
            || entry.operation.leases != 0
            || entry.operation.reserved != control
        {
            return Err(PayloadMemoryError::Invariant);
        }
        let Entry {
            id: _,
            operation: _,
            next,
            original,
        } = entry;
        drop(next);
        drop(original); // real Entry Box AND every entry child have gone
        Ok(control)
    }
}
impl State {
    pub(super) fn operation_count(&self) -> usize {
        self.operations.len() + self.native.outstanding()
    }
    pub(super) fn operation(&self, id: u64) -> Option<&Operation> {
        self.operations.get(&id).or_else(|| self.native.get(id))
    }
    pub(super) fn operation_mut(&mut self, id: u64) -> Option<&mut Operation> {
        if let Some(operation) = self.operations.get_mut(&id) {
            Some(operation)
        } else {
            self.native.get_mut(id)
        }
    }
    pub(super) fn unlink_closed(
        &mut self,
        id: u64,
    ) -> Result<Option<Detached>, PayloadMemoryError> {
        let current = self.operation(id).ok_or(PayloadMemoryError::Invariant)?;
        if current.open || current.leases != 0 {
            return Ok(None);
        }
        if let Some(native) = &current.native {
            if current.reserved != native.control || native.ipc_reserved != 0 {
                return Err(PayloadMemoryError::Invariant);
            }
            self.native
                .unlink(id)
                .map(Some)
                .ok_or(PayloadMemoryError::Invariant)
        } else {
            if current.reserved != 0 {
                return Err(PayloadMemoryError::Invariant);
            }
            self.operations.remove(&id);
            Ok(None)
        }
    }
}
/// Data-only audit of this ONE actual constructor attempt. No context, current,
/// Source, permission or new operation can be extracted from it.
pub(crate) struct NativePreparationIdentity {
    ledger: Arc<PayloadMemoryLedger>,
    operation: u64,
}
impl NativePreparationIdentity {
    pub(crate) fn physically_retired(self) -> bool {
        self.ledger
            .update(|state| Ok(!state.fault && state.operation(self.operation).is_none()))
            .unwrap_or(false)
    }
    pub(crate) fn poison(&self) {
        let _ = self.ledger.update::<()>(|state| {
            state.fault = true;
            Err(PayloadMemoryError::Invariant)
        });
    }
}
impl ProjectionMemoryOwner {
    pub(crate) fn preparation_identity(&self) -> NativePreparationIdentity {
        NativePreparationIdentity {
            ledger: self.inner.context.ledger.clone(),
            operation: self.inner.context.operation,
        }
    }
}
impl PayloadMemoryLedger {
    #[cfg(test)]
    pub(crate) fn test_native_current_address(&self, context: &RetainedProjectionContext) -> usize {
        assert!(std::ptr::eq(self, Arc::as_ptr(&context.operation.ledger)));
        self.state
            .lock()
            .unwrap()
            .native
            .address(context.operation.operation)
    }
    #[cfg(test)]
    pub(crate) fn test_native_retire_observer(&self, observer: fn()) {
        *self.test_native_retire.lock().unwrap() = Some(observer);
    }
    pub(crate) fn native_current_entry_layout() -> Layout {
        Layout::new::<Entry>()
    }
    /// The actual authenticated native current moves the EXISTING issuer here
    /// once, before decoding. Delegated caps constrain this original operation;
    /// peer amounts never enlarge the same shared Worker limit/count. This
    /// method authenticates no Host pregrant and imports no Host payment; that
    /// separate actual caller remains closed until its full source gates pass.
    pub(crate) fn open_native_current(
        self: &Arc<Self>,
        cancellation: CancellationToken,
        live: u64,
        ipc: u64,
    ) -> Result<ProjectionMemoryOwner, PayloadMemoryError> {
        let control = Self::native_current_entry_layout().size() as u64;
        if live < control || live > self.limit || ipc == 0 || ipc > live {
            return Err(PayloadMemoryError::Capacity);
        }
        self.open_native_kind(cancellation.into(), Kind::Projection, (live, ipc), None)
            .map(|inner| ProjectionMemoryOwner { inner })
    }
    /// Same established Open-result issuer and caps. Replace its ordinary
    /// BTree bookkeeping with the SAME native intrusive Entry, paid by BOTH
    /// the actual original's constructor invoice and the existing Worker
    /// ledger before construction; neither one expands the other currency.
    pub(crate) fn open_native_hdfs_result_receiver(
        self: &Arc<Self>,
        original: &crate::NativeJobEventOriginal,
        actual: &crate::HdfsExecutionHandle,
        cancellation: crate::retained_current::ProjectionCancellation,
        origin: Arc<crate::timing::WorkerStageTiming>,
    ) -> Result<(OpenResultMemoryOwner, OpenResultReceiver), PayloadMemoryError> {
        if !original.belongs_to(actual) {
            return Err(PayloadMemoryError::Foreign);
        }
        actual
            .check_current()
            .map_err(|_| PayloadMemoryError::Canceled)?;
        let original = original
            .reserve_request_input(Self::native_current_entry_layout(), 0)
            .map_err(|_| PayloadMemoryError::Capacity)?;
        let inner = self.open_native_kind(
            cancellation,
            Kind::OpenResult,
            (self.limit, 0),
            Some(original),
        )?;
        let receiver = OpenResultReceiver {
            operation: inner.context.clone(),
            origin,
            _native_control: None,
        };
        Ok((OpenResultMemoryOwner { _inner: inner }, receiver))
    }
    fn open_native_kind(
        self: &Arc<Self>,
        cancellation: crate::retained_current::ProjectionCancellation,
        kind: Kind,
        limits: (u64, u64),
        original: Option<crate::native_job_events::NativeInputPayment>,
    ) -> Result<PayloadMemoryOwner, PayloadMemoryError> {
        let (live, ipc) = limits;
        let control = Self::native_current_entry_layout().size() as u64;
        if live < control
            || live > self.limit
            || ipc > live
            || (kind == Kind::Projection && (ipc == 0 || original.is_some()))
            || (kind == Kind::OpenResult && (ipc != 0 || original.is_none()))
            || kind == Kind::LiveReadResult
        {
            return Err(PayloadMemoryError::Foreign);
        }
        let operation = self.update(|state| {
            if state.fault {
                return Err(PayloadMemoryError::Invariant);
            }
            if state.closing || self.shutdown.is_cancelled() {
                return Err(PayloadMemoryError::Shutdown);
            }
            if cancellation.is_cancelled() {
                return Err(PayloadMemoryError::Canceled);
            }
            if state.operation_count() >= self.max_operations
                || control > self.limit.saturating_sub(state.reserved)
            {
                return Err(PayloadMemoryError::Capacity);
            }
            let id = state.next;
            let next = id.checked_add(1).ok_or(PayloadMemoryError::Invariant)?;
            let total = state
                .reserved
                .checked_add(control)
                .ok_or(PayloadMemoryError::Invariant)?;
            let count = state
                .native
                .count
                .checked_add(1)
                .ok_or(PayloadMemoryError::Invariant)?;
            // Genuine SAME-ledger debit BEFORE this actual Box constructor.
            // There is no PayloadPermit stored in the node pointing back here.
            state.reserved = total;
            state.peak = state.peak.max(total);
            state.native.count = count;
            state.next = next;
            state.native.head = Some(Box::new(Entry {
                id,
                operation: Operation {
                    kind,
                    open: true,
                    reserved: control,
                    leases: 0,
                    native: Some(Limits {
                        control,
                        live,
                        ipc,
                        ipc_reserved: 0,
                    }),
                },
                next: state.native.head.take(),
                original,
            }));
            Ok(id)
        })?;
        Ok(PayloadMemoryOwner {
            context: PayloadOperation {
                ledger: self.clone(),
                operation,
                cancellation,
                kind,
                native_deadline_ns: None,
            },
        })
    }
    pub(super) fn retire_detached(&self, detached: Option<Detached>) {
        let Some(detached) = detached else {
            return;
        };
        if std::thread::panicking() {
            let _ = self.update::<()>(|_| Err(PayloadMemoryError::Invariant));
            std::mem::forget(detached);
            return;
        }
        // No ledger mutex is held during real Box/resource destruction.
        let control = match detached.destroy() {
            Ok(control) => control,
            Err(_) => {
                let _ = self.update::<()>(|_| Err(PayloadMemoryError::Invariant));
                return;
            }
        };
        #[cfg(test)]
        {
            let hook = *self.test_native_retire.lock().unwrap();
            if let Some(hook) = hook
                && let Err(panic) = std::panic::catch_unwind(hook)
            {
                let _ = self.update::<()>(|_| Err(PayloadMemoryError::Invariant));
                std::panic::resume_unwind(panic);
            }
        }
        let _ = self.update(|state| {
            // Unknown/fault cannot return a control fee merely because a Box
            // disappeared; preserve the original debt for genuine Worker reap.
            if state.fault {
                return Err(PayloadMemoryError::Invariant);
            }
            let total = state
                .reserved
                .checked_sub(control)
                .ok_or(PayloadMemoryError::Invariant)?;
            let count = state
                .native
                .count
                .checked_sub(1)
                .ok_or(PayloadMemoryError::Invariant)?;
            state.reserved = total;
            state.native.count = count;
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ledger(bytes: u64, count: usize) -> Arc<PayloadMemoryLedger> {
        PayloadMemoryLedger::new(
            bytes,
            count,
            CancellationToken::new(),
            Arc::new(Notify::new()),
        )
    }
    #[test]
    fn exact_native_node_fee_competes_with_ordinary_values_and_same_global_slots_ids() {
        let control = PayloadMemoryLedger::native_current_entry_layout().size() as u64;
        let ledger = ledger(control + 8, 2);
        let ordinary = ledger.open(CancellationToken::new()).unwrap();
        let ordinary_bytes = ordinary.context().reserve(8).unwrap();
        let native = ledger
            .open_native_current(CancellationToken::new(), control + 8, 8)
            .unwrap();
        assert!(!ordinary.context().is_same_operation(&native.context()));
        assert_eq!(ledger.usage().operations, 2);
        assert_eq!(ledger.usage().reserved, control + 8);
        assert!(matches!(
            ledger.open(CancellationToken::new()),
            Err(PayloadMemoryError::Capacity)
        ));
        assert!(matches!(
            native.context().reserve(1),
            Err(PayloadMemoryError::Capacity)
        ));
        drop(ordinary_bytes);
        let value = native
            .context()
            .reserve_native_layout(Layout::array::<u8>(8).unwrap(), 8)
            .unwrap();
        assert!(matches!(
            ordinary.context().validate_permit(&value),
            Err(PayloadMemoryError::Foreign)
        ));
        drop(ordinary);
        drop(native);
        assert_eq!(ledger.usage().operations, 1);
        assert_eq!(ledger.usage().reserved, control + 8);
        drop(value);
        assert_eq!(ledger.usage().operations, 0);
        assert_eq!(ledger.usage().reserved, 0);
        assert!(!ledger.usage().fault);
    }
    #[test]
    fn independent_ipc_limit_refuses_without_enlarging_shared_current_or_allowing_ordinary_ipc() {
        let control = PayloadMemoryLedger::native_current_entry_layout().size() as u64;
        let ledger = ledger(control + 64, 2);
        let native = ledger
            .open_native_current(CancellationToken::new(), control + 64, 8)
            .unwrap();
        let context = native.context();
        let frame = context
            .reserve_native_layout(Layout::array::<u8>(8).unwrap(), 8)
            .unwrap();
        let before = ledger.usage();
        assert!(matches!(
            context.reserve_native_layout(Layout::array::<u8>(1).unwrap(), 1),
            Err(PayloadMemoryError::Capacity)
        ));
        assert_eq!(ledger.usage(), before);
        let non_ipc = context.reserve(1).unwrap();
        let ordinary = ledger.open(CancellationToken::new()).unwrap();
        assert!(matches!(
            ordinary
                .context()
                .reserve_native_layout(Layout::array::<u8>(1).unwrap(), 1),
            Err(PayloadMemoryError::Foreign)
        ));
        drop(native);
        assert_eq!(context.checkpoint(), Err(PayloadMemoryError::Closed));
        assert!(matches!(
            context.reserve(0),
            Err(PayloadMemoryError::Closed)
        ));
        drop(non_ipc);
        drop(frame);
        drop(ordinary);
        assert_eq!(ledger.usage().operations, 0);
        assert_eq!(ledger.usage().reserved, 0);
    }
    #[test]
    fn actual_native_entry_box_frees_outside_lock_before_control_fee_and_slot_return() {
        let control = PayloadMemoryLedger::native_current_entry_layout().size() as u64;
        let ledger = ledger(control + 8, 1);
        let native = ledger
            .open_native_current(CancellationToken::new(), control + 8, 8)
            .unwrap();
        let id = native.inner.context.operation;
        let address = ledger.state.lock().unwrap().native.address(id);
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(address, address);
        fn physically_freed() {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::both_freed(),
                "actual native entry Box must free before control credit"
            );
        }
        *ledger.test_native_retire.lock().unwrap() = Some(physically_freed);
        let context = native.context();
        let zero = context.reserve(0).unwrap();
        drop(native);
        assert!(!crate::hdfs_execution::tests::sender_deallocation::both_freed());
        assert_eq!(ledger.usage().reserved, control);
        assert_eq!(ledger.usage().operations, 1);
        drop(zero);
        assert!(crate::hdfs_execution::tests::sender_deallocation::both_freed());
        assert_eq!(ledger.usage().reserved, 0);
        assert_eq!(ledger.usage().operations, 0);
    }
    #[test]
    fn stopped_or_faulted_native_retirement_never_reopens_or_returns_unknown_control_credit() {
        let control = PayloadMemoryLedger::native_current_entry_layout().size() as u64;
        let ledger = ledger(control + 8, 1);
        let owner = ledger
            .open_native_current(CancellationToken::new(), control + 8, 8)
            .unwrap();
        let context = owner.context();
        let retained = context.reserve(1).unwrap();
        ledger.stop();
        assert_eq!(context.checkpoint(), Err(PayloadMemoryError::Shutdown));
        let _ = ledger.update::<()>(|_| Err(PayloadMemoryError::Invariant));
        drop(owner);
        drop(retained);
        assert!(ledger.usage().fault);
        assert_eq!(ledger.usage().reserved, control);
        assert_eq!(ledger.usage().operations, 1);
        assert!(matches!(
            ledger.open_native_current(CancellationToken::new(), control + 8, 8),
            Err(PayloadMemoryError::Invariant)
        ));
    }
}

#[cfg(test)]
mod native_open_receiver_tests {
    use super::*;
    std::thread_local! {
        static ORIGINAL_BYTES:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
        static ORIGINAL_CREDITS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
    }
    struct Observe;
    impl Drop for Observe {
        fn drop(&mut self) {
            crate::hdfs_bootstrap::set_subloan_credit_observer(None);
        }
    }
    fn before_original_credit(live: usize, ipc: usize) {
        if ipc == 0 && ORIGINAL_BYTES.with(|bytes| bytes.get()) == live {
            assert!(
                crate::hdfs_execution::tests::sender_deallocation::both_freed(),
                "actual receiver Entry System-free must precede original constructor credit"
            );
            ORIGINAL_CREDITS.with(|credits| credits.set(credits.get() + 1));
        }
    }
    #[test]
    fn actual_native_open_receiver_uses_same_ledger_slot_and_original_fee_until_last_permit() {
        let fixture = crate::job::tests::ReaderJoinFixture::new();
        let (mut keeper, cancellation_control) = fixture.bind_component_record_a();
        let original = fixture
            .runtime
            .native_event_original(1, "job-a")
            .unwrap()
            .unwrap();
        let control = PayloadMemoryLedger::native_current_entry_layout().size();
        let ledger = PayloadMemoryLedger::new(
            (control + 8) as u64,
            1,
            CancellationToken::new(),
            Arc::new(Notify::new()),
        );
        let before = fixture.bank.observed_source_subloans();
        let (owner, receiver) = ledger
            .open_native_hdfs_result_receiver(
                &original,
                &fixture.handle_a,
                CancellationToken::new().into(),
                Arc::new(crate::timing::WorkerStageTiming::default()),
            )
            .unwrap();
        let address = ledger
            .state
            .lock()
            .unwrap()
            .native
            .address(receiver.operation.operation);
        let _watch = crate::hdfs_execution::tests::sender_deallocation::watch_two(address, address);
        assert_eq!(
            fixture.bank.observed_source_subloans().0,
            before.0 + control
        );
        assert_eq!(ledger.usage().operations, 1);
        assert_eq!(ledger.usage().reserved, control as u64);
        assert!(
            ledger.state.lock().unwrap().operations.is_empty(),
            "native receiver cannot enter ordinary BTree"
        );
        let permit = receiver.reserve(8).unwrap();
        let paid = fixture.bank.observed_source_subloans();
        assert!(matches!(
            ledger.open_native_hdfs_result_receiver(
                &original,
                &fixture.handle_a,
                CancellationToken::new().into(),
                Arc::new(crate::timing::WorkerStageTiming::default()),
            ),
            Err(PayloadMemoryError::Capacity)
        ));
        assert_eq!(
            fixture.bank.observed_source_subloans(),
            paid,
            "refusal returns unused ctor invoice without a second Entry"
        );
        assert!(matches!(
            ledger.open_native_hdfs_result_receiver(
                &original,
                &fixture.handle_b,
                CancellationToken::new().into(),
                Arc::new(crate::timing::WorkerStageTiming::default()),
            ),
            Err(PayloadMemoryError::Foreign)
        ));
        drop(owner);
        assert_eq!(ledger.usage().operations, 1);
        assert_eq!(fixture.bank.observed_source_subloans(), paid);
        assert!(!crate::hdfs_execution::tests::sender_deallocation::both_freed());
        ORIGINAL_BYTES.with(|bytes| bytes.set(control));
        ORIGINAL_CREDITS.with(|credits| credits.set(0));
        crate::hdfs_bootstrap::set_subloan_credit_observer(Some(before_original_credit));
        let _observe = Observe;
        drop(permit);
        assert_eq!(ORIGINAL_CREDITS.with(|credits| credits.get()), 1);
        assert!(crate::hdfs_execution::tests::sender_deallocation::both_freed());
        assert_eq!(fixture.bank.observed_source_subloans(), before);
        assert_eq!(ledger.usage().operations, 0);
        assert_eq!(ledger.usage().reserved, 0);
        assert!(!ledger.usage().fault);
        drop(receiver);
        fixture.remove_component_record_a();
        drop(original);
        drop(cancellation_control);
        assert!(keeper.try_retire());
        assert!(!fixture.handle_a.usage().fault);
    }
}
