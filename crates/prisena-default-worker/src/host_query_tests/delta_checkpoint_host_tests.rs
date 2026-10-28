//! Cross-layer checkpoint source admission, retained metadata and ownership.
//! Semantic edge cases stay in the leaf; these cases exercise the real
//! compiled adapter/runtime/Host and the exact captured members it publishes.

use datafusion::parquet::basic::Compression;
use prisena_model::document::{BYTE_WINDOW_BYTES, DocumentBytesWindowV1};

use super::checkpoint_fixtures::*;
use super::*;

fn open(source: &Source, hosted: &HostedPlugin, id: &str) -> (String, OpenDocumentResultV1) {
    let (session, bytes) = open_table(hosted, &source.root, id, b"{}").unwrap();
    let result: OpenDocumentResultV1 = serde_json::from_slice(&bytes).unwrap();
    result.validate().unwrap();
    (session, result)
}
fn release(hosted: &HostedPlugin, session: &str) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    assert!(
        hosted
            .workbench
            .project_retained(
                "delta.checkpoint.v1",
                session,
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap()
            )
            .is_err()
    );
}
fn request(hosted: &HostedPlugin, session: &str, operation: &str, own: Json) -> Json {
    hosted.project(operation, session, &serde_json::to_vec(&own).unwrap())
}
fn exact_string(value: &Json, expected: &str) -> bool {
    match value {
        Json::String(s) => s == expected,
        Json::Array(values) => values.iter().any(|v| exact_string(v, expected)),
        Json::Object(values) => values.values().any(|v| exact_string(v, expected)),
        _ => false,
    }
}
fn failure(source: &Source, hosted: &HostedPlugin, id: &str, expected: &str) {
    let failed = open_table(hosted, &source.root, id, b"{}").unwrap_err();
    assert_eq!(state(&failed), JobState::Failed, "{failed:?}");
    assert_eq!(
        failure_code(&failed).as_deref(),
        Some(expected),
        "{failed:?}"
    );
    assert!(failed.result.is_none());
}
fn json_root(source: &Source) -> Vec<Json> {
    std::fs::read_to_string(source.root.join(JSON_ROOT))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}
fn replace_sidecar(source: &Source, bytes: Vec<u8>) {
    let mut root = json_root(source);
    let declaration = root
        .iter_mut()
        .find(|v| v.get("sidecar").is_some())
        .unwrap();
    declaration["sidecar"]["sizeInBytes"] = json!(bytes.len());
    std::fs::write(source.root.join(JSON_ROOT), ndjson(&root)).unwrap();
    std::fs::write(source.root.join(SIDECAR), bytes).unwrap();
}
fn byte_window(
    hosted: &HostedPlugin,
    session: &str,
    member: u32,
    window: u64,
) -> DocumentBytesWindowV1 {
    let result: DocumentBytesWindowV1 = serde_json::from_value(request(
        hosted,
        session,
        "delta.bytes.v1",
        json!({"request":{"subject":"checkpoint","member":member},"window":window}),
    ))
    .unwrap();
    result.validate().unwrap();
    result
}
fn assert_captured_bytes(hosted: &HostedPlugin, session: &str, member: u32, source: &[u8]) {
    for (window, bytes) in source.chunks(BYTE_WINDOW_BYTES as usize).enumerate() {
        assert_eq!(
            byte_window(hosted, session, member, window as u64),
            DocumentBytesWindowV1::new(window as u64, source.len() as u64, bytes)
        );
    }
}
fn code_windows(
    hosted: &HostedPlugin,
    session: &str,
    operation: &str,
    mut own: Json,
    length: usize,
) -> String {
    let mut text = String::new();
    while text.len() < length {
        own["offset"] = json!(text.len());
        let page = projected(hosted, session, operation, own.clone());
        let code = page
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Code { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .unwrap();
        assert!(!code.is_empty() && code.len() <= 16 * 1024);
        text.push_str(code);
    }
    assert_eq!(text.len(), length);
    text
}

#[test]
fn delta_checkpoint_host_accepts_actual_classic_multipart_and_all_v2_topologies() {
    let hosted = HostedPlugin::start("delta");
    for (ordinal, topology) in [
        Topology::Classic,
        Topology::Multipart,
        Topology::JsonSidecar,
        Topology::ParquetSidecar,
        Topology::UuidInline,
        Topology::ClassicV2,
    ]
    .into_iter()
    .enumerate()
    {
        for tail in [false, true] {
            let source = source(topology, tail);
            let (session, result) = open(&source, &hosted, &format!("topology-{ordinal}-{tail}"));
            let landing = &result.document.pages[0];
            assert_eq!(
                linked_figure(landing, "Version"),
                if tail { "9" } else { "8" }
            );
            assert_eq!(value(landing, "Checkpoint version"), &Value::count(8));
            assert_eq!(
                linked_figure(landing, "Data files"),
                if tail { "2" } else { "1" }
            );
            assert_eq!(
                value(landing, "JSON commits"),
                &Value::count(u64::from(tail))
            );
            let history = projected(&hosted, &session, "delta.history.v1", json!({}));
            // The History page opens with its picture; its listing follows.
            let Some(Block::Table { rows, total, .. }) = history
                .blocks
                .iter()
                .find(|block| matches!(block, Block::Table { .. }))
            else {
                panic!("history lists its commits")
            };
            assert_eq!(*total, Some(usize::from(tail) as u64));
            assert_eq!(rows.len(), usize::from(tail));
            if tail {
                assert_eq!(rows[0][1], Value::count(9));
            }
            projected(&hosted, &session, "delta.checkpoint.v1", json!({}));
            projected(
                &hosted,
                &session,
                "delta.checkpoint.v1",
                json!({"member":0}),
            );
            let transactions = request(
                &hosted,
                &session,
                "delta.state.v1",
                json!({"section":"transactions"}),
            );
            assert!(
                exact_string(&transactions, if tail { "-2" } else { "-1" }),
                "{transactions}"
            );
            let domain = request(
                &hosted,
                &session,
                "delta.value.v1",
                json!({"subject":"domainConfiguration","entry":0}),
            );
            assert!(
                exact_string(
                    &domain,
                    if tail {
                        "{\"phase\":\"removed\"}"
                    } else {
                        "{\"phase\":\"base\"}"
                    }
                ),
                "{domain}"
            );
            assert!(result.overview.query_tables.is_empty());
            assert_eq!(hosted.live_reads, ["delta.physical", "delta.preview"]);
            assert!(hosted.describes_function("delta.preview"));
            assert_eq!(
                hosted.describes_function("delta.query"),
                cfg!(feature = "query")
            );
            release(&hosted, &session);
        }
    }
}

#[test]
fn delta_checkpoint_host_retains_real_member_bytes_state_and_long_value_provenance() {
    let source = source(Topology::JsonSidecar, true);
    let hosted = HostedPlugin::start("delta");
    let (session, open) = open(&source, &hosted, "checkpoint-document");
    let root = std::fs::read(source.root.join(JSON_ROOT)).unwrap();
    let sidecar = std::fs::read(source.root.join(SIDECAR)).unwrap();
    assert!(sidecar.len() > BYTE_WINDOW_BYTES as usize);
    assert_eq!(
        value(&open.document.pages[0], "Checkpoint action records"),
        &Value::count(8)
    );
    assert_eq!(
        value(&open.document.pages[0], "Checkpoint members"),
        &Value::count(2)
    );
    assert_eq!(
        value(&open.document.pages[0], "Captured checkpoint bytes"),
        &Value::bytes((root.len() + sidecar.len()) as u64)
    );
    assert_captured_bytes(&hosted, &session, 0, &root);
    assert_captured_bytes(&hosted, &session, 1, &sidecar);
    let unread = request(
        &hosted,
        &session,
        "delta.value.v1",
        json!({"subject":"unprojectedField","member":1,"entry":0}),
    );
    assert!(
        exact_string(&unread, "add.stats_parsed.numRecords"),
        "{unread}"
    );
    assert_eq!(
        code_windows(
            &hosted,
            &session,
            "delta.checkpoint.v1",
            json!({"member":0,"json":true}),
            root.len()
        )
        .as_bytes(),
        root
    );
    let long_tag = LONG_TAG_FRAGMENT.repeat(1200);
    assert_eq!(
        code_windows(
            &hosted,
            &session,
            "delta.value.v1",
            json!({"subject":"fileTag","file":0,"entry":0}),
            long_tag.len()
        ),
        long_tag
    );
    for (operation, own) in [
        ("delta.schema.v1", json!({})),
        ("delta.history.v1", json!({})),
        ("delta.files.v1", json!({})),
        ("delta.files.v1", json!({"file":0})),
        ("delta.files.v1", json!({"file":1})),
        ("delta.metadata.v1", json!({})),
        ("delta.checkpoint.v1", json!({})),
        ("delta.checkpoint.v1", json!({"member":0})),
        ("delta.checkpoint.v1", json!({"member":0,"json":true})),
        ("delta.checkpoint.v1", json!({"member":1})),
        ("delta.state.v1", json!({"section":"tombstones"})),
        ("delta.state.v1", json!({"section":"tombstones","entry":0})),
        ("delta.state.v1", json!({"section":"transactions"})),
        ("delta.state.v1", json!({"section":"domains"})),
        ("delta.state.v1", json!({"section":"domains","entry":0})),
        (
            "delta.value.v1",
            json!({"subject":"transactionAppId","entry":0}),
        ),
        (
            "delta.value.v1",
            json!({"subject":"domainConfiguration","entry":0}),
        ),
        (
            "delta.value.v1",
            json!({"subject":"fileTag","file":0,"entry":0}),
        ),
        ("delta.raw.v1", json!({"section":"log","version":9})),
        ("delta.raw.v1", json!({"section":"stats","file":0})),
    ] {
        projected(&hosted, &session, operation, own);
    }
    let base = projected(&hosted, &session, "delta.files.v1", json!({"file":0}));
    assert!(matches!(
        value(&base, "Added version"),
        Value::Absent { .. }
    ));
    let tail = projected(&hosted, &session, "delta.files.v1", json!({"file":1}));
    assert_eq!(value(&tail, "Added version"), &Value::count(9));
    let original = request(
        &hosted,
        &session,
        "delta.checkpoint.v1",
        json!({"member":0,"json":true}),
    );
    assert!(
        serde_json::to_string(&original)
            .unwrap()
            .contains("checkpointMetadata")
    );
    for (operation, own) in [
        ("delta.checkpoint.v1", json!({"member":1,"json":true})),
        ("delta.checkpoint.v1", json!({"member":2})),
        (
            "delta.bytes.v1",
            json!({"request":{"subject":"checkpoint","member":1},"window":999}),
        ),
        (
            "delta.value.v1",
            json!({"subject":"transactionAppId","entry":99}),
        ),
        ("delta.state.v1", json!({"section":"domains","entry":99})),
        ("delta.raw.v1", json!({"section":"log","version":8})),
    ] {
        let error = hosted
            .workbench
            .project_retained(
                operation,
                &session,
                PrivateFormatPayload::new(serde_json::to_vec(&own).unwrap()).unwrap(),
            )
            .unwrap_err();
        assert_eq!(error.operation_failure.unwrap().code, "invalidWindow");
    }
}

fn retained_requests() -> Vec<(&'static str, Json)> {
    vec![
        ("delta.schema.v1", json!({})),
        ("delta.history.v1", json!({})),
        ("delta.files.v1", json!({"file":0})),
        ("delta.metadata.v1", json!({})),
        ("delta.checkpoint.v1", json!({"member":0,"json":true})),
        ("delta.checkpoint.v1", json!({"member":1})),
        (
            "delta.bytes.v1",
            json!({"request":{"subject":"checkpoint","member":1},"window":0}),
        ),
        ("delta.state.v1", json!({"section":"transactions"})),
        ("delta.state.v1", json!({"section":"domains"})),
        (
            "delta.value.v1",
            json!({"subject":"domainConfiguration","entry":0}),
        ),
        ("delta.raw.v1", json!({"section":"log","version":9})),
    ]
}

#[test]
fn delta_checkpoint_retained_views_survive_member_replacement_and_complete_source_removal() {
    let source = source(Topology::JsonSidecar, true);
    let hosted = HostedPlugin::start("delta");
    let (session, _) = open(&source, &hosted, "checkpoint-retained");
    let requests = retained_requests();
    let before = requests
        .iter()
        .map(|(op, own)| request(&hosted, &session, op, own.clone()))
        .collect::<Vec<_>>();
    std::fs::write(source.root.join(SIDECAR), b"replaced after publication").unwrap();
    std::fs::remove_dir_all(&source.root).unwrap();
    for ((operation, own), expected) in requests.into_iter().zip(before) {
        assert_eq!(request(&hosted, &session, operation, own), expected);
    }
    release(&hosted, &session);
}

#[test]
fn delta_checkpoint_revision_is_stable_and_binds_selected_sidecars_and_fresh_latest() {
    let source = source(Topology::JsonSidecar, true);
    let hosted = HostedPlugin::start("delta");
    let (first_session, first) = open(&source, &hosted, "checkpoint-revision-first");
    let (second_session, second) = open(&source, &hosted, "checkpoint-revision-second");
    assert_eq!(
        first.overview.source_revision,
        second.overview.source_revision
    );
    let mut root = json_root(&source);
    root[0]["checkpointMetadata"]["tags"]["changed"] = json!("actual root content");
    std::fs::write(source.root.join(JSON_ROOT), ndjson(&root)).unwrap();
    let (root_session, changed_root) = open(&source, &hosted, "checkpoint-revision-root");
    assert_ne!(
        first.overview.source_revision,
        changed_root.overview.source_revision
    );
    let extra = add(
        "region=east/part-base.parquet",
        std::fs::metadata(source.root.join("region=east/part-base.parquet"))
            .unwrap()
            .len() as usize,
        "east",
        2,
        1,
        2,
    );
    replace_sidecar(&source, checkpoint_bytes(&[extra], Compression::SNAPPY));
    let (side_session, changed_sidecar) = open(&source, &hosted, "checkpoint-revision-sidecar");
    assert_ne!(
        changed_root.overview.source_revision,
        changed_sidecar.overview.source_revision
    );
    std::fs::write(
        source.log(10),
        ndjson(&[
            json!({"remove":{"path":"region=east/part-base.parquet","dataChange":true}}),
            json!({"commitInfo":{"operation":"DELETE"}}),
        ]),
    )
    .unwrap();
    let (latest_session, latest) = open(&source, &hosted, "checkpoint-revision-latest");
    assert_eq!(linked_figure(&latest.document.pages[0], "Version"), "10");
    assert_eq!(linked_figure(&latest.document.pages[0], "Data files"), "1");
    assert_ne!(
        latest.overview.source_revision,
        changed_sidecar.overview.source_revision
    );
    let retained = projected(&hosted, &first_session, "delta.history.v1", json!({}));
    let Some(Block::Table { rows, .. }) = retained
        .blocks
        .iter()
        .find(|block| matches!(block, Block::Table { .. }))
    else {
        panic!()
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][1], Value::count(9));
    for session in [
        first_session,
        second_session,
        root_session,
        side_session,
        latest_session,
    ] {
        release(&hosted, &session);
    }
}

#[test]
fn delta_checkpoint_revision_excludes_discovery_hint_bytes_and_unread_data_payloads() {
    let source = source(Topology::JsonSidecar, true);
    let hosted = HostedPlugin::start("delta");
    let (first_session, first) = open(&source, &hosted, "checkpoint-no-hint");
    // The selected UUID base is already present in the complete log listing;
    // this stale classic hint cannot change its authority or revision.
    let hint = source.root.join("_delta_log/_last_checkpoint");
    std::fs::write(&hint, br#"{"version":8,"size":8}"#).unwrap();
    let (hint_session, with_hint) = open(&source, &hosted, "checkpoint-with-hint");
    assert_eq!(
        first.overview.source_revision,
        with_hint.overview.source_revision
    );
    std::fs::write(
        hint,
        br#"{"version":8,"size":999,"fixture":"discovery only"}"#,
    )
    .unwrap();
    for relative in [
        "region=east/part-base.parquet",
        "region=west/part-tail.parquet",
    ] {
        std::fs::remove_file(source.root.join(relative)).unwrap();
    }
    let (metadata_session, metadata_only) = open(&source, &hosted, "checkpoint-metadata-only");
    assert_eq!(
        first.overview.source_revision,
        metadata_only.overview.source_revision
    );
    assert_eq!(
        linked_figure(&metadata_only.document.pages[0], "Data files"),
        "2"
    );
    for session in [first_session, hint_session, metadata_session] {
        release(&hosted, &session);
    }
}

#[test]
fn delta_checkpoint_host_refuses_missing_parts_sidecars_tail_gaps_and_bad_members() {
    let hosted = HostedPlugin::start("delta");
    let multipart = source(Topology::Multipart, false);
    std::fs::remove_file(multipart.root.join(SECOND_PART)).unwrap();
    failure(&multipart, &hosted, "missing-part", "deltaInvalidMetadata");
    let missing = source(Topology::JsonSidecar, true);
    std::fs::remove_file(missing.root.join(SIDECAR)).unwrap();
    failure(&missing, &hosted, "missing-sidecar", "sourceTreeNotFound");
    let gap = source(Topology::JsonSidecar, true);
    std::fs::write(
        gap.log(10),
        ndjson(&[json!({"commitInfo":{"operation":"WRITE"}})]),
    )
    .unwrap();
    std::fs::remove_file(gap.root.join(TAIL)).unwrap();
    failure(&gap, &hosted, "missing-tail", "deltaInvalidMetadata");
    let malformed = source(Topology::JsonSidecar, true);
    replace_sidecar(&malformed, b"not Parquet metadata".to_vec());
    failure(
        &malformed,
        &hosted,
        "malformed-sidecar",
        "deltaInvalidMetadata",
    );
    let unsupported = source(Topology::JsonSidecar, true);
    let action = add("region=east/part-base.parquet", 1, "east", 2, 1, 2);
    replace_sidecar(
        &unsupported,
        checkpoint_bytes(&[action], Compression::GZIP(Default::default())),
    );
    failure(
        &unsupported,
        &hosted,
        "unsupported-sidecar-codec",
        "deltaUnsupported",
    );
    let valid = source(Topology::JsonSidecar, true);
    let (session, _) = open(&valid, &hosted, "retry-after-refusals");
    release(&hosted, &session);
}

#[test]
fn delta_checkpoint_host_enforces_source_member_bounds_and_confined_sidecar_authority() {
    let hosted = HostedPlugin::start("delta");
    let oversized = source(Topology::JsonSidecar, true);
    replace_sidecar(&oversized, vec![0; 1024 * 1024 + 1]);
    failure(
        &oversized,
        &hosted,
        "oversized-sidecar",
        "deltaBudgetExceeded",
    );
    let wrong_size = source(Topology::JsonSidecar, true);
    let mut root = json_root(&wrong_size);
    let declaration = root
        .iter_mut()
        .find(|v| v.get("sidecar").is_some())
        .unwrap();
    declaration["sidecar"]["sizeInBytes"] = json!(1);
    std::fs::write(wrong_size.root.join(JSON_ROOT), ndjson(&root)).unwrap();
    failure(
        &wrong_size,
        &hosted,
        "sidecar-size-mismatch",
        "sourceChanged",
    );
    let symlink = source(Topology::JsonSidecar, true);
    std::fs::remove_file(symlink.root.join(SIDECAR)).unwrap();
    std::os::unix::fs::symlink(
        symlink.root.join("region=east/part-base.parquet"),
        symlink.root.join(SIDECAR),
    )
    .unwrap();
    failure(&symlink, &hosted, "sidecar-symlink", "sourceChanged");
    for (ordinal, path) in [
        "../state.parquet",
        "/tmp/state.parquet",
        "file:///tmp/state.parquet",
        "%2e%2e/state.parquet",
    ]
    .into_iter()
    .enumerate()
    {
        let traversal = source(Topology::JsonSidecar, true);
        let mut root = json_root(&traversal);
        root.iter_mut()
            .find(|v| v.get("sidecar").is_some())
            .unwrap()["sidecar"]["path"] = json!(path);
        std::fs::write(traversal.root.join(JSON_ROOT), ndjson(&root)).unwrap();
        failure(
            &traversal,
            &hosted,
            &format!("sidecar-escape-{ordinal}"),
            "deltaInvalidMetadata",
        );
    }
}

#[test]
fn delta_checkpoint_host_admits_a_joint_recipe_beyond_the_old_json_member_ceiling() {
    let source = source(Topology::JsonSidecar, true);
    let hosted = HostedPlugin::start("delta");
    let mut root = json_root(&source);
    root.retain(|action| action.get("sidecar").is_none());
    for ordinal in 0..32 {
        let name = format!("state-{ordinal:02}.parquet");
        let bytes = checkpoint_bytes(
            &[add(
                &format!("region=east/part-{ordinal:02}.parquet"),
                1,
                "east",
                1,
                ordinal,
                ordinal,
            )],
            Compression::SNAPPY,
        );
        std::fs::write(source.root.join("_delta_log/_sidecars").join(&name), &bytes).unwrap();
        root.push(json!({"sidecar":{"path":name,"sizeInBytes":bytes.len(),"modificationTime":COMMIT_TIME+8000}}));
    }
    std::fs::write(source.root.join(JSON_ROOT), ndjson(&root)).unwrap();
    // 32 sidecars + root + 64 JSON commits + hint = 98 metadata members.
    // The prior JSON-only native admission ceiling was 65, below this valid
    // joint recipe; every declared Add remains metadata-only evidence.
    for version in 10..=72 {
        std::fs::write(
            source.log(version),
            ndjson(&[json!({"commitInfo":{"operation":"WRITE"}})]),
        )
        .unwrap();
    }
    std::fs::write(
        source.root.join("_delta_log/_last_checkpoint"),
        br#"{"version":8,"size":69}"#,
    )
    .unwrap();
    let (session, opened) = open(&source, &hosted, "joint-checkpoint-members");
    assert_eq!(linked_figure(&opened.document.pages[0], "Version"), "72");
    assert_eq!(
        value(&opened.document.pages[0], "Checkpoint members"),
        &Value::count(33)
    );
    assert_eq!(
        value(&opened.document.pages[0], "JSON commits"),
        &Value::count(64)
    );
    assert_eq!(linked_figure(&opened.document.pages[0], "Data files"), "33");
    release(&hosted, &session);
    root.push(json!({"sidecar":{"path":"one-too-many.parquet","sizeInBytes":1,"modificationTime":COMMIT_TIME}}));
    std::fs::write(source.root.join(JSON_ROOT), ndjson(&root)).unwrap();
    failure(
        &source,
        &hosted,
        "joint-sidecar-limit",
        "deltaBudgetExceeded",
    );
}

#[test]
fn delta_checkpoint_host_refuses_aggregate_captured_bytes_before_publishing_a_session() {
    let source = source(Topology::JsonSidecar, true);
    let hosted = HostedPlugin::start("delta");
    let mut root = json_root(&source);
    root.retain(|action| action.get("sidecar").is_none());
    let mut total = 0;
    for member in 0..9 {
        let name = format!("large-{member}.parquet");
        let actions = (0..16)
            .map(|row| {
                let mut action = add(
                    &format!("region=east/large-{member}-{row}.parquet"),
                    1,
                    "east",
                    1,
                    row,
                    row,
                );
                action["add"]["tags"] =
                    json!({"fixture.largeValue":format!("{member}-{row}-{}", "x".repeat(60_000))});
                action
            })
            .collect::<Vec<_>>();
        let bytes = checkpoint_bytes(&actions, Compression::UNCOMPRESSED);
        assert!(bytes.len() < 1024 * 1024);
        total += bytes.len();
        std::fs::write(source.root.join("_delta_log/_sidecars").join(&name), &bytes).unwrap();
        root.push(json!({"sidecar":{"path":name,"sizeInBytes":bytes.len(),"modificationTime":COMMIT_TIME}}));
    }
    assert!(total > 8 * 1024 * 1024);
    std::fs::write(source.root.join(JSON_ROOT), ndjson(&root)).unwrap();
    failure(
        &source,
        &hosted,
        "aggregate-checkpoint-bytes",
        "deltaBudgetExceeded",
    );
    // A bounded failure leaves the same real Worker callable for a retry.
    let valid = checkpoint_fixtures::source(Topology::JsonSidecar, true);
    let (session, _) = open(&valid, &hosted, "after-aggregate-refusal");
    release(&hosted, &session);
}

#[test]
#[ignore = "writes the reproducible canonical checkpoint fixture and creates a disposable native source"]
fn write_disposable_delta_checkpoint_fixture() {
    // recording() creates the canonical source only if absent; byte-compares
    // every expected file on subsequent runs and never overwrites a fixture.
    let canonical = recording();
    let mut source = source(Topology::JsonSidecar, true);
    eprintln!(
        "PRISENA_DELTA_CHECKPOINT_FIXTURE {}",
        json!({"canonicalRoot":canonical.root,"root":source.root,"checkpointVersion":8,"selectedVersion":9,"activeFiles":2,"jsonCommits":1,"checkpointRecords":8,"checkpointMembers":2,"tombstones":1,"transactionVersion":-2,"domainRemoved":true,"declaredPhysicalRecords":5,"dataPayloadsAdmitted":false})
    );
    source.cleanup = None;
}

#[test]
#[ignore = "needs a built delta-development Worker; exercises actual confined process supervision"]
fn delta_checkpoint_spawned_worker_captures_sidecars_retains_bytes_and_releases_owner() {
    let _serialized = super::super::spawned_worker::one_spawned_worker_at_a_time();
    let source = source(Topology::JsonSidecar, true);
    let hosted = HostedPlugin::spawn("delta");
    let (session, result) = open(&source, &hosted, "spawned-checkpoint");
    assert_eq!(linked_figure(&result.document.pages[0], "Version"), "9");
    let before = byte_window(&hosted, &session, 1, 0);
    std::fs::remove_dir_all(source.root.join("_delta_log")).unwrap();
    assert_eq!(byte_window(&hosted, &session, 1, 0), before);
    release(&hosted, &session);
    let valid = checkpoint_fixtures::source(Topology::ParquetSidecar, true);
    let (session, _) = open(&valid, &hosted, "spawned-after-release");
    release(&hosted, &session);
}
