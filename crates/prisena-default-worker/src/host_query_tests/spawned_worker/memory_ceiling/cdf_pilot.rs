use super::*;

fn await_terminal(runtime: &tokio::runtime::Runtime, hosted: &HostedPlugin, job: &str) {
    let workbench = &hosted.workbench;
    let worker = workbench.job_worker(job).unwrap();
    let mut events = workbench.worker_job_changes(&worker).unwrap();
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                events.borrow_and_update();
                let snapshot = workbench.poll_job(job).unwrap().unwrap();
                if prisena_plugin_harness::is_terminal(&snapshot) {
                    break;
                }
                events.changed().await.unwrap();
            }
        })
        .await
        .expect("Job reaches terminal state through its Worker event channel");
    });
}

fn cdf(hosted: &HostedPlugin, session: &str) -> Vec<u8> {
    hosted
        .workbench
        .project_retained(
            "delta.cdf.v1",
            session,
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
        )
        .unwrap()
        .into_bytes()
}

#[test]
#[ignore = "requires matched strict and candidate Release Workers and the exported CDF fixture"]
fn spawned_worker_compares_delta_cdf_pilot_cost() {
    compare_delta_pilot_cost("CDF", "PRISENA_M3_STRICT_WORKER", DELTA_TIMING_SQL);
}

#[test]
#[ignore = "requires matched strict and candidate Release Workers and the exported CDF fixture"]
fn spawned_worker_compares_delta_query_pilot_cost() {
    compare_delta_pilot_cost(
        "Query",
        "PRISENA_QUERY_STRICT_WORKER",
        ordinary_fixture::FILTERED_AGGREGATE,
    );
}

fn compare_delta_pilot_cost(label: &str, strict_binary_var: &str, sql: &str) {
    let _serial = one_spawned_worker_at_a_time();
    let strict = PathBuf::from(std::env::var_os(strict_binary_var).unwrap());
    let candidate = worker_binary();
    let cdf_root = PathBuf::from(std::env::var_os("PRISENA_DELTA_CDF_EXPORT_ROOT").unwrap());
    let baseline = PathBuf::from(std::env::var_os("PRISENA_M3_STRICT_CDF_PAGE").unwrap());
    let expected = std::fs::read(baseline).unwrap();
    let source = Source::new();
    let ordinary = source.root.join("memory-cdf-ordinary");
    ordinary_fixture::fixture(&ordinary, "normal");
    // Use the same event observation as the CLI. The ordinary test harness
    // waits in 5 ms polling steps, which dominate the short Open phase.
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let workflow = |binary: &Path| {
        let hosted = spawn_delta_from(binary, true, |_| {});
        assert!(directory_entry(hosted.spawned()).memory_ceiling.is_some());
        let [pid] = worker_children(binary).try_into().unwrap();
        let (session, open) = timed(pid, || {
            let job = prisena_plugin_harness::submit_open(
                &hosted.workbench,
                DELTA_OPEN,
                "cdf-measure-open",
                LocalSourceSelection::TableRoot(&ordinary),
                b"{}",
            )
            .unwrap();
            await_terminal(&runtime, &hosted, &job);
            hosted
                .claim_terminal(&job, |_| Ok(()))
                .unwrap()
                .receipt
                .attachment
                .unwrap()
                .session_handle
        });
        let (_, preview) = timed(pid, || {
            let job = hosted
                .submit_live_read(
                    "delta.preview.v1",
                    &session,
                    br#"{"request": {}, "offset": 0, "limit": 100}"#,
                )
                .unwrap();
            await_terminal(&runtime, &hosted, &job);
            hosted
                .claim_terminal(&job, |reply| Ok(reply.private_result))
                .unwrap()
        });
        let (result, query) = timed(pid, || {
            let job = hosted.submit_function_query(DELTA_QUERY, &session, sql);
            await_terminal(&runtime, &hosted, &job);
            hosted.claim_succeeded_query(&job)
        });
        let (_, _, batches) = decode_frame(&result.frame);
        let batch = &batches[0];
        let values = std::array::from_fn(|index| {
            batch
                .column(index)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0)
        });
        assert_eq!(values, DELTA_TIMING_RESULT);
        let session = open_delta(&hosted.workbench, &cdf_root, "cdf-measure-retained");
        let (raw, projection) = timed(pid, || cdf(&hosted, &session));
        assert!(
            raw == expected,
            "the encoded CDF page differs from the strict fixture"
        );
        [open, preview, query, projection]
    };

    let mut paired: [[Vec<f64>; 2]; 4] = std::array::from_fn(|_| [Vec::new(), Vec::new()]);
    for pair in 0..12 {
        let mut durations = [[[0u64; 2]; 4]; 2];
        for repeat in 0..10 {
            let (a, b) = if (pair + repeat) % 2 == 0 {
                (workflow(&strict), workflow(&candidate))
            } else {
                let b = workflow(&candidate);
                (workflow(&strict), b)
            };
            for (total, sample) in durations.iter_mut().zip([a, b]) {
                for (total, value) in total.iter_mut().flatten().zip(sample.into_iter().flatten()) {
                    *total += value;
                }
            }
        }
        let [a, b] = durations;
        eprintln!("{label} paired timing {pair} {a:?} {b:?}");
        if pair != 0 {
            for ((phase, plain), changed) in paired.iter_mut().zip(a).zip(b) {
                for ((ratios, plain), changed) in phase.iter_mut().zip(plain).zip(changed) {
                    ratios.push(100.0 * (changed as f64 / plain as f64 - 1.0));
                }
            }
        }
    }
    let mut exceeded = Vec::new();
    for (phase, ratios) in ["open", "preview", "query", "cdf"]
        .into_iter()
        .zip(&mut paired)
    {
        for ((metric, budget), ratios) in [("cpu", 4.0), ("wall", 3.0)].into_iter().zip(ratios) {
            ratios.sort_by(f64::total_cmp);
            let median = ratios[ratios.len() / 2];
            eprintln!("{label} median {phase} {metric} {median:+.2}%");
            if median > budget {
                exceeded.push(format!("{phase} {metric} {median:+.2}% exceeds {budget}%"));
            }
        }
    }
    assert!(exceeded.is_empty(), "{}", exceeded.join("\n"));

    for binary in [&strict, &candidate] {
        let hosted = spawn_delta_from(binary, true, |_| {});
        let session = open_delta(&hosted.workbench, &cdf_root, "cdf-confined-concurrency");
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            let calls = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        cdf(&hosted, &session)
                    })
                })
                .collect::<Vec<_>>();
            for call in calls {
                assert!(call.join().unwrap() == expected);
            }
        });
        let entry = directory_entry(hosted.spawned());
        assert!(hosted.connection.is_live());
        assert!(entry.last_memory_limit.is_none());
        eprintln!(
            "CDF confined concurrent replies {binary:?} {:?}",
            entry.memory_ceiling
        );
    }
}
