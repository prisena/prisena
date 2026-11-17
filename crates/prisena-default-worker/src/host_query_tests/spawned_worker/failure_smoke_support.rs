use std::fs::OpenOptions;
use std::io::Write;

use super::*;

pub(super) fn malformed_open(
    hosted: &HostedPlugin,
    request_id: &str,
    extension: &str,
    bytes: &[u8],
) -> Box<JobSnapshot> {
    let path = std::env::temp_dir().join(format!(
        "prisena-{request_id}-{}.{extension}",
        std::process::id()
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .unwrap();
    file.write_all(bytes).unwrap();
    drop(file);
    let result = open_in(
        &hosted.workbench,
        &hosted.spawned().open_operation,
        request_id,
        &path,
        b"{}",
    );
    std::fs::remove_file(&path).unwrap();
    result.unwrap_err()
}

pub(super) fn assert_owned_failure_logs(
    hosted: &HostedPlugin,
    producer: &str,
    cases: &[(&str, &JobSnapshot)],
) {
    let spawned = hosted.spawned();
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
        if cases.iter().all(|(operation, snapshot)| {
            let failure = snapshot.failure.as_ref().unwrap();
            let origin = failure.origin.as_deref().unwrap();
            assert!(origin.starts_with(producer), "unexpected producer {origin}");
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
        }) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "missing Job-scoped Worker log record"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(hosted.connection.is_live());
}
