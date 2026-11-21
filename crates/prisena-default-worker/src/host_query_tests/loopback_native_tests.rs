#[cfg(feature = "query-test-controls")]
use super::parquet_range_tests::{assert_paired_reads, open_comparable};
use super::policy_probes::{getrusage_cpu_micros, resource_process_sample};
use super::spawned_worker::one_spawned_worker_at_a_time;
#[cfg(feature = "query-test-controls")]
use super::test_directory::TestDirectory;
use super::*;
use prisena_core::loopback_range_selection;
use prisena_format_plugin_contract::OperationAuthorityKindV1;
use prisena_format_plugin_host::open_selected_standalone_file;
use serde_json::{Value, json};
#[cfg(feature = "query-test-controls")]
use std::io::Write;
use std::path::Path;

const PARQUET_OPEN: &str = "parquet.open.v1";

fn spawn_range_worker() -> HostedPlugin {
    let hosted = HostedPlugin::spawn_with_detail("parquet", true);
    assert!(
        hosted.connection.operation_declarations().any(|operation| {
            operation.operation_key == PARQUET_OPEN
                && operation
                    .required_authority
                    .contains(&OperationAuthorityKindV1::RemoteRangeRead)
        }),
        "build the paired Worker with the loopback development selection"
    );
    hosted
}

fn open_range(hosted: &HostedPlugin, request: &str, path: &Path) -> (String, Value) {
    let (path, descriptor) = open_selected_standalone_file(path).unwrap();
    let source = loopback_range_selection(&path, &descriptor).unwrap();
    let name = source.source_name.clone();
    let location = source.source_path.clone();
    hosted
        .workbench
        .accept_remote_range_source(PARQUET_OPEN, request, source)
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            PARQUET_OPEN,
            &FormatJobTarget::Opening {
                open_request_id: request.into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedWorker::policy(),
        )
        .unwrap();
    let result = hosted
        .claim(&job, |result| {
            Ok(serde_json::from_slice::<Value>(&result.private_result)?)
        })
        .unwrap();
    assert_eq!(result.payload["overview"]["sourceName"], name);
    assert_eq!(result.payload["overview"]["sourcePath"], location);
    (
        result.receipt.attachment.unwrap().session_handle,
        result.payload,
    )
}

#[cfg(feature = "query-test-controls")]
#[test]
#[ignore = "requires the confined loopback-development Worker"]
fn spawned_worker_loopback_reads_cancels_and_refuses_source_drift() {
    let _serial = one_spawned_worker_at_a_time();
    let scratch = TestDirectory::new("native-loopback");
    let path = scratch.path().join("prisena-demo.parquet");
    std::fs::copy(demo_fixture(), &path).unwrap();
    let hosted = spawn_range_worker();
    let (local, local_open) = hosted.open_file(PARQUET_OPEN, &path, b"{}").unwrap();
    let (remote, remote_open) = open_range(&hosted, "loopback-native-open", &path);
    assert_eq!(
        open_comparable(serde_json::from_slice(&local_open).unwrap()),
        open_comparable(remote_open),
    );
    assert_paired_reads(&hosted, &local, &remote);
    for session in [&local, &remote] {
        super::spawned_worker::development_log::assert_local_and_remote_logs_are_withheld(
            &hosted, session,
        );
    }

    let held = hosted.submit_query(&remote, "/* prisena-test:hold */ SELECT trip_id FROM data");
    hosted.wait_for(&held, |snapshot| {
        snapshot
            .progress
            .as_ref()
            .and_then(|progress| progress.phase.as_deref())
            == Some("hold")
    });
    assert_eq!(
        hosted.workbench.cancel_job(&held).unwrap(),
        prisena_format_plugin_contract::grpc_wire::AckDisposition::Fenced,
    );
    assert_eq!(state(&hosted.wait_terminal(&held)), JobState::Canceled);
    assert_eq!(
        rows(&decode_frame(&hosted.preview(&remote, json!({"kind":"file"}), 0, 5)).2),
        5
    );

    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"change")
        .unwrap();
    let refused = hosted
        .live_read(
            "parquet.preview.v1",
            &remote,
            json!({"request":{"scope":{"kind":"file"}},"offset":0,"limit":5}),
        )
        .unwrap_err();
    assert_eq!(
        refused.failure.unwrap().code.as_deref(),
        Some("sourceChanged")
    );
    assert!(refused.result.is_none());
    assert!(hosted.connection.is_live());
    hosted.release_file(&local).unwrap();
    hosted.release_file(&remote).unwrap();
}

fn measure<T>(work: impl FnOnce() -> T) -> (T, Value) {
    let pid = std::process::id() as libc::pid_t;
    let before = resource_process_sample(pid);
    let cpu_started = getrusage_cpu_micros();
    let started = Instant::now();
    let output = work();
    let elapsed = started.elapsed();
    let cpu = getrusage_cpu_micros() - cpu_started;
    let after = resource_process_sample(pid);
    let sample = json!({
        "wallMicros": elapsed.as_micros() as u64,
        "hostCpuMicros": cpu,
        "hostResidentBefore": before["resident_bytes"].as_u64().unwrap(),
        "hostResidentAfter": after["resident_bytes"].as_u64().unwrap(),
        "hostFootprintAfter": after["footprint_bytes"].as_u64().unwrap(),
    });
    (output, sample)
}

#[test]
#[ignore = "measures the explicit loopback development artifact in its own Host process"]
fn bench_native_loopback_parquet() {
    let _serial = one_spawned_worker_at_a_time();
    let range = match std::env::var("PRISENA_LOOPBACK_BENCH_MODE").as_deref() {
        Ok("descriptor") => false,
        Ok("range") => true,
        _ => panic!("set PRISENA_LOOPBACK_BENCH_MODE to descriptor or range"),
    };
    let path = std::env::var_os("PRISENA_LOOPBACK_BENCH_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(demo_fixture);
    let len = std::fs::metadata(&path).unwrap().len();
    let hosted = spawn_range_worker();
    let mut samples = Vec::new();
    for index in 0..=10 {
        let request = format!("bench-loopback-{index}");
        let ((session, open), open_sample) = measure(|| {
            if range {
                open_range(&hosted, &request, &path)
            } else {
                hosted
                    .0
                    .open_file(PARQUET_OPEN, &request, &path, b"{}", |bytes| {
                        Ok(serde_json::from_slice::<Value>(&bytes)?)
                    })
                    .unwrap()
            }
        });
        assert_eq!(open["overview"]["fileSize"], len);
        let (preview, preview_sample) =
            measure(|| hosted.preview(&session, json!({"kind":"file"}), 0, 50));
        let preview_rows = rows(&decode_frame(&preview).2);
        assert_eq!(preview_rows, 50);
        let (query, query_sample) = measure(|| {
            hosted.claim_function_query_with(
                "parquet.query",
                &session,
                "SELECT COUNT(trip_id) AS n, SUM(trip_id) AS total FROM data",
                "off",
            )
        });
        let (_, _, batches) = decode_frame(&query.frame);
        let value = |column| {
            use datafusion::common::ScalarValue;
            match ScalarValue::try_from_array(batches[0].column(column), 0).unwrap() {
                ScalarValue::Int64(Some(value)) => value,
                ScalarValue::UInt64(Some(value)) => i64::try_from(value).unwrap(),
                value => panic!("expected an integer result, received {value:?}"),
            }
        };
        let query_rows = value(0);
        let checksum = value(1);
        assert!(query_rows >= preview_rows as i64);
        let (limited, limited_sample) = measure(|| {
            hosted.claim_function_query_with(
                "parquet.query",
                &session,
                "SELECT trip_id FROM data LIMIT 32",
                "off",
            )
        });
        let limited_rows = rows(&decode_frame(&limited.frame).2);
        assert_eq!(limited_rows, 32);
        hosted.release_file(&session).unwrap();
        if index > 0 {
            samples.push(
                json!({"open":open_sample,"preview":preview_sample,"query":query_sample,
                "limitedQuery":limited_sample,"previewRows":preview_rows,"queryRows":query_rows,
                "limitedRows":limited_rows,"checksum":checksum}),
            );
        }
    }
    println!(
        "LOOPBACK_BENCH {}",
        json!({
            "mode":if range {"range"} else {"descriptor"}, "fileBytes":len, "warmupIterations":1,
            "samples":samples,
        })
    );
}
