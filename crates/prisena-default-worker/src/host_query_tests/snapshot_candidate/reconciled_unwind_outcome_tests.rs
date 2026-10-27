//! Same original payment through genuine Host success/failure/cancellation.
//! LiveRead has no execution-timeout policy; this module does not invent one.
use super::*;
use prisena_format_worker_runtime::LocalExecutionError;
use prisena_plugin_delta::logical_component_fixture::FixtureError;
use prisena_plugin_sdk::document_support::{RowsWindow, encode_rows_frame};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum OutcomeMode {
    Success,
    Failure,
    Cancel,
}
struct RejectedOwner(Arc<AtomicUsize>);
impl Drop for RejectedOwner {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::AcqRel);
    }
}
struct OutcomePaymentAdapter {
    delegate: LocalAdapter,
    held: Mutex<Option<HeldFixtureOpen>>,
    observed: Arc<PanicObservation>,
    mode: OutcomeMode,
    wrong_and_duplicate_checked: AtomicBool,
}
impl DefaultFormatAdapter for OutcomePaymentAdapter {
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
        mut job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        let account = job.local_execution.as_ref().unwrap().clone();
        assert!(account.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
        assert!(
            job.query_memory.is_none()
                && job.query_settings.is_none()
                && job.query_resources.is_none()
        );
        self.delegate.0.constructors.fetch_add(1, Ordering::AcqRel);
        {
            let mut observed = self.delegate.0.observed.lock().unwrap();
            observed.handles.push(account.clone());
            observed.task = Some(Arc::downgrade(actual.task_context));
            observed.pool = Some(Arc::downgrade(actual.task_context.memory_pool()));
        }
        let held = self
            .held
            .lock()
            .unwrap()
            .take()
            .expect("one original held Session");
        let p = QueryPlanningOwner::admit(actual.task_context, 128 * 1024 * 1024).unwrap();
        let before = actual.task_context.memory_pool().reserved();
        // The actual handle stays genuine; a wrong Job identity must refuse
        // before C/typed construction, without installing or poisoning it.
        for identity in 0..3 {
            match identity {
                0 => job.job_id.push('#'),
                1 => job.worker_group_id.push('#'),
                _ => job.process_epoch.push('#'),
            }
            let wrong = held.reconciled_no_stats_with_unwind_payment(
                &actual,
                p.clone(),
                context.clone(),
                &job,
            );
            assert!(matches!(
                wrong,
                Err(FixtureError::Profile("different local Job account"))
            ));
            match identity {
                0 => assert_eq!(job.job_id.pop(), Some('#')),
                1 => assert_eq!(job.worker_group_id.pop(), Some('#')),
                _ => assert_eq!(job.process_epoch.pop(), Some('#')),
            }
            assert_eq!(actual.task_context.memory_pool().reserved(), before);
            assert!(!account.usage().fault);
        }
        let fixture = held
            .reconciled_no_stats_with_unwind_payment(&actual, p.clone(), context.clone(), &job)
            .unwrap();
        fixture.final_required().unwrap();
        let payment = fixture.payment_weak();
        let rejected = Arc::new(AtomicUsize::new(0));
        assert_eq!(
            account.retain_unwind_payment(Arc::new(RejectedOwner(rejected.clone()))),
            Err(LocalExecutionError::Capacity),
        );
        assert_eq!(
            rejected.load(Ordering::Acquire),
            1,
            "rejected duplicate owner is released"
        );
        assert!(
            payment.upgrade().is_some(),
            "duplicate leaves the first exact owner installed"
        );
        self.wrong_and_duplicate_checked
            .store(true, Ordering::Release);
        let provider = fixture.provider();
        let schema = provider.schema();
        *self.observed.payment.lock().unwrap() = Some(payment.clone());
        *self.observed.schema.lock().unwrap() = Some(Arc::downgrade(&schema));
        let frame = if self.mode == OutcomeMode::Success {
            let batches = [RecordBatch::new_empty(schema.clone())];
            Some(
                encode_rows_frame(
                    schema.clone(),
                    &batches,
                    RowsWindow {
                        offset: 0,
                        limit: 8,
                        total: None,
                        scope: &[],
                        unavailable: None,
                        total_columns: schema.fields().len() as u64,
                        annotations: &[],
                        notes: &[],
                        warnings: &[],
                    },
                    job.result_policy.payload_bytes,
                )
                .unwrap(),
            )
        } else {
            None
        };
        drop(provider);
        drop(fixture);
        drop(p);
        let alias = OriginalSchemaPanic {
            schema: Some(schema),
            payment,
            pool: Arc::downgrade(actual.task_context.memory_pool()),
            observed: self.observed.clone(),
        };
        self.delegate
            .0
            .callback_ready
            .store(true, Ordering::Release);
        if self.mode == OutcomeMode::Cancel {
            actual.runtime.block_on(context.cancelled());
        }
        drop(alias);
        assert!(
            self.observed
                .payment
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .upgrade()
                .is_some(),
            "escrow retains original payment until the callback outcome is consumed"
        );
        match self.mode {
            OutcomeMode::Success => Ok(AdapterResult {
                private_result: crate::host_query_tests::mint_test_local_reply(
                    &context,
                    &frame.unwrap(),
                )?,
                published_session_id: None,
                query_run: None,
                generation_result: None,
            }),
            OutcomeMode::Failure => Err(AdapterFailure::new(
                "originalPaymentOutcomeFailure",
                "mechanism-only",
            )),
            OutcomeMode::Cancel => context.check_cancelled().map(|_| unreachable!()),
        }
    }
}
fn run_actual_outcome(mode: OutcomeMode, late_install: bool) {
    let source = Source::new();
    let (metadata_host, metadata_session, held) = held(&source, 1, false, false);
    let data = source.root.join("reconciled-fixture/part.parquet");
    let observed = Arc::new(PanicObservation::default());
    let probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
    let adapter = Arc::new(OutcomePaymentAdapter {
        delegate: LocalAdapter(probe.clone()),
        held: Mutex::new(Some(held.clone())),
        observed: observed.clone(),
        mode,
        wrong_and_duplicate_checked: AtomicBool::new(false),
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
    let session = open(&hosted, &source);
    let job = submit_local(&hosted, &session);
    if mode == OutcomeMode::Cancel {
        wait_flag(&probe.callback_ready);
        hosted.workbench.cancel_job(&job).unwrap();
    }
    let terminal = hosted.wait_terminal(&job);
    let expected = match mode {
        OutcomeMode::Success => JobState::Succeeded,
        OutcomeMode::Failure => JobState::Failed,
        OutcomeMode::Cancel => JobState::Canceled,
    };
    assert_eq!(state(&terminal), expected, "{terminal:?}");
    if mode == OutcomeMode::Failure {
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("originalPaymentOutcomeFailure")
        );
    }
    assert!(adapter.wrong_and_duplicate_checked.load(Ordering::Acquire));
    assert_eq!(observed.payload_drops.load(Ordering::Acquire), 1);
    assert!(
        observed
            .payment_live_before_schema_drop
            .load(Ordering::Acquire)
    );
    assert!(
        observed
            .payment_live_after_schema_drop
            .load(Ordering::Acquire)
    );
    assert!(
        observed
            .original_pool_prepaid_at_payload_drop
            .load(Ordering::Acquire)
    );
    assert!(
        observed
            .schema
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .upgrade()
            .is_none()
    );
    assert!(
        observed
            .payment
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .upgrade()
            .is_none()
    );
    assert_zero(&probe);
    assert_eq!(probe.constructors.load(Ordering::Acquire), 1);
    assert_eq!(probe.observed.lock().unwrap().handles.len(), 1);
    assert!(hosted.connection.is_live());
    assert_eq!(source_descriptor_count::<8>(&data), 1);
    assert!(
        metadata_host
            .workbench
            .release_session_reference(&metadata_session, prisena_core::SessionReferenceKind::File,)
            .unwrap()
    );
    drop(held);
    wait_source_closed(&data);
    assert!(hosted.connection.is_live());
    if late_install {
        let account = probe.observed.lock().unwrap().handles[0].clone();
        let rejected = Arc::new(AtomicUsize::new(0));
        assert_eq!(
            account.retain_unwind_payment(Arc::new(RejectedOwner(rejected.clone()))),
            Err(LocalExecutionError::Invariant)
        );
        assert_eq!(rejected.load(Ordering::Acquire), 1);
        let usage = account.usage();
        assert_eq!((usage.reserved, usage.registrations), (0, 0));
        assert!(
            usage.fault,
            "late installation fences the actual closed Job account"
        );
        let until = Instant::now() + Duration::from_secs(10);
        while hosted.connection.is_live() {
            assert!(
                Instant::now() < until,
                "late install must fence its Worker epoch"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}
#[test]
fn actual_job_original_payment_success_failure_cancel_and_wrong_duplicate_install() {
    for mode in [
        OutcomeMode::Success,
        OutcomeMode::Failure,
        OutcomeMode::Cancel,
    ] {
        run_actual_outcome(mode, false);
    }
}
#[test]
fn actual_closed_job_late_install_fences_without_resurrecting_credit() {
    run_actual_outcome(OutcomeMode::Success, true);
}
