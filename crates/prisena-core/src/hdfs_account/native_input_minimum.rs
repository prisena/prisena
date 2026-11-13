//! Actual original pre-Task debit for one fixed native receipt + its independent
//! static refusal. No new account, actor, queue, limit, currency or Some source.
use super::reading::OriginalReaderHostTask;
use super::*;
use std::{alloc::Layout, sync::Mutex};
pub const NATIVE_INPUT_MINIMUM_REQUESTS: usize = 14;
/// Read-only finite source inventory. Selected caller obtains these exact
/// requests from the actual Wry receipt source, not a WebView descriptor/Role.
/// Consuming callee independently checks each ordered actual Layout/IPC.
pub struct NativeInputMinimumQuote {
    requests: [(Layout, usize); NATIVE_INPUT_MINIMUM_REQUESTS],
}
impl NativeInputMinimumQuote {
    pub fn from_selected_source(
        requests: [(Layout, usize); NATIVE_INPUT_MINIMUM_REQUESTS],
    ) -> BudgetResult<Self> {
        for (index, (layout, ipc)) in requests.iter().enumerate() {
            if layout.size() == 0 || *ipc > layout.size() || (index != 4 && *ipc != 0) {
                return Err(BudgetFailure::InvalidClaim);
            }
        }
        Ok(Self { requests })
    }
}
struct State {
    requests: [(Layout, usize); NATIVE_INPUT_MINIMUM_REQUESTS],
    permits: [Option<Permit>; NATIVE_INPUT_MINIMUM_REQUESTS],
    next: usize,
}
/// Affine money, reserved before issuing the original Task. The fixed local
/// Option moves this SAME reservation into its exact source callee; it never
/// checks only remaining balance and never makes a replacement account.
pub struct NativeInputMinimumPrepayment {
    #[cfg(all(test, not(feature = "storage-browser-measurements")))]
    constructor_generation: usize,
    state: Option<Mutex<State>>,
    task: Option<OriginalReaderHostTask>,
    control: Option<Permit>,
}
impl NativeInputMinimumPrepayment {
    pub(crate) fn reserve(
        original: &OperationAccount,
        quote: NativeInputMinimumQuote,
    ) -> BudgetResult<Self> {
        let control_bytes = std::mem::size_of::<Self>()
            .checked_add(MUTEX_BACKING_BYTES)
            .ok_or(BudgetFailure::Limit)?;
        let mut bytes = control_bytes;
        let mut ipc = 0usize;
        for (layout, share) in quote.requests {
            bytes = bytes
                .checked_add(layout.size())
                .and_then(|n| n.checked_add(std::mem::size_of::<Permit>()))
                .ok_or(BudgetFailure::Limit)?;
            ipc = ipc.checked_add(share).ok_or(BudgetFailure::Limit)?;
        }
        // reserve_live adds one actual controller Permit bookkeeping. Fourteen
        // other actual Permit slots were included above before their split.
        let mut remaining = original.reserve_live(
            Live {
                bytes,
                ipc_bytes: ipc,
                ..Live::default()
            },
            Reservation::None,
        )?;
        let mut permits = std::array::from_fn(|_| None);
        for (index, (layout, share)) in quote.requests.iter().copied().enumerate() {
            let claim = Live {
                bytes: layout
                    .size()
                    .checked_add(std::mem::size_of::<Permit>())
                    .ok_or(BudgetFailure::Limit)?,
                ipc_bytes: share,
                ..Live::default()
            };
            let (next, rest) = remaining
                .split_native_format(claim)
                .map_err(|(error, _same)| error)?;
            permits[index] = Some(next);
            remaining = rest;
        }
        Ok(Self {
            #[cfg(all(test, not(feature = "storage-browser-measurements")))]
            constructor_generation: crate::retained_ingress_allocator::minimum_backend::generation(
            ),
            state: Some(Mutex::new(State {
                requests: quote.requests,
                permits,
                next: 0,
            })),
            task: None,
            control: Some(remaining),
        })
    }
    pub(crate) fn bind_task(
        mut self,
        task: &OriginalReaderHostTask,
    ) -> BudgetResult<NativeInputMinimumPayer> {
        if self
            .control
            .as_ref()
            .is_none_or(|payment| !payment.belongs_to(task.original()))
        {
            return Err(BudgetFailure::InvalidClaim);
        }
        self.task = Some(task.retain());
        Ok(NativeInputMinimumPayer(self))
    }
}
impl Drop for NativeInputMinimumPrepayment {
    fn drop(&mut self) {
        if std::thread::panicking() {
            if let Some(task) = &self.task {
                task.poison_reader_test_native();
            }
            std::mem::forget(self.state.take());
            std::mem::forget(self.task.take());
            std::mem::forget(self.control.take());
            return;
        }
        let state = self
            .state
            .take()
            .expect("one fixed receipt controller")
            .into_inner();
        match state {
            Ok(state) => drop(state),
            Err(poison) => {
                if let Some(task) = &self.task {
                    task.poison_reader_test_native();
                }
                std::mem::forget(poison.into_inner());
                std::mem::forget(self.task.take());
                std::mem::forget(self.control.take());
                return;
            }
        }
        drop(self.task.take());
        #[cfg(all(test, not(feature = "storage-browser-measurements")))]
        crate::retained_ingress_allocator::minimum_backend::before_controller_return(
            self.constructor_generation,
        );
        drop(self.control.take());
    }
}
/// Consumes only the already-debited, source-ordered fixed receipt requests.
/// Admission close cannot erase those owned obligations or prevent its paid
/// static refusal; no new reserve, account or future allowance occurs here.
pub struct NativeInputMinimumPayer(NativeInputMinimumPrepayment);
impl NativeInputMinimumPayer {
    pub fn original_reference(&self) -> BudgetResult<NativeReaderTestChannelOriginal> {
        let task = self.0.task.as_ref().ok_or(BudgetFailure::Closed)?;
        Ok(NativeReaderTestChannelOriginal::from_actual_task(task))
    }
    pub fn take_reserved(&self, layout: Layout, ipc: usize) -> BudgetResult<NativeReaderTestLoan> {
        let task = self.0.task.as_ref().ok_or(BudgetFailure::Closed)?;
        let mut state = self
            .0
            .state
            .as_ref()
            .ok_or(BudgetFailure::Closed)?
            .lock()
            .map_err(|_| BudgetFailure::Accounting)?;
        let index = state.next;
        if index >= NATIVE_INPUT_MINIMUM_REQUESTS {
            return Err(BudgetFailure::Closed);
        }
        if state.requests[index] != (layout, ipc) {
            return Err(BudgetFailure::InvalidClaim);
        }
        let payment = state.permits[index].take().ok_or(BudgetFailure::Closed)?;
        state.next += 1;
        NativeReaderTestLoan::from_receipt_prepaid(task, payment, layout, ipc)
    }
    pub fn poison_original(&self) {
        if let Some(task) = &self.0.task {
            task.poison_reader_test_native();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
    use crate::hdfs_account::reading::{FrozenReadingOperation, ReadingOperationAccount};
    use prisena_format_plugin_contract::hdfs_reader::{Budget, Operation};
    pub(super) fn reading() -> ReadingOperationAccount {
        let now = Instant::now();
        HdfsAggregate::global()
            .begin_reading_operation(
                FrozenReadingOperation::freeze(
                    now,
                    now + Duration::from_secs(60),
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
    // Financial conservation only: this synthetic inventory is not a Wry recipe,
    // HDFS Source/current/profile or a native capability/Reader qualifier.
    pub(super) fn requests() -> [(Layout, usize); 14] {
        let mut requests = [(Layout::new::<[u8; 64]>(), 0); 14];
        requests[4] = (Layout::new::<[u8; 512]>(), 512);
        requests
    }
    #[test]
    fn native_input_minimum_real_original_is_debited_before_task_then_exact_callee_consumes_same_money_after_close()
     {
        let _serial = TEST_LOCK.blocking_lock();
        let mut reading = reading();
        let account = reading.preparation_account().clone();
        let before = account.snapshot();
        let requests = requests();
        let minimum = NativeInputMinimumPrepayment::reserve(
            &account,
            NativeInputMinimumQuote::from_selected_source(requests).unwrap(),
        )
        .unwrap();
        let paid = account.snapshot();
        assert!(paid.live.bytes > before.live.bytes);
        assert_eq!(
            paid.live.tasks, before.live.tasks,
            "actual minimum debit precedes Task issuance"
        );
        let task = reading
            .test_reserve_reader_intention_task(
                crate::connection_registry::hdfs_access::reader_runner::selected_runner_bytes()
                    .unwrap(),
            )
            .unwrap();
        let issued = account.snapshot();
        assert_eq!(issued.live.tasks, before.live.tasks + 1);
        let payer = minimum.bind_task(&task).unwrap();
        let before_foreign = account.snapshot();
        assert!(matches!(
            payer.take_reserved(Layout::new::<[u8; 63]>(), 0),
            Err(BudgetFailure::InvalidClaim)
        ));
        assert_eq!(
            account.snapshot().live,
            before_foreign.live,
            "foreign request neither consumes nor refunds actual original debit"
        );
        assert_eq!(account.snapshot().assigned, before_foreign.assigned);
        assert_eq!(account.snapshot().spent, before_foreign.spent);
        assert_eq!(
            account.snapshot().admission_closed,
            before_foreign.admission_closed
        );
        assert_eq!(
            account.snapshot().accounting_fault,
            before_foreign.accounting_fault
        );
        account.close_admission();
        let closed = account.snapshot();
        let mut loans = std::array::from_fn::<_, 14, _>(|_| None);
        for (index, (layout, ipc)) in requests.into_iter().enumerate() {
            loans[index] = Some(payer.take_reserved(layout, ipc).unwrap());
            assert_eq!(
                account.snapshot().live,
                closed.live,
                "only same-original ownership move, never new admission/credit after close"
            );
        }
        assert!(matches!(
            payer.take_reserved(requests[0].0, 0),
            Err(BudgetFailure::Closed)
        ));
        drop(payer);
        let after_payer = account.snapshot();
        assert!(after_payer.live.bytes < closed.live.bytes);
        assert_eq!(after_payer.live.tasks, before.live.tasks + 1);
        assert_eq!(after_payer.assigned, closed.assigned);
        assert_eq!(after_payer.spent, closed.spent);
        drop(task);
        assert_eq!(
            account.snapshot().live.tasks,
            before.live.tasks + 1,
            "every actual issued loan retains original Task debt"
        );
        drop(loans);
        assert_eq!(account.snapshot().live, before.live);
        assert!(!account.snapshot().accounting_fault);
    }
    #[test]
    fn native_input_minimum_refusal_is_before_any_task_and_unbound_drop_returns_actual_whole_reserve()
     {
        let _serial = TEST_LOCK.blocking_lock();
        let reading = reading();
        let account = reading.preparation_account().clone();
        let before = account.snapshot();
        let mut oversized = requests();
        oversized[0] = (Layout::array::<u8>(128 * 1024 * 1024).unwrap(), 0);
        assert!(matches!(
            NativeInputMinimumPrepayment::reserve(
                &account,
                NativeInputMinimumQuote::from_selected_source(oversized).unwrap()
            ),
            Err(BudgetFailure::Limit)
        ));
        assert_eq!(account.snapshot().live, before.live);
        assert_eq!(account.snapshot().live.tasks, before.live.tasks);
        assert_eq!(account.snapshot().assigned, before.assigned);
        assert_eq!(account.snapshot().spent, before.spent);
        let minimum = NativeInputMinimumPrepayment::reserve(
            &account,
            NativeInputMinimumQuote::from_selected_source(requests()).unwrap(),
        )
        .unwrap();
        let held = account.snapshot();
        assert!(held.live.bytes > before.live.bytes);
        assert_eq!(held.live.tasks, before.live.tasks);
        account.close_admission();
        drop(minimum);
        assert_eq!(account.snapshot().live, before.live);
        assert!(!account.snapshot().accounting_fault);
    }
}

#[cfg(all(test, not(feature = "storage-browser-measurements")))]
mod actual_controller_backend_tests {
    use super::*;
    use crate::connection_registry::hdfs_access::tests::TEST_LOCK;
    use crate::retained_ingress_allocator::minimum_backend as oracle;
    #[test]
    fn native_input_minimum_actual_controller_mutex_backend_retires_before_control_loan() {
        let _serial = TEST_LOCK.blocking_lock();
        let mut reading = super::tests::reading();
        let account = reading.preparation_account().clone();
        let before = account.snapshot().live;
        let epoch = oracle::begin();
        let requests = super::tests::requests();
        let minimum = oracle::capture(|| {
            NativeInputMinimumPrepayment::reserve(
                &account,
                NativeInputMinimumQuote::from_selected_source(requests).unwrap(),
            )
            .unwrap()
        });
        assert_eq!(account.snapshot().live.tasks, before.tasks);
        let task = reading
            .test_reserve_reader_intention_task(
                crate::connection_registry::hdfs_access::reader_runner::selected_runner_bytes()
                    .unwrap(),
            )
            .unwrap();
        let payer = minimum.bind_task(&task).unwrap();
        let first = oracle::capture(|| payer.take_reserved(requests[0].0, requests[0].1).unwrap());
        account.close_admission();
        drop(first);
        drop(payer);
        let (heaps, bytes) = oracle::end(epoch);
        assert!(
            bytes <= MUTEX_BACKING_BYTES,
            "actual captured backend exceeds old bounded accounting quantity, never widen silently"
        );
        drop(task);
        assert_eq!(account.snapshot().live, before);
        assert!(!account.snapshot().accounting_fault);
        eprintln!(
            "ACTUAL_MINIMUM_CONTROLLER_SYSTEM heaps={heaps} bytes={bytes} actualFreeBeforePermit=true inlineMutexIsNotAHeapReceipt=true"
        );
    }
}
