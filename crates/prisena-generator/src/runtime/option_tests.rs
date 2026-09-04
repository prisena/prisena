use super::*;
use crate::{BloomColumns, FormatOptions, StatisticsLevel};
use std::sync::Barrier;
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

fn spec() -> GenerationSpec {
    GenerationSpec {
        scale_factor: ScaleFactor::Tiny,
        tables: vec![TpchTable::Lineitem],
        formats: vec![OutputFormat::Parquet],
        format_options: FormatOptions::default(),
    }
}

#[test]
fn invalid_options_never_start_a_worker_or_create_output() {
    let parent = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let called = Arc::clone(&calls);
    let runtime = GeneratorRuntime {
        registry: Arc::new(Mutex::new(Registry::default())),
        execute: Arc::new(move |_, _, _, _, _, _| {
            called.fetch_add(1, Ordering::SeqCst);
            panic!("invalid configuration reached a writer");
        }),
    };
    let cases: &[fn(&mut GenerationSpec)] = &[
        |s| s.format_options.parquet.row_group_rows = 0,
        |s| s.format_options.parquet.page_rows = 0,
        |s| s.format_options.parquet.page_kib = 0,
        |s| s.format_options.parquet.bloom_fpp = f64::NAN,
        |s| s.format_options.parquet.offset_index = false,
        |s| {
            s.format_options.orc.row_index_stride = 0;
            s.format_options.orc.bloom_columns = BloomColumns::Keys;
        },
        |s| s.format_options.avro.block_kib = 0,
        |s| s.format_options.paimon.bucket_count = 0,
        |s| {
            s.format_options.paimon.bucket_count = 64;
            s.format_options.paimon.parquet_buffer_mib = 128;
        },
        |s| s.format_options.hudi.max_file_mib = 1,
        |s| {
            s.formats = vec![OutputFormat::Iceberg];
            s.format_options.iceberg.data_file_rows = 1;
        },
        |s| {
            s.format_options.parquet.row_group_rows = 1;
            s.format_options.parquet.page_rows = 1;
        },
    ];
    for (index, change) in cases.iter().enumerate() {
        let mut requested = spec();
        change(&mut requested);
        let error = runtime
            .start(
                "owner",
                requested,
                format!("invalid-{index}"),
                OutputDirectoryAuthorization::new(parent.path().into()).unwrap(),
            )
            .unwrap_err();
        assert_eq!(error.code, "invalidRequest", "case {index}");
        assert!(runtime.state("owner").is_none());
        assert!(!runtime.has_active_generation());
        assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn wire_options_are_closed_and_keep_their_declared_units() {
    let base = serde_json::json!({
        "destination": { "kind": "selected", "directoryId": "opaque" },
        "directoryName": "data", "scaleFactor": "0.001",
        "tables": ["orders"], "formats": ["parquet"]
    });
    let defaults: StartGenerationRequest = serde_json::from_value(base.clone()).unwrap();
    assert_eq!(defaults.format_options, FormatOptions::default());
    for unexpected in [
        serde_json::json!({"parquet":{"rowGroupRows":-1}}),
        serde_json::json!({"parquet":{"compression":"external"}}),
        serde_json::json!({"parquet":{"writerPath":"/tmp/other"}}),
        serde_json::json!({"hudi":{"indexType":"metadata-table"}}),
        serde_json::json!({"orc":{"pageKiB":4}}),
        serde_json::json!({"unknownFormat":{}}),
    ] {
        let mut request = base.clone();
        request["formatOptions"] = unexpected;
        assert!(serde_json::from_value::<StartGenerationRequest>(request).is_err());
    }
    let mut request = base;
    request["formatOptions"] = serde_json::json!({
        "parquet":{"pageKiB":4,"rowGroupRows":128},
        "orc":{"stripeMiB":1,"bufferKiB":8},
        "avro":{"blockKiB":8},
        "paimon":{"targetFileMiB":4,"parquetBufferMiB":2},
        "hudi":{"rowGroupMiB":2,"maxFileMiB":4}
    });
    let decoded: StartGenerationRequest = serde_json::from_value(request).unwrap();
    let wire = serde_json::to_value(&decoded.format_options).unwrap();
    assert_eq!(wire["parquet"]["pageKiB"], 4);
    assert_eq!(wire["parquet"]["rowGroupRows"], 128);
    assert_eq!(wire["orc"]["stripeMiB"], 1);
    assert_eq!(wire["orc"]["bufferKiB"], 8);
    assert_eq!(wire["avro"]["blockKiB"], 8);
    assert_eq!(wire["paimon"]["targetFileMiB"], 4);
    assert_eq!(wire["paimon"]["parquetBufferMiB"], 2);
    assert_eq!(wire["hudi"]["rowGroupMiB"], 2);
    assert_eq!(wire["hudi"]["maxFileMiB"], 4);
}

#[test]
fn missing_native_orc_never_falls_back_to_available_java_resources() {
    let parent = tempfile::tempdir().unwrap();
    let resources = tempfile::tempdir().unwrap();
    let java = JavaRuntime {
        java: resources.path().join("java"),
        helper_jar: resources.path().join("writers.jar"),
    };
    fs::write(&java.java, "unused").unwrap();
    fs::write(&java.helper_jar, "unused").unwrap();
    let runtime = GeneratorRuntime::new(Some(java));
    let mut requested = spec();
    requested.formats = vec![OutputFormat::Orc];
    let failure = runtime
        .start(
            "owner",
            requested,
            "missing-native".into(),
            OutputDirectoryAuthorization::new(parent.path().into()).unwrap(),
        )
        .unwrap_err();
    assert_eq!(failure.code, "runtimeUnavailable");
    assert!(runtime.state("owner").is_none());
    assert!(!runtime.has_active_generation());
    assert_eq!(fs::read_dir(parent.path()).unwrap().count(), 0);
}

#[test]
fn accepted_options_are_frozen_despite_mutating_returned_snapshots() {
    let parent = tempfile::tempdir().unwrap();
    let entered = Arc::new(Barrier::new(2));
    let release = Arc::new(Barrier::new(2));
    let enter_worker = Arc::clone(&entered);
    let release_worker = Arc::clone(&release);
    let runtime = GeneratorRuntime {
        registry: Arc::new(Mutex::new(Registry::default())),
        execute: Arc::new(move |accepted, stage, _, _, _, observer| {
            assert_eq!(accepted.format_options.parquet.row_group_rows, 128);
            assert_eq!(
                accepted.format_options.parquet.bloom_columns,
                BloomColumns::Keys
            );
            enter_worker.wait();
            release_worker.wait();
            observer.checkpoint()?;
            fs::create_dir(stage.join("parquet")).map_err(directory_error)?;
            fs::write(stage.join("parquet/lineitem.parquet"), b"owned").map_err(directory_error)?;
            Ok(vec![WrittenTarget {
                table: TpchTable::Lineitem,
                format: OutputFormat::Parquet,
                relative_path: "parquet/lineitem.parquet".into(),
                open_relative_path: "parquet/lineitem.parquet".into(),
                row_count: 6005,
                byte_count: 5,
            }])
        }),
    };
    let mut request = spec();
    request.format_options.parquet.row_group_rows = 128;
    request.format_options.parquet.statistics = StatisticsLevel::Page;
    request.format_options.parquet.bloom_columns = BloomColumns::Keys;
    let expected = request.format_options.clone();
    let mut response = runtime
        .start(
            "owner",
            request,
            "frozen".into(),
            OutputDirectoryAuthorization::new(parent.path().into()).unwrap(),
        )
        .unwrap();
    entered.wait();
    response.format_options.parquet.row_group_rows = 999;
    response.format_options.parquet.bloom_columns = BloomColumns::All;
    assert_eq!(runtime.state("owner").unwrap().format_options, expected);
    release.wait();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let state = runtime.state("owner").unwrap();
        if state.phase.is_terminal() {
            assert_eq!(state.phase, GenerationPhase::Completed);
            assert_eq!(state.format_options, expected);
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(5));
    }
}
