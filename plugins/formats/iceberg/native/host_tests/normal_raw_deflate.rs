//! Parent-generated actual compressed OCFs. Cold child setup touches only file
//! metadata, never Apache writers/readers/default validators before normal Open.
use super::*;
use prisena_format_plugin_contract::WorkerOpenReadPolicyV1;
use prisena_format_plugin_host::FrozenHostJobPolicy;
use prisena_plugin_iceberg::capture_probe::{
    MetadataFixtureCodec as Codec, recode_metadata_decoded_limit_fixture, recode_metadata_fixture,
};
use std::os::unix::fs::MetadataExt;

const CHILD: &str = "PRISENA_ICB_NORMAL_DEFLATE_CHILD";
const INPUT: &str = "PRISENA_ICB_NORMAL_DEFLATE_ROOT";
const ENTRY: &str = concat!(module_path!(), "::cold_normal_open_child");
fn existing(root: PathBuf) -> CompleteSource {
    let root = root.canonicalize().unwrap();
    let members = ["selected.json", "list.avro", "manifest.avro"]
        .iter()
        .filter_map(|name| {
            std::fs::metadata(root.join("metadata").join(name))
                .ok()
                .map(|metadata| (metadata.dev(), metadata.ino()))
        })
        .collect();
    CompleteSource { root, members }
}
fn child(mode: &str, root: &std::path::Path) {
    let counts = if mode == "walk" {
        prisena_plugin_iceberg::capture_probe::metadata_fixture_record_counts(root).unwrap()
    } else {
        (0, 0)
    };
    let test = ENTRY.split_once("::").expect("crate and module").1;
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--ignored", "--nocapture"])
        .env_clear()
        .env(CHILD, mode)
        .env(INPUT, root)
        .env("PRISENA_ICB_NORMAL_EXPECT_LIST_ROWS", counts.0.to_string())
        .env(
            "PRISENA_ICB_NORMAL_EXPECT_MANIFEST_ROWS",
            counts.1.to_string(),
        )
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(45);
    let timeout = loop {
        if child.try_wait().unwrap().is_some() {
            break false;
        }
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            break true;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !timeout && output.status.success() && stdout.contains("test result: ok. 1 passed"),
        "cold normal {mode}: timeout={timeout}, stdout={stdout} stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
}
#[test]
#[ignore = "entry only; parent writes actual Null/Deflate/unsupported bytes first"]
fn cold_normal_open_child() {
    let Ok(mode) = std::env::var(CHILD) else {
        return;
    };
    let source = existing(PathBuf::from(std::env::var_os(INPUT).unwrap()));
    if mode == "session-cap" {
        one_session_cap_preserves_existing_normal_session(&source);
        return;
    }
    let hosted = HostedPlugin::start("iceberg");
    let (job, terminal) = submit(&hosted, &source, "cold-normal-codec");
    if mode != "walk" {
        assert_eq!(state(&terminal), JobState::Failed, "{terminal:?}");
        let code = failure_code(&terminal).unwrap();
        if mode != "refused" {
            assert_eq!(
                code,
                if mode == "source-limit" {
                    "tableInputMetadataLimit"
                } else if mode == "invalid-stream" {
                    "icebergInvalidMetadata"
                } else {
                    "icebergUnsupported"
                }
            );
        }
        assert!(
            terminal.result.is_none(),
            "unsupported codec/profile never falls back to JSON"
        );
        wait_no_descriptors(&source);
        return;
    }
    assert_eq!(state(&terminal), JobState::Succeeded, "{terminal:?}");
    let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let document: OpenDocumentResultV1 = serde_json::from_slice(&result.private_result).unwrap();
    document.validate().unwrap();
    assert!(
        document
            .overview
            .source_revision
            .starts_with("iceberg-captured-sha256:")
    );
    assert!(
        document.overview.query_tables.is_empty() && document.overview.query_columns.is_empty()
    );
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    let value = serde_json::to_value(&document).unwrap();
    assert!(
        value
            .to_string()
            .contains("Not captured; row-source coverage unknown")
    );
    for name in ["selected.json", "list.avro", "manifest.avro"] {
        std::fs::remove_file(source.root.join("metadata").join(name)).unwrap();
    }
    let expected_list: usize = std::env::var("PRISENA_ICB_NORMAL_EXPECT_LIST_ROWS")
        .unwrap()
        .parse()
        .unwrap();
    let expected_manifest: usize = std::env::var("PRISENA_ICB_NORMAL_EXPECT_MANIFEST_ROWS")
        .unwrap()
        .parse()
        .unwrap();
    let mut checked_list = false;
    let mut checked_entries = BTreeSet::new();
    let mut pending = Vec::new();
    operations(&value, &mut pending);
    let mut seen = BTreeSet::new();
    while let Some(operation) = pending.pop() {
        if !seen.insert((
            operation.function_id.clone(),
            serde_json::to_vec(&operation.request).unwrap(),
        )) {
            continue;
        }
        assert!(
            seen.len() <= 256,
            "finite fixture, not a production admission bound"
        );
        let value = hosted.document_operation(&session, &operation);
        let page: DocumentPageResultV1 = serde_json::from_value(value.clone()).unwrap();
        page.validate().unwrap();
        if page.page.id == "iceberg-complete-manifests"
            || page.page.id.starts_with("iceberg-complete-entries-")
        {
            let (rows, total) = page
                .page
                .blocks
                .iter()
                .find_map(|block| match block {
                    prisena_model::document::Block::Table { rows, total, .. } => {
                        Some((rows.len(), *total))
                    }
                    _ => None,
                })
                .unwrap();
            if page.page.id == "iceberg-complete-manifests" {
                assert_eq!(rows, expected_list);
                assert_eq!(total, Some(expected_list as u64));
                checked_list = true;
            } else {
                assert_eq!(rows, expected_manifest);
                assert_eq!(total, Some(expected_manifest as u64));
                checked_entries.insert(page.page.id.clone());
            }
        }
        operations(&value, &mut pending);
    }
    assert!(checked_list);
    assert_eq!(
        checked_entries.len(),
        expected_list,
        "each actual parent occurrence is kept"
    );
    assert!(seen.iter().any(|(name, _)| name == "iceberg.raw"));
    assert!(seen.iter().any(|(name, _)| name == "iceberg.schema"));
    assert!(seen.iter().any(|(name, request)| name == "iceberg.metadata"
        && String::from_utf8_lossy(request).contains("completeSection")));
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    wait_no_descriptors(&source);
}
#[test]
fn parent_generated_null_and_raw_deflate_pairs_use_cold_normal_factory_and_all_retained_pages() {
    for (list, manifest) in [
        (Codec::Null, Codec::Null),
        (Codec::RawDeflate, Codec::Null),
        (Codec::Null, Codec::RawDeflate),
        (Codec::RawDeflate, Codec::RawDeflate),
    ] {
        let source = CompleteSource::new();
        let facts = recode_metadata_fixture(&source.root, list, manifest).unwrap();
        assert!(facts.list_bytes <= 1024 * 1024 && facts.manifest_bytes <= 1024 * 1024);
        child("walk", &source.root);
    }
    for member in [
        prisena_plugin_iceberg::capture_probe::MetadataFixtureMember::ManifestList,
        prisena_plugin_iceberg::capture_probe::MetadataFixtureMember::Manifest,
    ] {
        let source = CompleteSource::new();
        prisena_plugin_iceberg::capture_probe::pad_metadata_fixture(
            &source.root,
            member,
            70 * 1024,
        )
        .unwrap();
        let facts =
            recode_metadata_fixture(&source.root, Codec::RawDeflate, Codec::RawDeflate).unwrap();
        assert!(facts.list_bytes.max(facts.manifest_bytes) > 64 * 1024);
        assert!(facts.list_bytes.max(facts.manifest_bytes) <= 1024 * 1024);
        child("walk", &source.root);
    }
}
#[test]
fn compiled_snappy_and_deflate_decoded_or_stored_limits_refuse_without_json_fallback() {
    for (list, manifest) in [(Codec::Snappy, Codec::Null), (Codec::Null, Codec::Snappy)] {
        let source = CompleteSource::new();
        recode_metadata_fixture(&source.root, list, manifest).unwrap();
        child("unsupported", &source.root);
    }
    for codec in [Codec::Null, Codec::RawDeflate] {
        for member in ["list.avro", "manifest.avro"] {
            for corrupt in [false, true] {
                let source = CompleteSource::new();
                recode_metadata_fixture(&source.root, codec, codec).unwrap();
                let path = source.root.join("metadata").join(member);
                if corrupt {
                    std::fs::write(path, b"corrupt captured OCF").unwrap();
                } else {
                    std::fs::remove_file(path).unwrap();
                }
                child("refused", &source.root);
            }
        }
    }
    let source = CompleteSource::new();
    let facts = recode_metadata_decoded_limit_fixture(&source.root).unwrap();
    assert!(
        facts.manifest_bytes < 1024 * 1024,
        "highly compressible valid Avro, beyond1MiB decoded envelope"
    );
    child("decoded-limit", &source.root);
    for member in [
        prisena_plugin_iceberg::capture_probe::MetadataFixtureMember::ManifestList,
        prisena_plugin_iceberg::capture_probe::MetadataFixtureMember::Manifest,
    ] {
        let source = CompleteSource::new();
        prisena_plugin_iceberg::capture_probe::pad_metadata_fixture(
            &source.root,
            member,
            1024 * 1024,
        )
        .unwrap();
        recode_metadata_fixture(&source.root, Codec::RawDeflate, Codec::RawDeflate).unwrap();
        child("source-limit", &source.root);
    }
}
fn submit_now(hosted: &HostedPlugin, source: &CompleteSource, request: &str) -> String {
    hosted
        .workbench
        .accept_local_source(
            "iceberg.open.v1",
            request,
            LocalSourceSelection::TableRootWithMetadata {
                root: &source.root,
                metadata: &source.selected(),
            },
        )
        .unwrap();
    hosted
        .workbench
        .submit_job(
            "iceberg.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: request.into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            HostedPlugin::policy(),
        )
        .unwrap()
}
#[test]
fn normal_body_real_host_cancel_and_each_changed_source_drain_under_both_codecs() {
    use prisena_plugin_iceberg::{IcebergOpenProbe, create_open_probe};
    for codec in [Codec::Null, Codec::RawDeflate] {
        let source = CompleteSource::new();
        recode_metadata_fixture(&source.root, codec, codec).unwrap();
        let admission = Arc::new(SessionAdmission::default());
        let probe = Arc::new(IcebergOpenProbe::default());
        let (ready, observed) = std::sync::mpsc::sync_channel(1);
        let (release, gate) = std::sync::mpsc::sync_channel(1);
        probe.before_next_final_verification(move |policy| {
            ready.send(policy).unwrap();
            gate.recv_timeout(Duration::from_secs(10)).unwrap();
            Ok(())
        });
        let actual_admission = admission.clone();
        let actual_probe = probe.clone();
        let hosted = HostedPlugin::start_with_adapter("iceberg", move |_| {
            create_open_probe(actual_admission, actual_probe)
        });
        let job = submit_now(&hosted, &source, "normal-body-real-codec-cancel");
        let policy = observed.recv_timeout(Duration::from_secs(10)).unwrap();
        hosted.workbench.cancel_job(&job).unwrap();
        release.send(()).unwrap();
        let terminal = hosted.wait_terminal(&job);
        assert_eq!(state(&terminal), JobState::Canceled, "{terminal:?}");
        assert!(terminal.result.is_none());
        wait_no_descriptors(&source);
        assert_eq!(
            admission.retained_headroom(policy).unwrap(),
            policy.process_retained_mib * 1024 * 1024
        );
        for name in ["selected.json", "list.avro", "manifest.avro"] {
            let source = CompleteSource::new();
            recode_metadata_fixture(&source.root, codec, codec).unwrap();
            let admission = Arc::new(SessionAdmission::default());
            let probe = Arc::new(IcebergOpenProbe::default());
            let path = source.root.join("metadata").join(name);
            let (send, observed) = std::sync::mpsc::sync_channel(1);
            probe.before_next_final_verification(move |policy| {
                use std::io::Write;
                std::fs::OpenOptions::new()
                    .append(true)
                    .open(path)
                    .unwrap()
                    .write_all(&[0])
                    .unwrap();
                send.send(policy).unwrap();
                Ok(())
            });
            let actual_admission = admission.clone();
            let actual_probe = probe.clone();
            let hosted = HostedPlugin::start_with_adapter("iceberg", move |_| {
                create_open_probe(actual_admission, actual_probe)
            });
            let (job, terminal) = submit(&hosted, &source, "normal-body-codec-source-change");
            let _ = job;
            let policy = observed.recv_timeout(Duration::from_secs(10)).unwrap();
            assert_eq!(state(&terminal), JobState::Failed, "{name}: {terminal:?}");
            assert_eq!(failure_code(&terminal).as_deref(), Some("sourceChanged"));
            assert!(terminal.result.is_none());
            wait_no_descriptors(&source);
            assert_eq!(
                admission.retained_headroom(policy).unwrap(),
                policy.process_retained_mib * 1024 * 1024
            );
        }
    }
}

#[test]
fn malformed_truncated_and_trailing_raw_deflate_refuse_in_cold_normal_open() {
    use prisena_plugin_iceberg::capture_probe::{
        MetadataDeflateFault as Fault, MetadataFixtureMember as Member,
        fault_metadata_deflate_fixture,
    };
    for member in [Member::ManifestList, Member::Manifest] {
        for fault in [Fault::Trailing, Fault::Truncated, Fault::ReservedBlockType] {
            let source = CompleteSource::new();
            fault_metadata_deflate_fixture(&source.root, member, fault).unwrap();
            child("invalid-stream", &source.root);
        }
    }
}

fn submit_with_policy(
    hosted: &HostedPlugin,
    source: &CompleteSource,
    request: &str,
    policy: FrozenHostJobPolicy,
) -> (String, JobSnapshot) {
    hosted
        .workbench
        .accept_local_source(
            "iceberg.open.v1",
            request,
            LocalSourceSelection::TableRootWithMetadata {
                root: &source.root,
                metadata: &source.selected(),
            },
        )
        .unwrap();
    let job = hosted
        .workbench
        .submit_job(
            "iceberg.open.v1",
            &FormatJobTarget::Opening {
                open_request_id: request.into(),
            },
            PrivateFormatPayload::new(b"{}".to_vec()).unwrap(),
            policy,
        )
        .unwrap();
    let terminal = hosted.wait_terminal(&job);
    (job, terminal)
}
fn one_session_cap_preserves_existing_normal_session(source: &CompleteSource) {
    let hosted = HostedPlugin::start("iceberg");
    let policy = || {
        FrozenHostJobPolicy::new(
            0,
            WorkerJobSettingsV1::default(),
            WorkerOpenReadPolicyV1 {
                process_sessions: 1,
                ..WorkerOpenReadPolicyV1::default()
            },
        )
        .unwrap()
    };
    let (job, first) = submit_with_policy(&hosted, source, "cold-first-codec-session", policy());
    assert_eq!(state(&first), JobState::Succeeded, "{first:?}");
    hosted.workbench.fetch_result(&job).unwrap().unwrap();
    let session = hosted
        .workbench
        .accept_decoded_result(&job, first.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    assert_eq!(source.descriptors(), 3);
    let (_, second) = submit_with_policy(&hosted, source, "cold-refused-codec-session", policy());
    assert_eq!(state(&second), JobState::Failed, "{second:?}");
    assert_eq!(failure_code(&second).as_deref(), Some("workerSessionLimit"));
    assert!(second.result.is_none());
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while source.descriptors() != 3 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        source.descriptors(),
        3,
        "failed second Open must neither leak nor release first ownership"
    );
    let raw = hosted.project("iceberg.raw.v1", &session, b"{}");
    let page: DocumentPageResultV1 = serde_json::from_value(raw).unwrap();
    page.validate().unwrap();
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    wait_no_descriptors(source);
}
#[test]
fn both_normal_codecs_respect_real_process_session_cap_and_preserve_first_owner() {
    for codec in [Codec::Null, Codec::RawDeflate] {
        let source = CompleteSource::new();
        recode_metadata_fixture(&source.root, codec, codec).unwrap();
        child("session-cap", &source.root);
    }
}
