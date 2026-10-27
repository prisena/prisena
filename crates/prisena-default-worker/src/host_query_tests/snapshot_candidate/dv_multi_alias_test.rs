//! Same actual central context, bounded500-row Preview and raw native alias.
use super::*;
impl JoinedInputAdapter {
    fn multi_dv_alias(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
        held: HeldFixtureOpen,
    ) -> Result<AdapterResult, AdapterFailure> {
        let account = job.local_execution.as_ref().unwrap();
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        assert_eq!(actual.task_context.session_config().batch_size(), 8192);
        assert_eq!(
            actual.task_context.session_config().target_partitions(),
            OrdinarySettings::Defaults.observed_partitions()
        );
        self.delegate.0.constructors.fetch_add(1, Ordering::AcqRel);
        {
            let mut observed = self.delegate.0.observed.lock().unwrap();
            observed.handles.push(account.clone());
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        let quote = held.native_joined_input_planning().unwrap();
        let total_p = QueryPlanningOwner::control_bytes().unwrap() + quote.total + 48 * 1024 * 1024;
        let planning = QueryPlanningOwner::admit(actual.task_context, total_p).unwrap();
        let input = held
            .funded_native_query_input(
                &actual,
                &job,
                context,
                planning.clone(),
                QueryReadLimits {
                    metadata_bytes: 4 * 1024 * 1024,
                    data_bytes: 8 * 1024 * 1024,
                    total_bytes: 12 * 1024 * 1024,
                },
            )
            .unwrap();
        let payment = input.payment_weak();
        let query = input.checked_query(&actual, 8 * 1024 * 1024).unwrap();
        let frame = actual
            .session
            .read_table(query.provider())
            .unwrap()
            .select_columns(&["value"])
            .unwrap()
            .limit(0, Some(500))
            .unwrap();
        let plan = actual
            .runtime
            .block_on(frame.create_physical_plan())
            .unwrap();
        let batches = actual
            .runtime
            .block_on(datafusion::physical_plan::collect(
                plan.clone(),
                actual.task_context.clone(),
            ))
            .unwrap();
        assert_eq!(rows(&batches), 500);
        let expected = expected_values();
        let mut seen = BTreeSet::new();
        for batch in &batches {
            let values = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap();
            for value in values.values() {
                assert!(expected.contains(value));
                assert!(seen.insert(*value));
            }
        }
        // No ORDER BY copy is inserted in this bounded physical Preview. This
        // actual raw value Buffer must retain original native mask/W, not only
        // an ArrayRef facade or a framework IPC copy.
        let alias = batches
            .last()
            .unwrap()
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .values()
            .inner()
            .clone();
        drop(batches);
        drop(plan);
        drop(frame);
        let fence = actual.runtime.block_on(query.finish()).unwrap();
        assert!(fence.metadata_delivered > 0);
        assert!(fence.data_delivered > 0);
        drop(query);
        drop(planning);
        drop(held);
        assert!(
            actual.task_context.memory_pool().reserved() > total_p,
            "raw Buffer still owns actual native W after sourcejoin/finalRequired"
        );
        drop(alias);
        assert_eq!(
            actual.task_context.memory_pool().reserved(),
            total_p,
            "last Buffer releases W; original current Job C/P escrow remains until callback exit"
        );
        *self.payment.lock().unwrap() = Some(payment);
        self.completed.store(true, Ordering::Release);
        Err(AdapterFailure::new(
            "checkedMultiDvAliasComplete",
            "mechanism-only",
        ))
    }
}
#[test]
fn actual_multi_file_dv_500_row_raw_alias_survives_original_join_and_final_required() {
    if !exact_child(
        concat!(
            module_path!(),
            "::actual_multi_file_dv_500_row_raw_alias_survives_original_join_and_final_required"
        ),
        "PRISENA_DELTA_MULTI_DV_ALIAS_CHILD",
    ) {
        return;
    }
    prisena_plugin_delta::logical_component_fixture::prepare_fixed_constructor_bootstrap();
    let source = Source::new();
    let fixture = prepare_multi(&source);
    // Existing256MiB mechanism profile and48/8 ceilings are unchanged.
    let mut probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
    Arc::get_mut(&mut probe)
        .unwrap()
        .profile
        .execution
        .batch_size = 8192;
    // LocalLiveRead accepts a positive actual partition count, not the
    // ordinary Query setting's auto0 sentinel. Derive the same default count;
    // the separate ordinary tests still assert frozen8192/auto0 verbatim.
    Arc::get_mut(&mut probe)
        .unwrap()
        .profile
        .execution
        .target_partitions = OrdinarySettings::Defaults.observed_partitions();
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
            callback_record.multi_dv_alias(job, context, actual, held)
        });
    let adapter = same_session_probe::create(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &fixture.root,
        probe.profile,
        callback,
    );
    let assembly = crate::adapter::assemble_worker(
        &native_platform(),
        adapter,
        Some(&same_session_probe::MANIFEST),
    )
    .unwrap();
    let hosted = HostedPlugin::serve(
        "delta",
        same_session_probe::MANIFEST.provider_id(),
        assembly,
        None,
    );
    let (session, _) = open_table(&hosted, &fixture.root, "multi-dv-alias-open", b"{}").unwrap();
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
        Some("checkedMultiDvAliasComplete")
    );
    assert!(recorded.completed.swap(false, Ordering::AcqRel));
    assert_eq!(probe.constructors.load(Ordering::Acquire), 1);
    assert_eq!(probe.observed.lock().unwrap().handles.len(), 1);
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
    for case in &CASES {
        assert_eq!(
            source_descriptor_count::<8>(&fixture.root.join(case.name)),
            1
        );
    }
    assert_eq!(source_descriptor_count::<8>(&fixture.external), 1);
    release_multi_dv(&hosted, &session, &fixture);
}
