//! Actual helper-owned original-P SchemaRef through the canonical Query retainer.
//! This tests P/schema ownership, not Hudi row/source authority or buffer W.
use arrow_array::{Int64Array, RecordBatch};
use arrow_schema::Schema;
use datafusion::execution::TaskContext;
use datafusion::execution::memory_pool::{MemoryLimit, MemoryPool, MemoryReservation};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use parquet::file::properties::{EnabledStatistics, WriterProperties};
use parquet::file::writer::SerializedFileWriter;
use parquet::schema::parser::parse_message_type;
use prisena_parquet_admission::physical::{
    OwnedArrowSchema, PhysicalControl, PhysicalLimits, prepare_owned,
};
use prisena_plugin_sdk::adapter::RetainedValueOwner;
use prisena_plugin_sdk::query_funding::{FundingError, PlanningLease, QueryPlanningOwner};
use prisena_query::{RetainedRows, RowRetainer, TabularRetention};
use std::fmt;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

const ORIGINAL_P: usize = 64 * 1024 * 1024; // Finite fixture-only allowance, not production policy.
type Values = OwnedArrowSchema<PlanningLease>;
#[derive(Debug, Default)]
struct ObservedPool {
    reserved: AtomicUsize,
    schema: Mutex<Option<Weak<Schema>>>,
    freed_after_schema: AtomicBool,
}
impl fmt::Display for ObservedPool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("HudiSchemaOriginalPProbe")
    }
}
impl MemoryPool for ObservedPool {
    fn name(&self) -> &str {
        "HudiSchemaOriginalPProbe"
    }
    fn grow(&self, _: &MemoryReservation, n: usize) {
        self.reserved.fetch_add(n, Ordering::SeqCst);
    }
    fn shrink(&self, _: &MemoryReservation, n: usize) {
        if let Some(schema) = self.schema.lock().unwrap().as_ref() {
            assert_eq!(
                schema.strong_count(),
                0,
                "original pool P freed before schema values"
            );
            self.freed_after_schema.store(true, Ordering::SeqCst);
        }
        let prior = self.reserved.fetch_sub(n, Ordering::SeqCst);
        assert!(prior >= n);
    }
    fn try_grow(&self, reservation: &MemoryReservation, n: usize) -> datafusion::error::Result<()> {
        self.grow(reservation, n);
        Ok(())
    }
    fn reserved(&self) -> usize {
        self.reserved.load(Ordering::SeqCst)
    }
    fn memory_limit(&self) -> MemoryLimit {
        MemoryLimit::Unknown
    }
}
struct Planning<'a>(&'a QueryPlanningOwner);
impl PhysicalControl for Planning<'_> {
    type Error = FundingError;
    type Permit = PlanningLease;
    fn checkpoint(&mut self) -> Result<(), FundingError> {
        Ok(())
    }
    fn reserve(&mut self, n: u64) -> Result<PlanningLease, FundingError> {
        self.0
            .reserve(usize::try_from(n).map_err(|_| FundingError::Arithmetic)?)
    }
}
fn physical_fixture() -> Arc<[u8]> {
    let mut bytes = Vec::new();
    let schema =
        Arc::new(parse_message_type("message actual_physical { REQUIRED INT64 id; }").unwrap());
    let properties = Arc::new(
        WriterProperties::builder()
            .set_statistics_enabled(EnabledStatistics::None)
            .build(),
    );
    SerializedFileWriter::new(&mut bytes, schema, properties)
        .unwrap()
        .close()
        .unwrap();
    bytes.into()
}
#[derive(Clone, Copy)]
enum Case {
    TypedEmpty,
    TrimAll,
    EncodingFailure,
}
fn retained(case: Case) -> (RetainedRows, Arc<ObservedPool>, Weak<Values>, Weak<Schema>) {
    let pool = Arc::<ObservedPool>::default();
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(pool.clone())
        .build_arc()
        .unwrap();
    let runtime_weak = Arc::downgrade(&runtime);
    let task = Arc::new(TaskContext::default().with_runtime(runtime));
    let task_weak = Arc::downgrade(&task);
    let planning = QueryPlanningOwner::admit(&task, ORIGINAL_P).unwrap();
    let mut control = Planning(&planning);
    let prepared = prepare_owned(
        physical_fixture(),
        (),
        PhysicalLimits::default(),
        &mut control,
    )
    .unwrap();
    let values = prepared.owned_arrow_schema(&mut control).unwrap();
    let value_weak = Arc::downgrade(&values);
    let schema_weak = Arc::downgrade(values.schema());
    *pool.schema.lock().unwrap() = Some(schema_weak.clone());
    let mut retainer = RowRetainer::with_value_owner(
        Some(RetainedValueOwner::from_arc(values.clone())),
        values.schema().clone(),
        TabularRetention {
            rows: 1,
            cell_characters: 64,
            bytes: 1024 * 1024,
        },
    )
    .unwrap();
    if !matches!(case, Case::TypedEmpty) {
        // Engine input fixture: clone/prefix/trim are exercised here. Its arrays
        // are not claimed as checked native Hudi rows or as buffer W coverage.
        let batch = RecordBatch::try_new(
            values.schema().clone(),
            vec![Arc::new(Int64Array::from(vec![1, 2]))],
        )
        .unwrap();
        retainer.offer(&batch).unwrap();
        drop(batch);
    }
    let mut retained = retainer.finish();
    assert!(Arc::ptr_eq(&retained.schema, values.schema()));
    if matches!(case, Case::TrimAll) {
        assert_eq!(retained.rows, 1);
        assert!(retained.trim_to(retained.schema_bytes()).unwrap());
        assert_eq!(retained.rows, 0);
        assert!(retained.batches.is_empty());
    }
    drop(values);
    drop(prepared);
    drop(planning);
    drop(task);
    assert!(task_weak.upgrade().is_none());
    assert!(runtime_weak.upgrade().is_none());
    assert_eq!(pool.reserved(), ORIGINAL_P);
    assert!(value_weak.upgrade().is_some());
    (retained, pool, value_weak, schema_weak)
}
struct WatchingSink {
    owner: Weak<Values>,
    schema: Weak<Schema>,
    pool: Arc<ObservedPool>,
    fail: bool,
    calls: usize,
}
impl Write for WatchingSink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        assert!(self.owner.upgrade().is_some());
        assert!(self.schema.upgrade().is_some());
        assert_eq!(self.pool.reserved(), ORIGINAL_P);
        self.calls += 1;
        if self.fail {
            Err(io::Error::other("deliberate IPC sink failure"))
        } else {
            Ok(bytes.len())
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
#[test]
fn actual_helper_schema_original_p_survives_empty_trim_and_ipc_failure() {
    for case in [Case::TypedEmpty, Case::TrimAll, Case::EncodingFailure] {
        let (retained, pool, owner, schema) = retained(case);
        let fail = matches!(case, Case::EncodingFailure);
        let result = retained.encode_to(WatchingSink {
            owner: owner.clone(),
            schema: schema.clone(),
            pool: pool.clone(),
            fail,
            calls: 0,
        });
        if fail {
            assert!(result.is_err());
        } else {
            assert!(result.unwrap().calls > 0);
        }
        assert_eq!(pool.reserved(), ORIGINAL_P);
        assert!(owner.upgrade().is_some());
        assert!(schema.upgrade().is_some());
        // Encoding failure leaves the exact same original owner available.
        assert!(!retained.encode().unwrap().is_empty());
        drop(retained);
        assert!(owner.upgrade().is_none());
        assert!(schema.upgrade().is_none());
        assert_eq!(pool.reserved(), 0);
        assert!(pool.freed_after_schema.load(Ordering::SeqCst));
    }
}
