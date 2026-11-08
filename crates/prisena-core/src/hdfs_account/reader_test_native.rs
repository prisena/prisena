//! Named HD16 control metadata, charged to the already existing Reader task.
//! Live-only: no new current, account, future escrow or changed limit. A late
//! native alias may retain a loan, but cannot construct more controlled storage.
use super::*;
use reading::OriginalReaderHostTask;
use std::alloc::Layout;

/// Move-only same-original payment. The selected native source must destroy
/// its actual complete backing/outer shell before this loan is dropped.
pub struct NativeReaderTestLoan {
    payment: Option<Permit>,
    task: Option<OriginalReaderHostTask>,
}
impl NativeReaderTestLoan {
    pub(super) fn from_receipt_prepaid(
        task: &OriginalReaderHostTask,
        payment: Permit,
        layout: Layout,
        ipc: usize,
    ) -> BudgetResult<Self> {
        let expected = Live {
            bytes: layout
                .size()
                .checked_add(std::mem::size_of::<Permit>())
                .ok_or(BudgetFailure::Limit)?,
            ipc_bytes: ipc,
            ..Live::default()
        };
        if !payment.belongs_to(task.original()) || payment.claim() != expected {
            return Err(BudgetFailure::InvalidClaim);
        }
        Ok(Self {
            payment: Some(payment),
            task: Some(task.retain()),
        })
    }
    #[cfg(test)]
    pub(crate) fn belongs_to(&self, original: &OperationAccount) -> bool {
        self.payment
            .as_ref()
            .is_some_and(|payment| payment.belongs_to(original))
    }
    pub fn poison_original(&self) {
        if let Some(task) = &self.task {
            task.original().poison_reader_test_native();
        }
    }
}
impl Drop for NativeReaderTestLoan {
    fn drop(&mut self) {
        let Some(task) = self.task.take() else {
            return;
        };
        if std::thread::panicking() || task.original().snapshot().accounting_fault {
            task.original().poison_reader_test_native();
            std::mem::forget(self.payment.take());
            std::mem::forget(task);
            return;
        }
        #[cfg(all(
            feature = "host-test-support",
            feature = "hdfs-reader-test-barriers",
            target_os = "macos"
        ))]
        metadata_financial_credit_observer::before_credit();
        // This is a loan finalizer, never a native retirement observation.
        // The source-owned outside custodian has already freed its actual box.
        drop(self.payment.take());
        drop(task);
    }
}
/// One exact early Channel-construction scope, minted from the actual task
/// under its real Job/runner gate. It retains only the existing task Debt,
/// never RunnerControl/Workbench/Channel. It cannot spend after scope close.
/// Read-only original task identity/lifetime for the actual UI scope. It can
/// be compared only by the Core's real Job lookup and cannot create a payer.
pub struct NativeReaderTestChannelOriginal {
    task: OriginalReaderHostTask,
}
impl NativeReaderTestChannelOriginal {
    /// Read-only exact original comparison; it cannot create a payer, task,
    /// current or Source. Both references came from real original Task owners.
    pub fn is_same_original(&self, other: &Self) -> bool {
        self.task.belongs_to(other.task.original())
    }
    /// Exact originating Task debt, stronger than an operation-account echo.
    pub fn is_same_task_source(&self, other: &Self) -> bool {
        self.task.same_task(&other.task)
    }
    pub(crate) fn matches_actual_task(&self, task: &OriginalReaderHostTask) -> bool {
        self.task.same_task(task)
    }
    pub(crate) fn from_actual_task(task: &OriginalReaderHostTask) -> Self {
        Self {
            task: task.retain(),
        }
    }

    pub(crate) fn belongs_to(&self, original: &OperationAccount) -> bool {
        self.task.belongs_to(original)
    }
}
pub struct NativeReaderTestChannelAdoptionPayer {
    task: OriginalReaderHostTask,
    held_deadline_ns: Option<u64>,
}
impl NativeReaderTestChannelAdoptionPayer {
    pub fn matches_input_original(
        &self,
        original: &NativeReaderTestChannelOriginal,
    ) -> BudgetResult<bool> {
        self.task
            .within_reader_test_channel_finance(|| Ok(original.matches_actual_task(&self.task)))
    }
    /// Only the genuine already-open one-shot early finance may retain this
    /// same Task payer while constructing disjoint fixed input/Channel owners.
    /// All aliases close with that scope; no read-only original/echo/quantity
    /// can call this or reopen admission, deadline, Task or original allowance.
    pub fn retain_for_fixed_metadata_construction(&self) -> BudgetResult<Self> {
        self.task.within_reader_test_channel_finance(|| {
            Ok(Self {
                task: self.task.retain(),
                held_deadline_ns: self.held_deadline_ns,
            })
        })
    }
    pub fn original_reference(&self) -> BudgetResult<NativeReaderTestChannelOriginal> {
        self.task.within_reader_test_channel_finance(|| {
            Ok(NativeReaderTestChannelOriginal {
                task: self.task.retain(),
            })
        })
    }
    pub fn reserve_live(&self, layout: Layout, ipc: usize) -> BudgetResult<NativeReaderTestLoan> {
        self.task.within_reader_test_channel_finance(|| {
            if let Some(deadline) = self.held_deadline_ns
                && prisena_format_plugin_host::hdfs_reader_startup::reader_monotonic_ns()
                    .map_or(true, |now| now >= deadline)
            {
                return Err(BudgetFailure::Deadline);
            }
            self.task.reserve_reader_test_native(layout, ipc)
        })
    }
    pub fn poison_original(&self) {
        self.task.poison_reader_test_native();
    }
}
impl OriginalReaderHostTask {
    pub(crate) fn reader_test_channel_adoption_payer(
        &self,
        held_deadline_ns: Option<u64>,
    ) -> BudgetResult<NativeReaderTestChannelAdoptionPayer> {
        self.within_reader_test_channel_finance(|| {
            Ok(NativeReaderTestChannelAdoptionPayer {
                task: self.retain(),
                held_deadline_ns,
            })
        })
    }
}
impl OriginalReaderHostTask {
    pub(crate) fn reserve_reader_test_native(
        &self,
        layout: Layout,
        ipc: usize,
    ) -> BudgetResult<NativeReaderTestLoan> {
        self.checkpoint()?;
        if layout.size() == 0 || ipc > layout.size() {
            return Err(BudgetFailure::InvalidClaim);
        }
        // reserve_live pays inline Permit bookkeeping and checks unchanged
        // operation/aggregate caps before the caller constructs any backing.
        let payment = self.original().reserve_live(
            Live {
                bytes: layout.size(),
                ipc_bytes: ipc,
                ..Live::default()
            },
            Reservation::None,
        )?;
        Ok(NativeReaderTestLoan {
            payment: Some(payment),
            task: Some(self.retain()),
        })
    }
    pub(crate) fn poison_reader_test_native(&self) {
        self.original().poison_reader_test_native();
    }
}
impl OperationAccount {
    fn poison_reader_test_native(&self) {
        let mut aggregate = lock(&self.0.aggregate.state);
        let mut root = self.0.root.as_ref().map(|root| lock(&root.0.state));
        let mut operation = lock(&self.0.state);
        aggregate.fault = true;
        if let Some(root) = root.as_mut() {
            root.fault = true;
        }
        operation.fault = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;

    fn reading() -> reading::ReadingOperationAccount {
        use prisena_format_plugin_contract::hdfs_reader::{Budget, Operation};
        let started = Instant::now();
        HdfsAggregate::global()
            .begin_reading_operation(
                reading::FrozenReadingOperation::freeze(
                    started,
                    started + Duration::from_secs(15),
                    Budget {
                        operation: Operation::Open,
                        live_bytes: 8 * 1024 * 1024,
                        kerberos_bytes: 1024 * 1024,
                        decoded_dn_bytes: 1024,
                        socket_stream_bytes: 4096,
                        final_control_stream_bytes: 1024,
                        ipc_live_bytes: 1024 * 1024,
                        logical_calls_and_segments: 4,
                        physical_attempts: 4,
                        namenode_channels: 1,
                        datanode_attempts: 1,
                        queued_operations: 2,
                        owned_tasks: 2,
                        final_control_calls: 1,
                        final_control_attempts: 1,
                    },
                )
                .unwrap(),
            )
            .unwrap()
    }

    #[test]
    fn named_live_loan_uses_same_original_then_refuses_after_seal() {
        let _serial = TEST_LOCK.blocking_lock();
        let aggregate = HdfsAggregate::global();
        let mut reading = reading();
        let task = reading.test_reserve_reader_intention_task(4096).unwrap();
        let other = aggregate
            .begin_host_operation(Instant::now() + Duration::from_secs(15))
            .unwrap();
        let before = task.original().snapshot().live;
        let loan = task
            .reserve_reader_test_native(Layout::new::<[u8; 128]>(), 128)
            .unwrap();
        assert!(loan.payment.as_ref().unwrap().belongs_to(task.original()));
        assert!(!loan.payment.as_ref().unwrap().belongs_to(&other));
        assert_eq!(
            task.original().snapshot().live.bytes,
            before.bytes + 128 + std::mem::size_of::<Permit>()
        );
        assert_eq!(
            task.original().snapshot().live.ipc_bytes,
            before.ipc_bytes + 128
        );
        task.original().close_admission();
        let held = task.original().snapshot().live;
        assert!(matches!(
            task.reserve_reader_test_native(Layout::new::<u8>(), 1),
            Err(BudgetFailure::Closed)
        ));
        assert_eq!(task.original().snapshot().live, held);
        // Known destruction may still return a previously acquired loan after
        // seal. Sealing is neither physical free nor permission for new backing.
        drop(loan);
        assert_eq!(task.original().snapshot().live, before);
    }

    #[test]
    fn invalid_ipc_refuses_without_changing_same_original_debt() {
        let _serial = TEST_LOCK.blocking_lock();
        let mut reading = reading();
        let task = reading.test_reserve_reader_intention_task(4096).unwrap();
        let before = task.original().snapshot().live;
        assert!(matches!(
            task.reserve_reader_test_native(Layout::new::<u8>(), 2),
            Err(BudgetFailure::InvalidClaim)
        ));
        assert_eq!(task.original().snapshot().live, before);
    }

    #[test]
    fn actual_arc_shell_and_last_alias_precede_original_loan_retirement() {
        let _serial = TEST_LOCK.blocking_lock();
        struct Backing {
            _loan: NativeReaderTestLoan,
        }
        struct Outside(Option<Arc<Backing>>);
        impl Clone for Outside {
            fn clone(&self) -> Self {
                Self(Some(Arc::clone(self.0.as_ref().unwrap())))
            }
        }
        impl Drop for Outside {
            fn drop(&mut self) {
                if let Some(value) = self.0.take().and_then(Arc::into_inner) {
                    #[cfg(not(feature = "storage-browser-measurements"))]
                    assert!(crate::retained_ingress_allocator::watched_allocation_freed());
                    // ArcInner's real free has already happened. Only now may
                    // the contained original loan run its own finalizer.
                    drop(value);
                }
            }
        }
        let mut reading = reading();
        let task = reading.test_reserve_reader_intention_task(4096).unwrap();
        let before = task.original().snapshot().live;
        let (layout, offset) = Layout::new::<[usize; 2]>()
            .extend(Layout::new::<Backing>())
            .unwrap();
        let layout = layout.pad_to_align();
        let loan = task.reserve_reader_test_native(layout, 0).unwrap();
        let first = Outside(Some(Arc::new(Backing { _loan: loan })));
        let alias = first.clone();
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::watch_all(&[(
            Arc::as_ptr(first.0.as_ref().unwrap()) as usize - offset,
            layout,
        )]);
        #[cfg(feature = "storage-browser-measurements")]
        let _ = offset;
        task.original().close_admission();
        let held = task.original().snapshot().live;
        drop(first);
        assert_eq!(task.original().snapshot().live, held);
        #[cfg(not(feature = "storage-browser-measurements"))]
        assert!(!crate::retained_ingress_allocator::watched_allocation_freed());
        drop(alias);
        assert_eq!(task.original().snapshot().live, before);
        #[cfg(not(feature = "storage-browser-measurements"))]
        crate::retained_ingress_allocator::clear();
    }
}

/// Component-only financial fixture using the real original account, intention
/// Task and one-shot constructor finance. It creates no source qualification,
/// accepted Job, runtime task or native retirement fact. Not selected in product.
#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
pub struct NativeMetadataFinancialFixture {
    _reading: reading::ReadingOperationAccount,
    task: OriginalReaderHostTask,
}
#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
impl NativeMetadataFinancialFixture {
    pub fn new() -> BudgetResult<Self> {
        use prisena_format_plugin_contract::hdfs_reader::{Budget, Operation};
        let started = Instant::now();
        let budget = Budget {
            operation: Operation::Open,
            live_bytes: 8 * 1024 * 1024,
            kerberos_bytes: 1024 * 1024,
            decoded_dn_bytes: 1024,
            socket_stream_bytes: 4096,
            final_control_stream_bytes: 1024,
            ipc_live_bytes: 1024 * 1024,
            logical_calls_and_segments: 4,
            physical_attempts: 4,
            namenode_channels: 1,
            datanode_attempts: 1,
            queued_operations: 2,
            owned_tasks: 2,
            final_control_calls: 1,
            final_control_attempts: 1,
        };
        let mut reading = HdfsAggregate::global().begin_reading_operation(
            reading::FrozenReadingOperation::freeze(
                started,
                started + Duration::from_secs(60),
                budget,
            )?,
        )?;
        let task = reading.test_reserve_reader_intention_task(4096)?;
        Ok(Self {
            _reading: reading,
            task,
        })
    }
    pub fn with_constructor_finance<T>(
        &self,
        build: impl FnOnce(&NativeReaderTestChannelAdoptionPayer) -> T,
    ) -> BudgetResult<T> {
        let finance = self.task.begin_reader_test_channel_before_attempt()?;
        let payer = self.task.reader_test_channel_adoption_payer(None)?;
        let result = build(&payer);
        drop(payer);
        drop(finance);
        Ok(result)
    }
    pub fn snapshot(&self) -> OperationSnapshot {
        self.task.original().snapshot()
    }
    pub fn close_admission(&self) {
        self.task.original().close_admission();
    }
}

// Thread-local component oracle cannot observe unrelated parallel test loans.
// Const non-dropping TLS calls no allocator and acquires no observer lock.
#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
mod metadata_financial_credit_observer {
    std::thread_local! {static OBSERVER:std::cell::Cell<Option<fn()>>=const{std::cell::Cell::new(None)};}
    pub(super) fn before_credit() {
        if let Some(callback) = OBSERVER.with(std::cell::Cell::get) {
            callback();
        }
    }
    pub(super) fn replace(callback: Option<fn()>) {
        OBSERVER.with(|observer| observer.set(callback));
    }
}
#[cfg(all(
    feature = "host-test-support",
    feature = "hdfs-reader-test-barriers",
    target_os = "macos"
))]
impl NativeMetadataFinancialFixture {
    /// Test oracle called after caller-owned physical frees and before a real
    /// native loan's original debit returns. Never installed in product.
    pub fn set_credit_observer(callback: Option<fn()>) {
        metadata_financial_credit_observer::replace(callback);
    }
}
