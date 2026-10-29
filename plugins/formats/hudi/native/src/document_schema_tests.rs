//! Component SOURCE drafts only. Plain entries/ranges below are NOT SDK member,
//! Required, Session, native Open or original-C authority. No TableMemberId is
//! fabricated; production's actual capture accessor remains in the glue patch.
use super::*;
use crate::{cow_capture::FrozenCowRecipe, test_alloc};
use prisena_format_worker_runtime::LocalSourceWitness;
use prisena_hudi::cow_selection as cow;
use prisena_model::document::OpenDocumentResultV1;
use std::cell::Cell;

const LATEST: &[u8] = include_bytes!(
    "../../../../../crates/prisena-hudi/checks/cow_schema_inner/testdata/latest.deltacommit"
);
const LATEST_INSTANT: &str = "20250121000557095";
fn overview() -> DocumentOverviewV1 {
    DocumentOverviewV1 {
        session_id: "schema-unit".into(),
        source_name: "captured schema projection".into(),
        source_path: "/unit".into(),
        source_revision: "schema-component-source-only".into(),
        file_size: None,
        modified_at: None,
        warnings: Vec::new(),
        query_columns: Vec::new(),
        query_tables: Vec::new(),
        query_catalog: None,
    }
}
fn entry(name: &str, ordinal: usize) -> timeline_capture::Entry {
    timeline_capture::Entry {
        ordinal,
        name: name.into(),
        kind: LocalSourceEntryKind::File,
        witness: LocalSourceWitness {
            device: 1,
            inode: 2,
            length: 0,
            modified_seconds: 0,
            modified_nanoseconds: 0,
            changed_seconds: 0,
            changed_nanoseconds: 0,
        },
        canonical: true,
        completed: true,
        payload: None,
    }
}
fn initial(ordinal: usize, bytes: &[u8]) -> InspectionDocumentV1 {
    let properties =
        prisena_hudi::inspect_properties(b"", &Default::default(), || Ok::<_, ()>(())).unwrap();
    let mut out = crate::document::open(&properties, b"", &overview());
    for offset in (0..bytes.len().max(1)).step_by(RAW_WINDOW) {
        let end = (offset + RAW_WINDOW).min(bytes.len());
        // The window's bytes, as the timeline pass draws them, where the
        // schema pass marks its token (D25).
        out.pages.push(page(
            format!("timeline-raw-{ordinal}-{offset}"),
            "Original captured unit bytes".into(),
            vec![Block::Bytes {
                title: Some("Original metadata".into()),
                views: vec![prisena_model::document::ByteView {
                    label: "Captured instant payload".into(),
                    offset_label: "Window byte".into(),
                    length: (end - offset) as u64,
                    file_offset: Some(offset as u64),
                    ranges: Vec::new(),
                    fields: Vec::new(),
                    first_window: Some(hex_of(&bytes[offset..end])),
                    read: None,
                    unavailable: None,
                }],
                tool: None,
                icon: None,
                tone: None,
                provenance: Some(BlockProvenance::SourceArtifact),
            }],
        ));
    }
    out
}
fn schema_page(document: &InspectionDocumentV1) -> &Page {
    document.page(PAGE).unwrap()
}
fn tree_rows(document: &InspectionDocumentV1) -> &[TreeTableRow] {
    schema_page(document)
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::TreeTable { rows, .. } => Some(rows.as_slice()),
            _ => None,
        })
        .unwrap()
}
fn unavailable_reason(document: &InspectionDocumentV1) -> &str {
    schema_page(document)
        .blocks
        .iter()
        .find_map(|b| match b {
            Block::KeyValues { rows, .. } => rows.iter().find_map(|r| {
                if r.label == "Declared logical schema" {
                    match &r.value {
                        Value::Absent { reason } => Some(reason.as_str()),
                        _ => None,
                    }
                } else {
                    None
                }
            }),
            _ => None,
        })
        .unwrap()
}
fn outer(schema: &str) -> Vec<u8> {
    serde_json::to_vec(schema).unwrap()
} // synthetic unit input only
fn project_token(
    bytes: &[u8],
    check: impl FnMut() -> Result<(), AdapterFailure>,
) -> Result<InspectionDocumentV1, AdapterFailure> {
    let index = json::index(bytes, &token_limits(), || Ok::<_, AdapterFailure>(())).unwrap();
    let text = index.text(0).unwrap();
    let span = TextRange {
        active_ordinal: 0,
        start: 0,
        end: bytes.len(),
        decoded_len: text.decoded_len(),
    };
    let mut out = initial(7, bytes);
    from_cow(
        &mut out,
        &entry("100.commit", 7),
        ".hoodie",
        bytes,
        span,
        &mut Meter { used: 0, check },
    )?;
    Ok(out)
}
#[test]
fn authentic_latest_mor_token_preserves_exact_member_span_and_user_declaration() {
    let e = entry("20250121000557095.deltacommit", 11);
    let mut out = initial(11, LATEST);
    from_mor(
        &mut out,
        &e,
        ".hoodie",
        LATEST,
        LATEST_INSTANT,
        &mut Meter {
            used: 0,
            check: || Ok(()),
        },
    )
    .unwrap();
    assert!(
        tree_rows(&out)
            .iter()
            .any(|r| r.cells[0] == Value::text("id"))
    );
    assert!(
        tree_rows(&out)
            .iter()
            .any(|r| r.cells[0] == Value::text("byteField"))
    );
    assert!(tree_rows(&out).iter().all(
        |r| !matches!(&r.cells[0], Value::Text { value, .. } if value.starts_with("_hoodie_"))
    ));
    // The token the page reads is marked where the member's bytes show it.
    let number = |label: &str| {
        out.pages
            .iter()
            .flat_map(|page| &page.blocks)
            .find_map(|block| match block {
                Block::KeyValues { rows, .. } => rows.iter().find(|row| row.label == label),
                _ => None,
            })
            .and_then(|row| match row.value {
                Value::Number { value, .. } => Some(value as u64),
                _ => None,
            })
            .unwrap()
    };
    let (first, end) = (
        number("Original schema token first byte"),
        number("Original schema token end byte"),
    );
    assert!(end <= RAW_WINDOW as u64);
    let marks = out
        .page("timeline-raw-11-0")
        .unwrap()
        .blocks
        .iter()
        .find_map(|block| match block {
            Block::Bytes { views, .. } => Some(&views[0].ranges),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        marks
            .iter()
            .map(|mark| (mark.label.as_str(), mark.offset, mark.length))
            .collect::<Vec<_>>(),
        [("Schema declaration", first, end - first)]
    );
    let encoded =
        crate::document::encode_open_bounded(overview(), out, 2 * 1024 * 1024, || Ok(())).unwrap();
    let text = std::str::from_utf8(&encoded).unwrap();
    for exact in [
        "2209",
        "5126",
        "2505",
        "timeline-raw-11-0",
        "20250121000557095.deltacommit",
    ] {
        assert!(text.contains(exact));
    }
    assert!(!text.contains("physicalSchema") && !text.contains("rowCount"));
    let result: OpenDocumentResultV1 = serde_json::from_slice(&encoded).unwrap();
    result.validate().unwrap();
    assert_eq!(
        result.document.page(PAGE).unwrap().kind.as_deref(),
        Some("Declared schema")
    );
}
#[test]
fn original_cow_selection_schema_locator_is_the_only_declared_source() {
    for fixture in crate::cow_original_fixtures::ALL {
        let selection =
            cow::select(fixture.input, cow::Limits::default(), || Ok::<_, ()>(())).unwrap();
        let declared = selection.schema();
        let scope = CowScope::Frozen(FrozenCowRecipe {
            selection,
            physical: Vec::new(),
            selected_members: Vec::new(),
            digest: [0; 32],
        });
        let timeline = ActiveTimeline {
            scope: timeline_capture::Scope::Captured,
            profile: Some(prisena_hudi::timeline::TimelineProfile::Table6Layout1),
            directory: ".hoodie",
            namespace_witness: None,
            entries: fixture
                .input
                .active
                .members
                .iter()
                .enumerate()
                .map(|(n, m)| entry(m.name, n))
                .collect(),
            payload_bytes: 0,
            payloads: 0,
            digest: [0; 32],
        };
        match (
            declared,
            choose(&scope, None, &timeline, &mut || Ok(())).unwrap(),
        ) {
            (
                SchemaSource::Commit {
                    active_ordinal,
                    outer_declaration: Some(expected),
                },
                Selected::Cow(actual),
            ) => {
                assert_eq!(
                    (
                        actual.active_ordinal,
                        actual.start,
                        actual.end,
                        actual.decoded_len
                    ),
                    (
                        expected.active_ordinal,
                        expected.start,
                        expected.end,
                        expected.decoded_len
                    )
                );
                let bytes = fixture.input.active.members[active_ordinal]
                    .payload
                    .unwrap();
                let mut out = initial(active_ordinal, bytes);
                from_cow(
                    &mut out,
                    &timeline.entries[active_ordinal],
                    ".hoodie",
                    bytes,
                    actual,
                    &mut Meter {
                        used: 0,
                        check: || Ok(()),
                    },
                )
                .unwrap();
                OpenDocumentResultV1::new(overview(), out)
                    .validate()
                    .unwrap();
            }
            (
                SchemaSource::Commit {
                    outer_declaration: None,
                    ..
                },
                Selected::CowAbsent(_),
            )
            | (SchemaSource::NoCompletedWrite { .. }, Selected::Unavailable(_)) => (),
            _ => panic!("schema provenance changed"),
        }
    }
}
#[test]
fn mor_positive_completed_payload_selection_ignores_pending_and_requires_unique_exact_instant() {
    let candidate = FrozenMorCandidate {
        latest_completed: "100".into(),
        physical: Vec::new(),
        origins: Vec::new(),
        held: Vec::new(),
        digest: [0; 32],
    };
    let mut timeline = ActiveTimeline {
        scope: timeline_capture::Scope::Captured,
        profile: Some(prisena_hudi::timeline::TimelineProfile::Table6Layout1),
        directory: ".hoodie",
        namespace_witness: None,
        entries: vec![
            entry("099.deltacommit", 0),
            entry("100.deltacommit.inflight", 1),
            entry("100.deltacommit", 2),
        ],
        payload_bytes: 0,
        payloads: 0,
        digest: [0; 32],
    };
    timeline.entries[1].completed = false;
    let raw = CowScope::MetadataOnly {
        reason: "MOR",
        observed_digest: None,
    };
    assert!(matches!(
        choose(&raw, Some(&candidate), &timeline, &mut || Ok(())).unwrap(),
        Selected::Mor(2)
    ));
    timeline.entries[2].completed = false;
    assert_eq!(
        choose(&raw, Some(&candidate), &timeline, &mut || Ok(()))
            .err()
            .unwrap()
            .subject,
        "schema-mor-positive-completion"
    );
    timeline.entries[2].completed = true;
    timeline.entries.push(entry("100.deltacommit", 3));
    assert!(choose(&raw, Some(&candidate), &timeline, &mut || Ok(())).is_err());
}
#[test]
fn missing_parent_null_explicit_null_and_empty_schema_keep_original_raw_and_distinct_status() {
    for (extra, expected) in [
        ("", "absent"),
        (",\"extraMetadata\":null", "absent"),
        (",\"extraMetadata\":{}", "absent"),
        (",\"extraMetadata\":{\"schema\":null}", "explicit JSON null"),
        (
            ",\"extraMetadata\":{\"schema\":\"\"}",
            "invalid decoded schema JSON",
        ),
    ] {
        let bytes =
            format!("{{\"partitionToWriteStats\":{{}},\"operationType\":\"UPSERT\"{extra}}}")
                .into_bytes();
        let mut out = initial(0, &bytes);
        from_mor(
            &mut out,
            &entry("100.deltacommit", 0),
            ".hoodie",
            &bytes,
            "100",
            &mut Meter {
                used: 0,
                check: || Ok(()),
            },
        )
        .unwrap();
        assert!(unavailable_reason(&out).contains(expected));
        assert!(
            !schema_page(&out)
                .blocks
                .iter()
                .any(|b| matches!(b, Block::TreeTable { .. }))
        );
        OpenDocumentResultV1::new(overview(), out)
            .validate()
            .unwrap();
    }
}
#[test]
fn unsupported_and_invalid_inner_schemas_are_truthful_unavailable_but_bad_original_span_is_error() {
    for schema in [
        r#"{"type":"record","name":"R","fields":[{"name":"x","type":{"type":"enum","name":"E","symbols":["a"]}}]}"#,
        "{",
    ] {
        let bytes = outer(schema);
        let out = project_token(&bytes, || Ok(())).unwrap();
        assert!(!unavailable_reason(&out).is_empty());
        assert!(out.page("timeline-raw-7-0").is_some());
    }
    let bytes = outer(r#"{"type":"record","name":"R","fields":[]}"#);
    let mut out = initial(0, &bytes);
    let before = out.pages.len();
    let bad = TextRange {
        active_ordinal: 0,
        start: 1,
        end: bytes.len() + 1,
        decoded_len: 1,
    };
    assert_eq!(
        from_cow(
            &mut out,
            &entry("100.commit", 0),
            ".hoodie",
            &bytes,
            bad,
            &mut Meter {
                used: 0,
                check: || Ok(())
            }
        )
        .unwrap_err()
        .code,
        "hudiDocumentEvidenceMismatch"
    );
    assert_eq!(out.pages.len(), before);
}
#[test]
fn escaped_schema_key_and_field_name_use_existing_json_and_strict_walker() {
    let bytes = br#"{"partitionToWriteStats":{},"operationType":"UPSERT","extraMetadata":{"schem\u0061":"{\"type\":\"record\",\"name\":\"R\",\"fields\":[{\"name\":\"n\\u0061me\",\"type\":[\"null\",\"string\"],\"default\":null}]}"}}"#;
    let mut out = initial(0, bytes);
    from_mor(
        &mut out,
        &entry("100.deltacommit", 0),
        ".hoodie",
        bytes,
        "100",
        &mut Meter {
            used: 0,
            check: || Ok(()),
        },
    )
    .unwrap();
    assert!(
        tree_rows(&out)
            .iter()
            .any(|r| r.cells[0] == Value::text("name") && r.cells[2] == Value::boolean(true))
    );
    OpenDocumentResultV1::new(overview(), out)
        .validate()
        .unwrap();
}
#[test]
fn maximum_model_nodes_and_actual_outer_bytes_are_independent_finite_axes() {
    // The full arena/model ceiling is tested independently: the outer encoded
    // token has its own smaller actual-source limit, so this does NOT claim
    // simultaneous 1024-node + all-text maxima fit the captured JSON profile.
    let fields = (0..512)
        .map(|n| {
            let name = format!(
                "{}{}",
                char::from(b'a' + (n / 26) as u8),
                char::from(b'a' + (n % 26) as u8)
            );
            if n == 511 {
                format!(r#"{{"name":"{name}","type":"int"}}"#)
            } else {
                format!(r#"{{"name":"{name}","type":{{"type":"map","values":"int"}}}}"#)
            }
        })
        .collect::<Vec<_>>();
    let inner = format!(
        r#"{{"type":"record","name":"R","fields":[{}]}}"#,
        fields.join(",")
    );
    let schema = cow_schema::inspect_inner(
        inner.as_bytes(),
        cow_schema::InnerSchemaForm::UserFields,
        &schema_limits(),
        || Ok::<_, AdapterFailure>(()),
    )
    .unwrap();
    let (block, peak, _) = test_alloc::measure(|| {
        tree(
            &schema,
            "original-model-target",
            &mut Meter {
                used: 0,
                check: || Ok(()),
            },
        )
        .unwrap()
    });
    let Block::TreeTable { rows, .. } = block else {
        panic!("tree model")
    };
    assert_eq!(rows.len(), 1024);
    assert!(peak as u64 <= working_quote().unwrap());
    // A wide ORIGINAL OUTER token below32KiB uses the real entry path. No
    // synthetic native member, source or physical/row constructor is involved.
    let wide = outer(&format!(
        r#"{{"type":"record","name":"R","fields":[{}]}}"#,
        fields[..480].join(",")
    ));
    assert!(wide.len() <= timeline_capture::MAX_PAYLOAD_BYTES);
    let (out, peak, _) = test_alloc::measure(|| project_token(&wide, || Ok(())).unwrap());
    assert_eq!(tree_rows(&out).len(), 961);
    let allowance = working_quote().unwrap()
        + crate::document::open_working_quote(32, 32, wide.len(), 0, 0).unwrap();
    assert!(peak as u64 <= allowance);
    let encoded =
        crate::document::encode_open_bounded(overview(), out, 2 * 1024 * 1024, || Ok(())).unwrap();
    assert!(encoded.len() <= 2 * 1024 * 1024);
    let too_large = outer(&inner);
    assert!(too_large.len() > timeline_capture::MAX_PAYLOAD_BYTES);
    assert!(json::index(&too_large, &token_limits(), || Ok::<_, AdapterFailure>(())).is_err());
}
#[test]
fn schema_resource_failures_are_errors_never_unavailable_and_original_error_is_moved() {
    assert!(
        semantic(cow_schema::Error::Limit {
            axis: "nodes",
            offset: 0
        })
        .is_err()
    );
    assert!(semantic(cow_schema::Error::Allocation).is_err());
    assert!(
        semantic(cow_schema::Error::Json(JsonError::Limit {
            axis: json::JsonLimit::WorkSteps,
            offset: 0
        }))
        .is_err()
    );
    let original = AdapterFailure::new("originalCancel", "schema-unit");
    let ptr = original.code.as_ptr();
    let returned = semantic(cow_schema::Error::Interrupted(original))
        .err()
        .unwrap();
    assert_eq!(returned.code.as_ptr(), ptr);
    let original = AdapterFailure::new("originalSDK", "schema-unit");
    let ptr = original.code.as_ptr();
    let returned = commit_failure(commit::Error::Json(JsonError::Interrupted(original)));
    assert_eq!(returned.code.as_ptr(), ptr);
}
#[test]
fn every_simple_schema_checkpoint_prefix_keeps_original_error_and_no_unavailable_page() {
    let bytes = outer(
        r#"{"type":"record","name":"R","fields":[{"name":"x","type":["null","long"],"default":null}]}"#,
    );
    let calls = Cell::new(0);
    project_token(&bytes, || {
        calls.set(calls.get() + 1);
        Ok(())
    })
    .unwrap();
    for stop in 1..=calls.get() {
        let mut original = Some(AdapterFailure::new("originalStop", "schema-prefix"));
        let ptr = original.as_ref().unwrap().code.as_ptr();
        let seen = Cell::new(0);
        let error = project_token(&bytes, || {
            seen.set(seen.get() + 1);
            if seen.get() == stop {
                Err(original.take().unwrap())
            } else {
                Ok(())
            }
        })
        .err()
        .unwrap();
        assert_eq!(error.code.as_ptr(), ptr);
        assert_eq!(seen.get(), stop);
    }
}
#[test]
fn real_original_c_one_less_reservation_refuses_before_projection_construction() {
    use prisena_capture::{CaptureLimits, CaptureRuntime, ResourceDelta};
    let quote = working_quote().unwrap() + crate::document::encoding_working_quote().unwrap();
    for cap in [quote - 1, quote] {
        let runtime = CaptureRuntime::new(
            "h5-schema-component",
            CaptureLimits {
                retained_bytes: 1,
                accounted_high_water_bytes: cap,
                metadata_source_read_bytes: 1,
                witnessed_subjects: 1,
                provider_paths: 1,
                opaque_handles: 1,
                deadline_millis: 60_000,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .unwrap();
        let result = runtime.reserve(ResourceDelta::default().working_bytes(quote));
        if cap < quote {
            assert!(result.is_err());
            assert_eq!(runtime.progress().working_bytes, 0);
        } else {
            let guard = result.unwrap();
            assert_eq!(runtime.progress().working_bytes, quote);
            drop(guard);
            assert_eq!(runtime.progress().working_bytes, 0);
        }
    }
}
#[test]
fn joint_page_axis_remains_243_with_h5a_and_shared_caps_refuse_without_truncation() {
    assert_eq!(242 + 1, 243);
    const { assert!(243 <= MAX_DOCUMENT_PAGES) };
    let mut document = InspectionDocumentV1::new(
        "full",
        Vec::new(),
        (0..MAX_DOCUMENT_PAGES)
            .map(|n| page(format!("p{n}"), "bounded".into(), Vec::new()))
            .collect(),
    );
    assert_eq!(
        render(
            &mut document,
            None,
            unavailable("not captured"),
            &mut Meter {
                used: 0,
                check: || Ok(())
            }
        )
        .unwrap_err()
        .subject,
        "schema-document-shape"
    );
}

#[test]
fn actual_schema_vec_failures_remain_errors_without_unavailable_fallback() {
    let bytes = outer(r#"{"type":"record","name":"R","fields":[{"name":"a","type":"int"}]}"#);
    let index = json::index(&bytes, &token_limits(), || Ok::<_, AdapterFailure>(())).unwrap();
    let text = index.text(0).unwrap();
    let (_, peak, _) = test_alloc::measure(|| inspect(text, &mut || Ok(())).unwrap());
    let count = test_alloc::requests();
    assert!(peak as u64 <= working_quote().unwrap());
    for fail in 1..=count {
        let (result, peak, _) =
            test_alloc::measure_with_failure(fail, || inspect(text, &mut || Ok(())));
        assert!(
            result.is_err(),
            "arena request {fail} may not become Unavailable"
        );
        assert!(peak as u64 <= working_quote().unwrap() + crate::error_working_quote());
    }
}
#[test]
fn actual_document_payload_drops_before_real_original_c_on_error_cancel_and_unwind() {
    use prisena_capture::{CaptureLimits, CaptureRuntime, ResourceDelta};
    struct Payload<'a> {
        model: Option<InspectionDocumentV1>,
        runtime: CaptureRuntime,
        seen: &'a Cell<u64>,
    }
    impl Drop for Payload<'_> {
        fn drop(&mut self) {
            drop(self.model.take());
            self.seen.set(self.runtime.progress().working_bytes);
        }
    }
    let bytes = outer(r#"{"type":"record","name":"R","fields":[{"name":"x","type":"long"}]}"#);
    let quote = working_quote().unwrap() + crate::document::encoding_working_quote().unwrap();
    for unwind in [false, true] {
        let runtime = CaptureRuntime::new(
            "h5-schema-drop",
            CaptureLimits {
                retained_bytes: 1,
                accounted_high_water_bytes: quote,
                metadata_source_read_bytes: 1,
                witnessed_subjects: 1,
                provider_paths: 1,
                opaque_handles: 1,
                deadline_millis: 60_000,
                max_blocking_tasks: 1,
                max_open_subjects: 1,
            },
        )
        .unwrap();
        let seen = Cell::new(0);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            || -> Result<(), AdapterFailure> {
                let _original = runtime
                    .reserve(ResourceDelta::default().working_bytes(quote))
                    .unwrap();
                let _payload = Payload {
                    model: Some(project_token(&bytes, || Ok(())).unwrap()),
                    runtime: runtime.clone(),
                    seen: &seen,
                };
                if unwind {
                    panic!("test-only unwind after actual schema model");
                }
                Err(AdapterFailure::new("originalCancel", "after-schema-model"))
            },
        ));
        assert_eq!(
            seen.get(),
            quote,
            "real model must drop while originalC remains paid"
        );
        assert_eq!(runtime.progress().working_bytes, 0);
        if unwind {
            assert!(result.is_err());
        } else {
            assert_eq!(result.unwrap().unwrap_err().code, "originalCancel");
        }
    }
}

#[test]
fn raw_compatible_metadata_only_adds_unavailable_schema_without_calling_any_payload() {
    let cow = CowScope::MetadataOnly {
        reason: "raw version/layout",
        observed_digest: None,
    };
    for profile in [
        prisena_hudi::timeline::TimelineProfile::Table8Layout2,
        prisena_hudi::timeline::TimelineProfile::Table9Layout2,
    ] {
        let timeline = ActiveTimeline {
            scope: timeline_capture::Scope::Captured,
            profile: Some(profile),
            directory: ".hoodie/timeline",
            namespace_witness: None,
            entries: Vec::new(),
            payload_bytes: 0,
            payloads: 0,
            digest: [0; 32],
        };
        let mut out = initial(0, b"");
        append(
            &mut out,
            &cow,
            None,
            &timeline,
            |_| panic!("metadata-only must not request a schema payload"),
            || Ok(()),
        )
        .unwrap();
        assert!(unavailable_reason(&out).contains("not captured"));
        assert!(
            !schema_page(&out)
                .blocks
                .iter()
                .any(|b| matches!(b, Block::TreeTable { .. } | Block::Rows { .. }))
        );
        OpenDocumentResultV1::new(overview(), out)
            .validate()
            .unwrap();
    }
}
#[test]
fn long_valid_declaration_name_retains_original_source_link_and_explicit_cell_shortfall() {
    let name = "a".repeat(MAX_TEXT_BYTES + 1);
    let bytes = outer(&format!(
        r#"{{"type":"record","name":"R","fields":[{{"name":"{name}","type":"long"}}]}}"#
    ));
    let out = project_token(&bytes, || Ok(())).unwrap();
    let row = &tree_rows(&out)[1];
    assert!(
        matches!(&row.cells[0],Value::Absent {reason} if reason.contains("linked original source"))
    );
    assert!(matches!(&row.link,Some(LinkTarget::Page {page_id}) if page_id=="timeline-raw-7-0"));
    OpenDocumentResultV1::new(overview(), out)
        .validate()
        .unwrap();
}

#[test]
fn available_and_unavailable_schema_facts_follow_the_routed_properties_tool() {
    for (declaration, available) in [
        (
            r#"{"type":"record","name":"R","fields":[{"name":"id","type":"long"}]}"#,
            true,
        ),
        ("{", false),
    ] {
        let bytes = outer(declaration);
        let document = project_token(&bytes, || Ok(())).unwrap();
        let page = schema_page(&document);
        let rows = page
            .blocks
            .iter()
            .find_map(|block| match block {
                Block::KeyValues {
                    title,
                    rows,
                    tool: Some(BlockTool::Properties),
                    provenance: Some(BlockProvenance::DecoderNative),
                    ..
                } if title.as_deref() == Some(TITLE) => Some(rows),
                _ => None,
            })
            .expect("declared-schema must supply its own routed Properties facts");
        assert!(!rows.is_empty());
        // The page states readings; its scope is no paragraph (plan D3).
        assert!(!rows.iter().any(|row| row.label == "Evidence scope"));
        assert_eq!(
            page.blocks
                .iter()
                .any(|block| matches!(block, Block::TreeTable { .. })),
            available
        );
        if !available {
            assert!(rows.iter().any(|row| row.label == "Declared logical schema"
                && matches!(row.value, Value::Absent { .. })));
        }
        OpenDocumentResultV1::new(overview(), document)
            .validate()
            .unwrap();
    }
}

/// The declared fields directly under the schema page's root row.
fn top_level_rows(document: &InspectionDocumentV1) -> Vec<String> {
    tree_rows(document)
        .iter()
        .filter(|row| row.depth == 2)
        .map(|row| match &row.cells[0] {
            Value::Text { value, .. } => value.clone(),
            other => panic!("a declared field name, not {other:?}"),
        })
        .collect()
}

#[test]
fn query_column_names_are_the_schema_pages_top_level_fields_within_their_quote() {
    // MOR: the authentic latest deltacommit's declared schema.
    let mut out = initial(11, LATEST);
    from_mor(
        &mut out,
        &entry("20250121000557095.deltacommit", 11),
        ".hoodie",
        LATEST,
        LATEST_INSTANT,
        &mut Meter {
            used: 0,
            check: || Ok(()),
        },
    )
    .unwrap();
    let (fields, peak, _) =
        test_alloc::measure(|| mor_fields(LATEST, LATEST_INSTANT, &mut || Ok(())).unwrap());
    let names = fields
        .iter()
        .map(|(name, _)| name.clone())
        .collect::<Vec<_>>();
    assert_eq!(names, top_level_rows(&out));
    assert!(names.iter().any(|name| name == "id"));
    assert!(peak as u64 <= names_working_quote().unwrap());
    // COW: a schema string token; a nested record's members stay out.
    let schema = r#"{"type":"record","name":"r","fields":[{"name":"a","type":"int"},{"name":"nested","type":{"type":"record","name":"n","fields":[{"name":"inner","type":"long"}]}},{"name":"z","type":"string"}]}"#;
    let bytes = outer(schema);
    let out = project_token(&bytes, || Ok(())).unwrap();
    let index = json::index(&bytes, &token_limits(), || Ok::<_, AdapterFailure>(())).unwrap();
    let span = TextRange {
        active_ordinal: 0,
        start: 0,
        end: bytes.len(),
        decoded_len: index.text(0).unwrap().decoded_len(),
    };
    let (fields, peak, _) =
        test_alloc::measure(|| cow_fields(&bytes, span, &mut || Ok(())).unwrap());
    // Each field's family, as its schema row's type mark reads it.
    assert_eq!(
        fields,
        [
            ("a".to_owned(), DataTypeFamily::Number),
            ("nested".to_owned(), DataTypeFamily::Nested),
            ("z".to_owned(), DataTypeFamily::Text)
        ]
    );
    let names = fields
        .iter()
        .map(|(name, _)| name.clone())
        .collect::<Vec<_>>();
    assert_eq!(names, top_level_rows(&out));
    assert!(peak as u64 <= names_working_quote().unwrap());
}
