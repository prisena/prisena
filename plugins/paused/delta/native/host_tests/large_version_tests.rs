//! The actual JavaScript JSON boundary must preserve Worker-minted log identity.

use prisena_model::document::{
    Block, DocumentBytesWindowV1, DocumentPageResultV1, LinkTarget, MAX_EXACT_INTEGER,
    OperationRef, Value,
};
use serde_json::{Value as Json, json};

use super::checkpoint_fixtures::{JSON_ROOT, TAIL};
use super::fixtures::{Source, ndjson};
use crate::host_query_tests::plugin_test_support::HostedPlugin;

fn javascript_json(value: &impl serde::Serialize) -> Json {
    let text = serde_json::to_string(value).unwrap();
    let output = std::process::Command::new("bun")
        .args([
            "--eval",
            "process.stdout.write(JSON.stringify(JSON.parse(process.argv[1])))",
            &text,
        ])
        .output()
        .expect("the explicit interoperability gate requires the repository's Bun runtime");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
#[ignore = "requires Bun for a real JavaScript JSON round trip; run the explicit interoperability gate"]
fn delta_large_log_versions_survive_javascript_before_actual_raw_and_byte_requests() {
    let source = Source::checkpoint();
    let base = MAX_EXACT_INTEGER + 1;
    let version = base + 1;
    // Show the actual failure mode of an unsafe numeric private request.
    assert_ne!(
        javascript_json(&json!({"version":version}))["version"].as_u64(),
        Some(version)
    );

    let root_path = source.root.join(JSON_ROOT);
    let mut root_actions = std::fs::read_to_string(&root_path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Json>(line).unwrap())
        .collect::<Vec<_>>();
    root_actions
        .iter_mut()
        .find(|action| action.get("checkpointMetadata").is_some())
        .unwrap()["checkpointMetadata"]["version"] = json!(base);
    let high_root = source.root.join(format!(
        "_delta_log/{base:020}.checkpoint.11111111-2222-4333-8444-555555555555.json"
    ));
    std::fs::write(high_root, ndjson(&root_actions)).unwrap();
    std::fs::remove_file(root_path).unwrap();

    let tail_path = source.root.join(TAIL);
    let mut tail_actions = std::fs::read_to_string(&tail_path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Json>(line).unwrap())
        .collect::<Vec<_>>();
    // Valid literal C1 JSON needs the retained Bytes fallback, so the same
    // Version also crosses the byte view's private request boundary.
    tail_actions
        .iter_mut()
        .find(|action| action.get("commitInfo").is_some())
        .unwrap()["commitInfo"]["operation"] = json!("WRITE\u{0085}");
    let original = ndjson(&tail_actions);
    std::fs::write(
        source.root.join(format!("_delta_log/{version:020}.json")),
        &original,
    )
    .unwrap();
    std::fs::remove_file(tail_path).unwrap();

    let hosted = HostedPlugin::start("delta");
    let (session, opened) = source.open(&hosted);
    assert!(
        opened.document.pages[0]
            .blocks
            .iter()
            .any(|block| matches!(block,
                Block::KeyValues { rows, .. } if rows.iter().any(|row|
                    row.label == "Version" && matches!(&row.value,
                        Value::Link { label, .. } if *label == version.to_string())
                )
            ))
    );
    let history: DocumentPageResultV1 =
        serde_json::from_value(hosted.project("delta.history.v1", &session, b"{}")).unwrap();
    history.validate().unwrap();
    let Some(Block::Table { rows, .. }) = history
        .page
        .blocks
        .iter()
        .find(|b| matches!(b, Block::Table { .. }))
    else {
        panic!()
    };
    let Value::Link {
        target: LinkTarget::DeferredPage { page },
        ..
    } = &rows[0][0]
    else {
        panic!()
    };
    let roundtrip: OperationRef = serde_json::from_value(javascript_json(&page.load)).unwrap();
    assert_eq!(roundtrip.request["version"], json!(version.to_string()));
    let raw: DocumentPageResultV1 = serde_json::from_value(hosted.project(
        "delta.raw.v1",
        &session,
        &serde_json::to_vec(&roundtrip.request).unwrap(),
    ))
    .unwrap();
    raw.validate().unwrap();
    let view = raw
        .page
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Bytes { views, .. } => views.first(),
            _ => None,
        })
        .unwrap();
    let read = view.read.as_ref().unwrap();
    assert_eq!(read.function_id, "delta.bytes");
    assert_eq!(read.request["version"], json!(version.to_string()));
    let request = javascript_json(&json!({"request":read.request,"window":0}));
    let bytes: DocumentBytesWindowV1 = serde_json::from_value(hosted.project(
        "delta.bytes.v1",
        &session,
        &serde_json::to_vec(&request).unwrap(),
    ))
    .unwrap();
    bytes.validate().unwrap();
    assert_eq!(
        bytes,
        DocumentBytesWindowV1::new(0, original.len() as u64, &original)
    );
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
}
