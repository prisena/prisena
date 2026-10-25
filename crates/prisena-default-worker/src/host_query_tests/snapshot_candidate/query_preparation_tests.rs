use super::*;
use prisena_plugin_delta::logical_component_fixture::FixtureError;
use prisena_plugin_sdk::query_funding::FundingError;
use std::error::Error;

impl JoinedInputAdapter {
    fn preparation_error_aliases(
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
        let quote = held.native_joined_input_planning().unwrap();
        let fixture_native = 8 * 1024 * 1024;
        let total_p = QueryPlanningOwner::control_bytes().unwrap() + quote.total + fixture_native;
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
        let original_c = input.payment_weak();
        let prefix = input.checked_query_preparation_parts(&actual).unwrap();
        assert_eq!(
            prefix.total,
            prefix.native_controls + prefix.task_identifier + prefix.first_error
        );
        assert!(prefix.total < fixture_native);
        // Constructor's successful temporary Required listing has refunded.
        // Withhold that exact term and the unused native policy ceiling. Only
        // the actual input-bound prefix remains available; the evaluator's
        // separate next reservation must fail without borrowing either term.
        let future_required = planning.reserve(quote.source.required_attempt).unwrap();
        let unused_native = planning.reserve(fixture_native - prefix.total).unwrap();
        let error = match input.checked_query(&actual, fixture_native) {
            Ok(_) => panic!("evaluator controls must not borrow future Required capacity"),
            Err(error) => error,
        };
        let native_payment = error
            .payment_witness()
            .expect("actual post-payment failure");
        let cause = error
            .source()
            .unwrap()
            .downcast_ref::<datafusion::error::DataFusionError>()
            .unwrap();
        assert!(
            matches!(cause, datafusion::error::DataFusionError::External(error)
            if matches!(error.downcast_ref::<FixtureError>(), Some(FixtureError::Funding(FundingError::Capacity))))
        );
        assert!(native_payment.is_live());
        assert!(matches!(
            planning.reserve(prefix.total),
            Err(FundingError::Capacity)
        ));
        let error = Arc::new(error);
        let retained = error.clone();
        drop(error);
        assert!(native_payment.is_live());
        drop(retained);
        assert!(!native_payment.is_live());
        let returned = planning.reserve(prefix.total).unwrap();
        drop(returned);
        drop(unused_native);
        drop(future_required);
        drop(planning);
        drop(held);
        assert_eq!(
            actual.task_context.memory_pool().reserved(),
            total_p,
            "only original current-Job C/P escrow remains after the native error's last Drop"
        );
        *self.payment.lock().unwrap() = Some(original_c);
        self.completed.store(true, Ordering::Release);
        Err(AdapterFailure::new(
            "queryPreparationFundingErrorComplete",
            "mechanism-only",
        ))
    }
}

#[test]
fn actual_query_preparation_error_keeps_original_c_p_until_last_error_alias() {
    prisena_plugin_delta::logical_component_fixture::prepare_fixed_constructor_bootstrap();
    let source = Source::new();
    let root = range_fixture(&source);
    let path = root.join("part.parquet");
    let probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
    let recorded = Arc::new(JoinedInputAdapter {
        delegate: LocalAdapter(probe.clone()),
        held: Mutex::new(None),
        one_less: false,
        completed: AtomicBool::new(false),
        payment: Mutex::new(None),
    });
    let record = recorded.clone();
    let callback: same_session_probe::SameSessionInputProbe =
        Arc::new(move |job, context, actual, held| {
            record.preparation_error_aliases(job, context, actual, held)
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
    let (session, _) =
        open_table(&hosted, &root, "original-preparation-error-open", b"{}").unwrap();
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
        Some("queryPreparationFundingErrorComplete")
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
    assert_eq!(source_descriptor_count::<8>(&path), 1);
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    wait_source_closed(&path);
    assert!(hosted.connection.is_live());
}
