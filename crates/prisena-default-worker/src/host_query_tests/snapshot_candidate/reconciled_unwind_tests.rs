//! Actual submitted Host Job: the genuine provider's naked schema is the
//! original panic payload owner; escrow must outlive its Drop on the real path.
use super::*;
use datafusion::arrow::datatypes::SchemaRef;
use datafusion::execution::memory_pool::MemoryPool;
use prisena_plugin_delta::logical_component_fixture::FixturePayment;
use std::sync::Weak;

#[derive(Default)]
struct PanicObservation {
    payment: Mutex<Option<Weak<FixturePayment>>>,
    schema: Mutex<Option<Weak<Schema>>>,
    payload_drops: AtomicUsize,
    payment_live_before_schema_drop: AtomicBool,
    payment_live_after_schema_drop: AtomicBool,
    original_pool_prepaid_at_payload_drop: AtomicBool,
}
struct OriginalSchemaPanic {
    schema: Option<SchemaRef>,
    payment: Weak<FixturePayment>,
    pool: Weak<dyn MemoryPool>,
    observed: Arc<PanicObservation>,
}
impl Drop for OriginalSchemaPanic {
    fn drop(&mut self) {
        // Record instead of panicking in a panic payload destructor. The actual
        // Host test asserts these observations after the runtime finishes cleanup.
        self.observed
            .payment_live_before_schema_drop
            .store(self.payment.upgrade().is_some(), Ordering::Release);
        self.observed.original_pool_prepaid_at_payload_drop.store(
            self.pool
                .upgrade()
                .is_some_and(|pool| pool.reserved() >= 128 * 1024 * 1024),
            Ordering::Release,
        );
        drop(self.schema.take());
        self.observed
            .payment_live_after_schema_drop
            .store(self.payment.upgrade().is_some(), Ordering::Release);
        self.observed.payload_drops.fetch_add(1, Ordering::AcqRel);
    }
}
struct UnwindPaymentAdapter {
    delegate: LocalAdapter,
    held: Mutex<Option<HeldFixtureOpen>>,
    observed: Arc<PanicObservation>,
}
impl DefaultFormatAdapter for UnwindPaymentAdapter {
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
        let account = job
            .local_execution
            .as_ref()
            .expect("actual local Job account");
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
            .expect("one original opaque Session");
        let p = QueryPlanningOwner::admit(actual.task_context, 128 * 1024 * 1024).unwrap();
        let fixture = held
            .reconciled_no_stats_with_unwind_payment(&actual, p.clone(), context, &job)
            .unwrap();
        fixture.final_required().unwrap();
        let provider = fixture.provider();
        let schema = provider.schema();
        assert_eq!(schema.fields().len(), 1);
        let payment = fixture.payment_weak();
        *self.observed.payment.lock().unwrap() = Some(payment.clone());
        *self.observed.schema.lock().unwrap() = Some(Arc::downgrade(&schema));
        drop(provider);
        drop(fixture);
        drop(p);
        assert!(
            payment.upgrade().is_some(),
            "the installed original Arc covers the raw schema alias"
        );
        std::panic::panic_any(OriginalSchemaPanic {
            schema: Some(schema),
            payment,
            pool: Arc::downgrade(actual.task_context.memory_pool()),
            observed: self.observed.clone(),
        });
    }
}
#[test]
fn actual_job_original_schema_panic_drops_before_original_payment_and_account_zero() {
    let source = Source::new();
    let (metadata_host, metadata_session, held) = held(&source, 1, false, false);
    let data = source.root.join("reconciled-fixture/part.parquet");
    let observed = Arc::new(PanicObservation::default());
    let probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
    let adapter = Arc::new(UnwindPaymentAdapter {
        delegate: LocalAdapter(probe.clone()),
        held: Mutex::new(Some(held.clone())),
        observed: observed.clone(),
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
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("adapterPanic"));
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
    assert_eq!(
        source_descriptor_count::<8>(&data),
        1,
        "opaque original Session still owns FD after read release request"
    );
    drop(held);
    wait_source_closed(&data);
    assert!(hosted.connection.is_live());
}

#[path = "reconciled_unwind_outcome_tests.rs"]
mod outcome_tests;
