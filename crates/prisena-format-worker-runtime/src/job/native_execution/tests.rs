//! The fixed real monitor/callback source families, with actual validated
//! pregrant FD/Reading original/paid decoder invoice. Application admission is
//! deliberately absent: the real callback entry refuses an absent JobRecord.
//! This proves source Tasks/true Join/physical lastref, never NativeAccepted,
//! Source8, a cold pool qualification, Session publication or account-zero.
use super::*;
use prost::Message;
use std::{
    os::fd::AsRawFd,
    sync::atomic::{AtomicU64, AtomicUsize},
    task::Waker,
};
use tokio::native_current_funding::NativeSendTaskOrigin;
static SERIAL: Mutex<()> = Mutex::new(());
static ACTIVE: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
static CALLBACK_RELEASE: AtomicBool = AtomicBool::new(false);
struct Capture {
    unit: Option<NativeSendTaskOrigin>,
    waker: Option<Waker>,
    callback: Option<NativeSendTaskOrigin>,
    outcome: Option<NativeCallbackOutcome>,
    monitor: usize,
    owners: [usize; 2],
    charges: usize,
    credits: usize,
}
static CAPTURE: Mutex<Capture> = Mutex::new(Capture {
    unit: None,
    waker: None,
    callback: None,
    outcome: None,
    monitor: 0,
    owners: [0; 2],
    charges: 0,
    credits: 0,
});
const PARTS: usize = 9;
static GENERATION: AtomicU64 = AtomicU64::new(0);
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);
static POINTER: [AtomicUsize; PARTS] = [const { AtomicUsize::new(0) }; PARTS];
static SIZE: [AtomicUsize; PARTS] = [const { AtomicUsize::new(0) }; PARTS];
static ALIGN: [AtomicUsize; PARTS] = [const { AtomicUsize::new(0) }; PARTS];
static FREED: [AtomicU64; PARTS] = [const { AtomicU64::new(0) }; PARTS];
pub(crate) fn before_system_free(pointer: usize, layout: Layout) -> (u64, [bool; PARTS]) {
    let generation = GENERATION.load(Ordering::Acquire);
    (
        generation,
        std::array::from_fn(|index| {
            generation != 0
                && POINTER[index].load(Ordering::Acquire) == pointer
                && SIZE[index].load(Ordering::Acquire) == layout.size()
                && ALIGN[index].load(Ordering::Acquire) == layout.align()
        }),
    )
}
pub(crate) fn after_system_free(observed: (u64, [bool; PARTS])) {
    if observed.0 != 0 && GENERATION.load(Ordering::Acquire) == observed.0 {
        for (index, yes) in observed.1.into_iter().enumerate() {
            if yes {
                FREED[index].store(observed.0, Ordering::Release);
            }
        }
    }
}
fn watch(index: usize, pointer: usize, layout: Layout) {
    assert_ne!(pointer, 0);
    SIZE[index].store(layout.size(), Ordering::Release);
    ALIGN[index].store(layout.align(), Ordering::Release);
    POINTER[index].store(pointer, Ordering::Release);
}
fn freed(index: usize) -> bool {
    let generation = GENERATION.load(Ordering::Acquire);
    generation != 0 && FREED[index].load(Ordering::Acquire) == generation
}
pub(super) fn observe_charge(pointer: usize) {
    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let mut capture = CAPTURE.lock().unwrap();
    let index = capture.charges;
    assert!(index < 2);
    capture.owners[index] = pointer;
    capture.charges += 1;
}
pub(super) fn observe_monitor_poll(pointer: usize, cx: &Context<'_>) -> bool {
    if !ACTIVE.load(Ordering::Acquire) {
        return false;
    }
    let mut capture = CAPTURE.lock().unwrap();
    if capture.unit.is_none() {
        capture.unit = Some(unsafe {
            tokio::native_current_funding::capture_current_send_task_origin().unwrap()
        });
        capture.waker = Some(cx.waker().clone());
        capture.monitor = pointer;
    }
    PAUSED.load(Ordering::Acquire)
}
pub(super) fn observe_callback_entry() {
    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }
    {
        let mut capture = CAPTURE.lock().unwrap();
        capture.callback = Some(unsafe {
            tokio::native_current_funding::capture_current_send_task_origin().unwrap()
        });
    }
    while !CALLBACK_RELEASE.load(Ordering::Acquire) {
        std::thread::yield_now();
    }
}
#[expect(
    clippy::result_large_err,
    reason = "The test observer returns the same paid callback outcome intact when inactive; boxing would add unreserved ownership."
)]
pub(super) fn observe_callback_join(
    outcome: NativeCallbackOutcome,
) -> Result<(), NativeCallbackOutcome> {
    if !ACTIVE.load(Ordering::Acquire) {
        return Err(outcome);
    }
    let mut capture = CAPTURE.lock().unwrap();
    assert!(capture.outcome.is_none());
    capture.outcome = Some(outcome);
    Ok(())
}
pub(super) fn before_metadata_credit() {
    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }
    assert!(
        freed(0) && freed(1) && freed(2) && freed(3) && freed(4) && freed(5),
        "actual Unit Cell/invoice/Future Box/typed owner/DTO invoice/control Arc must System-free before metadata credit"
    );
    if CAPTURE.lock().unwrap().charges == 2 {
        assert!(
            freed(6) && freed(7) && freed(8),
            "actual blocking Cell/invoice/typed owner must System-free before metadata credit"
        );
    }
}
pub(super) fn before_task_credit(pointer: usize) {
    if !ACTIVE.load(Ordering::Acquire) {
        return;
    }
    let mut capture = CAPTURE.lock().unwrap();
    let role = capture
        .owners
        .iter()
        .position(|owner| *owner == pointer)
        .unwrap();
    let parts = if role == 0 { [0, 1, 3] } else { [6, 7, 8] };
    assert!(
        parts.into_iter().all(freed),
        "actual own Task source and typed owner Box must System-free before original task credit"
    );
    capture.credits += 1;
}
struct Observe;
impl Observe {
    fn begin() -> Self {
        *CAPTURE.lock().unwrap() = Capture {
            unit: None,
            waker: None,
            callback: None,
            outcome: None,
            monitor: 0,
            owners: [0; 2],
            charges: 0,
            credits: 0,
        };
        for index in 0..PARTS {
            POINTER[index].store(0, Ordering::Release);
            FREED[index].store(0, Ordering::Release);
        }
        GENERATION.store(
            NEXT_GENERATION.fetch_add(1, Ordering::AcqRel),
            Ordering::Release,
        );
        PAUSED.store(true, Ordering::Release);
        CALLBACK_RELEASE.store(false, Ordering::Release);
        ACTIVE.store(true, Ordering::Release);
        Self
    }
}
impl Drop for Observe {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Release);
        CALLBACK_RELEASE.store(true, Ordering::Release);
        GENERATION.store(0, Ordering::Release);
        let mut capture = CAPTURE.lock().unwrap();
        drop(capture.unit.take());
        drop(capture.waker.take());
        drop(capture.callback.take());
        drop(capture.outcome.take());
    }
}
fn runtime() -> Arc<JobRuntime> {
    let catalog = prisena_format_plugin_contract::lifecycle_test_operation_catalog_v1(
        &prisena_format_plugin_contract::PlatformIdentity {
            operating_system: "macos".into(),
            architecture: "aarch64".into(),
        },
    );
    // Outside a Tokio enter, so the ordinary test root creates no watcher Task.
    let runtime = JobRuntime::new(
        &catalog,
        JobRuntimePolicy::default(),
        rejecting_adapter(),
        CallContext {
            worker_epoch: Some("epoch-original".into()),
            connection_epoch: 1,
        },
        "test.worker".into(),
        CancellationToken::new(),
        DescriptorInbox::default(),
    )
    .unwrap();
    drop(runtime.state.lock().unwrap());
    runtime
}
struct Fixture {
    work: NativeWork,
    control: NativeExecutionControl,
    owner: crate::hdfs_execution::HdfsExecutionOwner,
    cancellation: crate::hdfs_execution::InitialCancellationCustody,
    keeper: crate::native_job_events::NativeJobEventKeeper,
    descriptor: i32,
    bank: crate::HdfsBootstrapScope,
    baseline: (usize, usize, bool),
    original: NativeJobEventOriginal,
}
fn native_work(runtime: &Arc<JobRuntime>) -> Fixture {
    let info = crate::hdfs_execution::tests::info();
    let (fd, frame) = crate::source_metadata::tests::pregrant_fixture();
    let descriptor = fd.as_raw_fd();
    let plan = crate::source_metadata::Plan::predecode(
        fd,
        frame,
        &info.worker_epoch,
        crate::source_metadata::tests::compiled_predecode,
        CancellationToken::new(),
        CancellationToken::new(),
    )
    .unwrap();
    let admitted = plan
        .bind(
            &info.source_reference,
            &info.window,
            &info.worker_epoch,
            "fixture.open",
            crate::hdfs_execution::tests::profile(),
            "job-monitor",
        )
        .unwrap();
    let crate::source_metadata::AdmittedPlan {
        plan,
        execution,
        cancellation_control,
        ..
    } = admitted;
    let handle = execution.handle();
    let bank = handle.bootstrap_scope().unwrap();
    let mut frozen = [0; 144];
    frame.encode(&mut frozen).unwrap();
    let (original, keeper) = NativeJobEventOriginal::new(
        bank.clone(),
        frame,
        Sha256::digest(frozen).into(),
        handle.clone(),
    )
    .unwrap();
    let baseline = bank.observed_source_subloans();
    let request = prisena_format_plugin_contract::grpc_wire::JobRequest {
        request: 1,
        body: Some(
            prisena_format_plugin_contract::grpc_wire::job_request::Body::Release(JobReference {
                job_id: Some("job-monitor".into()),
            }),
        ),
    };
    let decoded = original.decode_request(&request.encode_to_vec()).unwrap();
    let (request, dto) = unsafe { decoded.into_source_parts() };
    let dto_pointer = dto.test_allocation_address();
    watch(
        4,
        dto_pointer,
        crate::native_job_events::NativeRequestPayment::test_allocation_layout(),
    );
    let unit = tokio::native_current_funding::unit_task_requested_layouts::<NativeMonitor>();
    let multi =
        tokio::native_current_funding::unit_task_multi_thread_requested_layouts::<NativeMonitor>();
    let blocking = callback_layouts(make_callback);
    let metadata_bytes = arc_layout::<NativeTaskScope>().unwrap().size()
        + arc_layout::<WorkerStageTiming>().unwrap().size()
        + size_of::<NativeWork>()
        + size_of::<NativeMonitor>()
        + 16
        + "job-monitor".len();
    let metadata = original
        .reserve_request_input(
            Layout::from_size_align(metadata_bytes, align_of::<NativeTaskScope>()).unwrap(),
            0,
        )
        .unwrap();
    let control = NativeExecutionControl(Some(Arc::new(NativeTaskScope {
        original: original.clone(),
        bank: bank.clone(),
        dto: ManuallyDrop::new(dto),
        metadata: ManuallyDrop::new(Some(metadata)),
        unit: [
            unit.cell,
            unit.invoice,
            unit.future_box.unwrap_or(unit.invoice),
        ],
        unit_count: if unit.future_box.is_some() { 3 } else { 2 },
        unit_multi: [
            multi.cell,
            multi.invoice,
            multi.future_box.unwrap_or(multi.invoice),
        ],
        unit_multi_count: if multi.future_box.is_some() { 3 } else { 2 },
        blocking: [
            blocking.cell,
            blocking.invoice,
            blocking.closure_box.unwrap_or(blocking.invoice),
        ],
        blocking_count: if blocking.closure_box.is_some() { 3 } else { 2 },
    })));
    let scope_offset = Layout::new::<[usize; 2]>()
        .extend(Layout::new::<NativeTaskScope>())
        .unwrap()
        .1;
    watch(
        5,
        Arc::as_ptr(control.0.as_ref().unwrap()) as usize - scope_offset,
        arc_layout::<NativeTaskScope>().unwrap(),
    );
    let Some(prisena_format_plugin_contract::grpc_wire::job_request::Body::Release(reference)) =
        request.body
    else {
        panic!("same decoded request");
    };
    let job_id = reference.job_id.unwrap();
    let p = WorkerJobPolicyV1::default();
    let job = AdapterJob {
        job_id,
        operation_key: String::new(),
        function_id: String::new(),
        worker_group_id: String::new(),
        process_epoch: String::new(),
        owner: OwnerReference::default(),
        session_id: None,
        private_request: Vec::new(),
        query_settings: None,
        query_resources: None,
        query_memory: None,
        local_execution: None,
        hdfs_execution: Some(handle.clone()),
        hdfs_native_bases: None,
        reader_input: None,
        policy_revision: String::new(),
        job_policy: p,
        admission_policy_revision: String::new(),
        target_kind: None,
        result_policy: AdapterResultPolicy {
            rows: p.result_rows,
            batch_summaries: p.result_batch_summaries,
            cell_characters: p.result_cell_characters,
            payload_bytes: p.result_payload_mib * MIB,
        },
        read_policy: AdapterReadPolicy {
            session_retained_mib: p.open_read.session_retained_mib,
            process_retained_mib: p.open_read.process_retained_mib,
            process_sessions: p.open_read.process_sessions,
            open_deadline_seconds: p.open_read.open_deadline_seconds,
            evidence_window_rows: p.open_read.evidence_window_rows,
        },
        source: None,
        credential: None,
        output_authority: None,
        _native_payment: None,
    };
    let context = JobExecutionContext {
        cancellation: execution.prejob_cancellation(),
        progress: Arc::new(|_| {}),
        source: None,
        credential_expiry: None,
        unix_clock: runtime.unix_clock.clone(),
        publication: None,
        timing: Arc::new(WorkerStageTiming::default()),
        diagnostics: None,
        diagnostic_job: 0,
        diagnostic_generation: 0,
        run_evidence: None,
        capture: None,
        open_result_receiver: None,
        live_read_result_receiver: None,
        hdfs_execution: Some(handle.clone()),
        _native_control: Some(control.clone()),
    };
    let gate_payment = handle
        .reserve_open_control(crate::reader_job::ReaderGate::control_layout().unwrap())
        .unwrap();
    let gate = crate::reader_job::ReaderGateRef::new(&handle, gate_payment).unwrap();
    let work = NativeWork {
        runtime: runtime.clone(),
        adapter: runtime.adapter.clone(),
        job,
        reader: crate::reader_job::ReaderLaunch {
            plan,
            execution: handle,
            gate,
        },
        context,
        control: control.clone(),
    };
    Fixture {
        work,
        control,
        owner: execution,
        cancellation: cancellation_control.unwrap(),
        keeper,
        descriptor,
        bank,
        baseline,
        original,
    }
}
fn case(warm: bool) {
    let _serial = SERIAL.lock().unwrap();
    let runtime = runtime();
    let tokio = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    if warm {
        tokio.block_on(async {
            tokio::task::spawn_blocking(|| ()).await.unwrap();
        });
        tokio.block_on(async {
            for _ in 0..10000 {
                if tokio::native_current_funding::blocking_pool_can_accept_native() {
                    return;
                }
                tokio::task::yield_now().await;
            }
            panic!("ordinary fixture pool did not become idle");
        });
    }
    let _observe = Observe::begin();
    let Fixture {
        work,
        control,
        owner,
        mut cancellation,
        mut keeper,
        descriptor,
        bank,
        baseline,
        original,
    } = native_work(&runtime);
    let monitor_id = work.job.job_id.clone();
    let handle = owner.handle();
    let scope = control.scope();
    let monitor = NativeMonitor {
        runtime: runtime.clone(),
        job_id: monitor_id,
        work: Some(work),
        callback: None,
        original: handle.clone(),
        control: control.clone(),
    };
    tokio.block_on(async {
        let task = unsafe { tokio::native_current_funding::spawn_unit_native(monitor, &scope) }
            .unwrap_or_else(|_| panic!("same original monitor source construction"));
        tokio::task::yield_now().await;
        {
            let capture = CAPTURE.lock().unwrap();
            let actual = capture
                .unit
                .as_ref()
                .unwrap()
                .allocation_observations()
                .unwrap();
            let selected =
                tokio::native_current_funding::unit_task_requested_layouts::<NativeMonitor>();
            assert_eq!(actual[0].1, selected.cell.layout);
            assert_eq!(actual[1].1, selected.invoice.layout);
            watch(0, actual[0].0, actual[0].1);
            watch(1, actual[1].0, actual[1].1);
            let boxed = selected
                .future_box
                .map_or(actual[0], |part| (capture.monitor, part.layout));
            watch(2, boxed.0, boxed.1);
            watch(3, capture.owners[0], Layout::new::<NativeTaskCharge>());
            assert!(
                capture
                    .unit
                    .as_ref()
                    .unwrap()
                    .check_original(&scope)
                    .unwrap()
            );
            assert!(capture.outcome.is_none());
            assert_eq!(capture.charges, 1);
        }
        drop(scope);
        drop(control);
        PAUSED.store(false, Ordering::Release);
        CAPTURE
            .lock()
            .unwrap()
            .waker
            .as_ref()
            .unwrap()
            .wake_by_ref();
        if warm {
            for _ in 0..10000 {
                if CAPTURE.lock().unwrap().callback.is_some() {
                    break;
                }
                tokio::task::yield_now().await;
            }
            let capture = CAPTURE.lock().unwrap();
            let actual = capture
                .callback
                .as_ref()
                .expect("real existing idle blocking worker entered the fixed callback")
                .allocation_observations()
                .unwrap();
            let selected = callback_layouts(make_callback);
            assert_eq!(actual[0].1, selected.cell.layout);
            assert_eq!(actual[1].1, selected.invoice.layout);
            watch(6, actual[0].0, actual[0].1);
            watch(7, actual[1].0, actual[1].1);
            watch(8, capture.owners[1], Layout::new::<NativeTaskCharge>());
            assert!(
                capture.outcome.is_none(),
                "actual callback has entered but not returned/joined"
            );
            assert!(
                !task.is_finished(),
                "monitor cannot finish or finalize before actual callback Join"
            );
            drop(capture);
            CALLBACK_RELEASE.store(true, Ordering::Release);
        }
        task.await.unwrap();
        let mut capture = CAPTURE.lock().unwrap();
        let outcome = capture
            .outcome
            .take()
            .expect("monitor publishes only its actual callback Join outcome");
        assert!(
            !outcome.entered,
            "no application Job was admitted by this source component fixture"
        );
        let OwnedHdfsOpenOutcome::Failure(failure) = outcome.outcome else {
            panic!("absent real Job cannot publish native success");
        };
        assert_eq!(
            failure.code(),
            if warm {
                "readerAuthorityEnded"
            } else {
                "nativeBlockingUnavailable"
            }
        );
        drop(failure);
        assert_eq!(
            capture.credits, 0,
            "actual Unit task late Waker/origin still retain invoice"
        );
        assert!(!freed(0) && !freed(1) && !freed(4) && !freed(5));
        assert!(bank.observed_source_subloans().0 > baseline.0);
        assert_eq!(
            unsafe { libc::fcntl(descriptor, libc::F_GETFD) },
            -1,
            "SAME actual metadata FD physically closed on refused/returned callback"
        );
        drop(capture.unit.take());
        let waker = capture.waker.take();
        drop(capture);
        drop(waker);
        assert!(freed(0) && freed(1) && freed(2) && freed(3));
        if warm {
            assert!(
                !freed(6) && !freed(7) && !freed(4) && !freed(5),
                "late actual blocking Task origin independently retains DTO/context invoice"
            );
            let origin = CAPTURE.lock().unwrap().callback.take();
            drop(origin);
            assert!(freed(6) && freed(7) && freed(8));
        }
        assert!(freed(4) && freed(5));
        assert_eq!(CAPTURE.lock().unwrap().credits, if warm { 2 } else { 1 });
        assert_eq!(
            bank.observed_source_subloans(),
            baseline,
            "all exact own Task/DTO/metadata subloans return only after actual physical lastrefs"
        );
    });
    drop(tokio);
    // Both actual source Tasks joined, every late Task/Waker and the actual
    // metadata FD/Plan/Gate are physically gone; the application callback was
    // never registered. Consume that real still-unlaunched state, not Joined.
    owner.begin_unlaunched_retirement().unwrap();
    owner.finish_unlaunched_retirement().unwrap();
    assert!(handle.usage().never_started_retired);
    assert!(!handle.usage().producer_joined);
    assert!(
        cancellation.try_retire(),
        "same native token/Notify/control custody must physically retire after the account's real alias leaves"
    );
    drop(cancellation);
    original.close_if_never_started();
    drop(original);
    assert!(keeper.try_retire());
    drop(bank);
    assert_eq!(handle.usage().bootstrap_values_bytes, 0);
    assert!(!handle.usage().fault);
    // Neither callback entry refusal nor component Task Join is a native
    // application producer proof. Original source/account acceptance is separate.
    assert!(!handle.usage().producer_joined);
    drop(owner);
    drop(runtime);
}
#[test]
fn fixed_native_monitor_cold_refusal_and_actual_metadata_fd_close_preserve_invoice_until_late_waker()
 {
    case(false);
}
#[test]
fn fixed_native_monitor_real_blocking_join_and_both_task_lastrefs_precede_dto_and_metadata_credit()
{
    case(true);
}
