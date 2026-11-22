use super::*;
use ordinary_fixture::{FILTERED_AGGREGATE, RESIDUAL_ROWS};
use prisena_format_plugin_contract::{WorkerJobSettingsV1, WorkerOpenReadPolicyV1};
use prisena_format_plugin_host::FrozenHostJobPolicy;

fn assert_residual(frame: &[u8]) {
    let (_, _, batches) = decode_frame(frame);
    assert_eq!(batches.len(), 1);
    let ids = batches[0]
        .column(0)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    assert_eq!(ids.values().as_ref(), (100..150).collect::<Vec<_>>());
}

#[test]
#[ignore = "requires paired named Release Workers and the original Query frame export"]
fn spawned_workers_match_delta_query_trial_frames() {
    let _serial = one_spawned_worker_at_a_time();
    let strict = PathBuf::from(std::env::var_os("PRISENA_QUERY_STRICT_WORKER").unwrap());
    let candidate = worker_binary();
    let table = PathBuf::from(std::env::var_os("PRISENA_DELTA_ROWS_EXPORT_ROOT").unwrap());
    let evidence = PathBuf::from(std::env::var_os("PRISENA_DELTA_QUERY_FRAME_EVIDENCE").unwrap());
    let expected = |name| std::fs::read(evidence.join(name)).unwrap();

    for binary in [strict, candidate] {
        let hosted = spawn_delta_from(&binary, true, |_| {});
        let session = open_delta(&hosted.workbench, &table, "query-pilot");
        let ready = directory_entry(hosted.spawned());
        assert!(ready.memory_ceiling.is_some());
        for (name, sql) in [
            ("aggregate", FILTERED_AGGREGATE),
            ("residual", RESIDUAL_ROWS),
        ] {
            let result = hosted.claim_function_query_with(DELTA_QUERY, &session, sql, "off");
            assert!(result.frame == expected(name), "{binary:?} {name}");
            assert_eq!(result.plan_phases().len(), 4);
        }

        let mut sessions = vec![session];
        sessions.extend((1..4).map(|ordinal| {
            open_delta(&hosted.workbench, &table, &format!("query-pilot-{ordinal}"))
        }));
        let settings = WorkerJobSettingsV1 {
            query_concurrency: 2,
            ..WorkerJobSettingsV1::default()
        };
        hosted
            .connection
            .apply_worker_job_settings(1, settings)
            .unwrap();
        let policy =
            FrozenHostJobPolicy::new(1, settings, WorkerOpenReadPolicyV1::default()).unwrap();
        let submit = |session: &str, sql: &str| {
            hosted
                .workbench
                .submit_session_query(
                    DELTA_QUERY,
                    session,
                    prisena_plugin_harness::query_payload(sql, "off").unwrap(),
                    policy,
                )
                .unwrap()
        };
        let jobs = sessions
            .iter()
            .map(|session| submit(session, RESIDUAL_ROWS))
            .collect::<Vec<_>>();
        for job in jobs {
            assert_residual(&hosted.claim_succeeded_query(&job).frame);
        }

        let pressure = submit(
            &sessions[0],
            &format!("{OVERLAP_DIRECTIVE} SELECT COUNT(*) FROM data"),
        );
        let held = prisena_plugin_harness::wait_for(&hosted.workbench, &pressure, |snapshot| {
            prisena_plugin_harness::is_terminal(snapshot)
                || snapshot.progress.as_ref().and_then(|p| p.phase.as_deref()) == Some(HELD_PHASE)
        })
        .unwrap();
        assert!(!prisena_plugin_harness::is_terminal(&held));
        let overlapping = submit(&sessions[1], RESIDUAL_ROWS);
        let failure = hosted.wait_terminal(&overlapping);
        assert!(failure.result.is_none());
        let failure = failure.failure.unwrap();
        assert_eq!(failure.code.as_deref(), Some("operationMemoryLimit"));
        assert_eq!(failure.subject.as_deref(), Some("rust-requests"));
        assert_eq!(
            failure_code(&hosted.wait_terminal(&pressure)).as_deref(),
            Some("operationMemoryLimit")
        );
        let recovered = hosted.claim_succeeded_query(&submit(&sessions[1], RESIDUAL_ROWS));
        assert_residual(&recovered.frame);
        assert_eq!(
            directory_entry(hosted.spawned()).epoch_reference,
            ready.epoch_reference
        );
    }
}
