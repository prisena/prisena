//! Ignored, repeatable real-Host-API probes. These run in-process over the
//! inherited-stream transport; they are not spawned-binary/native UI tests.

use super::*;
use datafusion::arrow::array::{ArrayRef, Int64Array};
use datafusion::arrow::datatypes::{DataType, Field, Schema};
use datafusion::parquet::arrow::ArrowWriter;
use datafusion::parquet::file::properties::WriterProperties;
use datafusion::parquet::file::reader::{FileReader, SerializedFileReader};
use prisena_format_plugin_contract::WorkerDescriptionV1;
use sha2::{Digest, Sha256};
use std::sync::Barrier;
use std::time::{SystemTime, UNIX_EPOCH};

fn emit(value: serde_json::Value) {
    println!("PRISENA_RUNTIME_PROBE {value}");
}
fn setting(name: &str, default: usize, maximum: usize) -> usize {
    let value = std::env::var(name)
        .ok()
        .map(|value| value.parse::<usize>().unwrap())
        .unwrap_or(default);
    assert!(value > 0 && value <= maximum);
    value
}
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "prisena-projection-probe-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wide_fixture(path: &std::path::Path, groups: usize, columns: usize) {
    let schema = Arc::new(Schema::new(
        (0..columns)
            .map(|column| Field::new(format!("column_{column}"), DataType::Int64, false))
            .collect::<Vec<_>>(),
    ));
    let arrays: Vec<ArrayRef> = (0..columns)
        .map(|column| {
            Arc::new(Int64Array::from(
                (0..32).map(|row| (row + column) as i64).collect::<Vec<_>>(),
            )) as ArrayRef
        })
        .collect();
    let batch = RecordBatch::try_new(Arc::clone(&schema), arrays).unwrap();
    let props = WriterProperties::builder()
        .set_max_row_group_row_count(Some(32))
        .build();
    let mut writer =
        ArrowWriter::try_new(std::fs::File::create(path).unwrap(), schema, Some(props)).unwrap();
    for _ in 0..groups {
        writer.write(&batch).unwrap();
    }
    writer.close().unwrap();
}

fn schema(hosted: &HostedPlugin, session: &str) -> f64 {
    let started = Instant::now();
    let page = hosted.project("parquet.schema.v1", session, b"{}");
    let elapsed = started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(page["schemaVersion"], "prisena-document-page-v1");
    assert_eq!(page["page"]["id"], "schema");
    elapsed
}

#[test]
#[ignore = "real retained projection benchmark; use scripts/probe-plugin-runtime.py"]
fn runtime_probe_retained_projection() {
    let groups = setting("PRISENA_PROBE_ROW_GROUPS", 1024, 4096);
    let columns = setting("PRISENA_PROBE_COLUMNS", 32, 128);
    assert!(groups * columns <= 131_072);
    let rounds = setting("PRISENA_PROBE_ROUNDS", 5, 11);
    let scratch = Scratch::new();
    let wide = scratch.0.join("wide.parquet");
    wide_fixture(&wide, groups, columns);
    let fixtures = [("canonical", demo_fixture()), ("wide", wide)];
    let mut records = Vec::new();
    for (name, path) in fixtures {
        let footer = SerializedFileReader::new(std::fs::File::open(&path).unwrap()).unwrap();
        let row_groups = footer.metadata().num_row_groups();
        let leaf_columns = footer
            .metadata()
            .file_metadata()
            .schema_descr()
            .num_columns();
        let source_rows = footer.metadata().file_metadata().num_rows();
        let mut cold = Vec::new();
        let mut warm = Vec::new();
        let mut open_ms = Vec::new();
        let mut simultaneous = Vec::new();
        for _ in 0..rounds {
            let hosted = HostedPlugin::start("parquet");
            let started = Instant::now();
            let (session, _) = hosted.open_file("parquet.open.v1", &path, b"{}").unwrap();
            open_ms.push(started.elapsed().as_secs_f64() * 1000.0);
            cold.push(schema(&hosted, &session));
            for _ in 0..7 {
                warm.push(schema(&hosted, &session));
            }
        }
        for _ in 0..3 {
            let hosted = HostedPlugin::start("parquet");
            let (session, _) = hosted.open_file("parquet.open.v1", &path, b"{}").unwrap();
            let barrier = Barrier::new(4);
            let values = std::thread::scope(|scope| {
                let tasks = (0..4)
                    .map(|_| {
                        let barrier = &barrier;
                        let hosted = &hosted;
                        let session = &session;
                        scope.spawn(move || {
                            barrier.wait();
                            schema(hosted, session)
                        })
                    })
                    .collect::<Vec<_>>();
                tasks
                    .into_iter()
                    .map(|task| task.join().unwrap())
                    .collect::<Vec<_>>()
            });
            simultaneous.push(values);
        }
        records.push(serde_json::json!({"fixture":name, "fixture_bytes":std::fs::metadata(path).unwrap().len(),
            "row_groups":row_groups, "leaf_columns":leaf_columns, "source_rows":source_rows, "open_ms":open_ms,
            "first_projection_ms":cold, "warm_projection_ms":warm, "four_simultaneous_first_ms":simultaneous}));
    }
    emit(
        serde_json::json!({"schemaVersion":1,"kind":"retained_projection",
        "scope":"Host API + in-process Worker gRPC + private JSON decode; first projection has a fresh Session",
        "profile":"test debug (unoptimized)","records":records,"rss":"not measured", "os_page_cache":"not flushed"}),
    );
}

#[test]
#[ignore = "build-flavor matrix; use scripts/probe-plugin-runtime.py"]
fn runtime_probe_build_flavor() {
    let description = crate::describe_worker().unwrap();
    if let Ok(path) = std::env::var("PRISENA_PROBE_EXPORT_DESCRIPTION") {
        std::fs::write(path, serde_json::to_vec(&description).unwrap()).unwrap();
    }
    let own_flavor = if cfg!(feature = "query-test-controls") {
        "test_controls"
    } else {
        "default"
    };
    let catalog_bytes = serde_json::to_vec(&description.plugins).unwrap();
    let own = description
        .plugins
        .iter()
        .find(|plugin| plugin.id == "parquet")
        .unwrap();
    let peer = std::env::var("PRISENA_PROBE_PEER_DESCRIPTION")
        .ok()
        .map(|path| {
            let bytes = std::fs::read(path).unwrap();
            assert!(
                bytes.len()
                    <= prisena_format_plugin_contract::MAX_WORKER_DESCRIPTION_BYTES as usize
            );
            serde_json::from_slice::<WorkerDescriptionV1>(&bytes).unwrap()
        });
    let (host_catalog, host_flavor) = match peer {
        Some(peer) => {
            assert_eq!(peer.build_id, description.build_id);
            assert_eq!(peer.protocol_version, description.protocol_version);
            let plugin = peer
                .plugins
                .into_iter()
                .find(|plugin| plugin.id == "parquet")
                .unwrap();
            assert_eq!(plugin.operation_catalog, own.operation_catalog);
            (
                Some(plugin.operation_catalog),
                if cfg!(feature = "query-test-controls") {
                    "default"
                } else {
                    "test_controls"
                },
            )
        }
        None => (None, own_flavor),
    };
    let hosted = HostedPlugin::start_with_host_catalog("parquet", host_catalog);
    let session = hosted.open_demo();
    let job = hosted.submit_query(&session, "/* prisena-test:fail */ SELECT 1 AS one");
    let snapshot = hosted.wait_terminal(&job);
    let outcome = if cfg!(feature = "query-test-controls") {
        assert_eq!(state(&snapshot), JobState::Failed);
        assert_eq!(
            failure_code(&snapshot).as_deref(),
            Some("queryInjectedFailure")
        );
        "queryInjectedFailure"
    } else {
        assert_eq!(state(&snapshot), JobState::Succeeded);
        let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
        let (_, _, batches) = decode_frame(&result.private_result);
        assert_eq!(rows(&batches), 1);
        assert_eq!(
            batches[0]
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .unwrap()
                .value(0),
            1
        );
        hosted
            .workbench
            .accept_decoded_result(&job, snapshot.result.unwrap())
            .unwrap();
        "succeeded_one_row"
    };
    emit(
        serde_json::json!({"schemaVersion":1,"kind":"build_flavor","worker_flavor":own_flavor,
        "host_catalog_flavor":host_flavor,"build_id":description.build_id,"protocol_version":description.protocol_version,
        "described_plugins_sha256":format!("{:x}", Sha256::digest(catalog_bytes)),
        "grpc_admission":"accepted", "sql_outcome":outcome,
        "scope":"real describe_worker library function and in-process control/bulk Hello; no startup process/JSON Hello"}),
    );
}
