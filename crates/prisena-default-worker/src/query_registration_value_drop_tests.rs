//! Actual BoundQueryBinding destruction under the original SDK P receipt.
//! FIXTURE_P is a finite test construction allowance, not a production quote.
use super::*;
use datafusion::arrow::array::{ArrayRef, UInt64Array};
use datafusion::arrow::datatypes::{DataType, Field, Schema, SchemaRef};
use datafusion::arrow::record_batch::RecordBatch;
use datafusion::catalog::Session;
use datafusion::error::Result as EngineResult;
use datafusion::execution::TaskContext;
use datafusion::execution::memory_pool::MemoryPool;
use datafusion::logical_expr::{Expr, TableType};
use datafusion::physical_plan::ExecutionPlan;
use prisena_plugin_sdk::adapter::{
    GuardFuture, QueryCatalog, QueryTable, RetainedTable, RetainedValueOwner,
};
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner};
use std::fmt;
use std::sync::Weak;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const FIXTURE_P: usize = 64 * 1024;

/// The pool is an observer, not a payment/Task/source owner. The actual P
/// envelope is owned ONLY by the guard's original value hold after construction.
pub(crate) struct Probe {
    pub(crate) pool: Arc<dyn MemoryPool>,
    pub(crate) original_bytes: usize,
    pub(crate) providers: usize,
    pub(crate) provider_drops: AtomicUsize,
    pub(crate) provider_saw_payment: AtomicBool,
    pub(crate) owner_saw_no_schema_alias: AtomicBool,
    pub(crate) owner_drops: AtomicUsize,
    pub(crate) getters: AtomicUsize,
    pub(crate) schema_calls: AtomicUsize,
    pub(crate) schema_before_owner: AtomicBool,
    pub(crate) guard_dropped: AtomicBool,
    pub(crate) task: Weak<TaskContext>,
}
impl fmt::Debug for Probe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OriginalPaymentDropProbe").finish()
    }
}
struct PaidValues {
    schema: SchemaRef,
    probe: Arc<Probe>,
    // Last: actual schema allocation and Arc controls die before the receipt.
    _original: PlanningLease,
}
impl Drop for PaidValues {
    fn drop(&mut self) {
        // Observe without panicking in Drop: the deliberately panicking stop
        // must remain catchable even on the original bad field order.
        self.probe
            .owner_saw_no_schema_alias
            .store(Arc::strong_count(&self.schema) == 1, Ordering::SeqCst);
        self.probe.owner_drops.fetch_add(1, Ordering::SeqCst);
    }
}
struct Guard {
    owner: RetainedValueOwner,
    probe: Arc<Probe>,
    panic_once: AtomicBool,
}
impl QueryTableGuard for Guard {
    fn request_stop(&self) {
        if self.panic_once.swap(false, Ordering::SeqCst) {
            panic!("original payment first-stop fixture");
        }
    }
    fn retained_value_owner(&self) -> Option<RetainedValueOwner> {
        self.probe.getters.fetch_add(1, Ordering::SeqCst);
        Some(self.owner.clone())
    }
    fn validate_after_execution(&self) -> GuardFuture<'_> {
        Box::pin(async { Ok(()) })
    }
    fn explain_failure(&self, code: &str, subject: &str) -> AdapterFailure {
        AdapterFailure::new(code, subject)
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        self.probe.guard_dropped.store(true, Ordering::SeqCst);
    }
}
#[derive(Debug)]
struct PayloadProvider {
    // Actual Arrow schema + typed-empty batch closure, with no payment owner.
    inner: RetainedTable,
    probe: Arc<Probe>,
}
impl Drop for PayloadProvider {
    fn drop(&mut self) {
        self.probe.provider_saw_payment.fetch_and(
            self.probe.pool.reserved() >= self.probe.original_bytes,
            Ordering::SeqCst,
        );
        self.probe.provider_drops.fetch_add(1, Ordering::SeqCst);
    }
}
impl TableProvider for PayloadProvider {
    fn schema(&self) -> SchemaRef {
        self.probe.schema_calls.fetch_add(1, Ordering::SeqCst);
        if self.probe.getters.load(Ordering::SeqCst) == 0 {
            self.probe.schema_before_owner.store(true, Ordering::SeqCst);
        }
        self.inner.schema()
    }
    fn table_type(&self) -> TableType {
        TableType::Base
    }
    fn scan<'a, 'b, 'c, 'd, 'e>(
        &'a self,
        state: &'b dyn Session,
        projection: Option<&'c Vec<usize>>,
        filters: &'d [Expr],
        limit: Option<usize>,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = EngineResult<Arc<dyn ExecutionPlan>>> + Send + 'e>,
    >
    where
        'a: 'e,
        'b: 'e,
        'c: 'e,
        'd: 'e,
        Self: 'e,
    {
        self.inner.scan(state, projection, filters, limit)
    }
}

/// Test-only shared fixture for the ACTUAL registration and caller lifecycle.
/// It accepts the actual Task Arc; it creates no replacement source or Task.
pub(crate) fn fixture(
    task: &Arc<TaskContext>,
    layout: QueryTableLayoutV1,
    panic_once: bool,
) -> (QueryBinding, Arc<Probe>) {
    let original_bytes = QueryPlanningOwner::control_bytes().unwrap() + FIXTURE_P;
    let planning = QueryPlanningOwner::admit(task, original_bytes).unwrap();
    let permit = planning.reserve(FIXTURE_P).unwrap();
    let providers = if layout == QueryTableLayoutV1::SchemaQualified {
        2
    } else {
        1
    };
    let probe = Arc::new(Probe {
        pool: Arc::clone(task.memory_pool()),
        original_bytes,
        providers,
        provider_drops: AtomicUsize::new(0),
        provider_saw_payment: AtomicBool::new(true),
        owner_saw_no_schema_alias: AtomicBool::new(false),
        owner_drops: AtomicUsize::new(0),
        getters: AtomicUsize::new(0),
        schema_calls: AtomicUsize::new(0),
        schema_before_owner: AtomicBool::new(false),
        guard_dropped: AtomicBool::new(false),
        task: Arc::downgrade(task),
    });
    let schema = Arc::new(Schema::new(vec![Field::new("id", DataType::UInt64, false)]));
    let owner = RetainedValueOwner::from_arc(Arc::new(PaidValues {
        schema: Arc::clone(&schema),
        probe: Arc::clone(&probe),
        _original: permit,
    }));
    let guard: Arc<dyn QueryTableGuard> = Arc::new(Guard {
        owner,
        probe: Arc::clone(&probe),
        panic_once: AtomicBool::new(panic_once),
    });
    let provider = || -> Arc<dyn TableProvider> {
        let batch = RecordBatch::try_new(
            Arc::clone(&schema),
            vec![Arc::new(UInt64Array::from(Vec::<u64>::new())) as ArrayRef],
        )
        .unwrap();
        Arc::new(PayloadProvider {
            inner: RetainedTable::new(Arc::clone(&schema), move || Ok(batch.clone())),
            probe: Arc::clone(&probe),
        })
    };
    let binding = if layout == QueryTableLayoutV1::SchemaQualified {
        QueryBinding::Schemas(QueryCatalog {
            tables: (0..providers)
                .map(|i| SchemaQueryTable {
                    schema: "s".into(),
                    table: format!("t{i}"),
                    provider: provider(),
                })
                .collect(),
            source_revision: "original-p-fixture".into(),
            revision_id: "original-p-fixture".into(),
            binding_profile_id: "target.value-drop-fixture.v1",
            guard,
        })
    } else {
        QueryBinding::Data(QueryTable {
            provider: provider(),
            metadata: vec![],
            source_revision: "original-p-fixture".into(),
            revision_id: "original-p-fixture".into(),
            binding_profile_id: "target.value-drop-fixture.v1",
            guard,
        })
    };
    // Neither this observer nor a hidden fixture planning clone can keep P
    // alive and mask a guard-before-provider destruction defect.
    drop(planning);
    (binding, probe)
}

pub(crate) fn assert_released(probe: &Probe) {
    assert_eq!(probe.provider_drops.load(Ordering::SeqCst), probe.providers);
    assert!(
        probe.provider_saw_payment.load(Ordering::SeqCst),
        "provider payload dropped after original P refund"
    );
    assert!(
        probe.owner_saw_no_schema_alias.load(Ordering::SeqCst),
        "original P owner dropped while provider/schema aliases still existed"
    );
    assert_eq!(probe.owner_drops.load(Ordering::SeqCst), 1);
    assert!(probe.guard_dropped.load(Ordering::SeqCst));
    assert_eq!(probe.pool.reserved(), 0);
}
fn native_binding(layout: QueryTableLayoutV1, panic_once: bool) -> (QueryBinding, Arc<Probe>) {
    let context = SessionContext::new();
    let task = context.task_ctx();
    let result = fixture(&task, layout, panic_once);
    drop(task);
    drop(context);
    assert!(result.1.task.upgrade().is_none());
    result
}
#[test]
fn admitted_data_and_schema_bindings_drop_actual_payloads_before_original_p() {
    for layout in [
        QueryTableLayoutV1::DataWithMetadata,
        QueryTableLayoutV1::SchemaQualified,
    ] {
        let (input, probe) = native_binding(layout, false);
        let bound = BoundQueryBinding::admit(input, layout).unwrap();
        assert_eq!(probe.getters.load(Ordering::SeqCst), 0);
        drop(bound);
        assert_released(&probe);
    }
}
#[test]
fn layout_refusals_drop_both_actual_binding_variants_before_original_p() {
    for layout in [
        QueryTableLayoutV1::DataWithMetadata,
        QueryTableLayoutV1::SchemaQualified,
    ] {
        let expected = if layout == QueryTableLayoutV1::DataWithMetadata {
            QueryTableLayoutV1::SchemaQualified
        } else {
            QueryTableLayoutV1::DataWithMetadata
        };
        let (input, probe) = native_binding(layout, false);
        let failure = BoundQueryBinding::admit(input, expected).err().unwrap();
        assert_eq!(failure.code, "queryTableLayoutMismatch");
        assert_eq!(
            probe.getters.load(Ordering::SeqCst),
            0,
            "no getter can hide admission Drop order"
        );
        assert_released(&probe);
    }
}
#[test]
fn invalid_name_admission_drops_data_and_schema_payloads_before_original_p() {
    for layout in [
        QueryTableLayoutV1::DataWithMetadata,
        QueryTableLayoutV1::SchemaQualified,
    ] {
        let (mut input, probe) = native_binding(layout, false);
        let code = match &mut input {
            QueryBinding::Data(table) => {
                // A metadata name cannot replace the reserved primary data.
                // The extra Arc aliases the real same provider/payload.
                table.metadata.push(MetadataTable {
                    name: "data",
                    provider: Arc::clone(&table.provider),
                });
                "queryTableInvalid"
            }
            QueryBinding::Schemas(catalog) => {
                catalog.tables[1].schema.clear();
                "queryCatalogInvalid"
            }
        };
        let failure = BoundQueryBinding::admit(input, layout).err().unwrap();
        assert_eq!(failure.code, code);
        assert_eq!(probe.getters.load(Ordering::SeqCst), 0);
        assert_released(&probe);
    }
}
#[test]
fn first_stop_panic_still_drops_both_actual_binding_payloads_before_original_p() {
    for layout in [
        QueryTableLayoutV1::DataWithMetadata,
        QueryTableLayoutV1::SchemaQualified,
    ] {
        let (input, probe) = native_binding(layout, true);
        let bound = BoundQueryBinding::admit(input, layout).unwrap();
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drop(bound)));
        assert!(failure.is_err());
        assert_released(&probe);
    }
}
