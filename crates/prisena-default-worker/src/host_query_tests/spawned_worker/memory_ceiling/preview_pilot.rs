use super::*;
use prisena_format_plugin_contract::{WorkerJobSettingsV1, WorkerOpenReadPolicyV1};
use prisena_format_plugin_host::FrozenHostJobPolicy;
use serde_json::json;

const PREVIEW: &str = "delta.preview.v1";

#[test]
#[ignore = "requires paired named Release Workers and the original Preview frame export"]
fn spawned_workers_match_delta_preview_trial_frames() {
    let _serial = one_spawned_worker_at_a_time();
    let strict = PathBuf::from(std::env::var_os("PRISENA_PREVIEW_STRICT_WORKER").unwrap());
    let candidate = worker_binary();
    let evidence = PathBuf::from(std::env::var_os("PRISENA_DELTA_PREVIEW_FRAME_EVIDENCE").unwrap());
    let source = Source::new();
    let table = source.root.join("memory-preview");
    ordinary_fixture::fixture(&table, "preview-pilot");
    let expected = std::fs::read(evidence.join("0-100")).unwrap();
    for binary in [strict, candidate] {
        let hosted = spawn_delta_from(&binary, true, |_| {});
        let session = open_delta(&hosted.workbench, &table, "memory-preview");
        let ready = directory_entry(hosted.spawned());
        assert!(ready.memory_ceiling.is_some());
        let read = |offset, limit| {
            hosted.live_read(
                PREVIEW,
                &session,
                json!({"request":{},"offset":offset,"limit":limit}),
            )
        };
        for (name, offset, limit) in [
            ("0-100", 0, 100),
            ("99-3", 99, 3),
            ("600-100", 600, 100),
            ("601-1", 601, 1),
        ] {
            let frame = read(offset, limit).unwrap();
            assert!(
                frame == std::fs::read(evidence.join(name)).unwrap(),
                "{binary:?} {name}"
            );
        }

        let pressure = hosted.submit_function_query(
            DELTA_QUERY,
            &session,
            &format!("{OVERLAP_DIRECTIVE} SELECT COUNT(*) FROM data"),
        );
        let held = prisena_plugin_harness::wait_for(&hosted.workbench, &pressure, |snapshot| {
            prisena_plugin_harness::is_terminal(snapshot)
                || snapshot.progress.as_ref().and_then(|p| p.phase.as_deref()) == Some(HELD_PHASE)
        })
        .unwrap();
        assert!(!prisena_plugin_harness::is_terminal(&held));
        let refused = read(0, 100).unwrap_err();
        assert!(refused.result.is_none());
        let refusal = refused.failure.unwrap();
        assert_eq!(refusal.code.as_deref(), Some("operationMemoryLimit"));
        assert_eq!(refusal.subject.as_deref(), Some("rust-requests"));
        assert_eq!(
            failure_code(&hosted.wait_terminal(&pressure)).as_deref(),
            Some("operationMemoryLimit")
        );
        assert!(read(0, 100).unwrap() == expected);
        assert_eq!(
            directory_entry(hosted.spawned()).epoch_reference,
            ready.epoch_reference
        );

        let settings = WorkerJobSettingsV1 {
            result_payload_mib: 1,
            ..WorkerJobSettingsV1::default()
        };
        hosted
            .connection
            .apply_worker_job_settings(1, settings)
            .unwrap();
        let policy =
            FrozenHostJobPolicy::new(1, settings, WorkerOpenReadPolicyV1::default()).unwrap();
        let job = hosted
            .workbench
            .submit_job(
                PREVIEW,
                &prisena_core::FormatJobTarget::Session {
                    session_handle: session,
                },
                PrivateFormatPayload::new(br#"{"request":{},"offset":0,"limit":100}"#.to_vec())
                    .unwrap(),
                policy,
            )
            .unwrap();
        let limited = hosted
            .claim(&job, |reply| Ok(reply.private_result))
            .unwrap()
            .payload;
        assert!(
            limited == std::fs::read(evidence.join("byte-limited")).unwrap(),
            "{binary:?} byte-limited"
        );
        assert!(hosted.connection.is_live());
    }
}
