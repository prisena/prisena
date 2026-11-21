use super::*;
use prisena_format_plugin_host::WorkerLogSnapshot;

const PANIC_QUERY: &str = "/* prisena-test:panic */ SELECT COUNT(*) FROM data";
const NOTE_QUERY: &str = "/* prisena-test:note */ SELECT COUNT(*) FROM data";

fn wait_log(
    hosted: &HostedPlugin,
    reached: impl Fn(&WorkerLogSnapshot) -> bool,
) -> WorkerLogSnapshot {
    let spawned = hosted.spawned();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let log = spawned
            .supervisor
            .select_worker_log(
                &spawned.entry_reference,
                None,
                Some(&spawned.epoch_reference),
            )
            .unwrap()
            .unwrap()
            .snapshot;
        if reached(&log) {
            return log;
        }
        assert!(Instant::now() < deadline, "log after deadline {log:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn panic_log(hosted: &HostedPlugin, session: &str) -> (String, WorkerLogSnapshot) {
    let job = hosted.submit_query(session, PANIC_QUERY);
    let outcome = hosted.wait_terminal(&job);
    assert_eq!(state(&outcome), JobState::Failed);
    assert_eq!(
        outcome.failure.unwrap().code.as_deref(),
        Some("adapterPanic")
    );
    let spawned = hosted.spawned();
    let log = wait_log(hosted, |log| {
        log.records.iter().any(|record| match &record.event {
            WorkerLogEvent::Failure(failure) if failure.panic => {
                matches!(&failure.scope, WorkerFailureScope::Job(worker_job) if
                    hosted.workbench.owned_worker_log_job(
                        &spawned.entry_reference, &spawned.epoch_reference, worker_job,
                    ).is_some_and(|evidence| evidence.job_id == job))
            }
            _ => false,
        })
    });
    (job, log)
}

#[test]
#[ignore = "paired Parquet Worker with query-test-controls; set PRISENA_SMOKE_EXPECT_DEVELOPER_DETAIL=1 for development"]
fn spawned_worker_notes_keep_the_settled_job_and_panics_keep_the_original_origin() {
    let _serial = one_spawned_worker_at_a_time();
    let worker_detail =
        std::env::var("PRISENA_SMOKE_EXPECT_DEVELOPER_DETAIL").as_deref() == Ok("1");
    for host_detail in [false, true] {
        let hosted = HostedPlugin::spawn_with_detail("parquet", host_detail);
        let allowed = worker_detail && host_detail;
        let session = hosted.open_demo();
        let note_job = hosted.submit_query(&session, NOTE_QUERY);
        assert_eq!(
            first_count(&hosted.claim_succeeded_query(&note_job).frame),
            6000
        );
        let (panic_job, log) = panic_log(&hosted, &session);
        let spawned = hosted.spawned();
        assert_eq!(
            log.epoch_reference.as_deref(),
            Some(spawned.epoch_reference.as_str())
        );
        let unrelated = hosted.process.create_workbench("window-other-log").unwrap();
        let verify_owner = |scope: &WorkerFailureScope, expected: &str| {
            let WorkerFailureScope::Job(worker_job) = scope else {
                panic!("expected a Job observation");
            };
            assert_eq!(
                hosted
                    .workbench
                    .owned_worker_log_job(
                        &spawned.entry_reference,
                        &spawned.epoch_reference,
                        worker_job
                    )
                    .unwrap()
                    .job_id,
                expected,
            );
            assert!(
                unrelated
                    .owned_worker_log_job(
                        &spawned.entry_reference,
                        &spawned.epoch_reference,
                        worker_job
                    )
                    .is_none()
            );
        };
        let mut saw_note = false;
        let mut saw_panic = false;
        for record in log.records {
            match record.event {
                WorkerLogEvent::DevelopmentNote(note) => {
                    assert!(allowed);
                    assert_eq!(note.detail.message, "Controlled Query note");
                    verify_owner(&note.scope, &note_job);
                    saw_note = true;
                }
                WorkerLogEvent::Failure(failure) if failure.panic => {
                    verify_owner(&failure.scope, &panic_job);
                    assert!(
                        failure
                            .origin
                            .as_deref()
                            .unwrap()
                            .contains("query_engine.rs:")
                    );
                    assert_eq!(
                        failure
                            .developer_detail
                            .as_ref()
                            .map(|detail| detail.message.as_str()),
                        allowed.then_some("Controlled Query panic (index 5, length 3)"),
                    );
                    saw_panic = true;
                }
                _ => {}
            }
        }
        assert!(saw_panic);
        assert_eq!(saw_note, allowed);
        if allowed {
            let query = "/* prisena-test:note-burst */ SELECT COUNT(*) FROM data";
            assert_eq!(first_count(&hosted.query(&session, query)), 6000);
            let log = wait_log(&hosted, |log| log.lost_records > 0);
            eprintln!("observed {} lost Worker Log records", log.lost_records);
        }
        assert_eq!(
            first_count(&hosted.query(&session, "SELECT COUNT(*) FROM data")),
            6000
        );
    }
}

#[cfg(feature = "remote-sources")]
pub(in crate::host_query_tests) fn assert_local_and_remote_logs_are_withheld(
    hosted: &HostedPlugin,
    session: &str,
) {
    assert_eq!(first_count(&hosted.query(session, NOTE_QUERY)), 6000);
    let (_, log) = panic_log(hosted, session);
    for record in log.records {
        match record.event {
            WorkerLogEvent::Failure(failure) if failure.panic => {
                assert!(failure.developer_detail.is_none());
            }
            WorkerLogEvent::DevelopmentNote(_) => panic!("the remote catalog admitted a note"),
            _ => {}
        }
    }
}
