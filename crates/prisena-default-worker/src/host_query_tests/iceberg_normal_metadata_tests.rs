//! Actual normal generated factory, not the explicit capture/projection probe.
//! This is source-only test preparation until root executes the fixed cohort.
use super::*;
use prisena_model::document::{DocumentPageResultV1, OpenDocumentResultV1, OperationRef};
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;

fn operations(value: &Json, pending: &mut Vec<OperationRef>) {
    match value {
        Json::Object(map) => {
            if map.contains_key("functionId")
                && map.contains_key("request")
                && let Ok(operation) = serde_json::from_value(value.clone())
            {
                pending.push(operation);
            }
            for value in map.values() {
                operations(value, pending);
            }
        }
        Json::Array(values) => {
            for value in values {
                operations(value, pending);
            }
        }
        _ => (),
    }
}
fn wait_no_descriptors(source: &CompleteSource) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while source.descriptors() != 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        source.descriptors(),
        0,
        "actual native cleanup, not only release ACK"
    );
}
#[test]
fn generated_normal_metadata_factory_opens_and_walks_complete_and_legacy_pages_after_source_removal()
 {
    let source = CompleteSource::new();
    let hosted = HostedPlugin::start("iceberg");
    let (job, terminal) = submit(&hosted, &source, "normal-generated-complete-metadata");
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
    assert!(document.overview.query_columns.is_empty());
    assert!(document.overview.query_tables.is_empty());
    let bytes = serde_json::to_value(&document).unwrap();
    assert!(
        bytes
            .to_string()
            .contains("Not captured; row-source coverage unknown")
    );
    let session = hosted
        .workbench
        .accept_decoded_result(&job, terminal.result.unwrap())
        .unwrap()
        .attachment
        .unwrap()
        .session_handle;
    assert_eq!(source.descriptors(), 3);
    for file in ["selected.json", "list.avro", "manifest.avro"] {
        std::fs::remove_file(source.root.join("metadata").join(file)).unwrap();
    }
    let mut pending = Vec::new();
    operations(&bytes, &mut pending);
    let mut seen = BTreeSet::new();
    while let Some(operation) = pending.pop() {
        let key = (
            operation.function_id.clone(),
            serde_json::to_vec(&operation.request).unwrap(),
        );
        if !seen.insert(key) {
            continue;
        }
        assert!(
            seen.len() <= 256,
            "finite fixture walk; not a production constructor bound"
        );
        let page = hosted.document_operation(&session, &operation);
        let decoded: DocumentPageResultV1 = serde_json::from_value(page.clone()).unwrap();
        decoded.validate().unwrap();
        operations(&page, &mut pending);
    }
    assert!(
        seen.iter()
            .any(|(function, request)| function == "iceberg.metadata"
                && String::from_utf8_lossy(request).contains("completeSection"))
    );
    assert!(seen.iter().any(|(function, _)| function == "iceberg.raw"));
    assert!(
        seen.iter()
            .any(|(function, _)| function == "iceberg.schema")
    );
    assert!(
        hosted
            .workbench
            .project_retained(
                "iceberg.schema.v1",
                &session,
                PrivateFormatPayload::new(
                    serde_json::to_vec(&json!({"completeSection":"snapshots","offset":0})).unwrap()
                )
                .unwrap()
            )
            .is_err()
    );
    hosted
        .workbench
        .release_session_reference(&session, SessionReferenceKind::File)
        .unwrap();
    wait_no_descriptors(&source);
}
#[test]
fn generated_normal_complete_selection_never_falls_back_after_missing_or_corrupt_referenced_member()
{
    for (member, corrupt) in [
        ("list.avro", false),
        ("manifest.avro", false),
        ("list.avro", true),
        ("manifest.avro", true),
    ] {
        let source = CompleteSource::new();
        let path = source.root.join("metadata").join(member);
        if corrupt {
            std::fs::write(path, b"corrupt captured OCF").unwrap();
        } else {
            std::fs::remove_file(path).unwrap();
        }
        let hosted = HostedPlugin::start("iceberg");
        let (_, terminal) = submit(&hosted, &source, "normal-complete-no-json-fallback");
        assert_eq!(
            state(&terminal),
            JobState::Failed,
            "{member}/{corrupt}: {terminal:?}"
        );
        assert!(
            terminal.result.is_none(),
            "no declaration-only success after Complete selection"
        );
        wait_no_descriptors(&source);
    }
}

#[test]
fn generated_factory_keeps_selected_json_64k_and_referenced_ocf_one_mib_limits_distinct() {
    use prisena_plugin_iceberg::capture_probe::{MetadataFixtureMember, pad_metadata_fixture};
    // A valid >64KiB OCF header contains one ordinary non-reserved metadata
    // value, within Complete's256KiB header bound. The original Schema/records
    // remain legal; Manifest lengths are updated in every actual list parent.
    for member in [
        MetadataFixtureMember::ManifestList,
        MetadataFixtureMember::Manifest,
    ] {
        let source = CompleteSource::new();
        let length = pad_metadata_fixture(&source.root, member, 70 * 1024).unwrap();
        assert!(length > 64 * 1024 && length <= 1024 * 1024);
        let hosted = HostedPlugin::start("iceberg");
        let (job, terminal) = submit(&hosted, &source, "normal-large-legal-ocf-member");
        assert_eq!(
            state(&terminal),
            JobState::Succeeded,
            "{member:?}: {terminal:?}"
        );
        let result = hosted.workbench.fetch_result(&job).unwrap().unwrap();
        let document: OpenDocumentResultV1 =
            serde_json::from_slice(&result.private_result).unwrap();
        document.validate().unwrap();
        assert!(
            document
                .overview
                .source_revision
                .starts_with("iceberg-captured-sha256:")
        );
        let session = hosted
            .workbench
            .accept_decoded_result(&job, terminal.result.unwrap())
            .unwrap()
            .attachment
            .unwrap()
            .session_handle;
        hosted
            .workbench
            .release_session_reference(&session, SessionReferenceKind::File)
            .unwrap();
        wait_no_descriptors(&source);
    }
    for member in [
        MetadataFixtureMember::ManifestList,
        MetadataFixtureMember::Manifest,
    ] {
        let source = CompleteSource::new();
        let length = pad_metadata_fixture(&source.root, member, 1024 * 1024).unwrap();
        assert!(length > 1024 * 1024);
        let hosted = HostedPlugin::start("iceberg");
        let (_, terminal) = submit(&hosted, &source, "normal-over-one-mib-member");
        assert_eq!(
            state(&terminal),
            JobState::Failed,
            "{member:?}: {terminal:?}"
        );
        assert_eq!(
            failure_code(&terminal).as_deref(),
            Some("tableInputMetadataLimit"),
            "SDK must refuse source length before Complete's header/parser policy"
        );
        assert!(terminal.result.is_none());
        wait_no_descriptors(&source);
    }
    let source = CompleteSource::new();
    std::fs::write(source.selected(), vec![b' '; 64 * 1024 + 1]).unwrap();
    let hosted = HostedPlugin::start("iceberg");
    let (_, terminal) = submit(&hosted, &source, "normal-selected-json-over-64k");
    assert_eq!(state(&terminal), JobState::Failed);
    assert_eq!(
        failure_code(&terminal).as_deref(),
        Some("tableInputMetadataLimit"),
        "selected JSON's explicit64KiB read bound still precedes leaf parsing"
    );
    assert!(terminal.result.is_none());
    wait_no_descriptors(&source);
}

#[path = "iceberg_normal_raw_deflate_tests.rs"]
mod raw_deflate;

#[path = "iceberg_normal_v1_tests.rs"]
mod v1_metadata;
