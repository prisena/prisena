//! Synthetic paid Arrow values exercise only the neutral lifecycle hook.
//! This supplies no native decoder, control Layout or row-admission proof.
use super::*;
use std::ptr::NonNull;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use datafusion::arrow::array::{ArrayRef, UInt64Array};
use datafusion::arrow::buffer::{Buffer, ScalarBuffer};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::execution::memory_pool::{
    GreedyMemoryPool, MemoryConsumer, MemoryPool, MemoryReservation,
};
use prisena_format_worker_runtime::{QueryMemoryError, QueryMemoryLedger};
use prisena_plugin_sdk::adapter::{GuardFuture, QueryCatalog, UnguardedTable};

const PAID_BYTES: usize = 4096;

struct Payload {
    value: [u64; 1],
    dropped: Arc<AtomicBool>,
}
impl Drop for Payload {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

struct Consumer {
    batch: Option<RecordBatch>,
    dropped: Arc<AtomicBool>,
}
impl Drop for Consumer {
    fn drop(&mut self) {
        drop(self.batch.take());
        self.dropped.store(true, Ordering::SeqCst);
    }
}

struct PaidRetirement {
    anchor: Mutex<Option<Buffer>>,
    reservation: Mutex<Option<MemoryReservation>>,
    payload_dropped: Arc<AtomicBool>,
    consumer_dropped: Arc<AtomicBool>,
    runtime_closed: Arc<AtomicBool>,
    calls: AtomicUsize,
    fail: bool,
    panic: bool,
}
impl QueryValueRetirement for PaidRetirement {
    fn retire_after_consumers(&self) -> Result<(), AdapterFailure> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        assert!(self.consumer_dropped.load(Ordering::SeqCst));
        assert!(self.runtime_closed.load(Ordering::SeqCst));
        assert!(!self.payload_dropped.load(Ordering::SeqCst));
        if self.panic {
            panic!("synthetic retirement panic");
        }
        let mut slot = self.anchor.lock().unwrap();
        if self.fail || slot.as_ref().unwrap().strong_count() != 1 {
            return Err(AdapterFailure::new("valuesStillAliased", "query"));
        }
        let buffer = slot.take().unwrap();
        drop(slot);
        drop(buffer);
        assert!(self.payload_dropped.load(Ordering::SeqCst));
        // The real original pool reservation survives synchronous destruction.
        drop(self.reservation.lock().unwrap().take());
        Ok(())
    }
}

struct Fixture {
    ledger: Arc<QueryMemoryLedger>,
    account: QueryMemoryAccount,
    retirement: Arc<PaidRetirement>,
    consumer: Consumer,
}
fn fixture(fail: bool, panic: bool) -> Fixture {
    let ledger = Arc::new(QueryMemoryLedger::default());
    ledger.activate(Some(PAID_BYTES as u64)).unwrap();
    let account = ledger.open("value-retirement").unwrap();
    let local: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(PAID_BYTES));
    let pool: Arc<dyn MemoryPool> = Arc::new(crate::query_memory::QueryMemoryPool::new(
        local,
        account.clone(),
    ));
    let reservation = MemoryConsumer::new("SyntheticRetainedValues").register(&pool);
    reservation.try_grow(PAID_BYTES).unwrap();
    let payload_dropped = Arc::new(AtomicBool::new(false));
    let consumer_dropped = Arc::new(AtomicBool::new(false));
    let payload = Arc::new(Payload {
        value: [42],
        dropped: Arc::clone(&payload_dropped),
    });
    let pointer = NonNull::from(&payload.value).cast::<u8>();
    // SAFETY: Payload owns aligned immutable bytes. Its Arc is moved into the
    // custom allocation and retained by every Buffer alias/slice.
    let buffer = unsafe { Buffer::from_custom_allocation(pointer, 8, payload) };
    let array = UInt64Array::new(ScalarBuffer::new(buffer.clone(), 0, 1), None);
    let batch = RecordBatch::try_new(
        Arc::new(Schema::new(vec![Field::new(
            "value",
            DataType::UInt64,
            false,
        )])),
        vec![Arc::new(array) as ArrayRef],
    )
    .unwrap();
    Fixture {
        ledger,
        account,
        retirement: Arc::new(PaidRetirement {
            anchor: Mutex::new(Some(buffer)),
            reservation: Mutex::new(Some(reservation)),
            payload_dropped,
            consumer_dropped: Arc::clone(&consumer_dropped),
            runtime_closed: Arc::new(AtomicBool::new(true)),
            calls: AtomicUsize::new(0),
            fail,
            panic,
        }),
        consumer: Consumer {
            batch: Some(batch),
            dropped: consumer_dropped,
        },
    }
}
fn encoded() -> AdapterResult {
    AdapterResult {
        private_result: vec![42],
        published_session_id: None,
        query_run: None,
        generation_result: None,
    }
}

#[test]
fn legacy_guard_keeps_the_optional_value_hook_absent() {
    assert!(UnguardedTable.value_retirement().is_none());
}

#[test]
fn original_payment_outlives_retained_consumers_and_synchronous_anchor_destruction() {
    let Fixture {
        ledger,
        account,
        retirement,
        consumer,
    } = fixture(false, false);
    let observe = Arc::clone(&retirement);
    let original = account.clone();
    let result = retire_after_query(retirement, account.clone(), move || {
        let _consumer = consumer;
        assert_eq!(observe.calls.load(Ordering::SeqCst), 0);
        assert_eq!(original.reserved(), PAID_BYTES as u64);
        Ok(encoded())
    })
    .unwrap();
    assert_eq!(result.private_result, [42]);
    assert_eq!(ledger.usage().reserved, 0);
    account.verify_zero().unwrap();
    account.close().unwrap();
}

#[test]
fn cancellation_and_encoding_failure_drop_values_before_retirement_and_keep_the_cause() {
    for failure in [
        AdapterFailure::canceled(),
        AdapterFailure::new("frameLimit", "query"),
    ] {
        let Fixture {
            account,
            retirement,
            consumer,
            ..
        } = fixture(false, false);
        let expected = failure.clone();
        let observe = Arc::clone(&retirement);
        assert_eq!(
            retire_after_query(retirement, account.clone(), move || {
                let _consumer = consumer;
                Err(failure)
            })
            .err()
            .unwrap(),
            expected,
        );
        assert_eq!(observe.calls.load(Ordering::SeqCst), 1);
        account.verify_zero().unwrap();
        account.close().unwrap();
    }
}

#[test]
fn original_work_panic_retires_values_then_resumes_the_same_panic() {
    let Fixture {
        account,
        retirement,
        consumer,
        ..
    } = fixture(false, false);
    let observe = Arc::clone(&retirement);
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = retire_after_query(retirement, account.clone(), move || {
            let _consumer = consumer;
            std::panic::panic_any(37_u32);
        });
    }))
    .unwrap_err();
    assert_eq!(*panic.downcast::<u32>().unwrap(), 37);
    assert_eq!(observe.calls.load(Ordering::SeqCst), 1);
    account.verify_zero().unwrap();
    account.close().unwrap();
}

#[test]
fn remaining_raw_alias_or_hook_failure_fences_the_original_ledger_before_owner_drop() {
    for fail in [false, true] {
        let Fixture {
            ledger,
            account,
            retirement,
            consumer,
        } = fixture(fail, false);
        let raw_alias =
            (!fail).then(|| retirement.anchor.lock().unwrap().as_ref().unwrap().slice(0));
        assert_eq!(
            retire_after_query(retirement, account.clone(), move || {
                let _consumer = consumer;
                Ok(encoded())
            })
            .err()
            .unwrap(),
            AdapterFailure::new("queryValueRetirementFailed", "query"),
        );
        assert!(ledger.usage().fault);
        assert_eq!(ledger.usage().reserved, PAID_BYTES as u64);
        drop(raw_alias);
        assert_eq!(ledger.usage().reserved, PAID_BYTES as u64);
        assert!(ledger.open("cannot-reuse-faulted-epoch").is_err());
        assert_eq!(account.verify_zero(), Err(QueryMemoryError::Invariant));
        assert_eq!(account.close(), Err(QueryMemoryError::Invariant));
    }
}

#[test]
fn retirement_panic_is_an_account_fault_and_cannot_publish_encoded_success() {
    let Fixture {
        ledger,
        account,
        retirement,
        consumer,
    } = fixture(false, true);
    assert_eq!(
        retire_after_query(retirement, account.clone(), move || {
            let _consumer = consumer;
            Ok(encoded())
        })
        .err()
        .unwrap(),
        AdapterFailure::new("queryValueRetirementFailed", "query"),
    );
    assert!(ledger.usage().fault);
    assert_eq!(ledger.usage().reserved, PAID_BYTES as u64);
}

struct SourceProbe(Arc<AtomicBool>);
impl QueryTableGuard for SourceProbe {
    fn request_stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async { Ok(()) })
    }
    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        AdapterFailure::new(code, subject)
    }
}
struct RuntimeCapture {
    runtime: Option<tokio::runtime::Runtime>,
    stopped: Arc<AtomicBool>,
    stopped_before_join: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
}
impl Drop for RuntimeCapture {
    fn drop(&mut self) {
        self.stopped_before_join
            .store(self.stopped.load(Ordering::SeqCst), Ordering::SeqCst);
        drop(self.runtime.take());
        self.closed.store(true, Ordering::SeqCst);
    }
}

#[test]
fn source_stop_local_precedes_unwinding_the_owned_runtime_capture() {
    let Fixture {
        account,
        retirement,
        consumer,
        ..
    } = fixture(false, false);
    let stopped = Arc::new(AtomicBool::new(false));
    let binding = QueryBinding::Schemas(QueryCatalog {
        tables: vec![],
        source_revision: "revision".into(),
        revision_id: "revision".into(),
        binding_profile_id: "target.synthetic-retirement.v1",
        guard: Arc::new(SourceProbe(Arc::clone(&stopped))),
    });
    let stop = StopQuerySource::new(&binding);
    retirement.runtime_closed.store(false, Ordering::SeqCst);
    let stopped_before_join = Arc::new(AtomicBool::new(false));
    let native_runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let entered = Arc::new(AtomicBool::new(false));
    let task_entered = Arc::clone(&entered);
    let task_stopped = Arc::clone(&stopped);
    native_runtime.spawn_blocking(move || {
        task_entered.store(true, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !task_stopped.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !entered.load(Ordering::SeqCst) {
        assert!(std::time::Instant::now() < deadline);
        std::thread::yield_now();
    }
    let runtime = RuntimeCapture {
        runtime: Some(native_runtime),
        stopped: Arc::clone(&stopped),
        stopped_before_join: Arc::clone(&stopped_before_join),
        closed: Arc::clone(&retirement.runtime_closed),
    };
    let panic = catch_unwind(AssertUnwindSafe(|| {
        let _ = retire_after_query(retirement, account.clone(), move || {
            let _stop = stop;
            let _consumer = consumer;
            std::hint::black_box(&runtime);
            std::panic::panic_any(41_u32);
        });
    }))
    .unwrap_err();
    assert_eq!(*panic.downcast::<u32>().unwrap(), 41);
    assert!(stopped.load(Ordering::SeqCst));
    assert!(stopped_before_join.load(Ordering::SeqCst));
    account.verify_zero().unwrap();
    account.close().unwrap();
}

#[test]
fn rejected_binding_stops_sources_and_drops_consumers_before_value_retirement() {
    let Fixture {
        account,
        retirement,
        consumer,
        ..
    } = fixture(false, false);
    let stopped = Arc::new(AtomicBool::new(false));
    let binding = QueryBinding::Schemas(QueryCatalog {
        tables: vec![],
        source_revision: "revision".into(),
        revision_id: "revision".into(),
        binding_profile_id: "target.synthetic-retirement.v1",
        guard: Arc::new(SourceProbe(Arc::clone(&stopped))),
    });
    let stop = StopQuerySource::new(&binding);
    let failure = retire_after_query(retirement, account.clone(), move || {
        let _stop = stop;
        let _consumer = consumer;
        crate::query_registration::BoundQueryBinding::admit(
            binding,
            prisena_format_plugin_contract::QueryTableLayoutV1::DataWithMetadata,
        )?;
        Ok(encoded())
    })
    .err()
    .unwrap();
    assert_eq!(
        failure,
        AdapterFailure::new("queryTableLayoutMismatch", "query")
    );
    assert!(stopped.load(Ordering::SeqCst));
    account.verify_zero().unwrap();
    account.close().unwrap();
}
