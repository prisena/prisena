//! Submitted ordinary factory Jobs with the original current Task/pool/P.
//! No replacement issuer/Task/Job/source or production budget override.
use super::*;
use prisena_plugin_iceberg::capture_probe::footer_observation::{
    self as observed, Handler, Kind, Stage, View,
};
use std::sync::atomic::AtomicBool;
static OBSERVED: Mutex<()> = Mutex::new(());
#[derive(Default)]
struct Record {
    events: Vec<Stage>,
    task: Option<Weak<datafusion::execution::TaskContext>>,
    snapshots: Vec<prisena_plugin_sdk::local_table::query_reads::QueryReadSnapshot>,
    native_p: usize,
}
fn record(record: &Mutex<Record>, stage: Stage, view: &View<'_>) {
    let mut r = record.lock().unwrap();
    r.events.push(stage);
    if r.task.is_none() {
        r.task = Some(view.task());
    }
    if let Some(s) = view.snapshot() {
        r.snapshots.push(s);
    }
    if let Stage::BeforeAdmission { bytes } = stage {
        r.native_p = bytes;
    }
}
fn expired(record: &Record) {
    assert_eq!(
        record.task.as_ref().unwrap().strong_count(),
        0,
        "actual callback Task retired, not reconstructed"
    );
}
fn attach(seen: &Seen, handler: Arc<Handler>) {
    *seen.footer_observer.lock().unwrap() = Some(handler);
}
#[test]
fn native_p_q_and_q_minus_one_use_the_same_actual_pool_then_clear_and_recover() {
    let _serial = OBSERVED.lock().unwrap();
    assert!(observed::is_clear());
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "footer-real-p-boundaries");
    let d = links(&hosted, &session).remove(0);
    for minus in [0usize, 1] {
        let trace = Arc::new(Mutex::new(Record::default()));
        let events = trace.clone();
        attach(
            &seen,
            Arc::new(move |stage, view| {
                record(&events, stage, view);
                if let Stage::BeforeAdmission { bytes } = stage {
                    view.leave_pool_available(bytes - minus).unwrap();
                }
            }),
        );
        let result = hosted.live_read("iceberg.physical.v1", &session, d.load.request.clone());
        if minus == 0 {
            let value: DocumentPageResultV1 = serde_json::from_slice(&result.unwrap()).unwrap();
            assert!(counters(&value)[0] > 0);
        } else {
            let terminal = result.unwrap_err();
            assert_eq!(state(&terminal), JobState::Failed);
            assert_eq!(
                failure_code(&terminal).as_deref(),
                Some("queryMemoryExhausted")
            );
            assert!(terminal.result.is_none());
        }
        accounts_retired(&seen);
        assert!(observed::is_clear());
        let record = trace.lock().unwrap();
        assert!(record.native_p > 0);
        expired(&record);
        assert!(
            record
                .events
                .iter()
                .any(|s| matches!(s,Stage::AfterAdmission{accepted,..} if *accepted==(minus==0)))
        );
        if minus == 1 {
            assert!(
                !record.events.contains(&Stage::AfterRangeReturned),
                "real P denial precedes first member range"
            );
        }
    }
    assert_eq!(counters(&load(&hosted, &session, &d))[1], 0);
    accounts_retired(&seen);
    released(&hosted, &session, &source);
}
#[test]
fn model_q_and_q_minus_one_hold_only_original_p_credit_before_the_real_constructor() {
    let _serial = OBSERVED.lock().unwrap();
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "footer-real-model-boundaries");
    let d = links(&hosted, &session).remove(0);
    for minus in [0usize, 1] {
        let trace = Arc::new(Mutex::new(Record::default()));
        let events = trace.clone();
        let selected = Arc::new(AtomicBool::new(false));
        let first = selected.clone();
        attach(
            &seen,
            Arc::new(move |stage, view| {
                record(&events, stage, view);
                if let Stage::BeforeModelReserve {
                    kind: Kind::Controls,
                    bytes,
                } = stage
                {
                    assert!(!first.swap(true, Ordering::AcqRel));
                    assert!(bytes > 0);
                    view.leave_planning_available(bytes - minus).unwrap();
                    assert_eq!(view.planning_available().unwrap(), bytes - minus);
                }
                if let Stage::AfterModelReserve {
                    kind: Kind::Controls,
                    bytes,
                    accepted,
                } = stage
                {
                    assert_eq!(accepted, minus == 0);
                    assert_eq!(
                        view.planning_available().unwrap(),
                        if accepted { 0 } else { bytes - 1 }
                    );
                }
            }),
        );
        let result = hosted.live_read("iceberg.physical.v1", &session, d.load.request.clone());
        if minus == 0 {
            let value: DocumentPageResultV1 = serde_json::from_slice(&result.unwrap()).unwrap();
            assert_eq!(counters(&value)[1], 0);
        } else {
            let terminal = result.unwrap_err();
            assert_eq!(state(&terminal), JobState::Failed);
            assert_eq!(
                failure_code(&terminal).as_deref(),
                Some("queryMemoryExhausted")
            );
            assert!(terminal.result.is_none());
        }
        accounts_retired(&seen);
        assert!(observed::is_clear());
        let record = trace.lock().unwrap();
        expired(&record);
        assert!(record.events.contains(&Stage::AfterPrepared));
        assert!(
            record
                .snapshots
                .iter()
                .any(|s| s.metadata_delivered > 0 && s.data_delivered == 0)
        );
        if minus == 1 {
            assert!(
                !record.events.iter().any(|s| matches!(
                    s,
                    Stage::BeforeConstructor {
                        kind: Kind::Controls,
                        ..
                    }
                )),
                "one byte short fails before actual permit Vec allocation"
            );
        }
    }
    assert!(counters(&load(&hosted, &session, &d))[0] > 0);
    accounts_retired(&seen);
    released(&hosted, &session, &source);
}
#[test]
fn retired_receipt_is_from_a_real_finished_callback_and_cannot_bind_the_next_task() {
    let _serial = OBSERVED.lock().unwrap();
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "footer-retired-actual-task");
    let d = links(&hosted, &session).remove(0);
    let trace = Arc::new(Mutex::new(Record::default()));
    let events = trace.clone();
    attach(
        &seen,
        Arc::new(move |stage, view| record(&events, stage, view)),
    );
    load(&hosted, &session, &d);
    accounts_retired(&seen);
    let retired = trace.lock().unwrap().task.clone().unwrap();
    assert_eq!(retired.strong_count(), 0);
    let reached = Arc::new(AtomicBool::new(false));
    let seen_receipt = reached.clone();
    attach(
        &seen,
        Arc::new(move |stage, view| {
            if stage == Stage::Bound {
                assert_eq!(
                    view.validate_task_receipt(&retired),
                    Err("retired actual footer Task")
                );
                let original = view.task();
                assert!(view.validate_task_receipt(&original).is_ok());
                seen_receipt.store(true, Ordering::Release);
            }
        }),
    );
    assert_eq!(counters(&load(&hosted, &session, &d))[1], 0);
    assert!(reached.load(Ordering::Acquire));
    accounts_retired(&seen);
    assert!(observed::is_clear());
    released(&hosted, &session, &source);
}
fn submit_footer(hosted: &HostedPlugin, session: &str, d: &PageDescriptor) -> String {
    hosted
        .workbench
        .submit_job(
            "iceberg.physical.v1",
            &FormatJobTarget::Session {
                session_handle: session.to_owned(),
            },
            PrivateFormatPayload::new(serde_json::to_vec(&d.load.request).unwrap()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap()
}
#[test]
fn actual_first_footer_range_cancel_drains_and_does_not_publish_partial_metadata() {
    let _serial = OBSERVED.lock().unwrap();
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "footer-midrange-cancel");
    let d = links(&hosted, &session).remove(0);
    let (entered, wait) = std::sync::mpsc::sync_channel(1);
    let (resume, resumed) = std::sync::mpsc::sync_channel(1);
    let resumed = Mutex::new(resumed);
    let once = AtomicBool::new(false);
    let trace = Arc::new(Mutex::new(Record::default()));
    let events = trace.clone();
    attach(
        &seen,
        Arc::new(move |stage, view| {
            record(&events, stage, view);
            if stage == Stage::AfterRangeReturned && !once.swap(true, Ordering::AcqRel) {
                let s = view.snapshot().unwrap();
                assert!(s.metadata_delivered > 0);
                assert_eq!(s.data_delivered, 0);
                entered.send(()).unwrap();
                resumed
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(30))
                    .unwrap();
            }
        }),
    );
    let job = submit_footer(&hosted, &session, &d);
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    hosted.workbench.cancel_job(&job).unwrap();
    resume.send(()).unwrap();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Canceled);
    assert!(terminal.result.is_none());
    assert!(hosted.workbench.fetch_result(&job).unwrap().is_none());
    accounts_retired(&seen);
    assert!(observed::is_clear());
    assert!(
        trace
            .lock()
            .unwrap()
            .events
            .iter()
            .any(|s| matches!(s, Stage::AfterFinal { accepted: false }))
    );
    expired(&trace.lock().unwrap());
    assert!(counters(&load(&hosted, &session, &d))[0] > 0);
    accounts_retired(&seen);
    released(&hosted, &session, &source);
}
#[test]
fn actual_final_required_rejects_after_encoding_without_mint_then_new_open_recovers() {
    let _serial = OBSERVED.lock().unwrap();
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "footer-final-fence");
    let d = links(&hosted, &session).remove(0);
    let path = source.root.join("data/part-0.parquet");
    let trace = Arc::new(Mutex::new(Record::default()));
    let events = trace.clone();
    attach(
        &seen,
        Arc::new(move |stage, view| {
            record(&events, stage, view);
            if stage == Stage::BeforeFinal {
                use std::io::Write;
                std::fs::OpenOptions::new()
                    .append(true)
                    .open(&path)
                    .unwrap()
                    .write_all(&[1])
                    .unwrap();
            }
        }),
    );
    let terminal = hosted
        .live_read("iceberg.physical.v1", &session, d.load.request)
        .unwrap_err();
    assert_eq!(state(&terminal), JobState::Failed);
    assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
    assert!(terminal.result.is_none());
    accounts_retired(&seen);
    assert!(observed::is_clear());
    let r = trace.lock().unwrap();
    assert!(r.events.contains(&Stage::BeforeEncoding));
    assert!(
        r.events
            .iter()
            .any(|s| matches!(s, Stage::AfterFinal { accepted: false }))
    );
    expired(&r);
    drop(r);
    released(&hosted, &session, &source);
    let fresh = body(257);
    let (recovered, _) = open_normal(&hosted, &fresh, "footer-new-open-after-final-fence");
    assert!(
        counters(&load(
            &hosted,
            &recovered,
            &links(&hosted, &recovered).remove(0)
        ))[0]
            > 0
    );
    accounts_retired(&seen);
    released(&hosted, &recovered, &fresh);
}

#[cfg(all(
    feature = "plugin-parquet",
    feature = "plugin-orc",
    feature = "plugin-avro",
    feature = "plugin-delta",
    feature = "plugin-iceberg",
    feature = "query",
    target_os = "macos"
))]
#[test]
fn all_five_actual_model_constructors_fit_their_own_original_paid_request_families() {
    use crate::host_query_tests::funded_source_fences::local_live_read_context::snapshot_clone_candidate::allocation_trace as trace;
    let _serial = OBSERVED.lock().unwrap();
    #[derive(Default)]
    struct Constructors {
        pending: Option<(Kind, usize)>,
        records: Vec<(Kind, usize, usize, usize)>,
    }
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "footer-model-allocator");
    let d = links(&hosted, &session).remove(0);
    let overview = load(&hosted, &session, &d);
    let schema = action(&overview, "Physical schema");
    let groups = action(&overview, "Row Groups");
    let group = load(&hosted, &session, &groups);
    let column = group
        .page
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::KeyValues { rows, .. } => rows.iter().find_map(|r| match &r.value {
                Value::Link {
                    target: LinkTarget::DeferredPage { page },
                    ..
                } => Some((**page).clone()),
                _ => None,
            }),
            _ => None,
        })
        .unwrap();
    for descriptor in [&d, &schema, &groups, &column] {
        let constructors = Arc::new(Mutex::new(Constructors {
            pending: None,
            records: Vec::with_capacity(1024),
        }));
        let records = constructors.clone();
        attach(
            &seen,
            Arc::new(move |stage, _view| match stage {
                Stage::BeforeConstructor { kind, bytes } => {
                    let mut r = records.lock().unwrap();
                    assert!(r.pending.replace((kind, bytes)).is_none());
                    trace::begin_external_constructor();
                }
                Stage::AfterConstructor {
                    kind,
                    bytes,
                    accepted,
                } => {
                    let (requests, actual, overflow) = trace::end_external_constructor();
                    assert!(!overflow, "no truncated allocator evidence");
                    let mut r = records.lock().unwrap();
                    assert_eq!(r.pending.take(), Some((kind, bytes)));
                    assert!(accepted, "actual closed constructor must succeed");
                    assert!(
                        actual <= bytes,
                        "{kind:?} actual requested {actual} exceeds its OWN prior family {bytes}"
                    );
                    r.records.push((kind, bytes, requests, actual));
                }
                _ => {}
            }),
        );
        let page = load(&hosted, &session, descriptor);
        assert_eq!(counters(&page)[1], 0);
        accounts_retired(&seen);
        assert!(observed::is_clear());
        let r = constructors.lock().unwrap();
        assert!(r.pending.is_none());
        for kind in [
            Kind::Controls,
            Kind::TypedVec,
            Kind::Text,
            Kind::Format,
            Kind::Map,
            Kind::Validation,
            Kind::Box,
            Kind::Schema,
        ] {
            assert!(
                r.records
                    .iter()
                    .any(|(k, _, calls, _)| *k == kind && *calls > 0),
                "real {kind:?} family missing"
            );
        }
    }
    released(&hosted, &session, &source);
}
fn payload_usage(hosted: &HostedPlugin) -> [u64; 2] {
    let report = hosted
        .connection
        .apply_worker_job_settings(0, WorkerJobSettingsV1::default())
        .unwrap()
        .resources
        .unwrap();
    assert_eq!(report.policy_revision.as_deref(), Some("settings-0"));
    ["owned-payload-memory-bytes", "owned-payload-operations"].map(|name| {
        let readings: Vec<_> = report
            .usage
            .iter()
            .filter(|r| r.scope.as_deref() == Some("worker") && r.resource.as_deref() == Some(name))
            .collect();
        assert_eq!(readings.len(), 1, "one actual aggregate reading");
        readings[0].in_use
    })
}
#[test]
fn scoped_observer_does_not_intercept_another_actual_job_and_clears_before_pure_results_survive() {
    let _serial = OBSERVED.lock().unwrap();
    assert!(observed::is_clear());
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "footer-cross-job");
    let d = links(&hosted, &session).remove(0);
    // First real call has the ordinary None branch; no observer is installed.
    let unobserved = load(&hosted, &session, &d);
    assert!(counters(&unobserved)[0] > 0);
    assert!(observed::is_clear());
    accounts_retired(&seen);
    let (entered, wait) = std::sync::mpsc::sync_channel(1);
    let (resume, resumed) = std::sync::mpsc::sync_channel(1);
    let resumed = Mutex::new(resumed);
    let once = AtomicBool::new(false);
    let trace = Arc::new(Mutex::new(Record::default()));
    let events = trace.clone();
    attach(
        &seen,
        Arc::new(move |stage, view| {
            record(&events, stage, view);
            if stage == Stage::AfterRangeReturned && !once.swap(true, Ordering::AcqRel) {
                entered.send(()).unwrap();
                resumed
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(30))
                    .unwrap();
            }
        }),
    );
    assert_eq!(payload_usage(&hosted), [0, 0]);
    seen.retain_footer_payload.store(true, Ordering::Release);
    let job = submit_footer(&hosted, &session, &d);
    wait.recv_timeout(Duration::from_secs(30)).unwrap();
    let first_count = trace.lock().unwrap().events.len();
    assert!(!observed::is_clear());
    let other = body(257);
    let (other_host, other_seen) = normal();
    let (other_session, _) = open_normal(&other_host, &other, "footer-unrelated-actual-job");
    let other_d = links(&other_host, &other_session).remove(0);
    let other_page = load(&other_host, &other_session, &other_d);
    assert!(counters(&other_page)[0] > 0);
    assert_eq!(
        trace.lock().unwrap().events.len(),
        first_count,
        "scoped execution identity excludes other real Jobs"
    );
    accounts_retired(&other_seen);
    released(&other_host, &other_session, &other);
    resume.send(()).unwrap();
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Succeeded);
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap();
    accounts_retired(&seen);
    assert!(observed::is_clear());
    expired(&trace.lock().unwrap());
    // Runtime's Results/transfer aliases are acknowledged above. This single
    // slot holds a clone of the real callback's direct nominal carrier.
    let alias = seen.footer_payload.lock().unwrap().take().unwrap();
    assert_eq!(
        Some(alias.job.as_str()),
        result
            .reference
            .job
            .as_ref()
            .and_then(|job| job.job_id.as_deref()),
        "the native carrier retains this Host-verified Worker's Job identity"
    );
    assert_eq!(alias.payload.as_ref().as_ptr() as usize, alias.original_ptr);
    assert_eq!(alias.payload.as_ref(), result.private_result.as_slice());
    assert_eq!(payload_usage(&hosted), [alias.paid, 1]);
    drop(result); // Host decoded/copy ownership is irrelevant to this proof.
    released(&hosted, &session, &source);
    accounts_retired(&seen);
    expired(&trace.lock().unwrap());
    assert_eq!(payload_usage(&hosted), [alias.paid, 1]);
    assert_eq!(alias.payload.as_ref().as_ptr() as usize, alias.original_ptr);
    let page: DocumentPageResultV1 = serde_json::from_slice(alias.payload.as_ref()).unwrap();
    page.validate().unwrap();
    assert_eq!(
        page.page.id, d.id,
        "actual native owner survives source retirement"
    );
    drop(page);
    let last = alias.payload.clone();
    assert_eq!(last.as_ref().as_ptr() as usize, alias.original_ptr);
    let paid = alias.paid;
    drop(alias);
    assert_eq!(
        payload_usage(&hosted),
        [paid, 1],
        "last actual native alias remains paid"
    );
    let last_page: DocumentPageResultV1 = serde_json::from_slice(last.as_ref()).unwrap();
    last_page.validate().unwrap();
    assert_eq!(last_page.page.id, d.id);
    drop(last_page);
    drop(last);
    assert_eq!(
        payload_usage(&hosted),
        [0, 0],
        "original result ledger refunds only after last Drop"
    );
}
#[test]
fn observer_unwind_clears_scoped_borrows_and_original_account_before_recovery() {
    let _serial = OBSERVED.lock().unwrap();
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "footer-observer-unwind");
    let d = links(&hosted, &session).remove(0);
    attach(
        &seen,
        Arc::new(|stage, _| {
            if stage == Stage::AfterPrepared {
                panic!("intentional scoped observation unwind");
            }
        }),
    );
    let terminal = hosted
        .live_read("iceberg.physical.v1", &session, d.load.request.clone())
        .unwrap_err();
    assert_eq!(state(&terminal), JobState::Failed);
    assert_eq!(failure_code(&terminal).as_deref(), Some("adapterPanic"));
    assert!(terminal.result.is_none());
    accounts_retired(&seen);
    assert!(observed::is_clear());
    assert_eq!(counters(&load(&hosted, &session, &d))[1], 0);
    accounts_retired(&seen);
    released(&hosted, &session, &source);
}

#[cfg(all(
    feature = "plugin-parquet",
    feature = "plugin-orc",
    feature = "plugin-avro",
    feature = "plugin-delta",
    feature = "plugin-iceberg",
    feature = "query",
    target_os = "macos"
))]
#[test]
fn constructor_observation_panic_disarms_allocator_and_preserves_actual_job_failure() {
    use crate::host_query_tests::funded_source_fences::local_live_read_context::snapshot_clone_candidate::allocation_trace as trace;
    let _serial = OBSERVED.lock().unwrap();
    let source = body(257);
    let (hosted, seen) = normal();
    let (session, _) = open_normal(&hosted, &source, "footer-constructor-observer-unwind");
    let d = links(&hosted, &session).remove(0);
    let stopped = Arc::new(AtomicBool::new(false));
    let ended = stopped.clone();
    attach(
        &seen,
        Arc::new(move |stage, _| match stage {
            Stage::BeforeConstructor {
                kind: Kind::Controls,
                ..
            } => {
                trace::begin_external_constructor();
                panic!("first constructor observation panic");
            }
            Stage::AfterConstructor {
                kind: Kind::Controls,
                accepted: false,
                ..
            } => {
                let _ = trace::end_external_constructor();
                // Same-thread re-arm proves cleanup cleared the exact TLS
                // trace, without relying on later Worker scheduling.
                trace::begin_external_constructor();
                let (calls, bytes, fault) = trace::end_external_constructor();
                assert_eq!((calls, bytes, fault), (0, 0, false));
                ended.store(true, Ordering::Release);
                // The original callback panic remains the runtime's cause.
                panic!("secondary measurement cleanup panic");
            }
            _ => {}
        }),
    );
    let terminal = hosted
        .live_read("iceberg.physical.v1", &session, d.load.request.clone())
        .unwrap_err();
    assert_eq!(state(&terminal), JobState::Failed);
    assert_eq!(failure_code(&terminal).as_deref(), Some("adapterPanic"));
    assert!(terminal.result.is_none());
    assert!(stopped.load(Ordering::Acquire));
    accounts_retired(&seen);
    assert!(observed::is_clear());
    // Real same-Session recovery separately proves source/account cleanup;
    // the exact measurement-thread re-arm was already checked in the handler.
    assert_eq!(counters(&load(&hosted, &session, &d))[1], 0);
    accounts_retired(&seen);
    released(&hosted, &session, &source);
}
