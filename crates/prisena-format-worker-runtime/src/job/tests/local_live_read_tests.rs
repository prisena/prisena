//! Actual runtime submissions; synthetic resource profiles grant no product opt-in.
use super::*;
use crate::{LocalExecutionError, LocalExecutionHandle, LocalExecutionResourceProfile};
use std::sync::Condvar;

const LOCAL: &str = "lifecycle.logical-preview";
const ORDINARY: &str = "lifecycle.ordinary-read";

#[derive(Default)]
struct Gate {
    state: Mutex<(bool, bool)>,
    changed: Condvar,
    entered: Notify,
}
impl Gate {
    fn wait(&self) {
        let mut state = self.state.lock().unwrap();
        state.0 = true;
        self.entered.notify_one();
        while !state.1 {
            state = self.changed.wait(state).unwrap();
        }
    }
    async fn entered(&self) {
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let notified = self.entered.notified();
                if self.state.lock().unwrap().0 {
                    return;
                }
                notified.await;
            }
        })
        .await
        .unwrap();
    }
    fn release(&self) {
        self.state.lock().unwrap().1 = true;
        self.changed.notify_all();
    }
}
struct BaseRelease(Arc<TestAdapter>);
impl Drop for BaseRelease {
    fn drop(&mut self) {
        self.0.release();
    }
}
struct Release(Arc<Gate>);
impl Drop for Release {
    fn drop(&mut self) {
        self.0.release();
    }
}

struct Consumer {
    handle: LocalExecutionHandle,
    bytes: u64,
}
impl Drop for Consumer {
    fn drop(&mut self) {
        let _ = self.handle.shrink(1, self.bytes);
        let _ = self.handle.unregister(1);
    }
}

struct LocalAdapter {
    base: Arc<TestAdapter>,
    profiles: BTreeMap<String, LocalExecutionResourceProfile>,
    resolutions: Mutex<Vec<String>>,
    handles: Mutex<BTreeMap<String, LocalExecutionHandle>>,
    calls: AtomicUsize,
    retained: Mutex<Vec<Consumer>>,
    gate: Arc<Gate>,
}
impl LocalAdapter {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            base: TestAdapter::new(),
            profiles: BTreeMap::from([(
                LOCAL.into(),
                LocalExecutionResourceProfile::new(8, 1).unwrap(),
            )]),
            resolutions: Mutex::new(Vec::new()),
            handles: Mutex::new(BTreeMap::new()),
            calls: AtomicUsize::new(0),
            retained: Mutex::new(Vec::new()),
            gate: Arc::new(Gate::default()),
        })
    }
}
impl FormatWorkerAdapter for LocalAdapter {
    fn local_live_read_profile(&self, operation: &str) -> Option<LocalExecutionResourceProfile> {
        self.resolutions.lock().unwrap().push(operation.into());
        self.profiles.get(operation).copied()
    }
    fn execute(
        &self,
        job: AdapterJob,
        context: JobExecutionContext,
    ) -> Result<AdapterResult, AdapterFailure> {
        if let Some(handle) = &job.local_execution {
            assert_eq!(job.operation_key, LOCAL);
            assert!(handle.belongs_to(&job.job_id, &job.worker_group_id, &job.process_epoch));
            assert!(job.query_memory.is_none());
            assert!(job.query_settings.is_none());
            self.calls.fetch_add(1, Ordering::AcqRel);
            self.handles
                .lock()
                .unwrap()
                .insert(job.job_id.clone(), handle.clone());
            handle.register(1).unwrap();
            let bytes = if job.private_request.starts_with(b"zero") {
                0
            } else if job.private_request == b"overrun" {
                9
            } else {
                8
            };
            handle
                .grow(1, bytes, job.private_request != b"overrun")
                .unwrap();
            if job.private_request == b"capacity" {
                let before = handle.usage();
                assert_eq!(handle.grow(1, 1, true), Err(LocalExecutionError::Capacity));
                assert_eq!(handle.usage(), before);
            }
            let consumer = Consumer {
                handle: handle.clone(),
                bytes,
            };
            if job.private_request.starts_with(b"leak") || job.private_request.starts_with(b"zero")
            {
                self.retained.lock().unwrap().push(consumer);
            } else {
                // An actual unwind releases this original registration before
                // the adapter's blocking JoinHandle can finish.
                let _consumer = consumer;
                if job.private_request == b"hold" {
                    self.gate.wait();
                }
                if job.private_request == b"panic" {
                    panic!("controlled clean local adapter panic");
                }
                if job.private_request == b"fail" {
                    return Err(AdapterFailure::new("controlledFailure", "local"));
                }
                context.check_cancelled()?;
            }
            if job.private_request.ends_with(b"panic") {
                panic!("controlled retained local adapter panic");
            }
            if job.private_request.ends_with(b"fail") {
                return Err(AdapterFailure::new("controlledFailure", "local"));
            }
        } else if job.operation_key == LOCAL {
            panic!("the real opted-in launch must supply its own account");
        }
        if job.local_execution.is_some() {
            // Synthetic literal output, not native source/encoding qualification.
            // Prepay new current-issuer storage before this fixture copy.
            let receiver = context.live_read_result_receiver().unwrap();
            let quote = receiver
                .encoded_bytes_quote(job.private_request.len())
                .map_err(payload_memory_failure)?;
            let permit = receiver.reserve(quote).map_err(payload_memory_failure)?;
            let mut writer = receiver
                .writer(&context, permit, job.private_request.len())
                .map_err(|e| payload_memory_failure(e.error()))?;
            std::io::Write::write_all(&mut writer, &job.private_request)
                .map_err(|_| AdapterFailure::new("fixtureWrite", "local"))?;
            let private_result = writer
                .mint(&context)
                .map_err(|e| payload_memory_failure(e.error()))?;
            return Ok(AdapterResult {
                private_result,
                published_session_id: None,
                query_run: None,
                generation_result: None,
            });
        }
        self.base.execute(job, context)
    }
    fn release_session(&self, session: &str) {
        self.base.release_session(session);
    }
    fn release_owner(&self, owner: &OwnerReference) {
        self.base.release_owner(owner);
    }
}

fn local_catalog() -> OperationCatalogV1 {
    let mut catalog = catalog();
    let declaration = catalog
        .operations
        .iter_mut()
        .find(|d| d.operation_key == LOCAL)
        .unwrap();
    declaration.requires_execution_permit = false;
    declaration
        .required_authority
        .push(OperationAuthorityKindV1::RemoteRead);
    let mut ordinary = declaration.clone();
    ordinary.operation_key = ORDINARY.into();
    catalog.operations.push(ordinary);
    catalog
}
fn local_runtime(
    adapter: Arc<LocalAdapter>,
) -> (Arc<JobRuntime>, CancellationToken, OperationCatalogV1) {
    let catalog = local_catalog();
    let shutdown = CancellationToken::new();
    let runtime = JobRuntime::new(
        &catalog,
        JobRuntimePolicy::default(),
        adapter,
        CallContext {
            worker_epoch: Some("test-epoch".into()),
            connection_epoch: 1,
        },
        "test.worker".into(),
        shutdown.clone(),
        test_inbox(),
    )
    .unwrap();
    (runtime, shutdown, catalog)
}
fn live_request(
    catalog: &OperationCatalogV1,
    n: u64,
    operation: &str,
    window: &str,
    session: &str,
    payload: &[u8],
) -> SubmitJobRequest {
    request(
        catalog,
        n,
        operation,
        owner(OwnerKind::Session, window, session),
        Some(session),
        payload,
    )
}
async fn fenced(shutdown: &CancellationToken) {
    tokio::time::timeout(Duration::from_secs(2), shutdown.cancelled())
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn compiled_profiles_resolve_once_only_for_declared_operations_and_reject_invalid_cores() {
    let adapter = LocalAdapter::new();
    let (runtime, shutdown, catalog) = local_runtime(Arc::clone(&adapter));
    assert_eq!(
        adapter.resolutions.lock().unwrap().len(),
        catalog.operations.len()
    );
    let session = open_session(&runtime, &catalog, 1, "a").await;
    for n in [2, 3] {
        let id = submit(
            &runtime,
            live_request(&catalog, n, LOCAL, "a", &session, b"ok"),
        )
        .unwrap();
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
    }
    assert_eq!(
        adapter.resolutions.lock().unwrap().len(),
        catalog.operations.len()
    );
    assert_eq!(runtime.lock().unwrap().active.local_live_read, 0);
    assert!(!shutdown.is_cancelled());
    for kind in 0..3 {
        let mut adapter = LocalAdapter::new();
        let profile = LocalExecutionResourceProfile::new(8, 1).unwrap();
        let mut catalog = local_catalog();
        match kind {
            0 => {
                Arc::get_mut(&mut adapter)
                    .unwrap()
                    .profiles
                    .insert("lifecycle.open".into(), profile);
            }
            1 => {
                catalog
                    .operations
                    .iter_mut()
                    .find(|d| d.operation_key == LOCAL)
                    .unwrap()
                    .requires_execution_permit = true;
            }
            _ => {
                Arc::get_mut(&mut adapter).unwrap().profiles.insert(
                    ORDINARY.into(),
                    LocalExecutionResourceProfile::new(9, 1).unwrap(),
                );
            }
        }
        let result = JobRuntime::new(
            &catalog,
            JobRuntimePolicy::default(),
            adapter,
            CallContext {
                worker_epoch: Some("test-epoch".into()),
                connection_epoch: 1,
            },
            "test.worker".into(),
            CancellationToken::new(),
            test_inbox(),
        );
        assert!(matches!(result, Err("job-runtime-local-profile")));
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_cap_holds_through_actual_cancel_cleanup_without_blocking_an_ordinary_window() {
    let adapter = LocalAdapter::new();
    let (runtime, shutdown, catalog) = local_runtime(Arc::clone(&adapter));
    let a = open_session(&runtime, &catalog, 1, "a").await;
    let b = open_session(&runtime, &catalog, 2, "b").await;
    let c = open_session(&runtime, &catalog, 3, "c").await;
    // Declared after all owners so assertion unwinding always wakes the real
    // blocking adapter before Tokio runtime destruction joins its workers.
    let _release = Release(Arc::clone(&adapter.gate));
    let first = submit(
        &runtime,
        live_request(&catalog, 10, LOCAL, "a", &a, b"hold"),
    )
    .unwrap();
    adapter.gate.entered().await;
    let second = submit(&runtime, live_request(&catalog, 11, LOCAL, "b", &b, b"ok")).unwrap();
    assert_eq!(snapshot(&runtime, &second).state, JobState::Queued as i32);
    let ordinary = submit(
        &runtime,
        live_request(&catalog, 12, ORDINARY, "c", &c, b"ok"),
    )
    .unwrap();
    wait_for_state(&runtime, &ordinary, JobState::Succeeded).await;
    resource_cancel(&runtime, &first);
    assert_eq!(snapshot(&runtime, &first).state, JobState::Canceling as i32);
    {
        let state = runtime.lock().unwrap();
        assert_eq!(state.active.local_live_read, 1);
        assert_eq!(state.active.live_read, 1);
        assert!(state.jobs[&second].local_execution.is_none());
    }
    assert_eq!(adapter.calls.load(Ordering::Acquire), 1);
    assert_eq!(adapter.handles.lock().unwrap()[&first].usage().reserved, 8);
    adapter.gate.release();
    wait_for_state(&runtime, &first, JobState::Canceled).await;
    wait_for_state(&runtime, &second, JobState::Succeeded).await;
    let state = runtime.lock().unwrap();
    assert_eq!(state.active.local_live_read, 0);
    assert_eq!(state.active.live_read, 0);
    assert!(!shutdown.is_cancelled());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn real_joined_outcomes_close_clean_consumers_and_fault_on_retained_zero_or_nonzero_consumers()
 {
    for (mode, terminal) in [
        (b"ok".as_slice(), JobState::Succeeded),
        (b"fail".as_slice(), JobState::Failed),
        (b"panic".as_slice(), JobState::Failed),
    ] {
        let adapter = LocalAdapter::new();
        let (runtime, shutdown, catalog) = local_runtime(Arc::clone(&adapter));
        let session = open_session(&runtime, &catalog, 1, "a").await;
        let id = submit(
            &runtime,
            live_request(&catalog, 2, LOCAL, "a", &session, mode),
        )
        .unwrap();
        wait_for_state(&runtime, &id, terminal).await;
        let state = runtime.lock().unwrap();
        assert_eq!(state.active.local_live_read, 0);
        assert!(state.jobs[&id].local_execution.is_none());
        assert!(!shutdown.is_cancelled());
        assert_eq!(
            adapter.handles.lock().unwrap()[&id].usage().registrations,
            0
        );
    }
    for mode in [
        b"leak".as_slice(),
        b"leak-fail".as_slice(),
        b"leak-panic".as_slice(),
        b"zero".as_slice(),
    ] {
        let adapter = LocalAdapter::new();
        let (runtime, shutdown, catalog) = local_runtime(Arc::clone(&adapter));
        let session = open_session(&runtime, &catalog, 1, "a").await;
        let id = submit(
            &runtime,
            live_request(&catalog, 2, LOCAL, "a", &session, mode),
        )
        .unwrap();
        fenced(&shutdown).await;
        let state = runtime.lock().unwrap();
        assert!(!state.jobs[&id].terminal());
        assert!(state.jobs[&id].result.is_none());
        assert!(state.jobs[&id].slot_reserved);
        assert_eq!(state.active.live_read, 1);
        assert_eq!(state.active.local_live_read, 1);
        assert_eq!(runtime.query_memory.usage(), Default::default());
        let usage = adapter.handles.lock().unwrap()[&id].usage();
        assert_eq!(usage.registrations, 1);
        assert_eq!(usage.reserved, if mode == b"zero" { 0 } else { 8 });
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mutation_after_real_seal_before_close_fences_without_terminal_or_slot_refund() {
    let adapter = LocalAdapter::new();
    let (runtime, shutdown, catalog) = local_runtime(Arc::clone(&adapter));
    let a = open_session(&runtime, &catalog, 1, "a").await;
    let b = open_session(&runtime, &catalog, 2, "b").await;
    let hold = PreparationHold::install(&runtime);
    let first = submit(&runtime, live_request(&catalog, 10, LOCAL, "a", &a, b"ok")).unwrap();
    hold.entered().await;
    let second = submit(&runtime, live_request(&catalog, 11, LOCAL, "b", &b, b"ok")).unwrap();
    let escaped = adapter.handles.lock().unwrap()[&first].clone();
    assert_eq!(escaped.register(2), Err(LocalExecutionError::Invariant));
    fenced(&shutdown).await;
    hold.release();
    // Synchronize with the actual finalization path instead of guessing a
    // terminal timeout; a successful close would have freed this owner.
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if runtime.lock().unwrap().jobs[&first]
                .finalization_micros
                .is_some()
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let state = runtime.lock().unwrap();
    assert!(!state.jobs[&first].terminal());
    assert_eq!(state.jobs[&second].state, JobState::Queued);
    assert_eq!(state.active.local_live_read, 1);
    assert_eq!(state.active.live_read, 1);
    assert_eq!(escaped.usage().registrations, 0);
    assert_eq!(escaped.usage().reserved, 0);
    assert!(!runtime.query_memory.usage().fault);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn queued_cancel_and_credential_early_exits_own_no_launched_handle_or_renewable_slot() {
    for exit in 0..3 {
        let adapter = LocalAdapter::new();
        let (runtime, shutdown, catalog) = local_runtime(Arc::clone(&adapter));
        let mut open = request(
            &catalog,
            1,
            "lifecycle.open",
            owner(OwnerKind::Open, "a", "remote-open"),
            None,
            b"open",
        );
        open.source_authority = Some(remote_source("remote-source", "remote-revision"));
        let id = submit(&runtime, open).unwrap();
        wait_for_state(&runtime, &id, JobState::AwaitingCredentials).await;
        supply_anonymous(&runtime, &id);
        wait_for_state(&runtime, &id, JobState::Succeeded).await;
        let result = snapshot(&runtime, &id).result.unwrap();
        let session = result
            .published_session
            .as_ref()
            .unwrap()
            .session_id
            .clone()
            .unwrap();
        runtime.acknowledge_result(result).unwrap();
        let remote_live = |sequence| {
            let mut request = live_request(&catalog, sequence, LOCAL, "a", &session, b"ok");
            request.source_reference = Some("remote-source".into());
            request.connection_revision = Some("remote-revision".into());
            request
        };
        let first = submit(&runtime, remote_live(2)).unwrap();
        wait_for_state(&runtime, &first, JobState::AwaitingCredentials).await;
        let second = submit(&runtime, remote_live(3)).unwrap();
        {
            let state = runtime.lock().unwrap();
            assert_eq!(state.active.local_live_read, 1);
            assert_eq!(state.active.live_read, 1);
            assert!(state.jobs[&first].local_execution.is_some());
            assert!(state.jobs[&second].local_execution.is_none());
        }
        resource_cancel(&runtime, &second);
        assert_eq!(snapshot(&runtime, &second).state, JobState::Canceled as i32);
        match exit {
            0 => resource_cancel(&runtime, &first),
            1 => {
                runtime
                    .release_session(
                        owner(OwnerKind::Session, "a", &session),
                        SessionReference {
                            session_id: Some(session.clone()),
                        },
                    )
                    .unwrap();
            }
            _ => {
                let readiness = snapshot(&runtime, &first).credential_request.unwrap();
                runtime
                    .supply_credentials(SupplyCredentialsRequest {
                        context: None,
                        job: Some(JobReference {
                            job_id: Some(first.clone()),
                        }),
                        readiness_nonce: readiness.readiness_nonce,
                        source_reference: readiness.source_reference,
                        connection_revision: readiness.connection_revision,
                        credential_generation: None,
                        availability: CredentialAvailability::Unavailable as i32,
                        material: None,
                        unavailable_code: Some("credentialUnavailable".into()),
                    })
                    .unwrap();
            }
        }
        let state = runtime.lock().unwrap();
        assert_eq!(state.active.local_live_read, 0);
        assert_eq!(state.active.live_read, 0);
        assert!(state.jobs[&first].local_execution.is_none());
        assert!(state.jobs[&second].local_execution.is_none());
        assert_eq!(adapter.calls.load(Ordering::Acquire), 0);
        assert!(!shutdown.is_cancelled());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lower_ordinary_concurrency_does_not_preempt_original_local_owners() {
    let mut adapter = LocalAdapter::new();
    Arc::get_mut(&mut adapter).unwrap().profiles.insert(
        LOCAL.into(),
        LocalExecutionResourceProfile::new(8, 2).unwrap(),
    );
    let (runtime, shutdown, catalog) = local_runtime(Arc::clone(&adapter));
    let a = open_session(&runtime, &catalog, 1, "a").await;
    let b = open_session(&runtime, &catalog, 2, "b").await;
    let c = open_session(&runtime, &catalog, 3, "c").await;
    let _release = Release(Arc::clone(&adapter.gate));
    let first = submit(
        &runtime,
        live_request(&catalog, 10, LOCAL, "a", &a, b"hold"),
    )
    .unwrap();
    let second = submit(
        &runtime,
        live_request(&catalog, 11, LOCAL, "b", &b, b"hold"),
    )
    .unwrap();
    tokio::time::timeout(Duration::from_secs(2), async {
        while adapter.calls.load(Ordering::Acquire) != 2 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    resource_policy(
        &runtime,
        1,
        WorkerJobSettingsV1 {
            live_read_concurrency: 1,
            ..WorkerJobSettingsV1::default()
        },
    );
    let third = submit(&runtime, live_request(&catalog, 12, LOCAL, "c", &c, b"ok")).unwrap();
    {
        let state = runtime.lock().unwrap();
        assert_eq!(state.active.local_live_read, 2);
        assert_eq!(state.active.live_read, 2);
        assert_eq!(state.jobs[&third].state, JobState::Queued);
        assert_eq!(state.jobs[&first].state, JobState::Running);
        assert_eq!(state.jobs[&second].state, JobState::Running);
    }
    adapter.gate.release();
    wait_for_state(&runtime, &first, JobState::Succeeded).await;
    wait_for_state(&runtime, &second, JobState::Succeeded).await;
    wait_for_state(&runtime, &third, JobState::Succeeded).await;
    assert_eq!(runtime.lock().unwrap().active.local_live_read, 0);
    assert!(!shutdown.is_cancelled());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn genuine_query_reservations_and_cohort_are_independent_of_the_live_read_account() {
    let adapter = LocalAdapter::new();
    let (runtime, shutdown, catalog) = local_runtime(Arc::clone(&adapter));
    let a = open_session(&runtime, &catalog, 1, "a").await;
    let b = open_session(&runtime, &catalog, 2, "b").await;
    let _release = BaseRelease(Arc::clone(&adapter.base));
    let query = submit(
        &runtime,
        weighted_request(&catalog, 10, "a", &a, 1, b"block"),
    )
    .unwrap();
    wait_for_state(&runtime, &query, JobState::Running).await;
    let account = runtime.lock().unwrap().jobs[&query]
        .query_memory
        .clone()
        .unwrap();
    account.register(77).unwrap();
    account.grow(77, 32, true).unwrap();
    let query_usage = runtime.query_memory.usage();
    let query_resources = runtime.lock().unwrap().query_resources.snapshot(1);
    let local = submit(&runtime, live_request(&catalog, 11, LOCAL, "b", &b, b"ok")).unwrap();
    wait_for_state(&runtime, &local, JobState::Succeeded).await;
    assert_eq!(runtime.query_memory.usage(), query_usage);
    assert_eq!(
        runtime.lock().unwrap().query_resources.snapshot(1),
        query_resources
    );
    assert_eq!(adapter.handles.lock().unwrap()[&local].usage().peak, 8);
    account.shrink(77, 32).unwrap();
    account.unregister(77).unwrap();
    adapter.base.release();
    wait_for_state(&runtime, &query, JobState::Succeeded).await;
    assert_eq!(runtime.query_memory.usage().accounts, 0);
    assert_eq!(runtime.lock().unwrap().active.local_live_read, 0);
    assert!(!shutdown.is_cancelled());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn actual_local_capacity_refusal_retires_but_infallible_overrun_fences_without_refund() {
    let adapter = LocalAdapter::new();
    let (runtime, shutdown, catalog) = local_runtime(Arc::clone(&adapter));
    let a = open_session(&runtime, &catalog, 1, "a").await;
    let first = submit(
        &runtime,
        live_request(&catalog, 2, LOCAL, "a", &a, b"capacity"),
    )
    .unwrap();
    wait_for_state(&runtime, &first, JobState::Succeeded).await;
    assert_eq!(adapter.handles.lock().unwrap()[&first].usage().peak, 8);
    assert_eq!(runtime.lock().unwrap().active.local_live_read, 0);
    assert!(!shutdown.is_cancelled());
    let overrun = submit(
        &runtime,
        live_request(&catalog, 3, LOCAL, "a", &a, b"overrun"),
    )
    .unwrap();
    fenced(&shutdown).await;
    let usage = adapter.handles.lock().unwrap()[&overrun].usage();
    assert_eq!(usage.reserved, 9);
    assert_eq!(usage.peak, 9);
    assert_eq!(usage.registrations, 1);
    assert!(usage.fault);
    assert!(usage.overcommitted);
    let state = runtime.lock().unwrap();
    assert!(!state.jobs[&overrun].terminal());
    assert!(state.jobs[&overrun].slot_reserved);
    assert_eq!(state.active.live_read, 1);
    assert_eq!(state.active.local_live_read, 1);
    assert!(!runtime.query_memory.usage().fault);
}
