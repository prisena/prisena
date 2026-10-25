//! Real strict submitted Open feeds a reconciled NoStats seed on the same actual
//! central logical Job. No data payload/physical provider execution is admitted.
use super::*;
use crate::host_query_tests::delta_documents::open_table;
use prisena_plugin_delta::logical_component_fixture::{
    HeldFixtureOpen, create_strict_fixture_probe,
};
use serde_json::json;
use std::mem::size_of;
use std::path::{Path, PathBuf};

fn table(source: &Source, n: usize, partition: bool, binary_one: bool, metadata: bool) -> PathBuf {
    let root = source.root.join("reconciled-fixture");
    std::fs::create_dir_all(root.join("_delta_log")).unwrap();
    let kinds = ["boolean", "integer", "long", "string", "binary"];
    let names = (0..n)
        .map(|i| format!("f{i:02}{}", "x".repeat(61)))
        .collect::<Vec<_>>();
    let fields = (0..n).map(|i| {
        let kind = if partition && i+1==n { "string" } else if n==1 { if binary_one { "binary" } else { "string" } } else { kinds[i%5] };
        json!({"name":names[i],"type":kind,"nullable":true,"metadata":if metadata && i==0 {json!({"fixture":"present"})} else {json!({})}})
    }).collect::<Vec<_>>();
    // Real zero-row Parquet at the same declared schema, created before Open.
    // This test still performs no provider physical scan or payload admission.
    let arrow_fields = (0..n)
        .map(|i| {
            let kind = if partition && i + 1 == n {
                DataType::Utf8
            } else if n == 1 {
                if binary_one {
                    DataType::Binary
                } else {
                    DataType::Utf8
                }
            } else {
                match i % 5 {
                    0 => DataType::Boolean,
                    1 => DataType::Int32,
                    2 => DataType::Int64,
                    3 => DataType::Utf8,
                    _ => DataType::Binary,
                }
            };
            Field::new(&names[i], kind, true)
        })
        .collect::<Vec<_>>();
    let arrow_schema = Arc::new(Schema::new(arrow_fields));
    let batch = RecordBatch::new_empty(arrow_schema.clone());
    let mut payload = Vec::new();
    {
        let mut writer =
            datafusion::parquet::arrow::ArrowWriter::try_new(&mut payload, arrow_schema, None)
                .unwrap();
        writer.write(&batch).unwrap();
        writer.close().unwrap();
    }
    std::fs::write(root.join("part.parquet"), &payload).unwrap();
    let modified = i64::try_from(
        std::fs::metadata(root.join("part.parquet"))
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap();
    let partition_columns = if partition {
        vec![names[n - 1].clone()]
    } else {
        Vec::new()
    };
    let mut partition_values = serde_json::Map::new();
    if partition {
        partition_values.insert(names[n - 1].clone(), serde_json::Value::Null);
    }
    let schema = json!({"type":"struct","fields":fields}).to_string();
    let actions = [
        json!({"protocol":{"minReaderVersion":1,"minWriterVersion":2}}),
        json!({"metaData":{"id":"reconciled-logical-v0","format":{"provider":"parquet","options":{}},"schemaString":schema,"partitionColumns":partition_columns,"configuration":{}}}),
        json!({"add":{"path":"part.parquet","partitionValues":partition_values,"size":payload.len(),"modificationTime":modified,"dataChange":true,"stats":"{\"numRecords\":0}"}}),
    ];
    let bytes = actions
        .iter()
        .map(|a| a.to_string() + "\n")
        .collect::<String>();
    std::fs::write(root.join("_delta_log/00000000000000000000.json"), bytes).unwrap();
    root.canonicalize().unwrap()
}
fn held(
    source: &Source,
    n: usize,
    partition: bool,
    binary_one: bool,
) -> (HostedPlugin, String, HeldFixtureOpen) {
    let root = table(source, n, partition, binary_one, false);
    let (adapter, inbox) = create_strict_fixture_probe(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
    );
    let metadata_host = HostedPlugin::start_with_adapter("delta", move |_| adapter);
    let (session, bytes) =
        open_table(&metadata_host, &root, "reconciled-actual-open", b"{}").unwrap();
    let document: prisena_model::document::OpenDocumentResultV1 =
        serde_json::from_slice(&bytes).unwrap();
    assert!(
        document
            .overview
            .source_revision
            .starts_with("rev·delta-held-source-v1·")
    );
    let held = inbox.take().unwrap();
    assert_eq!(source_descriptor_count::<8>(&root.join("part.parquet")), 1);
    // Positive source work retains this legitimate Host File reference. An FD
    // owner alone does not keep the released source grant live.
    (metadata_host, session, held)
}
fn run_held(held: HeldFixtureOpen, offset: u64) -> LogicalReport {
    let source = Source::new();
    let mut probe = native_probe(Mode::Rows, 256 * 1024 * 1024, 1, false);
    Arc::get_mut(&mut probe)
        .unwrap()
        .profile
        .execution
        .batch_size = 100;
    let adapter = Arc::new(LogicalAdapter {
        delegate: LocalAdapter(probe.clone()),
        offset,
        report: Mutex::new(None),
        fixture: Some(held),
    });
    let assembly =
        crate::adapter::assemble_worker(&native_platform(), adapter.clone(), None).unwrap();
    let hosted = HostedPlugin::serve(
        "parquet",
        "prisena.format.parquet.v1".into(),
        assembly,
        None,
    );
    let _unblock = Unblock(probe.clone());
    let session = open(&hosted, &source);
    let job = submit_local(&hosted, &session);
    let terminal = hosted.wait_terminal(&job);
    assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
    assert_zero(&probe);
    assert!(hosted.connection.is_live());
    adapter
        .report
        .lock()
        .unwrap()
        .take()
        .expect("actual reconciled provider callback completed")
}
#[test]
fn real_reconciled_nostats_provider_uses_original_central_pipeline_shapes_and_offsets() {
    for n in [1, 11, 12, 16] {
        for partition in [false, true] {
            for binary_one in [false, true] {
                if (n != 1 || partition) && binary_one {
                    continue;
                }
                let source = Source::new();
                let (metadata_host, metadata_session, held) =
                    held(&source, n, partition, binary_one);
                for offset in [0, (1_u64 << 53) - 1] {
                    let report = run_held(held.clone(), offset);
                    assert_eq!(report.rounds, 2);
                }
                let data = source.root.join("reconciled-fixture/part.parquet");
                assert_eq!(source_descriptor_count::<8>(&data), 1);
                assert!(
                    metadata_host
                        .workbench
                        .release_session_reference(
                            &metadata_session,
                            prisena_core::SessionReferenceKind::File
                        )
                        .unwrap()
                );
                drop(held);
                wait_source_closed(&data);
            }
        }
    }
}
#[test]
fn actual_nonempty_field_metadata_refuses_the_strict_source_fixture_before_seed() {
    let source = Source::new();
    let root = table(&source, 1, false, false, true);
    let (adapter, inbox) = create_strict_fixture_probe(
        Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
        &root,
    );
    let hosted = HostedPlugin::start_with_adapter("delta", move |_| adapter);
    let terminal = open_table(&hosted, &root, "metadata-refusal", b"{}").unwrap_err();
    assert_eq!(state(&terminal), JobState::Failed);
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("fixtureNoStrictClosure")
    );
    assert!(
        inbox.take().is_err(),
        "no fake seed or source capability on metadata refusal"
    );
    assert_eq!(source_descriptor_count::<8>(&root.join("part.parquet")), 0);
}

// Exact existing bounded FD probe copied locally; no production visibility change.
fn source_descriptor_count<const N: usize>(root: &Path) -> usize {
    use std::os::unix::ffi::OsStrExt;
    let mut descriptors = [libc::proc_fdinfo {
        proc_fd: -1,
        proc_fdtype: 0,
    }; 1024];
    let capacity = std::mem::size_of_val(&descriptors);
    let bytes = unsafe {
        libc::proc_pidinfo(
            std::process::id() as i32,
            libc::PROC_PIDLISTFDS,
            0,
            descriptors.as_mut_ptr().cast(),
            capacity as i32,
        )
    };
    assert!(
        bytes > 0 && (bytes as usize) < capacity,
        "complete process FD inventory"
    );
    let mut matched = [-1_i32; N];
    let mut count = 0;
    let root = root.as_os_str().as_bytes();
    for descriptor in descriptors
        .iter()
        .take(bytes as usize / size_of::<libc::proc_fdinfo>())
    {
        if descriptor.proc_fdtype != libc::PROX_FDTYPE_VNODE as u32 {
            continue;
        }
        let mut path = [0_i8; libc::MAXPATHLEN as usize];
        if unsafe { libc::fcntl(descriptor.proc_fd, libc::F_GETPATH, path.as_mut_ptr()) } != 0 {
            continue;
        }
        let path = unsafe { std::ffi::CStr::from_ptr(path.as_ptr()) }.to_bytes();
        if path == root || path.starts_with(root) && path.get(root.len()) == Some(&b'/') {
            assert!(count < matched.len(), "native closure inventory ceiling");
            assert!(
                !matched[..count].contains(&descriptor.proc_fd),
                "descriptor inventory is unique"
            );
            matched[count] = descriptor.proc_fd;
            count += 1;
        }
    }
    count
}
fn wait_source_closed(path: &Path) {
    let end = Instant::now() + Duration::from_secs(10);
    while source_descriptor_count::<8>(path) != 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        source_descriptor_count::<8>(path),
        0,
        "last actual owner releases source FD"
    );
}

#[path = "reconciled_release_tests.rs"]
mod released_source_tests;

#[path = "reconciled_unwind_tests.rs"]
mod unwind_payment_tests;

#[path = "reconciled_constructor_tests.rs"]
mod constructor_prerequisite_tests;

#[path = "held_range_tests.rs"]
mod held_range_tests;
