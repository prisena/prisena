use std::path::PathBuf;

use prisena_format_plugin_contract::plugin_provider_id;
use prisena_format_plugin_host::{FormatCapabilitySupervisor, describe_worker_binary};
use prisena_plugin_harness::HostedWorker;
use prisena_worker_diagnostics::worker_memory::process_rusage;

use crate::host_query_tests::plugin_test_support::one_spawned_worker_at_a_time;
use crate::memory_limit_probe::{HELD_PHASE, OVERLAP_DIRECTIVE};
use crate::plugin_host_tests::plugin_delta::ordinary_fixture;

use super::*;

fn children() -> Vec<libc::pid_t> {
    let mut pids = [0; 8];
    let found = unsafe {
        libc::proc_listchildpids(
            libc::getpid(),
            pids.as_mut_ptr().cast(),
            size_of_val(&pids) as libc::c_int,
        )
    };
    assert!(found >= 0 && (found as usize) < pids.len());
    pids[..found as usize].to_vec()
}

fn start(binary: &Path, fixture: &Path) -> (HostedWorker, String, libc::pid_t) {
    let existing = children();
    let description = describe_worker_binary(binary, &crate::native_platform());
    assert!(description.is_usable(), "{}", description.message());
    let supervisor = FormatCapabilitySupervisor::with_development_policy(description, true, true);
    let selection = supervisor
        .resolve_operation_for_provider(&plugin_provider_id("delta"), "delta.open.v1")
        .unwrap();
    let hosted = HostedWorker::spawn_selected(supervisor, &selection, None).unwrap();
    let [pid] = children()
        .into_iter()
        .filter(|pid| !existing.contains(pid))
        .collect::<Vec<_>>()
        .try_into()
        .unwrap();
    assert!(
        hosted
            .spawned()
            .unwrap()
            .supervisor
            .read_directory()
            .unwrap()
            .workers
            .into_iter()
            .any(|entry| entry.plugin_id == "delta" && entry.memory_ceiling.is_some())
    );
    let (session, ()) = hosted
        .open_table_root("delta.open.v1", "actions-pilot", fixture, b"{}", |_| Ok(()))
        .unwrap();
    (hosted, session, pid)
}

fn measure(
    hosted: &HostedWorker,
    session: &str,
    pid: libc::pid_t,
    request: &[u8],
    expected: &[u8],
) -> [u64; 2] {
    let cpu = || {
        let usage = process_rusage(pid).expect("the live supervised Delta Worker");
        usage.ri_user_time + usage.ri_system_time
    };
    let before = cpu();
    let start = Instant::now();
    for _ in 0..64 {
        let actual = project_operation(&hosted.workbench, session, ACTIONS, request).unwrap();
        assert!(
            actual == expected,
            "Actions reply differs from its strict bytes"
        );
    }
    [cpu() - before, start.elapsed().as_nanos() as u64]
}

#[test]
#[ignore = "requires matching strict and candidate Actions Release Workers"]
fn spawned_workers_compare_delta_actions_pilot() {
    let _serial = one_spawned_worker_at_a_time();
    let strict = PathBuf::from(std::env::var_os("PRISENA_ACTIONS_STRICT_WORKER").unwrap());
    let candidate = PathBuf::from(std::env::var_os("PRISENA_SMOKE_WORKER").unwrap());
    let fixture = PathBuf::from(std::env::var_os("PRISENA_DELTA_ACTIONS_EXPORT_ROOT").unwrap());
    let expected = PathBuf::from(std::env::var_os("PRISENA_DELTA_ACTIONS_STRICT_PAGES").unwrap());
    let (strict, strict_session, strict_pid) = start(&strict, &fixture);
    let (candidate, candidate_session, candidate_pid) = start(&candidate, &fixture);
    let mut failed = Vec::new();
    for (name, request) in [
        ("list", ACTIONS_LIST),
        ("detail", br#"{"version":"1","ordinal":4}"#.as_slice()),
        (
            "bytes-next",
            br#"{"version":"1","ordinal":4,"offset":8192}"#.as_slice(),
        ),
    ] {
        let bytes = std::fs::read(expected.join(format!("101-{name}.json"))).unwrap();
        let plain = || measure(&strict, &strict_session, strict_pid, request, &bytes);
        let trial = || {
            measure(
                &candidate,
                &candidate_session,
                candidate_pid,
                request,
                &bytes,
            )
        };
        let mut changes = [Vec::new(), Vec::new()];
        for pair in 0..12 {
            let (a, b) = if pair % 2 == 0 {
                (plain(), trial())
            } else {
                let b = trial();
                (plain(), b)
            };
            eprintln!("Actions timing {name} {pair} {a:?} {b:?}");
            if pair != 0 {
                for (values, (a, b)) in changes.iter_mut().zip(a.into_iter().zip(b)) {
                    values.push(100.0 * (b as f64 / a as f64 - 1.0));
                }
            }
        }
        for (samples, (metric, limit)) in changes.iter_mut().zip([("cpu", 4.0), ("wall", 3.0)]) {
            samples.sort_by(f64::total_cmp);
            let median = samples[samples.len() / 2];
            eprintln!("Actions median {name} {metric} {median:+.2}%");
            if median > limit {
                failed.push(format!("{name} {metric} {median:+.2}% exceeds {limit}%"));
            }
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));

    let expected = std::fs::read(expected.join("101-list.json")).unwrap();
    let ready = std::sync::Barrier::new(4);
    std::thread::scope(|scope| {
        let calls = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    ready.wait();
                    project_operation(
                        &candidate.workbench,
                        &candidate_session,
                        ACTIONS,
                        ACTIONS_LIST,
                    )
                    .unwrap()
                })
            })
            .collect::<Vec<_>>();
        for call in calls {
            assert!(call.join().unwrap() == expected);
        }
    });

    let source = Source::new();
    let ordinary = source.root.join("actions-soft-pressure");
    ordinary_fixture::fixture(&ordinary, "normal");
    let (session, ()) = candidate
        .open_table_root(
            "delta.open.v1",
            "actions-pressure",
            &ordinary,
            b"{}",
            |_| Ok(()),
        )
        .unwrap();
    let job = candidate
        .submit_query(
            "delta.query",
            &session,
            &format!("{OVERLAP_DIRECTIVE} SELECT COUNT(*) FROM data"),
            "collect",
        )
        .unwrap();
    let held = prisena_plugin_harness::wait_for(&candidate.workbench, &job, |snapshot| {
        prisena_plugin_harness::is_terminal(snapshot)
            || snapshot
                .progress
                .as_ref()
                .and_then(|progress| progress.phase.as_deref())
                == Some(HELD_PHASE)
    })
    .unwrap();
    assert!(!prisena_plugin_harness::is_terminal(&held));
    let failure = project_operation(
        &candidate.workbench,
        &candidate_session,
        ACTIONS,
        ACTIONS_LIST,
    )
    .unwrap_err()
    .operation_failure
    .unwrap();
    assert_eq!(
        (failure.code.as_str(), failure.subject.as_str()),
        ("operationMemoryLimit", "rust-requests")
    );
    let stopped = prisena_plugin_harness::wait_for(
        &candidate.workbench,
        &job,
        prisena_plugin_harness::is_terminal,
    )
    .unwrap();
    assert_eq!(
        stopped.failure.unwrap().code.as_deref(),
        Some("operationMemoryLimit")
    );
    assert!(
        project_operation(
            &candidate.workbench,
            &candidate_session,
            ACTIONS,
            ACTIONS_LIST
        )
        .unwrap()
            == expected
    );
    assert!(candidate.connection.is_live());
}
