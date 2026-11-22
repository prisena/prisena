use super::*;

const FILTERED_AGGREGATE: &str = "SELECT COUNT(*) AS pairs, SUM((a.id + b.value) % 17) AS total FROM data a CROSS JOIN generate_series(0, 20000) b(value) WHERE a.id >= 0 AND a.id <= 600";

#[test]
fn delta_query_pilot_preserves_residual_rows_and_original_account() {
    let Some(root) = parent(
        concat!(
            module_path!(),
            "::delta_query_pilot_preserves_residual_rows_and_original_account"
        ),
        "query-pilot",
    ) else {
        return;
    };
    super::super::actions_tests::cdf_pilot::arm_fixture_ceiling();
    let (h, observations) = hosted();
    let (session, _) = open_normal(&h, &root, "query-pilot");
    let job = h
        .submit_query("delta.query", &session, FILTERED_AGGREGATE, "off")
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut observed_peak = 0;
    let before = loop {
        if let Some(peak) = observations
            .query
            .lock()
            .unwrap()
            .last()
            .and_then(|(account, _)| account.peak())
        {
            observed_peak = observed_peak.max(peak);
        }
        let snapshot = h.workbench.poll_job(&job).unwrap().unwrap();
        if prisena_plugin_harness::is_terminal(&snapshot) {
            break snapshot;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(state(&before), JobState::Succeeded, "{before:?}");
    let result = prisena_plugin_harness::HostedWorker::claim_query(&h, &job, Ok).unwrap();
    let (_, _, batches) = decode_frame(&result.frame);
    assert_eq!(values(&batches, 0), [12_020_601]);
    assert_eq!(values(&batches, 1), [96_164_727]);
    assert_eq!(result.plan_phases().len(), 4);
    zero(&observations);

    let filtered = h.claim_function_query_with(
        "delta.query",
        &session,
        "SELECT id, label FROM data WHERE id >= 100 AND id < 150 ORDER BY id",
        "off",
    );
    assert_eq!(
        values(&decode_frame(&filtered.frame).2, 0),
        (100..150).collect::<Vec<_>>()
    );
    let invalid = h.submit_function_query("delta.query", &session, "DELETE FROM data");
    let invalid = h.wait_terminal(&invalid);
    assert_eq!(state(&invalid), JobState::Failed);
    assert!(invalid.result.is_none());
    zero(&observations);
    release(&h, &session, &root);
    assert_eq!(values(&decode_frame(&filtered.frame).2, 0).len(), 50);

    if let Some(root) = std::env::var_os("PRISENA_DELTA_QUERY_FRAME_EVIDENCE").map(PathBuf::from) {
        for (name, frame) in [("aggregate", result.frame), ("residual", filtered.frame)] {
            // Dynamic Run Evidence accompanies the complete deterministic frame.
            let path = root.join(name);
            if path.exists() {
                assert!(
                    std::fs::read(path).unwrap() == frame,
                    "{name} frame changed"
                );
            } else {
                let mut file = File::options()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .unwrap();
                file.write_all(&frame).unwrap();
            }
        }
    }
    if let Some(file) = std::env::var_os("PRISENA_DELTA_QUERY_ACCOUNT_EVIDENCE") {
        let failure = invalid.failure.unwrap();
        std::fs::write(
            file,
            format!(
                "sampled peak={observed_peak}\ncode={:?} subject={:?}\n",
                failure.code, failure.subject
            ),
        )
        .unwrap();
    }
}
