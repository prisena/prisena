//! The actual Fn4 producer transports bare Arrow aliases, without an external
//! queue of helper owners. This test still uses a named trusted P setup grant;
//! it does not qualify the full planner/reader/encoding bill or production Rows.
use super::*;
use prisena_plugin_delta::logical_component_fixture::same_session_probe;
use prisena_plugin_sdk::blocking_source::funded_task_table_blocking_batch_source;

impl JoinedInputAdapter {
    fn run_forwarded(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
        held: HeldFixtureOpen,
    ) -> Result<AdapterResult, AdapterFailure> {
        let account = job.local_execution.as_ref().unwrap();
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        self.delegate.0.constructors.fetch_add(1, Ordering::AcqRel);
        {
            let mut observed = self.delegate.0.observed.lock().unwrap();
            observed.handles.push(account.clone());
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        let quote = held.joined_input_planning().unwrap();
        // Original C/read/range fees are input-bound. The separate 32-MiB
        // finite source-fixture grant pays this unfinished metadata preparation
        // and SDK declaration; it is explicitly not a production P formula.
        let total_p = QueryPlanningOwner::control_bytes()
            .unwrap()
            .checked_add(quote.total)
            .unwrap()
            .checked_add(32 * 1024 * 1024)
            .unwrap();
        let p = QueryPlanningOwner::admit(actual.task_context, total_p).unwrap();
        let input = held
            .funded_query_input(
                &actual,
                &job,
                context,
                p.clone(),
                QueryReadLimits {
                    metadata_bytes: 4 * 1024 * 1024,
                    data_bytes: 8 * 1024 * 1024,
                    total_bytes: 12 * 1024 * 1024,
                },
            )
            .unwrap();
        let schema = input.provider().schema();
        let factory_scope = input.ranges().clone();
        let expected_task = Arc::downgrade(actual.task_context);
        let final_witness = Arc::new(Mutex::new(None));
        let factory_witness = final_witness.clone();
        let source = funded_task_table_blocking_batch_source(
            schema,
            64 * 1024 * 1024,
            p.clone(),
            input.ranges().reads(),
            move |batch_size, checkpoint, working, task| {
                assert!(
                    std::sync::Weak::ptr_eq(&expected_task, &Arc::downgrade(task)),
                    "Fn4 receives the same actual submitted Job TaskContext Arc"
                );
                working.validate_resource_context(task).unwrap();
                let prepared = factory_scope
                    .prepare_execution(0, working)
                    .map_err(|error| factory_scope.execution_error(error))?;
                let mut rows = prepared
                    .reader(&[0], batch_size.min(256), checkpoint)
                    .map_err(|error| factory_scope.execution_error(error))?;
                let scope = factory_scope.clone();
                let witness = factory_witness.clone();
                Ok(Box::new(std::iter::from_fn(move || match rows.next() {
                    Some(Ok(original)) => {
                        let view = scope.forward_batch(original).map_err(|error| {
                            datafusion::error::DataFusionError::External(Box::new(error))
                        });
                        Some(view.map(|view| {
                            assert_eq!(view.first_physical_row() % 256, 0);
                            if view.first_physical_row() + view.batch().num_rows() as u64 == 16_384
                            {
                                *witness.lock().unwrap() = Some(view.witness());
                            }
                            view.into_batch()
                        }))
                    }
                    Some(Err(error)) => Some(Err(scope.execution_error(error))),
                    None => {
                        assert!(rows.is_complete());
                        assert!(rows.io_stats().column_chunk_requests >= 4);
                        None
                    }
                })))
            },
        )
        .unwrap();
        let mut stream = source.execute(actual.task_context.clone());
        let mut next = 0i64;
        let mut last = None;
        while let Some(batch) = actual.runtime.block_on(stream.try_next()).unwrap() {
            let values = batch
                .column(0)
                .as_any()
                .downcast_ref::<datafusion::arrow::array::Int64Array>()
                .unwrap();
            for index in 0..values.len() {
                assert_eq!(values.value(index), next);
                next += 1;
            }
            // All earlier bare RecordBatch values drop immediately. There is
            // no FileHold/Vec of original leases or caller-side owner pairing.
            if next == 16_384 {
                last = Some(batch);
            }
        }
        assert_eq!(next, 16_384);
        drop(stream);
        actual
            .runtime
            .block_on(source.drain.close_and_wait())
            .unwrap();
        let fence = actual.runtime.block_on(input.ranges().finish()).unwrap();
        assert!(fence.metadata_delivered > 0);
        assert!(fence.data_delivered > 2 * 65536);
        let last = last.unwrap();
        let column = last.column(0).clone();
        let data = column.to_data();
        let buffer = data.buffers()[0].slice_with_length(8, 8);
        assert_eq!(
            i64::from_ne_bytes(buffer.as_slice().try_into().unwrap()),
            16_129
        );
        let witness = final_witness.lock().unwrap().take().unwrap();
        assert!(witness.is_live());
        let payment = input.payment_weak();
        drop(last);
        drop(source);
        drop(input);
        drop(p);
        drop(held);
        assert!(witness.is_live());
        assert!(actual.task_context.memory_pool().reserved() >= total_p + 64 * 1024 * 1024);
        drop(column);
        assert!(
            witness.is_live(),
            "ArrayData and Buffer still retain the same lease"
        );
        drop(data);
        assert!(
            witness.is_live(),
            "the final bare Buffer slice alone retains the lease"
        );
        drop(buffer);
        assert!(!witness.is_live());
        assert_eq!(
            actual.task_context.memory_pool().reserved(),
            total_p,
            "W refunds only after the final Buffer alias; original P/C remains in actual Job escrow"
        );
        assert!(payment.upgrade().is_some());
        *self.payment.lock().unwrap() = Some(payment);
        self.completed.store(true, Ordering::Release);
        Err(AdapterFailure::new(
            "forwardedRangeAliasesComplete",
            "mechanism-only",
        ))
    }
}

#[test]
fn actual_same_delta_job_fn4_buffer_aliases_keep_original_w_until_last_drop() {
    prisena_plugin_delta::logical_component_fixture::prepare_fixed_constructor_bootstrap();
    let source = Source::new();
    let root = range_fixture(&source);
    let data = root.join("part.parquet");
    let mut probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
    Arc::get_mut(&mut probe)
        .unwrap()
        .profile
        .execution
        .batch_size = 256;
    let recorded = Arc::new(JoinedInputAdapter {
        delegate: LocalAdapter(probe.clone()),
        held: Mutex::new(None),
        one_less: false,
        completed: AtomicBool::new(false),
        payment: Mutex::new(None),
    });
    let callback_record = recorded.clone();
    let callback: same_session_probe::SameSessionInputProbe =
        Arc::new(move |job, context, actual, held| {
            callback_record.run_forwarded(job, context, actual, held)
        });
    let adapter = same_session_probe::create(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
        probe.profile,
        callback,
    );
    let assembly = crate::adapter::assemble_worker(
        &native_platform(),
        adapter,
        Some(&same_session_probe::MANIFEST),
    )
    .unwrap();
    let declared = assembly
        .catalog()
        .operation_catalog()
        .operations
        .iter()
        .find(|operation| operation.operation_key == same_session_probe::OPERATION)
        .unwrap();
    assert_eq!(
        declared.class,
        prisena_format_plugin_contract::OperationClassV1::LiveRead
    );
    let hosted = HostedPlugin::serve(
        "delta",
        same_session_probe::MANIFEST.provider_id(),
        assembly,
        None,
    );
    let (session, _) = open_table(&hosted, &root, "same-source-forwarded-open", b"{}").unwrap();
    let job = hosted
        .workbench
        .submit_job(
            same_session_probe::OPERATION,
            &prisena_core::FormatJobTarget::Session {
                session_handle: session.clone(),
            },
            prisena_core::PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("forwardedRangeAliasesComplete")
    );
    assert!(recorded.completed.load(Ordering::Acquire));
    assert_eq!(probe.constructors.load(Ordering::Acquire), 1);
    assert_zero(&probe);
    assert!(
        recorded
            .payment
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .upgrade()
            .is_none()
    );
    assert_eq!(source_descriptor_count::<8>(&data), 1);
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    wait_source_closed(&data);
    assert!(hosted.connection.is_live());
}
