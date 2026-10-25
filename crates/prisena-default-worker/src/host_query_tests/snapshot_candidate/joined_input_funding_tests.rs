//! One concrete original-P/C/read-scope join, before full planner/decoder W.
use super::*;
use prisena_plugin_delta::logical_component_fixture::FixtureError;
use prisena_plugin_delta::logical_component_fixture::source_funding::QueryInputFailure;
use prisena_plugin_sdk::query_funding::FundingError;

struct JoinedInputAdapter {
    delegate: LocalAdapter,
    held: Mutex<Option<HeldFixtureOpen>>,
    one_less: bool,
    completed: AtomicBool,
    payment: Mutex<
        Option<std::sync::Weak<prisena_plugin_delta::logical_component_fixture::FixturePayment>>,
    >,
}
impl DefaultFormatAdapter for JoinedInputAdapter {
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        self.delegate.local_live_read_profile(operation)
    }
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        self.delegate.contribution(platform)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.delegate.execute(job, context)
    }
    fn release_session(&self, id: &str) {
        self.delegate.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.delegate.release_owner(owner);
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        let held = self
            .held
            .lock()
            .unwrap()
            .take()
            .expect("one original source callback");
        self.run_joined(job, context, actual, held)
    }
}
impl JoinedInputAdapter {
    fn run_joined(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
        held: HeldFixtureOpen,
    ) -> Result<AdapterResult, AdapterFailure> {
        let account = job.local_execution.as_ref().expect("same actual local Job");
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        self.delegate.0.constructors.fetch_add(1, Ordering::AcqRel);
        {
            let mut observed = self.delegate.0.observed.lock().unwrap();
            observed.handles.push(account.clone());
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        let quote = trace::capture_inspect(
            || held.joined_input_planning(),
            |_, log, _| assert_eq!(log.count, 0, "joined quote borrows original dimensions"),
        )
        .unwrap();
        assert_eq!(
            quote.source.total,
            quote.source.read_controls + quote.source.required_attempt
        );
        assert!(
            quote.source.total < 128 * 1024 * 1024,
            "actual sealed source replaces the old trusted allowance"
        );
        assert_eq!(
            quote.total,
            quote.constructor + quote.source.total + quote.bridge.total
        );
        let callback = QueryTableReads::read_storage_bytes(4).unwrap();
        let total_p = QueryPlanningOwner::control_bytes()
            .unwrap()
            .checked_add(quote.total)
            .unwrap()
            .checked_add(callback)
            .unwrap()
            .checked_sub(usize::from(self.one_less))
            .unwrap();
        let p = QueryPlanningOwner::admit(actual.task_context, total_p).unwrap();
        // Withhold future callback storage before C. It cannot disguise q−1;
        // release this receipt only when the SDK actually assumes that charge.
        let future_callback = p.reserve(callback).unwrap();
        let limits = QueryReadLimits {
            metadata_bytes: 1024 * 1024,
            data_bytes: 32 * 1024 * 1024,
            total_bytes: 33 * 1024 * 1024,
        };
        let result = trace::capture_inspect(
            || held.funded_query_input(&actual, &job, context, p.clone(), limits),
            |result, log, _| {
                if self.one_less {
                    assert!(matches!(
                        result,
                        Err(QueryInputFailure::Constructor(FixtureError::Funding(
                            FundingError::Capacity
                        )))
                    ));
                    assert_eq!(
                        log.count, 0,
                        "the same full q is requested before C/source/range allocations"
                    );
                }
            },
        );
        if self.one_less {
            assert!(matches!(
                result,
                Err(QueryInputFailure::Constructor(FixtureError::Funding(
                    FundingError::Capacity
                )))
            ));
            drop(future_callback);
        } else {
            let input = result.unwrap();
            let payment = input.payment_weak();
            assert_eq!(input.source_snapshot(), QueryReadSnapshot::default());
            drop(future_callback);
            let bytes = input
                .ranges()
                .metadata_range(0, 0..4, callback as u64)
                .unwrap();
            assert_eq!(bytes.as_ref(), b"PAR1");
            assert_eq!(input.source_snapshot().metadata_delivered, 4);
            assert_eq!(
                input.source_snapshot(),
                input.ranges().snapshot(),
                "constructor and physical range observations belong to one original scope"
            );
            let alias = bytes.clone();
            drop(bytes);
            let schema = input.provider().schema();
            let fence = actual.runtime.block_on(input.ranges().finish()).unwrap();
            assert_eq!(fence.metadata_delivered, 4);
            assert_eq!(fence.data_delivered, 0);
            assert_eq!(
                alias.as_ref(),
                b"PAR1",
                "source quiescence is not Bytes last Drop"
            );
            drop(input);
            assert!(payment.upgrade().is_some());
            assert_eq!(actual.task_context.memory_pool().reserved(), total_p);
            assert!(!schema.fields().is_empty());
            drop(schema);
            drop(alias);
            assert!(
                payment.upgrade().is_some(),
                "actual Job escrow follows payload cleanup"
            );
            *self.payment.lock().unwrap() = Some(payment);
        }
        drop(p);
        drop(held);
        self.completed.store(true, Ordering::Release);
        Err(AdapterFailure::new(
            "joinedInputFundingComplete",
            "mechanism-only",
        ))
    }
}
#[test]
fn joined_original_constructor_source_and_range_controls_prepay_q_before_copies() {
    prisena_plugin_delta::logical_component_fixture::prepare_fixed_constructor_bootstrap();
    let source = Source::new();
    let (metadata_host, metadata_session, held) = range_table(&source);
    let data = source.root.join("range-fixture/part.parquet");
    for one_less in [true, false] {
        let probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
        let adapter = Arc::new(JoinedInputAdapter {
            delegate: LocalAdapter(probe.clone()),
            held: Mutex::new(Some(held.clone())),
            one_less,
            completed: AtomicBool::new(false),
            payment: Mutex::new(None),
        });
        let assembly =
            crate::adapter::assemble_worker(&native_platform(), adapter.clone(), None).unwrap();
        let hosted = HostedPlugin::serve(
            "parquet",
            "prisena.format.parquet.v1".into(),
            assembly,
            None,
        );
        let _unblock = Unblock(probe.clone());
        let callback_source = Source::new();
        let session = open(&hosted, &callback_source);
        let job = submit_local(&hosted, &session);
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("joinedInputFundingComplete")
        );
        assert!(adapter.completed.load(Ordering::Acquire));
        assert_eq!(probe.constructors.load(Ordering::Acquire), 1);
        assert!(adapter.held.lock().unwrap().is_none());
        assert_zero(&probe);
        if let Some(payment) = adapter.payment.lock().unwrap().as_ref() {
            assert!(payment.upgrade().is_none());
        }
        assert!(hosted.connection.is_live());
    }
    assert_eq!(source_descriptor_count::<8>(&data), 1);
    assert!(
        metadata_host
            .workbench
            .release_session_reference(&metadata_session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    drop(held);
    wait_source_closed(&data);
    assert!(metadata_host.connection.is_live());
}

#[test]
fn joined_funding_on_the_same_actual_delta_session_job_and_source() {
    use prisena_plugin_delta::logical_component_fixture::same_session_probe;
    prisena_plugin_delta::logical_component_fixture::prepare_fixed_constructor_bootstrap();
    for one_less in [true, false] {
        let source = Source::new();
        let root = range_fixture(&source);
        let data = root.join("part.parquet");
        let probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
        let recorded = Arc::new(JoinedInputAdapter {
            delegate: LocalAdapter(probe.clone()),
            held: Mutex::new(None),
            one_less,
            completed: AtomicBool::new(false),
            payment: Mutex::new(None),
        });
        let callback_record = recorded.clone();
        let callback: same_session_probe::SameSessionInputProbe =
            Arc::new(move |job, context, actual, held| {
                callback_record.run_joined(job, context, actual, held)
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
        let (session, _) = open_table(&hosted, &root, "same-source-original-open", b"{}").unwrap();
        assert_eq!(source_descriptor_count::<8>(&data), 1);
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
            Some("joinedInputFundingComplete")
        );
        assert!(recorded.completed.load(Ordering::Acquire));
        assert_eq!(probe.constructors.load(Ordering::Acquire), 1);
        assert_zero(&probe);
        if let Some(payment) = recorded.payment.lock().unwrap().as_ref() {
            assert!(payment.upgrade().is_none());
        }
        assert_eq!(
            source_descriptor_count::<8>(&data),
            1,
            "legitimate Delta File still retains its source"
        );
        assert!(
            hosted
                .workbench
                .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
                .unwrap()
        );
        wait_source_closed(&data);
        assert!(
            hosted.connection.is_live(),
            "no second metadata Host or source grant was used"
        );
    }
}

#[path = "forwarded_range_tests.rs"]
mod forwarded_range_tests;

#[path = "checked_delta_query_tests.rs"]
mod checked_delta_query_tests;
