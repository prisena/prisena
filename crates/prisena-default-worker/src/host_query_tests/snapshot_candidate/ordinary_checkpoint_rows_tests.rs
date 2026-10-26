//! Genuine checkpoint bodies + contiguous tail, same original ordinary wrapper.
//! Writer fixtures precede Open; every row oracle is the actual Parquet data,
//! not checkpoint/Add Stats or fabricated JSON rows. All source-only/UNRUN.
use super::*;
use crate::host_query_tests::delta_documents::checkpoint_fixtures::checkpoint_bytes;
use datafusion::parquet::basic::Compression;
use prisena_model::document::{Block, OpenDocumentResultV1, Value as DocumentValue};

#[derive(Clone, Copy, Debug)]
enum Base {
    Classic,
    Multipart,
    JsonSidecar,
    ParquetSidecar,
    UuidInline,
    ClassicV2,
}
struct CheckpointFixture {
    root: std::path::PathBuf,
    required: Vec<std::path::PathBuf>,
    selected: Vec<usize>,
    version: u64,
}
fn ndjson(actions: &[serde_json::Value]) -> Vec<u8> {
    actions
        .iter()
        .map(|action| action.to_string() + "\n")
        .collect::<String>()
        .into_bytes()
}
fn prepare(source: &Source, kind: Base, tail: bool, empty: bool) -> CheckpointFixture {
    let root = multi_fixture(source);
    let original = root.join("_delta_log/00000000000000000000.json");
    let all = serde_json::Deserializer::from_slice(&std::fs::read(&original).unwrap())
        .into_iter::<serde_json::Value>()
        .map(Result::unwrap)
        .collect::<Vec<_>>();
    std::fs::remove_file(original).unwrap();
    let v2 = !matches!(kind, Base::Classic | Base::Multipart);
    let protocol = if v2 {
        json!({"protocol":{"minReaderVersion":3,"minWriterVersion":7,"readerFeatures":["v2Checkpoint"],"writerFeatures":["v2Checkpoint","domainMetadata"]}})
    } else {
        all[0].clone()
    };
    let mut metadata = all[1].clone();
    metadata["metaData"]["name"] = json!("original checkpoint metadata");
    if v2 {
        metadata["metaData"]["configuration"]["delta.checkpointPolicy"] = json!("v2");
    }
    let mut add0 = all[2].clone();
    add0["add"].as_object_mut().unwrap().remove("tags");
    let mut add1 = all[3].clone();
    add1["add"]["tags"] = json!({});
    let adds = if empty { Vec::new() } else { vec![add0, add1] };
    let mut base = vec![protocol, metadata.clone()];
    base.extend(adds.clone());
    let mut required = Vec::new();
    let classic = "_delta_log/00000000000000000008.checkpoint.parquet";
    let first = "_delta_log/00000000000000000008.checkpoint.0000000001.0000000002.parquet";
    let second = "_delta_log/00000000000000000008.checkpoint.0000000002.0000000002.parquet";
    let json_root =
        "_delta_log/00000000000000000008.checkpoint.11111111-2222-4333-8444-555555555555.json";
    let parquet_root =
        "_delta_log/00000000000000000008.checkpoint.11111111-2222-4333-8444-555555555555.parquet";
    match kind {
        Base::Classic => {
            std::fs::write(
                root.join(classic),
                checkpoint_bytes(&base, Compression::UNCOMPRESSED),
            )
            .unwrap();
            required.push(root.join(classic));
        }
        Base::Multipart => {
            std::fs::write(
                root.join(first),
                checkpoint_bytes(&base[..2], Compression::UNCOMPRESSED),
            )
            .unwrap();
            std::fs::write(
                root.join(second),
                checkpoint_bytes(&base[2..], Compression::UNCOMPRESSED),
            )
            .unwrap();
            required.extend([root.join(first), root.join(second)]);
        }
        Base::UuidInline => {
            base.push(json!({"checkpointMetadata":{"version":8}}));
            std::fs::write(
                root.join(parquet_root),
                checkpoint_bytes(&base, Compression::UNCOMPRESSED),
            )
            .unwrap();
            required.push(root.join(parquet_root));
        }
        Base::JsonSidecar | Base::ParquetSidecar | Base::ClassicV2 => {
            std::fs::create_dir(root.join("_delta_log/_sidecars")).unwrap();
            let sidecar = "_delta_log/_sidecars/real-state.parquet";
            let bytes = checkpoint_bytes(&adds, Compression::UNCOMPRESSED);
            std::fs::write(root.join(sidecar), &bytes).unwrap();
            let mut manifest = base[..2].to_vec();
            manifest.push(json!({"checkpointMetadata":{"version":8}}));
            manifest.push(json!({"sidecar":{"path":"real-state.parquet","sizeInBytes":bytes.len(),"modificationTime":0}}));
            let relative = if matches!(kind, Base::JsonSidecar) {
                json_root
            } else if matches!(kind, Base::ClassicV2) {
                classic
            } else {
                parquet_root
            };
            std::fs::write(
                root.join(relative),
                if matches!(kind, Base::JsonSidecar) {
                    ndjson(&manifest)
                } else {
                    checkpoint_bytes(&manifest, Compression::UNCOMPRESSED)
                },
            )
            .unwrap();
            required.extend([root.join(relative), root.join(sidecar)]);
        }
    }
    let mut selected = if empty { Vec::new() } else { vec![0, 1] };
    if tail {
        let mut add = all[4].clone();
        add["add"]["tags"] = json!({"tail":null});
        metadata["metaData"]["name"] = json!("real current metadata after checkpoint");
        let path = root.join("_delta_log/00000000000000000009.json");
        let mut actions = vec![metadata];
        if !empty {
            actions.push(json!({"remove":{"path":CASES[0].encoded,"dataChange":true}}));
            actions.push(add);
            selected = vec![1, 2];
        }
        std::fs::write(&path, ndjson(&actions)).unwrap();
        required.push(path);
    }
    for &index in &selected {
        required.push(root.join(CASES[index].name));
    }
    CheckpointFixture {
        root,
        required,
        selected,
        version: if tail { 9 } else { 8 },
    }
}
fn check_open(
    hosted: &HostedPlugin,
    fixture: &CheckpointFixture,
    id: &str,
) -> (String, OpenDocumentResultV1) {
    let (session, raw) = open_table(hosted, &fixture.root, id, b"{}").unwrap();
    let doc: OpenDocumentResultV1 = serde_json::from_slice(&raw).unwrap();
    doc.validate().unwrap();
    let rows = doc.document.pages[0]
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::KeyValues { rows, .. } => Some(rows),
            _ => None,
        })
        .flatten()
        .collect::<Vec<_>>();
    assert_eq!(
        rows.iter()
            .find(|row| row.label == "Selected version")
            .unwrap()
            .value,
        DocumentValue::count(fixture.version)
    );
    assert_eq!(
        rows.iter()
            .find(|row| row.label == "Checkpoint version")
            .unwrap()
            .value,
        DocumentValue::count(8)
    );
    assert_eq!(
        rows.iter()
            .find(|row| row.label == "Active files")
            .unwrap()
            .value,
        DocumentValue::count(fixture.selected.len() as u64)
    );
    (session, doc)
}
fn check_values(hosted: &HostedPlugin, session: &str, selected: &[usize]) {
    let claimed = claim_ordinary_query_with_settings(
        hosted,
        ordinary_query_probe::FUNCTION,
        session,
        "SELECT COUNT(*) AS n, SUM(value) AS total FROM data",
        OrdinarySettings::Defaults,
    );
    let (_, _, batches) = decode_frame(&claimed.frame);
    assert_eq!(rows(&batches), 1);
    let batch = &batches[0];
    assert_eq!(
        batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .value(0),
        selected.iter().map(|&i| CASES[i].rows as i64).sum::<i64>()
    );
    let sum = batch
        .column(1)
        .as_any()
        .downcast_ref::<Int64Array>()
        .unwrap();
    if selected.is_empty() {
        use datafusion::arrow::array::Array;
        assert!(sum.is_null(0));
    } else {
        assert_eq!(
            sum.value(0),
            selected
                .iter()
                .map(|&i| expected_sum(&CASES[i]))
                .sum::<i64>()
        );
    }
}
fn release(hosted: &HostedPlugin, session: &str, fixture: &CheckpointFixture) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    for path in &fixture.required {
        wait_source_closed(path);
    }
}
#[test]
fn genuine_classic_multipart_v2_sidecars_and_inline_seed_real_base_and_tail_rows() {
    if !exact_child(
        concat!(
            module_path!(),
            "::genuine_classic_multipart_v2_sidecars_and_inline_seed_real_base_and_tail_rows"
        ),
        "PRISENA_DELTA_CHECKPOINT_ROWS_CHILD",
    ) {
        return;
    }
    for kind in [
        Base::Classic,
        Base::Multipart,
        Base::JsonSidecar,
        Base::ParquetSidecar,
        Base::UuidInline,
        Base::ClassicV2,
    ] {
        for tail in [false, true] {
            let source = Source::new();
            let fixture = prepare(&source, kind, tail, false);
            let (hosted, jobs) = multi_host(&fixture.root);
            let (session, doc) = check_open(&hosted, &fixture, "checkpoint-actual-rows");
            assert!(serde_json::to_string(&doc).unwrap().contains(if tail {
                "real current metadata after checkpoint"
            } else {
                "original checkpoint metadata"
            }));
            check_values(&hosted, &session, &fixture.selected);
            check_values(&hosted, &session, &fixture.selected);
            let window = claim_ordinary_query_with_settings(
                &hosted,
                ordinary_query_probe::FUNCTION,
                &session,
                "SELECT value FROM data ORDER BY value LIMIT 11 OFFSET 35",
                OrdinarySettings::Defaults,
            );
            let (_, _, batches) = decode_frame(&window.frame);
            let actual = batches
                .iter()
                .flat_map(|batch| {
                    batch
                        .column(0)
                        .as_any()
                        .downcast_ref::<Int64Array>()
                        .unwrap()
                        .values()
                        .iter()
                        .copied()
                })
                .collect::<Vec<_>>();
            let mut expected = fixture
                .selected
                .iter()
                .flat_map(|&i| CASES[i].first..CASES[i].first + CASES[i].rows as i64)
                .collect::<Vec<_>>();
            expected.sort_unstable();
            assert_eq!(
                actual,
                expected.into_iter().skip(35).take(11).collect::<Vec<_>>()
            );
            drop(batches);
            drop(window);
            assert_jobs_released(&jobs);
            release(&hosted, &session, &fixture);
            assert!(hosted.connection.is_live());
        }
    }
}
#[test]
fn genuine_checkpoint_empty_seed_at_nonzero_version_does_not_manufacture_file_or_row() {
    if !exact_child(
        concat!(
            module_path!(),
            "::genuine_checkpoint_empty_seed_at_nonzero_version_does_not_manufacture_file_or_row"
        ),
        "PRISENA_DELTA_CHECKPOINT_EMPTY_CHILD",
    ) {
        return;
    }
    for tail in [false, true] {
        let source = Source::new();
        let fixture = prepare(&source, Base::Classic, tail, true);
        let (hosted, jobs) = multi_host(&fixture.root);
        let (session, _) = check_open(&hosted, &fixture, "empty-checkpoint-rows");
        check_values(&hosted, &session, &[]);
        let claimed = claim_ordinary_query_with_settings(
            &hosted,
            ordinary_query_probe::FUNCTION,
            &session,
            "SELECT value FROM data LIMIT 1",
            OrdinarySettings::Defaults,
        );
        let (_, schema, batches) = decode_frame(&claimed.frame);
        assert_eq!(schema.fields().len(), 1);
        assert_eq!(rows(&batches), 0);
        drop(batches);
        drop(claimed);
        assert_jobs_released(&jobs);
        release(&hosted, &session, &fixture);
        assert!(hosted.connection.is_live());
    }
}
#[test]
fn every_required_checkpoint_part_sidecar_tail_and_data_change_stays_stale_until_new_open() {
    if !exact_child(
        concat!(
            module_path!(),
            "::every_required_checkpoint_part_sidecar_tail_and_data_change_stays_stale_until_new_open"
        ),
        "PRISENA_DELTA_CHECKPOINT_REQUIRED_CHILD",
    ) {
        return;
    }
    for kind in [Base::Multipart, Base::JsonSidecar, Base::ParquetSidecar] {
        let probe_source = Source::new();
        let probe = prepare(&probe_source, kind, true, false);
        let count = probe.required.len();
        for changed in 0..count {
            let source = Source::new();
            let fixture = prepare(&source, kind, true, false);
            let (hosted, jobs) = multi_host(&fixture.root);
            let (session, before_doc) = check_open(&hosted, &fixture, "checkpoint-required");
            check_values(&hosted, &session, &fixture.selected);
            let path = &fixture.required[changed];
            let original = std::fs::read(path).unwrap();
            let modified = std::fs::metadata(path).unwrap().modified().unwrap();
            OpenOptions::new()
                .append(true)
                .open(path)
                .unwrap()
                .write_all(&[0])
                .unwrap();
            for round in 0..2 {
                let job = submit_ordinary_query_with_settings(
                    &hosted,
                    ordinary_query_probe::FUNCTION,
                    &session,
                    "SELECT COUNT(*) FROM data",
                    OrdinarySettings::Defaults,
                );
                let terminal = hosted.wait_terminal(&job);
                assert_eq!(
                    state(&terminal),
                    JobState::Failed,
                    "{kind:?}/{changed}: {terminal:?}"
                );
                assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
                assert!(terminal.result.is_none());
                if round == 0 {
                    std::fs::write(path, &original).unwrap();
                    std::fs::File::options()
                        .write(true)
                        .open(path)
                        .unwrap()
                        .set_times(
                            std::fs::FileTimes::new()
                                .set_modified(modified + Duration::from_secs(1)),
                        )
                        .unwrap();
                }
            }
            assert_jobs_released(&jobs);
            release(&hosted, &session, &fixture);
            let (session, after_doc) = check_open(&hosted, &fixture, "checkpoint-required-reopen");
            assert_ne!(
                before_doc.overview.source_revision,
                after_doc.overview.source_revision
            );
            check_values(&hosted, &session, &fixture.selected);
            assert_jobs_released(&jobs);
            release(&hosted, &session, &fixture);
        }
    }
}

#[test]
fn missing_required_checkpoint_part_sidecar_or_contiguous_tail_cannot_fall_back() {
    if !exact_child(
        concat!(
            module_path!(),
            "::missing_required_checkpoint_part_sidecar_or_contiguous_tail_cannot_fall_back"
        ),
        "PRISENA_DELTA_CHECKPOINT_MISSING_CHILD",
    ) {
        return;
    }
    for kind in [Base::Multipart, Base::JsonSidecar, Base::ParquetSidecar] {
        let source = Source::new();
        let probe = prepare(&source, kind, true, false);
        for index in 0..probe.required.len() {
            let source = Source::new();
            let mut fixture = prepare(&source, kind, true, false);
            // A higher genuine commit makes a missing v9 an internal gap. The
            // native Open API deliberately selects latest; no private version
            // request or invented v0 is used to force the oracle.
            let last = fixture.root.join("_delta_log/00000000000000000010.json");
            std::fs::write(&last, ndjson(&[json!({"commitInfo":{"timestamp":10}})])).unwrap();
            fixture.required.push(last);
            fixture.version = 10;
            let missing = &fixture.required[index];
            let original = std::fs::read(missing).unwrap();
            std::fs::remove_file(missing).unwrap();
            let (hosted, jobs) = multi_host(&fixture.root);
            let failure = open_table(&hosted, &fixture.root, "missing-required-checkpoint", b"{}")
                .unwrap_err();
            assert_eq!(
                state(&failure),
                JobState::Failed,
                "{kind:?}/{index}: {failure:?}"
            );
            assert!(failure.result.is_none());
            for path in &fixture.required {
                wait_source_closed(path);
            }
            std::fs::write(missing, original).unwrap();
            let (session, _) = check_open(&hosted, &fixture, "restored-required-checkpoint");
            check_values(&hosted, &session, &fixture.selected);
            assert_jobs_released(&jobs);
            release(&hosted, &session, &fixture);
        }
    }
}

#[test]
fn genuine_checkpoint_base_and_tail_c_are_prepaid_at_exact_q_and_refuse_q_minus_one() {
    if !exact_child(
        concat!(
            module_path!(),
            "::genuine_checkpoint_base_and_tail_c_are_prepaid_at_exact_q_and_refuse_q_minus_one"
        ),
        "PRISENA_DELTA_CHECKPOINT_C_CHILD",
    ) {
        return;
    }
    prisena_plugin_delta::logical_component_fixture::prepare_fixed_constructor_bootstrap();
    for kind in [
        Base::Classic,
        Base::Multipart,
        Base::JsonSidecar,
        Base::ParquetSidecar,
    ] {
        for tail in [false, true] {
            let source = Source::new();
            let fixture = prepare(&source, kind, tail, false);
            let (adapter, inbox) = create_strict_fixture_probe(
                Arc::new(prisena_plugin_sdk::session_admission::SessionAdmission::default()),
                &fixture.root,
            );
            let hosted = HostedPlugin::start_with_adapter("delta", move |_| adapter);
            let (session, _) = open_table(
                &hosted,
                &fixture.root,
                "checkpoint-exact-constructor-q",
                b"{}",
            )
            .unwrap();
            let held = inbox.take().unwrap();
            constructor_prerequisite_tests::assert_current_job_constructor_q_for_held(&held);
            assert!(
                hosted
                    .workbench
                    .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
                    .unwrap()
            );
            drop(held);
            for path in &fixture.required {
                wait_source_closed(path);
            }
            assert!(hosted.connection.is_live());
        }
    }
}
