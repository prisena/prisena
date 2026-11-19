//! Public current-Job/native descriptor probes, through HostedPlugin's existing
//! GrpcWorkerRuntime/Host/descriptor lanes. The test adapter exercises SDK gates
//! directly in a declared Query; it deliberately returns a fixed probe failure,
//! so this is not production SQL/provider or table-row success acceptance.
//! Local Jobs have no credential expiry. Runtime clock/remote credential tests
//! remain separate and are never inferred from these local filesystem cases.
use super::*;
use datafusion::execution::context::SessionContext;
use datafusion::execution::memory_pool::{GreedyMemoryPool, MemoryPool};
use datafusion::execution::runtime_env::RuntimeEnvBuilder;
use prisena_format_plugin_contract::grpc_wire::OwnerReference;
use prisena_format_plugin_contract::{
    InspectionTargetKindV1, OperationAuthorityKindV1, OperationClassV1,
};
use prisena_format_worker_runtime::{
    AdapterFailure, AdapterJob, AdapterResult, FormatWorkerAdapter, JobExecutionContext,
    LocalSourceDirectory, QueryMemoryLedger,
};
use prisena_plugin_sdk::adapter::DefaultFormatAdapter;
use prisena_plugin_sdk::catalog::AdapterContribution;
use prisena_plugin_sdk::local_table::query_reads::{
    QueryReadLimits, QueryReadSnapshot, QueryTableReads, TableActivity, TableReadClass,
    TableReadError,
};
use prisena_plugin_sdk::local_table::{
    FrozenTableInput, ObservationVerification, TableInputCapture, TableInputLimits, TableMemberId,
};
use prisena_plugin_sdk::query_funding::{PlanningLease, QueryPlanningOwner};
use prisena_plugin_sdk::session_admission::SessionAdmission;
use prisena_plugin_sdk::session_store::{CoveredSession, CoveredSessionError, SessionStore};
use prisena_plugin_sdk::table_source_test_support::{
    Bytes, CaptureLimits, CaptureRuntime, ResourceDelta,
};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, mpsc};

#[cfg(target_os = "macos")]
#[path = "native_source_fd_probe.rs"]
mod native_fds;

const P: usize = 8 * 1024 * 1024;
const TARGET: InspectionTargetKindV1 = InspectionTargetKindV1::from_static("fundedTable");
static NEXT: AtomicUsize = AtomicUsize::new(1);

struct Source {
    root: PathBuf,
}
impl Source {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "prisena-public-source-fence-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&root).unwrap();
        std::fs::create_dir(root.join("required")).unwrap();
        std::fs::create_dir(root.join("_delta_log")).unwrap();
        std::fs::write(root.join("required/evidence"), b"required-v0").unwrap();
        std::fs::write(
            root.join("_delta_log/00000000000000000000.json"),
            b"discovery-v0",
        )
        .unwrap();
        std::fs::write(root.join("_delta_log/_last_checkpoint"), b"hint-v0").unwrap();
        std::fs::write(root.join("member"), b"held").unwrap();
        Self {
            root: root.canonicalize().unwrap(),
        }
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
struct NativeSession {
    input: FrozenTableInput,
    member: TableMemberId,
}
// Exact named source-owned contribution to the existing Tokio task payload.
// Generic TaskCell/scheduler storage remains the existing runtime's obligation.
struct ProbeActivity {
    session: Arc<CoveredSession<NativeSession>>,
    release: Arc<(Mutex<bool>, Condvar)>,
    entered: Option<mpsc::Sender<()>>,
    cleaned: Arc<AtomicBool>,
    activity: TableActivity,
    started: Arc<AtomicBool>,
    late_authority: Option<prisena_format_worker_runtime::AdapterSourceAuthority>,
    late_refused: Arc<AtomicBool>,
    _lease: PlanningLease,
}
impl ProbeActivity {
    fn run(self) {
        let activity = self.activity;
        let Self {
            session,
            release,
            entered,
            cleaned,
            started,
            late_authority,
            late_refused,
            _lease,
            ..
        } = self;
        started.store(true, Ordering::Release);
        if let Some(entered) = entered {
            entered.send(()).unwrap();
        }
        {
            let (lock, wake) = &*release;
            let mut ready = lock.lock().unwrap();
            while !*ready {
                ready = wake.wait(ready).unwrap();
            }
        }
        if let Some(authority) = late_authority {
            late_refused.store(authority.authorize_live().is_err(), Ordering::Release);
        }
        drop(late_refused);
        drop(started);
        drop(session);
        drop(release);
        cleaned.store(true, Ordering::Release);
        drop(cleaned);
        drop(_lease);
        drop(activity);
    }
}
#[derive(Default)]
struct Receipt {
    error: Option<TableReadError>,
    bytes: Option<Bytes>,
    snapshot: Option<QueryReadSnapshot>,
    finalized: bool,
    pool: Option<Arc<dyn MemoryPool>>,
    authority_live: bool,
    #[cfg(target_os = "macos")]
    native_fds: Option<native_fds::Proof>,
}
struct Probe {
    catalog: AdapterContribution,
    sessions: SessionStore<CoveredSession<NativeSession>>,
    admission: Arc<SessionAdmission>,
    retention_policy: Mutex<Option<prisena_format_worker_runtime::AdapterReadPolicy>>,
    single_session: bool,
    queued: bool,
    activity_started: Arc<AtomicBool>,
    late_refused: Arc<AtomicBool>,
    receipt: Mutex<Receipt>,
    entered: Mutex<Option<mpsc::Sender<()>>>,
    fenced: Mutex<Option<mpsc::Sender<()>>>,
    release: Arc<(Mutex<bool>, Condvar)>,
    finish: (Mutex<bool>, Condvar),
    cleaned: Arc<AtomicBool>,
    ledger: Arc<QueryMemoryLedger>,
    #[cfg(target_os = "macos")]
    observer: Option<Arc<native_fds::Observer>>,
    #[cfg(target_os = "macos")]
    observer_hook: Option<Arc<dyn Fn() + Send + Sync>>,
}
impl Probe {
    fn failure(error: &TableReadError) -> AdapterFailure {
        // Only the fixed test sentinel crosses the adapter boundary. The real
        // original error and its prior P owner remain in Receipt, without any
        // code/subject String cloning or diagnostic rewriting.
        let _ = error;
        AdapterFailure::new("sourceFenceProbeFinished", "probe")
    }
    fn run_query(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        let session = self.sessions.owned(
            job.session_id.as_deref().unwrap(),
            job.owner.window_id.as_deref(),
            "probe",
        )?;
        let local: Arc<dyn MemoryPool> = Arc::new(GreedyMemoryPool::new(3 * P));
        let pool: Arc<dyn MemoryPool> = Arc::new(crate::query_memory::QueryMemoryPool::new(
            local,
            job.query_memory.clone().unwrap(),
        ));
        let runtime = RuntimeEnvBuilder::new()
            .with_memory_pool(pool.clone())
            .build_arc()
            .unwrap();
        // This real Session supplies the SDK resource primitive; the probe
        // asserts no outer official provider/SQL Session binding.
        let scan = SessionContext::new_with_config_rt(Default::default(), runtime);
        let planning = QueryPlanningOwner::admit(&scan.task_ctx(), P).unwrap();
        let reads = QueryTableReads::new(
            &session.input,
            planning.clone(),
            &scan.task_ctx(),
            QueryReadLimits {
                metadata_bytes: 4,
                data_bytes: 4,
                total_bytes: 4,
            },
        )
        .unwrap();
        let mut receipt = Receipt {
            pool: Some(pool),
            ..Receipt::default()
        };
        if let Err(error) = reads.verify_required(&session.input, &context) {
            receipt.error = Some(error);
        } else {
            match reads.planning().read_member(
                &session.input,
                session.member,
                0..4,
                TableReadClass::Metadata,
                usize::MAX,
                &context,
            ) {
                Ok(bytes) => receipt.bytes = Some(bytes),
                Err(error) => receipt.error = Some(error),
            }
        }
        #[cfg(target_os = "macos")]
        if receipt.error.is_none()
            && let Some(observer) = &self.observer
        {
            let (proof, result) = observer.prove(&session, &context, &scan);
            receipt.native_fds = Some(proof);
            if let Err(error) = result {
                let guard = reads.register_activity().unwrap();
                guard.record_failure(&error);
                drop(guard);
            }
            match tokio::runtime::Handle::current().block_on(reads.close().unwrap().wait()) {
                Ok(quiescent) => match quiescent.verify_final(&session.input, &context) {
                    Ok(_) => receipt.finalized = true,
                    Err(error) => receipt.error = Some(error),
                },
                Err(error) => receipt.error = Some(error),
            }
        }
        if receipt.error.is_none() && !receipt.finalized {
            let activity = reads.register_activity().unwrap();
            let held = session.clone();
            let entered = if self.queued {
                None
            } else {
                self.entered.lock().unwrap().take()
            };
            // The actual existing runtime blocking closure owns activity and
            // its covered Session through cleanup; dropping the JoinHandle
            // below cannot impersonate closure completion.
            {
                // This finite mechanism profile uses a real one-slot Tokio
                // blocking queue, not an official/native table provider runtime.
                // Its task/runtime controls are external test framework storage.
                let queue_runtime = self.queued.then(|| {
                    tokio::runtime::Builder::new_current_thread()
                        .max_blocking_threads(1)
                        .enable_all()
                        .build()
                        .unwrap()
                });
                let runtime = queue_runtime
                    .as_ref()
                    .map_or_else(tokio::runtime::Handle::current, |runtime| {
                        runtime.handle().clone()
                    });
                if self.queued {
                    let (occupied, wait_occupied) = mpsc::sync_channel(1);
                    let release = self.release.clone();
                    drop(runtime.spawn_blocking(move || {
                        occupied.send(()).unwrap();
                        let mut ready = release.0.lock().unwrap();
                        while !*ready {
                            ready = release.1.wait(ready).unwrap();
                        }
                    }));
                    wait_occupied.recv_timeout(Duration::from_secs(10)).unwrap();
                }
                let lease = planning
                    .reserve(std::mem::size_of::<ProbeActivity>())
                    .unwrap();
                let work = ProbeActivity {
                    session: held,
                    release: self.release.clone(),
                    entered,
                    cleaned: self.cleaned.clone(),
                    activity,
                    started: self.activity_started.clone(),
                    late_authority: self.queued.then(|| job.source.clone().unwrap()),
                    late_refused: self.late_refused.clone(),
                    _lease: lease,
                };
                let task = runtime.spawn_blocking(move || work.run());
                drop(task);
                if self.queued {
                    assert!(!self.activity_started.load(Ordering::Acquire));
                    self.entered
                        .lock()
                        .unwrap()
                        .take()
                        .unwrap()
                        .send(())
                        .unwrap();
                }
                let closing = reads.close().unwrap();
                match runtime.block_on(closing.wait()) {
                    Ok(quiescent) => match quiescent.verify_final(&session.input, &context) {
                        Ok(token) => {
                            assert!(token.matches_input(&session.input));
                            receipt.finalized = true;
                        }
                        Err(error) => receipt.error = Some(error),
                    },
                    Err(error) => receipt.error = Some(error),
                }
                drop(queue_runtime);
                assert!(
                    self.cleaned.load(Ordering::Acquire),
                    "final fence follows actual closure cleanup"
                );
            }
        }
        receipt.snapshot = Some(reads.snapshot());
        receipt.authority_live = job.source.as_ref().unwrap().authorize_live().is_ok();
        let returned = receipt
            .error
            .as_ref()
            .map(Self::failure)
            .unwrap_or_else(|| AdapterFailure::new("sourceFenceProbeFinished", "probe"));
        *self.receipt.lock().unwrap() = receipt;
        drop((reads, planning, scan, session));
        if let Some(fenced) = self.fenced.lock().unwrap().take() {
            fenced.send(()).unwrap();
        }
        // The actual runtime requires every original account registration to
        // reach zero before adapter return. Safe output aliases may outlive the
        // source fence, and the Host-side observer releases them before this
        // separate Job terminal/account fence.
        {
            let mut finished = self.finish.0.lock().unwrap();
            while !*finished {
                finished = self.finish.1.wait(finished).unwrap();
            }
        }
        Err(returned)
    }
}
impl DefaultFormatAdapter for Probe {
    fn contribution(
        &self,
        _: &prisena_format_plugin_contract::PlatformIdentity,
    ) -> AdapterContribution {
        self.catalog.clone()
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        context.authorize_read_attempt()?;
        let capture = CaptureRuntime::new(
            "public-source-fence",
            CaptureLimits {
                retained_bytes: 8 * 1024 * 1024,
                accounted_high_water_bytes: 16 * 1024 * 1024,
                metadata_source_read_bytes: 1024 * 1024,
                witnessed_subjects: 2048,
                provider_paths: 2048,
                opaque_handles: 1024,
                deadline_millis: 60_000,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .unwrap();
        let mut input = {
            #[cfg(target_os = "macos")]
            {
                match &self.observer {
                    Some(observer) => {
                        let _ = observer;
                        prisena_plugin_sdk::table_source_test_support::capture_with_native_listing_observer(
                            &job,&context,capture.clone(),TableInputLimits::default(),self.observer_hook.as_ref().unwrap().clone())
                    }
                    None => TableInputCapture::new(
                        job.source.clone().unwrap(),
                        capture.clone(),
                        TableInputLimits::default(),
                    ),
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                TableInputCapture::new(
                    job.source.clone().unwrap(),
                    capture.clone(),
                    TableInputLimits::default(),
                )
            }
        }?;
        input.list(
            LocalSourceDirectory::Descendant(std::path::Path::new("required")),
            ObservationVerification::Required,
            &mut || context.authorize_read_attempt(),
        )?;
        input.list(
            LocalSourceDirectory::Descendant(std::path::Path::new("_delta_log")),
            ObservationVerification::Discovery,
            &mut || context.authorize_read_attempt(),
        )?;
        let member = input.observe_member(std::path::Path::new("member"), &mut || {
            context.authorize_read_attempt()
        })?;
        let input = input.finish(&mut || context.authorize_read_attempt())?;
        let mut audit = input.retained_audit();
        let shell =
            (std::mem::size_of::<NativeSession>() - std::mem::size_of::<FrozenTableInput>()) as u64;
        capture
            .reserve(ResourceDelta::default().retained_bytes(shell))
            .unwrap()
            .commit()
            .unwrap();
        audit.retained_bytes += shell;
        let id = format!("session-{}", job.job_id);
        let read_policy = prisena_format_worker_runtime::AdapterReadPolicy {
            process_sessions: if self.single_session {
                1
            } else {
                job.read_policy.process_sessions
            },
            ..job.read_policy
        };
        *self.retention_policy.lock().unwrap() = Some(read_policy);
        let publication = self
            .sessions
            .prepare_covered(
                &capture,
                &id,
                job.owner.window_id.as_deref().unwrap(),
                audit,
                read_policy,
                NativeSession { input, member },
            )
            .map_err(|error| match error {
                CoveredSessionError::Admission(error) => error,
                CoveredSessionError::Capture(error) => {
                    panic!("finite probe capture refused: {error}")
                }
            })?;
        let actual = publication.session();
        let mut audit = actual.input.retained_audit();
        audit.retained_bytes += shell;
        let audit = publication.retained_audit(audit)?;
        capture.seal(audit).unwrap();
        context.admit_read_completion()?;
        self.sessions.publish_covered(publication)?;
        Ok(AdapterResult {
            private_result: b"{}".to_vec().into(),
            published_session_id: Some(id),
            query_run: None,
            generation_result: None,
        })
    }
    // Real release removes lookup immediately. Actual queued/read-capable
    // covered Arcs retain the same original bill, never renewed authority.
    fn release_session(&self, id: &str) {
        self.sessions.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.sessions.release_owner(owner);
    }
}
struct RuntimeProbe {
    probe: Arc<Probe>,
    inner: Arc<dyn FormatWorkerAdapter>,
}
impl FormatWorkerAdapter for RuntimeProbe {
    fn query_memory_ledger(&self) -> Option<Arc<QueryMemoryLedger>> {
        Some(self.probe.ledger.clone())
    }
    // This test adapter runs one synchronous probe, without an engine plan.
    // The real runtime still validates the complete declared settings first.
    fn query_execution_weight(
        &self,
        _: &str,
        _: &prisena_format_plugin_contract::QuerySettingsSnapshotV1,
    ) -> Result<u64, AdapterFailure> {
        Ok(1)
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if job.operation_key == "parquet.query.v1" {
            self.probe.run_query(job, context)
        } else {
            self.inner.execute(job, context)
        }
    }
    fn release_session(&self, id: &str) {
        self.probe.release_session(id);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.probe.release_owner(owner);
    }
}
fn hosted() -> (
    HostedPlugin,
    Arc<Probe>,
    mpsc::Receiver<()>,
    mpsc::Receiver<()>,
) {
    hosted_with_observer(None)
}
fn hosted_with_observer(
    observer: Option<Arc<native_fds::Observer>>,
) -> (
    HostedPlugin,
    Arc<Probe>,
    mpsc::Receiver<()>,
    mpsc::Receiver<()>,
) {
    hosted_with_profile(observer, false, false)
}
fn hosted_with_profile(
    observer: Option<Arc<native_fds::Observer>>,
    queued: bool,
    single_session: bool,
) -> (
    HostedPlugin,
    Arc<Probe>,
    mpsc::Receiver<()>,
    mpsc::Receiver<()>,
) {
    let compiled = crate::plugin_factories::COMPILED
        .iter()
        .find(|p| p.manifest.id == "parquet")
        .unwrap();
    let native = (compiled.create)(Arc::new(SessionAdmission::default()));
    let mut catalog = native.contribution(&native_platform());
    catalog.inspection_target_kinds = vec![TARGET];
    catalog.operations.retain(|op| {
        matches!(
            op.operation.class,
            OperationClassV1::Open | OperationClassV1::EngineExecution
        )
    });
    for op in &mut catalog.operations {
        op.operation.required_authority = vec![OperationAuthorityKindV1::LocalDirectoryRead];
        op.accepted_target_kinds = vec![TARGET];
        if op.operation.class == OperationClassV1::Open {
            op.operation.opened_target_kind = Some(TARGET);
        }
        if let Some(query) = &mut op.operation.query {
            query.accepted_target_kinds = vec![TARGET];
        }
        if let Some(query) = &op.operation.query {
            let settings = prisena_format_plugin_contract::default_query_settings_v1(query);
            assert!(
                prisena_format_plugin_contract::validate_query_settings_v1(query, &settings)
                    .is_ok(),
                "{settings:?}"
            );
        }
    }
    let functions = catalog
        .operations
        .iter()
        .map(|op| op.operation.function_id.as_str())
        .collect::<Vec<_>>();
    catalog
        .functions
        .retain(|f| functions.contains(&f.function_id.as_str()));
    let (entered, observe) = mpsc::channel();
    let (fenced, fence) = mpsc::channel();
    let admission = Arc::new(SessionAdmission::default());
    let probe = Arc::new(Probe {
        observer_hook: observer.as_ref().map(|observer| {
            let observer = observer.clone();
            Arc::new(move || observer.checkpoint()) as Arc<dyn Fn() + Send + Sync>
        }),
        observer,
        catalog,
        sessions: SessionStore::new(admission.clone()),
        admission,
        retention_policy: Mutex::new(None),
        single_session,
        queued,
        activity_started: Arc::new(AtomicBool::new(false)),
        late_refused: Arc::new(AtomicBool::new(false)),
        receipt: Mutex::new(Receipt::default()),
        entered: Mutex::new(Some(entered)),
        fenced: Mutex::new(Some(fenced)),
        release: Arc::new((Mutex::new(false), Condvar::new())),
        finish: (Mutex::new(false), Condvar::new()),
        cleaned: Arc::new(AtomicBool::new(false)),
        ledger: Arc::new(QueryMemoryLedger::default()),
    });
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), probe.clone(), None).unwrap();
    let runtime = Arc::new(RuntimeProbe {
        probe: probe.clone(),
        inner: assembly.runtime_adapter(),
    });
    (
        HostedPlugin::serve_runtime_adapter(
            "parquet",
            compiled.manifest.provider_id(),
            assembly,
            None,
            runtime,
        ),
        probe,
        observe,
        fence,
    )
}
fn open_native(hosted: &HostedPlugin, source: &Source) -> (String, String) {
    hosted
        .workbench
        .accept_local_source(
            "parquet.open.v1",
            "funded-open",
            LocalSourceSelection::TableRoot(&source.root),
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "parquet.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: "funded-open".into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let reference = terminal.result.unwrap();
    let native = reference
        .published_session
        .as_ref()
        .unwrap()
        .session_id
        .clone()
        .unwrap();
    assert!(
        prisena_format_plugin_contract::grpc::valid_wire_id(&native, 96),
        "{native}"
    );
    let handle = hosted
        .workbench
        .accept_decoded_result(&job, reference)
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    (handle, native)
}
fn open(hosted: &HostedPlugin, source: &Source) -> String {
    open_native(hosted, source).0
}
fn release(probe: &Probe) {
    *probe.release.0.lock().unwrap() = true;
    probe.release.1.notify_all();
}
fn finish(probe: &Probe) {
    {
        let mut receipt = probe.receipt.lock().unwrap();
        receipt.error.take();
        receipt.bytes.take();
        assert_eq!(receipt.pool.as_ref().unwrap().reserved(), 0);
    }
    *probe.finish.0.lock().unwrap() = true;
    probe.finish.1.notify_all();
}

#[test]
fn actual_query_job_native_required_mutation_and_discovery_v_plus_one() {
    for required_change in [None, Some("required/new"), Some("member")] {
        let source = Source::new();
        let (hosted, probe, entered, fenced) = hosted();
        let session = open(&hosted, &source);
        let job = hosted.submit_function_query("parquet.query", &session, "SELECT * FROM data");
        entered.recv_timeout(Duration::from_secs(10)).unwrap();
        if let Some(path) = required_change {
            std::fs::write(
                source.root.join(path),
                b"required changed after last source read",
            )
            .unwrap();
        } else {
            std::fs::write(
                source.root.join("_delta_log/00000000000000000001.json"),
                b"v1",
            )
            .unwrap();
            std::fs::write(source.root.join("_delta_log/_last_checkpoint"), b"hint-v1").unwrap();
        }
        release(&probe);
        fenced.recv_timeout(Duration::from_secs(10)).unwrap();
        let receipt = probe.receipt.lock().unwrap();
        assert_eq!(receipt.finalized, required_change.is_none());
        if required_change.is_some() {
            let failure = receipt.error.as_ref().unwrap().adapter_failure().unwrap();
            assert_eq!(failure.code, "sourceChanged");
            let origin = failure.origin().unwrap().to_string();
            assert!(
                origin.starts_with("crates/prisena-plugin-sdk/src/"),
                "{origin}"
            );
        } else {
            assert!(receipt.error.is_none());
        }
        assert_eq!(receipt.snapshot.unwrap().metadata_delivered, 4);
        assert_eq!(receipt.snapshot.unwrap().data_delivered, 0);
        assert_eq!(receipt.bytes.as_ref().unwrap().as_ref(), b"held");
        assert_eq!(receipt.pool.as_ref().unwrap().reserved(), P);
        drop(receipt);
        finish(&probe);
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(
            state(&terminal),
            JobState::Failed,
            "the test probe publishes no Query Results"
        );
    }
}

#[test]
fn actual_query_cancellation_is_preserved_through_activity_cleanup_and_final_gate() {
    let source = Source::new();
    let (hosted, probe, entered, fenced) = hosted();
    let session = open(&hosted, &source);
    let job = hosted.submit_function_query("parquet.query", &session, "SELECT * FROM data");
    entered.recv_timeout(Duration::from_secs(10)).unwrap();
    hosted.workbench.cancel_job(&job).unwrap();
    release(&probe);
    fenced.recv_timeout(Duration::from_secs(10)).unwrap();
    let receipt = probe.receipt.lock().unwrap();
    assert!(!receipt.finalized);
    assert_eq!(
        receipt
            .error
            .as_ref()
            .unwrap()
            .adapter_failure()
            .unwrap()
            .code,
        "canceled"
    );
    assert_eq!(receipt.snapshot.unwrap().metadata_delivered, 4);
    assert!(
        receipt.authority_live,
        "cancel does not manufacture source release"
    );
    drop(receipt);
    finish(&probe);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled);
}

#[test]
fn actual_session_release_revokes_source_and_cancels_the_in_flight_query() {
    use prisena_format_plugin_contract::grpc_wire::OwnerKind;
    let source = Source::new();
    let (hosted, probe, entered, fenced) = hosted();
    let (session, native) = open_native(&hosted, &source);
    let job = hosted.submit_function_query("parquet.query", &session, "SELECT * FROM data");
    entered.recv_timeout(Duration::from_secs(10)).unwrap();
    hosted
        .connection
        .release_session(
            OwnerReference {
                kind: OwnerKind::Session as i32,
                window_id: Some("window-e2e".into()),
                owner_id: Some(native.clone()),
            },
            native,
        )
        .unwrap();
    release(&probe);
    fenced.recv_timeout(Duration::from_secs(10)).unwrap();
    let receipt = probe.receipt.lock().unwrap();
    assert!(!receipt.finalized);
    assert!(
        !receipt.authority_live,
        "same real released grant is not reacquired"
    );
    assert_eq!(
        receipt
            .error
            .as_ref()
            .unwrap()
            .adapter_failure()
            .unwrap()
            .code,
        "canceled"
    );
    assert_eq!(receipt.bytes.as_ref().unwrap().as_ref(), b"held");
    drop(receipt);
    finish(&probe);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled);
}

fn try_open_named(
    hosted: &HostedPlugin,
    source: &Source,
    id: &str,
) -> Result<String, Box<JobSnapshot>> {
    hosted
        .workbench
        .accept_local_source(
            "parquet.open.v1",
            id,
            LocalSourceSelection::TableRoot(&source.root),
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "parquet.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: id.into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap();
    let terminal = hosted.wait_terminal(&job);
    if state(&terminal) != JobState::Succeeded {
        return Err(Box::new(terminal));
    }
    hosted.workbench.fetch_result(&job).unwrap().unwrap();
    Ok(hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle)
}

struct UnblockCoveredProbe(Arc<Probe>);
impl Drop for UnblockCoveredProbe {
    fn drop(&mut self) {
        // Keep real queued work drainable even if a diagnostic assertion failed
        // while holding test controls. This does not repair production state.
        *self
            .0
            .release
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        self.0.release.1.notify_all();
        {
            let mut receipt = self
                .0
                .receipt
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            receipt.error.take();
            receipt.bytes.take();
        }
        *self
            .0
            .finish
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        self.0.finish.1.notify_all();
    }
}

#[test]
fn actual_table_root_release_keeps_original_credit_through_running_and_queued_cleanup() {
    use prisena_format_plugin_contract::grpc_wire::OwnerKind;
    // Both cases use the real submitted Job/descriptor/source lanes. The narrow
    // fixture admits only one retained Session; it does not change Runtime or
    // production Delta policy, invent a Job, or claim provider/row acceptance.
    for queued in [false, true] {
        for process_release in [false, true] {
            let source = Source::new();
            let (hosted, probe, entered, fenced) = hosted_with_profile(None, queued, true);
            let _unblock = UnblockCoveredProbe(probe.clone());
            let member_path = source.root.join("member");
            let (session, native) = open_native(&hosted, &source);
            let policy = probe.retention_policy.lock().unwrap().unwrap();
            let full = policy.process_retained_mib * 1024 * 1024;
            let held_headroom = probe.admission.retained_headroom(policy).unwrap();
            assert!(held_headroom < full);
            let job = hosted.submit_function_query("parquet.query", &session, "SELECT * FROM data");
            entered.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_eq!(native_fds::descriptor_count(&member_path), 1);
            assert_eq!(probe.activity_started.load(Ordering::Acquire), !queued);
            if process_release {
                hosted
                    .connection
                    .release_owner(OwnerReference {
                        kind: OwnerKind::Process as i32,
                        window_id: Some("window-e2e".into()),
                        owner_id: Some("window-e2e".into()),
                    })
                    .unwrap();
            } else {
                hosted
                    .connection
                    .release_session(
                        OwnerReference {
                            kind: OwnerKind::Session as i32,
                            window_id: Some("window-e2e".into()),
                            owner_id: Some(native.clone()),
                        },
                        native.clone(),
                    )
                    .unwrap();
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            while probe.sessions.get(&native, "lookup").is_ok() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(
                probe.sessions.get(&native, "lookup").is_err(),
                "real adapter release removed lookup"
            );
            assert_eq!(
                probe.admission.retained_headroom(policy).unwrap(),
                held_headroom,
                "the actual closure/local Session still owns the ONE original bill"
            );
            assert!(!probe.cleaned.load(Ordering::Acquire));
            assert_eq!(
                native_fds::descriptor_count(&member_path),
                1,
                "the real held member remains owned and paid while cleanup is pending"
            );
            assert_eq!(probe.activity_started.load(Ordering::Acquire), !queued);
            let blocked =
                try_open_named(&hosted, &source, "covered-credit-still-held").unwrap_err();
            assert_eq!(
                failure_code(&blocked).as_deref(),
                Some("workerSessionLimit")
            );
            assert_eq!(
                probe.admission.retained_headroom(policy).unwrap(),
                held_headroom
            );
            release(&probe);
            fenced.recv_timeout(Duration::from_secs(10)).unwrap();
            assert!(probe.cleaned.load(Ordering::Acquire));
            assert!(probe.activity_started.load(Ordering::Acquire));
            assert_eq!(
                native_fds::descriptor_count(&member_path),
                0,
                "actual source payload/FD cleanup precedes refund"
            );
            if queued {
                assert!(
                    probe.late_refused.load(Ordering::Acquire),
                    "queued work never reacquires revoked source authority"
                );
            }
            {
                let receipt = probe.receipt.lock().unwrap();
                assert!(!receipt.authority_live);
                assert!(!receipt.finalized);
                assert_eq!(
                    receipt
                        .error
                        .as_ref()
                        .unwrap()
                        .adapter_failure()
                        .unwrap()
                        .code,
                    "canceled"
                );
            }
            assert_eq!(
                probe.admission.retained_headroom(policy).unwrap(),
                full,
                "last read-capable Session has actually cleaned up before credit returns"
            );
            finish(&probe);
            let terminal = hosted.wait_terminal(&job);
            assert_eq!(state(&terminal), JobState::Canceled);
            let next = try_open_named(&hosted, &source, "covered-credit-after-cleanup").unwrap();
            assert!(probe.admission.retained_headroom(policy).unwrap() < full);
            assert!(
                hosted
                    .workbench
                    .release_session_reference(&next, prisena_core::SessionReferenceKind::File)
                    .unwrap()
            );
            let deadline = Instant::now() + Duration::from_secs(10);
            while probe.admission.retained_headroom(policy).unwrap() != full
                && Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(probe.admission.retained_headroom(policy).unwrap(), full);
        }
    }
}

#[path = "local_live_read_context_tests.rs"]
pub(in crate::host_query_tests) mod local_live_read_context;
