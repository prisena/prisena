use std::fs::OpenOptions;
use std::io::Write;

use super::*;

#[test]
#[ignore = "needs a paired orc-development Worker with Developer Detail"]
fn orc_reports_corrupt_open_and_out_of_scope_stream_reads() {
    let _serial = one_spawned_worker_at_a_time();
    let hosted = HostedPlugin::spawn_with_detail("orc", true);
    let spawned = hosted.spawned();
    let corrupt =
        std::env::temp_dir().join(format!("prisena-short-orc-{}.orc", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&corrupt)
        .unwrap();
    file.write_all(b"ORC\0").unwrap();
    drop(file);
    let open = open_in(
        &hosted.workbench,
        &spawned.open_operation,
        "orc-corrupt",
        &corrupt,
        b"{}",
    );
    std::fs::remove_file(&corrupt).unwrap();
    let open_failed = open.unwrap_err();
    let failure = open_failed.failure.as_ref().unwrap();
    assert_eq!(state(&open_failed), JobState::Failed);
    assert_eq!(failure.code.as_deref(), Some("orcInspectionFailed"));
    assert_eq!(failure.subject.as_deref(), Some("metadata"));
    assert_eq!(
        failure
            .diagnostic
            .as_ref()
            .map(|detail| detail.message.as_str()),
        Some("ORC postscript length is invalid or overlaps the header"),
    );

    let (session, _) = hosted
        .open_file(
            &spawned.open_operation,
            &fixture("orc-inspection-v1.orc"),
            b"{}",
        )
        .unwrap();
    let stream_failed = hosted
        .live_read(
            "orc.stream-bytes.v1",
            &session,
            serde_json::json!({ "request": { "stripe": 999, "stream": 0 }, "window": 0 }),
        )
        .unwrap_err();
    let failure = stream_failed.failure.as_ref().unwrap();
    assert_eq!(state(&stream_failed), JobState::Failed);
    assert_eq!(failure.code.as_deref(), Some("unknownStream"));
    assert_eq!(failure.subject.as_deref(), Some("orc"));
    assert_eq!(
        failure
            .developer_detail
            .as_ref()
            .map(|detail| detail.message.as_str()),
        Some("The requested Stripe or Stream is outside the retained ORC metadata"),
    );

    let cases = [
        (spawned.open_operation.as_str(), &open_failed),
        ("orc.stream-bytes.v1", &stream_failed),
    ];
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let log = spawned
            .supervisor
            .worker_log_snapshot(&spawned.entry_reference, None)
            .unwrap()
            .unwrap();
        assert_eq!(
            log.epoch_reference.as_deref(),
            Some(spawned.epoch_reference.as_str())
        );
        let located = cases.iter().all(|(operation, snapshot)| {
            let failure = snapshot.failure.as_ref().unwrap();
            let origin = failure.origin.as_deref().unwrap();
            assert!(origin.starts_with("plugins/formats/orc/native/src/lib.rs:"));
            let job_id = snapshot.job.as_ref().unwrap().job_id.as_deref().unwrap();
            log.records.iter().any(|record| {
                let WorkerLogEvent::Failure(row) = &record.event else {
                    return false;
                };
                let WorkerFailureScope::Job(worker_job) = &row.scope else {
                    return false;
                };
                row.operation == *operation
                    && Some(row.code.as_str()) == failure.code.as_deref()
                    && row.origin.as_deref() == Some(origin)
                    && hosted
                        .workbench
                        .owned_worker_log_job(
                            &spawned.entry_reference,
                            &spawned.epoch_reference,
                            worker_job,
                        )
                        .is_some_and(|owned| owned.job_id == job_id)
            })
        });
        if located {
            break;
        }
        assert!(Instant::now() < deadline, "missing ORC failure correlation");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(hosted.connection.is_live());
}
