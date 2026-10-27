use super::*;
use datafusion::arrow::array::{Array, BooleanArray, Int32Array, Int64Array, StringArray};
use datafusion::execution::config::SessionConfig;
use datafusion::execution::context::SessionContext;
use datafusion::execution::memory_pool::GreedyMemoryPool;
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use prisena_paimon::append::{self, AppendAdmission, AppendInput, AppendLimits};
use prisena_plugin_sdk::blocking_source::funded_blocking_batch_source;
use serde_json::Value;

// Source-neutral trusted Java fixture tests. They use actual Query P/W and
// the real checked physical reader/provider; no Job, FrozenTableInput,
// TableMemberId or CoveredSession is fabricated. Root Worker tests qualify
// the source authority and current-Job/final-fence composition separately.
const ORACLE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../test-data/paimon-append-read-v1/oracle.json"
));
const FILES: &[(&str, &[u8])] = &[
    (
        "append/bucket-0/data-51ffe912-eec6-4888-881d-8e07ac321c1c-0.parquet",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../test-data/paimon-append-read-v1/append/bucket-0/data-51ffe912-eec6-4888-881d-8e07ac321c1c-0.parquet"
        )),
    ),
    (
        "append/bucket-0/data-573da12e-97d4-4aed-9ba9-5c3e3ff7c8e1-0.parquet",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../test-data/paimon-append-read-v1/append/bucket-0/data-573da12e-97d4-4aed-9ba9-5c3e3ff7c8e1-0.parquet"
        )),
    ),
    (
        "partitioned/p%2Fname=__DEFAULT_PARTITION__/bucket-0/data-3e35b44a-51a4-42c2-a92b-dce610ad2440-0.parquet",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../test-data/paimon-append-read-v1/partitioned/p%2Fname=__DEFAULT_PARTITION__/bucket-0/data-3e35b44a-51a4-42c2-a92b-dce610ad2440-0.parquet"
        )),
    ),
    (
        "partitioned/p%2Fname=__DEFAULT_PARTITION__/bucket-0/data-bd38d517-7ec3-424b-8b11-b89686559d6a-0.parquet",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../test-data/paimon-append-read-v1/partitioned/p%2Fname=__DEFAULT_PARTITION__/bucket-0/data-bd38d517-7ec3-424b-8b11-b89686559d6a-0.parquet"
        )),
    ),
    (
        "partitioned/p%2Fname=x%2Fy%25%3A/bucket-0/data-c6b1da75-33de-4e62-b1d9-6b2ccf209ba3-0.parquet",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../test-data/paimon-append-read-v1/partitioned/p%2Fname=x%2Fy%25%3A/bucket-0/data-c6b1da75-33de-4e62-b1d9-6b2ccf209ba3-0.parquet"
        )),
    ),
    (
        "partitioned/p%2Fname=x%2Fy%25%3A/bucket-0/data-e9930b6b-135e-439a-91ca-cb168e734b82-0.parquet",
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../../test-data/paimon-append-read-v1/partitioned/p%2Fname=x%2Fy%25%3A/bucket-0/data-e9930b6b-135e-439a-91ca-cb168e734b82-0.parquet"
        )),
    ),
];
fn live() -> Result<(), std::convert::Infallible> {
    Ok(())
}
fn oracle() -> Value {
    serde_json::from_slice(ORACLE).unwrap()
}
fn schema(table: &str) -> json::Schema {
    let oracle = oracle();
    let schema = oracle["schemas"]
        .as_array()
        .unwrap()
        .iter()
        .find(|schema| schema["table"] == table)
        .unwrap();
    json::parse_schema(&serde_json::to_vec(&schema["schema"]).unwrap(), 0, live).unwrap()
}
fn columns(schema: &json::Schema) -> Vec<ColumnBinding> {
    let AppendAdmission::Append(recipe) = append::plan_append(
        AppendInput {
            schema,
            snapshot: None,
            entries: &[],
            indexes: None,
            changelog: None,
        },
        AppendLimits::default(),
        live,
    )
    .unwrap() else {
        panic!("finite fixture schema")
    };
    recipe
        .columns
        .iter()
        .map(|column| ColumnBinding {
            field_index: column.field_index,
            kind: column.kind,
            nullable: column.nullable,
        })
        .collect()
}
fn hex(value: &str) -> Vec<u8> {
    let (pairs, remainder) = value.as_bytes().as_chunks::<2>();
    assert!(
        remainder.is_empty(),
        "official hex must retain complete bytes"
    );
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}
#[derive(Clone)]
struct File {
    bytes: &'static [u8],
    partition: Vec<u8>,
    declared_rows: u64,
}
fn files(table: &str) -> Vec<File> {
    let oracle = oracle();
    let case = oracle["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["table"] == table && case["snapshotId"] == 2)
        .unwrap();
    case["officialMetadataActiveFiles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|file| {
            let name = file["identity"]["fileName"].as_str().unwrap();
            let (_, bytes) = FILES
                .iter()
                .find(|(path, _)| path.starts_with(table) && path.ends_with(name))
                .unwrap();
            File {
                bytes,
                partition: hex(file["identity"]["partitionHex"].as_str().unwrap()),
                declared_rows: file["physicalRowCount"].as_u64().unwrap(),
            }
        })
        .collect()
}
#[derive(Clone)]
struct Memory(Bytes);
impl ExactRangeSource for Memory {
    type Error = Cause;
    fn length(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_exact<C: PhysicalControl<Error = Cause>>(
        &self,
        _: RangePurpose,
        range: Range<u64>,
        _: u64,
        control: &mut C,
    ) -> Result<Bytes, Cause>
    where
        C::Permit: Send + 'static,
    {
        control.checkpoint()?;
        let start = usize::try_from(range.start).map_err(|_| Cause::Closed)?;
        let end = usize::try_from(range.end).map_err(|_| Cause::Closed)?;
        self.0.get(start..end).ok_or(Cause::Closed)?;
        Ok(self.0.slice(start..end))
    }
}
struct TestBytes {
    values: Vec<u8>,
    _storage: WorkingLease,
}
impl AsRef<[u8]> for TestBytes {
    fn as_ref(&self) -> &[u8] {
        &self.values
    }
}
fn test_bytes(
    input: &'static [u8],
    poison: bool,
    working: &QueryWorkingOwner,
    observed: &AtomicUsize,
) -> Bytes {
    if !poison {
        return Bytes::from_static(input);
    }
    let controls = Layout::new::<AtomicUsize>()
        .extend(Layout::new::<TestBytes>())
        .unwrap()
        .0
        .pad_to_align()
        .size();
    let storage = working.reserve(input.len() + controls).unwrap();
    let mut values = Vec::new();
    values.try_reserve_exact(input.len()).unwrap();
    values.extend_from_slice(input);
    // Deliberately corrupt every equal-length stored physical partition string,
    // including ignored footer stats, without changing manifest BinaryRow or
    // any immutable fixture. The checked projection must never read physical p.
    let mut position = 0;
    while position + 5 <= values.len() {
        if &values[position..position + 5] == b"x/y%:" {
            values[position..position + 5].copy_from_slice(b"wrong");
            observed.fetch_add(1, Ordering::AcqRel);
            position += 5;
        } else {
            position += 1;
        }
    }
    Bytes::from_owner(TestBytes {
        values,
        _storage: storage,
    })
}
#[derive(Clone)]
struct TestControl {
    working: QueryWorkingOwner,
    checkpoint: ScanCheckpoint,
}
impl PhysicalControl for TestControl {
    type Error = Cause;
    type Permit = WorkingLease;
    fn checkpoint(&mut self) -> Result<(), Cause> {
        (self.checkpoint)().map_err(Cause::Consumer)
    }
    fn reserve(&mut self, bytes: u64) -> Result<WorkingLease, Cause> {
        self.working
            .reserve(usize::try_from(bytes).map_err(|_| Cause::Funding(FundingError::Arithmetic))?)
            .map_err(Cause::Funding)
    }
}
type TestCursor = RangeBatches<Memory, TestControl, WorkingLease, ()>;
struct TestScan {
    cursor: Option<TestCursor>,
    files: Arc<Vec<File>>,
    schema: Arc<json::Schema>,
    logical: Arc<SchemaOwner>,
    columns: Arc<Vec<ColumnBinding>>,
    working: QueryWorkingOwner,
    checkpoint: ScanCheckpoint,
    chunks: Arc<AtomicUsize>,
    poisoned: Arc<AtomicUsize>,
    poison_partition: bool,
    file: usize,
    rows: usize,
    mapping: Mapping,
    _storage: WorkingLease,
}
impl Iterator for TestScan {
    type Item = QueryResult<RecordBatch>;
    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(cursor) = &mut self.cursor {
                match cursor.next() {
                    Some(Ok(batch)) => {
                        let batch = reorder_and_forward(
                            batch.into_parts(),
                            &self.mapping,
                            Arc::clone(&self.logical.schema),
                            &self.schema,
                            &self.files[self.file].partition,
                            &self.working,
                            &self.checkpoint,
                        )
                        .unwrap();
                        self.rows += batch.num_rows();
                        return Some(Ok(batch));
                    }
                    Some(Err(PhysicalError::Interrupted(Cause::Consumer(error)))) => {
                        return Some(Err(error));
                    }
                    Some(Err(error)) => panic!("trusted physical fixture failed: {error:?}"),
                    None => {
                        assert!(cursor.is_complete());
                        assert_eq!(
                            cursor.stats().rows as u64,
                            self.files[self.file].declared_rows
                        );
                        self.chunks
                            .fetch_add(cursor.stats().column_chunks, Ordering::AcqRel);
                        self.cursor = None;
                        self.file += 1;
                    }
                }
            } else {
                if self.file == self.files.len() {
                    return None;
                }
                let mut control = TestControl {
                    working: self.working.clone(),
                    checkpoint: Arc::clone(&self.checkpoint),
                };
                let prepared = prepare_ranges(
                    Memory(test_bytes(
                        self.files[self.file].bytes,
                        self.poison_partition,
                        &self.working,
                        &self.poisoned,
                    )),
                    (),
                    RangeLimits::bounded_columns(),
                    &mut control,
                )
                .unwrap();
                self.mapping =
                    schema_mapping(prepared.schema(), &self.schema, &self.columns).unwrap();
                self.cursor = Some(
                    prepared
                        .reader(
                            &self.mapping.selected[..self.mapping.selected_count],
                            2,
                            control,
                        )
                        .unwrap(),
                );
            }
        }
    }
}
fn context() -> (Arc<dyn MemoryPool>, SessionContext, QueryPlanningOwner) {
    let pool: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(256 * 1024 * 1024));
    let runtime = RuntimeEnvBuilder::new()
        .with_memory_pool(Arc::clone(&pool))
        .build_arc()
        .unwrap();
    let current = SessionContext::new_with_config_rt(
        SessionConfig::new()
            .with_batch_size(2)
            .with_target_partitions(1),
        runtime,
    );
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), 8 * 1024 * 1024).unwrap();
    (pool, current, planning)
}
fn canonical(mut rows: Vec<Vec<Value>>) -> Vec<Vec<Value>> {
    rows.sort_by_key(|row| serde_json::to_string(row).unwrap());
    rows
}
fn values(batches: &[RecordBatch]) -> Vec<Vec<Value>> {
    batches
        .iter()
        .flat_map(|batch| {
            (0..batch.num_rows()).map(|row| {
                batch
                    .columns()
                    .iter()
                    .map(|column| {
                        if column.is_null(row) {
                            return Value::Null;
                        }
                        match column.data_type() {
                            DataType::Int32 => Value::from(
                                column
                                    .as_any()
                                    .downcast_ref::<Int32Array>()
                                    .unwrap()
                                    .value(row),
                            ),
                            DataType::Int64 => Value::from(
                                column
                                    .as_any()
                                    .downcast_ref::<Int64Array>()
                                    .unwrap()
                                    .value(row),
                            ),
                            DataType::Boolean => Value::from(
                                column
                                    .as_any()
                                    .downcast_ref::<BooleanArray>()
                                    .unwrap()
                                    .value(row),
                            ),
                            DataType::Utf8 => Value::from(
                                column
                                    .as_any()
                                    .downcast_ref::<StringArray>()
                                    .unwrap()
                                    .value(row),
                            ),
                            other => panic!("unexpected fixture output {other:?}"),
                        }
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect()
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn official_java_append_and_partition_multisets_survive_fresh_count_filter_and_projection_scans()
 {
    for (table, poison_partition) in [
        ("append", false),
        ("partitioned", false),
        ("partitioned", true),
    ] {
        let (pool, current, planning) = context();
        // This literal harness prepays its reference JSON/observation containers;
        // it is not the native constructor/allocator qualification quote.
        let fixtures = planning.reserve(2 * 1024 * 1024).unwrap();
        let logical_schema = Arc::new(schema(table));
        let columns = Arc::new(columns(&logical_schema));
        let logical = make_schema(&logical_schema, &columns, &planning).unwrap();
        let files = Arc::new(files(table));
        let starts = Arc::new(AtomicUsize::new(0));
        let chunks = Arc::new(AtomicUsize::new(0));
        let poisoned = Arc::new(AtomicUsize::new(0));
        let (source, schema_for_provider) = {
            let starts = Arc::clone(&starts);
            let chunks = Arc::clone(&chunks);
            let poisoned = Arc::clone(&poisoned);
            let logical = Arc::clone(&logical);
            let schema = Arc::clone(&logical_schema);
            let columns = Arc::clone(&columns);
            let files = Arc::clone(&files);
            let schema_for_provider = Arc::clone(&logical.schema);
            (
                funded_blocking_batch_source(
                    Arc::clone(&logical.schema),
                    working_bytes().unwrap(),
                    planning.clone(),
                    move |_, checkpoint, working| {
                        starts.fetch_add(1, Ordering::AcqRel);
                        let storage = working
                            .reserve(scan_storage_bytes().unwrap() + size_of::<TestScan>())
                            .unwrap();
                        Ok(Box::new(TestScan {
                            cursor: None,
                            files: Arc::clone(&files),
                            schema: Arc::clone(&schema),
                            logical: Arc::clone(&logical),
                            columns: Arc::clone(&columns),
                            working,
                            checkpoint,
                            chunks: Arc::clone(&chunks),
                            poisoned: Arc::clone(&poisoned),
                            poison_partition,
                            file: 0,
                            rows: 0,
                            mapping: Mapping::default(),
                            _storage: storage,
                        }))
                    },
                )
                .unwrap(),
                schema_for_provider,
            )
        };
        let partition_storage = planning.reserve(arc_bytes::<Partition>().unwrap()).unwrap();
        let partition: Arc<dyn PartitionStream> = Arc::new(Partition {
            source: source.clone(),
            schema: Arc::clone(&logical),
            _storage: partition_storage,
        });
        let storage = planning
            .reserve(arc_bytes::<Provider>().unwrap() + size_of::<Arc<dyn PartitionStream>>())
            .unwrap();
        let provider = Arc::new(Provider {
            inner: StreamingTable::try_new(schema_for_provider, vec![partition]).unwrap(),
            schema: Arc::clone(&logical),
            _storage: storage,
        });
        assert!(
            provider.statistics().is_none(),
            "NoStats must not expose manifest row declarations"
        );
        current.register_table("data", provider).unwrap();
        let actual = current
            .sql("SELECT * FROM data")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        let oracle = oracle();
        let expected = oracle["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|case| case["table"] == table && case["snapshotId"] == 2)
            .unwrap()["officialBatchRows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row.as_array().unwrap().clone())
            .collect::<Vec<_>>();
        assert_eq!(canonical(values(&actual)), canonical(expected.clone()));
        let chunks_per_scan = files.len() * (columns.len() - logical_schema.partition_keys.len());
        assert_eq!(
            chunks.load(Ordering::Acquire),
            chunks_per_scan,
            "the physical p leaf is omitted, every nonpartition leaf is checked"
        );
        drop(actual);
        let before_count = chunks.load(Ordering::Acquire);
        let count = current
            .sql("SELECT COUNT(*) AS n FROM data")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        assert_eq!(
            values(&count),
            vec![vec![Value::from(expected.len() as i64)]]
        );
        assert_eq!(
            chunks.load(Ordering::Acquire) - before_count,
            chunks_per_scan,
            "COUNT checks every nonpartition payload column"
        );
        let projected = current
            .sql("SELECT text, big FROM data WHERE id = 1")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        let text = columns.len() - 1;
        let big = columns.len() - 2;
        let expected_projection = expected
            .iter()
            .filter(|row| row[0] == 1)
            .map(|row| vec![row[text].clone(), row[big].clone()])
            .collect();
        assert_eq!(
            canonical(values(&projected)),
            canonical(expected_projection)
        );
        let before_join = starts.load(Ordering::Acquire);
        let joined = current
            .sql("SELECT COUNT(*) AS n FROM data a JOIN data b ON a.id = b.id")
            .await
            .unwrap()
            .collect()
            .await
            .unwrap();
        let pairs = expected
            .iter()
            .flat_map(|left| expected.iter().map(move |right| (left, right)))
            .filter(|(left, right)| !left[0].is_null() && left[0] == right[0])
            .count();
        assert_eq!(values(&joined), vec![vec![Value::from(pairs as i64)]]);
        assert!(
            starts.load(Ordering::Acquire) >= before_join + 2,
            "self join receives independent fresh checked cursors"
        );
        drop(joined);
        if poison_partition {
            assert!(
                poisoned.load(Ordering::Acquire) > 0,
                "stored physical p was really changed to wrong before the checked read"
            );
        }
        drop(count);
        drop(projected);
        source.drain.close_and_wait().await.unwrap();
        drop(source);
        drop(logical);
        drop(columns);
        drop(logical_schema);
        drop(files);
        drop(fixtures);
        drop(planning);
        drop(current);
        assert_eq!(pool.reserved(), 0);
    }
}

#[test]
fn mapping_uses_ids_and_trims_a_middle_partition_column_instead_of_trusting_stored_p() {
    use parquet::schema::types::Type;
    let schema = schema("partitioned");
    let columns = columns(&schema);
    let fields = [
        Type::primitive_type_builder("text", PhysicalType::BYTE_ARRAY)
            .with_id(Some(2))
            .with_repetition(Repetition::OPTIONAL)
            .with_logical_type(Some(LogicalType::String))
            .build()
            .unwrap(),
        Type::primitive_type_builder("p/name", PhysicalType::BYTE_ARRAY)
            .with_id(Some(40))
            .with_repetition(Repetition::OPTIONAL)
            .with_logical_type(Some(LogicalType::String))
            .build()
            .unwrap(),
        Type::primitive_type_builder("big", PhysicalType::INT64)
            .with_id(Some(31))
            .with_repetition(Repetition::OPTIONAL)
            .build()
            .unwrap(),
        Type::primitive_type_builder("id", PhysicalType::INT32)
            .with_id(Some(7))
            .with_repetition(Repetition::OPTIONAL)
            .build()
            .unwrap(),
        Type::primitive_type_builder("flag", PhysicalType::BOOLEAN)
            .with_id(Some(5))
            .with_repetition(Repetition::OPTIONAL)
            .build()
            .unwrap(),
    ];
    let root = Arc::new(
        Type::group_type_builder("root")
            .with_fields(fields.into_iter().map(Arc::new).collect())
            .build()
            .unwrap(),
    );
    let descriptor = SchemaDescriptor::new(root);
    let mapping = schema_mapping(&descriptor, &schema, &columns).unwrap();
    assert_eq!(mapping.logical_count, 5);
    assert_eq!(mapping.selected[..mapping.selected_count], [0, 2, 3, 4]);
    assert_eq!(mapping.logical[..5], [2, PARTITION_COLUMN, 3, 1, 0]);
    assert_eq!(mapping.partition[1], 0);
    let mut wrong = schema;
    wrong.fields[0].id = 999;
    assert!(matches!(
        schema_mapping(&descriptor, &wrong, &columns),
        Err(Failure::Schema)
    ));
}

#[test]
fn constant_quotes_preserve_exact_scalars_nulls_and_reject_overflow_before_growth() {
    for (kind, value) in [
        (DataType::Boolean, partition::Value::Boolean(true)),
        (DataType::Int32, partition::Value::Int(i32::MIN)),
        (DataType::Int64, partition::Value::BigInt(i64::MAX)),
        (DataType::Utf8, partition::Value::String("x/y%:中🚀")),
        (DataType::Utf8, partition::Value::Null),
    ] {
        assert!(constant_array_bytes(&kind, value, MAX_BATCH_ROWS).unwrap() < MAX_CONSTANT_BYTES);
        let array = constant_array(&kind, value, 3).unwrap();
        assert_eq!(array.len(), 3);
        if value == partition::Value::Null {
            assert_eq!(array.null_count(), 3);
        }
    }
    assert!(matches!(
        constant_array_bytes(
            &DataType::Utf8,
            partition::Value::String("x"),
            MAX_BATCH_ROWS + 1
        ),
        Err(Failure::Schema)
    ));
    assert!(matches!(
        constant_array_bytes(&DataType::Int64, partition::Value::Int(1), 1),
        Err(Failure::Schema)
    ));
    assert_eq!(
        revision_id("rev·paimon-append-held-v1·abc").unwrap(),
        prisena_plugin_sdk::plugin_support::query_revision("rev·paimon-append-held-v1·abc")
    );
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
#[tokio::test]
async fn actual_original_w_wrapper_shortfall_is_memory_exhaustion_not_a_value_handoff_fault() {
    use datafusion::physical_plan::common::collect;
    const EXECUTION: usize = 1024 * 1024;
    const PHYSICAL: usize = 16 * 1024;
    let (pool, current, planning) = context();
    let metadata = planning.reserve(32 * 1024).unwrap();
    let schema = Arc::new(Schema::new(vec![Field::new("n", DataType::Int64, false)]));
    let source = funded_blocking_batch_source(
        Arc::clone(&schema),
        EXECUTION,
        planning.clone(),
        move |_, _, working| {
            let physical = working.reserve(PHYSICAL).unwrap();
            let column: ArrayRef = Arc::new(Int64Array::from(vec![11_i64]));
            let input = LeasedBatch::from_parts((
                RecordBatch::try_new(Arc::clone(&schema), vec![column]).unwrap(),
                0,
                physical,
            ));
            let quote = append_arrays::requested_wrapper_bytes(&input, &schema).unwrap();
            let controls = funded_source_execution_control_bytes().unwrap();
            let _ballast = working
                .reserve(EXECUTION - controls - PHYSICAL - quote + 1)
                .unwrap();
            let actual = append_arrays::forward(input, Arc::clone(&schema), &working).unwrap_err();
            assert_eq!(
                actual,
                append_arrays::ForwardError::Funding(FundingError::Capacity)
            );
            let classified = failure_fault(&Failure::Forward(actual));
            assert_eq!(
                classified,
                Fault::Funding,
                "an actual original-W reservation refusal is a resource failure"
            );
            assert_eq!(
                fault_code(classified as u8, "queryExecutionFailed"),
                "queryMemoryExhausted"
            );
            Ok(Box::new(std::iter::empty()))
        },
    )
    .unwrap();
    assert!(
        collect(source.execute(current.task_ctx()))
            .await
            .unwrap()
            .is_empty()
    );
    source.drain.close_and_wait().await.unwrap();
    drop(source);
    drop(metadata);
    drop(planning);
    drop(current);
    assert_eq!(pool.reserved(), 0);
}

#[path = "append_read_allocation_tests.rs"]
mod allocation_tests;

#[test]
fn original_planning_initializer_runs_after_admission_before_any_source_constructor() {
    let (pool, current, planning) = context();
    drop(planning);
    let task = current.task_ctx();
    let controls = QueryPlanningOwner::control_bytes().unwrap();
    let bytes = 127;
    let calls = AtomicUsize::new(0);
    let failure = prepare_planning(&task, controls + bytes - 1, |original| {
        calls.fetch_add(1, Ordering::SeqCst);
        original.reserve(bytes).map_err(funding)
    });
    assert!(failure.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(pool.reserved(), 0);
    let (original, storage) = prepare_planning(&task, controls + bytes, |original| {
        assert_eq!(pool.reserved(), controls + bytes);
        original.reserve(bytes).map_err(funding)
    })
    .unwrap();
    assert!(original.reserve(1).is_err());
    drop(original);
    assert_eq!(pool.reserved(), controls + bytes);
    drop(storage);
    assert_eq!(pool.reserved(), 0);
    let failed_admission = prepare_planning(&task, controls - 1, |_| {
        calls.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    assert!(failed_admission.is_err());
    assert_eq!(
        calls.load(Ordering::SeqCst),
        1,
        "refused P never enters the initializer"
    );
    drop((task, current));
    assert_eq!(pool.reserved(), 0);
}
