//! Private continuation ordering, not a native reader or Layout proof.
use super::*;
use datafusion::arrow::buffer::Buffer;
use datafusion::execution::memory_pool::{
    GreedyMemoryPool, MemoryConsumer, MemoryPool, MemoryReservation,
};
use prisena_format_worker_runtime::QueryMemoryLedger;
use prisena_plugin_sdk::adapter::{GuardFuture, QueryCatalog};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Default)]
struct Observed {
    consumer: AtomicBool,
    runtime: AtomicBool,
    stopped: AtomicBool,
    source_stopped_before_runtime: AtomicBool,
    value_after_consumers: AtomicBool,
}
struct Values {
    buffer: Option<Buffer>,
    reservation: Option<MemoryReservation>,
    observed: Arc<Observed>,
}
impl Drop for Values {
    fn drop(&mut self) {
        self.observed.value_after_consumers.store(
            self.observed.consumer.load(Ordering::SeqCst)
                && self.observed.runtime.load(Ordering::SeqCst),
            Ordering::SeqCst,
        );
        // Physical buffer deallocation precedes the original real reservation.
        drop(self.buffer.take());
        drop(self.reservation.take());
    }
}
struct Consumer {
    buffer: Option<Buffer>,
    observed: Arc<Observed>,
}
impl Drop for Consumer {
    fn drop(&mut self) {
        drop(self.buffer.take());
        self.observed.consumer.store(true, Ordering::SeqCst);
    }
}
struct Runtime {
    runtime: Option<tokio::runtime::Runtime>,
    observed: Arc<Observed>,
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.observed.source_stopped_before_runtime.store(
            self.observed.stopped.load(Ordering::SeqCst),
            Ordering::SeqCst,
        );
        drop(self.runtime.take());
        self.observed.runtime.store(true, Ordering::SeqCst);
    }
}
fn output() -> AdapterResult {
    AdapterResult {
        private_result: vec![42].into(),
        published_session_id: None,
        query_run: None,
        generation_result: None,
    }
}
#[test]
fn canonical_same_owner_follows_all_owned_consumers_on_success_failure_and_unwind() {
    for outcome in 0..3 {
        let ledger = Arc::new(QueryMemoryLedger::default());
        ledger.activate(Some(4096)).unwrap();
        let account = ledger.open("owned-continuation").unwrap();
        let pool: Arc<dyn MemoryPool> = Arc::new(crate::query_memory::QueryMemoryPool::new(
            Arc::new(GreedyMemoryPool::new(4096)),
            account.clone(),
        ));
        let reservation = MemoryConsumer::new("PaidSyntheticValues").register(&pool);
        reservation.try_grow(4096).unwrap();
        let observed = Arc::new(Observed::default());
        let buffer = Buffer::from_vec(vec![7_u64, 11, 23]);
        let consumer = Consumer {
            buffer: Some(buffer.clone()),
            observed: observed.clone(),
        };
        let owner = RetainedValueOwner::from_arc(Arc::new(Values {
            buffer: Some(buffer),
            reservation: Some(reservation),
            observed: observed.clone(),
        }));
        let runtime = Runtime {
            runtime: Some(
                tokio::runtime::Builder::new_current_thread()
                    .build()
                    .unwrap(),
            ),
            observed: observed.clone(),
        };
        let result = catch_unwind(AssertUnwindSafe(move || {
            with_query_value_owner(Some(owner), move || {
                let _consumer = consumer;
                std::hint::black_box(&runtime);
                match outcome {
                    0 => Ok(output()),
                    1 => Err(AdapterFailure::canceled()),
                    _ => std::panic::panic_any(37_u32),
                }
            })
        }));
        match outcome {
            0 => assert_eq!(result.unwrap().unwrap().private_result, [42]),
            1 => assert_eq!(result.unwrap().err().unwrap(), AdapterFailure::canceled()),
            _ => assert_eq!(*result.err().unwrap().downcast::<u32>().unwrap(), 37),
        }
        assert!(observed.value_after_consumers.load(Ordering::SeqCst));
        assert_eq!(ledger.usage().reserved, 0);
        account.verify_zero().unwrap();
        account.close().unwrap();
    }
}
struct Source {
    observed: Arc<Observed>,
    values: RetainedValueOwner,
}
impl QueryTableGuard for Source {
    fn request_stop(&self) {
        self.observed.stopped.store(true, Ordering::SeqCst);
    }
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        Some(self.values.clone())
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async { Ok(()) })
    }
    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        AdapterFailure::new(code, subject)
    }
}
#[test]
fn rejected_binding_stops_source_before_actual_runtime_and_drops_values_last() {
    let ledger = Arc::new(QueryMemoryLedger::default());
    ledger.activate(Some(4096)).unwrap();
    let account = ledger.open("rejected-binding").unwrap();
    let pool: Arc<dyn MemoryPool> = Arc::new(crate::query_memory::QueryMemoryPool::new(
        Arc::new(GreedyMemoryPool::new(4096)),
        account.clone(),
    ));
    let reservation = MemoryConsumer::new("PaidRejectedValues").register(&pool);
    reservation.try_grow(4096).unwrap();
    let observed = Arc::new(Observed::default());
    let buffer = Buffer::from_vec(vec![1_u64]);
    let consumer = Consumer {
        buffer: Some(buffer.clone()),
        observed: observed.clone(),
    };
    let binding = QueryBinding::Schemas(QueryCatalog {
        tables: vec![],
        source_revision: "r".into(),
        revision_id: "r".into(),
        binding_profile_id: "test.canonical-values",
        guard: Arc::new(Source {
            observed: observed.clone(),
            values: RetainedValueOwner::from_arc(Arc::new(Values {
                buffer: Some(buffer),
                reservation: Some(reservation),
                observed: observed.clone(),
            })),
        }),
    });
    let stop = StopQuerySource::new(&binding);
    let owner = stop.value_owner();
    let native = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let task_observed = observed.clone();
    drop(native.spawn_blocking(move || {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !task_observed.stopped.load(Ordering::SeqCst) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::yield_now();
        }
    }));
    let runtime = Runtime {
        runtime: Some(native),
        observed: observed.clone(),
    };
    let failure = with_query_value_owner(owner, move || {
        let _stop = stop;
        let _consumer = consumer;
        std::hint::black_box(&runtime);
        crate::query_registration::BoundQueryBinding::admit(
            binding,
            prisena_format_plugin_contract::QueryTableLayoutV1::DataWithMetadata,
        )?;
        Ok(output())
    })
    .err()
    .unwrap();
    assert_eq!(
        failure,
        AdapterFailure::new("queryTableLayoutMismatch", "query")
    );
    assert!(
        observed
            .source_stopped_before_runtime
            .load(Ordering::SeqCst)
    );
    assert!(observed.value_after_consumers.load(Ordering::SeqCst));
    account.verify_zero().unwrap();
    account.close().unwrap();
}
