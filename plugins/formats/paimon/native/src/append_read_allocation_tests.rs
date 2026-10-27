//! Requested-Layout witnesses for the real synchronous source constructors.
//! Inputs/context are prepared first; this is neither source authority, the
//! asynchronous engine's heap nor a universal peak inferred from fixture rows.
use super::super::super::append_test_alloc as alloc;
use super::*;

fn wide_schema(count: usize) -> json::Schema {
    let fields = (0..count)
        .map(|id| {
            serde_json::json!({
                "id":id, "name":format!("{id:02}{}", "x".repeat(253)),
                "type":(["BOOLEAN", "INT", "BIGINT", "STRING"][id % 4]),
            })
        })
        .collect::<Vec<_>>();
    json::parse_schema(
        &serde_json::to_vec(&serde_json::json!({
            "version":3,"id":0,"highestFieldId":count-1,"fields":fields,
            "partitionKeys":[],"primaryKeys":[],"options":{
                "file.format":"parquet","file.compression":"uncompressed","write-only":"true"
            },"timeMillis":0
        }))
        .unwrap(),
        0,
        live,
    )
    .unwrap()
}

#[test]
fn schema_actual_layouts_fit_prior_p_and_one_less_precedes_source_constructors() {
    for count in [1, 4, MAX_COLUMNS] {
        let declared = wide_schema(count);
        let columns = columns(&declared);
        let quote = schema_bytes(&declared, &columns).unwrap() + fallback_bytes().unwrap();
        for one_less in [true, false] {
            let (pool, current, existing) = context();
            drop(existing);
            let total =
                QueryPlanningOwner::control_bytes().unwrap() + quote - usize::from(one_less);
            let planning = QueryPlanningOwner::admit(&current.task_ctx(), total).unwrap();
            let ((), trace) = alloc::capture(|| {
                let result = make_schema(&declared, &columns, &planning);
                if one_less {
                    assert_eq!(result.err().unwrap().code, "queryMemoryExhausted");
                    drop(planning);
                } else {
                    let owner = result.unwrap();
                    assert_eq!(owner.schema.fields().len(), count);
                    assert!(matches!(planning.reserve(1), Err(FundingError::Capacity)));
                    // A value-only result token holds the very same original P.
                    // Its SchemaRef alias is dropped before that covering token.
                    let schema_alias = Arc::clone(&owner.schema);
                    let token = RetainedValueOwner::from_arc(owner);
                    drop(planning);
                    assert_eq!(pool.reserved(), total);
                    assert_eq!(schema_alias.fields()[0].name().len(), 255);
                    drop(schema_alias);
                    drop(token);
                }
                assert_eq!(pool.reserved(), 0);
            });
            if one_less {
                assert_eq!(trace.matching(Layout::new::<StaticError>()), 0);
                assert_eq!(trace.matching(arc_bytes_layout::<Field>()), 0);
                assert_eq!(trace.matching(arc_bytes_layout::<Schema>()), 0);
                // Only the bounded framework failure's closed strings were
                // created; no field/schema/fallback payload was constructed.
            } else {
                assert!(trace.count > count);
                assert!(trace.matching(arc_bytes_layout::<Field>()) >= count);
                assert!(trace.matching(arc_bytes_layout::<Schema>()) >= 1);
                assert!(trace.matching(Layout::new::<StaticError>()) >= 1);
                assert!(
                    trace.peak <= quote,
                    "{count} fields: {trace:?}; quote={quote}"
                );
            }
            assert_eq!(trace.live, 0, "{trace:?}");
            drop(current);
        }
    }
}
fn arc_bytes_layout<T>() -> Layout {
    Layout::new::<[AtomicUsize; 2]>()
        .extend(Layout::new::<T>())
        .unwrap()
        .0
        .pad_to_align()
}

#[test]
fn every_closed_constant_array_layout_fits_its_source_quote_through_last_raw_alias() {
    let long = "x".repeat(partition::Limits::default().max_string_bytes);
    for rows in [0, 1, MAX_BATCH_ROWS] {
        for (kind, value) in [
            (DataType::Boolean, partition::Value::Boolean(true)),
            (DataType::Boolean, partition::Value::Null),
            (DataType::Int32, partition::Value::Int(i32::MIN)),
            (DataType::Int32, partition::Value::Null),
            (DataType::Int64, partition::Value::BigInt(i64::MAX)),
            (DataType::Int64, partition::Value::Null),
            (DataType::Utf8, partition::Value::String("")),
            (DataType::Utf8, partition::Value::String("中🚀")),
            (DataType::Utf8, partition::Value::String(&long)),
            (DataType::Utf8, partition::Value::Null),
        ] {
            let quote = constant_array_bytes(&kind, value, rows).unwrap();
            let ((), trace) = alloc::capture(|| {
                let array = constant_array(&kind, value, rows).unwrap();
                assert_eq!(array.len(), rows);
                assert_eq!(
                    array.null_count(),
                    if value == partition::Value::Null {
                        rows
                    } else {
                        0
                    }
                );
                // Clone the actual raw buffers without Array::to_data() or
                // any consumer-owned Vec/ArrayData allocation in this region.
                let mut aliases: [Option<Buffer>; 3] = [const { None }; 3];
                aliases[2] = array.nulls().map(|nulls| nulls.inner().inner().clone());
                match kind {
                    DataType::Boolean => {
                        aliases[0] = Some(
                            array
                                .as_any()
                                .downcast_ref::<BooleanArray>()
                                .unwrap()
                                .values()
                                .inner()
                                .clone(),
                        )
                    }
                    DataType::Int32 => {
                        aliases[0] = Some(
                            array
                                .as_any()
                                .downcast_ref::<Int32Array>()
                                .unwrap()
                                .values()
                                .inner()
                                .clone(),
                        )
                    }
                    DataType::Int64 => {
                        aliases[0] = Some(
                            array
                                .as_any()
                                .downcast_ref::<Int64Array>()
                                .unwrap()
                                .values()
                                .inner()
                                .clone(),
                        )
                    }
                    DataType::Utf8 => {
                        let text = array.as_any().downcast_ref::<StringArray>().unwrap();
                        aliases[0] = Some(text.offsets().inner().inner().clone());
                        aliases[1] = Some(text.values().clone());
                    }
                    _ => unreachable!(),
                }
                drop(array);
                assert!(
                    alloc::live_bytes() > 0,
                    "raw aliases still own their original buffer controls"
                );
                drop(aliases);
                assert_eq!(
                    alloc::live_bytes(),
                    0,
                    "last raw alias frees every new source allocation"
                );
            });
            assert!(trace.count > 0);
            assert!(
                trace.peak <= quote,
                "{kind:?}/{value:?}/{rows}: {trace:?}; quote={quote}"
            );
            assert_eq!(trace.live, 0, "{trace:?}");
        }
    }
}

#[test]
fn pinned_streaming_declaration_owns_only_the_prior_native_partition_vec_and_provider_layouts() {
    use prisena_plugin_sdk::blocking_source::{BlockingBatches, funded_source_declaration_bytes};
    type Factory = fn(usize, ScanCheckpoint, QueryWorkingOwner) -> QueryResult<BlockingBatches>;
    // A source-neutral declaration witness only; it is never executed and
    // carries no Job, source, captured member or data-read authority.
    fn empty(_: usize, _: ScanCheckpoint, _: QueryWorkingOwner) -> QueryResult<BlockingBatches> {
        Ok(Box::new(std::iter::empty()))
    }
    let declared = schema("append");
    let columns = columns(&declared);
    let native = arc_bytes::<Partition>().unwrap()
        + arc_bytes::<Provider>().unwrap()
        + size_of::<Arc<dyn PartitionStream>>();
    let total = QueryPlanningOwner::control_bytes().unwrap()
        + schema_bytes(&declared, &columns).unwrap()
        + fallback_bytes().unwrap()
        + funded_source_declaration_bytes::<Factory>().unwrap()
        + native;
    let (pool, current, existing) = context();
    drop(existing);
    let planning = QueryPlanningOwner::admit(&current.task_ctx(), total).unwrap();
    let schema = make_schema(&declared, &columns, &planning).unwrap();
    let source = funded_blocking_batch_source(
        Arc::clone(&schema.schema),
        working_bytes().unwrap(),
        planning.clone(),
        empty as Factory,
    )
    .unwrap();
    let ((), trace) = alloc::capture(|| {
        let partition_storage = planning.reserve(arc_bytes::<Partition>().unwrap()).unwrap();
        let partition: Arc<dyn PartitionStream> = Arc::new(Partition {
            source,
            schema: Arc::clone(&schema),
            _storage: partition_storage,
        });
        let storage = planning
            .reserve(arc_bytes::<Provider>().unwrap() + size_of::<Arc<dyn PartitionStream>>())
            .unwrap();
        let mut partitions = Vec::new();
        partitions.try_reserve_exact(1).unwrap();
        assert_eq!(partitions.capacity(), 1);
        partitions.push(partition);
        let inner = StreamingTable::try_new(Arc::clone(&schema.schema), partitions).unwrap();
        let provider = Arc::new(Provider {
            inner,
            schema,
            _storage: storage,
        });
        assert!(matches!(planning.reserve(1), Err(FundingError::Capacity)));
        assert!(provider.statistics().is_none());
        drop(provider);
        // The SDK declaration/schema were created before this region. Their
        // release is not subtracted from, or added to, the native trace.
    });
    assert_eq!(
        trace.count, 3,
        "matching StreamingTable construction adds no hidden heap request: {trace:?}"
    );
    assert_eq!(trace.matching(arc_bytes_layout::<Partition>()), 1);
    assert_eq!(trace.matching(arc_bytes_layout::<Provider>()), 1);
    assert_eq!(trace.matching(Layout::new::<Arc<dyn PartitionStream>>()), 1);
    assert_eq!(trace.peak, native, "{trace:?}");
    assert_eq!(trace.live, 0, "{trace:?}");
    drop(planning);
    drop(current);
    assert_eq!(pool.reserved(), 0);
    eprintln!(
        "selected native W total={}B, closed declaration={}B; actual declaration={trace:?}",
        working_bytes().unwrap(),
        native
    );
}
