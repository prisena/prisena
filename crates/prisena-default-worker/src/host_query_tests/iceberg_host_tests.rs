//! Iceberg probes that depend on the private Worker assembly or Supervisor.

use prisena_core::SessionReferenceKind;
use prisena_model::document::{Block, DocumentPageResultV1, Value};
use serde_json::json;

use super::*;
pub(super) use crate::plugin_host_tests::plugin_iceberg::document::{
    FIXTURE_NAME, open_payload, recording,
};
use crate::plugin_host_tests::plugin_iceberg::document::{Source, fixture_bytes, open, raw};

fn release_spawned_session(hosted: &HostedPlugin, session: &str) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, SessionReferenceKind::File)
            .unwrap()
    );
    assert!(
        hosted
            .workbench
            .project_retained(
                "iceberg.raw.v1",
                session,
                PrivateFormatPayload::new(b"{}".to_vec()).unwrap()
            )
            .is_err(),
        "released Host lookup cannot call a retained projection"
    );
}

#[test]
#[ignore = "needs a built iceberg-development Worker; exercises actual confined process supervision"]
fn iceberg_spawned_worker_binds_only_explicit_metadata_and_recovers_after_refusal() {
    let _serialized = super::spawned_worker::one_spawned_worker_at_a_time();
    let source = Source::new();
    let hosted = HostedPlugin::spawn("iceberg");
    assert_eq!(hosted.live_reads, ["iceberg.physical", "iceberg.preview"]);
    assert!(hosted.describes_function("iceberg.preview"));
    assert!(hosted.describes_function("iceberg.query"));

    let root_only = open(&hosted, &source.root, None, "spawned-root-only").unwrap_err();
    assert_eq!(state(&root_only), JobState::Failed);
    assert_eq!(
        failure_code(&root_only).as_deref(),
        Some("unsupportedSource")
    );
    assert!(root_only.result.is_none());
    let malformed = open(
        &hosted,
        &source.root,
        Some(&source.root.join("metadata/99999.metadata.json")),
        "spawned-exact-malformed",
    )
    .unwrap_err();
    assert_eq!(state(&malformed), JobState::Failed);
    assert_eq!(
        failure_code(&malformed).as_deref(),
        Some("icebergInvalidMetadata")
    );
    assert!(malformed.result.is_none());

    // The latest-looking companion is malformed. Selecting this older member
    // still succeeds, and selecting the companion above cannot fall back here.
    let (session, document) = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "spawned-explicit-selected",
    )
    .unwrap();
    assert!(document.overview.query_tables.is_empty());
    assert!(
        document.document.pages[0]
            .blocks
            .iter()
            .any(|block| match block {
                Block::KeyValues { rows, .. } => rows.iter().any(|row| {
                    row.label == "Selected metadata member"
                        && row.value == Value::text("metadata/selected.json")
                }),
                _ => false,
            })
    );
    assert_eq!(raw(&hosted, &session), fixture_bytes());

    std::fs::write(source.selected(), b"{}").unwrap();
    assert_eq!(raw(&hosted, &session), fixture_bytes());
    let changed = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "spawned-fresh-invalid",
    )
    .unwrap_err();
    assert_eq!(state(&changed), JobState::Failed);
    assert_eq!(
        failure_code(&changed).as_deref(),
        Some("icebergInvalidMetadata")
    );
    assert!(changed.result.is_none());
    assert_eq!(raw(&hosted, &session), fixture_bytes());

    std::fs::write(source.selected(), fixture_bytes()).unwrap();
    release_spawned_session(&hosted, &session);
    let (recovered, _) = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "spawned-restored-after-release",
    )
    .unwrap();
    assert_eq!(raw(&hosted, &recovered), fixture_bytes());
    release_spawned_session(&hosted, &recovered);
}

#[test]
#[ignore = "needs a built iceberg-development Worker; exercises actual confined raw byte projections"]
fn iceberg_spawned_worker_preserves_literal_del_and_c1_bytes_across_raw_windows() {
    use prisena_model::document::LinkTarget;

    let _serialized = super::spawned_worker::one_spawned_worker_at_a_time();
    let source = Source::new();
    // Literal DEL/C1 are legal JSON string content. Do not serialize this
    // fixture through json!, which could conceal the original byte spelling.
    let mut bytes = br#"{"format-version":1,"schema":{"type":"struct","fields":[{"id":1,"name":"id","required":true,"type":"long"}]},"partition-spec":[],"current-snapshot-id":-1,"vendor":""#.to_vec();
    bytes.push(0x7f);
    bytes.resize(8191, b'a');
    bytes.extend_from_slice("\u{0085}".as_bytes());
    bytes.extend_from_slice(br#""}"#);
    bytes.resize(2 * 8192 + 97, b' ');
    assert_eq!(&bytes[8191..8193], "\u{0085}".as_bytes());
    std::fs::write(source.selected(), &bytes).unwrap();
    let hosted = HostedPlugin::spawn("iceberg");
    let (session, _) = open(
        &hosted,
        &source.root,
        Some(&source.selected()),
        "spawned-literal-controls",
    )
    .unwrap();
    // All following windows must use the actual Worker's retained capture.
    std::fs::remove_file(source.selected()).unwrap();
    let mut start = 0;
    let mut recovered = Vec::new();
    for (end, hex) in [(8191, true), (16383, true), (16481, false)] {
        let reply: DocumentPageResultV1 = serde_json::from_value(hosted.project(
            "iceberg.raw.v1",
            &session,
            &serde_json::to_vec(&json!({"offset":start})).unwrap(),
        ))
        .unwrap();
        reply.validate().unwrap();
        assert_eq!(reply.page.id, format!("raw-{start}"));
        let navigation = reply
            .page
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::KeyValues { rows, .. } => Some(rows),
                _ => None,
            })
            .unwrap();
        for (label, expected) in [
            ("Window start byte", Value::count(start as u64)),
            ("Window end byte", Value::count(end as u64)),
            ("Total captured bytes", Value::bytes(bytes.len() as u64)),
        ] {
            assert!(
                navigation
                    .iter()
                    .any(|row| row.label == label && row.value == expected)
            );
        }
        let next = navigation
            .iter()
            .find(|row| row.label == "Next captured window");
        if end < bytes.len() {
            let Value::Link {
                target: LinkTarget::DeferredPage { page },
                ..
            } = &next.unwrap().value
            else {
                panic!("next window must retain a deferred Raw operation");
            };
            assert_eq!(page.load.function_id, "iceberg.raw");
            assert_eq!(page.load.request, json!({"offset":end}));
        } else {
            assert!(next.is_none());
        }
        let (title, language, text) = reply
            .page
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::Code {
                    title,
                    language,
                    text,
                    ..
                } => Some((title.as_deref(), language.as_str(), text)),
                _ => None,
            })
            .unwrap();
        let window = if hex {
            assert_eq!(title, Some("Captured bytes (hex)"));
            assert_eq!(language, "text");
            assert_eq!(text.len(), 2 * (end - start));
            assert!(text.len().is_multiple_of(2));
            if start == 8191 {
                assert_eq!(text.len(), prisena_model::document::MAX_CODE_BYTES);
            }
            text.as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                .collect::<Vec<_>>()
        } else {
            assert_eq!(title, Some("Original JSON bytes decoded as UTF-8"));
            assert_eq!(language, "json");
            text.as_bytes().to_vec()
        };
        assert_eq!(window.as_slice(), &bytes[start..end]);
        recovered.extend_from_slice(&window);
        start = end;
    }
    assert_eq!(recovered, bytes);
    release_spawned_session(&hosted, &session);
}

#[path = "iceberg_worker_capture.rs"]
mod complete_capture;
