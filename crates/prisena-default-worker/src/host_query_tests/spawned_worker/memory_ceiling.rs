use std::sync::atomic::{AtomicBool, Ordering};

use datafusion::arrow::array::Int32Array;
use prisena_core::SelectedHostErrorCode;
use prisena_format_plugin_contract::{
    CapabilityDirectoryInvalidationV1, StartupAdmissionDiagnosticCode,
    worker_memory::{WorkerMemoryCeilingV1, WorkerMemoryLimitSource},
};

use crate::memory_limit_probe::{
    FALLIBLE_DIRECTIVE, HELD_PHASE, NATIVE_DIRECTIVE, OVERLAP_DIRECTIVE, RUST_DIRECTIVE,
    SOFT_DIRECTIVE,
};
use crate::plugin_host_tests::plugin_delta::{fixtures::Source, ordinary_fixture};

use super::*;

mod cdf_pilot;
mod preview_pilot;
mod query_pilot;

const DELTA_OPEN: &str = "delta.open.v1";
const DELTA_QUERY: &str = "delta.query";
const DELTA_TIMING_SQL: &str = "SELECT COUNT(*) AS pairs, SUM((a.id + b.value) % 17) AS total FROM data a CROSS JOIN generate_series(0, 20000) b(value)";
const DELTA_TIMING_RESULT: [i64; 2] = [12_020_601, 96_164_727];

fn spawn_delta(enabled: bool, configure: impl FnOnce(&FormatCapabilitySupervisor)) -> HostedPlugin {
    spawn_delta_from(&worker_binary(), enabled, configure)
}

fn spawn_delta_from(
    binary: &Path,
    enabled: bool,
    configure: impl FnOnce(&FormatCapabilitySupervisor),
) -> HostedPlugin {
    let description =
        prisena_format_plugin_host::describe_worker_binary(binary, &native_platform());
    assert!(description.is_usable(), "{}", description.message());
    let supervisor =
        FormatCapabilitySupervisor::with_development_policy(description, true, enabled);
    configure(&supervisor);
    let selection = supervisor
        .resolve_operation_for_provider(&plugin_provider_id("delta"), DELTA_OPEN)
        .unwrap();
    HostedPlugin(HostedWorker::spawn_selected(supervisor, &selection, None).unwrap())
}

fn open_delta(workbench: &Workbench, source: &Path, request: &str) -> String {
    prisena_plugin_harness::open(
        workbench,
        DELTA_OPEN,
        request,
        LocalSourceSelection::TableRoot(source),
        b"{}",
        Ok,
    )
    .unwrap()
    .0
}

fn observed_limit(workbench: &Workbench, job_id: &str, cause: WorkerMemoryLimitSource) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match workbench.poll_job(job_id) {
            Err(error) => {
                assert_eq!(
                    error.code,
                    SelectedHostErrorCode::WorkerMemoryLimit,
                    "{error:?}"
                );
                assert_eq!(error.subject, cause.subject());
                break;
            }
            Ok(Some(snapshot)) => {
                assert!(
                    !matches!(
                        state(&snapshot),
                        JobState::Succeeded | JobState::Failed | JobState::Canceled
                    ),
                    "{snapshot:?}"
                );
            }
            Ok(None) => panic!("accepted Job disappeared before its memory stop was reported"),
        }
        assert!(
            Instant::now() < deadline,
            "Job still live after memory pressure"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn assert_delta_count(frame: &[u8]) {
    let (_, _, batches) = decode_frame(frame);
    let value = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap()
        .value(0);
    assert_eq!(value, 601);
}

#[test]
#[ignore = "requires the paired Delta memory-ceiling development Worker"]
fn spawned_worker_memory_ceiling_retires_only_the_pressured_epoch() {
    let _serial = one_spawned_worker_at_a_time();
    let source = Source::new();
    let table = source.root.join("memory-ceiling");
    ordinary_fixture::fixture(&table, "normal");
    let (release_ready_notice, delayed_notice) = std::sync::mpsc::sync_channel::<()>(1);
    let delayed_notice = Mutex::new(delayed_notice);
    let listener_held = Arc::new(AtomicBool::new(false));
    let listener_state = Arc::clone(&listener_held);
    let hosted = spawn_delta(true, |supervisor| {
        // The initial entry has a starting and then a ready publication.
        // Hold the ready listener while the first bounded native Query grows.
        let ready_revision = supervisor
            .read_directory()
            .unwrap()
            .revision
            .parse::<u64>()
            .unwrap()
            + 2;
        supervisor.set_directory_listener(move |notice: CapabilityDirectoryInvalidationV1| {
            if notice.revision.parse::<u64>().ok() == Some(ready_revision) {
                listener_state.store(true, Ordering::Release);
                let _ = delayed_notice
                    .lock()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(10));
                listener_state.store(false, Ordering::Release);
            }
        });
    });
    let supervisor = &hosted.spawned().supervisor;
    let peer = hosted
        .process
        .create_workbench("window-memory-peer")
        .unwrap();

    let binary = worker_binary();
    let [first_delta_pid] = worker_children(&binary).try_into().unwrap();
    let parquet = acquire(supervisor, "parquet.open.v1");
    let [parquet_pid] = worker_children(&binary)
        .into_iter()
        .filter(|pid| *pid != first_delta_pid)
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    prisena_plugin_harness::register(&hosted.process, &parquet).unwrap();
    let parquet_session = hosted.open_demo();
    assert!(
        supervisor
            .read_directory()
            .unwrap()
            .workers
            .iter()
            .find(|entry| entry.entry_reference == parquet.entry_reference)
            .unwrap()
            .memory_ceiling
            .is_none()
    );

    let limit = WorkerMemoryCeilingV1::DeltaDevelopment;
    for (index, (directive, cause)) in [
        (NATIVE_DIRECTIVE, WorkerMemoryLimitSource::PhysicalFootprint),
        (RUST_DIRECTIVE, WorkerMemoryLimitSource::RustRequests),
        (FALLIBLE_DIRECTIVE, WorkerMemoryLimitSource::RustRequests),
    ]
    .into_iter()
    .enumerate()
    {
        let session = open_delta(
            &hosted.workbench,
            &table,
            &format!("memory-primary-{index}"),
        );
        let peer_session = open_delta(&peer, &table, &format!("memory-peer-{index}"));
        let ready = directory_entry(hosted.spawned());
        let old_epoch = ready.epoch_reference.as_deref().unwrap();
        assert_eq!(
            ready.memory_ceiling.unwrap().rust_request_limit_bytes,
            limit.rust_request_limit_bytes()
        );
        let delta_pid = worker_children(&binary)
            .into_iter()
            .find(|&pid| pid != parquet_pid)
            .expect("actual supervised Delta child");

        let job = hosted.submit_function_query_with(
            DELTA_QUERY,
            &session,
            &format!("{directive} SELECT COUNT(*) FROM data"),
            "off",
        );
        observed_limit(&hosted.workbench, &job, cause);
        if index == 0 {
            // The watchdog must observe the stop while its Ready listener
            // is still waiting. No future invalidation uses this gate.
            assert!(listener_held.load(Ordering::Acquire));
            release_ready_notice.send(()).unwrap();
        }

        let failed = wait_for_entry(hosted.spawned(), |entry| {
            entry.status == WorkerAvailabilityStatusV1::Failed
                && entry.recovery == WorkerRecoveryStateV1::Retryable
        });
        assert!(!process_exists(delta_pid));
        assert!(failed.diagnostics.iter().any(|diagnostic| {
            diagnostic.code == StartupAdmissionDiagnosticCode::WorkerMemoryLimit
                && diagnostic.subject == cause.subject()
        }));
        let failure = failed.last_memory_limit.unwrap();
        assert_eq!(failure.epoch_reference, old_epoch);
        assert_eq!(failure.source, cause);
        let reading = failed.memory_ceiling.unwrap();
        let requested_peak = reading.rust_request_peak_bytes.unwrap();
        assert!(requested_peak <= limit.rust_request_limit_bytes());
        if cause == WorkerMemoryLimitSource::RustRequests {
            assert!(requested_peak < limit.rust_request_soft_limit_bytes());
        } else {
            let peak = reading.footprint_peak_bytes.unwrap();
            assert!(peak > limit.footprint_trigger_bytes());
            assert!(
                peak <= limit.footprint_trigger_bytes() + 64 * 1024 * 1024,
                "{reading:?}"
            );
        }
        eprintln!("memory stop {cause:?} {reading:?}");

        let log = supervisor
            .select_worker_log(&failed.entry_reference, None, Some(old_epoch))
            .unwrap()
            .expect("exact failed epoch log");
        let matching = log
            .snapshot
            .records
            .iter()
            .filter(|record| {
                matches!(
                    &record.event, WorkerLogEvent::Failure(failure)
                        if failure.code == "workerMemoryLimit" && failure.subject == cause.subject()
                )
            })
            .count();
        assert_eq!(matching, 1, "{log:?}");
        assert!(log.snapshot.records.iter().any(|record| matches!(
            &record.event, WorkerLogEvent::Exited { host_kill_requested, .. }
                if cause == WorkerMemoryLimitSource::RustRequests || *host_kill_requested
        )));
        for (workbench, session) in [(&hosted.workbench, &session), (&peer, &peer_session)] {
            assert_eq!(
                workbench.session_presentation(session).unwrap().state,
                SessionPresentationState::Lost
            );
        }
        assert!(parquet.connection.is_live());
        assert_eq!(
            hosted
                .workbench
                .session_presentation(&parquet_session)
                .unwrap()
                .state,
            SessionPresentationState::Live
        );
        assert!(
            !hosted
                .query(&parquet_session, "SELECT COUNT(*) FROM data")
                .is_empty()
        );

        supervisor
            .retry_failed_entry(
                &failed.entry_reference,
                failed.state_revision.parse().unwrap(),
            )
            .unwrap();
        let after = acquire(supervisor, DELTA_OPEN);
        assert_eq!(after.entry_reference, failed.entry_reference);
        assert_ne!(after.epoch_reference, old_epoch);
        prisena_plugin_harness::register(&hosted.process, &after).unwrap();
        let reopened = open_delta(&hosted.workbench, &table, &format!("memory-reopen-{index}"));
        let query =
            hosted.claim_function_query(DELTA_QUERY, &reopened, "SELECT COUNT(*) FROM data");
        assert_delta_count(&query.frame);
        assert!(
            hosted
                .workbench
                .release_session_reference(&reopened, prisena_core::SessionReferenceKind::File)
                .unwrap()
        );
        observed_limit(&hosted.workbench, &job, cause);
    }
    peer.shutdown().unwrap();
}

#[test]
#[ignore = "requires the paired Delta memory-ceiling development Worker"]
fn spawned_worker_soft_limit_refuses_checking_operations_and_preserves_the_session() {
    let _serial = one_spawned_worker_at_a_time();
    let source = Source::new();
    let table = source.root.join("memory-soft-limit");
    ordinary_fixture::fixture(&table, "normal");
    let hosted = spawn_delta(true, |_| {});
    let session = open_delta(&hosted.workbench, &table, "memory-soft-limit");
    let ready = directory_entry(hosted.spawned());
    let projection = || {
        hosted.workbench.project_retained(
            "delta.cdf.v1",
            &session,
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
        )
    };
    let expected = projection().unwrap().into_bytes();
    let submit = |directive| {
        hosted.submit_function_query(
            DELTA_QUERY,
            &session,
            &format!("{directive} SELECT COUNT(*) FROM data"),
        )
    };
    let assert_soft_limit = |snapshot: JobSnapshot| {
        assert_eq!(state(&snapshot), JobState::Failed);
        assert!(snapshot.result.is_none());
        let failure = snapshot.failure.unwrap();
        assert_eq!(failure.code.as_deref(), Some("operationMemoryLimit"));
        assert_eq!(failure.subject.as_deref(), Some("rust-requests"));
    };

    let gradual = submit(SOFT_DIRECTIVE);
    assert_soft_limit(hosted.wait_terminal(&gradual));
    assert_eq!(projection().unwrap().into_bytes(), expected);

    let overlapping = submit(OVERLAP_DIRECTIVE);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let snapshot = hosted.workbench.poll_job(&overlapping).unwrap().unwrap();
        assert!(
            !prisena_plugin_harness::is_terminal(&snapshot),
            "{snapshot:?}"
        );
        if snapshot.progress.as_ref().and_then(|p| p.phase.as_deref()) == Some(HELD_PHASE) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the pressure phase was not reported"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    let failure = projection().unwrap_err().operation_failure.unwrap();
    assert_eq!(failure.code, "operationMemoryLimit");
    assert_eq!(failure.subject, "rust-requests");
    let failure = hosted
        .live_read(
            "delta.preview.v1",
            &session,
            serde_json::json!({"request": {}, "offset": 0, "limit": 1}),
        )
        .unwrap_err();
    assert_soft_limit(*failure);
    assert_soft_limit(hosted.wait_terminal(&overlapping));

    let observed = wait_for_entry(hosted.spawned(), |entry| {
        entry
            .memory_ceiling
            .and_then(|reading| reading.rust_request_peak_bytes)
            .is_some_and(|peak| {
                peak >= WorkerMemoryCeilingV1::DeltaDevelopment.rust_request_soft_limit_bytes()
            })
    });
    assert_eq!(observed.epoch_reference, ready.epoch_reference);
    assert_eq!(observed.status, WorkerAvailabilityStatusV1::Ready);
    assert!(observed.last_memory_limit.is_none());
    assert!(hosted.connection.is_live());
    assert_eq!(
        hosted
            .workbench
            .session_presentation(&session)
            .unwrap()
            .state,
        SessionPresentationState::Live
    );
    assert_eq!(projection().unwrap().into_bytes(), expected);
    let query = hosted.claim_function_query(DELTA_QUERY, &session, "SELECT COUNT(*) FROM data");
    assert_delta_count(&query.frame);
}

#[test]
#[ignore = "requires a matching Delta development Worker; ceiling left unset"]
fn spawned_worker_memory_ceiling_is_unset_without_opt_in() {
    let _serial = one_spawned_worker_at_a_time();
    let source = Source::new();
    let table = source.root.join("memory-disabled");
    ordinary_fixture::fixture(&table, "normal");
    let hosted = spawn_delta(false, |_| {});
    let session = open_delta(&hosted.workbench, &table, "memory-unconfigured");
    assert!(directory_entry(hosted.spawned()).memory_ceiling.is_none());
    for directive in [FALLIBLE_DIRECTIVE, SOFT_DIRECTIVE, OVERLAP_DIRECTIVE] {
        let query = hosted.claim_function_query(
            DELTA_QUERY,
            &session,
            &format!("{directive} SELECT COUNT(*) FROM data"),
        );
        assert_delta_count(&query.frame);
    }
}

fn timed<T>(pid: libc::pid_t, work: impl FnOnce() -> T) -> (T, [u64; 2]) {
    use prisena_worker_diagnostics::worker_memory::process_rusage;

    let cpu = || {
        let usage = process_rusage(pid).expect("live supervised Worker usage");
        usage.ri_user_time + usage.ri_system_time
    };
    let cpu_before = cpu();
    let start = Instant::now();
    let value = work();
    let wall = start.elapsed().as_nanos() as u64;
    (value, [cpu() - cpu_before, wall])
}

#[test]
#[ignore = "requires paired release Workers with and without the allocator feature"]
fn spawned_worker_memory_ceiling_unset_overhead() {
    let _serial = one_spawned_worker_at_a_time();
    let counted = worker_binary();
    let plain = PathBuf::from(std::env::var_os("PRISENA_M1_PLAIN_WORKER").unwrap());
    let source = Source::new();
    let table = source.root.join("memory-timing");
    ordinary_fixture::fixture(&table, "normal");

    let mut failures = Vec::new();
    for (plugin, sql, expected) in [
        (
            "parquet",
            "SELECT COUNT(*) AS pairs, MIN(a.vendor_id) AS first_vendor FROM data a JOIN data b ON a.vendor_id = b.vendor_id",
            [12_000_000, 1],
        ),
        ("delta", DELTA_TIMING_SQL, DELTA_TIMING_RESULT),
    ] {
        let workload = |binary: &Path| {
            let hosted = HostedPlugin(
                HostedWorker::spawn(binary, &native_platform(), plugin, true).unwrap(),
            );
            assert!(directory_entry(hosted.spawned()).memory_ceiling.is_none());
            let [pid] = worker_children(binary).try_into().unwrap();
            let (session, open) = timed(pid, || {
                if plugin == "delta" {
                    open_delta(&hosted.workbench, &table, "memory-timing")
                } else {
                    hosted.open_demo()
                }
            });
            let (_, preview) = timed(pid, || {
                if plugin == "delta" {
                    hosted
                        .live_read(
                            "delta.preview.v1",
                            &session,
                            serde_json::json!({"request": {}, "offset": 0, "limit": 100}),
                        )
                        .unwrap()
                } else {
                    hosted.preview(&session, serde_json::json!({"kind": "file"}), 0, 100)
                }
            });
            let (result, query) = timed(pid, || {
                hosted.claim_function_query(&format!("{plugin}.query"), &session, sql)
            });
            let (_, _, batches) = decode_frame(&result.frame);
            let [count, aggregate] = batches[0].columns() else {
                panic!("expected a count and an aggregate");
            };
            assert_eq!(batches[0].num_rows(), 1);
            let count = count
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0);
            let aggregate = if plugin == "delta" {
                aggregate
                    .as_any()
                    .downcast_ref::<Int64Array>()
                    .unwrap()
                    .value(0)
            } else {
                i64::from(
                    aggregate
                        .as_any()
                        .downcast_ref::<Int32Array>()
                        .unwrap()
                        .value(0),
                )
            };
            assert_eq!([count, aggregate], expected);
            [open, preview, query]
        };
        let mut changes = [
            [Vec::new(), Vec::new()],
            [Vec::new(), Vec::new()],
            [Vec::new(), Vec::new()],
        ];
        for pair in 0..12 {
            // Each phase is short enough for Host scheduling to dominate
            // a single reading. Sum five independent workflows per pair.
            let mut totals = [[[0_u64; 2]; 3]; 2];
            for repeat in 0..5 {
                let (a, b) = if (pair + repeat) % 2 == 0 {
                    (workload(&plain), workload(&counted))
                } else {
                    let b = workload(&counted);
                    (workload(&plain), b)
                };
                for (total, samples) in totals.iter_mut().zip([a, b]) {
                    for (total, sample) in total
                        .iter_mut()
                        .flatten()
                        .zip(samples.into_iter().flatten())
                    {
                        *total += sample;
                    }
                }
            }
            let [a, b] = totals;
            eprintln!("unset-measurement {plugin} {pair} {a:?} {b:?}");
            if pair != 0 {
                for (phase, change) in changes.iter_mut().enumerate() {
                    for (metric, readings) in change.iter_mut().enumerate() {
                        readings.push(
                            100.0 * (b[phase][metric] as f64 / a[phase][metric] as f64 - 1.0),
                        );
                    }
                }
            }
        }
        for (phase, readings) in ["open", "preview", "query"].into_iter().zip(&mut changes) {
            for (readings, (metric, budget)) in
                readings.iter_mut().zip([("cpu", 4.0), ("wall", 3.0)])
            {
                readings.sort_by(f64::total_cmp);
                let median = readings[readings.len() / 2];
                eprintln!("unset-overhead {plugin} {phase} {metric} {median:+.2}%");
                if median > budget {
                    failures.push(format!(
                        "{plugin} {phase} {metric} {median:+.2}% exceeds {budget}%"
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
