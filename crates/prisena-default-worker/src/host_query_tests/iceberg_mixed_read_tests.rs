//! Actual mixed V2 position + legal equality deletes. Fixture writer work is
//! parent-only; ordinary submitted Jobs reuse the original planner/parsers and
//! independently paid per-Task/per-batch owners. No production Rows is enabled.
use super::*;
#[cfg(feature = "query")]
const MIXED_CHILD: &str = "PRISENA_ACTUAL_MIXED_NATIVE_CHILD";
#[derive(Clone, Copy)]
struct Case {
    sequence: i64,
    positions_first: bool,
    empty_positions: bool,
    empty_equality: bool,
}
fn mixed_cases() -> [Case; 7] {
    let base = Case {
        sequence: 4,
        positions_first: false,
        empty_positions: false,
        empty_equality: false,
    };
    [
        base,
        Case {
            sequence: 5,
            ..base
        },
        Case {
            positions_first: true,
            ..base
        },
        Case {
            sequence: 5,
            positions_first: true,
            ..base
        },
        Case {
            empty_positions: true,
            ..base
        },
        Case {
            empty_equality: true,
            ..base
        },
        Case {
            empty_positions: true,
            empty_equality: true,
            ..base
        },
    ]
}
fn mixed_oracle(case: Case) -> Vec<i64> {
    let values = keys();
    let equality = [
        (5, vec![values[0], values[0], values[7]]),
        (7, vec![values[2], values[4], values[5]]),
    ];
    let positions = [
        (5, vec![(0, 3), (1, 2), (0, 3)]),
        (7, vec![(0, 6), (1, 0), (0, 6)]),
    ];
    let mut result = Vec::new();
    for (file, sequence) in [case.sequence, 7].into_iter().enumerate() {
        let eq = equality
            .iter()
            .filter(|(seq, _)| !case.empty_equality && *seq > sequence)
            .flat_map(|(_, rows)| rows.iter().copied())
            .collect::<HashSet<_>>();
        let pos = positions
            .iter()
            .filter(|(seq, _)| !case.empty_positions && *seq >= sequence)
            .flat_map(|(_, rows)| rows.iter().copied())
            .collect::<HashSet<_>>();
        for (row, key) in values.iter().enumerate() {
            if !eq.contains(key) && !pos.contains(&(file, row)) {
                result.push(file as i64 * 100 + row as i64);
            }
        }
    }
    result
}
fn position_body(index: usize, empty: bool, invalid: bool) -> Vec<u8> {
    let (paths, positions) = if empty {
        (Vec::new(), Vec::new())
    } else if index == 0 {
        (
            vec![
                Some("data/part-0.parquet"),
                Some("data/part-1.parquet"),
                Some("data/part-0.parquet"),
            ],
            vec![Some(if invalid { -1 } else { 3 }), Some(2), Some(3)],
        )
    } else {
        (
            vec![
                Some("data/part-0.parquet"),
                Some("data/part-1.parquet"),
                Some("data/part-0.parquet"),
            ],
            vec![Some(6), Some(0), Some(6)],
        )
    };
    let schema = Arc::new(Schema::new(vec![
        field("file_path", DataType::Utf8, 2147483546),
        field("pos", DataType::Int64, 2147483545),
    ]));
    body(
        RecordBatch::try_new(
            schema,
            vec![
                Arc::new(StringArray::from(paths)),
                Arc::new(Int64Array::from(positions)),
            ],
        )
        .unwrap(),
        2,
    )
}
fn mixed_fixture(case: Case, bad_position: bool, bad_equality: bool) -> CompleteSource {
    let mut fixture = if case.empty_equality {
        let root = std::env::temp_dir().join(format!(
            "prisena-iceberg-mixed-empty-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        let data = [data_body(0), data_body(1)];
        let empty = delete_body(&[], false);
        prisena_plugin_iceberg::capture_probe::write_equality_row_fixture(
            &root,
            [(&data[0], 8), (&data[1], 8)],
            [(&empty, 0), (&empty, 0)],
            &[3, 5, 2, 4],
            SCHEMA,
            case.sequence,
        )
        .unwrap();
        source(root.canonicalize().unwrap())
    } else {
        write_fixture(case.sequence, false, bad_equality)
    };
    let positions = [
        position_body(0, case.empty_positions, bad_position),
        position_body(1, case.empty_positions, false),
    ];
    prisena_plugin_iceberg::capture_probe::add_mixed_position_row_fixture(
        &fixture.root,
        [
            (&positions[0], if case.empty_positions { 0 } else { 3 }),
            (&positions[1], if case.empty_positions { 0 } else { 3 }),
        ],
        SCHEMA,
        case.positions_first,
    )
    .unwrap();
    fixture.members.extend(
        [
            "metadata/positions-manifest.avro",
            "delete/positions-0.parquet",
            "delete/positions-1.parquet",
        ]
        .into_iter()
        .map(|name| {
            let metadata = std::fs::metadata(fixture.root.join(name)).unwrap();
            (metadata.dev(), metadata.ino())
        }),
    );
    fixture
}
fn mixed_source(root: PathBuf) -> CompleteSource {
    let mut source = source(root);
    source.members.extend(
        [
            "metadata/positions-manifest.avro",
            "delete/positions-0.parquet",
            "delete/positions-1.parquet",
        ]
        .into_iter()
        .map(|name| {
            let metadata = std::fs::metadata(source.root.join(name)).unwrap();
            (metadata.dev(), metadata.ino())
        }),
    );
    source
}
#[cfg(feature = "query")]
#[test]
fn actual_mixed_native_manifest_orders_sequence_rules_null_duplicates_empty_count_and_last_alias() {
    let roots = if let Some(value) = std::env::var_os(MIXED_CHILD) {
        serde_json::from_str::<Vec<PathBuf>>(&value.into_string().unwrap()).unwrap()
    } else {
        let fixtures = mixed_cases().map(|case| mixed_fixture(case, false, false));
        let roots = fixtures
            .iter()
            .map(|fixture| &fixture.root)
            .collect::<Vec<_>>();
        let name = format!(
            "{}::actual_mixed_native_manifest_orders_sequence_rules_null_duplicates_empty_count_and_last_alias",
            module_path!().split_once("::").expect("crate and module").1
        );
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name, "--nocapture"])
            .env(MIXED_CHILD, serde_json::to_string(&roots).unwrap())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        loop {
            if child.try_wait().unwrap().is_some() {
                break;
            }
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                let output = child.wait_with_output().unwrap();
                panic!(
                    "bounded actual EQ child timeout: {}",
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.contains("1 passed; 0 failed"), "{stdout}");
        print!("{stdout}");
        eprint!("{}", String::from_utf8_lossy(&output.stderr));
        return;
    };
    assert_eq!(roots.len(), mixed_cases().len());
    let fixtures = roots.into_iter().map(mixed_source).collect::<Vec<_>>();
    let alias = Arc::new(Mutex::new(Alias::default()));
    drop(alias.lock().unwrap());
    let capture_alias = alias.clone();
    let enabled = Arc::new(AtomicBool::new(false));
    let observing = enabled.clone();
    let reader_drops = Arc::new(AtomicUsize::new(0));
    let drops = reader_drops.clone();
    let probe = ProjectedBatchProbe {
        on_batch: Arc::new(move |batch| {
            let mut alias = capture_alias.lock().unwrap();
            if alias.closed || alias.buffer.is_some() {
                return;
            }
            assert_eq!(
                batch.num_columns(),
                1,
                "actual COUNT(id) excludes every EQ key"
            );
            assert_eq!(batch.schema_ref().field(0).name(), "id");
            let ids = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            if ids.is_empty() {
                return;
            }
            alias.buffer = Some(ids.values().inner().clone());
        }),
        reader_drops: reader_drops.clone(),
    };
    let observations = Arc::new(Mutex::new(Vec::<Observation>::new()));
    let records = observations.clone();
    let future_alias = alias.clone();
    let fence_seen = Arc::new(AtomicUsize::new(0));
    let fenced = fence_seen.clone();
    let query: QueryCallback = Arc::new(move |sessions, id, request| {
        let observing = observing.load(Ordering::Acquire);
        let witness = request.query_job.as_ref().unwrap();
        witness
            .validate(request.task_context, &request.context)
            .unwrap();
        let account = witness.account().clone();
        let job = witness.job_id().to_owned();
        let p = QueryPlanningOwner::admit(request.task_context, 32 * 1024 * 1024).unwrap();
        let source =
            QuerySource::new_ordinary(sessions, id, &request, p.clone(), read_limits()).unwrap();
        let provider = PaidProvider::new_ordinary(&source, &request).unwrap();
        let query = if observing {
            CheckedQuery::new_with_projected_probe(
                &source,
                provider,
                request.task_context,
                WORKING,
                probe.clone(),
            )
            .unwrap()
        } else {
            CheckedQuery::new(&source, provider, request.task_context, WORKING).unwrap()
        };
        let provider = query.provider();
        let inner = query.into_guard();
        assert!(inner.retained_value_owner().is_some());
        let owner = Arc::downgrade(&inner);
        records.lock().unwrap().push((
            account.clone(),
            job.clone(),
            owner,
            Arc::downgrade(request.task_context),
        ));
        let future_inner = inner.clone();
        let aliases = future_alias.clone();
        let drops = drops.clone();
        let seen = fenced.clone();
        let validation = prepay_probe_guard(&p, async move {
            let cleanup = observing.then(|| Cleanup(aliases.clone()));
            let result = future_inner.validate_after_execution().await;
            if result.is_ok() && observing {
                let snapshot = source.snapshot();
                assert_eq!(
                    (snapshot.metadata_in_flight, snapshot.data_in_flight),
                    (0, 0)
                );
                assert!(!snapshot.accounting_incomplete);
                assert!(snapshot.metadata_delivered > 0 && snapshot.data_delivered > 0);
                assert!(account.belongs_to(&job));
                assert_eq!(drops.load(Ordering::Acquire), 0);
                let mut alias = aliases.lock().unwrap();
                alias.closed = true;
                let buffer = alias
                    .buffer
                    .take()
                    .expect("actual key-excluding projected output");
                drop(alias);
                let before = account.reserved();
                drop(buffer);
                assert_eq!(drops.load(Ordering::Acquire), 1);
                assert_eq!(
                    before - account.reserved(),
                    WORKING as u64,
                    "last raw buffer releases original W after source quiescence"
                );
                seen.fetch_add(1, Ordering::AcqRel);
            }
            drop(cleanup);
            result
        })
        .unwrap();
        let prefix = "iceberg-complete-sha256:";
        let length = prefix.len() + 64;
        let payment = p.reserve(2 * length + arc_bytes::<Guard>() + 64).unwrap();
        let held = sessions
            .owned(id, Some(&request.window_id), "equality-oracle")
            .unwrap();
        let mut revision = String::with_capacity(length);
        revision.push_str(prefix);
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for byte in held.revision() {
            revision.push(HEX[(byte >> 4) as usize] as char);
            revision.push(HEX[(byte & 15) as usize] as char);
        }
        let source_revision = revision.clone();
        revision.replace_range(prefix.len() - 1..prefix.len(), "-");
        let validation = Mutex::new(Some(validation));
        drop(validation.lock().unwrap());
        Ok(QueryTable {
            provider,
            metadata: Vec::new(),
            source_revision,
            revision_id: revision,
            binding_profile_id: "target.iceberg.session.v1",
            guard: Arc::new(Guard {
                inner,
                validation,
                cleanup: observing.then(|| Cleanup(future_alias.clone())),
                _payment: payment,
            }),
        })
    });
    let read: ReadCallback = Arc::new(|_, _, _, _| {
        Err(AdapterFailure::new(
            "unexpectedLocalRead",
            "equality-oracle",
        ))
    });
    let (hosted, capture, admission) = start_ready(read, query);
    for (index, case) in mixed_cases().into_iter().enumerate() {
        let fixture = &fixtures[index];
        let session = open_ready_with_probe(&hosted, fixture, Some(&capture));
        let expected = mixed_oracle(case);
        assert_eq!(expected.len(), [7, 10, 7, 10, 10, 13, 16][index]);
        for _ in 0..2 {
            let result = hosted.claim_function_query(
                ready_read::QUERY,
                &session,
                "SELECT id FROM data ORDER BY id",
            );
            let (_, schema, batches) = decode_frame(&result.frame);
            assert_eq!(schema.fields().len(), 1);
            let actual = batches
                .iter()
                .flat_map(|batch| {
                    batch
                        .column(0)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap()
                        .values()
                        .iter()
                        .copied()
                })
                .collect::<Vec<_>>();
            assert_eq!(actual, expected);
            assert_eq!(result.plan_phases().len(), 4);
        }
        let window = hosted.claim_function_query(
            ready_read::QUERY,
            &session,
            "SELECT id FROM data WHERE id >= 100 ORDER BY id LIMIT 3 OFFSET 1",
        );
        let (_, _, batches) = decode_frame(&window.frame);
        let actual = batches
            .iter()
            .flat_map(|batch| {
                batch
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .values()
                    .iter()
                    .copied()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            actual,
            expected
                .iter()
                .copied()
                .filter(|id| *id >= 100)
                .skip(1)
                .take(3)
                .collect::<Vec<_>>()
        );
        // NoPredicate is unchanged: this WHERE is the engine residual. These
        // SQL assertions make no claim that planner replay prunes any Task.
        for sql in [
            "SELECT COUNT(*) AS n FROM data",
            "SELECT COUNT(id) AS n FROM data",
        ] {
            let result = hosted.claim_function_query(ready_read::QUERY, &session, sql);
            let (_, _, batches) = decode_frame(&result.frame);
            assert_eq!(rows(&batches), 1);
            assert_eq!(
                batches[0]
                    .column(0)
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .value(0),
                expected.len() as i64
            );
        }
        release(&hosted, &capture, fixture, &session);
        assert_retired(&observations);
    }
    let fixture = &fixtures[0];
    let session = open_ready(&hosted, fixture);
    {
        let mut alias = alias.lock().unwrap();
        assert!(alias.buffer.is_none());
        alias.closed = false;
    }
    enabled.store(true, Ordering::Release);
    let result = hosted.claim_function_query(
        ready_read::QUERY,
        &session,
        "SELECT COUNT(id) AS n FROM data",
    );
    let (_, _, batches) = decode_frame(&result.frame);
    assert_eq!(
        batches[0]
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        7
    );
    assert_eq!(fence_seen.load(Ordering::Acquire), 1);
    assert_eq!(reader_drops.load(Ordering::Acquire), 1);
    release(&hosted, &capture, fixture, &session);
    assert_retired(&observations);
    assert_eq!(
        admission
            .retained_headroom(capture.policy().unwrap())
            .unwrap(),
        full(&capture)
    );
}

#[test]
fn actual_mixed_bad_position_and_eq_preserve_first_cause_schema_and_w_then_same_host_recovers() {
    use prisena_plugin_iceberg::row_runtime::reader::{NativeReader, PositionParserErrorKind};
    use prisena_plugin_sdk::blocking_source::funded_task_table_blocking_batch_source;
    const CHILD: &str = "PRISENA_ACTUAL_MIXED_ERROR_CHILD";
    let roots = if let Some(value) = std::env::var_os(CHILD) {
        serde_json::from_str::<Vec<PathBuf>>(&value.into_string().unwrap()).unwrap()
    } else {
        let case = mixed_cases()[0];
        let fixtures = [
            mixed_fixture(case, true, false),
            mixed_fixture(case, false, false),
            mixed_fixture(
                Case {
                    positions_first: true,
                    ..case
                },
                false,
                true,
            ),
            mixed_fixture(case, false, false),
            mixed_fixture(case, true, true),
            mixed_fixture(case, false, false),
        ];
        let roots = fixtures
            .iter()
            .map(|fixture| &fixture.root)
            .collect::<Vec<_>>();
        let name = format!(
            "{}::actual_mixed_bad_position_and_eq_preserve_first_cause_schema_and_w_then_same_host_recovers",
            module_path!().split_once("::").unwrap().1
        );
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name, "--nocapture"])
            .env(CHILD, serde_json::to_string(&roots).unwrap())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while child.try_wait().unwrap().is_none() {
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                panic!(
                    "bounded mixed-error child timeout: {:?}",
                    child.wait_with_output().unwrap()
                );
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed; 0 failed"));
        return;
    };
    assert_eq!(roots.len(), 6);
    let fixtures = roots.into_iter().map(mixed_source).collect::<Vec<_>>();
    let selected = Arc::new(AtomicUsize::new(0));
    let mode = selected.clone();
    let completed = Arc::new(AtomicUsize::new(0));
    let done = completed.clone();
    let accounts = Arc::new(Mutex::new(Vec::new()));
    let records = accounts.clone();
    let drops = Arc::new(AtomicUsize::new(0));
    let observed_drops = drops.clone();
    let probe = ProjectedBatchProbe {
        on_batch: Arc::new(|_| ()),
        reader_drops: drops.clone(),
    };
    let read: ReadCallback = Arc::new(move |job, context, actual, held| {
        let index = mode.load(Ordering::Acquire);
        let invalid = index.is_multiple_of(2);
        records
            .lock()
            .unwrap()
            .push(job.local_execution.clone().unwrap());
        assert_eq!(held.row_members().unwrap().len(), 6);
        let p = QueryPlanningOwner::admit(actual.task_context, 32 * 1024 * 1024).unwrap();
        let source = QuerySource::new(
            held,
            &actual,
            actual.task_context,
            &job,
            context,
            p.clone(),
            read_limits(),
        )
        .unwrap();
        let provider = PaidProvider::new(&source, &actual).unwrap();
        let schemas = QuerySchemas::new(&source).unwrap();
        let expected = schemas.expected(&provider, None).unwrap();
        // Observer controls are independently prepaid. No new source, fake
        // batch, alternate parser, external schema owner or larger W is used.
        let slot_payment = p.reserve(arc_bytes::<ProviderSlot>() + 64).unwrap();
        let error_payment = p.reserve(arc_bytes::<ErrorAlias>()).unwrap();
        let slot = Arc::new(ProviderSlot {
            provider: Mutex::new(Some(provider)),
            _payment: slot_payment,
        });
        drop(slot.provider.lock().unwrap());
        let schema = expected.schema().clone();
        let factory_source = source.clone();
        let probe = probe.clone();
        let factory =
            move |rows, checkpoint, working, task: &Arc<datafusion::execution::TaskContext>| {
                let provider = slot.provider.lock().unwrap().take().unwrap();
                let execution = factory_source.execution(task, working, checkpoint).unwrap();
                let planned = provider
                    .prepare_scan(None, std::num::NonZeroUsize::MIN)
                    .unwrap()
                    .plan(execution)
                    .unwrap();
                let stream = planned
                    .probe_projected_batches(expected.clone(), rows, probe.clone())
                    .unwrap();
                Ok(stream.batches)
            };
        let funded = funded_task_table_blocking_batch_source(
            schema,
            WORKING,
            p.clone(),
            source.reads(),
            factory,
        )
        .unwrap();
        let mut stream = funded.execute(actual.task_context.clone());
        if invalid {
            let error = actual.runtime.block_on(async {
                loop {
                    match stream.next().await.expect("real wrong-ID file must fail") {
                        Ok(batch) => drop(batch),
                        Err(error) => break error,
                    }
                }
            });
            assert!(actual.runtime.block_on(stream.next()).is_none());
            let error = Arc::new(ErrorAlias {
                error,
                _payment: error_payment,
            });
            let last = error.clone();
            let addresses = if index == 0 {
                let original = NativeReader::probe_position_error(&error.error)
                    .expect("actual original position parser cause after valid EQ prefix");
                assert_eq!(original.kind(), PositionParserErrorKind::DataInvalid);
                assert!(!original.retryable());
                assert_eq!(
                    original.message(),
                    "negative position in delete file data/part-0.parquet: -1"
                );
                assert_eq!(original.raw_schema_field_count(), 2);
                assert_eq!(original.raw_schema_id(0), Some("2147483546"));
                assert!(original.paid_owner_counts().0 > 0 && original.paid_owner_counts().1 > 0);
                (
                    original.original_address(),
                    original.schema_payment_address(),
                    original.raw_schema_address(),
                )
            } else {
                // Both-malformed index4 MUST expose the first official EQ
                // failure, not the later malformed position file's cause.
                let original = NativeReader::probe_equality_error(&error.error)
                    .expect("actual native equality first cause");
                assert_eq!(original.kind(), PositionParserErrorKind::PreconditionFailed);
                assert!(!original.retryable());
                assert_eq!(original.raw_schema_field_count(), 4);
                assert_eq!(original.raw_schema_id(0), Some("99"));
                assert!(original.paid_owner_counts().0 > 0 && original.paid_owner_counts().1 > 0);
                assert!(NativeReader::probe_position_error(&error.error).is_none());
                (
                    original.original_address(),
                    original.schema_payment_address(),
                    original.raw_schema_address(),
                )
            };
            drop(stream);
            actual
                .runtime
                .block_on(funded.drain.close_and_wait())
                .unwrap();
            let failure = actual.runtime.block_on(source.finish()).unwrap_err();
            let RangeError::Source(cause) = &failure else {
                panic!("original failed producer fence: {failure:?}");
            };
            assert_eq!(
                cause.refusal(),
                Some(prisena_plugin_sdk::local_table::query_reads::TableReadRefusal::Accounting)
            );
            assert!(source.snapshot().accounting_incomplete);
            drop(failure);
            drop(funded);
            drop(schemas);
            drop(source);
            assert_eq!(observed_drops.load(Ordering::Acquire), 0);
            drop(error);
            if index == 0 {
                let original = NativeReader::probe_position_error(&last.error).unwrap();
                assert_eq!(
                    (
                        original.original_address(),
                        original.schema_payment_address(),
                        original.raw_schema_address()
                    ),
                    addresses
                );
                assert!(original.paid_owner_counts().1 > 0);
            } else {
                let original = NativeReader::probe_equality_error(&last.error).unwrap();
                assert_eq!(
                    (
                        original.original_address(),
                        original.schema_payment_address(),
                        original.raw_schema_address()
                    ),
                    addresses
                );
                assert!(original.paid_owner_counts().1 > 0);
            }
            assert!(actual.task_context.memory_pool().reserved() > 0);
            assert_eq!(observed_drops.load(Ordering::Acquire), 0);
            drop(last);
            assert_eq!(observed_drops.load(Ordering::Acquire), 1);
        } else {
            drop(error_payment);
            let mut actual_ids = Vec::new();
            actual.runtime.block_on(async {
                while let Some(batch) = stream.next().await {
                    let batch = batch.unwrap();
                    actual_ids.extend(
                        batch
                            .column(0)
                            .as_any()
                            .downcast_ref::<Int64Array>()
                            .unwrap()
                            .values()
                            .iter()
                            .copied(),
                    );
                }
            });
            actual_ids.sort_unstable();
            assert_eq!(actual_ids, mixed_oracle(mixed_cases()[0]));
            drop(stream);
            actual
                .runtime
                .block_on(funded.drain.close_and_wait())
                .unwrap();
            assert!(
                !actual
                    .runtime
                    .block_on(source.finish())
                    .unwrap()
                    .accounting_incomplete
            );
            drop(funded);
            drop(schemas);
            drop(source);
            assert_eq!(observed_drops.load(Ordering::Acquire), 1);
        }
        drop(p);
        assert_eq!(actual.task_context.memory_pool().reserved(), 0);
        done.fetch_add(1, Ordering::AcqRel);
        Err(AdapterFailure::new(
            "icebergMixedLifetimeComplete",
            "mechanism-only",
        ))
    });
    let query: QueryCallback =
        Arc::new(|_, _, _| Err(AdapterFailure::new("unexpectedQuery", "equality-error")));
    let (hosted, capture, admission) = start_ready(read, query);
    for (index, fixture) in fixtures.iter().enumerate() {
        selected.store(index, Ordering::Release);
        drops.store(0, Ordering::Release);
        let session = open_ready(&hosted, fixture);
        let job = hosted
            .workbench
            .submit_job(
                ready_read::READ,
                &FormatJobTarget::Session {
                    session_handle: session.clone(),
                },
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
                HostedPlugin::policy(),
            )
            .unwrap();
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("icebergMixedLifetimeComplete")
        );
        assert!(terminal.result.is_none());
        assert_eq!(completed.load(Ordering::Acquire), index + 1);
        assert_eq!(drops.load(Ordering::Acquire), 1);
        let usage = accounts.lock().unwrap()[index].usage();
        assert_eq!(
            (usage.reserved, usage.registrations, usage.fault),
            (0, 0, false)
        );
        release(&hosted, &capture, fixture, &session);
        assert_eq!(
            admission
                .retained_headroom(capture.policy().unwrap())
                .unwrap(),
            full(&capture)
        );
    }
}
