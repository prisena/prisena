//! P7-A actual generated factory/Host projections, never a fixture adapter.
//! CDC files are deliberately absent: declaration inspection grants no payload read.

use std::path::Path;
use std::time::{Duration, Instant};

use prisena_core::PrivateFormatPayload;
use prisena_format_plugin_contract::grpc_wire::JobState;
use prisena_model::document::{Block, LinkTarget, Page, Value};
use prisena_plugin_harness::state;
use serde_json::{Value as Json, json};

use super::checkpoint_fixtures;
use super::fixtures::{Source, open_table, projected, value};
use crate::host_query_tests::plugin_test_support::{HostedPlugin, failure_code};

#[path = "cdf_pilot_tests.rs"]
pub(super) mod cdf_pilot;

fn rows(page: &Page) -> &Vec<Vec<Value>> {
    page.blocks
        .iter()
        .find_map(|b| match b {
            Block::Table { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap()
}
fn code(page: &Page) -> &str {
    page.blocks
        .iter()
        .find_map(|b| match b {
            Block::Code { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .unwrap()
}
fn release(hosted: &HostedPlugin, session: &str, root: &Path) {
    assert!(
        hosted
            .workbench
            .release_session_reference(session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    while super::row_source_tests::source_descriptor_count::<16>(root) != 0
        && Instant::now() < deadline
    {
        std::thread::yield_now();
    }
    assert_eq!(
        super::row_source_tests::source_descriptor_count::<16>(root),
        0
    );
}
fn cdf_fixture() -> Source {
    let source = Source::new();
    for version in 0..=1 {
        let bytes = std::fs::read_to_string(source.log(version)).unwrap();
        let mut actions = bytes
            .lines()
            .map(|l| serde_json::from_str::<Json>(l).unwrap())
            .collect::<Vec<_>>();
        for action in &mut actions {
            if let Some(protocol) = action.get_mut("protocol") {
                protocol["minWriterVersion"] = json!(4);
            }
            if let Some(metadata) = action.get_mut("metaData") {
                metadata["configuration"]["delta.enableChangeDataFeed"] = json!("true");
            }
        }
        if version == 1 {
            for size in [17, 19] {
                actions.push(json!({"cdc":{"path":"_change_data/declared-only.parquet","size":size,"partitionValues":{"region":"west"},"dataChange":false}}));
            }
        }
        let mut bytes = b"\n \t\n".to_vec();
        for action in actions {
            bytes.extend_from_slice(b"  ");
            serde_json::to_writer(&mut bytes, &action).unwrap();
            bytes.extend_from_slice(b"\r\n");
        }
        std::fs::write(source.log(version), bytes).unwrap();
    }
    assert!(
        !source
            .root
            .join("_change_data/declared-only.parquet")
            .exists()
    );
    source
}
#[test]
fn delta_host_original_action_routes_and_declared_cdf_inventory_are_frozen_source_free() {
    let source = cdf_fixture();
    let hosted = HostedPlugin::start("delta");
    let (session, open) = source.open(&hosted);
    for id in ["actions", "cdf"] {
        assert!(open.document.outline.iter().any(|n| n.id == id));
        assert!(
            open.document
                .pages
                .iter()
                .any(|p| p.id == id && p.load.is_some())
        );
    }
    assert!(open.overview.query_tables.iter().all(|t| t.name != "cdf"));
    let actions = projected(
        &hosted,
        &session,
        "delta.actions.v1",
        json!({"version":"1"}),
    );
    assert_eq!(rows(&actions).len(), 6);
    assert_eq!(rows(&actions)[0][0], Value::text("1"));
    assert_eq!(rows(&actions)[0][3], Value::count(3));
    let cdf = projected(&hosted, &session, "delta.cdf.v1", json!({}));
    assert_eq!(
        value(&cdf, "Current CDF configuration"),
        &Value::text("Enabled")
    );
    assert!(
        matches!(value(&cdf,"Readable CDF version range"),Value::Absent{reason}if reason.contains("No admitted historical CDF"))
    );
    assert!(matches!(
        value(&cdf, "Readable CDF version range"),
        Value::Absent { reason } if reason.contains("historical CDF rows are unavailable")
    ));
    assert_eq!(rows(&cdf).len(), 2);
    assert_eq!(rows(&cdf)[0][4], Value::text("17"));
    assert_eq!(rows(&cdf)[1][4], Value::text("19"));
    for row in rows(&cdf) {
        let Value::Link {
            target: LinkTarget::DeferredPage { page },
            ..
        } = &row[6]
        else {
            panic!("captured action route")
        };
        let d = projected(
            &hosted,
            &session,
            "delta.actions.v1",
            page.load.request.clone(),
        );
        assert_eq!(value(&d, "Kind"), &Value::text("cdc"));
        assert!(code(&d).contains("declared-only.parquet"));
        assert_eq!(
            value(&d, "Original physical line"),
            &Value::count(if row[4] == Value::text("17") { 7 } else { 8 })
        );
    }
    let detail = projected(
        &hosted,
        &session,
        "delta.actions.v1",
        json!({"version":"0","ordinal":0}),
    );
    assert!(code(&detail).starts_with("  {\"protocol\""));
    assert!(code(&detail).ends_with('\r'));
    // This genuine V1 Metadata action retains the existing long Unicode
    // configuration. Its byte windows must remain independent cached pages.
    let first = projected(
        &hosted,
        &session,
        "delta.actions.v1",
        json!({"version":"1","ordinal":0,"offset":0}),
    );
    let second = projected(
        &hosted,
        &session,
        "delta.actions.v1",
        json!({"version":"1","ordinal":0,"offset":8192}),
    );
    assert_eq!(first.id, "action-1-0-byte-0");
    assert_eq!(second.id, "action-1-0-byte-8192");
    let next = first
        .actions
        .iter()
        .find_map(|v| match v {
            Value::Link {
                label,
                target: LinkTarget::DeferredPage { page },
                ..
            } if label == "Next byte window" => Some(page),
            _ => None,
        })
        .unwrap();
    assert_eq!(next.id, second.id);
    assert_eq!(
        next.load.request,
        json!({"version":"1","ordinal":0,"offset":8192})
    );
    let previous = second
        .actions
        .iter()
        .find_map(|v| match v {
            Value::Link {
                label,
                target: LinkTarget::DeferredPage { page },
                ..
            } if label == "Previous byte window" => Some(page),
            _ => None,
        })
        .unwrap();
    assert_eq!(previous.id, first.id);
    assert_eq!(
        previous.load.request,
        json!({"version":"1","ordinal":0,"offset":0})
    );
    let Value::Number {
        value: action_start,
        ..
    } = value(&second, "Member byte offset")
    else {
        panic!("original action offset")
    };
    assert_eq!(
        value(&second, "Window relative byte offset"),
        &Value::count(8192)
    );
    assert_eq!(
        value(&second, "Window source byte start"),
        &Value::number(*action_start + 8192.)
    );
    assert_eq!(
        value(&second, "Window source byte end (exclusive)"),
        &Value::number(*action_start + 16384.)
    );
    let retained = [
        ("delta.actions.v1", json!({})),
        ("delta.actions.v1", json!({"version":"1","ordinal":5})),
        ("delta.cdf.v1", json!({})),
    ]
    .map(|(key, request)| {
        (
            key,
            request.clone(),
            hosted.project(key, &session, &serde_json::to_vec(&request).unwrap()),
        )
    });
    let old = std::fs::read(source.log(1)).unwrap();
    std::fs::write(source.log(1), b"changed source").unwrap();
    for (key, request, expected) in retained {
        assert_eq!(
            hosted.project(key, &session, &serde_json::to_vec(&request).unwrap()),
            expected
        );
    }
    let failed = open_table(&hosted, &source.root, "p7-changed-log", b"{}").unwrap_err();
    assert_eq!(state(&failed), JobState::Failed);
    assert_eq!(
        failure_code(&failed).as_deref(),
        Some("deltaInvalidMetadata")
    );
    assert!(failed.result.is_none());
    std::fs::write(source.log(1), old).unwrap();
    let (recovered, _) = open_table(&hosted, &source.root, "p7-restored-log", b"{}").unwrap();
    for handle in [&session, &recovered] {
        assert_eq!(
            rows(&projected(&hosted, handle, "delta.cdf.v1", json!({}))).len(),
            2
        );
    }
    assert!(
        hosted
            .workbench
            .release_session_reference(&session, prisena_core::SessionReferenceKind::File)
            .unwrap()
    );
    // The second covered Session may still own its original closure; only its
    // final release is required to bring actual source descriptors to zero.
    release(&hosted, &recovered, &source.root);
}
#[test]
fn delta_host_action_requests_reject_exact_foreign_identities_then_recover() {
    let source = cdf_fixture();
    let hosted = HostedPlugin::start("delta");
    let (session, _) = source.open(&hosted);
    for (key, request, expected) in [
        (
            "delta.actions.v1",
            json!({"version":"999"}),
            "invalidWindow",
        ),
        (
            "delta.actions.v1",
            json!({"version":"0","ordinal":999}),
            "invalidWindow",
        ),
        ("delta.actions.v1", json!({"ordinal":0}), "invalidWindow"),
        (
            "delta.actions.v1",
            json!({"version":"0","ordinal":0,"offset":1}),
            "invalidWindow",
        ),
        (
            "delta.actions.v1",
            json!({"path":"outside"}),
            "privateSchemaMismatch",
        ),
        // CDF is retained declaration inspection, never an alternate row reader.
        (
            "delta.cdf.v1",
            json!({"rows":true}),
            "privateSchemaMismatch",
        ),
        (
            "delta.cdf.v1",
            json!({"preview":{}}),
            "privateSchemaMismatch",
        ),
        ("delta.cdf.v1", json!({"offset":2}), "invalidWindow"),
        (
            "delta.cdf.v1",
            json!({"version":0}),
            "privateSchemaMismatch",
        ),
    ] {
        let e = hosted
            .workbench
            .project_retained(
                key,
                &session,
                PrivateFormatPayload::new(serde_json::to_vec(&request).unwrap()).unwrap(),
            )
            .unwrap_err();
        assert_eq!(e.operation_failure.unwrap().code, expected);
        assert_eq!(
            rows(&projected(&hosted, &session, "delta.cdf.v1", json!({}))).len(),
            2
        );
    }
    release(&hosted, &session, &source.root);
}
#[test]
fn delta_host_checkpoint_state_never_fabricates_original_json_actions_or_cdf_history() {
    for tail in [false, true] {
        let source = checkpoint_fixtures::source(checkpoint_fixtures::Topology::JsonSidecar, tail);
        let hosted = HostedPlugin::start("delta");
        let (session, _) = source.open(&hosted);
        let p = projected(&hosted, &session, "delta.actions.v1", json!({}));
        assert_eq!(rows(&p).is_empty(), !tail);
        assert!(rows(&p).iter().all(|r| r[0] == Value::text("9")));
        // The listing's commits figure says the checkpoint's state holds no
        // earlier commit.
        assert!(p.blocks.iter().any(|b| matches!(b,
            Block::KeyValues { rows, .. } if rows.iter().any(|r| r.label == "JSON commits"
                && r.detail.as_deref() == Some("After checkpoint Version 8")))));
        let e = hosted
            .workbench
            .project_retained(
                "delta.actions.v1",
                &session,
                PrivateFormatPayload::new(br#"{"version":"8"}"#.to_vec()).unwrap(),
            )
            .unwrap_err();
        assert_eq!(e.operation_failure.unwrap().code, "invalidWindow");
        let cdf = projected(&hosted, &session, "delta.cdf.v1", json!({}));
        assert!(matches!(
            value(&cdf, "Readable CDF version range"),
            Value::Absent { .. }
        ));
        assert!(rows(&cdf).is_empty());
        release(&hosted, &session, &source.root);
    }
}
