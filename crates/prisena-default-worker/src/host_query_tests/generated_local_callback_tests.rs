//! Run the actual generated CSV Functions -> Plugin callback with runtime-minted
//! Jobs and the central local engine context. This adds no production adapter.
use super::*;
use datafusion::execution::TaskContext;
use datafusion::execution::memory_pool::{MemoryConsumer, MemoryPool};
use prisena_format_plugin_contract::PlatformIdentity;
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, JobExecutionContext, LocalExecutionHandle,
    LocalExecutionResourceProfile, RetainedProjectionRequest,
};
use prisena_plugin_sdk::adapter::{
    DefaultFormatAdapter, LocalExecutionOptions, LocalLiveReadContext, LocalLiveReadProfile,
    QueryTable, QueryTableRequest,
};
use prisena_plugin_sdk::catalog::AdapterContribution;
use prisena_plugin_sdk::plugin::PluginSessions;
use prisena_plugin_sdk::session_admission::SessionAdmission;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, Weak};

mod generated {
    // Compile the existing generated wrapper itself, rather than reproduce its
    // forwarding in a test adapter. The private cfg(test) crate alias supplies
    // only the generated factory's native adapter type; it exports no test API.
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../plugins/formats/csv/native/src/declaration.generated.rs"
    ));
}
use generated::CsvFunctions;

fn profile() -> LocalLiveReadProfile {
    LocalLiveReadProfile {
        resources: LocalExecutionResourceProfile::new(1024 * 1024, 1).unwrap(),
        execution: LocalExecutionOptions {
            executor_threads: 1,
            target_partitions: 1,
            batch_size: 4,
            enforce_batch_size_in_joins: false,
        },
    }
}

/// This visibility reaches only the Worker's private test factory alias. Real
/// Open/Session/release behavior delegates to the existing compiled CSV plugin.
/// Deliberately do not override CsvFunctions::execute_local_live_read here.
pub(crate) struct DefaultFunctions {
    native: Arc<dyn DefaultFormatAdapter>,
}
impl DefaultFunctions {
    pub(crate) fn new(admission: Arc<SessionAdmission>) -> Self {
        Self {
            native: prisena_plugin_csv::create(admission),
        }
    }
}
impl PluginSessions for DefaultFunctions {
    fn release_session(&self, session: &str) {
        self.native.release_session(session);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.native.release_owner(owner);
    }
}
impl CsvFunctions for DefaultFunctions {
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        (operation == "csv.preview.v1").then(profile)
    }
    fn open(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.native.execute(job, context)
    }
    fn preview(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.native.execute(job, context)
    }
    fn query(
        &self,
        session: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        self.native.table_provider(session, request)
    }
    fn schema(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        self.native.project_retained(request)
    }
}

#[derive(Clone)]
struct Expected {
    job_id: String,
    job_id_buffer: usize,
    request_buffer: usize,
    request_bytes: usize,
    session: usize,
    task: usize,
    runtime: usize,
    pool: Weak<dyn MemoryPool>,
    task_owner: Weak<TaskContext>,
    account: LocalExecutionHandle,
}
#[derive(Default)]
struct Probe {
    expected: Mutex<Option<Expected>>,
    producer_calls: AtomicUsize,
    entered: AtomicBool,
    saw_original_cancel: AtomicBool,
}
#[derive(Clone, Copy)]
enum Reply {
    Value,
    Failure,
    Cancel,
}
struct OverrideFunctions {
    base: DefaultFunctions,
    reply: Reply,
    probe: Arc<Probe>,
}
impl PluginSessions for OverrideFunctions {
    fn release_session(&self, session: &str) {
        self.base.release_session(session);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.base.release_owner(owner);
    }
}
impl CsvFunctions for OverrideFunctions {
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        self.base.local_live_read_profile(operation)
    }
    fn open(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.base.open(job, context)
    }
    fn preview(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.base.preview(job, context)
    }
    fn query(
        &self,
        session: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        self.base.query(session, request)
    }
    fn schema(&self, request: RetainedProjectionRequest) -> Result<AdapterResult, AdapterFailure> {
        self.base.schema(request)
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        let expected = self
            .probe
            .expected
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .clone();
        assert_eq!(job.job_id, expected.job_id);
        assert_eq!(job.job_id.as_ptr() as usize, expected.job_id_buffer);
        assert_eq!(
            job.private_request.as_ptr() as usize,
            expected.request_buffer
        );
        assert_eq!(job.private_request.len(), expected.request_bytes);
        assert_eq!(actual.session as *const _ as usize, expected.session);
        assert_eq!(Arc::as_ptr(actual.task_context) as usize, expected.task);
        assert_eq!(actual.runtime as *const _ as usize, expected.runtime);
        assert!(Weak::ptr_eq(
            &Arc::downgrade(actual.task_context.memory_pool()),
            &expected.pool
        ));
        assert!(job.local_execution.as_ref().unwrap().belongs_to(
            &job.job_id,
            &job.worker_group_id,
            &job.process_epoch
        ));
        context.authorize_read_attempt()?;
        assert!(context.evidence_writer().is_none());
        // Real reservation on the supplied pool must be seen by the original
        // account the observer received from this actual runtime Job.
        let reservation = MemoryConsumer::new("generated-callback-contract")
            .register(actual.task_context.memory_pool());
        reservation.try_grow(7).unwrap();
        let usage = expected.account.usage();
        assert_eq!((usage.reserved, usage.registrations), (7, 1));
        drop(reservation);
        assert_eq!(
            (
                expected.account.usage().reserved,
                expected.account.usage().registrations
            ),
            (0, 0)
        );
        self.probe.producer_calls.fetch_add(1, Ordering::AcqRel);
        context.report_progress("generated-callback-contract", 1, Some(1));
        self.probe.entered.store(true, Ordering::Release);
        match self.reply {
            Reply::Value => Ok(AdapterResult {
                private_result: crate::host_query_tests::mint_test_local_reply(
                    &context,
                    b"generated callback value",
                )?,
                published_session_id: None,
                query_run: None,
                generation_result: None,
            }),
            Reply::Failure => Err(AdapterFailure::new(
                "generatedCallbackFailure",
                "callback-contract",
            )),
            Reply::Cancel => {
                actual.runtime.block_on(async {
                    tokio::time::timeout(Duration::from_secs(10), context.cancelled())
                        .await
                        .expect("original Host cancel reaches the generated callback context");
                });
                self.probe
                    .saw_original_cancel
                    .store(context.is_cancelled(), Ordering::Release);
                context.check_cancelled()?;
                unreachable!("the original context is canceled")
            }
        }
    }
}

/// Observe immediately outside the actual generated Plugin wrapper. The Job
/// buffers move through that wrapper; the borrowed identities must not change.
struct ObserveGenerated {
    generated: Arc<dyn DefaultFormatAdapter>,
    probe: Arc<Probe>,
}
impl DefaultFormatAdapter for ObserveGenerated {
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalLiveReadProfile> {
        self.generated.local_live_read_profile(operation)
    }
    fn contribution(&self, platform: &PlatformIdentity) -> AdapterContribution {
        self.generated.contribution(platform)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.generated.execute(job, context)
    }
    fn execute_local_live_read(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
        actual: LocalLiveReadContext<'_>,
    ) -> Result<AdapterResult, AdapterFailure> {
        *self.probe.expected.lock().unwrap() = Some(Expected {
            job_id: job.job_id.clone(),
            job_id_buffer: job.job_id.as_ptr() as usize,
            request_buffer: job.private_request.as_ptr() as usize,
            request_bytes: job.private_request.len(),
            session: actual.session as *const _ as usize,
            task: Arc::as_ptr(actual.task_context) as usize,
            runtime: actual.runtime as *const _ as usize,
            pool: Arc::downgrade(actual.task_context.memory_pool()),
            task_owner: Arc::downgrade(actual.task_context),
            account: job.local_execution.as_ref().unwrap().clone(),
        });
        self.generated.execute_local_live_read(job, context, actual)
    }
    fn table_provider(
        &self,
        session: &str,
        request: QueryTableRequest<'_>,
    ) -> Result<QueryTable, AdapterFailure> {
        self.generated.table_provider(session, request)
    }
    fn project_retained(
        &self,
        request: RetainedProjectionRequest,
    ) -> Result<AdapterResult, AdapterFailure> {
        self.generated.project_retained(request)
    }
    fn release_session(&self, session: &str) {
        self.generated.release_session(session);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.generated.release_owner(owner);
    }
}
fn hosted(reply: Option<Reply>, probe: &Arc<Probe>) -> HostedPlugin {
    let admission = Arc::new(SessionAdmission::default());
    let generated: Arc<dyn DefaultFormatAdapter> = match reply {
        Some(reply) => Arc::new(generated::CsvPlugin(OverrideFunctions {
            base: DefaultFunctions::new(admission),
            reply,
            probe: probe.clone(),
        })),
        None => generated::create(admission),
    };
    let adapter = Arc::new(ObserveGenerated {
        generated,
        probe: probe.clone(),
    });
    let assembly = crate::adapter::assemble_worker(
        &native_platform(),
        adapter,
        Some(&prisena_plugin_csv::MANIFEST),
    )
    .unwrap();
    HostedPlugin::serve(
        "csv",
        prisena_plugin_csv::MANIFEST.provider_id(),
        assembly,
        None,
    )
}
fn submit(hosted: &HostedPlugin, session: &str) -> String {
    hosted
        .workbench
        .submit_job(
            "csv.preview.v1",
            &FormatJobTarget::Session {
                session_handle: session.into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap()
}
fn assert_retired(probe: &Probe) {
    let expected = probe.expected.lock().unwrap();
    let expected = expected.as_ref().unwrap();
    let usage = expected.account.usage();
    assert_eq!(
        (usage.reserved, usage.registrations, usage.fault),
        (0, 0, false)
    );
    assert!(expected.task_owner.upgrade().is_none());
    assert!(expected.pool.upgrade().is_none());
}
struct CancelOnDrop<'a> {
    workbench: &'a Workbench,
    job: Option<String>,
}
impl Drop for CancelOnDrop<'_> {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            let _ = self.workbench.cancel_job(job);
        }
    }
}
#[test]
fn actual_generated_callback_preserves_borrowed_context_original_job_result_and_error() {
    for reply in [Reply::Value, Reply::Failure, Reply::Cancel] {
        let probe = Arc::new(Probe::default());
        let hosted = hosted(Some(reply), &probe);
        let (session, _) = hosted
            .open_file("csv.open.v1", &fixture("csv-standard-v1.csv"), b"{}")
            .unwrap();
        let mut cancel = CancelOnDrop {
            workbench: &hosted.workbench,
            job: None,
        };
        let job = submit(&hosted, &session);
        cancel.job = Some(job.clone());
        if matches!(reply, Reply::Cancel) {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !probe.entered.load(Ordering::Acquire) {
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(1));
            }
            // Producer entry does not fence delivery of its Job channel event.
            let snapshot = loop {
                let snapshot = hosted.workbench.poll_job(&job).unwrap().unwrap();
                if snapshot.progress.as_ref().and_then(|p| p.phase.as_deref())
                    == Some("generated-callback-contract")
                {
                    break snapshot;
                }
                assert!(
                    matches!(state(&snapshot), JobState::Queued | JobState::Running),
                    "callback ended before Host received progress: {snapshot:?}"
                );
                assert!(
                    Instant::now() < deadline,
                    "Host did not receive callback progress: {snapshot:?}"
                );
                std::thread::sleep(Duration::from_millis(1));
            };
            assert_eq!(
                snapshot.progress.as_ref().and_then(|p| p.phase.as_deref()),
                Some("generated-callback-contract")
            );
            hosted.workbench.cancel_job(&job).unwrap();
        }
        let terminal = hosted.wait_terminal(&job);
        match reply {
            Reply::Value => {
                assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
                let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
                assert_eq!(result.private_result, b"generated callback value");
                assert!(result.query_run.is_none());
                hosted
                    .workbench
                    .accept_decoded_result(&job, terminal.result.unwrap())
                    .unwrap();
            }
            Reply::Failure => {
                assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
                assert_eq!(
                    failure_code(&terminal).as_deref(),
                    Some("generatedCallbackFailure")
                );
                assert_eq!(
                    terminal.failure.as_ref().and_then(|f| f.subject.as_deref()),
                    Some("callback-contract")
                );
            }
            Reply::Cancel => {
                assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
                assert!(probe.saw_original_cancel.load(Ordering::Acquire));
            }
        }
        assert_eq!(probe.producer_calls.load(Ordering::Acquire), 1);
        assert_retired(&probe);
    }
}
#[test]
fn actual_generated_default_callback_returns_unsupported_with_a_real_local_job() {
    let probe = Arc::new(Probe::default());
    let hosted = hosted(None, &probe);
    let (session, _) = hosted
        .open_file("csv.open.v1", &fixture("csv-standard-v1.csv"), b"{}")
        .unwrap();
    let job = submit(&hosted, &session);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_eq!(failure_code(&terminal).as_deref(), Some("unsupported"));
    assert_eq!(
        terminal.failure.as_ref().and_then(|f| f.subject.as_deref()),
        Some("local-live-read")
    );
    assert_eq!(probe.producer_calls.load(Ordering::Acquire), 0);
    assert_retired(&probe);
}
